//! Live test of the H4 socket.io polling client (`karat_difftest::sio::run_step`, docs/m4/plan.md S4) against a
//! real server, without the runner: the same flow as `scenarios/write/harness/realtime_poll.yaml` plus the Guest
//! case. Skipped (passes without checking anything) unless `DIFFTEST_SIO_LIVE_URL` is set, so `make check` touches
//! no server.
//!
//! Against the live oracle (M4-D21 a: shared lock; only KT Simple documents with a hash name and the title `e2e-…`,
//! deleted again by this test):
//!
//! ```text
//! bash -c 'source scripts/harness.sh; oracle_lock_shared &&
//!   DIFFTEST_SIO_LIVE_URL=http://127.0.0.1:8020 DIFFTEST_SIO_LIVE_HOST=oracle.localhost \
//!   cargo test -p karat-difftest --test sio_live -- --nocapture'
//! ```
//!
//! Against a private Karat (S12): `DIFFTEST_SIO_LIVE_URL=http://127.0.0.1:183NN
//! DIFFTEST_SIO_LIVE_HOST=karat.localhost`. Other env: `DIFFTEST_SIO_LIVE_PWD` (Administrator password, default
//! `admin`).
//!
//! Pinned oracle behaviour (docs/m4/realtime.md 0 items 2-3): `PUT` and `DELETE` send `doc_update` to the room
//! `doc:<dt>/<name>`, then `list_update` to the room `doctype:<dt>` before the HTTP response; a Guest that does
//! `doctype_subscribe` for KT Simple is rejected at subscribe (`frappe.realtime.has_permission`), so it receives
//! nothing.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_difftest::http::{CookieJar, HttpRequest, HttpResponse, Target, send};
use karat_difftest::runner::SideCtx;
use karat_difftest::scenario::RealtimeStep;
use karat_difftest::sio;
use serde_json::{Value, json};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TIMEOUT: Duration = Duration::from_secs(30);

struct Live {
    target: Target,
    jar: CookieJar,
}

impl Live {
    fn request(&self, method: &str, path: &str, body: Option<Value>) -> HttpRequest {
        let mut headers = vec![("Accept".to_owned(), "application/json".to_owned())];
        if body.is_some() {
            headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
        }
        if let Some(c) = self.jar.header() {
            headers.push(("Cookie".to_owned(), c));
        }
        HttpRequest {
            method: method.to_owned(),
            target: path.to_owned(),
            headers,
            body: body.map(|b| b.to_string().into_bytes()).unwrap_or_default(),
        }
    }

    async fn call(&mut self, method: &str, path: &str, body: Option<Value>) -> HttpResponse {
        let req = self.request(method, path, body);
        let resp = send(&self.target, &req, TIMEOUT).await.unwrap();
        for (k, v) in &resp.headers {
            if k.eq_ignore_ascii_case("set-cookie") {
                self.jar.apply(v);
            }
        }
        resp
    }

    fn ctx(&self, socket_cookie: Option<String>, trigger: HttpRequest) -> SideCtx {
        SideCtx {
            target: self.target.clone(),
            socket_cookie,
            trigger,
            timeout: TIMEOUT,
        }
    }
}

fn json_body(resp: &HttpResponse) -> Value {
    serde_json::from_slice(&resp.body).unwrap_or(Value::Null)
}

/// `positive`: both required events arrive (`require`); otherwise a negative step (`expect_none`), review G1 B-1.
fn step(n: &str, within_ms: u64, positive: bool) -> RealtimeStep {
    RealtimeStep {
        as_user: None,
        subscribe: vec![
            vec![json!("doc_subscribe"), json!("KT Simple"), json!(n)],
            vec![json!("doctype_subscribe"), json!("KT Simple")],
        ],
        expect_events: vec!["doc_update".into(), "list_update".into()],
        matches: vec![n.to_owned()],
        within_ms: Some(within_ms),
        require: if positive {
            vec!["doc_update".into(), "list_update".into()]
        } else {
            Vec::new()
        },
        expect_none: !positive,
        forbid: Vec::new(),
        count: Default::default(),
    }
}

/// `doc_update`, then `list_update` for document `n` (shape of `Document.notify_update`, model/document.py
/// 1816-1836).
fn assert_notify_update(events: &[Value], n: &str) {
    let names: Vec<&str> = events
        .iter()
        .map(|e| e["event"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(names, ["doc_update", "list_update"], "{events:?}");
    let doc = &events[0]["data"];
    let keys: Vec<&String> = doc.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["doctype", "modified", "name"], "{doc}");
    assert_eq!(doc["doctype"], "KT Simple");
    assert_eq!(doc["name"], n);
    assert_eq!(
        events[1]["data"],
        json!({"doctype": "KT Simple", "name": n, "user": "Administrator"})
    );
}

#[tokio::test]
async fn realtime_poll_against_live_server() {
    let Ok(url) = std::env::var("DIFFTEST_SIO_LIVE_URL") else {
        eprintln!("DIFFTEST_SIO_LIVE_URL is empty: live socket.io test skipped");
        return;
    };
    let host =
        std::env::var("DIFFTEST_SIO_LIVE_HOST").unwrap_or_else(|_| "oracle.localhost".into());
    let pwd = std::env::var("DIFFTEST_SIO_LIVE_PWD").unwrap_or_else(|_| "admin".into());
    let mut live = Live {
        target: Target::new("live", &url, &host).unwrap(),
        jar: CookieJar::default(),
    };
    let login = live
        .call(
            "POST",
            "/api/method/login",
            Some(json!({"usr": "Administrator", "pwd": pwd})),
        )
        .await;
    assert_eq!(login.status, 200, "login Administrator");

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let title = format!("e2e-{stamp}-sio-live");
    let ins = live
        .call(
            "POST",
            "/api/resource/KT%20Simple",
            Some(json!({"title": title, "qty": 1})),
        )
        .await;
    assert_eq!(ins.status, 200, "insert KT Simple");
    let n = json_body(&ins)["data"]["name"].as_str().unwrap().to_owned();
    let doc_path = format!("/api/resource/KT%20Simple/{n}");

    // All steps are collected first so that the document is still deleted when an assertion fails.
    let admin_cookie = live.jar.header();
    let put = live.request("PUT", &doc_path, Some(json!({"qty": 2})));
    let updated = sio::run_step(&step(&n, 3_000, true), &live.ctx(admin_cookie.clone(), put)).await;

    // Guest: CONNECT is accepted (cookie `sid=Guest`), the KT Simple subscribe is rejected, so there are no events.
    let put = live.request("PUT", &doc_path, Some(json!({"qty": 3})));
    let guest = sio::run_step(&step(&n, 1_500, false), &live.ctx(None, put)).await;

    let del = live.request("DELETE", &doc_path, None);
    let deleted = sio::run_step(&step(&n, 3_000, true), &live.ctx(admin_cookie, del)).await;
    if deleted.as_ref().map_or(true, |o| o.response.status != 202) {
        // The delete step failed: make sure no test document is left behind on the server.
        let again = live.call("DELETE", &doc_path, None).await;
        eprintln!("deleted again {n}: status {}", again.status);
    }
    live.call("GET", "/api/method/logout", None).await;

    let updated = updated.unwrap();
    assert_eq!(updated.response.status, 200);
    assert_notify_update(&updated.events, &n);

    let guest = guest.unwrap();
    assert_eq!(guest.response.status, 200);
    assert_eq!(
        guest.events,
        Vec::<Value>::new(),
        "Guest must not receive KT Simple events"
    );

    let deleted = deleted.unwrap();
    assert_eq!(deleted.response.status, 202);
    assert_notify_update(&deleted.events, &n);
}
