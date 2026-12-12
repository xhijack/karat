//! Uji integrasi Redis milik Karat (docs/m2/decisions.md M2-D1..M2-D4) terhadap Redis nyata.
//!
//! Butuh `KARAT_TEST_REDIS` (Redis Karat `redis://127.0.0.1:6320`, diekspor `scripts/ci.sh` tahap rust); tanpa itu
//! uji yang butuh Redis dilewati dengan pesan. Setiap uji memakai DB/prefix acak `karat_test_<pid>_<n>|` dan
//! menghapus kuncinya sendiri sesudahnya. Redis tidak pernah di-FLUSHALL, dan koneksi yang diputus uji hanya
//! koneksi bus milik uji itu (dikenali dari `lib-ver` di `CLIENT LIST`).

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
        eprintln!("KARAT_TEST_REDIS tidak diset, uji Redis dilewati");
    }
    url
}

static SEQ: AtomicU64 = AtomicU64::new(0);

/// Nama DB acak per uji: prefix kunci `karat_test_<pid>_<n>|`.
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

/// Tunggu sampai `cond` benar (maks 10 detik).
async fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !cond() {
        assert!(
            Instant::now() < deadline,
            "tidak terjadi dalam 10 detik: {what}"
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
async fn perintah_dasar_redis_nyata() {
    let Some(url) = redis_url() else { return };
    assert!(ping_url(&url).await.is_ok());
    let hub = CacheHub::new(&url);
    let db = test_db();
    let c = hub.site_cache(&db);

    // Nilai JSON: urutan key dan int vs float dipertahankan.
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

    // `hdel_names` (`clear_user_cache`): satu field dari beberapa hash.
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

    // List mentah (`insert_queue_for_*`).
    let q = "insert_queue_for_Route History";
    assert_eq!(c.rpush_raw(q, r#"[{"a": 1}]"#).await.unwrap(), 1);
    assert_eq!(c.rpush_raw(q, "[]").await.unwrap(), 2);
    assert_eq!(c.llen(q).await.unwrap(), 2);
    assert_eq!(
        c.lrange_raw(q, 0, -1).await.unwrap(),
        [r#"[{"a": 1}]"#, "[]"]
    );

    // Tipe salah: error protokol, tidak ditelan.
    let err = c.get::<Json>(q).await.unwrap_err();
    assert!(
        matches!(err, CacheError::Protocol(ref m) if m.contains("WRONGTYPE")),
        "{err}"
    );

    // `get_keys`/`delete_keys` dengan pola apa adanya.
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

/// M2-D2: mengosongkan satu DB (`<db>|*`) tidak menyentuh DB lain, termasuk DB yang namanya diawali nama itu.
#[tokio::test]
async fn hapus_per_prefix_tidak_menyentuh_prefix_lain() {
    let Some(url) = redis_url() else { return };
    let hub = CacheHub::new(&url);
    let db = test_db();
    let a = hub.site_cache(&db);
    let a_more = hub.site_cache(&format!("{db}9"));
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

/// M2-D4: pesan invalidasi dari satu "proses" (hub) menaikkan epoch jenisnya di hub lain untuk DB yang sama saja.
#[tokio::test]
async fn invalidasi_lintas_proses() {
    let Some(url) = redis_url() else { return };
    let a = CacheHub::new(&url);
    let b = CacheHub::new(&url);
    let db = test_db();
    let other = test_db();
    let (ea, eb, e_other) = (a.epochs(&db), b.epochs(&db), b.epochs(&other));
    wait_until("kedua bus tersambung", || {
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
    wait_until("epoch Meta di hub B naik", || {
        eb.current(CacheKind::Meta) > meta_b
    })
    .await;
    wait_until("epoch Meta di hub A (pengirim) naik", || {
        ea.current(CacheKind::Meta) >= 1
    })
    .await;
    assert!(!eb.is_current(CacheKind::Meta, stamp));
    assert_eq!(eb.current(CacheKind::Singles), singles_b);
    // Pesan DB lain tidak berpengaruh (ditunggu sebentar supaya pesan sempat tiba bila salah alamat).
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(e_other.current(CacheKind::Meta), meta_other);
}

/// M2-D4: bus yang tersambung ulang menaikkan `All` (pesan selama putus tidak diketahui).
#[tokio::test]
async fn sambung_ulang_bus_menaikkan_all() {
    let Some(url) = redis_url() else { return };
    let hub = CacheHub::new(&url);
    let db = test_db();
    let e = hub.epochs(&db);
    wait_until("bus tersambung", || {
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
        .unwrap_or_else(|| panic!("koneksi bus {want} tidak ada di CLIENT LIST:\n{list}"));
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

    wait_until("bus tersambung ulang", || {
        hub.stats().connects.load(Ordering::Relaxed) >= 2
    })
    .await;
    // Naik saat putus dan lagi saat tersambung.
    assert!(e.current(CacheKind::All) >= all0 + 2);
    assert!(!e.is_current(CacheKind::Meta, stamp));
    // Bus yang tersambung ulang tetap menerima pesan.
    let meta = e.current(CacheKind::Meta);
    hub.site_cache(&db)
        .publish_invalidate(&Invalidation::new(CacheKind::Meta))
        .await
        .unwrap();
    wait_until("pesan setelah sambung ulang", || {
        e.current(CacheKind::Meta) > meta
    })
    .await;
}

/// Proxy TCP uji di depan Redis Karat. [`DropProxy::drop_connections`] memutus koneksi yang sedang terbuka (seperti
/// `timeout` Redis, NAT/LB yang memutus koneksi diam, `CLIENT KILL`, atau failover) sementara listener dan Redis tetap
/// hidup, jadi hanya koneksi milik uji ini yang terdampak.
struct DropProxy {
    url: String,
    conns: Arc<Mutex<Vec<TcpStream>>>,
}

impl DropProxy {
    fn start(redis_url: &str) -> Self {
        // `redis://[auth@]host:port[/db]`: alamat diganti alamat proxy, sisanya tetap.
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

    /// Putus semua koneksi yang sedang terbuka lewat proxy; koneksi baru tetap diterima.
    async fn drop_connections(&self) {
        for s in self.conns.lock().unwrap().drain(..) {
            let _ = s.shutdown(Shutdown::Both);
        }
        // Koneksi diam yang putus: klien sempat melihat EOF sebelum perintah berikutnya (kasus `can_read()`
        // redis-py `ConnectionPool.get_connection`).
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// STATE-1: koneksi yang putus sementara Redis sehat tidak boleh membuat perintah tulis/hapus sesudahnya dilewati.
/// Upstream (redis-py 7.1.1 `ConnectionPool.get_connection`: `can_read()` -> `disconnect(); connect()`) menyambung
/// ulang koneksi yang sudah ditutup sebelum mengirim perintah, jadi `frappe.cache.hdel("session", sid_hash)` di
/// `sessions.py:delete_session` dan `hset` di `Session.update` tetap sampai ke Redis. Dulu jeda `RETRY_AFTER` 1 detik
/// melewati semua perintah setelah kegagalan pertama: sid yang sudah logout tetap hidup dari salinan Redis dan
/// `csrf_token` tidak pernah masuk ke salinan itu.
#[tokio::test]
async fn koneksi_putus_redis_sehat_perintah_tetap_sampai() {
    let Some(url) = redis_url() else { return };
    let proxy = DropProxy::start(&url);
    let hub = CacheHub::new(&proxy.url);
    let db = test_db();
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

    // Logout: resume membaca sesi (HGET), lalu `delete_session` menghapus field-nya (HDEL).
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
        "perintah pertama setelah putus disambung ulang lalu dikirim"
    );
    c.hdel("session", &["sid-logout"]).await.unwrap();
    assert_eq!(exists(&mut direct, "sid-logout").await, 0);

    // `/desk`: `Session.update(force)` menulis `csrf_token` ke salinan Redis setelah putus.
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

    // Perintah lain (hapus pola, publish, hdel_names) juga tidak dilewati setelah putus.
    proxy.drop_connections().await;
    c.hdel_names(&["session"], "sid-desk").await.unwrap();
    assert_eq!(exists(&mut direct, "sid-desk").await, 0);
    proxy.drop_connections().await;
    assert!(c.ping().await);
    assert!(!hub.backend().is_down());
    cleanup(&c).await;
}

/// Fail-open (M2-D3): Redis yang tidak terjangkau = cache miss / no-op untuk perintah yang upstream bungkus
/// `suppress(ConnectionError)`, error untuk `rpush`/`llen`/`hgetall`. Koneksi yang ditolak tidak menunggu batas
/// waktu, jadi perintah berikutnya tetap cepat walau setiap perintah mencoba Redis lagi. Tidak butuh Redis.
#[tokio::test]
async fn fail_open_saat_redis_tidak_terjangkau() {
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

/// URL `redis_cache` yang tidak sah: fail-open, bukan panic.
#[tokio::test]
async fn url_tidak_sah_fail_open() {
    let hub = CacheHub::new("bukan-url");
    let c = hub.site_cache("karat_test_url");
    assert_eq!(c.get::<Json>("k").await.unwrap(), None);
    assert!(!c.ping().await);
    assert!(ping_url("bukan-url").await.is_err());
}

/// `RedisBackend::set_nx` (redis-py `set(nx=True)`, frappe/realtime/__init__.py:get_socketio_secret): penulis
/// pertama menang, kunci yang sudah ada tidak ditimpa, juga bila dua penulis berbalapan (review G2 D-2).
#[tokio::test]
async fn set_nx_penulis_pertama_menang() {
    use karat_core::cache::CacheBackend;
    let Some(url) = redis_url() else { return };
    let backend = karat_db::cache::RedisBackend::new(&url);
    let key = format!("{}|socketio_auth_secret", test_db());
    assert!(backend.set_nx(&key, b"a".to_vec()).await.unwrap());
    assert!(!backend.set_nx(&key, b"b".to_vec()).await.unwrap());
    assert_eq!(backend.get(&key).await.unwrap(), Some(b"a".to_vec()));
    backend.delete(std::slice::from_ref(&key)).await.unwrap();
    // Balapan: 16 penulis serentak atas kunci kosong, tepat satu yang tertulis dan semua membaca nilai itu.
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
