//! Event subscriber bridge per process (FR-RT-3, M4-D10): the counterpart of `realtime/index.js` 72-88
//! (`subscriber.subscribe("events", ...)` and then `io.of("/" + namespace).to(room).emit(event, message)`).
//!
//! One `PSUBSCRIBE *|events` subscription to the `redis_queue` of the common config
//! (`node_utils.js:get_redis_subscriber` reads `common_site_config.json`), through [`karat_db::cache::pubsub`]. The
//! channel is `<db_name>|events` (not the global `events`): all Karat instances on this server share Redis 6320 and
//! name their site `karat.localhost` (realtime.md pitfall 19), so a message is only passed on to a namespace
//! `/<namespace>` that exists in this process and whose site uses the DB `<db_name>`. A message without a room
//! (`if (message.room)` falsy) goes to all namespaces of sites with the same DB (Node: all child namespaces). Messages
//! stay in order (one consumer); messages while Redis is disconnected are lost, the same as Node.

use crate::publish::EVENTS_SUFFIX;
use karat_db::cache::pubsub::{PatternSubscriber, PubMessage, psubscribe};
use karat_http::AppState;
use serde_json::Value as Json;
use socketioxide::SocketIo;

/// Subscription pattern.
pub const EVENTS_PATTERN: &str = "*|events";

/// An event channel message that has been read.
#[derive(Debug, Clone, PartialEq)]
pub struct EventMsg {
    pub db: String,
    pub event: String,
    pub message: Json,
    /// None: `room` is falsy (absent, `null`, or empty).
    pub room: Option<String>,
    pub namespace: String,
}

/// `JSON.parse(message)` of a message on the channel `<db>|events`. None when the channel or contents are not
/// recognised (Node throws and the message is lost).
pub fn parse_event(channel: &str, payload: &[u8]) -> Option<EventMsg> {
    let db = channel.strip_suffix(EVENTS_SUFFIX)?;
    let Json::Object(mut m) = serde_json::from_slice::<Json>(payload).ok()? else {
        return None;
    };
    let event = match m.remove("event")? {
        Json::String(s) => s,
        _ => return None,
    };
    let namespace = match m.remove("namespace") {
        Some(Json::String(s)) => s,
        _ => return None,
    };
    let room = match m.remove("room") {
        Some(Json::String(s)) if !s.is_empty() => Some(s),
        _ => None,
    };
    Some(EventMsg {
        db: db.to_owned(),
        event,
        message: m.remove("message").unwrap_or(Json::Null),
        room,
        namespace,
    })
}

/// Bridge task; stops on drop.
#[derive(Debug)]
pub struct EventBridge {
    sub: PatternSubscriber,
    task: tokio::task::JoinHandle<()>,
}

impl EventBridge {
    /// How many times the subscription has connected (tests wait for it before publishing).
    pub fn connects(&self) -> u64 {
        self.sub.connects()
    }
}

impl Drop for EventBridge {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// `redis_queue` of the common config (the upstream default when absent).
fn common_redis_queue(state: &AppState) -> String {
    state
        .sites
        .common_config()
        .ok()
        .and_then(|c| c.str("redis_queue").map(str::to_owned))
        .unwrap_or_else(|| "redis://127.0.0.1:11311".to_owned())
}

/// Start the bridge for `io` (must be inside the tokio runtime).
pub fn start(io: SocketIo, state: AppState) -> EventBridge {
    let url = common_redis_queue(&state);
    let tag = format!("events-{}", std::process::id());
    let (sub, mut rx) = psubscribe(&url, EVENTS_PATTERN, &tag);
    let task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            dispatch(&io, &state, msg).await;
        }
    });
    EventBridge { sub, task }
}

/// Namespaces `/<site>` that belong to the DB `db`: the site is in the registry of this process and has the same
/// `db_name`.
async fn site_uses_db(state: &AppState, site: &str, db: &str) -> bool {
    if !karat_http::site::is_valid_site_name(site) || !state.sites.exists(site) {
        return false;
    }
    match state.sites.get(site).await {
        Ok(s) => s.cache.db_name() == db,
        Err(_) => false,
    }
}

async fn dispatch(io: &SocketIo, state: &AppState, msg: PubMessage) {
    let Some(ev) = parse_event(&msg.channel, &msg.payload) else {
        tracing::debug!(channel = %msg.channel, "unrecognized realtime event message; dropped");
        return;
    };
    match &ev.room {
        Some(room) => {
            let ns = format!("/{}", ev.namespace);
            let Some(op) = io.of(&ns) else { return };
            if !site_uses_db(state, &ev.namespace, &ev.db).await {
                return;
            }
            if let Err(e) = op.to(room.clone()).emit(&ev.event, &ev.message).await {
                tracing::debug!(error = %e, event = %ev.event, %room, "realtime emit failed");
            }
        }
        None => {
            for op in io.nsps() {
                let path = op.ns_path().to_owned();
                let Some(site) = path.strip_prefix('/').filter(|s| !s.is_empty()) else {
                    continue;
                };
                if !site_uses_db(state, site, &ev.db).await {
                    continue;
                }
                if let Err(e) = op.emit(&ev.event, &ev.message).await {
                    tracing::debug!(error = %e, event = %ev.event, ns = %path, "realtime emit failed");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn read_event_channel_message() {
        let ev = parse_event(
            "karat_x|events",
            br#"{"event":"list_update","message":{"doctype":"D"},"namespace":"karat.localhost","room":"doctype:D"}"#,
        );
        assert_eq!(
            ev,
            Some(EventMsg {
                db: "karat_x".into(),
                event: "list_update".into(),
                message: json!({"doctype": "D"}),
                room: Some("doctype:D".into()),
                namespace: "karat.localhost".into(),
            })
        );
        let ev = parse_event(
            "a|events",
            br#"{"event":"build","message":null,"namespace":"s","room":null}"#,
        );
        assert_eq!(ev.map(|e| e.room), Some(None));
        let ev = parse_event("a|events", br#"{"event":"e","namespace":"s","room":""}"#);
        assert_eq!(ev.map(|e| (e.room, e.message)), Some((None, Json::Null)));
        assert_eq!(
            parse_event("a|lain", br#"{"event":"e","namespace":"s"}"#),
            None
        );
        assert_eq!(parse_event("a|events", b"bukan json"), None);
        assert_eq!(parse_event("a|events", br#"{"namespace":"s"}"#), None);
    }
}
