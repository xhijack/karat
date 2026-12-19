//! Tunggu antrean job Karat di harness (W5, docs/m5/ci.md 5.5 dan 7.4; kerangka tahap S3 M5, badan tahap S10).
//!
//! Runner menunggu antrean job sisi Karat **serentak** dengan antrean RQ oracle (`tokio::join!` di
//! `runner.rs: Runner::wait_oracle_jobs`) sebelum `settle`, checksum akhir dbdiff, dan reset `isolation: reset`;
//! keduanya wajib idle (dua pembacaan nol berturut-turut berjarak `oracle_jobs::JOBS_IDLE_GAP`). S10 mengisi [`select`]
//! di berkas ini tanpa menyunting `runner.rs` (plan bagian 9 "Satu penulis per file bersama"):
//!
//! - `KARAT_JOBS_BACKEND=redis` (antrean Redis + `karat worker`, M5-D9 g): [`RedisKaratJobs`] membaca `LLEN
//!   <db>|karat:jobs:q:<antrean>` ditambah `ZCARD <db>|karat:jobs:started:<antrean>` (job antre + sedang dipegang
//!   worker) dalam satu `EVAL_RO` di Redis Karat (hanya baca, prefix DB sisi Karat saja; docs/m5/ci.md 6.1 butir 10);
//! - `KARAT_JOBS_BACKEND=inline`: [`NoKaratJobs`] (job berjalan di proses request sebelum respons, DEV-29).
//!
//! Bawaan backend mengikuti `karat_jobs::JobsBackend::parse` ([`DEFAULT_BACKEND`]).

use std::sync::Arc;

/// Masa depan ber-`Box` (tanpa dependency `futures`).
pub type BoxFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// Pembaca antrean job sisi Karat.
pub trait KaratJobsProbe: Send + Sync {
    /// Jumlah job Karat yang belum selesai (antre + sedang berjalan) untuk DB run ini, satu pembacaan, hanya baca.
    fn pending<'a>(&'a self) -> BoxFuture<'a, Result<u64, String>>;
    /// Nama untuk pesan galat dan log (`<db>|karat:jobs`).
    fn label(&self) -> String;
}

/// Bawaan: tidak ada antrean job Karat di luar request (job inline).
pub struct NoKaratJobs;

impl KaratJobsProbe for NoKaratJobs {
    fn pending<'a>(&'a self) -> BoxFuture<'a, Result<u64, String>> {
        Box::pin(async { Ok(0) })
    }

    fn label(&self) -> String {
        "tanpa antrean Karat".to_owned()
    }
}

/// Sisi Karat run ini (diisi `main.rs`): nama DB dan URL `redis_cache` config site, `None` bila tidak ada sisi Karat
/// (self-check oracle). Di dev/CI `redis_queue` = `redis_cache` = Redis Karat 6320 (`scripts/karat-env.sh`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KaratJobsTarget {
    pub db: Option<String>,
    pub redis_url: Option<String>,
}

/// Bawaan `KARAT_JOBS_BACKEND` bila env kosong (sama dengan `karat_jobs::JobsBackend::parse`; `redis` sejak peralihan
/// S10).
pub const DEFAULT_BACKEND: &str = "redis";

/// Nama antrean Karat (`karat_core::jobs::QueueName::ALL`).
const QUEUES: [&str; 3] = ["short", "default", "long"];

/// Lua baca saja: tiga `LLEN` antrean lalu tiga `ZCARD` registri started (urutan KEYS).
pub const PENDING_LUA: &str = "local n=0 for i,k in ipairs(KEYS) do if i<=3 then n=n+redis.call('LLEN',k) else n=n+redis.call('ZCARD',k) end end return n";

/// Backend antrean run ini dari `value` env `KARAT_JOBS_BACKEND` (`None`/kosong = [`DEFAULT_BACKEND`]); `true` bila
/// `redis`.
pub fn backend_is_redis(value: Option<&str>) -> bool {
    let v = value.map(str::trim).filter(|v| !v.is_empty());
    v.unwrap_or(DEFAULT_BACKEND).eq_ignore_ascii_case("redis")
}

/// `host:port` dari `redis://host:port[/db]` Redis Karat lokal (hanya `127.0.0.1`/`localhost`, tanpa kredensial).
pub fn karat_redis_addr(url: &str) -> Result<String, String> {
    let rest = url
        .strip_prefix("redis://")
        .ok_or_else(|| format!("redis_cache `{url}`: bukan redis://"))?;
    let hostport = rest.split('/').next().unwrap_or_default();
    if hostport.contains('@') {
        return Err(format!(
            "redis_cache `{url}`: kredensial tidak didukung probe"
        ));
    }
    let (host, port) = hostport
        .rsplit_once(':')
        .ok_or_else(|| format!("redis_cache `{url}`: tanpa port"))?;
    let port: u16 = port
        .parse()
        .map_err(|_| format!("redis_cache `{url}`: port tidak sah"))?;
    if host != "127.0.0.1" && host != "localhost" {
        return Err(format!("redis_cache `{url}`: bukan Redis Karat lokal"));
    }
    Ok(format!("127.0.0.1:{port}"))
}

/// Pembaca antrean Redis Karat untuk DB `db` (prefix `<db>|karat:jobs:`).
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
            u64::try_from(n).map_err(|_| format!("redis {}: jumlah job negatif {n}", self.addr))
        })
    }

    fn label(&self) -> String {
        format!("{}|karat:jobs", self.db)
    }
}

/// Probe yang selalu gagal (konfigurasi sisi Karat tidak bisa dibaca): run berhenti dengan pesan, tidak diam-diam
/// menganggap antrean kosong.
struct BrokenProbe(String);

impl KaratJobsProbe for BrokenProbe {
    fn pending<'a>(&'a self) -> BoxFuture<'a, Result<u64, String>> {
        let msg = self.0.clone();
        Box::pin(async move { Err(msg) })
    }

    fn label(&self) -> String {
        "antrean Karat (konfigurasi rusak)".to_owned()
    }
}

/// Pilih pembaca antrean Karat untuk `target` menurut `KARAT_JOBS_BACKEND` proses ini.
pub fn select(target: &KaratJobsTarget) -> Arc<dyn KaratJobsProbe> {
    select_with(target, std::env::var("KARAT_JOBS_BACKEND").ok().as_deref())
}

/// [`select`] dengan nilai env eksplisit (uji).
pub fn select_with(target: &KaratJobsTarget, backend: Option<&str>) -> Arc<dyn KaratJobsProbe> {
    if !backend_is_redis(backend) {
        return Arc::new(NoKaratJobs);
    }
    let Some(db) = target.db.clone() else {
        return Arc::new(NoKaratJobs);
    };
    let Some(url) = target.redis_url.as_deref() else {
        return Arc::new(BrokenProbe(format!(
            "KARAT_JOBS_BACKEND=redis tanpa redis_cache config site Karat (DB {db})"
        )));
    };
    match karat_redis_addr(url) {
        Ok(addr) => Arc::new(RedisKaratJobs { addr, db }),
        Err(e) => Arc::new(BrokenProbe(e)),
    }
}

/// Klien RESP2 minimal untuk satu perintah berbalasan integer (pola `oracle_jobs.rs` modul `resp`, tanpa dependency
/// Redis baru).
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
                .map_err(|_| format!("redis {addr}: batas waktu koneksi"))?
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
                .map_err(|_| "redis: batas waktu kirim".to_owned())??;
            let line = tokio::time::timeout(TIMEOUT, self.line())
                .await
                .map_err(|_| "redis: batas waktu balasan".to_owned())??;
            match line.split_at_checked(1) {
                Some((":", n)) => n
                    .trim()
                    .parse()
                    .map_err(|_| format!("redis: balasan `{line}`")),
                Some(("-", e)) => Err(format!("redis: {e}")),
                _ => Err(format!("redis: balasan tak terduga `{line}`")),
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
                    Ok(0) => return Err("redis: koneksi ditutup".to_owned()),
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

    /// Lua: hapus semua kunci `ARGV[1]` (pola glob), jumlahnya sebagai balasan integer.
    const DEL_LUA: &str = "local k = redis.call('KEYS', ARGV[1]) for i = 1, #k do redis.call('DEL', k[i]) end return #k";
    /// Lua: jumlah kunci `ARGV[1]`.
    const COUNT_LUA: &str = "return #redis.call('KEYS', ARGV[1])";

    /// Aturan A9 (K-M5-9) di jalur gagal (usulan G3-fix-b, review G3 bagian 4.5): saat di-drop, juga ketika uji panik
    /// sebelum pembersihan biasanya, penjaga menghapus semua kunci `<db>|*` di Redis `addr` (pola penjaga `Work` di
    /// `karat-cli/tests/backup_restore.rs`), lewat koneksi baru di thread dan runtime sendiri (runtime uji
    /// `current_thread` tertahan sampai drop ini selesai).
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

    /// Jalankan satu skrip `lua` atas pola `pattern` di Redis `addr` dari thread dan runtime sendiri.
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
        .map_err(|_| "thread pembersih A9 panik".to_owned())?
    }

    impl Drop for A9Keys {
        fn drop(&mut self) {
            if let Err(e) = eval_on_own_runtime(&self.addr, DEL_LUA, format!("{}|*", self.db)) {
                eprintln!("A9: kunci Redis {}|* tidak terhapus: {e}", self.db);
            }
        }
    }

    /// Uji negatif A9 (usulan G3-fix-b): uji yang panik sesudah menulis kunci berprefiks acak tidak meninggalkan
    /// kuncinya di Redis Karat bersama bila memegang [`A9Keys`]; tanpa penjaga kuncinya tertinggal (bukti uji ini
    /// menangkap jalur gagal). Panik terjadi di dalam runtime `current_thread`, sama dengan `#[tokio::test]`.
    #[test]
    fn a9_penjaga_membuang_kunci_saat_uji_panik() {
        let Ok(url) = std::env::var("KARAT_TEST_REDIS") else {
            eprintln!("KARAT_TEST_REDIS tidak diset, dilewati");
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
                    panic!("panik sengaja sebelum pembersihan biasa (uji A9)");
                })
            })
            .join();
            assert!(died.is_err(), "uji tiruan harus panik");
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
    async fn bawaan_dan_inline_tanpa_antrean() {
        let t = KaratJobsTarget {
            db: Some("karat_m5s03".into()),
            redis_url: Some("redis://127.0.0.1:6320".into()),
        };
        for v in [Some("inline"), Some("INLINE")] {
            let p = select_with(&t, v);
            assert_eq!(p.pending().await.unwrap(), 0);
            assert_eq!(p.label(), "tanpa antrean Karat");
        }
        assert_eq!(
            select(&KaratJobsTarget::default()).label(),
            "tanpa antrean Karat"
        );
        assert_eq!(backend_is_redis(None), DEFAULT_BACKEND == "redis");
        assert_eq!(backend_is_redis(Some(" ")), DEFAULT_BACKEND == "redis");
        assert!(backend_is_redis(Some("Redis")));
    }

    #[test]
    fn alamat_redis_karat() {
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

    /// Redis: label `<db>|karat:jobs`; tanpa `redis_cache` probe gagal bertipe (bukan diam-diam nol); self-check
    /// oracle (tanpa DB Karat) tetap tanpa antrean.
    #[tokio::test]
    async fn redis_dipilih_dan_konfigurasi_rusak() {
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
            "tanpa antrean Karat"
        );
    }

    /// Terhadap Redis Karat nyata (`KARAT_TEST_REDIS`): antre + started dihitung, prefix DB lain tidak.
    #[tokio::test]
    async fn hitung_antre_dan_started() {
        let Ok(url) = std::env::var("KARAT_TEST_REDIS") else {
            eprintln!("KARAT_TEST_REDIS tidak diset, dilewati");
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
