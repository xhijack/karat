//! Pembatas percobaan login (FR-AUTH-7, M5-D14, U5 K10): `frappe/auth.py:get_login_attempt_tracker` (516-539) dan
//! `LoginAttemptTracker` (542-638), serta `frappe/utils/password.py:delete_login_failed_cache` (133-134).
//!
//! Dua hash Redis per site, `<db>|login_failed_count` dan `<db>|login_failed_time`, field = kunci tracker (IP request
//! atau nama user), tanpa TTL. Nilai upstream di-pickle (`int` dan `datetime` naif); Karat menyimpan JSON: count
//! bilangan bulat dan waktu kegagalan **pertama** di jendela sebagai mikrodetik epoch UTC (format internal Karat, tidak
//! terlihat dari luar karena Karat tidak berbagi Redis dengan Frappe; `docs/m5/auth.md` 7.2). Perintah `hget`/`hset`/
//! `hdel` fail-open seperti `RedisWrapper` (`SiteCache`).
//!
//! Perilaku yang ditiru (`docs/m5/auth.md` 2.6, 3.3):
//!
//! - kunci = `count > max` (lebih dari, bukan sama dengan) selama `time + lock_interval > now`, dengan `time` waktu
//!   kegagalan pertama di jendela; percobaan ke-12 dalam 60 detik ditolak untuk System Settings (10, 60);
//! - `allow_consecutive_login_attempts` = 0: tracker memakai bawaan kelas (3, 300 detik) dan **tetap menulis**, hanya
//!   cek kunci yang dilewati;
//! - percobaan yang ditolak tidak menambah count (pemanggil berhenti di [`get_login_attempt_tracker`]);
//! - baca-ubah-tulis tidak atomik, seperti upstream (dua proses bisa menghitung satu kegagalan).
//!
//! Cache lokal per request `RedisWrapper.hget` (`frappe.local.cache`) tidak ditiru: dalam satu request login nilai
//! yang dibaca dua kali sama kecuali proses lain menulis di antaranya, jadi bedanya hanya pada jendela balapan.

use karat_core::{Ctx, ExcType, FrappeResult};

/// Nama hash count (`LoginAttemptTracker.login_failed_count`).
pub const COUNT_HASH: &str = "login_failed_count";
/// Nama hash waktu kegagalan pertama (`LoginAttemptTracker.login_failed_time`).
pub const TIME_HASH: &str = "login_failed_time";
/// Bawaan `LoginAttemptTracker.__init__(max_consecutive_login_attempts=3, ...)`.
pub const DEFAULT_MAX_FAILED: i64 = 3;
/// Bawaan `LoginAttemptTracker.__init__(lock_interval=5 * 60)` (detik).
pub const DEFAULT_LOCK_INTERVAL: i64 = 5 * 60;

/// `auth.py:LoginAttemptTracker`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginAttemptTracker {
    /// `self.key`: IP request atau nama user. `None` (mis. `frappe.local.request_ip` kosong di luar HTTP): baca
    /// selalu kosong dan tulis no-op seperti `RedisWrapper.hget`/`hset` dengan kunci `None`.
    key: Option<String>,
    /// `self.max_failed_logins`.
    max_failed: i64,
    /// `self.lock_interval` dalam detik.
    lock_interval: i64,
}

/// Keadaan satu kunci di kedua hash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AttemptState {
    /// Kegagalan beruntun (`login_failed_count`).
    pub count: Option<i64>,
    /// Waktu kegagalan pertama di jendela, mikrodetik epoch UTC (`login_failed_time`).
    pub first_failed_us: Option<i64>,
}

impl LoginAttemptTracker {
    /// `LoginAttemptTracker(key, max_consecutive_login_attempts, lock_interval)`.
    pub fn new(key: Option<&str>, max_failed: i64, lock_interval_secs: i64) -> Self {
        Self {
            key: key.map(str::to_owned),
            max_failed,
            lock_interval: lock_interval_secs,
        }
    }

    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    pub fn max_failed(&self) -> i64 {
        self.max_failed
    }

    pub fn lock_interval_secs(&self) -> i64 {
        self.lock_interval
    }

    /// Kontrak `docs/m5/interfaces.md` bagian 6: tracker IP request lalu tracker `user`, keduanya lewat
    /// [`get_login_attempt_tracker`] (melempar `SecurityException` bila salah satu terkunci, IP lebih dulu seperti
    /// urutan `LoginManager.authenticate`). Untuk alur yang namanya sudah pasti (mis. `twofactor.py:
    /// authenticate_for_2factor` memakai tracker user saja); `login.rs:authenticate` memanggil
    /// [`get_login_attempt_tracker`] langsung karena tracker user baru dibuat sesudah user ditemukan.
    pub async fn for_user_and_ip(
        ctx: &mut Ctx,
        user: &str,
    ) -> FrappeResult<Vec<LoginAttemptTracker>> {
        let ip = ctx.request_ip.clone();
        let ip_tracker = get_login_attempt_tracker(ctx, ip.as_deref(), true).await?;
        let user_tracker = get_login_attempt_tracker(ctx, Some(user), true).await?;
        Ok(vec![ip_tracker, user_tracker])
    }

    /// Baca kedua hash (`login_failed_time`, `login_failed_count`). Kunci `None` atau kosong: `RedisWrapper.hget`
    /// mengembalikan `None` untuk kunci falsy.
    pub async fn state(&self, ctx: &Ctx) -> FrappeResult<AttemptState> {
        let Some(key) = self.key.as_deref().filter(|k| !k.is_empty()) else {
            return Ok(AttemptState::default());
        };
        let cache = &ctx.site.cache;
        let first_failed_us = cache.hget::<i64>(TIME_HASH, key).await?;
        let count = cache.hget::<i64>(COUNT_HASH, key).await?;
        Ok(AttemptState {
            count,
            first_failed_us,
        })
    }

    /// `LoginAttemptTracker.is_user_allowed()` (623-638).
    pub async fn is_user_allowed(&self, ctx: &mut Ctx) -> FrappeResult<bool> {
        let state = self.state(ctx).await?;
        Ok(is_allowed(
            state,
            now_us(ctx),
            self.max_failed,
            self.lock_interval,
        ))
    }

    /// `LoginAttemptTracker.add_failure_attempt()` (598-616): count naik bila masih di jendela sejak kegagalan
    /// pertama, selain itu mulai lagi dari 1 dengan waktu sekarang. Kedua field ditulis.
    pub async fn add_failure_attempt(&self, ctx: &mut Ctx) -> FrappeResult<()> {
        let state = self.state(ctx).await?;
        let (first, count) = next_failure(state, now_us(ctx), self.lock_interval);
        // `RedisWrapper.hset` dengan kunci `None`: no-op (kunci kosong tetap ditulis, seperti upstream).
        let Some(key) = self.key.as_deref() else {
            return Ok(());
        };
        let cache = &ctx.site.cache;
        cache.hset(TIME_HASH, key, &first).await?;
        cache.hset(COUNT_HASH, key, &count).await?;
        Ok(())
    }

    /// `LoginAttemptTracker.add_success_attempt()` (618-621): hapus count lalu waktu.
    pub async fn add_success_attempt(&self, ctx: &mut Ctx) -> FrappeResult<()> {
        let Some(key) = self.key.as_deref() else {
            return Ok(());
        };
        let cache = &ctx.site.cache;
        cache.hdel(COUNT_HASH, &[key]).await?;
        cache.hdel(TIME_HASH, &[key]).await?;
        Ok(())
    }
}

/// Waktu sekarang dalam mikrodetik epoch UTC dari jam request (D-2; `FixedClock` di uji).
fn now_us(ctx: &Ctx) -> i64 {
    let nanos = ctx.clock.now_utc().unix_timestamp_nanos();
    i64::try_from(nanos.div_euclid(1000)).unwrap_or(i64::MAX)
}

/// Bagian murni `is_user_allowed`: ditolak bila waktu ada, `time + lock_interval > now`, dan `count > max`.
pub fn is_allowed(
    state: AttemptState,
    now_us: i64,
    max_failed: i64,
    lock_interval_secs: i64,
) -> bool {
    let count = state.count.unwrap_or(0);
    let locked = state
        .first_failed_us
        .is_some_and(|t| t.saturating_add(lock_interval_secs.saturating_mul(1_000_000)) > now_us)
        && count > max_failed;
    !locked
}

/// Bagian murni `add_failure_attempt`: (waktu kegagalan pertama, count) yang ditulis. `not (time and count)` (count
/// 0 juga falsy) memulai dari `(now, 0)`.
pub fn next_failure(state: AttemptState, now_us: i64, lock_interval_secs: i64) -> (i64, i64) {
    let (first, count) = match (state.first_failed_us, state.count) {
        (Some(t), Some(c)) if c != 0 => (t, c),
        _ => (now_us, 0),
    };
    if first.saturating_add(lock_interval_secs.saturating_mul(1_000_000)) > now_us {
        (first, count.saturating_add(1))
    } else {
        (now_us, 1)
    }
}

/// `auth.py:get_login_attempt_tracker(key, raise_locked_exception=True)` (516-539). System Settings
/// `allow_consecutive_login_attempts` > 0 mengaktifkan cek kunci dengan `allow_login_after_fail` detik; selain itu
/// bawaan kelas (3, 300) tanpa cek kunci. Terkunci: `frappe.throw(..., frappe.SecurityException)`, yaitu HTTP 500
/// (`SecurityException` tanpa `http_status_code`) dengan `_server_messages`, tanpa Error Log (`skip_error_log`).
pub async fn get_login_attempt_tracker(
    ctx: &mut Ctx,
    key: Option<&str>,
    raise_locked_exception: bool,
) -> FrappeResult<LoginAttemptTracker> {
    let max = ctx
        .system_settings
        .get_int("allow_consecutive_login_attempts");
    let after_fail = ctx.system_settings.get_int("allow_login_after_fail");
    let track = max > 0;
    let tracker = if track {
        LoginAttemptTracker::new(key, max, after_fail)
    } else {
        LoginAttemptTracker::new(key, DEFAULT_MAX_FAILED, DEFAULT_LOCK_INTERVAL)
    };
    if raise_locked_exception && track && !tracker.is_user_allowed(ctx).await? {
        return Err(ctx.throw(
            ExcType::SecurityException,
            format!("Your account has been locked and will resume after {after_fail} seconds"),
        ));
    }
    Ok(tracker)
}

/// `utils/password.py:delete_login_failed_cache(user)`: hanya `hdel login_failed_count` (waktu kegagalan pertama
/// tetap). Dipanggil `check_password(..., delete_tracker_cache=True)` (`verify_password`, `update_password` dengan
/// `old_password`; S18). Efeknya sama dengan reset karena [`next_failure`] mulai dari `(now, 0)` bila count kosong.
pub async fn delete_login_failed_cache(ctx: &Ctx, user: &str) -> FrappeResult<()> {
    ctx.site.cache.hdel(COUNT_HASH, &[user]).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use karat_core::clock::FixedClock;
    use karat_core::{RequestHead, SingleDoc};
    use serde_json::Value as Json;
    use std::sync::Arc;
    use time::macros::datetime;

    /// Aturan A9 (K-M5-9) di jalur gagal (usulan G3-fix-b, review G3 bagian 4.5): saat di-drop, juga ketika uji panik
    /// sebelum pembersihan biasanya, penjaga menghapus semua kunci `<prefix>|*` di Redis `url` (pola penjaga `Work`
    /// di `karat-cli/tests/backup_restore.rs`). Klien Redis baru di thread dan runtime sendiri: klien uji terikat ke
    /// runtime uji, dan runtime `current_thread` itu tertahan sampai drop ini selesai.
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
                eprintln!("A9: kunci Redis {}|* tidak terhapus: {done:?}", self.prefix);
            }
        }
    }

    /// Uji negatif A9 (usulan G3-fix-b): uji yang panik sesudah menulis kunci berprefiks acak tidak meninggalkan
    /// kuncinya di Redis Karat bersama bila memegang [`A9Keys`]; tanpa penjaga kuncinya tertinggal (bukti uji ini
    /// menangkap jalur gagal). Panik terjadi di dalam runtime `current_thread`, sama dengan `#[tokio::test]`.
    #[test]
    fn a9_penjaga_membuang_kunci_saat_uji_panik() {
        let Some(url) = std::env::var("KARAT_TEST_REDIS")
            .ok()
            .filter(|u| !u.is_empty())
        else {
            eprintln!("KARAT_TEST_REDIS tidak diset, uji A9 dilewati");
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
                        panic!("panik sengaja sebelum pembersihan biasa (uji A9)");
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
                "karat_test_a9_auth_{}_{}",
                std::process::id(),
                u8::from(guarded)
            );
            let died = on_runtime(url.clone(), prefix.clone(), guarded, true);
            assert!(died.is_err(), "uji tiruan harus panik");
            let left = on_runtime(url.clone(), prefix.clone(), false, false).unwrap();
            assert_eq!(left, usize::from(!guarded), "guarded={guarded}");
            drop(A9Keys::new(&url, &prefix));
            assert_eq!(on_runtime(url.clone(), prefix, false, false).unwrap(), 0);
        }
    }

    const S: i64 = 1_000_000;

    fn ctx_with(
        settings: &[(&str, i64)],
        clock: Arc<FixedClock>,
        cache_site: Option<Arc<karat_core::Site>>,
    ) -> Ctx {
        let site = cache_site.unwrap_or_else(|| {
            let opts = sqlx::mysql::MySqlConnectOptions::new()
                .host("127.0.0.1")
                .port(1);
            let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
            Arc::new(karat_core::Site::with_memory_cache(
                "test.localhost",
                karat_core::SiteConfig::default(),
                pool,
            ))
        });
        let mut ss = SingleDoc::new("System Settings");
        for (k, v) in settings {
            ss.values.insert((*k).to_owned(), Some(v.to_string()));
        }
        let mut ctx = Ctx::new(
            site,
            RequestHead::for_test("POST", "/api/method/login", &[]),
            clock,
            Arc::new(ss),
        );
        ctx.request_ip = Some("203.0.113.77".into());
        ctx
    }

    fn st(count: Option<i64>, first: Option<i64>) -> AttemptState {
        AttemptState {
            count,
            first_failed_us: first,
        }
    }

    /// Bukti oracle `docs/m5/auth.md` 3.3: (10, 60) count 10 boleh, 11 terkunci pada 0 dan 59 detik, lepas pada 61.
    #[test]
    fn ambang_10_11_dan_jendela_59_61() {
        let t0 = 1_000 * S;
        assert!(is_allowed(st(Some(10), Some(t0)), t0, 10, 60));
        assert!(!is_allowed(st(Some(11), Some(t0)), t0, 10, 60));
        assert!(!is_allowed(st(Some(11), Some(t0)), t0 + 59 * S, 10, 60));
        assert!(is_allowed(st(Some(11), Some(t0)), t0 + 61 * S, 10, 60));
        // Tepat di batas: `time + interval > now` salah, jadi boleh.
        assert!(is_allowed(st(Some(11), Some(t0)), t0 + 60 * S, 10, 60));
        // Tanpa waktu atau tanpa count: boleh.
        assert!(is_allowed(st(Some(99), None), t0, 10, 60));
        assert!(is_allowed(st(None, Some(t0)), t0, 10, 60));
    }

    /// `add_failure_attempt`: count naik di jendela sejak kegagalan pertama (waktu tidak bergeser), reset sesudahnya.
    #[test]
    fn kegagalan_berikut_dan_reset_jendela() {
        let t0 = 5_000 * S;
        assert_eq!(next_failure(st(None, None), t0, 60), (t0, 1));
        assert_eq!(
            next_failure(st(Some(1), Some(t0)), t0 + 30 * S, 60),
            (t0, 2)
        );
        assert_eq!(
            next_failure(st(Some(5), Some(t0)), t0 + 59 * S, 60),
            (t0, 6)
        );
        assert_eq!(
            next_failure(st(Some(5), Some(t0)), t0 + 61 * S, 60),
            (t0 + 61 * S, 1)
        );
        // Count kosong atau 0 (falsy) memulai dari sekarang walau waktu lama masih ada.
        assert_eq!(
            next_failure(st(None, Some(t0)), t0 + 10 * S, 60),
            (t0 + 10 * S, 1)
        );
        assert_eq!(
            next_failure(st(Some(0), Some(t0)), t0 + 10 * S, 60),
            (t0 + 10 * S, 1)
        );
        // lock_interval 0: setiap kegagalan memulai jendela baru.
        assert_eq!(next_failure(st(Some(3), Some(t0)), t0, 0), (t0, 1));
    }

    /// Alur penuh dengan `FixedClock` dan cache memori: 11 kegagalan dalam 60 detik mengunci, percobaan yang
    /// ditolak tidak menambah count, jendela lewat membuka, sukses menghapus kedua field.
    #[tokio::test]
    async fn alur_kunci_fixed_clock() {
        let clock = Arc::new(FixedClock::new(datetime!(2026-12-14 00:00 UTC)));
        let settings = [
            ("allow_consecutive_login_attempts", 10),
            ("allow_login_after_fail", 60),
        ];
        let mut ctx = ctx_with(&settings, clock.clone(), None);
        for _ in 0..11 {
            let t = get_login_attempt_tracker(&mut ctx, Some("u@example.com"), true)
                .await
                .unwrap();
            t.add_failure_attempt(&mut ctx).await.unwrap();
            clock.advance(time::Duration::seconds(1));
        }
        // Percobaan ke-12 (11 detik sesudah kegagalan pertama): SecurityException 500 dengan pesan Frappe.
        let err = get_login_attempt_tracker(&mut ctx, Some("u@example.com"), true)
            .await
            .err()
            .unwrap();
        assert_eq!(err.exc, ExcType::SecurityException);
        assert_eq!(err.http_status_code(), 500);
        assert_eq!(
            ctx.message_log.last().map(|m| m.message.clone()),
            Some(Json::String(
                "Your account has been locked and will resume after 60 seconds".into()
            ))
        );
        let tracker = LoginAttemptTracker::new(Some("u@example.com"), 10, 60);
        let state = tracker.state(&ctx).await.unwrap();
        assert_eq!(state.count, Some(11), "ditolak tidak menambah count");
        // raise_locked_exception=False tidak melempar.
        assert!(
            get_login_attempt_tracker(&mut ctx, Some("u@example.com"), false)
                .await
                .is_ok()
        );
        // 59 detik sejak kegagalan pertama: masih terkunci; 61: lepas.
        clock.set(datetime!(2026-12-14 00:00:59 UTC));
        assert!(!tracker.is_user_allowed(&mut ctx).await.unwrap());
        clock.set(datetime!(2026-12-14 00:01:01 UTC));
        assert!(tracker.is_user_allowed(&mut ctx).await.unwrap());
        // Kegagalan sesudah jendela: count kembali 1, waktu = sekarang.
        tracker.add_failure_attempt(&mut ctx).await.unwrap();
        let state = tracker.state(&ctx).await.unwrap();
        assert_eq!(state.count, Some(1));
        assert_eq!(
            state.first_failed_us,
            Some(datetime!(2026-12-14 00:01:01 UTC).unix_timestamp() * S)
        );
        // Sukses menghapus kedua field; kunci lain tidak tersentuh.
        let other = LoginAttemptTracker::new(Some("203.0.113.77"), 10, 60);
        other.add_failure_attempt(&mut ctx).await.unwrap();
        tracker.add_success_attempt(&mut ctx).await.unwrap();
        assert_eq!(tracker.state(&ctx).await.unwrap(), AttemptState::default());
        assert_eq!(other.state(&ctx).await.unwrap().count, Some(1));
    }

    /// `allow_consecutive_login_attempts` = 0: tanpa cek kunci, tetapi tracker tetap menulis dengan bawaan (3, 300).
    #[tokio::test]
    async fn tracking_mati_tetap_menulis() {
        let clock = Arc::new(FixedClock::new(datetime!(2026-12-14 00:00 UTC)));
        let mut ctx = ctx_with(&[("allow_login_after_fail", 60)], clock.clone(), None);
        for _ in 0..20 {
            let t = get_login_attempt_tracker(&mut ctx, Some("x@example.com"), true)
                .await
                .unwrap();
            assert_eq!((t.max_failed(), t.lock_interval_secs()), (3, 300));
            t.add_failure_attempt(&mut ctx).await.unwrap();
            clock.advance(time::Duration::seconds(10));
        }
        let t = LoginAttemptTracker::new(Some("x@example.com"), 3, 300);
        // 20 kegagalan dalam 200 detik (< 300): count 20, tidak pernah ditolak.
        assert_eq!(t.state(&ctx).await.unwrap().count, Some(20));
        // Jendela bawaan 300 detik: kegagalan pada detik 310 sejak yang pertama memulai ulang.
        clock.set(datetime!(2026-12-14 00:05:10 UTC));
        t.add_failure_attempt(&mut ctx).await.unwrap();
        assert_eq!(t.state(&ctx).await.unwrap().count, Some(1));
    }

    /// Kunci `None`: baca kosong, tulis no-op; `delete_login_failed_cache` hanya menghapus count.
    #[tokio::test]
    async fn kunci_none_dan_hapus_count_saja() {
        let clock = Arc::new(FixedClock::new(datetime!(2026-12-14 00:00 UTC)));
        let mut ctx = ctx_with(&[], clock, None);
        let none = LoginAttemptTracker::new(None, 3, 300);
        none.add_failure_attempt(&mut ctx).await.unwrap();
        none.add_success_attempt(&mut ctx).await.unwrap();
        assert_eq!(none.state(&ctx).await.unwrap(), AttemptState::default());
        assert!(none.is_user_allowed(&mut ctx).await.unwrap());
        // Kunci kosong: hget mengembalikan None (kunci falsy) walau hset menulis.
        let empty = LoginAttemptTracker::new(Some(""), 3, 300);
        empty.add_failure_attempt(&mut ctx).await.unwrap();
        empty.add_failure_attempt(&mut ctx).await.unwrap();
        assert_eq!(empty.state(&ctx).await.unwrap(), AttemptState::default());
        let u = LoginAttemptTracker::new(Some("u@example.com"), 3, 300);
        u.add_failure_attempt(&mut ctx).await.unwrap();
        delete_login_failed_cache(&ctx, "u@example.com")
            .await
            .unwrap();
        let state = u.state(&ctx).await.unwrap();
        assert_eq!(state.count, None);
        assert!(state.first_failed_us.is_some(), "waktu tidak dihapus");
    }

    /// Kontrak `for_user_and_ip`: IP dicek lebih dulu; IP terkunci melempar walau user bersih.
    #[tokio::test]
    async fn for_user_and_ip_ip_lebih_dulu() {
        let clock = Arc::new(FixedClock::new(datetime!(2026-12-14 00:00 UTC)));
        let settings = [
            ("allow_consecutive_login_attempts", 2),
            ("allow_login_after_fail", 60),
        ];
        let mut ctx = ctx_with(&settings, clock, None);
        let v = LoginAttemptTracker::for_user_and_ip(&mut ctx, "u@example.com")
            .await
            .unwrap();
        assert_eq!(
            v.iter().map(LoginAttemptTracker::key).collect::<Vec<_>>(),
            vec![Some("203.0.113.77"), Some("u@example.com")]
        );
        for _ in 0..3 {
            v[0].add_failure_attempt(&mut ctx).await.unwrap();
        }
        let err = LoginAttemptTracker::for_user_and_ip(&mut ctx, "u@example.com")
            .await
            .err()
            .unwrap();
        assert_eq!(err.exc, ExcType::SecurityException);
    }

    /// Redis Karat nyata (`KARAT_TEST_REDIS`): dua `Site` dengan koneksi Redis terpisah (padanan dua proses Karat)
    /// berbagi hash `login_failed_*` per prefix DB; kegagalan berselang-seling mengunci di keduanya, sukses di satu
    /// proses membuka di proses lain. Prefix acak per uji, dihapus sesudahnya.
    #[tokio::test]
    async fn redis_nyata_dua_site_berbagi_tracker() {
        let Some(url) = std::env::var("KARAT_TEST_REDIS")
            .ok()
            .filter(|u| !u.is_empty())
        else {
            eprintln!("KARAT_TEST_REDIS tidak diset, uji Redis dilewati");
            return;
        };
        let db = format!("karat_test_tracker_{}", std::process::id());
        let _a9 = A9Keys::new(&url, &db);
        let mk = || {
            let backend: Arc<dyn karat_core::cache::CacheBackend> =
                Arc::new(karat_db::cache::RedisBackend::new(&url));
            let opts = sqlx::mysql::MySqlConnectOptions::new()
                .host("127.0.0.1")
                .port(1);
            let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
            Arc::new(karat_core::Site::new(
                "test.localhost",
                karat_core::SiteConfig::default(),
                pool,
                karat_core::cache::SiteCache::new(backend, &db),
                Arc::default(),
            ))
        };
        let (sa, sb) = (mk(), mk());
        sa.cache.delete_pattern("*").await.unwrap();
        let clock = Arc::new(FixedClock::new(datetime!(2026-12-14 00:00 UTC)));
        let settings = [
            ("allow_consecutive_login_attempts", 10),
            ("allow_login_after_fail", 60),
        ];
        let mut a = ctx_with(&settings, clock.clone(), Some(sa.clone()));
        let mut b = ctx_with(&settings, clock.clone(), Some(sb));
        for i in 0..11 {
            let c = if i % 2 == 0 { &mut a } else { &mut b };
            let t = get_login_attempt_tracker(c, Some("u@example.com"), true)
                .await
                .unwrap();
            t.add_failure_attempt(c).await.unwrap();
        }
        for c in [&mut a, &mut b] {
            let err = get_login_attempt_tracker(c, Some("u@example.com"), true)
                .await
                .err()
                .map(|e| e.exc);
            assert_eq!(err, Some(ExcType::SecurityException));
        }
        let t = LoginAttemptTracker::new(Some("u@example.com"), 10, 60);
        assert_eq!(t.state(&b).await.unwrap().count, Some(11));
        t.add_success_attempt(&mut a).await.unwrap();
        assert!(
            get_login_attempt_tracker(&mut b, Some("u@example.com"), true)
                .await
                .is_ok()
        );
        sa.cache.delete_pattern("*").await.unwrap();
    }

    /// Dua `Ctx` (dua "proses") yang berbagi backend cache: kegagalan dari keduanya dihitung bersama, dan kunci yang
    /// dicapai di satu `Ctx` menolak login di `Ctx` lain (uji dua proses nyata: `tests/auth_db.rs`).
    #[tokio::test]
    async fn dua_ctx_berbagi_cache() {
        let clock = Arc::new(FixedClock::new(datetime!(2026-12-14 00:00 UTC)));
        let settings = [
            ("allow_consecutive_login_attempts", 10),
            ("allow_login_after_fail", 60),
        ];
        let a = ctx_with(&settings, clock.clone(), None);
        let site = a.site.clone();
        let mut a = a;
        let mut b = ctx_with(&settings, clock.clone(), Some(site));
        for i in 0..11 {
            let c = if i % 2 == 0 { &mut a } else { &mut b };
            let t = get_login_attempt_tracker(c, Some("u@example.com"), true)
                .await
                .unwrap();
            t.add_failure_attempt(c).await.unwrap();
        }
        for c in [&mut a, &mut b] {
            let err = get_login_attempt_tracker(c, Some("u@example.com"), true)
                .await
                .err()
                .map(|e| e.exc);
            assert_eq!(err, Some(ExcType::SecurityException));
        }
    }
}
