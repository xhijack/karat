//! FR-META-3 and class A Redis state (M2-D4, stage S13): two `karat_db::Sites` registries on the same private sites dir
//! and DB imitate two Karat processes (each with its own `CacheHub` and pub/sub bus) on top of one Karat Redis.
//! Checked: a change of meta, Single, and `installed_apps` in one "process" is visible in the other process after the
//! invalidation (not before), a bus reconnect empties the L1, and class A state (`metadata_version`, `_user_settings`)
//! is shared through Redis.
//!
//! Needs a private DB with the snapshot (`make karat-env`) whose config points to the Karat Redis (`redis_cache`
//! `redis://127.0.0.1:6320`, written by `scripts/karat-env.sh`), not `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_m2s13 KARAT_SITES_DIR=var/sites-karat_m2s13 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m2s13 cargo test -p karat-meta --test cache_redis
//! ```
//!
//! The tests write to that private DB (a DocField label of KT Simple, `tabSingles` rows of KT Single) and restore it at
//! the end; Redis keys they created are deleted. The only connections they cut are bus connections of the tests
//! (recognised by `lib-ver` in `CLIENT LIST`). Without `KARAT_TEST_SITES`, or when the Redis in the config is
//! unreachable, the tests are skipped.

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

/// The tests in this file share the same DB, Redis, and invalidation channel: `clear_doctype_cache` in one test raises
/// the epochs of another test's processes. This lock makes them run in turn even when the harness uses many threads.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// One Karat "process": its own `Sites` registry.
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

    /// Wait until the bus is connected (the first subscription raises the `All` epoch).
    async fn wait_bus(&self) {
        let hub = self.hub();
        wait_until("bus connected", || {
            hub.stats().connects.load(Ordering::Relaxed) >= 1
        })
        .await;
    }
}

/// Administrator request Ctx for `site`.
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
    // Kanban and `masked_fields` of form meta through `PermBridge` (installed by the pipeline in production).
    ctx.ext
        .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    ctx.ext.insert(Arc::new(ServerPaths {
        apps: AppFiles::new(root.join("var/apps")),
        assets: root.join("var/assets").into(),
        sites: PathBuf::new(),
    }));
    ctx
}

/// Run `body` in its own task (panics are caught), then `restore` always runs, then the panic is passed on.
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

/// Two processes, or None when `KARAT_TEST_SITES` is not set or Redis is unreachable.
async fn two_procs() -> Option<(Proc, Proc)> {
    let Ok(dir) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return None;
    };
    let a = Proc::new(&dir).await;
    if !a.site.cache.ping().await {
        eprintln!("Redis {} unreachable, skipped", redis_url(&a.site));
        return None;
    }
    let b = Proc::new(&dir).await;
    a.wait_bus().await;
    b.wait_bus().await;
    Some((a, b))
}

/// Wait until `cond` is true (10 seconds at most).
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

/// Write and commit through a separate pool connection (a change from "outside" both processes).
async fn commit(site: &Site, sql: &str, args: &[Value]) {
    let mut tx = karat_db::Tx::new(site.pool.clone());
    karat_db::execute(&mut tx, sql, args).await.unwrap();
    tx.commit_and_chain().await.unwrap();
}

async fn title_label(ctx: &mut Ctx) -> String {
    // A new transaction so that the REPEATABLE READ snapshot sees the last commit (like a new request).
    ctx.db.rollback_and_chain().await.unwrap();
    let meta = karat_meta::get_meta(ctx, "KT Simple").await.unwrap();
    meta.get_field("title")
        .and_then(|f| f.get_str("label"))
        .unwrap_or_default()
        .to_owned()
}

/// A DocField change in the DB is visible in process B only after process A calls `clear_doctype_cache`
/// (`frappe.clear_cache(doctype=...)`), which also replaces the shared `metadata_version`.
#[tokio::test]
async fn meta_invalidated_across_processes() {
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
        // Without invalidation: the L1 of both processes still holds the old meta.
        assert_eq!(title_label(&mut cb).await, "Title");
        let before = b.site.epochs.current(CacheKind::Meta);
        karat_meta::clear_doctype_cache(&mut ca, "KT Simple")
            .await
            .unwrap();
        // Process A reloads at once; B after the bus message arrives.
        assert_eq!(title_label(&mut ca).await, "Judul S13");
        wait_until("Meta epoch on B goes up", || {
            b.site.epochs.current(CacheKind::Meta) > before
        })
        .await;
        assert_eq!(title_label(&mut cb).await, "Judul S13");
        let form_b2 = karat_meta::get_form_meta(&mut cb, "KT Simple")
            .await
            .unwrap();
        assert!(!Arc::ptr_eq(&form_b, &form_b2), "form meta on B is rebuilt");
        // reset_metadata_version: the same new value for both processes.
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

/// `clear_doctype_cache` deletes the Redis keys that contain the DocType name (case-sensitive glob), that DocType's
/// field in the `doctype_cache_keys` hashes, and the keys of its Table parent DocType; other keys stay.
#[tokio::test]
async fn clear_doctype_cache_deletes_redis_keys() {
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
    // KT Parent has a Table field to KT Child (`_clear_doctype_cache_from_redis` clears the parent too).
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

/// Single and `installed_apps`: the L1 of process B is dropped through a bus message from process A.
#[tokio::test]
async fn single_and_installed_apps_across_processes() {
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
        assert!(
            Arc::ptr_eq(&before, &cached),
            "without invalidation: the old L1"
        );
        let epoch = b.site.epochs.current(CacheKind::Singles);
        karat_db::singles::clear_cache(&a.site, "KT Single")
            .await
            .unwrap();
        wait_until("Singles epoch on B goes up", || {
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
        wait_until("InstalledApps epoch on B goes up", || {
            b.site.epochs.current(CacheKind::InstalledApps) > epoch
        })
        .await;
        let apps2 = karat_db::globals::installed_apps(&b.site, &mut cb.db)
            .await
            .unwrap();
        assert!(!Arc::ptr_eq(&apps, &apps2), "reloaded");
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

/// A request in process B whose transaction was already open when process A committed the change loads Single and
/// `installed_apps` from its old read view. Those values must not be stored in B's L1 after the invalidation has
/// arrived: the next request reads the new values (K-M6-111).
#[tokio::test]
async fn old_transaction_does_not_fill_l1_after_invalidation() {
    let _serial = SERIAL.lock().await;
    let Some((a, b)) = two_procs().await else {
        return;
    };
    let site_a = a.site.clone();
    let body = async move {
        let probe =
            |doc: &karat_core::SingleDoc| doc.values.get("karat_s13_probe").cloned().flatten();
        let mut old = b.ctx().await;
        // The read view of this request forms here, before the commit of process A.
        karat_db::sql(&mut old.db, "SELECT `name` FROM `tabUser` LIMIT 1", &[])
            .await
            .unwrap();
        commit(
            &a.site,
            "INSERT INTO `tabSingles` (`doctype`, `field`, `value`) VALUES ('KT Single', 'karat_s13_probe', 'x')",
            &[],
        )
        .await;
        karat_db::singles::clear_cache(&a.site, "KT Single")
            .await
            .unwrap();
        karat_db::globals::clear_installed_apps(&a.site)
            .await
            .unwrap();
        // B has processed A's message once B's own message comes back.
        assert!(b.sites.sync_buses(Duration::from_secs(10)).await);
        let doc = karat_db::singles::get(&b.site, &mut old.db, "KT Single")
            .await
            .unwrap();
        assert_eq!(probe(&doc), None, "old read view");
        let apps = karat_db::globals::installed_apps(&b.site, &mut old.db)
            .await
            .unwrap();
        old.db.rollback_and_chain().await.unwrap();
        let mut new = b.ctx().await;
        let doc = karat_db::singles::get(&b.site, &mut new.db, "KT Single")
            .await
            .unwrap();
        assert_eq!(
            probe(&doc).as_deref(),
            Some("x"),
            "L1 filled by the old read view"
        );
        let apps2 = karat_db::globals::installed_apps(&b.site, &mut new.db)
            .await
            .unwrap();
        assert!(
            !Arc::ptr_eq(&apps, &apps2),
            "L1 filled by the old read view"
        );
        // A transaction opened after the invalidation fills the L1 as usual.
        let again = karat_db::singles::get(&b.site, &mut new.db, "KT Single")
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&doc, &again));
        new.db.rollback_and_chain().await.unwrap();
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

/// Form meta reads Client Script, Print Format, and Workflow through the request transaction. A form built from a read
/// view older than the last invalidation is used by that request only; the next request builds it again (K-M6-111).
#[tokio::test]
async fn form_meta_from_old_transaction_not_stored() {
    const NAME: &str = "KT Simple-karat-s111";
    let _serial = SERIAL.lock().await;
    let Some((a, b)) = two_procs().await else {
        return;
    };
    let site_a = a.site.clone();
    let body = async move {
        let present = |f: &karat_meta::FormMeta| match f.asset("__custom_js") {
            Some(karat_meta::Asset::Str(s)) => s.contains("karat_s111_probe"),
            _ => panic!("__custom_js must be a string"),
        };
        let mut ca = a.ctx().await;
        let mut old = b.ctx().await;
        // The read view of this request forms here, before the commit of process A.
        karat_db::sql(&mut old.db, "SELECT `name` FROM `tabUser` LIMIT 1", &[])
            .await
            .unwrap();
        commit(
            &a.site,
            "INSERT INTO `tabClient Script` (`name`, `creation`, `modified`, `dt`, `view`, `enabled`, `script`) \
             VALUES (?, NOW(6), NOW(6), 'KT Simple', 'Form', 1, '// karat_s111_probe')",
            &[Value::from(NAME)],
        )
        .await;
        karat_meta::clear_doctype_cache(&mut ca, "KT Simple")
            .await
            .unwrap();
        ca.db.rollback_and_chain().await.unwrap();
        assert!(b.sites.sync_buses(Duration::from_secs(10)).await);
        let form = karat_meta::get_form_meta(&mut old, "KT Simple")
            .await
            .unwrap();
        assert!(!present(&form), "old read view");
        old.db.rollback_and_chain().await.unwrap();
        let mut new = b.ctx().await;
        let form = karat_meta::get_form_meta(&mut new, "KT Simple")
            .await
            .unwrap();
        assert!(
            present(&form),
            "L1 filled with a form from the old read view"
        );
        // A transaction opened after the invalidation fills the L1: after the script is deleted without invalidation,
        // the form stays.
        new.db.rollback_and_chain().await.unwrap();
        commit(
            &a.site,
            "DELETE FROM `tabClient Script` WHERE `name` = ?",
            &[Value::from(NAME)],
        )
        .await;
        let form = karat_meta::get_form_meta(&mut new, "KT Simple")
            .await
            .unwrap();
        assert!(present(&form), "L1 is filled");
        new.db.rollback_and_chain().await.unwrap();
    };
    run_then_restore(body, async {
        commit(
            &site_a,
            "DELETE FROM `tabClient Script` WHERE `name` = ?",
            &[Value::from(NAME)],
        )
        .await;
        let mut ctx = ctx_for(&site_a).await;
        karat_meta::clear_doctype_cache(&mut ctx, "KT Simple")
            .await
            .unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
    })
    .await;
}

/// The bus of process B drops and reconnects: messages during the gap are unknown, so all of B's L1 is emptied
/// (epoch `All`) and meta is reloaded.
#[tokio::test]
async fn bus_reconnect_empties_l1() {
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
    wait_until("bus of B reconnected", || {
        hub.stats().connects.load(Ordering::Relaxed) > connects
    })
    .await;
    assert!(b.site.epochs.current(CacheKind::All) > all);
    let m3 = karat_meta::get_meta(&mut cb, "KT Simple").await.unwrap();
    assert!(!Arc::ptr_eq(&m1, &m3), "L1 cleared, meta reloaded");
    cb.db.rollback_and_chain().await.unwrap();
}

/// Class A state is shared through Redis: user settings saved by process A are read by process B.
#[tokio::test]
async fn user_settings_across_processes() {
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

/// `CLIENT KILL ID` for the test's bus connection (`lib-ver` = `tag`), through inline RESP on a separate TCP
/// connection.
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
        .expect("the test bus connection is in CLIENT LIST");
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
