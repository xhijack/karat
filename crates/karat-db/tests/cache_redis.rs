//! Integration tests of Karat's Redis (docs/m2/decisions.md M2-D1..M2-D4) against a real Redis.
//!
//! Needs `KARAT_TEST_REDIS` (Karat's Redis `redis://127.0.0.1:6320`, exported by the rust stage of `scripts/ci.sh`);
//! without it, tests that need Redis are skipped with a message. Each test uses a random DB/prefix
//! `karat_test_<pid>_<n>|` and deletes its own keys afterwards, also on the failure path through the `A9Keys` guard
//! (rule A9, G3-fix-b). Redis is never FLUSHALLed, and the only connection a test drops is that test's own bus
//! connection (recognised by `lib-ver` in `CLIENT LIST`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::cache::{CacheError, CacheKind, Invalidation, SiteCache};
use karat_db::cache::{BUS_LIB_NAME, CONNECT_TIMEOUT, CacheHub, ping_url};
use serde_json::{Value as Json, json};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn redis_url() -> Option<String> {
    let url = std::env::var("KARAT_TEST_REDIS")
        .ok()
        .filter(|u| !u.is_empty());
    if url.is_none() {
        eprintln!("KARAT_TEST_REDIS is not set, Redis test skipped");
    }
    url
}

static SEQ: AtomicU64 = AtomicU64::new(0);

/// Random DB name per test: key prefix `karat_test_<pid>_<n>|`.
fn test_db() -> String {
    format!(
        "karat_test_{}_{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    )
}

async fn cleanup(cache: &SiteCache) {
    cache.delete_pattern("*").await.unwrap();
}

/// Rule A9 (K-M5-9) on the failure path (proposal G3-fix-b, review G3 section 4.5): on drop, also when a test panics
/// before its normal cleanup, the guard deletes all keys `<prefix>|*` in the Redis at `url` (the pattern of the `Work`
/// guard in `karat-cli/tests/backup_restore.rs`). A new Redis client in its own thread and runtime: the test's client
/// is tied to the test's runtime, and that `current_thread` runtime is blocked until this drop finishes.
pub(crate) struct A9Keys {
    url: String,
    prefix: String,
}

impl A9Keys {
    pub(crate) fn new(url: &str, prefix: &str) -> Self {
        Self {
            url: url.to_owned(),
            prefix: prefix.to_owned(),
        }
    }
}

impl Drop for A9Keys {
    fn drop(&mut self) {
        let (url, prefix) = (self.url.clone(), self.prefix.clone());
        let done = std::thread::spawn(move || -> Result<u64, String> {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?;
            rt.block_on(async {
                let backend: std::sync::Arc<dyn karat_core::cache::CacheBackend> =
                    std::sync::Arc::new(karat_db::cache::RedisBackend::new(&url));
                karat_core::cache::SiteCache::new(backend, &prefix)
                    .delete_pattern("*")
                    .await
                    .map_err(|e| e.to_string())
            })
        })
        .join();
        if !matches!(done, Ok(Ok(_))) {
            eprintln!(
                "A9: Redis keys {}|* were not deleted: {done:?}",
                self.prefix
            );
        }
    }
}

/// Negative test of A9 (proposal G3-fix-b): a test that panics after it wrote keys with a random prefix leaves no keys
/// in the shared Karat Redis if it holds an [`A9Keys`]; without the guard the keys stay behind (proof that this test
/// catches the failure path). The panic happens inside a `current_thread` runtime, the same as `#[tokio::test]`.
#[test]
fn a9_guard_drops_keys_when_test_panics() {
    let Some(url) = std::env::var("KARAT_TEST_REDIS")
        .ok()
        .filter(|u| !u.is_empty())
    else {
        eprintln!("KARAT_TEST_REDIS is not set, A9 test skipped");
        return;
    };
    let on_runtime = |url: String, prefix: String, guarded: bool, panic: bool| {
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                let _a9 = guarded.then(|| A9Keys::new(&url, &prefix));
                let backend: std::sync::Arc<dyn karat_core::cache::CacheBackend> =
                    std::sync::Arc::new(karat_db::cache::RedisBackend::new(&url));
                let cache = karat_core::cache::SiteCache::new(backend, &prefix);
                if panic {
                    assert!(cache.raw_set_nx_ex("a9", "1", 300).await.unwrap());
                    panic!("deliberate panic before the normal cleanup (A9 test)");
                }
                cache
                    .backend()
                    .keys(&format!("{prefix}|*"))
                    .await
                    .unwrap()
                    .len()
            })
        })
        .join()
    };
    for guarded in [true, false] {
        let prefix = format!(
            "karat_test_a9_db_{}_{}",
            std::process::id(),
            u8::from(guarded)
        );
        let died = on_runtime(url.clone(), prefix.clone(), guarded, true);
        assert!(died.is_err(), "the mock test must panic");
        let left = on_runtime(url.clone(), prefix.clone(), false, false).unwrap();
        assert_eq!(left, usize::from(!guarded), "guarded={guarded}");
        drop(A9Keys::new(&url, &prefix));
        assert_eq!(on_runtime(url.clone(), prefix, false, false).unwrap(), 0);
    }
}

/// Wait until `cond` is true (at most 10 seconds).
async fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !cond() {
        assert!(
            Instant::now() < deadline,
            "did not happen within 10 seconds: {what}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn raw(url: &str) -> redis::aio::MultiplexedConnection {
    redis::Client::open(url)
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap()
}

#[tokio::test]
async fn basic_commands_on_real_redis() {
    let Some(url) = redis_url() else { return };
    assert!(ping_url(&url).await.is_ok());
    let hub = CacheHub::new(&url);
    let db = test_db();
    let _a9 = A9Keys::new(&url, &db);
    let c = hub.site_cache(&db);

    // JSON values: key order and int vs float are kept.
    let v = json!({"z": 1, "a": 1.0, "s": "x"});
    c.set("bootinfo_test", &v, None).await.unwrap();
    let back: Json = c.get("bootinfo_test").await.unwrap().unwrap();
    assert_eq!(back.to_string(), r#"{"z":1,"a":1.0,"s":"x"}"#);
    let mut conn = raw(&url).await;
    let stored: Vec<u8> = redis::cmd("GET")
        .arg(format!("{db}|bootinfo_test"))
        .query_async(&mut conn)
        .await
        .unwrap();
    assert_eq!(stored, br#"{"z":1,"a":1.0,"s":"x"}"#);

    // TTL `set_value(expires_in_sec=...)`.
    c.set("ttl", &1, Some(Duration::from_secs(100)))
        .await
        .unwrap();
    let ttl: i64 = redis::cmd("TTL")
        .arg(format!("{db}|ttl"))
        .query_async(&mut conn)
        .await
        .unwrap();
    assert!((1..=100).contains(&ttl), "ttl {ttl}");

    // Hash (`session`, `bootinfo`, `_user_settings`).
    c.hset("session", "sid1", &json!({"user": "a"}))
        .await
        .unwrap();
    c.hset("session", "sid2", &json!({"user": "b"}))
        .await
        .unwrap();
    let s: Option<Json> = c.hget("session", "sid1").await.unwrap();
    assert_eq!(s, Some(json!({"user": "a"})));
    assert_eq!(c.hget::<Json>("session", "x").await.unwrap(), None);
    let mut keys = c.hkeys("session").await.unwrap();
    keys.sort();
    assert_eq!(keys, ["sid1", "sid2"]);
    let mut all: Vec<(String, Json)> = c.hgetall("session").await.unwrap();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(all[1], ("sid2".to_owned(), json!({"user": "b"})));
    c.hdel("session", &["sid1"]).await.unwrap();
    assert_eq!(c.hkeys("session").await.unwrap(), ["sid2"]);

    // `hdel_names` (`clear_user_cache`): one field from several hashes.
    for name in ["roles", "user_doc", "home_page"] {
        c.hset(name, "u@x", &1).await.unwrap();
        c.hset(name, "lain", &1).await.unwrap();
    }
    c.hdel_names(&["roles", "user_doc", "home_page", "tidak_ada"], "u@x")
        .await
        .unwrap();
    for name in ["roles", "user_doc", "home_page"] {
        assert_eq!(c.hkeys(name).await.unwrap(), ["lain"]);
    }

    // Raw list (`insert_queue_for_*`).
    let q = "insert_queue_for_Route History";
    assert_eq!(c.rpush_raw(q, r#"[{"a": 1}]"#).await.unwrap(), 1);
    assert_eq!(c.rpush_raw(q, "[]").await.unwrap(), 2);
    assert_eq!(c.llen(q).await.unwrap(), 2);
    assert_eq!(
        c.lrange_raw(q, 0, -1).await.unwrap(),
        [r#"[{"a": 1}]"#, "[]"]
    );

    // Wrong type: a protocol error, not swallowed.
    let err = c.get::<Json>(q).await.unwrap_err();
    assert!(
        matches!(err, CacheError::Protocol(ref m) if m.contains("WRONGTYPE")),
        "{err}"
    );

    // `get_keys`/`delete_keys` with the pattern as it is.
    c.set("doctype_meta::KT Simple", &1, None).await.unwrap();
    c.set("doctype_meta::User", &1, None).await.unwrap();
    let mut keys = c.get_keys("doctype_meta::").await.unwrap();
    keys.sort();
    assert_eq!(
        keys,
        [
            format!("{db}|doctype_meta::KT Simple"),
            format!("{db}|doctype_meta::User")
        ]
    );
    assert_eq!(c.delete_keys("doctype_meta::").await.unwrap(), 2);
    assert!(!c.exists("doctype_meta::User").await.unwrap());
    c.delete(&["ttl"]).await.unwrap();
    assert!(!c.exists("ttl").await.unwrap());
    assert!(c.ping().await);

    cleanup(&c).await;
    let left: Vec<String> = redis::cmd("KEYS")
        .arg(format!("{db}|*"))
        .query_async(&mut conn)
        .await
        .unwrap();
    assert!(left.is_empty(), "{left:?}");
}

/// M2-D2: clearing one DB (`<db>|*`) does not touch other DBs, including a DB whose name starts with that name.
#[tokio::test]
async fn delete_per_prefix_leaves_other_prefixes() {
    let Some(url) = redis_url() else { return };
    let hub = CacheHub::new(&url);
    let db = test_db();
    let _a9 = A9Keys::new(&url, &db);
    let a = hub.site_cache(&db);
    let a_more = hub.site_cache(&format!("{db}9"));
    let _a9m = A9Keys::new(&url, &format!("{db}9"));
    for c in [&a, &a_more] {
        c.hset("session", "x", &1).await.unwrap();
        c.set("metadata_version", "abc", None).await.unwrap();
        c.set(&SiteCache::user_key("u@x", "has_role:Page"), &1, None)
            .await
            .unwrap();
    }
    assert_eq!(a.delete_pattern("*").await.unwrap(), 3);
    assert!(!a.exists("session").await.unwrap());
    assert!(a_more.exists("session").await.unwrap());
    assert_eq!(
        a_more
            .get::<String>("metadata_version")
            .await
            .unwrap()
            .as_deref(),
        Some("abc")
    );
    assert!(a_more.exists("user:u@x:has_role:Page").await.unwrap());
    cleanup(&a_more).await;
}

/// M2-D4: an invalidation message from one "process" (hub) raises the epoch of its kind in other hubs, only for the
/// same DB.
#[tokio::test]
async fn invalidation_across_processes() {
    let Some(url) = redis_url() else { return };
    let a = CacheHub::new(&url);
    let b = CacheHub::new(&url);
    let db = test_db();
    let _a9 = A9Keys::new(&url, &db);
    let other = test_db();
    let _a9o = A9Keys::new(&url, &other);
    let (ea, eb, e_other) = (a.epochs(&db), b.epochs(&db), b.epochs(&other));
    wait_until("both buses connected", || {
        a.stats().connects.load(Ordering::Relaxed) >= 1
            && b.stats().connects.load(Ordering::Relaxed) >= 1
    })
    .await;
    let (meta_b, singles_b, meta_other) = (
        eb.current(CacheKind::Meta),
        eb.current(CacheKind::Singles),
        e_other.current(CacheKind::Meta),
    );
    let stamp = eb.stamp(CacheKind::Meta);
    a.site_cache(&db)
        .publish_invalidate(&Invalidation::doctype(CacheKind::Meta, "KT Simple"))
        .await
        .unwrap();
    wait_until("Meta epoch in hub B goes up", || {
        eb.current(CacheKind::Meta) > meta_b
    })
    .await;
    wait_until("Meta epoch in hub A (the sender) goes up", || {
        ea.current(CacheKind::Meta) >= 1
    })
    .await;
    assert!(!eb.is_current(CacheKind::Meta, stamp));
    assert_eq!(eb.current(CacheKind::Singles), singles_b);
    // A message for another DB has no effect (wait briefly so that a misaddressed message has time to arrive).
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(e_other.current(CacheKind::Meta), meta_other);
}

/// M2-D4: a bus that reconnects raises `All` (messages during the drop are unknown).
#[tokio::test]
async fn bus_reconnect_bumps_all() {
    let Some(url) = redis_url() else { return };
    let hub = CacheHub::new(&url);
    let db = test_db();
    let _a9 = A9Keys::new(&url, &db);
    let e = hub.epochs(&db);
    wait_until("bus connected", || {
        hub.stats().connects.load(Ordering::Relaxed) >= 1
    })
    .await;
    let all0 = e.current(CacheKind::All);
    let stamp = e.stamp(CacheKind::Meta);

    let mut conn = raw(&url).await;
    let list: String = redis::cmd("CLIENT")
        .arg("LIST")
        .arg("TYPE")
        .arg("pubsub")
        .query_async(&mut conn)
        .await
        .unwrap();
    let want = format!("lib-name={BUS_LIB_NAME} lib-ver={}", hub.bus_tag());
    let line = list
        .lines()
        .find(|l| l.contains(&want))
        .unwrap_or_else(|| panic!("bus connection {want} is not in CLIENT LIST:\n{list}"));
    let id = line
        .split(' ')
        .find_map(|f| f.strip_prefix("id="))
        .unwrap()
        .to_owned();
    let killed: u64 = redis::cmd("CLIENT")
        .arg("KILL")
        .arg("ID")
        .arg(&id)
        .query_async(&mut conn)
        .await
        .unwrap();
    assert_eq!(killed, 1);

    wait_until("bus reconnected", || {
        hub.stats().connects.load(Ordering::Relaxed) >= 2
    })
    .await;
    // Rises when dropped and again when connected.
    assert!(e.current(CacheKind::All) >= all0 + 2);
    assert!(!e.is_current(CacheKind::Meta, stamp));
    // A bus that reconnected still receives messages.
    let meta = e.current(CacheKind::Meta);
    hub.site_cache(&db)
        .publish_invalidate(&Invalidation::new(CacheKind::Meta))
        .await
        .unwrap();
    wait_until("message after the reconnect", || {
        e.current(CacheKind::Meta) > meta
    })
    .await;
}

/// Test TCP proxy in front of Karat's Redis. [`DropProxy::drop_connections`] cuts the open connections (like Redis
/// `timeout`, a NAT/LB that cuts idle connections, `CLIENT KILL`, or a failover) while the listener and Redis stay up,
/// so only this test's own connections are affected.
struct DropProxy {
    url: String,
    conns: Arc<Mutex<Vec<TcpStream>>>,
}

impl DropProxy {
    fn start(redis_url: &str) -> Self {
        // `redis://[auth@]host:port[/db]`: the address is replaced by the proxy's address, the rest stays.
        let (scheme, rest) = redis_url.split_once("://").unwrap();
        let (auth, rest) = rest.rsplit_once('@').map_or(("", rest), |(a, r)| (a, r));
        let (upstream, path) = rest.split_once('/').map_or((rest, ""), |(h, p)| (h, p));
        let upstream = upstream.to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let conns = Arc::new(Mutex::new(Vec::<TcpStream>::new()));
        let registry = conns.clone();
        std::thread::spawn(move || {
            for inbound in listener.incoming() {
                let Ok(inbound) = inbound else { return };
                let Ok(outbound) = TcpStream::connect(&upstream) else {
                    continue;
                };
                registry
                    .lock()
                    .unwrap()
                    .extend([inbound.try_clone().unwrap(), outbound.try_clone().unwrap()]);
                let pump = |mut from: TcpStream, mut to: TcpStream| {
                    std::thread::spawn(move || {
                        let _ = std::io::copy(&mut from, &mut to);
                        let _ = to.shutdown(Shutdown::Both);
                    });
                };
                pump(inbound.try_clone().unwrap(), outbound.try_clone().unwrap());
                pump(outbound, inbound);
            }
        });
        let auth = if auth.is_empty() {
            String::new()
        } else {
            format!("{auth}@")
        };
        let path = if path.is_empty() {
            String::new()
        } else {
            format!("/{path}")
        };
        Self {
            url: format!("{scheme}://{auth}{addr}{path}"),
            conns,
        }
    }

    /// Cut every connection that is open through the proxy; new connections are still accepted.
    async fn drop_connections(&self) {
        for s in self.conns.lock().unwrap().drain(..) {
            let _ = s.shutdown(Shutdown::Both);
        }
        // An idle connection that drops: the client has time to see EOF before the next command (the `can_read()` case
        // of redis-py's `ConnectionPool.get_connection`).
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// STATE-1: a connection that drops while Redis is healthy must not make later write/delete commands be skipped.
/// Upstream (redis-py 7.1.1 `ConnectionPool.get_connection`: `can_read()` -> `disconnect(); connect()`) reconnects a
/// closed connection before it sends a command, so `frappe.cache.hdel("session", sid_hash)` in
/// `sessions.py:delete_session` and the `hset` in `Session.update` still reach Redis. The 1-second `RETRY_AFTER` pause
/// used to skip every command after the first failure: a logged-out sid stayed alive from the Redis copy and
/// `csrf_token` never got into that copy.
#[tokio::test]
async fn dropped_connection_healthy_redis_commands_still_arrive() {
    let Some(url) = redis_url() else { return };
    let proxy = DropProxy::start(&url);
    let hub = CacheHub::new(&proxy.url);
    let db = test_db();
    let _a9 = A9Keys::new(&url, &db);
    let c = hub.site_cache(&db);
    let mut direct = raw(&url).await;
    let key = format!("{db}|session");
    let exists = |conn: &mut redis::aio::MultiplexedConnection, field: &'static str| {
        let mut conn = conn.clone();
        let key = key.clone();
        async move {
            redis::cmd("HEXISTS")
                .arg(&key)
                .arg(field)
                .query_async::<u64>(&mut conn)
                .await
                .unwrap()
        }
    };

    // Logout: the resume reads the session (HGET), then `delete_session` deletes its field (HDEL).
    c.hset(
        "session",
        "sid-logout",
        &json!({"user": "user_limited@example.com"}),
    )
    .await
    .unwrap();
    assert_eq!(exists(&mut direct, "sid-logout").await, 1);
    proxy.drop_connections().await;
    assert_eq!(
        c.hget::<Json>("session", "sid-logout").await.unwrap(),
        Some(json!({"user": "user_limited@example.com"})),
        "the first command after a disconnect reconnects and is then sent"
    );
    c.hdel("session", &["sid-logout"]).await.unwrap();
    assert_eq!(exists(&mut direct, "sid-logout").await, 0);

    // `/desk`: `Session.update(force)` writes `csrf_token` to the Redis copy after the drop.
    c.hset("session", "sid-desk", &json!({"user": "Administrator"}))
        .await
        .unwrap();
    proxy.drop_connections().await;
    let _ = c.hget::<Json>("session", "sid-desk").await.unwrap();
    c.hset(
        "session",
        "sid-desk",
        &json!({"user": "Administrator", "csrf_token": "t"}),
    )
    .await
    .unwrap();
    let stored: String = redis::cmd("HGET")
        .arg(&key)
        .arg("sid-desk")
        .query_async(&mut direct)
        .await
        .unwrap();
    assert_eq!(stored, r#"{"user":"Administrator","csrf_token":"t"}"#);

    // Other commands (pattern delete, publish, hdel_names) are not skipped after a drop either.
    proxy.drop_connections().await;
    c.hdel_names(&["session"], "sid-desk").await.unwrap();
    assert_eq!(exists(&mut direct, "sid-desk").await, 0);
    proxy.drop_connections().await;
    assert!(c.ping().await);
    assert!(!hub.backend().is_down());
    cleanup(&c).await;
}

/// Fail-open (M2-D3): an unreachable Redis = cache miss / no-op for commands that upstream wraps in
/// `suppress(ConnectionError)`, an error for `rpush`/`llen`/`hgetall`. A refused connection does not wait for the
/// timeout, so the next command stays fast even though every command tries Redis again. Does not need Redis.
#[tokio::test]
async fn fail_open_when_redis_is_unreachable() {
    let url = "redis://127.0.0.1:1";
    assert!(matches!(
        ping_url(url).await,
        Err(CacheError::Connection(_))
    ));
    let hub = CacheHub::new(url);
    let c = hub.site_cache("karat_test_mati");
    assert_eq!(c.get::<Json>("k").await.unwrap(), None);
    assert!(hub.backend().is_down());
    c.set("k", &1, None).await.unwrap();
    assert_eq!(c.hget::<Json>("session", "x").await.unwrap(), None);
    c.hset("session", "x", &1).await.unwrap();
    c.hdel("session", &["x"]).await.unwrap();
    c.hdel_names(&["roles"], "x").await.unwrap();
    assert_eq!(c.delete_keys("").await.unwrap(), 0);
    assert!(!c.exists("k").await.unwrap());
    c.publish_invalidate(&Invalidation::new(CacheKind::All))
        .await
        .unwrap();
    assert!(!c.ping().await);
    assert!(c.rpush_raw("q", "x").await.unwrap_err().is_connection());
    assert!(c.llen("q").await.unwrap_err().is_connection());
    assert!(c.hgetall::<Json>("h").await.unwrap_err().is_connection());
    let started = Instant::now();
    for _ in 0..100 {
        assert_eq!(c.get::<Json>("k").await.unwrap(), None);
    }
    assert!(
        started.elapsed() < CONNECT_TIMEOUT,
        "{:?}",
        started.elapsed()
    );
}

/// Invalid `redis_cache` URL: fail-open, not a panic.
#[tokio::test]
async fn invalid_url_fails_open() {
    let hub = CacheHub::new("bukan-url");
    let c = hub.site_cache("karat_test_url");
    assert_eq!(c.get::<Json>("k").await.unwrap(), None);
    assert!(!c.ping().await);
    assert!(ping_url("bukan-url").await.is_err());
}

/// `RedisBackend::set_nx` (redis-py `set(nx=True)`, frappe/realtime/__init__.py:get_socketio_secret): the first
/// writer wins, an existing key is not overwritten, also if two writers race (review G2 D-2).
#[tokio::test]
async fn set_nx_first_writer_wins() {
    use karat_core::cache::CacheBackend;
    let Some(url) = redis_url() else { return };
    let backend = karat_db::cache::RedisBackend::new(&url);
    let db = test_db();
    let _a9 = A9Keys::new(&url, &db);
    let key = format!("{db}|socketio_auth_secret");
    assert!(backend.set_nx(&key, b"a".to_vec()).await.unwrap());
    assert!(!backend.set_nx(&key, b"b".to_vec()).await.unwrap());
    assert_eq!(backend.get(&key).await.unwrap(), Some(b"a".to_vec()));
    backend.delete(std::slice::from_ref(&key)).await.unwrap();
    // Race: 16 concurrent writers on an empty key, exactly one writes and all of them read that value.
    let tasks: Vec<_> = (0..16u8)
        .map(|i| {
            let (url, key) = (url.clone(), key.clone());
            tokio::spawn(async move {
                let b = karat_db::cache::RedisBackend::new(&url);
                let won = b.set_nx(&key, vec![b'0' + i]).await.unwrap();
                (won, i, b.get(&key).await.unwrap())
            })
        })
        .collect();
    let mut results = Vec::new();
    for t in tasks {
        results.push(t.await.unwrap());
    }
    let winners: Vec<u8> = results.iter().filter(|r| r.0).map(|r| r.1).collect();
    assert_eq!(winners.len(), 1, "{results:?}");
    let stored = vec![b'0' + winners[0]];
    assert!(
        results
            .iter()
            .all(|r| r.2.as_deref() == Some(stored.as_slice()))
    );
    assert_eq!(backend.get(&key).await.unwrap(), Some(stored));
    backend.delete(std::slice::from_ref(&key)).await.unwrap();
    assert_eq!(backend.get(&key).await.unwrap(), None);
}
