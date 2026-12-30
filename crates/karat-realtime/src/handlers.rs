//! Client event handlers per socket (FR-RT-1, FR-RT-2): a port of `realtime/handlers.js:frappe_handlers` (the Node
//! server that the oracle runs) and `realtime/flow_handlers.js` (DEV-34).
//!
//! - `ping` -> `pong` without arguments.
//! - `doctype_subscribe`, `doc_subscribe`, `doc_open`: the permission is checked through a loopback
//!   `GET /api/method/frappe.realtime.has_permission?doctype=..&name=..` with the credentials of that socket
//!   (`Cookie: sid` or `Authorization`), run in-process through `karat_http::pipeline::handle`, so the identity is read
//!   again per subscribe (dead sid = Guest) and the session is extended as by an HTTP request. Joins only when
//!   `message` is truthy; the failure path is silent (Node: the promise never resolves, `Can't check permissions`).
//! - `task_subscribe`/`progress_subscribe` join `task_progress:<id>` without a check; the matching unsubscribe only
//!   leaves.
//! - The number of rooms per socket and the length of their names are limited ([`join`], DEV-82); above the limit the
//!   answer is silence, as for a rejected permission, and it is logged.
//! - `doc_open`/`doc_close`/`disconnect` + `notify_subscribed_doc_users` (`doc_viewers`): the Node bugs are replicated
//!   (`doc_open` without dedup, `doc_close` empties all of `subscribed_documents`). Viewers are counted from the
//!   sockets of this process only (local adapter, DEV-33).
//! - `flow:subscribe` is answered with the ack `{"subscribed": false}`; `flow:unsubscribe`, `open_in_editor`, and other
//!   events are ignored without an ack (DEV-34, non-goal `SPEC.md:73`).
//!
//! Arguments are read variadically ([`Args`]) and then coerced like JS `String()` ([`js_string`]) in room names and the
//! loopback query, the same as the string concatenation in `handlers.js`.

use crate::auth::Credential;
use crate::publish::{doctype_room, task_progress_room};
use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use http::header::{AUTHORIZATION, COOKIE, HOST, HeaderValue};
use karat_core::limits::{ROOM_BYTES_PER_SOCKET, ROOM_NAME_BYTES, ROOMS_PER_SOCKET};
use karat_core::urls::quote;
use karat_http::AppState;
use serde::de::{Deserialize, Deserializer, SeqAccess, Visitor};
use serde_json::{Value as Json, json};
use socketioxide::extract::{AckSender, Data, SocketRef};
use std::collections::HashSet;
use std::fmt;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Loopback path for permissions (`handlers.js:has_permission`).
const HAS_PERMISSION: &str = "/api/method/frappe.realtime.has_permission";
/// Limit for the loopback response body that is read.
const LOOPBACK_BODY_LIMIT: usize = 1 << 20;
/// No arguments: `socket.emit("pong")` becomes `42/<ns>,["pong"]` (fixed array = tuple, spread by socketioxide).
const NO_ARGS: [u8; 0] = [];

/// Sequence number of socket connections in this process (order of Node's `socket.nsp.sockets`, for the `users` order
/// of `doc_viewers`).
static CONNECT_SEQ: AtomicU64 = AtomicU64::new(0);

/// All arguments after the event name, whatever their number and types (JS `...args`; socketioxide spike, appendix A of
/// `docs/m4/handoff-spike-sio.md`). An argument that is not sent = `undefined` = `None` in [`Args::arg`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Args(pub Vec<Json>);

impl Args {
    /// The `i`-th argument (None = `undefined`).
    pub fn arg(&self, i: usize) -> Option<&Json> {
        self.0.get(i)
    }
}

impl<'de> Deserialize<'de> for Args {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Args;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("event arguments")
            }
            fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Args, S::Error> {
                let mut out = Vec::new();
                while let Some(v) = seq.next_element::<Json>()? {
                    out.push(v);
                }
                Ok(Args(out))
            }
        }
        // `deserialize_tuple`: the socketioxide parser gives the whole tail of the packet array; serde_json ignores
        // `len`.
        d.deserialize_tuple(usize::MAX, V)
    }
}

/// JS `Number.prototype.toString()` for a number from `JSON.parse` (double).
fn js_number(n: &serde_json::Number) -> String {
    let Some(f) = n.as_f64() else {
        return n.to_string();
    };
    if f == 0.0 {
        return "0".to_owned();
    }
    if !f.is_finite() {
        return if f.is_nan() {
            "NaN".to_owned()
        } else if f > 0.0 {
            "Infinity".to_owned()
        } else {
            "-Infinity".to_owned()
        };
    }
    let sign = if f < 0.0 { "-" } else { "" };
    // The shortest digits that round-trip and their exponent (ECMA-262 `Number::toString`: a tie goes to the even
    // digit, the same as V8 `String(1893768855040000.25)` = "1893768855040000.2"; G1D-3).
    let (digits, decpt) = karat_core::json::shortest_digits(f);
    let k = digits.len() as i64;
    let n = i64::from(decpt);
    let body = if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let e = n - 1;
        let e_sign = if e >= 0 { "+" } else { "-" };
        let rest = if k > 1 {
            format!(".{}", &digits[1..])
        } else {
            String::new()
        };
        format!("{}{rest}e{e_sign}{}", &digits[..1], e.abs())
    };
    format!("{sign}{body}")
}

/// JS `String(x)` for an argument from `JSON.parse`: `undefined`/`null` become text, JS numbers, arrays joined with `,`
/// (`null` elements become empty), objects `"[object Object]"`.
pub fn js_string(v: Option<&Json>) -> String {
    let mut out = String::new();
    write_js_string(&mut out, v);
    out
}

/// [`js_string`] into one shared buffer, so that element text is not copied again at every level.
fn write_js_string(out: &mut String, v: Option<&Json>) {
    match v {
        None => out.push_str("undefined"),
        Some(Json::Null) => out.push_str("null"),
        Some(Json::Bool(b)) => out.push_str(if *b { "true" } else { "false" }),
        Some(Json::Number(n)) => out.push_str(&js_number(n)),
        Some(Json::String(s)) => out.push_str(s),
        Some(Json::Array(a)) => {
            for (i, item) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if !item.is_null() {
                    write_js_string(out, Some(item));
                }
            }
        }
        Some(Json::Object(_)) => out.push_str("[object Object]"),
    }
}

/// JS truthiness (`undefined`, `null`, `false`, `0`, `""` are falsy; arrays and objects are always truthy).
pub fn js_truthy(v: Option<&Json>) -> bool {
    match v {
        None | Some(Json::Null) => false,
        Some(Json::Bool(b)) => *b,
        Some(Json::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Json::String(s)) => !s.is_empty(),
        Some(Json::Array(_) | Json::Object(_)) => true,
    }
}

/// `"doc:" + doctype + "/" + docname` (`handlers.js:doc_room`).
pub fn js_doc_room(doctype: Option<&Json>, docname: Option<&Json>) -> String {
    format!("doc:{}/{}", js_string(doctype), js_string(docname))
}

/// `"open_doc:" + doctype + "/" + docname`.
pub fn open_doc_room(doctype: Option<&Json>, docname: Option<&Json>) -> String {
    format!("open_doc:{}/{}", js_string(doctype), js_string(docname))
}

/// Query loopback `new URLSearchParams({doctype, name: name || ""})`.
pub fn has_permission_query(doctype: Option<&Json>, name: Option<&Json>) -> String {
    let name = if js_truthy(name) {
        js_string(name)
    } else {
        String::new()
    };
    format!(
        "doctype={}&name={}",
        quote(&js_string(doctype), ""),
        quote(&name, "")
    )
}

/// Result of the permission loopback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermOutcome {
    /// `message` truthy: join.
    Allowed,
    /// 403/404/falsy `message`/broken JSON: silent (`Can't check permissions`).
    Denied,
    /// D-4 (`NotImplementedError` `Karat M1: ...`): silent like Denied, but logged with `tracing::error!`.
    Unported(String),
}

/// Read the `has_permission` loopback response (`res.json()` and then `if (message) resolve()`).
pub fn classify_permission_response(status: u16, body: &[u8]) -> PermOutcome {
    let parsed: Option<Json> = serde_json::from_slice(body).ok();
    if let Some(Json::Object(m)) = &parsed {
        if js_truthy(m.get("message")) {
            return PermOutcome::Allowed;
        }
        let exc = m.get("exception").and_then(Json::as_str).unwrap_or("");
        if status == 501 || m.get("exc_type").and_then(Json::as_str) == Some("NotImplementedError")
        {
            if let Some(i) = exc.find("Karat M1:") {
                return PermOutcome::Unported(exc[i..].to_owned());
            }
            if status == 501 {
                return PermOutcome::Unported(format!("Karat M1: {exc}"));
            }
        }
    }
    PermOutcome::Denied
}

/// D-4 in a socket handler (M4-D10): there is no HTTP response that H9 could catch, so it is logged with
/// `tracing::error!` and the text `Karat M1:`.
pub fn log_unported(event: &str, what: &str) {
    tracing::error!(event = %event, "{what} (socket.io handler; D-4 swallowed, join skipped)");
}

/// One entry of `socket.subscribed_documents`: `[doctype, docname]` (`undefined` = None).
type OpenDoc = (Option<Json>, Option<Json>);

/// Room name within the limits of one socket (DEV-82).
#[derive(Debug, Default)]
struct Quota {
    names: usize,
    bytes: usize,
}

impl Quota {
    fn add(&mut self, room: &str) -> bool {
        let fits = room.len() <= ROOM_NAME_BYTES
            && self.names < ROOMS_PER_SOCKET
            && self.bytes + room.len() <= ROOM_BYTES_PER_SOCKET;
        if fits {
            self.names += 1;
            self.bytes += room.len();
        }
        fits
    }
}

/// Subscriptions of one socket. Tracked separately because `SocketRef::rooms` copies all names on every call. Rooms
/// that are set at CONNECT (user, site) are not included.
#[derive(Debug, Default)]
struct Rooms {
    joined: HashSet<String>,
    joined_quota: Quota,
    /// `socket.subscribed_documents`, without dedup as in Node.
    open: Vec<OpenDoc>,
    open_quota: Quota,
}

impl Rooms {
    /// `room` may be joined: already joined, or still within the limit.
    fn join(&mut self, room: &str) -> bool {
        if self.joined.contains(room) {
            return true;
        }
        let fits = self.joined_quota.add(room);
        if fits {
            self.joined.insert(room.to_owned());
        }
        fits
    }

    fn leave(&mut self, room: &str) {
        if self.joined.remove(room) {
            self.joined_quota.names -= 1;
            self.joined_quota.bytes -= room.len();
        }
    }

    /// Record the document opened in `room`. Arrays and objects are stored as the text that appears in the room name,
    /// because only that text had its length checked. False when the list is full; the record is dropped.
    fn open(&mut self, room: &str, (doctype, docname): (Option<&Json>, Option<&Json>)) -> bool {
        let text = |v: Option<&Json>| match v {
            Some(Json::Array(_) | Json::Object(_)) => Some(Json::String(js_string(v))),
            other => other.cloned(),
        };
        let fits = self.open_quota.add(room);
        if fits {
            self.open.push((text(doctype), text(docname)));
        }
        fits
    }

    /// Empty `subscribed_documents`.
    fn take_open(&mut self) -> Vec<OpenDoc> {
        self.open_quota = Quota::default();
        std::mem::take(&mut self.open)
    }
}

/// Socket state after CONNECT (`socket.user`, `socket.sid`/`authorization_header`, `subscribed_documents`).
#[derive(Clone)]
pub struct SocketEnv(Arc<SocketInner>);

pub struct SocketInner {
    state: AppState,
    site: String,
    user: String,
    cred: Credential,
    seq: u64,
    rooms: Mutex<Rooms>,
}

impl SocketEnv {
    pub fn new(state: AppState, site: String, user: String, cred: Credential) -> Self {
        Self(Arc::new(SocketInner {
            state,
            site,
            user,
            cred,
            seq: CONNECT_SEQ.fetch_add(1, Ordering::Relaxed),
            rooms: Mutex::default(),
        }))
    }

    pub fn user(&self) -> &str {
        &self.0.user
    }

    fn rooms(&self) -> std::sync::MutexGuard<'_, Rooms> {
        match self.0.rooms.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }
}

/// `socket.has_permission(doctype, name)`: in-process loopback with the credentials of the socket.
async fn has_permission(
    env: &SocketEnv,
    event: &str,
    doctype: Option<&Json>,
    name: Option<&Json>,
) -> bool {
    let uri = format!("{HAS_PERMISSION}?{}", has_permission_query(doctype, name));
    let mut req = http::Request::builder().method("GET").uri(uri);
    let (key, value) = match &env.0.cred {
        Credential::Authorization(a) => (AUTHORIZATION, a.clone()),
        Credential::Sid(sid) => (COOKIE, format!("sid={sid}")),
    };
    if let Ok(v) = HeaderValue::from_str(&value) {
        req = req.header(key, v);
    }
    if let Ok(v) = HeaderValue::from_str(&env.0.site) {
        req = req.header("x-frappe-site-name", v.clone()).header(HOST, v);
    }
    let Ok(mut req) = req.body(Body::empty()) else {
        tracing::info!(event = %event, "Can't check permissions: invalid loopback request");
        return false;
    };
    req.extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))));
    let res = karat_http::pipeline::handle(State(env.0.state.clone()), req).await;
    let status = res.status().as_u16();
    let body = match axum::body::to_bytes(res.into_body(), LOOPBACK_BODY_LIMIT).await {
        Ok(b) => b,
        Err(e) => {
            tracing::info!(event = %event, error = %e, "Can't check permissions");
            return false;
        }
    };
    match classify_permission_response(status, &body) {
        PermOutcome::Allowed => true,
        PermOutcome::Denied => {
            tracing::debug!(event = %event, status, "Can't check permissions");
            false
        }
        PermOutcome::Unported(what) => {
            log_unported(event, &what);
            false
        }
    }
}

fn env_of(s: &SocketRef) -> Option<SocketEnv> {
    s.extensions.get::<SocketEnv>()
}

/// Install all handlers (`frappe_handlers`, `flow_handlers`, `on_connection` `open_in_editor`).
pub fn install(s: &SocketRef) {
    s.on("ping", on_ping);
    s.on("doctype_subscribe", on_doctype_subscribe);
    s.on("doctype_unsubscribe", on_doctype_unsubscribe);
    s.on("task_subscribe", on_task_subscribe);
    s.on("task_unsubscribe", on_task_unsubscribe);
    s.on("progress_subscribe", on_task_subscribe);
    s.on("doc_subscribe", on_doc_subscribe);
    s.on("doc_unsubscribe", on_doc_unsubscribe);
    s.on("doc_open", on_doc_open);
    s.on("doc_close", on_doc_close);
    s.on("flow:subscribe", on_flow_subscribe);
    // `flow:unsubscribe`, `open_in_editor` (esbuild PUBLISH), and other events: ignored without an ack (DEV-34).
    s.on_fallback(async || {});
    s.on_disconnect(on_disconnect);
}

/// `socket.join(room)` within the limits per socket ([`Rooms`]). The record and the membership change under one lock,
/// because the events of one socket are handled concurrently.
fn join(s: &SocketRef, env: &SocketEnv, event: &str, room: &str) -> bool {
    let mut rooms = env.rooms();
    let fits = rooms.join(room);
    if fits {
        s.join(room.to_owned());
    } else {
        tracing::info!(event = %event, room_bytes = room.len(), "socket room limit reached; join skipped");
    }
    fits
}

/// `socket.leave(room)`.
fn leave(s: &SocketRef, env: &SocketEnv, room: String) {
    let mut rooms = env.rooms();
    rooms.leave(&room);
    s.leave(room);
}

async fn on_ping(s: SocketRef) {
    let _ = s.emit("pong", &NO_ARGS);
}

async fn on_doctype_subscribe(s: SocketRef, Data(a): Data<Args>) {
    let Some(env) = env_of(&s) else { return };
    if has_permission(&env, "doctype_subscribe", a.arg(0), None).await && s.connected() {
        let room = doctype_room(&js_string(a.arg(0)));
        join(&s, &env, "doctype_subscribe", &room);
    }
}

async fn on_doctype_unsubscribe(s: SocketRef, Data(a): Data<Args>) {
    let Some(env) = env_of(&s) else { return };
    leave(&s, &env, doctype_room(&js_string(a.arg(0))));
}

async fn on_task_subscribe(s: SocketRef, Data(a): Data<Args>) {
    let Some(env) = env_of(&s) else { return };
    let room = task_progress_room(&js_string(a.arg(0)));
    join(&s, &env, "task_subscribe", &room);
}

async fn on_task_unsubscribe(s: SocketRef, Data(a): Data<Args>) {
    let Some(env) = env_of(&s) else { return };
    leave(&s, &env, task_progress_room(&js_string(a.arg(0))));
}

async fn on_doc_subscribe(s: SocketRef, Data(a): Data<Args>) {
    let Some(env) = env_of(&s) else { return };
    if has_permission(&env, "doc_subscribe", a.arg(0), a.arg(1)).await && s.connected() {
        let room = js_doc_room(a.arg(0), a.arg(1));
        join(&s, &env, "doc_subscribe", &room);
    }
}

async fn on_doc_unsubscribe(s: SocketRef, Data(a): Data<Args>) {
    let Some(env) = env_of(&s) else { return };
    leave(&s, &env, js_doc_room(a.arg(0), a.arg(1)));
}

async fn on_doc_open(s: SocketRef, Data(a): Data<Args>) {
    let Some(env) = env_of(&s) else { return };
    if !has_permission(&env, "doc_open", a.arg(0), a.arg(1)).await || !s.connected() {
        return;
    }
    let (doctype, docname) = (a.arg(0), a.arg(1));
    let room = open_doc_room(doctype, docname);
    if !join(&s, &env, "doc_open", &room) {
        return;
    }
    let recorded = env.rooms().open(&room, (doctype, docname));
    if !recorded {
        tracing::info!("socket subscribed_documents limit reached; opened document not recorded");
    }
    notify_subscribed_doc_users(&s, &env, doctype, docname, false).await;
}

async fn on_doc_close(s: SocketRef, Data(a): Data<Args>) {
    let Some(env) = env_of(&s) else { return };
    leave(&s, &env, open_doc_room(a.arg(0), a.arg(1)));
    // `filter(([dt, dn]) => { !(...) })` without `return`: all entries are dropped (Node bug, replicated).
    env.rooms().take_open();
    notify_subscribed_doc_users(&s, &env, a.arg(0), a.arg(1), false).await;
}

/// `flow:subscribe(session, token, ack)`: Flow is not ported (DEV-34), so always `{"subscribed": false}`; without
/// an ack request there is no reply (`typeof ack === "function"`).
async fn on_flow_subscribe(ack: AckSender) {
    let _ = ack.send(&json!({"subscribed": false}));
}

async fn on_disconnect(s: SocketRef) {
    let Some(env) = env_of(&s) else { return };
    let docs = env.rooms().take_open();
    for (doctype, docname) in docs {
        notify_subscribed_doc_users(&s, &env, doctype.as_ref(), docname.as_ref(), true).await;
    }
}

/// `notify_subscribed_doc_users({socket, doctype, docname})`. `leaving`: called from the disconnect handler, while
/// socketioxide still keeps the rooms of that socket (Node has already done `leaveAll` and removed it from
/// `nsp.sockets`).
async fn notify_subscribed_doc_users(
    s: &SocketRef,
    env: &SocketEnv,
    doctype: Option<&Json>,
    docname: Option<&Json>,
    leaving: bool,
) {
    if !js_truthy(doctype) || !js_truthy(docname) {
        return;
    }
    let room = open_doc_room(doctype, docname);
    let mut viewers: Vec<(u64, String)> = s
        .within(room.clone())
        .sockets()
        .into_iter()
        .filter(|sock| !(leaving && sock.id == s.id))
        .filter_map(|sock| sock.extensions.get::<SocketEnv>())
        .map(|e| (e.0.seq, e.0.user.clone()))
        .collect();
    viewers.sort_by_key(|(seq, _)| *seq);
    let users: Vec<String> = viewers.into_iter().map(|(_, u)| u).collect();
    // "dont send update to self".
    if users.len() == 1 && users[0] == env.0.user {
        return;
    }
    let users = unique(users);
    let payload = json!({
        "doctype": doctype.cloned().unwrap_or(Json::Null),
        "docname": docname.cloned().unwrap_or(Json::Null),
        "users": users,
    });
    let op = if leaving { s.to(room) } else { s.within(room) };
    if let Err(e) = op.emit("doc_viewers", &payload).await {
        tracing::debug!(error = %e, "doc_viewers emit failed");
    }
}

/// `Array.from(new Set(users))`: unique, in order of first occurrence.
fn unique(users: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(users.len());
    for u in users {
        if !out.contains(&u) {
            out.push(u);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn args(v: Json) -> Args {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn variadic_args() {
        assert_eq!(args(json!([])), Args(vec![]));
        let a = args(json!(["KT Simple", null, 3, {"a": 1}, [1, 2], true, "extra"]));
        assert_eq!(a.0.len(), 7);
        assert_eq!(a.arg(1), Some(&Json::Null));
        assert_eq!(a.arg(9), None);
    }

    /// Room limit per socket (DEV-82): exactly at the limit is accepted, one more is rejected, a room already joined
    /// can always be repeated, and a room that is left makes space again; the longest valid name (DocType and document
    /// name of 140 four-byte characters) fits.
    #[test]
    fn room_limit() {
        let mut rooms = Rooms::default();
        for i in 0..ROOMS_PER_SOCKET {
            assert!(rooms.join(&format!("r{i}")));
        }
        assert!(!rooms.join("baru"));
        assert!(rooms.join("r7"));
        rooms.leave("baru");
        assert!(!rooms.join("baru"));
        rooms.leave("r7");
        assert!(rooms.join("baru") && !rooms.join("r7"));
        let name = "\u{1f600}".repeat(140);
        let mut rooms = Rooms::default();
        assert!(rooms.join(&open_doc_room(Some(&json!(name)), Some(&json!(name)))));
        assert!(!rooms.join(&"x".repeat(ROOM_NAME_BYTES + 1)));
        // Long names are limited by their number of bytes.
        let mut rooms = Rooms::default();
        let long = |i: usize| format!("{i:0ROOM_NAME_BYTES$}");
        let max = ROOM_BYTES_PER_SOCKET / ROOM_NAME_BYTES;
        assert!(max < ROOMS_PER_SOCKET && (0..max).all(|i| rooms.join(&long(i))));
        assert!(!rooms.join(&long(max)));
        rooms.leave(&long(0));
        assert!(rooms.join(&long(max)));
    }

    /// `subscribed_documents`: without dedup, limited like the rooms, and does not store arguments that were not
    /// checked.
    #[test]
    fn open_document_limit() {
        let mut rooms = Rooms::default();
        let object = json!({"a": [1, 2]});
        let user = json!("User");
        rooms.open("o", (Some(&user), Some(&object)));
        rooms.open("o", (Some(&json!(["User"])), None));
        assert_eq!(
            rooms.take_open(),
            [
                (Some(user.clone()), Some(json!("[object Object]"))),
                (Some(user.clone()), None),
            ]
        );
        for _ in 0..ROOMS_PER_SOCKET {
            assert!(rooms.open("o", (Some(&user), Some(&user))));
        }
        assert!(!rooms.open("o", (Some(&user), Some(&user))));
        assert_eq!(rooms.take_open().len(), ROOMS_PER_SOCKET);
        assert!(rooms.open("o", (Some(&user), Some(&user))));
        assert_eq!(rooms.take_open().len(), 1);
    }

    /// JS `String()` (realtime.md 2.3, pitfall 16).
    #[test]
    fn js_string_coercion() {
        assert_eq!(js_string(None), "undefined");
        assert_eq!(js_string(Some(&json!(null))), "null");
        assert_eq!(js_string(Some(&json!(true))), "true");
        assert_eq!(js_string(Some(&json!("KT Simple"))), "KT Simple");
        assert_eq!(js_string(Some(&json!(3))), "3");
        assert_eq!(js_string(Some(&json!(-3))), "-3");
        assert_eq!(js_string(Some(&json!(1.5))), "1.5");
        assert_eq!(js_string(Some(&json!(2.0))), "2");
        assert_eq!(js_string(Some(&json!(-0.0))), "0");
        assert_eq!(js_string(Some(&json!(0.000001))), "0.000001");
        assert_eq!(js_string(Some(&json!(0.0000001))), "1e-7");
        assert_eq!(js_string(Some(&json!(1e21))), "1e+21");
        assert_eq!(js_string(Some(&json!(1.5e300))), "1.5e+300");
        assert_eq!(js_string(Some(&json!(123456789012.5))), "123456789012.5");
        assert_eq!(js_string(Some(&json!(1e20))), "100000000000000000000");
        assert_eq!(
            js_string(Some(&json!(9_007_199_254_740_993_u64))),
            "9007199254740992"
        );
        assert_eq!(js_string(Some(&json!([1, null, "a", [2, 3]]))), "1,,a,2,3");
        assert_eq!(js_string(Some(&json!({"a": 1}))), "[object Object]");
        assert_eq!(
            js_string(Some(&json!([[], [[]], null, [null, [true, {}]]]))),
            ",,,,true,[object Object]"
        );
    }

    /// G1D-3 (review G1): a value exactly between two candidates for the shortest digits picks the even digit (ECMA-262
    /// `Number::toString` note 2; node v24.22.0 of the oracle image and node 22 of the host:
    /// `String(1893768855040000.25)` = "1893768855040000.2"). The tie literal needs 18 significant digits, so
    /// `excessive_precision` is turned off only here.
    #[test]
    #[allow(clippy::excessive_precision)]
    fn js_string_coercion_tie_to_even() {
        assert_eq!(
            js_string(Some(&json!(1893768855040000.25))),
            "1893768855040000.2"
        );
        assert_eq!(
            js_string(Some(&json!(-1728000000001000.25))),
            "-1728000000001000.2"
        );
        assert_eq!(
            js_string(Some(&json!(1396716305402148.75))),
            "1396716305402148.8"
        );
        assert_eq!(
            js_string(Some(&json!(1396716305402148.25))),
            "1396716305402148.2"
        );
    }

    #[test]
    fn truthy_js() {
        assert!(!js_truthy(None));
        assert!(!js_truthy(Some(&json!(null))));
        assert!(!js_truthy(Some(&json!(0))));
        assert!(!js_truthy(Some(&json!(""))));
        assert!(!js_truthy(Some(&json!(false))));
        assert!(js_truthy(Some(&json!("0"))));
        assert!(js_truthy(Some(&json!([]))));
        assert!(js_truthy(Some(&json!({}))));
    }

    #[test]
    fn room_and_loopback_query() {
        assert_eq!(
            js_doc_room(Some(&json!("KT Simple")), Some(&json!(null))),
            "doc:KT Simple/null"
        );
        assert_eq!(
            open_doc_room(Some(&json!("KT Simple")), None),
            "open_doc:KT Simple/undefined"
        );
        assert_eq!(
            has_permission_query(Some(&json!("KT Simple")), None),
            "doctype=KT%20Simple&name="
        );
        assert_eq!(
            has_permission_query(Some(&json!("KT Simple")), Some(&json!(0))),
            "doctype=KT%20Simple&name="
        );
        assert_eq!(
            has_permission_query(None, Some(&json!("a/b&c"))),
            "doctype=undefined&name=a%2Fb%26c"
        );
    }

    #[test]
    fn permission_response_classification() {
        assert_eq!(
            classify_permission_response(200, br#"{"message": true}"#),
            PermOutcome::Allowed
        );
        assert_eq!(
            classify_permission_response(200, br#"{"message": 0}"#),
            PermOutcome::Denied
        );
        assert_eq!(
            classify_permission_response(403, br#"{"exc_type": "PermissionError"}"#),
            PermOutcome::Denied
        );
        assert_eq!(
            classify_permission_response(404, b"<html>"),
            PermOutcome::Denied
        );
        assert_eq!(
            classify_permission_response(
                501,
                br#"{"exc_type":"NotImplementedError","exception":"NotImplementedError: Karat M1: hook has_permission X"}"#
            ),
            PermOutcome::Unported("Karat M1: hook has_permission X".to_owned())
        );
        assert_eq!(
            classify_permission_response(501, br#"{"exc_type":"NotImplementedError"}"#),
            PermOutcome::Unported("Karat M1: ".to_owned())
        );
    }

    /// D-4 in a socket handler writes `tracing::error!` with the text `Karat M1:` (M4-D10, H9).
    #[test]
    fn d4_socket_handler_logged_as_error() {
        #[derive(Clone, Default)]
        struct Buf(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for Buf {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let buf = Buf::default();
        let writer = buf.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(move || writer.clone())
            .with_ansi(false)
            .finish();
        let outcome = classify_permission_response(
            501,
            br#"{"exc_type":"NotImplementedError","exception":"NotImplementedError: Karat M1: method x"}"#,
        );
        tracing::subscriber::with_default(subscriber, || {
            if let PermOutcome::Unported(what) = &outcome {
                log_unported("doc_subscribe", what);
            }
        });
        let out = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        assert!(out.contains("ERROR"), "{out}");
        assert!(out.contains("Karat M1: method x"), "{out}");
        assert!(out.contains("doc_subscribe"), "{out}");
    }

    #[test]
    fn users_unique_in_first_seen_order() {
        assert_eq!(
            unique(vec!["b".into(), "a".into(), "b".into()]),
            vec!["b".to_owned(), "a".to_owned()]
        );
    }
}
