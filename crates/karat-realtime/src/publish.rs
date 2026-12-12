//! Penerbit realtime proses web (FR-RT-3, FR-RT-4; M4-D10): padanan `frappe/realtime/__init__.py`
//! `publish_realtime` (30-90), `flush_realtime_log` (93-99), dan `emit_via_redis` (106-122).
//!
//! - [`resolve`]: langkah 1-4 `publish_realtime` (resolusi event, `message`, dan room) dihitung saat dipanggil dengan
//!   session user request (`msgprint` tanpa `user` memakai `frappe.session.user` saat itu).
//! - [`RedisSink`]: implementasi `karat_http::bridge::RealtimeSink`. `PublishMode::Now` terbit seketika (tetap terkirim
//!   walau transaksi nanti di-rollback); `PublishMode::AfterCommit` diantre di transaksi `ctx.db` sebagai
//!   `AfterCommit::Realtime` dengan room teresolusi, lalu diterbitkan runner after-commit `karat-http` (flush per
//!   commit dan akhir request; dedup `_realtime_log` di sana).
//! - [`encode_event`]: payload `frappe.as_json({"event", "message", "room", "namespace"})` (`sort_keys=True`) yang
//!   dibaca server realtime lewat `JSON.parse`, jadi key terurut di setiap level dan angka mengikuti semantik JS
//!   ([`canonical_message`]).
//!
//! Kanal Redis `<db_name>|events` (M4-D10), bukan `events` global upstream: semua instans Karat di server ini berbagi
//! Redis 6320 dan menamai site-nya `karat.localhost` (realtime.md jebakan 19), sama dengan kanal invalidasi
//! `<db_name>|karat:invalidate`. URL Redis = `redis_queue` config site (`get_redis_connection_without_auth`).
//! Galat koneksi ditelan (`suppress(redis.exceptions.ConnectionError)`): event hilang, request tetap sukses.

use karat_core::after_commit::{AfterCommit, Realtime};
use karat_core::cache::CacheBackend;
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, Site};
use karat_db::cache::RedisBackend;
use karat_http::bridge::RealtimeSink;
use serde_json::{Map, Number, Value as Json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Akhiran kanal event (`r.publish("events", ...)`); kanal lengkap [`events_channel`].
pub const EVENTS_SUFFIX: &str = "|events";

/// Default `redis_queue` upstream (`config.py:_apply_common_env_overrides`) bila config site tidak menyebutnya.
const DEFAULT_REDIS_QUEUE: &str = "redis://127.0.0.1:11311";

/// Kanal Redis event realtime untuk DB `db_name`.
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

/// `get_site_room()`: System User site ini.
pub const SITE_ROOM: &str = "all";
/// `get_website_room()`.
pub const WEBSITE_ROOM: &str = "website";

/// Hasil resolusi `publish_realtime`: argumen `emit_via_redis` dan apakah ditunda sampai commit.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub event: String,
    pub message: Json,
    pub room: String,
    pub after_commit: bool,
}

impl Resolved {
    /// Item antrean after-commit dengan room teresolusi (`params = [event, message, room]`).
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

/// f-string Python untuk nilai `message.get("doctype")` (`None` -> `"None"`).
fn py_format(v: Option<&Json>) -> String {
    match v {
        None | Some(Json::Null) => "None".to_owned(),
        Some(Json::String(s)) => s.clone(),
        Some(Json::Bool(true)) => "True".to_owned(),
        Some(Json::Bool(false)) => "False".to_owned(),
        Some(other) => other.to_string(),
    }
}

/// Langkah 1-4 `publish_realtime(event, message, room, user, doctype, docname, task_id, after_commit)`
/// (`realtime/__init__.py` 51-79). `frappe.local.task_id` selalu `None` di proses web (`__init__.py:197`), jadi
/// `task_id` hanya dari argumen.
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
                // `doctype = doctype or message.get("doctype")`; room argumen ditimpa.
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

/// Room item antrean yang didorong langsung tanpa resolusi (`room: None`): aturan [`resolve`] tanpa session user
/// (hanya `msgprint` tanpa `user` yang membutuhkannya; pemanggil seperti itu wajib lewat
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

/// Batas bilangan bulat yang tepat di `Number` JS (2^53).
const JS_SAFE: u64 = 1 << 53;
/// `Number.prototype.toString` memakai notasi eksponen mulai 1e21.
const JS_EXP: f64 = 1e21;

/// Angka setelah `JSON.parse` + `JSON.stringify` Node: semua angka menjadi double; yang bulat dan di bawah 1e21 tampil
/// tanpa pecahan (`1.0` -> `1`, `-0.0` -> `0`), bilangan bulat di atas 2^53 kehilangan presisi.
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

/// `frappe.as_json(message)` (`sort_keys=True`) lalu `JSON.parse` di server realtime: key objek terurut di setiap
/// level (urutan kode Unicode, sama dengan `sorted` Python atas `str`), angka mengikuti [`js_number`].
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

/// Payload kanal event: `{"event", "message", "namespace", "room"}` terurut (`as_json(sort_keys=True)`).
pub fn encode_event(event: &str, message: &Json, room: &str, namespace: &str) -> String {
    let mut m = Map::new();
    m.insert("event".to_owned(), Json::String(event.to_owned()));
    m.insert("message".to_owned(), canonical_message(message));
    m.insert("namespace".to_owned(), Json::String(namespace.to_owned()));
    m.insert("room".to_owned(), Json::String(room.to_owned()));
    Json::Object(m).to_string()
}

/// `RealtimeSink` Redis (didaftarkan `karat-cli` lewat `Registry::realtime_sink`). Satu klien perintah Redis per URL
/// `redis_queue` per proses, dibuat saat publish pertama (di dalam runtime tokio).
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

    /// `emit_via_redis(event, message, room)`: `PUBLISH <db>|events <payload>` ke `redis_queue` site; galat ditelan.
    pub async fn emit_via_redis(&self, site: &Site, event: &str, message: &Json, room: &str) {
        let url = site
            .config
            .str("redis_queue")
            .unwrap_or(DEFAULT_REDIS_QUEUE);
        let backend = self.backend(url);
        let channel = events_channel(site.cache.db_name());
        let payload = encode_event(event, message, room, &site.name);
        if let Err(e) = backend.publish(&channel, &payload).await {
            tracing::debug!(%channel, %event, %room, error = %e, "publish realtime gagal; event dibuang");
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

/// [`RedisSink`] untuk `Registry::realtime_sink` (`karat-cli`).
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

    /// Setiap cabang langkah 1-4 `publish_realtime` (realtime.md 2.1).
    #[test]
    fn resolusi_room_per_cabang() {
        // message None -> {}, event None -> global, room kosong -> all.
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
        // event None + task_id -> task_progress, after_commit dipaksa False, task_id disisipkan.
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
        // task_id yang sudah ada di message tidak ditimpa.
        let x = r(
            RealtimeMsg::new("x", json!({"task_id": "lama"})).task_id("t2"),
            PublishMode::Now,
        );
        assert_eq!(x.message, json!({"task_id": "lama"}));
        // msgprint tanpa user -> session user.
        let x = r(RealtimeMsg::new("msgprint", json!({})), PublishMode::Now);
        assert_eq!(x.room, "user:u@example.com");
        let x = r(
            RealtimeMsg::new("msgprint", json!({})).user("lain@example.com"),
            PublishMode::Now,
        );
        assert_eq!(x.room, "user:lain@example.com");
        // list_update: doctype dari message, room argumen ditimpa.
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
        // docinfo_update: room dokumen, menimpa room argumen.
        let x = r(
            RealtimeMsg::new("docinfo_update", json!({}))
                .doc("KT Simple", "a")
                .room("x"),
            PublishMode::AfterCommit,
        );
        assert_eq!(x.room, "doc:KT Simple/a");
        // room eksplisit menang atas user dan doc.
        let x = r(
            RealtimeMsg::new("e", json!({}))
                .room("website")
                .user("v")
                .doc("A", "b"),
            PublishMode::Now,
        );
        assert_eq!(x.room, "website");
        // user lalu doctype+docname, nama falsy jatuh ke all.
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
    fn item_tanpa_room_diresolusi_saat_emit() {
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

    /// `as_json(sort_keys=True)` + `JSON.parse`/`JSON.stringify` Node (realtime.md jebakan 9).
    #[test]
    fn pesan_kanonis_key_terurut_angka_js() {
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
    fn payload_terurut_dan_kanal_per_db() {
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
