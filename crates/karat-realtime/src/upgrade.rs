//! Keeps a polling request and the websocket upgrade of the same engine.io session in order.
//!
//! `engineioxide` 0.18.1 (`transport/polling.rs:polling_req`) reads the upgrade flag of the session and then tries its
//! lock. When an upgrade sets the flag and takes the lock in between, the only polling request of the client counts as
//! a second one: the session is closed and the client gets 400 (Totodore/socketioxide issue 854). Node handles both
//! requests on one thread. Here an upgrade first waits for the polling requests that are about to take the lock, and
//! polling requests that come after it get the same noop packet as during an upgrade. This module can go once the
//! library has the fix.

use axum::body::Body;
use axum::extract::Request;
use http::{HeaderValue, Method, Response, header::CONTENT_TYPE};
use std::collections::HashMap;
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::Poll;
use std::time::Duration;

/// How long polling requests are answered here after the upgrade request: enough for the library to mark the session
/// as upgrading. After that the library answers them itself.
const UPGRADE_START: Duration = Duration::from_secs(1);

/// Length of an engine.io session id. Others are rejected by the library.
const SID_LEN: usize = 16;

/// The sessions with a request at the critical point.
#[derive(Clone, Default)]
pub(crate) struct Upgrades(Arc<Mutex<HashMap<String, Session>>>);

#[derive(Default)]
struct Session {
    /// Polling requests that have not tried the lock yet.
    entering: usize,
    upgrading: bool,
}

/// A polling request that has not tried the lock yet.
struct Entering<'a> {
    upgrades: &'a Upgrades,
    sid: &'a str,
}

impl Drop for Entering<'_> {
    fn drop(&mut self) {
        self.upgrades.update(self.sid, |s| s.entering -= 1);
    }
}

impl Upgrades {
    /// Runs the request `req` of the library service `serve` in the right order.
    pub(crate) async fn run<F>(&self, req: Request, serve: impl FnOnce(Request) -> F) -> F::Output
    where
        F: Future<Output = Response<Body>>,
    {
        let Some((sid, websocket)) = session_request(&req) else {
            return serve(req).await;
        };
        if websocket {
            self.start(&sid).await;
            return serve(req).await;
        }
        let Some(entering) = self.enter(&sid) else {
            return noop();
        };
        let mut response = pin!(serve(req));
        // The library reaches the lock in the first poll: nothing before it waits.
        let first = std::future::poll_fn(|cx| Poll::Ready(response.as_mut().poll(cx))).await;
        drop(entering);
        match first {
            Poll::Ready(response) => response,
            Poll::Pending => response.await,
        }
    }

    /// `None` when an upgrade of the session has started.
    fn enter<'a>(&'a self, sid: &'a str) -> Option<Entering<'a>> {
        let entered = self.update(sid, |s| {
            if !s.upgrading {
                s.entering += 1;
            }
            !s.upgrading
        });
        // Not `then_some`: a guard that is dropped at once would count one request too few.
        entered.then(|| Entering {
            upgrades: self,
            sid,
        })
    }

    /// From now on polling requests of the session are answered here; returns when the earlier ones are past the lock.
    async fn start(&self, sid: &str) {
        self.update(sid, |s| s.upgrading = true);
        let (upgrades, session) = (self.clone(), sid.to_owned());
        tokio::spawn(async move {
            tokio::time::sleep(UPGRADE_START).await;
            upgrades.update(&session, |s| s.upgrading = false);
        });
        while self.update(sid, |s| s.entering > 0) {
            tokio::task::yield_now().await;
        }
    }

    /// Changes the session, and forgets it when nothing is going on.
    fn update<T>(&self, sid: &str, change: impl FnOnce(&mut Session) -> T) -> T {
        let mut sessions = self.lock();
        let session = sessions.entry(sid.to_owned()).or_default();
        let result = change(session);
        if session.entering == 0 && !session.upgrading {
            sessions.remove(sid);
        }
        result
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Session>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Session id of a long poll (`false`) or of a websocket upgrade (`true`); `None` for every other request.
fn session_request(req: &Request) -> Option<(String, bool)> {
    if req.method() != Method::GET {
        return None;
    }
    let query = req.uri().query()?;
    let value = |key: &str| {
        query
            .split('&')
            .find_map(|pair| pair.strip_prefix(key)?.strip_prefix('='))
    };
    let sid = value("sid").filter(|sid| sid.len() == SID_LEN)?;
    match value("transport")? {
        "polling" => Some((sid.to_owned(), false)),
        "websocket" => Some((sid.to_owned(), true)),
        _ => None,
    }
}

/// The answer of the library to a polling request during an upgrade.
fn noop() -> Response<Body> {
    let mut response = Response::new(Body::from("6"));
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=UTF-8"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use tokio::sync::Notify;

    const SID: &str = "3BX1J8Tls1130ysv";

    fn get(query: &str) -> Request {
        let uri = format!("/socket.io/?EIO=4&{query}");
        Request::builder().uri(uri).body(Body::empty()).unwrap()
    }

    fn poll() -> Request {
        get(&format!("transport=polling&t=83071r64&sid={SID}"))
    }

    fn websocket() -> Request {
        get(&format!("transport=websocket&sid={SID}"))
    }

    async fn body(response: Response<Body>) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), 64).await;
        String::from_utf8(bytes.unwrap().to_vec()).unwrap()
    }

    fn answer(text: &'static str) -> Response<Body> {
        Response::new(Body::from(text))
    }

    #[test]
    fn requests_of_a_session() {
        assert_eq!(session_request(&poll()), Some((SID.to_owned(), false)));
        assert_eq!(session_request(&websocket()), Some((SID.to_owned(), true)));
        let others = [
            "transport=polling".to_owned(),
            "transport=websocket".to_owned(),
            "transport=polling&sid=short".to_owned(),
            format!("transport=other&sid={SID}"),
            format!("sid={SID}"),
        ];
        for query in others {
            assert_eq!(session_request(&get(&query)), None, "{query}");
        }
        let mut post = poll();
        *post.method_mut() = Method::POST;
        assert_eq!(session_request(&post), None);
    }

    /// The upgrade reaches the library only after the earlier polling request is past its first poll, and does not
    /// wait for its answer.
    #[tokio::test]
    async fn upgrade_waits_for_an_earlier_poll_to_reach_the_lock() {
        let upgrades = Upgrades::default();
        let entering = upgrades.enter(SID).unwrap();
        let steps = AtomicU32::new(0);
        let mut upgrade = pin!(upgrades.run(websocket(), |_| async {
            steps.fetch_add(1, Ordering::SeqCst);
            answer("upgraded")
        }));
        for _ in 0..20 {
            assert!(poll_once(upgrade.as_mut()).await.is_pending());
        }
        assert_eq!(steps.load(Ordering::SeqCst), 0);
        drop(entering);
        assert_eq!(body(upgrade.await).await, "upgraded");

        // A long poll that waits for a packet does not hold the upgrade back.
        let upgrades = Upgrades::default();
        let packet = Notify::new();
        let mut waiting = pin!(upgrades.run(poll(), |_| async {
            packet.notified().await;
            answer("packet")
        }));
        assert!(poll_once(waiting.as_mut()).await.is_pending());
        let upgraded = upgrades.run(websocket(), |_| async { answer("upgraded") });
        assert_eq!(body(upgraded.await).await, "upgraded");
        packet.notify_one();
        assert_eq!(body(waiting.await).await, "packet");
    }

    /// After the upgrade request, polling requests get a noop without reaching the library, for a short time.
    #[tokio::test]
    async fn poll_after_an_upgrade_gets_a_noop() {
        let upgrades = Upgrades::default();
        let upgraded = upgrades.run(websocket(), |_| async { answer("upgraded") });
        assert_eq!(body(upgraded.await).await, "upgraded");
        let response = upgrades
            .run(poll(), |_| async { panic!("reached the library") })
            .await;
        assert_eq!(
            response.headers()[CONTENT_TYPE],
            "text/plain; charset=UTF-8"
        );
        assert_eq!(body(response).await, "6");

        let other = get("transport=polling&sid=N3bAbgLHEaEiW2oc");
        let response = upgrades.run(other, |_| async { answer("other session") });
        assert_eq!(body(response.await).await, "other session");

        while !upgrades.lock().is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let response = upgrades.run(poll(), |_| async { answer("library") });
        assert_eq!(body(response.await).await, "library");
        assert!(upgrades.lock().is_empty());
    }

    /// Polls `future` once.
    async fn poll_once<F: Future>(mut future: std::pin::Pin<&mut F>) -> Poll<F::Output> {
        std::future::poll_fn(|cx| Poll::Ready(future.as_mut().poll(cx))).await
    }
}
