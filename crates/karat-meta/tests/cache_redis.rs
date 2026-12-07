//! FR-META-3 dan state Redis kelas A (M2-D4, tahap S13): dua registri `karat_db::Sites` pada sites dir dan DB
//! pribadi yang sama meniru dua proses Karat (masing-masing punya `CacheHub` dan bus pub/sub sendiri) di atas satu
//! Redis Karat. Diperiksa: perubahan meta, Single, dan `installed_apps` di satu "proses" terlihat di proses lain
//! setelah invalidasi (bukan sebelum), sambung ulang bus mengosongkan L1, dan state kelas A (`metadata_version`,
//! `_user_settings`) dibagi lewat Redis.
//!
//! Butuh DB pribadi berisi snapshot (`make karat-env`) yang config-nya menunjuk Redis Karat (`redis_cache`
//! `redis://127.0.0.1:6320`, ditulis `scripts/karat-env.sh`), bukan `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_m2s13 KARAT_SITES_DIR=var/sites-karat_m2s13 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m2s13 cargo test -p karat-meta --test cache_redis
//! ```
//!
//! Uji menulis DB pribadi itu (label DocField KT Simple, baris `tabSingles` KT Single) dan mengembalikannya di
//! akhir; kunci Redis yang dibuat dihapus. Koneksi yang diputus hanya koneksi bus milik uji (dikenali dari
//! `lib-ver` di `CLIENT LIST`). Tanpa `KARAT_TEST_SITES`, atau bila Redis config tidak terjangkau, uji dilewati.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::cache::CacheKind;
use karat_core::{AppFiles, Ctx, RequestHead, Site, SystemClock, Value};
use karat_http::ServerPaths;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const SITE: &str = "karat.localhost";

/// Uji di berkas ini berbagi DB, Redis, dan kanal invalidasi yang sama: `clear_doctype_cache` di satu uji menaikkan
/// epoch proses uji lain. Kunci ini membuat mereka berjalan bergiliran walau harness memakai banyak thread.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Satu "proses" Karat: registri `Sites` sendiri.
struct Proc {
    sites: karat_db::Sites,
    site: Arc<Site>,
}

impl Proc {
    async fn new(dir: &str) -> Self {
        let sites = karat_db::Sites::new(PathBuf::from(dir));
        let site = sites.get(SITE).await.unwrap();
        Self { sites, site }
    }

    fn hub(&self) -> Arc<karat_db::cache::CacheHub> {
        self.sites.cache_hub(&redis_url(&self.site))
    }

    async fn ctx(&self) -> Ctx {
        ctx_for(&self.site).await
    }

    /// Tunggu bus tersambung (langganan pertama menaikkan epoch `All`).
    async fn wait_bus(&self) {
        let hub = self.hub();
        wait_until("bus tersambung", || {
            hub.stats().connects.load(Ordering::Relaxed) >= 1
        })
        .await;
    }
}

/// Ctx request Administrator untuk `site`.
async fn ctx_for(site: &Arc<Site>) -> Ctx {
    let ss = karat_db::singles::get_detached(site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site.clone(),
        RequestHead::for_test("GET", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user("Administrator", Some("System User".into()));
    // Kanban dan `masked_fields` form meta lewat `PermBridge` (dipasang pipeline di produksi).
    ctx.ext
        .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    ctx.ext.insert(Arc::new(ServerPaths {
        apps: AppFiles::new(root.join("var/apps")),
        assets: root.join("var/assets"),
        sites: PathBuf::new(),
    }));
    ctx
}

/// Jalankan `body` di task sendiri (panic tertangkap), lalu `restore` selalu dijalankan, lalu panic diteruskan.
async fn run_then_restore<F, R>(body: F, restore: R)
where
    F: std::future::Future<Output = ()> + Send + 'static,
    R: std::future::Future<Output = ()>,
{
    let res = tokio::spawn(body).await;
    restore.await;
    if let Err(e) = res {
        std::panic::resume_unwind(e.into_panic());
    }
}

fn redis_url(site: &Site) -> String {
    site.config
        .str("redis_cache")
        .unwrap_or("redis://127.0.0.1:13311")
        .to_owned()
}

/// Dua proses, atau None bila `KARAT_TEST_SITES` tidak diset atau Redis tidak terjangkau.
async fn two_procs() -> Option<(Proc, Proc)> {
    let Ok(dir) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return None;
    };
    let a = Proc::new(&dir).await;
    if !a.site.cache.ping().await {
        eprintln!("Redis {} tidak terjangkau, dilewati", redis_url(&a.site));
        return None;
    }
    let b = Proc::new(&dir).await;
    a.wait_bus().await;
    b.wait_bus().await;
    Some((a, b))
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

/// Tulis lalu commit lewat koneksi pool sendiri (perubahan dari "luar" kedua proses).
async fn commit(site: &Site, sql: &str, args: &[Value]) {
    let mut tx = karat_db::Tx::new(site.pool.clone());
    karat_db::execute(&mut tx, sql, args).await.unwrap();
    tx.commit_and_chain().await.unwrap();
}

async fn title_label(ctx: &mut Ctx) -> String {
    // Transaksi baru supaya snapshot REPEATABLE READ melihat commit terakhir (seperti request baru).
    ctx.db.rollback_and_chain().await.unwrap();
    let meta = karat_meta::get_meta(ctx, "KT Simple").await.unwrap();
    meta.get_field("title")
        .and_then(|f| f.get_str("label"))
        .unwrap_or_default()
        .to_owned()
}

/// Perubahan DocField di DB terlihat di proses B hanya setelah proses A memanggil `clear_doctype_cache`
/// (`frappe.clear_cache(doctype=...)`), yang juga mengganti `metadata_version` bersama.
#[tokio::test]
async fn meta_diinvalidasi_lintas_proses() {
    let _serial = SERIAL.lock().await;
    let Some((a, b)) = two_procs().await else {
        return;
    };
    let site_a = a.site.clone();
    let body = async move {
        let mut ca = a.ctx().await;
        let mut cb = b.ctx().await;
        assert_eq!(title_label(&mut ca).await, "Title");
        assert_eq!(title_label(&mut cb).await, "Title");
        let form_b = karat_meta::get_form_meta(&mut cb, "KT Simple")
            .await
            .unwrap();
        let version0 = karat_meta::metadata_version(&b.site).await.unwrap();
        assert_eq!(
            karat_meta::metadata_version(&a.site).await.unwrap(),
            version0
        );

        set_title_label(&a.site, "Judul S13").await;
        // Tanpa invalidasi: L1 kedua proses masih memegang meta lama.
        assert_eq!(title_label(&mut cb).await, "Title");
        let before = b.site.epochs.current(CacheKind::Meta);
        karat_meta::clear_doctype_cache(&mut ca, "KT Simple")
            .await
            .unwrap();
        // Proses A langsung memuat ulang; B setelah pesan bus tiba.
        assert_eq!(title_label(&mut ca).await, "Judul S13");
        wait_until("epoch Meta B naik", || {
            b.site.epochs.current(CacheKind::Meta) > before
        })
        .await;
        assert_eq!(title_label(&mut cb).await, "Judul S13");
        let form_b2 = karat_meta::get_form_meta(&mut cb, "KT Simple")
            .await
            .unwrap();
        assert!(
            !Arc::ptr_eq(&form_b, &form_b2),
            "form meta B dibangun ulang"
        );
        // reset_metadata_version: nilai baru yang sama untuk kedua proses.
        let version1 = karat_meta::metadata_version(&b.site).await.unwrap();
        assert_ne!(version1, version0);
        assert_eq!(version1.len(), 56);
        assert_eq!(
            karat_meta::metadata_version(&a.site).await.unwrap(),
            version1
        );
        ca.db.rollback_and_chain().await.unwrap();
        cb.db.rollback_and_chain().await.unwrap();
    };
    run_then_restore(body, async {
        set_title_label(&site_a, "Title").await;
        let mut ctx = ctx_for(&site_a).await;
        karat_meta::clear_doctype_cache(&mut ctx, "KT Simple")
            .await
            .unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
    })
    .await;
}

async fn set_title_label(site: &Site, label: &str) {
    commit(
        site,
        "UPDATE `tabDocField` SET `label` = ? WHERE `parent` = 'KT Simple' AND `fieldname` = 'title'",
        &[Value::from(label)],
    )
    .await;
}

/// `clear_doctype_cache` menghapus kunci Redis yang memuat nama DocType (glob peka huruf), hash
/// `doctype_cache_keys` field DocType itu, dan kunci DocType parent Table; kunci lain tetap.
#[tokio::test]
async fn clear_doctype_cache_menghapus_kunci_redis() {
    let _serial = SERIAL.lock().await;
    let Some((a, _b)) = two_procs().await else {
        return;
    };
    let mut ca = a.ctx().await;
    let cache = &a.site.cache;
    let keys = [
        "s13_uji::KT Child::x",
        "s13_uji::KT Parent::x",
        "s13_uji::kt child::x",
        "s13_uji::lain",
    ];
    for k in keys {
        cache.set(k, &1, None).await.unwrap();
    }
    cache.hset("workflow", "KT Child", &"").await.unwrap();
    cache.hset("workflow", "s13_uji", &"").await.unwrap();
    karat_meta::clear_doctype_cache(&mut ca, "KT Child")
        .await
        .unwrap();
    let left = cache.get_keys("s13_uji").await.unwrap();
    let db = cache.db_name().to_owned();
    // KT Parent punya field Table ke KT Child (`_clear_doctype_cache_from_redis` membersihkan parent juga).
    assert_eq!(
        left.iter()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>(),
        [
            format!("{db}|s13_uji::kt child::x"),
            format!("{db}|s13_uji::lain")
        ]
        .iter()
        .map(String::as_str)
        .collect()
    );
    assert_eq!(cache.hkeys("workflow").await.unwrap(), vec!["s13_uji"]);
    cache.delete_keys("s13_uji").await.unwrap();
    cache.hdel("workflow", &["s13_uji"]).await.unwrap();
}

/// Single dan `installed_apps`: L1 proses B dibuang lewat pesan bus dari proses A.
#[tokio::test]
async fn single_dan_installed_apps_lintas_proses() {
    let _serial = SERIAL.lock().await;
    let Some((a, b)) = two_procs().await else {
        return;
    };
    let site_a = a.site.clone();
    let body = async move {
        let probe =
            |doc: &karat_core::SingleDoc| doc.values.get("karat_s13_probe").cloned().flatten();
        let before = karat_db::singles::get_detached(&b.site, "KT Single")
            .await
            .unwrap();
        assert_eq!(probe(&before), None);
        commit(
            &a.site,
            "INSERT INTO `tabSingles` (`doctype`, `field`, `value`) VALUES ('KT Single', 'karat_s13_probe', 'x')",
            &[],
        )
        .await;
        let cached = karat_db::singles::get_detached(&b.site, "KT Single")
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&before, &cached), "tanpa invalidasi: L1 lama");
        let epoch = b.site.epochs.current(CacheKind::Singles);
        karat_db::singles::clear_cache(&a.site, "KT Single")
            .await
            .unwrap();
        wait_until("epoch Singles B naik", || {
            b.site.epochs.current(CacheKind::Singles) > epoch
        })
        .await;
        let after = karat_db::singles::get_detached(&b.site, "KT Single")
            .await
            .unwrap();
        assert_eq!(probe(&after).as_deref(), Some("x"));

        let mut cb = b.ctx().await;
        let apps = karat_db::globals::installed_apps(&b.site, &mut cb.db)
            .await
            .unwrap();
        assert_eq!(*apps, vec!["frappe", "karat_fixtures"]);
        let epoch = b.site.epochs.current(CacheKind::InstalledApps);
        karat_db::globals::clear_installed_apps(&a.site)
            .await
            .unwrap();
        wait_until("epoch InstalledApps B naik", || {
            b.site.epochs.current(CacheKind::InstalledApps) > epoch
        })
        .await;
        let apps2 = karat_db::globals::installed_apps(&b.site, &mut cb.db)
            .await
            .unwrap();
        assert!(!Arc::ptr_eq(&apps, &apps2), "dimuat ulang");
        cb.db.rollback_and_chain().await.unwrap();
    };
    run_then_restore(body, async {
        commit(
            &site_a,
            "DELETE FROM `tabSingles` WHERE `doctype` = 'KT Single' AND `field` = 'karat_s13_probe'",
            &[],
        )
        .await;
        karat_db::singles::clear_cache(&site_a, "KT Single").await.unwrap();
    })
    .await;
}

/// Bus proses B putus lalu tersambung ulang: pesan selama putus tidak diketahui, jadi semua L1 B dikosongkan
/// (epoch `All`) dan meta dimuat ulang.
#[tokio::test]
async fn sambung_ulang_bus_mengosongkan_l1() {
    let _serial = SERIAL.lock().await;
    let Some((_a, b)) = two_procs().await else {
        return;
    };
    let mut cb = b.ctx().await;
    let m1 = karat_meta::get_meta(&mut cb, "KT Simple").await.unwrap();
    let m2 = karat_meta::get_meta(&mut cb, "KT Simple").await.unwrap();
    assert!(Arc::ptr_eq(&m1, &m2), "L1");
    let hub = b.hub();
    let connects = hub.stats().connects.load(Ordering::Relaxed);
    let all = b.site.epochs.current(CacheKind::All);
    kill_bus(&redis_url(&b.site), hub.bus_tag());
    wait_until("bus B tersambung ulang", || {
        hub.stats().connects.load(Ordering::Relaxed) > connects
    })
    .await;
    assert!(b.site.epochs.current(CacheKind::All) > all);
    let m3 = karat_meta::get_meta(&mut cb, "KT Simple").await.unwrap();
    assert!(!Arc::ptr_eq(&m1, &m3), "L1 dikosongkan, meta dimuat ulang");
    cb.db.rollback_and_chain().await.unwrap();
}

/// State kelas A dibagi lewat Redis: setelan user disimpan proses A terbaca proses B.
#[tokio::test]
async fn user_settings_lintas_proses() {
    let _serial = SERIAL.lock().await;
    let Some((a, b)) = two_procs().await else {
        return;
    };
    use karat_meta::user_settings::{HASH, get_user_settings, save};
    let dt = "karat-s13-uji-user-settings";
    let field = format!("{dt}::Administrator");
    a.site.cache.hdel(HASH, &[&field]).await.unwrap();
    let mut ca = a.ctx().await;
    let mut cb = b.ctx().await;
    assert_eq!(get_user_settings(&mut cb, dt, false).await.unwrap(), "{}");
    save(&mut ca, dt, r#"{"last_view": "Report"}"#)
        .await
        .unwrap();
    assert_eq!(
        get_user_settings(&mut cb, dt, false).await.unwrap(),
        r#"{"last_view": "Report"}"#
    );
    a.site.cache.hdel(HASH, &[&field]).await.unwrap();
    ca.db.rollback_and_chain().await.unwrap();
    cb.db.rollback_and_chain().await.unwrap();
}

/// `CLIENT KILL ID` untuk koneksi bus uji (`lib-ver` = `tag`), lewat RESP inline di koneksi TCP sendiri.
fn kill_bus(url: &str, tag: &str) {
    let addr = url
        .trim_start_matches("redis://")
        .split('/')
        .next()
        .unwrap()
        .to_owned();
    let mut conn = std::net::TcpStream::connect(&addr).unwrap();
    conn.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    conn.write_all(b"CLIENT LIST\r\n").unwrap();
    let mut reader = BufReader::new(conn.try_clone().unwrap());
    let mut header = String::new();
    reader.read_line(&mut header).unwrap();
    let len: usize = header.trim_start_matches('$').trim().parse().unwrap();
    let mut body = vec![0u8; len + 2];
    reader.read_exact(&mut body).unwrap();
    let list = String::from_utf8_lossy(&body);
    let ver = format!("lib-ver={tag}");
    let name = format!("lib-name={}", karat_db::cache::BUS_LIB_NAME);
    let line = list
        .lines()
        .find(|l| l.split(' ').any(|kv| kv == ver) && l.split(' ').any(|kv| kv == name))
        .expect("koneksi bus uji ada di CLIENT LIST");
    let id = line
        .split(' ')
        .find_map(|kv| kv.strip_prefix("id="))
        .unwrap()
        .to_owned();
    conn.write_all(format!("CLIENT KILL ID {id}\r\n").as_bytes())
        .unwrap();
    let mut reply = String::new();
    reader.read_line(&mut reply).unwrap();
    assert_eq!(reply.trim(), ":1", "CLIENT KILL ID {id}");
}
