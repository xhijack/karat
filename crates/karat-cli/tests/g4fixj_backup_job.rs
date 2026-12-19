//! G4C-1 (K-M5-76 b, lajur G4-fix-j): `schedule_files_backup` memakai registri antrean, bukan penanda cache site.
//! Upstream `frappe/desk/page/backups/backups.py:schedule_files_backup` memeriksa `get_jobs(site, queue="long")`
//! (`utils/background_jobs.py`: `q.job_ids` ditambah `get_running_jobs_in_queue`), yang tidak tersentuh
//! `frappe.clear_cache`. Sebelum G4-fix-j Karat menyimpan id job berjalan di kunci cache site `karat:backups:files_job`
//! yang ditulis badan job dan ikut terhapus `clear_site_cache` (`karat clear-cache`), sehingga job kedua di-enqueue
//! selagi job pertama masih started (bukti review G4 di `karat_m5r43`).
//!
//! Uji ini mendorong envelope `backup_files_and_notify_user` ke antrean Redis site uji, mengambilnya sendiri (status
//! `started`, tanpa badan job), lalu memeriksa [`files_backup_pending`] sebelum dan sesudah `clear_site_cache`, dan
//! sesudah job selesai. Nama site acak (direktori sites sementara yang memakai DB dan Redis site sumber), jadi job
//! yang terambil worker lain gagal mencari site dan tidak pernah menjalankan backup; kunci job dihapus di akhir.
//! `clear_site_cache` menghapus kunci cache `<db>|*` non-persisten site sumber, jadi biner ini hanya berisi satu uji
//! (serial, aturan A9, K-M5-9).
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5g42 cargo test -p karat-cli --test g4fixj_backup_job
//! ```
//!
//! Tanpa `KARAT_TEST_SITES` (atau dengan `KARAT_JOBS_BACKEND=inline`) uji dilewati. Jangan jalankan selagi
//! `karat worker` melayani DB yang sama (worker bisa mengambil job uji lebih dulu).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_cli::admin::backups_page::{BACKUP_FILES_AND_NOTIFY_USER, files_backup_pending};
use karat_core::jobs::{JobEnvelope, JobId, QueueName};
use karat_core::{Ctx, RequestHead, SystemClock};
use karat_jobs::queue::{Outcome, RedisClients, SiteQueue, redis_queue_url};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Direktori sites sementara di bawah `target/` (bukan disk root), dihapus saat drop.
struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[tokio::test]
async fn penanda_job_backup_dari_registri_antrean() {
    let Ok(src) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("dilewati: KARAT_TEST_SITES tidak diset");
        return;
    };
    if !matches!(
        karat_jobs::JobsBackend::from_env(),
        Ok(karat_jobs::JobsBackend::Redis)
    ) {
        eprintln!("dilewati: KARAT_JOBS_BACKEND bukan redis");
        return;
    }
    let src = PathBuf::from(src);
    let tag = karat_core::random::generate_hash(10).unwrap();
    let site_name = format!("g4fixj-{tag}.localhost");
    let w = Work(
        workspace()
            .join("target")
            .join(format!("g4fixj-backup-job-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&w.0);
    std::fs::create_dir_all(w.0.join(&site_name)).unwrap();
    std::fs::copy(
        src.join("karat.localhost/site_config.json"),
        w.0.join(&site_name).join("site_config.json"),
    )
    .unwrap();
    if src.join("common_site_config.json").exists() {
        std::fs::copy(
            src.join("common_site_config.json"),
            w.0.join("common_site_config.json"),
        )
        .unwrap();
    }
    let site = karat_db::Sites::new(w.0.clone())
        .get(&site_name)
        .await
        .unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("POST", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user("Administrator", Some("System User".into()));
    let clients = RedisClients::default();
    let q = SiteQueue::new(
        clients.get(redis_queue_url(&ctx.site)),
        ctx.site.cache.db_name(),
    );
    let id = JobId(format!("g4fixj-{tag}"));
    let env = JobEnvelope {
        id: id.clone(),
        site: site_name.clone(),
        method: BACKUP_FILES_AND_NOTIFY_USER.to_owned(),
        queue: QueueName::Long,
        timeout: QueueName::Long.default_timeout(),
        event: None,
        job_name: None,
        is_async: true,
        at_front: true,
        user: "Administrator".to_owned(),
        kwargs: Default::default(),
    };

    assert!(!files_backup_pending(&ctx).await.unwrap(), "awal");
    let now = karat_jobs::queue::now_ms(&SystemClock);
    q.push(&env, now, 60, 60).await.unwrap();
    let check = async |ctx: &Ctx, what: &str| -> bool {
        files_backup_pending(ctx)
            .await
            .unwrap_or_else(|e| panic!("{what}: {e:?}"))
    };
    assert!(check(&ctx, "antre").await, "job antre di q:long");

    // Ambil job (status started) tanpa menjalankan badannya. Job lain di depan antrean (tidak diharapkan di DB uji)
    // dikembalikan ke depan.
    let token = format!("tok-{tag}");
    let mut taken = Vec::new();
    loop {
        let d = q
            .dequeue(&[QueueName::Long], now, 600_000, &token, "g4fixj-uji")
            .await
            .unwrap()
            .expect("job uji tidak ada di q:long");
        if d.env.id == id {
            break;
        }
        taken.push(d.env);
    }
    for other in taken.into_iter().rev() {
        let _ = q.push(&other, now, 60, 60).await;
    }
    assert!(
        q.ids(QueueName::Long)
            .await
            .unwrap()
            .iter()
            .all(|i| *i != id.0)
    );
    assert!(
        q.started_ids(QueueName::Long)
            .await
            .unwrap()
            .contains(&id.0)
    );
    assert!(
        check(&ctx, "started").await,
        "job berjalan (registri started)"
    );

    // `karat clear-cache` = `clear_site_cache`: registri antrean persisten, jawaban tetap "already queued".
    karat_meta::cache::clear_site_cache(&mut ctx).await.unwrap();
    assert!(
        check(&ctx, "sesudah clear-cache").await,
        "job berjalan sesudah clear-cache"
    );

    // Selesai: tidak antre lagi.
    assert!(
        q.finish(&id, QueueName::Long, &token, &Outcome::Finished, now)
            .await
            .unwrap()
    );
    assert!(!check(&ctx, "selesai").await, "job selesai");
    q.delete(&id).await.unwrap();
}
