//! Waiting for the Karat job queue in the harness (W5, docs/m5/ci.md 5.5 and 7.4; skeleton in stage S3 of M5, body
//! in stage S10).
//!
//! The runner waits for the job queue of the Karat side **concurrently** with the oracle's RQ queue (`tokio::join!`
//! in `runner.rs: Runner::wait_oracle_jobs`) before `settle`, the final dbdiff checksums, and the
//! `isolation: reset` reset; both must be idle (two zero readings in a row, `oracle_jobs::JOBS_IDLE_GAP` apart).
//! S10 fills in [`select`] in this file without editing `runner.rs` (plan section 9 "Satu penulis per file
//! bersama"):
//!
//! - `KARAT_JOBS_BACKEND=redis` (Redis queue + `karat worker`, M5-D9 g): [`RedisKaratJobs`] reads
//!   `LLEN <db>|karat:jobs:q:<queue>` plus `ZCARD <db>|karat:jobs:started:<queue>` (jobs that are queued + held by
//!   a worker) in one `EVAL_RO` on Karat's Redis (read only, only the DB prefix of the Karat side; docs/m5/ci.md
//!   6.1 item 10);
//! - `KARAT_JOBS_BACKEND=inline`: [`NoKaratJobs`] (jobs run in the request process before the response, DEV-29).
//!
//! The default backend follows `karat_jobs::JobsBackend::parse` ([`DEFAULT_BACKEND`]).

use std::sync::Arc;

/// A boxed (`Box`) future (without the dependency `futures`).
pub type BoxFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// Reader of the job queue of the Karat side.
pub trait KaratJobsProbe: Send + Sync {
    /// Number of unfinished Karat jobs (queued + running) for the DB of this run, one reading, read only.
    fn pending<'a>(&'a self) -> BoxFuture<'a, Result<u64, String>>;
    /// Name for error messages and logs (`<db>|karat:jobs`).
    fn label(&self) -> String;
}

/// Default: there is no Karat job queue outside the request (inline jobs).
pub struct NoKaratJobs;

impl KaratJobsProbe for NoKaratJobs {
    fn pending<'a>(&'a self) -> BoxFuture<'a, Result<u64, String>> {
        Box::pin(async { Ok(0) })
    }

    fn label(&self) -> String {
        "no Karat queue".to_owned()
    }
}

/// The Karat side of this run (filled by `main.rs`): the DB name and `redis_cache` URL of the site config, `None`
/// when there is no Karat side (oracle self-check). In dev/CI `redis_queue` = `redis_cache` = Karat's Redis 6320
/// (`scripts/karat-env.sh`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KaratJobsTarget {
    pub db: Option<String>,
    pub redis_url: Option<String>,
}

/// Default of `KARAT_JOBS_BACKEND` when the env is empty (the same as `karat_jobs::JobsBackend::parse`; `redis`
/// since the switch in S10).
pub const DEFAULT_BACKEND: &str = "redis";

/// Names of the Karat queues (`karat_core::jobs::QueueName::ALL`).
const QUEUES: [&str; 3] = ["short", "default", "long"];

/// Read-only Lua: three `LLEN` of the queues, then three `ZCARD` of the started registries (KEYS order).
pub const PENDING_LUA: &str = "local n=0 for i,k in ipairs(KEYS) do if i<=3 then n=n+redis.call('LLEN',k) else n=n+redis.call('ZCARD',k) end end return n";

/// Queue backend of this run from the `value` of the env `KARAT_JOBS_BACKEND` (`None`/empty = [`DEFAULT_BACKEND`]);
/// `true` when `redis`.
pub fn backend_is_redis(value: Option<&str>) -> bool {
    let v = value.map(str::trim).filter(|v| !v.is_empty());
    v.unwrap_or(DEFAULT_BACKEND).eq_ignore_ascii_case("redis")
}

/// `host:port` from `redis://host:port[/db]` of the local Karat Redis (only `127.0.0.1`/`localhost`, without
/// credentials).
pub fn karat_redis_addr(url: &str) -> Result<String, String> {
    let rest = url
        .strip_prefix("redis://")
        .ok_or_else(|| format!("redis_cache `{url}`: not redis://"))?;
    let hostport = rest.split('/').next().unwrap_or_default();
    if hostport.contains('@') {
        return Err(format!(
            "redis_cache `{url}`: the probe does not support credentials"
        ));
    }
    let (host, port) = hostport
        .rsplit_once(':')
        .ok_or_else(|| format!("redis_cache `{url}`: no port"))?;
    let port: u16 = port
        .parse()
        .map_err(|_| format!("redis_cache `{url}`: invalid port"))?;
    if host != "127.0.0.1" && host != "localhost" {
        return Err(format!("redis_cache `{url}`: not a local Karat Redis"));
    }
    Ok(format!("127.0.0.1:{port}"))
}

/// Reader of Karat's Redis queue for DB `db` (prefix `<db>|karat:jobs:`).
pub struct RedisKaratJobs {
    pub addr: String,
    pub db: String,
}

impl RedisKaratJobs {
    fn keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = QUEUES
            .iter()
            .map(|q| format!("{}|karat:jobs:q:{q}", self.db))
            .collect();
        keys.extend(
            QUEUES
                .iter()
                .map(|q| format!("{}|karat:jobs:started:{q}", self.db)),
        );
        keys
    }
}

impl KaratJobsProbe for RedisKaratJobs {
    fn pending<'a>(&'a self) -> BoxFuture<'a, Result<u64, String>> {
        Box::pin(async move {
            let keys = self.keys();
            let mut args: Vec<&str> = vec!["EVAL_RO", PENDING_LUA, "6"];
            args.extend(keys.iter().map(String::as_str));
            let mut c = resp::Conn::connect(&self.addr).await?;
            let n = c.int(&args).await?;
            u64::try_from(n).map_err(|_| format!("redis {}: negative job count {n}", self.addr))
        })
    }

    fn label(&self) -> String {
        format!("{}|karat:jobs", self.db)
    }
}

/// A probe that always fails (the configuration of the Karat side cannot be read): the run stops with a message and
/// does not silently take the queue as empty.
struct BrokenProbe(String);

impl KaratJobsProbe for BrokenProbe {
    fn pending<'a>(&'a self) -> BoxFuture<'a, Result<u64, String>> {
        let msg = self.0.clone();
        Box::pin(async move { Err(msg) })
    }

    fn label(&self) -> String {
        "Karat queue (broken configuration)".to_owned()
    }
}

/// Choose the reader of the Karat queue for `target` from this process's `KARAT_JOBS_BACKEND`.
pub fn select(target: &KaratJobsTarget) -> Arc<dyn KaratJobsProbe> {
    select_with(target, std::env::var("KARAT_JOBS_BACKEND").ok().as_deref())
}

/// [`select`] with an explicit env value (tests).
pub fn select_with(target: &KaratJobsTarget, backend: Option<&str>) -> Arc<dyn KaratJobsProbe> {
    if !backend_is_redis(backend) {
        return Arc::new(NoKaratJobs);
    }
    let Some(db) = target.db.clone() else {
        return Arc::new(NoKaratJobs);
    };
    let Some(url) = target.redis_url.as_deref() else {
        return Arc::new(BrokenProbe(format!(
            "KARAT_JOBS_BACKEND=redis without redis_cache in the Karat site config (DB {db})"
        )));
    };
    match karat_redis_addr(url) {
        Ok(addr) => Arc::new(RedisKaratJobs { addr, db }),
        Err(e) => Arc::new(BrokenProbe(e)),
    }
}

/// Minimal RESP2 client for one command with an integer reply (the pattern of module `resp` in `oracle_jobs.rs`,
/// without a new Redis dependency).
mod resp {
    use std::io::ErrorKind::WouldBlock;
    use std::time::Duration;
    use tokio::net::TcpStream;

    const TIMEOUT: Duration = Duration::from_secs(10);

    pub struct Conn {
        s: TcpStream,
        buf: Vec<u8>,
    }

    impl Conn {
        pub async fn connect(addr: &str) -> Result<Self, String> {
            let s = tokio::time::timeout(TIMEOUT, TcpStream::connect(addr))
                .await
                .map_err(|_| format!("redis {addr}: connection timed out"))?
                .map_err(|e| format!("redis {addr}: {e}"))?;
            Ok(Self { s, buf: Vec::new() })
        }

        pub async fn int(&mut self, args: &[&str]) -> Result<i64, String> {
            let mut out = format!("*{}\r\n", args.len()).into_bytes();
            for a in args {
                out.extend_from_slice(format!("${}\r\n", a.len()).as_bytes());
                out.extend_from_slice(a.as_bytes());
                out.extend_from_slice(b"\r\n");
            }
            tokio::time::timeout(TIMEOUT, self.write_all(&out))
                .await
                .map_err(|_| "redis: send timed out".to_owned())??;
            let line = tokio::time::timeout(TIMEOUT, self.line())
                .await
                .map_err(|_| "redis: reply timed out".to_owned())??;
            match line.split_at_checked(1) {
                Some((":", n)) => n
                    .trim()
                    .parse()
                    .map_err(|_| format!("redis: reply `{line}`")),
                Some(("-", e)) => Err(format!("redis: {e}")),
                _ => Err(format!("redis: unexpected reply `{line}`")),
            }
        }

        async fn write_all(&mut self, mut data: &[u8]) -> Result<(), String> {
            while !data.is_empty() {
                self.s.writable().await.map_err(|e| format!("redis: {e}"))?;
                match self.s.try_write(data) {
                    Ok(n) => data = &data[n..],
                    Err(e) if e.kind() == WouldBlock => {}
                    Err(e) => return Err(format!("redis: {e}")),
                }
            }
            Ok(())
        }

        async fn line(&mut self) -> Result<String, String> {
            loop {
                if let Some(i) = self.buf.windows(2).position(|w| w == b"\r\n") {
                    let l = String::from_utf8_lossy(&self.buf[..i]).into_owned();
                    self.buf.drain(..i + 2);
                    return Ok(l);
                }
                self.s.readable().await.map_err(|e| format!("redis: {e}"))?;
                let mut tmp = [0u8; 512];
                match self.s.try_read(&mut tmp) {
                    Ok(0) => return Err("redis: connection closed".to_owned()),
                    Ok(n) => self.buf.extend_from_slice(&tmp[..n]),
                    Err(e) if e.kind() == WouldBlock => {}
                    Err(e) => return Err(format!("redis: {e}")),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Lua: delete all keys `ARGV[1]` (a glob pattern), their number as the integer reply.
    const DEL_LUA: &str = "local k = redis.call('KEYS', ARGV[1]) for i = 1, #k do redis.call('DEL', k[i]) end return #k";
    /// Lua: the number of keys `ARGV[1]`.
    const COUNT_LUA: &str = "return #redis.call('KEYS', ARGV[1])";

    /// Rule A9 (K-M5-9) on the failure path (proposal of G3-fix-b, review G3 section 4.5): when it is dropped, also
    /// when a test panics before its normal cleanup, the guard deletes all keys `<db>|*` in the Redis `addr` (the
    /// pattern of the `Work` guard in `karat-cli/tests/backup_restore.rs`), over a new connection on its own thread and
    /// runtime (the test's `current_thread` runtime is blocked until this drop is done).
    struct A9Keys {
        addr: String,
        db: String,
    }

    impl A9Keys {
        fn new(addr: &str, db: &str) -> Self {
            Self {
                addr: addr.to_owned(),
                db: db.to_owned(),
            }
        }
    }

    /// Run one script `lua` on the pattern `pattern` in the Redis `addr` from its own thread and runtime.
    fn eval_on_own_runtime(addr: &str, lua: &'static str, pattern: String) -> Result<i64, String> {
        let addr = addr.to_owned();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?;
            rt.block_on(async {
                let mut c = resp::Conn::connect(&addr).await?;
                c.int(&["EVAL", lua, "0", &pattern]).await
            })
        })
        .join()
        .map_err(|_| "A9 cleanup thread panicked".to_owned())?
    }

    impl Drop for A9Keys {
        fn drop(&mut self) {
            if let Err(e) = eval_on_own_runtime(&self.addr, DEL_LUA, format!("{}|*", self.db)) {
                eprintln!("A9: Redis keys {}|* not deleted: {e}", self.db);
            }
        }
    }

    /// Negative test for A9 (proposal of G3-fix-b): a test that panics after writing keys with a random prefix leaves
    /// no keys in the shared Karat Redis when it holds [`A9Keys`]; without the guard the keys are left behind (proof
    /// that this test catches the failure path). The panic happens inside a `current_thread` runtime, the same as
    /// `#[tokio::test]`.
    #[test]
    fn a9_guard_drops_keys_when_test_panics() {
        let Ok(url) = std::env::var("KARAT_TEST_REDIS") else {
            eprintln!("KARAT_TEST_REDIS is not set, skipped");
            return;
        };
        let addr = karat_redis_addr(&url).unwrap();
        for guarded in [true, false] {
            let db = format!(
                "karat_test_a9_difftest_{}_{}",
                std::process::id(),
                u8::from(guarded)
            );
            let (a, d) = (addr.clone(), db.clone());
            let died = std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                rt.block_on(async {
                    let _a9 = guarded.then(|| A9Keys::new(&a, &d));
                    let mut c = resp::Conn::connect(&a).await.unwrap();
                    let q = format!("{d}|karat:jobs:q:default");
                    c.int(&["RPUSH", &q, "a9"]).await.unwrap();
                    panic!("deliberate panic before the normal cleanup (A9 test)");
                })
            })
            .join();
            assert!(died.is_err(), "the mock test must panic");
            let left = eval_on_own_runtime(&addr, COUNT_LUA, format!("{db}|*")).unwrap();
            assert_eq!(left, i64::from(!guarded), "guarded={guarded}");
            drop(A9Keys::new(&addr, &db));
            assert_eq!(
                eval_on_own_runtime(&addr, COUNT_LUA, format!("{db}|*")).unwrap(),
                0
            );
        }
    }

    #[tokio::test]
    async fn default_and_inline_without_queue() {
        let t = KaratJobsTarget {
            db: Some("karat_m5s03".into()),
            redis_url: Some("redis://127.0.0.1:6320".into()),
        };
        for v in [Some("inline"), Some("INLINE")] {
            let p = select_with(&t, v);
            assert_eq!(p.pending().await.unwrap(), 0);
            assert_eq!(p.label(), "no Karat queue");
        }
        assert_eq!(
            select(&KaratJobsTarget::default()).label(),
            "no Karat queue"
        );
        assert_eq!(backend_is_redis(None), DEFAULT_BACKEND == "redis");
        assert_eq!(backend_is_redis(Some(" ")), DEFAULT_BACKEND == "redis");
        assert!(backend_is_redis(Some("Redis")));
    }

    #[test]
    fn karat_redis_address() {
        assert_eq!(
            karat_redis_addr("redis://127.0.0.1:6320").unwrap(),
            "127.0.0.1:6320"
        );
        assert_eq!(
            karat_redis_addr("redis://localhost:6320/0").unwrap(),
            "127.0.0.1:6320"
        );
        for bad in [
            "redis://10.0.0.1:6320",
            "redis://u:p@127.0.0.1:6320",
            "redis://127.0.0.1",
            "http://127.0.0.1:6320",
        ] {
            assert!(karat_redis_addr(bad).is_err(), "{bad}");
        }
    }

    /// Redis: label `<db>|karat:jobs`; without `redis_cache` the probe fails with a typed error (not a silent zero); an
    /// oracle self-check (without a Karat DB) still has no queue.
    #[tokio::test]
    async fn redis_selected_and_broken_config() {
        let t = KaratJobsTarget {
            db: Some("karat_m5s10".into()),
            redis_url: Some("redis://127.0.0.1:6320".into()),
        };
        assert_eq!(
            select_with(&t, Some("redis")).label(),
            "karat_m5s10|karat:jobs"
        );
        let broken = KaratJobsTarget {
            db: Some("karat_m5s10".into()),
            redis_url: None,
        };
        assert!(select_with(&broken, Some("redis")).pending().await.is_err());
        assert_eq!(
            select_with(&KaratJobsTarget::default(), Some("redis")).label(),
            "no Karat queue"
        );
    }

    /// Against a real Karat Redis (`KARAT_TEST_REDIS`): queued + started are counted, other DB prefixes are not.
    #[tokio::test]
    async fn count_queued_and_started() {
        let Ok(url) = std::env::var("KARAT_TEST_REDIS") else {
            eprintln!("KARAT_TEST_REDIS is not set, skipped");
            return;
        };
        let addr = karat_redis_addr(&url).unwrap();
        let db = format!("karat_test_probe_{}", std::process::id());
        let _a9 = A9Keys::new(&addr, &db);
        let _a9x = A9Keys::new(&addr, &format!("{db}x"));
        let p = RedisKaratJobs {
            addr: addr.clone(),
            db: db.clone(),
        };
        let mut c = resp::Conn::connect(&addr).await.unwrap();
        let q = format!("{db}|karat:jobs:q:default");
        let s = format!("{db}|karat:jobs:started:long");
        let other = format!("{db}x|karat:jobs:q:default");
        assert_eq!(p.pending().await.unwrap(), 0);
        c.int(&["RPUSH", &q, "a", "b"]).await.unwrap();
        c.int(&["ZADD", &s, "1", "c"]).await.unwrap();
        c.int(&["RPUSH", &other, "z"]).await.unwrap();
        assert_eq!(p.pending().await.unwrap(), 3);
        c.int(&["DEL", &q, &s, &other]).await.unwrap();
        assert_eq!(p.pending().await.unwrap(), 0);
    }
}
