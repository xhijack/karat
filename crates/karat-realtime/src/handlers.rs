//! Handler event client per socket (FR-RT-1, FR-RT-2): port `realtime/handlers.js:frappe_handlers` (server Node yang
//! dijalankan oracle) dan `realtime/flow_handlers.js` (DEV-34).
//!
//! - `ping` -> `pong` tanpa argumen.
//! - `doctype_subscribe`, `doc_subscribe`, `doc_open`: izin dicek lewat loopback
//!   `GET /api/method/frappe.realtime.has_permission?doctype=..&name=..` dengan kredensial socket itu (`Cookie: sid`
//!   atau `Authorization`), dijalankan in-process lewat `karat_http::pipeline::handle`, sehingga identitas dibaca
//!   ulang per subscribe (sid mati = Guest) dan sesi diperpanjang seperti request HTTP. Join hanya bila `message`
//!   truthy; jalur gagal diam (Node: promise tidak pernah resolve, `Can't check permissions`).
//! - `task_subscribe`/`progress_subscribe` join `task_progress:<id>` tanpa cek; pasangan unsubscribe hanya leave.
//! - `doc_open`/`doc_close`/`disconnect` + `notify_subscribed_doc_users` (`doc_viewers`): bug Node ditiru
//!   (`doc_open` tanpa dedup, `doc_close` mengosongkan seluruh `subscribed_documents`). Penonton dihitung dari socket
//!   proses ini saja (adapter lokal, DEV-33).
//! - `flow:subscribe` dijawab ack `{"subscribed": false}`; `flow:unsubscribe`, `open_in_editor`, dan event lain
//!   diabaikan tanpa ack (DEV-34, non-goal `SPEC.md:73`).
//!
//! Argumen dibaca variadik ([`Args`]) lalu dikoersi seperti `String()` JS ([`js_string`]) di nama room dan query
//! loopback, sama dengan perangkaian string di `handlers.js`.

use crate::auth::Credential;
use crate::publish::{doctype_room, task_progress_room};
use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use http::header::{AUTHORIZATION, COOKIE, HOST, HeaderValue};
use karat_core::urls::quote;
use karat_http::AppState;
use serde::de::{Deserialize, Deserializer, SeqAccess, Visitor};
use serde_json::{Value as Json, json};
use socketioxide::extract::{AckSender, Data, SocketRef};
use std::fmt;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Path loopback izin (`handlers.js:has_permission`).
const HAS_PERMISSION: &str = "/api/method/frappe.realtime.has_permission";
/// Batas body respons loopback yang dibaca.
const LOOPBACK_BODY_LIMIT: usize = 1 << 20;
/// Tanpa argumen: `socket.emit("pong")` menjadi `42/<ns>,["pong"]` (array tetap = tuple, disebar socketioxide).
const NO_ARGS: [u8; 0] = [];

/// Nomor urut koneksi socket di proses ini (urutan `socket.nsp.sockets` Node, untuk urutan `users` `doc_viewers`).
static CONNECT_SEQ: AtomicU64 = AtomicU64::new(0);

/// Semua argumen setelah nama event, berapa pun jumlah dan tipenya (`...args` JS; spike socketioxide, lampiran A
/// `docs/m4/handoff-spike-sio.md`). Argumen yang tidak dikirim = `undefined` = `None` di [`Args::arg`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Args(pub Vec<Json>);

impl Args {
    /// Argumen ke-`i` (None = `undefined`).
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
                f.write_str("argumen event")
            }
            fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Args, S::Error> {
                let mut out = Vec::new();
                while let Some(v) = seq.next_element::<Json>()? {
                    out.push(v);
                }
                Ok(Args(out))
            }
        }
        // `deserialize_tuple`: parser socketioxide memberikan seluruh ekor array paket; serde_json mengabaikan `len`.
        d.deserialize_tuple(usize::MAX, V)
    }
}

/// `Number.prototype.toString()` JS untuk angka hasil `JSON.parse` (double).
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
    // Digit terpendek yang bolak-balik dan eksponennya (ECMA-262 `Number::toString`: tie ke digit genap, sama dengan V8
    // `String(1893768855040000.25)` = "1893768855040000.2"; G1D-3).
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

/// `String(x)` JS untuk argumen hasil `JSON.parse`: `undefined`/`null` menjadi teks, angka JS, array di-join `,`
/// (elemen `null` menjadi kosong), objek `"[object Object]"`.
pub fn js_string(v: Option<&Json>) -> String {
    match v {
        None => "undefined".to_owned(),
        Some(Json::Null) => "null".to_owned(),
        Some(Json::Bool(b)) => b.to_string(),
        Some(Json::Number(n)) => js_number(n),
        Some(Json::String(s)) => s.clone(),
        Some(Json::Array(a)) => a
            .iter()
            .map(|e| match e {
                Json::Null => String::new(),
                other => js_string(Some(other)),
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Json::Object(_)) => "[object Object]".to_owned(),
    }
}

/// Truthy JS (`undefined`, `null`, `false`, `0`, `""` falsy; array dan objek selalu truthy).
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

/// Hasil loopback izin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermOutcome {
    /// `message` truthy: join.
    Allowed,
    /// 403/404/`message` falsy/JSON rusak: diam (`Can't check permissions`).
    Denied,
    /// D-4 (`NotImplementedError` `Karat M1: ...`): diam seperti Denied, tetapi dicatat `tracing::error!`.
    Unported(String),
}

/// Baca respons loopback `has_permission` (`res.json()` lalu `if (message) resolve()`).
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

/// D-4 di handler socket (M4-D10): tidak ada respons HTTP yang bisa ditangkap H9, jadi dicatat `tracing::error!`
/// berteks `Karat M1:`.
pub fn log_unported(event: &str, what: &str) {
    tracing::error!(event = %event, "{what} (handler socket.io; D-4 tertelan, join dilewati)");
}

/// Satu entri `socket.subscribed_documents`: `[doctype, docname]` mentah (`undefined` = None).
type OpenDoc = (Option<Json>, Option<Json>);

/// State socket setelah CONNECT (`socket.user`, `socket.sid`/`authorization_header`, `subscribed_documents`).
#[derive(Clone)]
pub struct SocketEnv(Arc<SocketInner>);

pub struct SocketInner {
    state: AppState,
    site: String,
    user: String,
    cred: Credential,
    seq: u64,
    /// `socket.subscribed_documents` (argumen mentah, `undefined` = None); None = belum pernah `doc_open`.
    subscribed: Mutex<Option<Vec<OpenDoc>>>,
}

impl SocketEnv {
    pub fn new(state: AppState, site: String, user: String, cred: Credential) -> Self {
        Self(Arc::new(SocketInner {
            state,
            site,
            user,
            cred,
            seq: CONNECT_SEQ.fetch_add(1, Ordering::Relaxed),
            subscribed: Mutex::new(None),
        }))
    }

    pub fn user(&self) -> &str {
        &self.0.user
    }

    fn subscribed(&self) -> std::sync::MutexGuard<'_, Option<Vec<OpenDoc>>> {
        match self.0.subscribed.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }
}

/// `socket.has_permission(doctype, name)`: loopback in-process dengan kredensial socket.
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
        tracing::info!(event = %event, "Can't check permissions: request loopback tidak sah");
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

/// Pasang semua handler (`frappe_handlers`, `flow_handlers`, `on_connection` `open_in_editor`).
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
    // `flow:unsubscribe`, `open_in_editor` (PUBLISH esbuild), dan event lain: diabaikan tanpa ack (DEV-34).
    s.on_fallback(async || {});
    s.on_disconnect(on_disconnect);
}

async fn on_ping(s: SocketRef) {
    let _ = s.emit("pong", &NO_ARGS);
}

async fn on_doctype_subscribe(s: SocketRef, Data(a): Data<Args>) {
    let Some(env) = env_of(&s) else { return };
    if has_permission(&env, "doctype_subscribe", a.arg(0), None).await && s.connected() {
        s.join(doctype_room(&js_string(a.arg(0))));
    }
}

async fn on_doctype_unsubscribe(s: SocketRef, Data(a): Data<Args>) {
    s.leave(doctype_room(&js_string(a.arg(0))));
}

async fn on_task_subscribe(s: SocketRef, Data(a): Data<Args>) {
    s.join(task_progress_room(&js_string(a.arg(0))));
}

async fn on_task_unsubscribe(s: SocketRef, Data(a): Data<Args>) {
    s.leave(task_progress_room(&js_string(a.arg(0))));
}

async fn on_doc_subscribe(s: SocketRef, Data(a): Data<Args>) {
    let Some(env) = env_of(&s) else { return };
    if has_permission(&env, "doc_subscribe", a.arg(0), a.arg(1)).await && s.connected() {
        s.join(js_doc_room(a.arg(0), a.arg(1)));
    }
}

async fn on_doc_unsubscribe(s: SocketRef, Data(a): Data<Args>) {
    s.leave(js_doc_room(a.arg(0), a.arg(1)));
}

async fn on_doc_open(s: SocketRef, Data(a): Data<Args>) {
    let Some(env) = env_of(&s) else { return };
    if !has_permission(&env, "doc_open", a.arg(0), a.arg(1)).await || !s.connected() {
        return;
    }
    let (doctype, docname) = (a.arg(0).cloned(), a.arg(1).cloned());
    s.join(open_doc_room(doctype.as_ref(), docname.as_ref()));
    env.subscribed()
        .get_or_insert_with(Vec::new)
        .push((doctype.clone(), docname.clone()));
    notify_subscribed_doc_users(&s, &env, doctype.as_ref(), docname.as_ref(), false).await;
}

async fn on_doc_close(s: SocketRef, Data(a): Data<Args>) {
    let Some(env) = env_of(&s) else { return };
    s.leave(open_doc_room(a.arg(0), a.arg(1)));
    // `filter(([dt, dn]) => { !(...) })` tanpa `return`: semua entri terbuang (bug Node, ditiru).
    if let Some(list) = env.subscribed().as_mut() {
        list.clear();
    }
    notify_subscribed_doc_users(&s, &env, a.arg(0), a.arg(1), false).await;
}

/// `flow:subscribe(session, token, ack)`: Flow tidak di-port (DEV-34), jadi selalu `{"subscribed": false}`; tanpa
/// permintaan ack tidak ada balasan (`typeof ack === "function"`).
async fn on_flow_subscribe(ack: AckSender) {
    let _ = ack.send(&json!({"subscribed": false}));
}

async fn on_disconnect(s: SocketRef) {
    let Some(env) = env_of(&s) else { return };
    let docs = env.subscribed().clone().unwrap_or_default();
    for (doctype, docname) in docs {
        notify_subscribed_doc_users(&s, &env, doctype.as_ref(), docname.as_ref(), true).await;
    }
}

/// `notify_subscribed_doc_users({socket, doctype, docname})`. `leaving`: dipanggil dari handler disconnect, saat
/// socketioxide masih menyimpan room socket itu (Node sudah `leaveAll` dan mengeluarkannya dari `nsp.sockets`).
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
        tracing::debug!(error = %e, "emit doc_viewers gagal");
    }
}

/// `Array.from(new Set(users))`: unik, urutan kemunculan pertama.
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
    fn args_variadik() {
        assert_eq!(args(json!([])), Args(vec![]));
        let a = args(json!(["KT Simple", null, 3, {"a": 1}, [1, 2], true, "extra"]));
        assert_eq!(a.0.len(), 7);
        assert_eq!(a.arg(1), Some(&Json::Null));
        assert_eq!(a.arg(9), None);
    }

    /// `String()` JS (realtime.md 2.3, jebakan 16).
    #[test]
    fn koersi_string_js() {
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
    }

    /// G1D-3 (review G1): nilai tepat di tengah dua kandidat digit terpendek memilih digit genap (ECMA-262
    /// `Number::toString` catatan 2; node v24.22.0 image oracle dan node 22 host: `String(1893768855040000.25)` =
    /// "1893768855040000.2"). Literal tie butuh 18 digit bermakna, jadi `excessive_precision` dimatikan di sini saja.
    #[test]
    #[allow(clippy::excessive_precision)]
    fn koersi_string_js_tie_genap() {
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
    fn room_dan_query_loopback() {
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
    fn klasifikasi_respons_izin() {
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

    /// D-4 di handler socket menulis `tracing::error!` berteks `Karat M1:` (M4-D10, H9).
    #[test]
    fn d4_handler_socket_dicatat_error() {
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
    fn users_unik_urutan_pertama() {
        assert_eq!(
            unique(vec!["b".into(), "a".into(), "b".into()]),
            vec!["b".to_owned(), "a".to_owned()]
        );
    }
}
