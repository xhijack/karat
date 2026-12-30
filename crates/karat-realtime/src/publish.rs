//! Realtime publisher of the web process (FR-RT-3, FR-RT-4; M4-D10): the counterpart of `frappe/realtime/__init__.py`
//! `publish_realtime` (30-90), `flush_realtime_log` (93-99), and `emit_via_redis` (106-122).
//!
//! - [`resolve`]: steps 1-4 of `publish_realtime` (resolution of event, `message`, and room) are computed at call time
//!   with the session user of the request (`msgprint` without `user` uses the `frappe.session.user` of that moment).
//! - [`RedisSink`]: implementation of `karat_http::bridge::RealtimeSink`. `PublishMode::Now` publishes at once (it is
//!   still sent when the transaction is rolled back later); `PublishMode::AfterCommit` is queued in the transaction
//!   `ctx.db` as `AfterCommit::Realtime` with the resolved room, then published by the after-commit runner of
//!   `karat-http` (flush per commit and at the end of the request; the `_realtime_log` dedup is there).
//! - [`encode_event`]: payload `frappe.as_json({"event", "message", "room", "namespace"})` (`sort_keys=True`) that the
//!   realtime server reads through `JSON.parse`, so keys are sorted at every level and numbers follow JS semantics
//!   ([`canonical_message`]).
//!
//! The Redis channel is `<db_name>|events` (M4-D10), not the global `events` of upstream: all Karat instances on this
//! server share Redis 6320 and name their site `karat.localhost` (realtime.md pitfall 19), the same as the invalidation
//! channel `<db_name>|karat:invalidate`. Redis URL = `redis_queue` of the site config
//! (`get_redis_connection_without_auth`). Connection errors are swallowed
//! (`suppress(redis.exceptions.ConnectionError)`): the event is lost, the request still succeeds.

use karat_core::after_commit::{AfterCommit, Realtime};
use karat_core::cache::CacheBackend;
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, Site};
use karat_db::cache::RedisBackend;
use karat_http::bridge::RealtimeSink;
use serde_json::{Map, Number, Value as Json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Suffix of the event channel (`r.publish("events", ...)`); the full channel is [`events_channel`].
pub const EVENTS_SUFFIX: &str = "|events";

/// Upstream default of `redis_queue` (`config.py:_apply_common_env_overrides`) when the site config does not name it.
const DEFAULT_REDIS_QUEUE: &str = "redis://127.0.0.1:11311";

/// Redis channel of realtime events for the DB `db_name`.
pub fn events_channel(db_name: &str) -> String {
    format!("{db_name}{EVENTS_SUFFIX}")
}

/// `get_doctype_room(doctype)`.
pub fn doctype_room(doctype: &str) -> String {
    format!("doctype:{doctype}")
}

/// `get_doc_room(doctype, docname)` (`cstr(docname)`).
pub fn doc_room(doctype: &str, docname: &str) -> String {
    format!("doc:{doctype}/{docname}")
}

/// `get_user_room(user)`.
pub fn user_room(user: &str) -> String {
    format!("user:{user}")
}

/// `get_task_progress_room(task_id)`.
pub fn task_progress_room(task_id: &str) -> String {
    format!("task_progress:{task_id}")
}

/// `get_site_room()`: System Users of this site.
pub const SITE_ROOM: &str = "all";
/// `get_website_room()`.
pub const WEBSITE_ROOM: &str = "website";

/// Result of resolving `publish_realtime`: the arguments of `emit_via_redis` and whether it is deferred until commit.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub event: String,
    pub message: Json,
    pub room: String,
    pub after_commit: bool,
}

impl Resolved {
    /// After-commit queue item with a resolved room (`params = [event, message, room]`).
    pub fn into_item(self) -> Realtime {
        Realtime {
            event: self.event,
            message: self.message,
            room: Some(self.room),
            user: None,
            doctype: None,
            docname: None,
        }
    }
}

fn truthy(s: &Option<String>) -> bool {
    s.as_deref().is_some_and(|s| !s.is_empty())
}

/// Python f-string for the value of `message.get("doctype")` (`None` -> `"None"`).
fn py_format(v: Option<&Json>) -> String {
    match v {
        None | Some(Json::Null) => "None".to_owned(),
        Some(Json::String(s)) => s.clone(),
        Some(Json::Bool(true)) => "True".to_owned(),
        Some(Json::Bool(false)) => "False".to_owned(),
        Some(other) => other.to_string(),
    }
}

/// Steps 1-4 of `publish_realtime(event, message, room, user, doctype, docname, task_id, after_commit)`
/// (`realtime/__init__.py` 51-79). `frappe.local.task_id` is always `None` in the web process (`__init__.py:197`), so
/// `task_id` only comes from the argument.
pub fn resolve(msg: RealtimeMsg, mode: PublishMode, session_user: &str) -> Resolved {
    let RealtimeMsg {
        event,
        message,
        mut room,
        mut user,
        mut doctype,
        docname,
        task_id,
    } = msg;
    let mut message = message.unwrap_or_else(|| Json::Object(Map::new()));
    let mut after_commit = mode == PublishMode::AfterCommit;
    let event = match event {
        None if truthy(&task_id) => "task_progress".to_owned(),
        None => "global".to_owned(),
        Some(e) => {
            if e == "msgprint" && !truthy(&user) {
                user = Some(session_user.to_owned());
            } else if e == "list_update" {
                // `doctype = doctype or message.get("doctype")`; the room argument is overwritten.
                if !truthy(&doctype) {
                    doctype = Some(py_format(message.get("doctype")));
                }
                room = Some(doctype_room(doctype.as_deref().unwrap_or("None")));
            } else if e == "docinfo_update" {
                let dt = doctype.as_deref().unwrap_or("None");
                room = Some(doc_room(dt, docname.as_deref().unwrap_or("")));
            }
            e
        }
    };
    let room = match room.filter(|r| !r.is_empty()) {
        Some(r) => r,
        None => match (
            task_id.filter(|t| !t.is_empty()),
            user.filter(|u| !u.is_empty()),
        ) {
            (Some(task_id), _) => {
                after_commit = false;
                if let Json::Object(m) = &mut message
                    && !m.contains_key("task_id")
                {
                    m.insert("task_id".to_owned(), Json::String(task_id.clone()));
                }
                task_progress_room(&task_id)
            }
            (None, Some(user)) => user_room(&user),
            (None, None) => match (doctype.filter(|d| !d.is_empty()), docname) {
                (Some(dt), Some(dn)) if !dn.is_empty() => doc_room(&dt, &dn),
                _ => SITE_ROOM.to_owned(),
            },
        },
    };
    Resolved {
        event,
        message,
        room,
        after_commit,
    }
}

/// Room of a queue item that was pushed directly without resolution (`room: None`): the rules of [`resolve`] without a
/// session user (only `msgprint` without `user` needs one; such a caller must go through
/// `karat_http::bridge::publish_realtime`).
pub fn item_room(item: &Realtime) -> String {
    if let Some(room) = item.room.as_ref().filter(|r| !r.is_empty()) {
        return room.clone();
    }
    let msg = RealtimeMsg {
        event: Some(item.event.clone()),
        message: Some(item.message.clone()),
        room: None,
        user: item.user.clone(),
        doctype: item.doctype.clone(),
        docname: item.docname.clone(),
        task_id: None,
    };
    resolve(msg, PublishMode::AfterCommit, "").room
}

/// Limit of integers that are exact in a JS `Number` (2^53).
const JS_SAFE: u64 = 1 << 53;
/// `Number.prototype.toString` uses exponent notation from 1e21 on.
const JS_EXP: f64 = 1e21;

/// A number after `JSON.parse` + `JSON.stringify` in Node: every number becomes a double; whole numbers below 1e21 show
/// without a fraction (`1.0` -> `1`, `-0.0` -> `0`), integers above 2^53 lose precision.
fn js_number(n: &Number) -> Number {
    if let Some(i) = n.as_i64() {
        if i.unsigned_abs() <= JS_SAFE {
            return Number::from(i);
        }
    } else if let Some(u) = n.as_u64()
        && u <= JS_SAFE
    {
        return Number::from(u);
    }
    let Some(f) = n.as_f64() else {
        return n.clone();
    };
    if f.fract() == 0.0 && f.abs() < JS_EXP {
        if f >= i64::MIN as f64 && f < i64::MAX as f64 {
            return Number::from(f as i64);
        }
        if f >= 0.0 && f < u64::MAX as f64 {
            return Number::from(f as u64);
        }
    }
    Number::from_f64(f).unwrap_or_else(|| n.clone())
}

/// `frappe.as_json(message)` (`sort_keys=True`) and then `JSON.parse` in the realtime server: object keys sorted at
/// every level (Unicode code order, the same as Python `sorted` on `str`), numbers follow [`js_number`].
pub fn canonical_message(v: &Json) -> Json {
    match v {
        Json::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            let mut out = Map::with_capacity(m.len());
            for k in keys {
                if let Some(val) = m.get(k) {
                    out.insert(k.clone(), canonical_message(val));
                }
            }
            Json::Object(out)
        }
        Json::Array(a) => Json::Array(a.iter().map(canonical_message).collect()),
        Json::Number(n) => Json::Number(js_number(n)),
        other => other.clone(),
    }
}

/// Event channel payload: `{"event", "message", "namespace", "room"}` sorted (`as_json(sort_keys=True)`).
pub fn encode_event(event: &str, message: &Json, room: &str, namespace: &str) -> String {
    let mut m = Map::new();
    m.insert("event".to_owned(), Json::String(event.to_owned()));
    m.insert("message".to_owned(), canonical_message(message));
    m.insert("namespace".to_owned(), Json::String(namespace.to_owned()));
    m.insert("room".to_owned(), Json::String(room.to_owned()));
    Json::Object(m).to_string()
}

/// Redis `RealtimeSink` (`karat-cli` registers it through `Registry::realtime_sink`). One Redis command client per
/// `redis_queue` URL per process, created on the first publish (inside the tokio runtime).
#[derive(Default)]
pub struct RedisSink {
    backends: Mutex<HashMap<String, Arc<RedisBackend>>>,
}

impl std::fmt::Debug for RedisSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RedisSink").finish_non_exhaustive()
    }
}

impl RedisSink {
    fn backend(&self, url: &str) -> Arc<RedisBackend> {
        let mut map = match self.backends.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        map.entry(url.to_owned())
            .or_insert_with(|| Arc::new(RedisBackend::new(url)))
            .clone()
    }

    /// `emit_via_redis(event, message, room)`: `PUBLISH <db>|events <payload>` to the site's `redis_queue`; errors are
    /// swallowed.
    pub async fn emit_via_redis(&self, site: &Site, event: &str, message: &Json, room: &str) {
        let url = site
            .config
            .str("redis_queue")
            .unwrap_or(DEFAULT_REDIS_QUEUE);
        let backend = self.backend(url);
        let channel = events_channel(site.cache.db_name());
        let payload = encode_event(event, message, room, &site.name);
        if let Err(e) = backend.publish(&channel, &payload).await {
            tracing::debug!(%channel, %event, %room, error = %e, "realtime publish failed; event dropped");
        }
    }
}

impl RealtimeSink for RedisSink {
    fn publish<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        msg: RealtimeMsg,
        mode: PublishMode,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let resolved = resolve(msg, mode, &ctx.user);
            if resolved.after_commit {
                ctx.db
                    .after_commit(AfterCommit::Realtime(resolved.into_item()));
            } else {
                let site = ctx.site.clone();
                self.emit_via_redis(&site, &resolved.event, &resolved.message, &resolved.room)
                    .await;
            }
        })
    }

    fn emit<'a>(&'a self, site: &'a Site, item: Realtime) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let room = item_room(&item);
            self.emit_via_redis(site, &item.event, &item.message, &room)
                .await;
        })
    }
}

/// [`RedisSink`] for `Registry::realtime_sink` (`karat-cli`).
pub fn redis_sink() -> Arc<dyn RealtimeSink> {
    Arc::new(RedisSink::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn r(msg: RealtimeMsg, mode: PublishMode) -> Resolved {
        resolve(msg, mode, "u@example.com")
    }

    /// Every branch of steps 1-4 of `publish_realtime` (realtime.md 2.1).
    #[test]
    fn room_resolution_per_branch() {
        // message None -> {}, event None -> global, empty room -> all.
        let x = r(RealtimeMsg::default(), PublishMode::Now);
        assert_eq!(
            (
                x.event.as_str(),
                &x.message,
                x.room.as_str(),
                x.after_commit
            ),
            ("global", &json!({}), "all", false)
        );
        // event None + task_id -> task_progress, after_commit forced to False, task_id inserted.
        let x = r(
            RealtimeMsg {
                message: Some(json!({"progress": 1})),
                ..RealtimeMsg::default()
            }
            .task_id("t1"),
            PublishMode::AfterCommit,
        );
        assert_eq!(x.event, "task_progress");
        assert_eq!(x.room, "task_progress:t1");
        assert!(!x.after_commit);
        assert_eq!(x.message, json!({"progress": 1, "task_id": "t1"}));
        // A task_id already in the message is not overwritten.
        let x = r(
            RealtimeMsg::new("x", json!({"task_id": "lama"})).task_id("t2"),
            PublishMode::Now,
        );
        assert_eq!(x.message, json!({"task_id": "lama"}));
        // msgprint without user -> session user.
        let x = r(RealtimeMsg::new("msgprint", json!({})), PublishMode::Now);
        assert_eq!(x.room, "user:u@example.com");
        let x = r(
            RealtimeMsg::new("msgprint", json!({})).user("lain@example.com"),
            PublishMode::Now,
        );
        assert_eq!(x.room, "user:lain@example.com");
        // list_update: doctype from the message, the room argument is overwritten.
        let x = r(
            RealtimeMsg::new("list_update", json!({"doctype": "KT Simple", "name": "a"})).room("x"),
            PublishMode::AfterCommit,
        );
        assert_eq!(
            (x.room.as_str(), x.after_commit),
            ("doctype:KT Simple", true)
        );
        let x = r(
            RealtimeMsg::new("list_update", json!({})).doctype("File"),
            PublishMode::AfterCommit,
        );
        assert_eq!(x.room, "doctype:File");
        let x = r(RealtimeMsg::new("list_update", json!({})), PublishMode::Now);
        assert_eq!(x.room, "doctype:None");
        // docinfo_update: the document room, overwrites the room argument.
        let x = r(
            RealtimeMsg::new("docinfo_update", json!({}))
                .doc("KT Simple", "a")
                .room("x"),
            PublishMode::AfterCommit,
        );
        assert_eq!(x.room, "doc:KT Simple/a");
        // An explicit room wins over user and doc.
        let x = r(
            RealtimeMsg::new("e", json!({}))
                .room("website")
                .user("v")
                .doc("A", "b"),
            PublishMode::Now,
        );
        assert_eq!(x.room, "website");
        // user, then doctype+docname, a falsy name falls through to all.
        let x = r(
            RealtimeMsg::new("e", json!({})).user("v").doc("A", "b"),
            PublishMode::Now,
        );
        assert_eq!(x.room, "user:v");
        let x = r(
            RealtimeMsg::new("e", json!({})).doc("A", "b"),
            PublishMode::Now,
        );
        assert_eq!(x.room, "doc:A/b");
        let x = r(
            RealtimeMsg::new("e", json!({})).doc("A", ""),
            PublishMode::Now,
        );
        assert_eq!(x.room, "all");
        let x = r(
            RealtimeMsg::new("e", json!({})).doctype("A"),
            PublishMode::Now,
        );
        assert_eq!(x.room, "all");
    }

    #[test]
    fn item_without_room_resolved_on_emit() {
        let item = Realtime {
            event: "doc_update".into(),
            message: json!({}),
            room: None,
            user: None,
            doctype: Some("KT Simple".into()),
            docname: Some("a".into()),
        };
        assert_eq!(item_room(&item), "doc:KT Simple/a");
        let item = Realtime {
            event: "list_update".into(),
            message: json!({"doctype": "KT Simple"}),
            doctype: None,
            docname: None,
            ..item
        };
        assert_eq!(item_room(&item), "doctype:KT Simple");
        let item = Realtime {
            room: Some("user:x".into()),
            ..item
        };
        assert_eq!(item_room(&item), "user:x");
    }

    /// `as_json(sort_keys=True)` + Node `JSON.parse`/`JSON.stringify` (realtime.md pitfall 9).
    #[test]
    fn canonical_message_sorted_keys_js_numbers() {
        let v = json!({
            "name": "a",
            "doc": {"z": 1, "__unsaved": 1, "a": [{"y": 2.0, "b": -0.0}]},
            "big": 9_007_199_254_740_993_u64,
            "f": 1.5,
            "e": 1e300,
        });
        let c = canonical_message(&v);
        assert_eq!(
            c.to_string(),
            r#"{"big":9007199254740992,"doc":{"__unsaved":1,"a":[{"b":0,"y":2}],"z":1},"e":1e+300,"f":1.5,"name":"a"}"#
        );
        assert_eq!(canonical_message(&json!(-3)), json!(-3));
        assert_eq!(
            canonical_message(&json!(i64::MIN)).to_string(),
            "-9223372036854775808"
        );
    }

    #[test]
    fn sorted_payload_and_channel_per_db() {
        assert_eq!(events_channel("karat_x"), "karat_x|events");
        assert_eq!(
            encode_event(
                "list_update",
                &json!({"user": "u", "doctype": "D", "name": "n"}),
                "doctype:D",
                "karat.localhost"
            ),
            r#"{"event":"list_update","message":{"doctype":"D","name":"n","user":"u"},"namespace":"karat.localhost","room":"doctype:D"}"#
        );
        assert_eq!(
            (
                doctype_room("A"),
                doc_room("A", "b"),
                user_room("u"),
                task_progress_room("t")
            ),
            (
                "doctype:A".to_owned(),
                "doc:A/b".to_owned(),
                "user:u".to_owned(),
                "task_progress:t".to_owned()
            )
        );
    }
}
