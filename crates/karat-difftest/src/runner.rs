//! Menjalankan satu skenario di kedua sisi dan membandingkan hasilnya per langkah.
//!
//! Urutan per langkah: render request per sisi (variabel sisi itu), kirim ke sisi A lalu
//! sisi B (serial, tidak paralel: login paralel Administrator bisa 500 di oracle), terapkan
//! `Set-Cookie` ke jar (kecuali langkah ber-header `Cookie` eksplisit, K-G1-5), ambil `capture`, masker, normalisasi token bersama, urutkan path
//! `unordered`/`unordered_keys`, bandingkan setiap path `expect_same`, lalu `db_check`.
//!
//! `deviation` memaafkan selisih langkah (status `DEV`), kecuali: selisih `error_shape` (ADR 0002),
//! body pada `HEAD`, kesalahan penulisan langkah, dan semua selisih pada self-check. `ignore` (setelah
//! `capture`) membuang key body yang disebut dari kedua sisi di semua mode; sisa langkah tetap ketat.
//!
//! Tambahan M3 (tahap S3, docs/m3/plan.md M3-D12, docs/m3/suite.md H1-H5/H7):
//!
//! - `${uniq}` per eksekusi skenario: sama di kedua sisi oracle vs Karat, `<uniq>a`/`<uniq>b` pada self-check dan
//!   keduanya disamarkan `<UNIQ>` di kedua sisi.
//! - Masker nilai per sisi: `sha256(sid)` `<SID_HASH>`, IP klien `<CLIENT_IP>` (dipelajari dari `tabUser.last_ip`
//!   setelah login setup bila skenario punya `db_check` atau dbdiff; skenario Guest/token memakai IP terakhir yang
//!   dipelajari sisi itu), nama DB `<DB>`. Dump `db_check` ikut dimasker.
//! - `volatile` (hanya self-check, atau `DIFFTEST_VOLATILE=always`): kecocokan regex skenario → `<Sn>`.
//! - `db_check.settle`: tunggu antrean job RQ oracle idle (hanya baca, `docker compose exec redis-queue`), lalu
//!   ulang dump sampai kedua sisi sama atau batas waktu habis.
//! - `db_check.decrypt`: token Fernet didekripsi dengan `encryption_key` site sebelum diurutkan dan dibandingkan.
//!
//! Tambahan M3 tahap S4 (docs/m3/plan.md M3-D12/M3-D13, docs/m3/suite.md H6/H8):
//!
//! - dbdiff skenario (`write/**` atau `db_diff: auto`; `--db-diff`): selisih isi DB per sisi selama langkah skenario
//!   (setelah login setup, sebelum logout teardown, antrean job oracle idle; [`crate::dbdiff`]) dibandingkan dan
//!   dilaporkan sebagai langkah tambahan `dbdiff`. Self-check `shared` tidak menjalankannya (kedua sisi satu DB).
//! - `isolation: reset`: tabel yang berubah dipulihkan dari DB pristine dan cache sisi dikosongkan sebelum login
//!   ([`ResetSetup`]). Tanpa izin pemulihan (oracle hidup) skenario dilaporkan `TIDAK-DIJALANKAN`, tidak pernah lulus.
//!   Self-check berjalan berurutan: reset, semua langkah sisi A, reset, semua langkah sisi B (direkam), lalu
//!   perbandingan per langkah atas rekaman (`Replay`).
//!
//! O4 M5 (tahap S3b, docs/m5/plan.md M5-D4, docs/m5/ci.md 6.1 butir 9 dan 7.5): di oracle vs Karat isi setiap tahap
//! per skenario dijalankan serentak di kedua sisi (`tokio::join!`): reset (koneksi admin per sisi, sesudah antrean job
//! kedua sisi idle), login setup, snapshot dbdiff, request dan langkah realtime, akhir dbdiff, dan logout teardown.
//! Batas antartahap dan antarlangkah tetap serial, jadi urutan request per sisi, atribusi log H5 per langkah, dan memo
//! antrean O3 tidak berubah; perbandingan dimulai sesudah kedua sisi selesai. Kegagalan satu sisi tidak menutupi sisi
//! lain (keduanya dilaporkan). Self-check tetap berurutan (satu oracle melayani kedua sisi; login paralel Administrator
//! ke oracle yang sama bisa 500). [`Options::serial_sides`] (`DIFFTEST_SERIAL_SIDES=1`, `--serial-sides`) kembali ke
//! perilaku berurutan lama. dbdiff akhir skenario `ddl: true` tetap berurutan (jarang; snapshot skema dan pristine).

use crate::db::{self, DbError, DumpRow};
use crate::dbdiff::{self, Delta, Snapshot};
use crate::diff::{Labels, diff_opt, drift};
use crate::encode::{form_body, query_string, request_target};
use crate::fsdiff::FsSource;
use crate::http::{CookieJar, HttpRequest, HttpResponse, Target, send};
use crate::logattr::{self, Attribution, KaratLog, LogTail, Phase};
use crate::normalize::{
    Bound, SideNorm, apply_volatile, build_doc, build_doc_checked, mask, mask_plain,
    normalize_pair, placeholders_in, sort_keys_at, sort_unordered,
};
use crate::oracle_jobs;
use crate::path::{ExpectPath, Root};
use crate::scenario::{
    Capture, DbCheck, FsCheck, Isolation, Loaded, RealtimeStep, Scenario, Step, default_password,
};
use crate::template::{Vars, render_str, render_value, value_text};
use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Toleransi pergeseran timestamp bawaan (detik).
pub const DEFAULT_TS_TOLERANCE: u64 = 300;

/// Jeda antar dump saat `settle` mengulang.
pub const DEFAULT_SETTLE_POLL: Duration = Duration::from_millis(250);

/// Batas tunggu antrean job oracle idle sebelum checksum akhir dbdiff (M3-D12: `settle` ≤ 5 s).
pub const DEFAULT_JOBS_SETTLE: Duration = Duration::from_millis(5000);

/// Batas tunggu antrean job oracle idle sebelum reset `isolation: reset` (H8). Bukan `settle` skenario M3-D12: reset
/// hanya sah bila tidak ada job yang menulis sesudah tabel dipulihkan (gaps V12), dan antrean sisa skenario shared
/// sebelumnya bisa lebih dari 5 s. Contoh gerbang G2: self-check `write/linked/cancel_all_hash` (dua sisi oracle, tanpa
/// dbdiff yang menunggu antrean) meninggalkan ±20 job `model/delete_doc.py:delete_dynamic_links` (±0,27 s per job,
/// satu worker RQ), sehingga reset `write/linked/cancel_all_submittable` sesudahnya gagal "belum idle" dengan batas 5 s.
/// Menunggu lebih lama tidak melonggarkan perbandingan apa pun.
pub const DEFAULT_RESET_JOBS_SETTLE: Duration = Duration::from_secs(60);

/// Tick scheduler oracle: `frappe/utils/scheduler.py: DEFAULT_SCHEDULER_TICK` (4 menit; `scheduler_tick_interval`
/// tidak diset di `oracle/`). `sleep_duration` menyelaraskan tick ke kelipatan 4 menit jam dinding
/// (`now.replace(second=0)` lalu `enqueue_events_for_all_sites`), jadi tick jatuh di detik Unix kelipatan 240 ditambah
/// pecahan detik dan waktu `frappe.init`/`connect`.
pub const ORACLE_SCHEDULER_TICK_SECS: u64 = 240;

/// Gladi ulang G4 (R2 `20261220T004710Z`): skenario yang memanggil `activate_scheduler`
/// ([`crate::scenario::activates_scheduler`], kini hanya `write/jobs/scheduled_job_type_stop`) membiarkan
/// `enable_scheduler` 1 dari langkah aktivasi sampai reset skenario berikutnya. Tick yang jatuh di jendela itu
/// meng-enqueue ±40 `run_scheduled_job` (`enqueue_events`: semua Scheduled Job Type snapshot jatuh tempo), sehingga dbdiff
/// skenario gagal "antrean job oracle belum idle" dan tulisan job itu hanya ada di satu sisi. Sesudah reset skenario
/// itu (scheduler mati lagi), runner menundanya bila tick berikut kurang dari [`SCHEDULER_TICK_BEFORE`] lagi (skenario
/// ±5 dtk di self-check, ±3 dtk di oracle vs Karat, ditambah reset skenario berikutnya) atau tick terakhir belum
/// [`SCHEDULER_TICK_AFTER`] berlalu. Tidak ada perbandingan yang dilonggarkan.
pub const SCHEDULER_TICK_BEFORE: Duration = Duration::from_secs(30);

/// Ekor sesudah batas tick (lihat [`SCHEDULER_TICK_BEFORE`]): scheduler membaca `enable_scheduler` ±0-2 dtk sesudah
/// batas kelipatan 240 dtk.
pub const SCHEDULER_TICK_AFTER: Duration = Duration::from_secs(8);

/// Lama tunda skenario yang menyalakan scheduler oracle pada detik Unix `now_unix` (lihat
/// [`SCHEDULER_TICK_BEFORE`]): `None` bila aman, selain itu sampai [`SCHEDULER_TICK_AFTER`] sesudah tick terdekat.
pub fn scheduler_tick_wait(now_unix: f64) -> Option<Duration> {
    let tick = ORACLE_SCHEDULER_TICK_SECS as f64;
    let since = now_unix.rem_euclid(tick);
    let until = tick - since;
    let after = SCHEDULER_TICK_AFTER.as_secs_f64();
    if since < after {
        Some(Duration::from_secs_f64(after - since))
    } else if until < SCHEDULER_TICK_BEFORE.as_secs_f64() {
        Some(Duration::from_secs_f64(until + after))
    } else {
        None
    }
}

pub use crate::oracle_jobs::DEFAULT_ORACLE_COMPOSE;

/// Nama langkah laporan dbdiff skenario.
pub const DBDIFF_STEP: &str = "dbdiff (isi DB)";

/// Dump palsu untuk uji runner: `(sisi, tabel, where) -> baris` (belum diurutkan ulang).
pub type FakeDb =
    Arc<dyn Fn(usize, &str, Option<&str>) -> Result<Vec<DumpRow>, DbError> + Send + Sync>;

/// Pembaca antrean job palsu untuk uji runner: jumlah job tertunda.
pub type FakeJobs = Arc<dyn Fn() -> Result<u64, String> + Send + Sync>;

/// Selisih dbdiff palsu untuk uji runner: sisi → selisih (dipanggil di akhir skenario atau fase sisi).
pub type FakeDelta = Arc<dyn Fn(usize) -> Result<Delta, String> + Send + Sync>;

/// Reset/pengosongan cache palsu untuk uji runner: sisi → hasil.
pub type FakeReset = Arc<dyn Fn(usize) -> Result<(), String> + Send + Sync>;

/// Kebijakan dbdiff skenario (`--db-diff`, `DIFFTEST_DBDIFF`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum)]
pub enum DbDiffPolicy {
    /// `write/**` dan skenario ber-`db_diff: auto` (M3-D13 butir 1).
    #[default]
    Auto,
    /// Tidak ada dbdiff (mis. run tanpa pemulihan oracle yang sedang ditulis agen lain).
    Off,
    /// Semua skenario kecuali `db_diff: off` (mengukur biaya untuk `desk/**`, plan bagian 5.1).
    All,
}

/// Bahan `isolation: reset` (H8).
#[derive(Clone)]
pub struct ResetSetup {
    /// Koneksi admin ke server MariaDB yang memuat DB pristine dan DB target, atau tiruan uji.
    pub admin: ResetDb,
    /// DB pristine (`scripts/harness.sh: ensure_pristine_db`).
    pub pristine: String,
    /// Per sisi: DB target dan pengosong cache, atau alasan reset tidak diizinkan (mis. oracle hidup).
    pub sides: [Result<ResetSide, String>; 2],
}

#[derive(Clone)]
pub enum ResetDb {
    Mysql(Box<MySqlConnectOptions>),
    Fake(FakeReset),
}

#[derive(Clone)]
pub struct ResetSide {
    pub db: String,
    pub flush: CacheFlush,
    /// Pemulihan berkas site sisi ini (H3, M4-D1): `None` = tidak dikonfigurasi (sebelum `fixtures/files.tar` ada).
    pub files: Option<FilesReset>,
    /// Sisi ini oracle hidup (DB site `oracle.localhost` proyek compose `karat-oracle`): reset DB, `FLUSHALL`, dan
    /// pemulihan berkas hanya di dalam jendela oracle (M5-D18 h butir 1, [`live_oracle_fence`]).
    pub live_oracle: bool,
}

/// Pagar oracle hidup (M5-D18 h butir 1, M5-D5 l): reset DB, `FLUSHALL` `redis-cache`, dan pemulihan berkas sisi
/// oracle hidup hanya bila proses ini membawa token jendela yang aktif (`fsrestore::inside_oracle_window`). Sisi
/// yang memakai proyek compose oracle (pengosong cache atau berkas lewat `docker compose`) dianggap oracle hidup
/// walau `live_oracle` salah. Pesan galat diawali `TIDAK-DIJALANKAN`.
pub fn live_oracle_fence(side: &ResetSide, inside_window: bool) -> Result<(), String> {
    let compose = matches!(side.flush, CacheFlush::OracleCompose(_))
        || matches!(side.files, Some(FilesReset::Oracle { .. }));
    // `fsrestore::is_live_oracle_db` (S2): DB tanpa awalan `karat_` = DB site oracle hidup buatan `bench new-site`.
    let live_db = crate::fsrestore::is_live_oracle_db(&side.db);
    if (side.live_oracle || compose || live_db) && !inside_window {
        return Err(format!(
            "TIDAK-DIJALANKAN: reset/flush oracle hidup ({}) di luar jendela oracle (M5-D18 h, M5-D5 l: \
             oracle_window_begin dulu, lalu export KARAT_ORACLE_WINDOW)",
            side.db
        ));
    }
    Ok(())
}

/// Pemulihan direktori berkas site satu sisi dari `fixtures/files.tar` sebelum skenario `isolation: reset` (H3).
/// Titik panggil `fsrestore::reset_files(side, sites, tar)` milik S2 ada di [`reset_files`].
#[derive(Clone)]
pub enum FilesReset {
    /// Site Karat lokal: `<sites>/<host>/{public,private}/files`.
    Karat {
        sites: PathBuf,
        host: String,
        tar: PathBuf,
    },
    /// Container `backend` oracle (proyek compose), hanya bila pemulihan oracle diizinkan (`DIFFTEST_RESET=all`).
    Oracle {
        project: String,
        host: String,
        tar: PathBuf,
    },
    /// Direktori site lokal lain: site oracle efemeral (OE, `DIFFTEST_ORACLE_FILES`, M5-D18 h butir 2), berisi
    /// `site_config.json`, `public/files`, `private/files`.
    Local {
        site_dir: PathBuf,
        tar: PathBuf,
    },
    Fake(FakeReset),
}

/// Konteks satu sisi untuk langkah realtime (M4-D1, `sio::run_step(&RealtimeStep, &SideCtx) -> StepResult`).
/// Dibangun runner per sisi per langkah; `RealtimeStep` sudah di-render dengan variabel sisi itu.
#[derive(Debug, Clone)]
pub struct SideCtx {
    /// Sisi (alamat, `Host`, `Origin`). Namespace socket.io = `/<host>`.
    pub target: Target,
    /// Header `Cookie` sesi user socket (`realtime.as`, login runner dengan jar terpisah); `None` = Guest.
    pub socket_cookie: Option<String>,
    /// Request langkah (pemicu, sesi user skenario) yang dikirim setelah semua `subscribe` di-ack.
    pub trigger: HttpRequest,
    /// Batas waktu per request HTTP.
    pub timeout: Duration,
}

/// Hasil langkah realtime satu sisi: respons pemicu dan event yang dikumpulkan (urutan kedatangan,
/// `{"event": <nama>, "data": <argumen>}`), menjadi akar path `realtime`.
#[derive(Debug, Clone)]
pub struct RealtimeOutput {
    pub response: HttpResponse,
    pub events: Vec<Value>,
}

/// Hasil `sio::run_step`; `Err` = langkah gagal di sisi itu (pesan masuk laporan).
pub type StepResult = Result<RealtimeOutput, String>;

/// Selisih sesudah - sebelum per entri `redis_check` (galat salah satu pembacaan menjadi galat entri itu).
fn redis_deltas(
    before: Vec<Result<i64, String>>,
    after: Vec<Result<i64, String>>,
) -> Vec<Result<i64, String>> {
    before
        .into_iter()
        .zip(after)
        .map(|(b, a)| match (b, a) {
            (Ok(b), Ok(a)) => Ok(a - b),
            (Err(e), _) => Err(format!("sebelum langkah: {e}")),
            (_, Err(e)) => Err(format!("sesudah langkah: {e}")),
        })
        .collect()
}

/// Baris laporan satu entri `redis_check` (kosong = sama): `delta: same` membandingkan selisih kedua sisi, angka
/// mewajibkan selisih kedua sisi tepat sebesar itu. Galat baca sisi mana pun = beda.
pub fn compare_redis(
    check: &crate::scenario::RedisCheck,
    got: [Result<i64, String>; 2],
    labels: Labels<'_>,
) -> Vec<String> {
    use crate::scenario::RedisDelta;
    let what = format!("redis_check `{}` ({})", check.key, check.kind.command());
    let [a, b] = got;
    match (a, b) {
        (Ok(a), Ok(b)) => {
            let ok = match check.delta {
                RedisDelta::Same => a == b,
                RedisDelta::Exact(n) => a == n && b == n,
            };
            if ok {
                Vec::new()
            } else {
                let want = match check.delta {
                    RedisDelta::Same => String::new(),
                    RedisDelta::Exact(n) => format!(", harap {n}"),
                };
                vec![format!(
                    "{what}: selisih {}={a} {}={b}{want}",
                    labels.a, labels.b
                )]
            }
        }
        (a, b) => [(a, labels.a), (b, labels.b)]
            .into_iter()
            .filter_map(|(r, l)| r.err().map(|e| format!("{what} di {l}: {e}")))
            .collect(),
    }
}

/// Titik panggil klien socket.io polling (H4, M4-D1): `crate::sio::run_step` (S4, 8a7a550).
pub async fn run_realtime(step: &RealtimeStep, ctx: &SideCtx) -> StepResult {
    crate::sio::run_step(step, ctx).await
}

/// Titik panggil pemulihan berkas (H3, M4-D1): `crate::fsrestore::reset_files` (S2) dengan direktori site sisi itu
/// (Karat: `<sites>/<host>`; oracle: `ORACLE_SITES_DIR/<host>` di container `backend`). Dipanggil hanya bila
/// `fixtures/files.tar` dikonfigurasi (`main.rs:reset_setup`), jadi skenario reset sebelum G1 tidak terpengaruh.
pub async fn reset_files(files: &FilesReset) -> Result<String, String> {
    use crate::fsrestore::{FsSide, ORACLE_SITES_DIR};
    let (side, site_dir, tar) = match files {
        FilesReset::Fake(f) => return f(usize::MAX).map(|()| "berkas: tiruan".to_owned()),
        FilesReset::Karat { sites, host, tar } => (FsSide::Local, sites.join(host), tar.clone()),
        FilesReset::Local { site_dir, tar } => (FsSide::Local, site_dir.clone(), tar.clone()),
        FilesReset::Oracle { project, host, tar } => (
            FsSide::OracleCompose {
                project: project.clone(),
            },
            PathBuf::from(ORACLE_SITES_DIR).join(host),
            tar.clone(),
        ),
    };
    let r = tokio::task::spawn_blocking(move || {
        crate::fsrestore::reset_files(&side, &site_dir, Some(&tar))
    })
    .await
    .map_err(|e| format!("pemulihan berkas: {e}"))?
    .map_err(|e| format!("pemulihan berkas: {e}"))?;
    Ok(format!(
        "berkas: {} anggota tar, {} berkas",
        r.members, r.files
    ))
}

/// Cara mengosongkan cache satu sisi setelah reset tabel.
#[derive(Clone)]
pub enum CacheFlush {
    /// `FLUSHALL` `redis-cache` oracle di proyek compose ini (hanya bila `DIFFTEST_RESET=all`).
    OracleCompose(String),
    /// Redis OE lewat TCP (`DIFFTEST_ORACLE_REDIS`, M5-D18 h butir 2): semua kunci selain antrean RQ `rq:*`
    /// ([`oracle_jobs::flush_oe_cache`]); OE memakai satu Redis untuk cache dan antrean.
    OeRedis(String),
    /// Kunci `<db>|*` di Redis Karat + `PUBLISH <db>|karat:invalidate {"kind":"all"}`.
    KaratRedis {
        addr: String,
        db: String,
    },
    Fake(FakeReset),
}

/// Pembaca `redis_check` tiruan untuk uji runner: (sisi, perintah, kunci lengkap) → jumlah elemen.
pub type FakeRedis = Arc<dyn Fn(usize, &str, &str) -> Result<i64, String> + Send + Sync>;

/// Sumber Redis `redis_check` satu sisi (G2-fix-c, permintaan handoff-s09 bagian 3). Kunci yang dibaca selalu
/// `<db>|<key>` (awalan `RedisWrapper.make_key` upstream; Karat memakai awalan DB yang sama) dan hanya dengan perintah
/// baca (`LLEN`/`ZCARD`).
#[derive(Clone)]
pub enum RedisSource {
    /// Redis lewat TCP: OE (`DIFFTEST_ORACLE_REDIS`, cache dan antrean satu Redis) atau Karat (`redis_cache` site).
    Tcp {
        addr: String,
        db: String,
    },
    /// `redis-cache` oracle hidup lewat `docker compose exec` (proyek compose), hanya di dalam jendela oracle.
    OracleCompose {
        project: String,
        db: String,
    },
    Fake(FakeRedis),
}

/// Sumber dump `db_check`.
#[derive(Clone)]
pub enum DbSource {
    /// Koneksi MariaDB dari [`Config::a_db`]/[`Config::b_db`].
    Mysql,
    Fake(FakeDb),
}

/// Cara menunggu job asinkron oracle sebelum `settle`.
#[derive(Clone)]
pub enum JobsProbe {
    /// Tidak menunggu (`DIFFTEST_ORACLE_JOBS=off`): `settle` hanya mengulang dump sampai sama.
    Off,
    /// `docker compose -p <Options::oracle_compose> exec -T redis-queue sh -c …` per pembacaan (hanya baca;
    /// `DIFFTEST_ORACLE_JOBS=docker`, jalan kembali O3).
    Docker,
    /// O3 (bawaan): satu proses `redis-cli` persisten di `redis-queue` (`EVAL_RO`), jatuh ke [`JobsProbe::Docker`]
    /// bila mati atau macet ([`oracle_jobs::QueueProbe`]).
    Persistent,
    /// Redis OE lewat TCP (`DIFFTEST_ORACLE_REDIS`, M5-D18 h butir 2): `EVAL_RO` `LLEN rq:queue:*` + `ZCARD rq:wip:*`
    /// ([`oracle_jobs::pending_jobs_tcp`]).
    Redis(String),
    Fake(FakeJobs),
}

/// Masa depan ber-`Box` (tanpa dependency `futures`).
pub type BoxFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// Selisih skema satu sisi terhadap DB pristine: baris laporan ternormalisasi (tanpa nama DB, A = pristine,
/// B = DB sisi) dan tabel yang skemanya berubah (sumber "sebelum" dbdiff isi [`DdlSnapshot`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SchemaReport {
    pub lines: Vec<String>,
    pub tables: std::collections::BTreeSet<String>,
}

/// dbdiff skema skenario `ddl: true` (docs/m5/plan.md tahap S3, M5-D18; implementasi [`SchemaDumpDiff`] di atas
/// `schema::SchemaDump::diff` S2). Dipanggil per sisi sesudah langkah skenario, sebelum logout teardown: selisih skema
/// DB `target` terhadap DB `pristine` (keduanya di server koneksi admin reset), lalu runner membandingkan baris kedua
/// sisi di langkah [`SCHEMA_STEP`].
pub trait SchemaDiffer: Send + Sync {
    fn delta<'a>(
        &'a self,
        admin: &'a MySqlConnectOptions,
        pristine: &'a str,
        target: &'a str,
    ) -> BoxFuture<'a, Result<SchemaReport, String>>;
}

/// Tanpa pembaca skema (uji): skenario `ddl: true` gagal di langkah [`SCHEMA_STEP`], bukan lulus diam.
pub struct NoSchemaDiff;

impl SchemaDiffer for NoSchemaDiff {
    fn delta<'a>(
        &'a self,
        _admin: &'a MySqlConnectOptions,
        _pristine: &'a str,
        _target: &'a str,
    ) -> BoxFuture<'a, Result<SchemaReport, String>> {
        Box::pin(async { Err("dbdiff skema tidak dikonfigurasi (NoSchemaDiff)".to_owned()) })
    }
}

/// Pembaca skema bawaan: `schema::SchemaDump::load` DB pristine dan DB sisi lewat satu koneksi admin, lalu
/// `SchemaDump::diff` (A = pristine, B = sisi; nama DB dinormalisasi S2).
pub struct SchemaDumpDiff;

impl SchemaDiffer for SchemaDumpDiff {
    fn delta<'a>(
        &'a self,
        admin: &'a MySqlConnectOptions,
        pristine: &'a str,
        target: &'a str,
    ) -> BoxFuture<'a, Result<SchemaReport, String>> {
        Box::pin(async move {
            use crate::schema::SchemaDump;
            let mut conn = db::connect(admin).await.map_err(|e| e.to_string())?;
            let p = SchemaDump::load(&mut conn, pristine)
                .await
                .map_err(|e| format!("skema pristine {pristine}: {e}"))?;
            let t = SchemaDump::load(&mut conn, target)
                .await
                .map_err(|e| format!("skema {target}: {e}"))?;
            let deltas = p.diff(&t);
            Ok(SchemaReport {
                // K-M5-73 (a): kolom dan tabel satu sisi membawa definisi dan posisinya (`schema::delta_lines`).
                lines: crate::schema::delta_lines(&deltas),
                tables: deltas
                    .iter()
                    .filter_map(|d| d.table().map(str::to_owned))
                    .collect(),
            })
        })
    }
}

/// Snapshot dbdiff isi skenario `ddl: true`: seperti `dbdiff::Snapshot` (checksum awal, baris sequence dan tabel
/// non-InnoDB dibaca saat `begin` (W4), sisanya lewat transaksi `WITH CONSISTENT SNAPSHOT`), tetapi isi "sebelum"
/// tabel yang skemanya berubah selama skenario diambil dari DB pristine (sisi baru saja di-reset ke pristine,
/// docs/m5/plan.md tahap S3): pembacaan snapshot atas tabel ber-DDL gagal ERROR 1412 "Table definition has changed".
pub struct DdlSnapshot {
    conn: MySqlConnection,
    before: dbdiff::Checksums,
    pre_rows: std::collections::BTreeMap<String, Vec<DumpRow>>,
    /// Tabel non-transaksional dan mode W4 (`dbdiff::MyisamMode`, sama dengan `dbdiff::Snapshot::begin`).
    non_tx: std::collections::BTreeSet<String>,
    mode: dbdiff::MyisamMode,
}

impl DdlSnapshot {
    pub async fn begin(opts: &MySqlConnectOptions) -> Result<Self, DbError> {
        let mode = dbdiff::MyisamMode::from_env()?;
        let mut conn = db::connect(opts).await?;
        let before = dbdiff::checksum_all(&mut conn, None).await?;
        let plain: Vec<String> = sqlx::query_scalar(
            "SELECT TABLE_NAME FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() \
             AND TABLE_TYPE = 'BASE TABLE' AND COALESCE(ENGINE, '') <> 'InnoDB'",
        )
        .fetch_all(&mut conn)
        .await?;
        let mut pre_rows = std::collections::BTreeMap::new();
        for t in before.sequences.iter().chain(plain.iter()) {
            pre_rows.insert(t.clone(), db::fetch_rows(&mut conn, t, None, None).await?);
        }
        sqlx::raw_sql("START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY")
            .execute(&mut conn)
            .await?;
        Ok(Self {
            conn,
            before,
            pre_rows,
            non_tx: plain.into_iter().collect(),
            mode,
        })
    }

    /// Selisih "sebelum" → keadaan sekarang di `after`; tabel di `ddl_tables` dibaca "sebelum"-nya dari `pristine`
    /// (koneksi ke DB pristine).
    ///
    /// K-M5-45 (d) (P3 handoff-s16): tabel yang di-ALTER lalu kembali ke skema pristine selama skenario (ADD COLUMN +
    /// `trim_table`, ADD/DROP UNIQUE) tidak ada di `ddl_tables`, tetapi snapshot konsisten tidak bisa dipercaya untuk
    /// tabel itu: MariaDB 11.8 menjawab ERROR 1412 "Table definition has changed", atau (tabel yang dibangun ulang
    /// `ALGORITHM=COPY`, tidak deterministik) mengembalikan isi **sekarang** tanpa galat. Karena itu "sebelum" setiap
    /// tabel yang isinya saat `begin` terbukti sama dengan pristine (`CHECKSUM TABLE` saat `begin` = pristine, ukuran
    /// kesamaan yang sama dengan deteksi tabel berubah dbdiff; sisi baru saja di-reset) dibaca dari pristine, bukan
    /// dari snapshot. Tabel lain (mis. ditulis login persiapan sesudah reset) tetap lewat snapshot seperti sebelumnya.
    pub async fn finish(
        mut self,
        after: &mut MySqlConnection,
        pristine: &mut MySqlConnection,
        ddl_tables: &std::collections::BTreeSet<String>,
    ) -> Result<Delta, DbError> {
        let now = dbdiff::checksum_all(after, None).await?;
        let pristine_sums = dbdiff::checksum_all(pristine, None).await?;
        let mut delta = Delta::default();
        for t in self.before.changed(&now) {
            let pristine_at_begin = matches!(
                (self.before.tables.get(&t), pristine_sums.tables.get(&t)),
                (Some(Some(a)), Some(Some(b))) if a == b
            );
            let before = if ddl_tables.contains(&t) {
                if pristine_sums.tables.contains_key(&t) {
                    db::fetch_rows(pristine, &t, None, None).await?
                } else {
                    Vec::new()
                }
            } else if let Some(rows) = self.pre_rows.remove(&t) {
                rows
            } else if pristine_at_begin {
                db::fetch_rows(pristine, &t, None, None).await?
            } else if self.before.tables.contains_key(&t) {
                db::fetch_rows(&mut self.conn, &t, None, None).await?
            } else {
                Vec::new()
            };
            let after_rows = if now.tables.contains_key(&t) {
                db::fetch_rows(after, &t, None, None).await?
            } else {
                Vec::new()
            };
            let td = dbdiff::TableDelta::between(before, after_rows);
            // W4 (S2): tabel non-transaksional hanya dilaporkan dalam mode `Report`, sama dengan dbdiff::Snapshot.
            if self.non_tx.contains(&t) && self.mode == dbdiff::MyisamMode::Report {
                delta.report.insert(t, td);
            } else {
                delta.tables.insert(t, td);
            }
        }
        let _ = sqlx::raw_sql("ROLLBACK").execute(&mut self.conn).await;
        Ok(delta)
    }
}

/// Snapshot dbdiff satu sisi.
enum Snap {
    Plain(Snapshot),
    Ddl(DdlSnapshot),
}

/// Nama langkah laporan dbdiff skema skenario `ddl: true`.
pub const SCHEMA_STEP: &str = "dbdiff (skema)";

/// Opsi runner di luar [`Config`] (dibaca dari env oleh [`Options::from_env`]; uji memasang tiruan).
#[derive(Clone)]
pub struct Options {
    /// Awalan `${uniq}`; runner menambah nomor eksekusi skenario.
    pub uniq_base: String,
    pub db: DbSource,
    pub jobs: JobsProbe,
    /// Proyek compose oracle untuk pembaca antrean job dan cadangan `encryption_key` (`None`: tanpa docker).
    pub oracle_compose: Option<String>,
    /// `encryption_key` untuk `decrypt`; `None` = cari otomatis (lihat [`Runner::encryption_key`]).
    pub encryption_key: Option<String>,
    /// `volatile` juga di oracle vs Karat (`DIFFTEST_VOLATILE=always`, untuk run tanpa pemulihan oracle; CI tidak
    /// memakainya).
    pub volatile_always: bool,
    pub settle_poll: Duration,
    /// Kebijakan dbdiff skenario.
    pub db_diff: DbDiffPolicy,
    /// Aturan `scenarios/write/dbdiff.yaml`.
    pub dbdiff_cfg: Arc<dbdiff::Config>,
    /// Sumber selisih tiruan (uji); `None` = snapshot MariaDB.
    pub fake_delta: Option<FakeDelta>,
    /// `isolation: reset`; `None` = tidak dikonfigurasi (skenario reset `TIDAK-DIJALANKAN`).
    pub reset: Option<ResetSetup>,
    /// Batas tunggu job oracle sebelum checksum akhir dbdiff.
    pub jobs_settle: Duration,
    /// Batas tunggu job oracle sebelum reset `isolation: reset` ([`DEFAULT_RESET_JOBS_SETTLE`]).
    pub reset_jobs_settle: Duration,
    /// Sumber berkas `fs_check` per sisi (H2, dipasang `main.rs`); `None` = langkah ber-`fs_check` gagal dengan pesan.
    pub fs: [Option<FsSource>; 2],
    /// Atribusi log D-4 Karat per langkah (H5, `--karat-log`); `None` = mati.
    pub karat_log: Option<KaratLog>,
    /// `Loaded::rel` skenario shared warisan yang menyisip ke DocType ber-counter (`guard::DenyReport::legacy_rels`,
    /// M4-D21 d). Diisi `main.rs` hanya bila oracle hidup ikut run dan tidak dipulihkan (`DIFFTEST_RESTORE` bukan
    /// `all`); skenario ini lalu `TIDAK-DIJALANKAN` seperti `isolation: reset` tanpa pemulihan (review G1 B-5).
    pub counter_refuse: std::collections::BTreeSet<String>,
    /// dbdiff skema skenario `ddl: true` (bawaan [`SchemaDumpDiff`]).
    pub schema: Arc<dyn SchemaDiffer>,
    /// Pemeriksa token jendela oracle untuk [`live_oracle_fence`] (bawaan `fsrestore::inside_oracle_window`; uji
    /// memasang tiruan).
    pub inside_window: fn() -> bool,
    /// Antrean job sisi Karat (W5, `jobs_karat::select`, dipasang `main.rs`), ditunggu serentak dengan antrean oracle.
    pub karat_jobs: Arc<dyn crate::jobs_karat::KaratJobsProbe>,
    /// O4 (S3b): `false` (bawaan) = sisi A dan B serentak di oracle vs Karat; `true` = berurutan seperti sebelum O4
    /// (`DIFFTEST_SERIAL_SIDES=1`, `--serial-sides`; jalan kembali). Self-check selalu berurutan.
    pub serial_sides: bool,
    /// Sumber Redis `redis_check` per sisi (G2-fix-c, dipasang `main.rs`); `None` = langkah ber-`redis_check` gagal
    /// dengan pesan.
    pub redis: [Option<RedisSource>; 2],
}

/// Nilai env flag bergaya `clap` (`FalseyValueParser`, sama dengan `--serial-sides` di `main.rs`): kosong, `0`,
/// `false`, `no`, `off`, `n`, `f` (tanpa beda huruf) = salah; selain itu benar.
pub fn env_flag(value: Option<&str>) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()) {
        None => false,
        Some(v) => !matches!(v.as_str(), "" | "0" | "false" | "no" | "off" | "n" | "f"),
    }
}

/// Mode eksekusi sisi run ini (O4), untuk log dan ringkasan TSV (`sides_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidesMode {
    /// Oracle vs Karat, kedua sisi serentak (O4, bawaan).
    Concurrent,
    /// Oracle vs Karat berurutan (`DIFFTEST_SERIAL_SIDES=1`).
    Serial,
    /// Self-check: selalu berurutan.
    SelfCheck,
}

impl SidesMode {
    /// Kata kunci ringkasan TSV dan `history.tsv`: `serentak`, `berurutan`, `self-check`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Concurrent => "serentak",
            Self::Serial => "berurutan",
            Self::SelfCheck => "self-check",
        }
    }
}

/// Rincian waktu harness satu run selain tunggu job (W7, docs/m5/ci.md 7.7): reset `isolation: reset`, jeda
/// `END_PAUSE` H5, dan penghalang log O5.
#[derive(Debug, Clone, Default)]
pub struct HarnessStats {
    /// Reset sisi (setiap `reset_side`, termasuk dua fase self-check berurutan) dan detik dindingnya (termasuk tunggu
    /// antrean sebelum reset).
    pub reset_count: u64,
    pub reset_seconds: f64,
    /// Detik jeda `logattr::END_PAUSE` di akhir skenario (hanya dengan `--karat-log`; dengan penghalang log O5 hanya
    /// skenario realtime dan penanda yang gagal).
    pub end_pause_seconds: f64,
    /// O5 (K-M5-58): penanda akhir skenario yang dikirim, detik dindingnya (request penanda, pembacaan log, dan
    /// antrean job Karat), dan penanda yang gagal (baris tidak ada, `idle=false`, atau request gagal).
    pub log_barrier_count: u64,
    pub log_barrier_seconds: f64,
    pub log_barrier_failures: u64,
    /// W4 mode laporan (S2 `dbdiff::compare_report`): skenario dan baris selisih tabel non-transaksional yang hanya
    /// dilaporkan (`difftest:myisam laporan`), tidak menggagalkan.
    pub myisam_report_scenarios: u64,
    pub myisam_report_lines: u64,
    /// O4 (S3b): langkah yang request kedua sisinya dikirim serentak (0 pada self-check dan `serial_sides`), bukti
    /// mode yang benar-benar berjalan untuk ringkasan TSV (`concurrent_steps`).
    pub concurrent_steps: u64,
    /// Tunda skenario yang menyalakan scheduler oracle ([`scheduler_tick_wait`]) dan detiknya.
    pub scheduler_tick_waits: u64,
    pub scheduler_tick_seconds: f64,
}

/// Rincian tunggu antrean job satu run (W7, `jobs_wait_*` ringkasan TSV).
#[derive(Debug, Clone, Default)]
pub struct JobsStats {
    /// Tunggu yang benar-benar membaca antrean.
    pub waits: u64,
    /// Tunggu yang langsung kembali karena memo idle masih sah (O3).
    pub memo_hits: u64,
    /// Detik dinding tunggu yang membaca antrean.
    pub seconds: f64,
    /// Pembacaan lewat proses persisten dan lewat probe lama (`docker compose exec`).
    pub persistent_reads: u64,
    pub fallback_reads: u64,
    /// Catatan jatuh ke probe lama.
    pub notes: Vec<String>,
}

impl Options {
    /// Dari env: `DIFFTEST_ORACLE_JOBS` (`off`, `docker` = probe lama per pembacaan, bawaan probe persisten O3), `DIFFTEST_ORACLE_COMPOSE` (bawaan `karat-oracle`),
    /// `DIFFTEST_ENCRYPTION_KEY`, `DIFFTEST_VOLATILE` (`always`), `DIFFTEST_DBDIFF` (`off`/`all`), `DIFFTEST_SERIAL_SIDES`
    /// (O4, [`env_flag`]). Aturan dbdiff dan reset dipasang `main.rs`.
    pub fn from_env(run_id: &str) -> Self {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        Self {
            uniq_base: uniq_base(run_id, std::process::id()),
            db: DbSource::Mysql,
            jobs: match env("DIFFTEST_ORACLE_JOBS").as_deref() {
                Some("off") => JobsProbe::Off,
                Some("docker") => JobsProbe::Docker,
                _ => JobsProbe::Persistent,
            },
            oracle_compose: Some(
                env("DIFFTEST_ORACLE_COMPOSE").unwrap_or_else(|| DEFAULT_ORACLE_COMPOSE.to_owned()),
            ),
            encryption_key: env("DIFFTEST_ENCRYPTION_KEY"),
            volatile_always: env("DIFFTEST_VOLATILE").as_deref() == Some("always"),
            settle_poll: DEFAULT_SETTLE_POLL,
            db_diff: match env("DIFFTEST_DBDIFF").as_deref() {
                Some("off") => DbDiffPolicy::Off,
                Some("all") => DbDiffPolicy::All,
                _ => DbDiffPolicy::Auto,
            },
            dbdiff_cfg: Arc::new(dbdiff::Config::default()),
            fake_delta: None,
            reset: None,
            jobs_settle: DEFAULT_JOBS_SETTLE,
            reset_jobs_settle: DEFAULT_RESET_JOBS_SETTLE,
            fs: [None, None],
            karat_log: None,
            counter_refuse: Default::default(),
            schema: Arc::new(SchemaDumpDiff),
            inside_window: crate::fsrestore::inside_oracle_window,
            karat_jobs: Arc::new(crate::jobs_karat::NoKaratJobs),
            serial_sides: env_flag(std::env::var("DIFFTEST_SERIAL_SIDES").ok().as_deref()),
            redis: [None, None],
        }
    }
}

/// Awalan `${uniq}`: `run_id` (detik Unix) lalu pid 5 digit, supaya dua proses yang mulai di detik yang sama
/// (agen paralel terhadap oracle hidup) tidak bertabrakan. Hanya digit: aman untuk nama, kunci seri, dan URL.
pub fn uniq_base(run_id: &str, pid: u32) -> String {
    format!("{run_id}{:05}", pid % 100_000)
}

#[derive(Debug, Clone)]
pub struct Config {
    pub a: Target,
    pub b: Target,
    pub a_db: Option<MySqlConnectOptions>,
    pub b_db: Option<MySqlConnectOptions>,
    pub dump_dir: Option<PathBuf>,
    pub run_id: String,
    pub timeout: Duration,
    /// Kedua sisi oracle: `deviation` tidak memaafkan selisih (langkah wajib identik).
    pub self_check: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    Pass,
    Fail,
    /// Berbeda, tetapi langkah merujuk deviasi terdaftar.
    Deviation,
}

#[derive(Debug, Clone)]
pub struct StepReport {
    pub name: String,
    pub status: StepStatus,
    /// Status HTTP sisi A dan B bila keduanya menjawab.
    pub http: Option<(u16, u16)>,
    pub deviation: Option<String>,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ScenarioReport {
    pub name: String,
    pub path: PathBuf,
    pub user: String,
    pub milestone: String,
    /// File hasil generator (`Loaded::generated`).
    pub generated: bool,
    pub setup_error: Option<String>,
    pub steps: Vec<StepReport>,
}

impl ScenarioReport {
    pub fn failed(&self) -> bool {
        self.setup_error.is_some() || self.steps.iter().any(|s| s.status == StepStatus::Fail)
    }
}

#[derive(Clone)]
struct Side {
    target: Target,
    jar: CookieJar,
    vars: Vars,
    norm: SideNorm,
    /// Masker nilai sisi (`<UNIQ>`, `<DB>`, `<CLIENT_IP>`) yang dipasang ulang oleh [`Side::reset_norm`].
    value_masks: Vec<(String, &'static str, Bound)>,
    volatile: Option<Regex>,
    /// Token CSRF sesi jar ini bila terlihat di respons (`frappe.csrf_token = "..."` halaman Desk); dipakai
    /// [`teardown_logout`]. Dikosongkan saat `sid` jar berganti.
    csrf: Option<String>,
    /// Setiap `sid` non-Guest yang pernah diterima sisi ini lewat `Set-Cookie` (login setup, langkah skenario, termasuk
    /// langkah ber-`Cookie` eksplisit), urut pertama terlihat, beserta token CSRF terakhir yang terlihat untuknya.
    /// [`teardown_logout`] me-logout semuanya (review G3 E-1: dulu hanya `sid` jar terakhir skenario non-Guest, jadi
    /// skenario Guest yang login di langkahnya, mis. `auth/login_variants`, meninggalkan sesi Administrator di
    /// `tabSessions` kedua sisi; `frappe/sessions.py:Session.start` membuat sesi baru di setiap login).
    sessions: Vec<SeenSession>,
}

/// Sesi yang pernah diterima satu sisi (lihat [`Side::sessions`]).
#[derive(Clone, Debug, PartialEq, Eq)]
struct SeenSession {
    sid: String,
    csrf: Option<String>,
}

/// Bahan [`Side::new`] yang ditentukan runner per eksekusi skenario.
struct SideSetup<'a> {
    run_id: &'a str,
    /// `${uniq}` sisi ini.
    uniq: &'a str,
    /// Nilai `${uniq}` yang disamarkan `<UNIQ>` di sisi ini (self-check: kedua sisi; oracle vs Karat: tidak ada).
    uniq_masks: &'a [String],
    db_name: Option<String>,
    volatile: Option<Regex>,
}

impl Side {
    fn new(target: &Target, sc: &Scenario, setup: &SideSetup<'_>) -> Result<Self, String> {
        let mut vars = Vars::new();
        vars.insert("host".into(), json!(target.host));
        vars.insert("origin".into(), json!(target.origin));
        vars.insert("user".into(), json!(sc.user()));
        vars.insert("run_id".into(), json!(setup.run_id));
        vars.insert("uniq".into(), json!(setup.uniq));
        // `vars` skenario di-render berurutan: boleh memakai variabel bawaan (`e2e-${uniq}-x`) dan sebelumnya.
        for (name, value) in &sc.vars {
            if crate::scenario::BUILTIN_VARS.contains(&name.as_str()) {
                continue; // ditolak `--check`; variabel bawaan menang seperti sebelum M3
            }
            let v = render_value(value, &vars).map_err(|e| format!("vars.{name}: {e}"))?;
            vars.insert(name.clone(), v);
        }
        let mut value_masks: Vec<(String, &'static str, Bound)> = setup
            .uniq_masks
            .iter()
            .map(|u| (u.clone(), "<UNIQ>", Bound::None))
            .collect();
        if let Some(db) = &setup.db_name {
            value_masks.push((db.clone(), "<DB>", Bound::Ident));
        }
        let mut side = Self {
            target: target.clone(),
            jar: CookieJar::default(),
            vars,
            norm: SideNorm::default(),
            value_masks,
            volatile: setup.volatile.clone(),
            csrf: None,
            sessions: Vec::new(),
        };
        side.reset_norm();
        Ok(side)
    }

    /// Normalisasi baru (placeholder mulai dari 1 lagi) dengan cookie jar yang sama; `sid` dan masker nilai sisi tetap.
    fn reset_norm(&mut self) {
        self.norm = SideNorm::new(&self.target.host, &self.target.origin);
        if let Some(sid) = self.jar.get("sid") {
            self.norm.add_sid(sid);
        }
        for (v, ph, bound) in &self.value_masks {
            self.norm.add_value_mask(v, ph, *bound);
        }
        self.norm.set_volatile(self.volatile.clone());
    }

    /// Masker nilai baru yang bertahan selama skenario (mis. IP klien setelah login).
    fn add_value_mask(&mut self, value: &str, placeholder: &'static str, bound: Bound) {
        self.norm.add_value_mask(value, placeholder, bound);
        self.value_masks
            .push((value.to_owned(), placeholder, bound));
    }

    /// Terapkan `Set-Cookie` respons ke jar; nilai `sid` menjadi rahasia `<SID>` (dan `sha256`-nya `<SID_HASH>`).
    ///
    /// Token CSRF di body respons sesi jar ini disimpan untuk [`teardown_logout`] (sesi baru: token lama dibuang).
    fn absorb_cookies(&mut self, resp: &HttpResponse) {
        let before = self.jar.get("sid").map(str::to_owned);
        let mut jar = std::mem::take(&mut self.jar);
        self.apply_set_cookies(&mut jar, resp);
        self.jar = jar;
        if self.jar.get("sid") != before.as_deref() {
            self.csrf = None;
        }
        if let Some(token) = csrf_in_body(&resp.body) {
            if let Some(sid) = self.jar.get("sid")
                && let Some(seen) = self.sessions.iter_mut().find(|s| s.sid == sid)
            {
                seen.csrf = Some(token.clone());
            }
            self.csrf = Some(token);
        }
    }

    /// Salinan sisi untuk sesi lain (socket `realtime.as`): jar kosong, tanpa token, tanpa daftar sesi skenario, supaya
    /// [`teardown_logout`] salinan itu hanya me-logout sesinya sendiri.
    fn fresh_session(&self) -> Self {
        let mut s = self.clone();
        s.jar = CookieJar::default();
        s.csrf = None;
        s.sessions = Vec::new();
        s
    }

    /// `Set-Cookie` respons ke `jar`; setiap `sid` menjadi masker `<SID>` sisi ini.
    fn apply_set_cookies(&mut self, jar: &mut CookieJar, resp: &HttpResponse) {
        for (k, v) in &resp.headers {
            if k.eq_ignore_ascii_case("set-cookie") {
                jar.apply(v);
                if let Some(sid) = v
                    .strip_prefix("sid=")
                    .and_then(|r| r.split(';').next())
                    .filter(|s| !s.is_empty())
                {
                    self.norm.add_sid(sid);
                    if sid != "Guest" && !self.sessions.iter().any(|s| s.sid == sid) {
                        self.sessions.push(SeenSession {
                            sid: sid.to_owned(),
                            csrf: None,
                        });
                    }
                }
            }
        }
    }

    /// `Set-Cookie` respons langkah skenario; mengembalikan isi akar `cookies` langkah itu.
    ///
    /// K-G1-5 (review G1 B-2, handoff-s01.md "Temuan" 2): langkah ber-`Cookie` eksplisit ([`explicit_cookie`]) tidak
    /// memperbarui jar skenario. Oracle menjawab request token tanpa cookie dengan `Set-Cookie: sid=Guest`; dulu
    /// cookie itu menimpa sesi skenario sehingga langkah berikutnya berjalan sebagai Guest
    /// (`write/api/doc_method` langkah 27-55). Akar `cookies` langkah itu tetap jar skenario ditambah `Set-Cookie`
    /// responsnya (sama dengan sebelum K-G1-5), tetapi hanya sebagai salinan; `sid` baru tetap dimasker.
    fn absorb_step_cookies(&mut self, resp: &HttpResponse, explicit: bool) -> Value {
        if explicit {
            let mut view = self.jar.clone();
            self.apply_set_cookies(&mut view, resp);
            view.snapshot()
        } else {
            self.absorb_cookies(resp);
            self.jar.snapshot()
        }
    }
}

/// Langkah membawa header `Cookie` sendiri (level skenario atau langkah, nama tidak peka huruf, termasuk `Cookie: ""`):
/// request itu tidak memakai jar skenario ([`build_request`] tidak menambahkan jar), jadi `Set-Cookie` responsnya
/// milik sesi lain dan tidak boleh menimpa sesi skenario (K-G1-5, `docs/m4/decisions.md`).
///
/// Langkah ber-`Authorization` tanpa `Cookie` eksplisit tetap membawa jar skenario seperti browser, jadi `Set-Cookie`
/// responsnya tetap diterapkan seperti browser (mis. `auth/authorization_with_session`: token salah menghapus cookie
/// sesi lalu langkah berikutnya memakai `Cookie: sid=${sid}` eksplisit). Langkah token yang tidak boleh menyentuh sesi
/// skenario menulis `Cookie: ""` (konvensi M3, `write/api/doc_method`).
fn explicit_cookie(sc: &Scenario, step: &Step) -> bool {
    sc.headers
        .keys()
        .chain(step.request.headers.keys())
        .any(|k| k.eq_ignore_ascii_case("cookie"))
}

/// Sesi tetap untuk mode `--property` (M2-D15, tahap S10): login sekali per user di kedua sisi, lalu
/// langkah demi langkah dengan cookie yang sama. Normalisasi direset per langkah, jadi setiap langkah
/// setara skenario satu langkah (kasus gagal dicetak sebagai skenario siap tempel).
pub struct Session {
    loaded: Loaded,
    sides: [Side; 2],
}

impl Session {
    pub fn scenario(&self) -> &Scenario {
        &self.loaded.scenario
    }
}

/// Pelaksana skenario; menyimpan koneksi DB untuk `db_check` selama satu run.
pub struct Runner {
    cfg: Config,
    opts: Options,
    conns: [Option<MySqlConnection>; 2],
    /// Nomor eksekusi skenario berikutnya (bagian `${uniq}`).
    seq: u64,
    /// `encryption_key` hasil pencarian pertama (`decrypt`).
    key: Option<Result<String, String>>,
    /// Koneksi admin reset per sisi (O4: reset kedua sisi serentak; berurutan dan self-check memakai slot 0) dan
    /// keadaan DB pristine (dibaca sekali).
    admin: [Option<MySqlConnection>; 2],
    pristine: Option<dbdiff::Pristine>,
    /// Rekaman fase sisi saat self-check berurutan sedang dibandingkan.
    replay: Option<Replay>,
    /// IP klien terakhir yang dipelajari per sisi (`tabUser.last_ip` user skenario setelah login setup). IP klien tetap
    /// selama run (oracle: gateway docker, Karat: `127.0.0.1`), jadi skenario tanpa login setup (Guest, token API)
    /// memakai IP ini untuk `last_ip` user lain yang ditulis login skenario sebelumnya (Gerbang 3).
    client_ips: [Option<String>; 2],
    /// Nilai `capture` ber-`secret` per sisi `(nilai, placeholder)` sejak reset sisi itu yang terakhir. Dbdiff penuh
    /// memasang masker yang sama dengan dbdiff skenario yang mendeklarasikannya ([`Runner::secret_masks`]): nilai yang
    /// oleh skenario dinyatakan berbeda per sisi (UUID DEV-2, mikrodetik `creation` di nama) tidak dibandingkan
    /// literal di DB penuh, sama seperti di jendela skenarionya (temuan review L7-04).
    secrets: [Vec<(String, String)>; 2],
    /// Atribusi log D-4 skenario yang sedang berjalan (H5); `None` di luar [`Runner::run`].
    log: Option<LogRun>,
    /// Skenario yang sedang berjalan ber-`ddl: true` dan `isolation: reset`: dbdiff isi memakai [`DdlSnapshot`] dan
    /// langkah [`SCHEMA_STEP`] ditambahkan.
    ddl_run: bool,
    /// Selisih skema per sisi yang sudah dibaca `dbdiff_end` skenario `ddl: true` (dipakai lagi oleh
    /// [`SCHEMA_STEP`]; dikosongkan per fase).
    schema_cache: [Option<Result<SchemaReport, String>>; 2],
    /// Memo O3: antrean job (oracle dan Karat) terbukti idle dan belum ada request, login/logout, reset, atau langkah
    /// realtime sesudahnya; tunggu berikutnya langsung kembali. Job tidak bisa muncul sendiri sesudah idle (docs/m5/
    /// ci.md 6.1 butir 6), jadi memo hanya sah sampai interaksi berikutnya dengan server.
    jobs_idle_valid: bool,
    /// Probe persisten antrean oracle (dibuat saat tunggu pertama, [`JobsProbe::Persistent`]).
    queue_probe: Option<oracle_jobs::QueueProbe>,
    jobs_stats: JobsStats,
    harness_stats: HarnessStats,
    /// Nomor penanda O5 berikutnya (id `o5-<uniq_base>-<n>`, unik per proses harness).
    barrier_seq: u64,
}

/// Keadaan atribusi log satu eksekusi skenario (H5).
struct LogRun {
    tail: LogTail,
    attr: Attribution,
}

/// Dump `db_check` terekam per `(langkah, db_check)`.
type Dumps = HashMap<(usize, usize), Result<Vec<DumpRow>, String>>;

/// Rekaman self-check berurutan (`isolation: reset`): respons dan dump per langkah per sisi.
struct Replay {
    resps: [Vec<Result<Exchange, String>>; 2],
    /// `(langkah, db_check)` → baris mentah.
    dumps: [Dumps; 2],
    /// `(langkah, db_check)` → kegagalan menunggu job oracle (`settle`).
    waits: [HashMap<(usize, usize), String>; 2],
    /// `(langkah, fs_check)` → keadaan berkas.
    fs: [FsStates; 2],
    /// `(langkah, redis_check)` → selisih jumlah elemen.
    redis: [RedisDeltas; 2],
}

/// Selisih `redis_check` terekam per `(langkah, redis_check)`.
type RedisDeltas = HashMap<(usize, usize), Result<i64, String>>;

/// Keadaan berkas `fs_check` terekam per `(langkah, fs_check)`: `sha256` atau `None` (tidak ada).
type FsStates = HashMap<(usize, usize), Result<Option<String>, String>>;

/// Hasil satu fase sisi self-check berurutan.
#[derive(Default)]
struct SideRecord {
    login: Option<HttpResponse>,
    ip: Option<String>,
    resps: Vec<Result<Exchange, String>>,
    dumps: Dumps,
    waits: HashMap<(usize, usize), String>,
    fs: FsStates,
    redis: RedisDeltas,
    delta: Option<Result<Delta, String>>,
    /// Selisih skema fase ini terhadap pristine (skenario `ddl: true`).
    schema: Option<Result<SchemaReport, String>>,
}

impl Runner {
    pub fn new(cfg: Config) -> Self {
        let opts = Options::from_env(&cfg.run_id);
        Self::with_options(cfg, opts)
    }

    pub fn with_options(cfg: Config, opts: Options) -> Self {
        Self {
            cfg,
            opts,
            conns: [None, None],
            seq: 0,
            key: None,
            admin: [None, None],
            pristine: None,
            replay: None,
            client_ips: [None, None],
            secrets: [Vec::new(), Vec::new()],
            log: None,
            ddl_run: false,
            schema_cache: [None, None],
            jobs_idle_valid: false,
            queue_probe: None,
            jobs_stats: JobsStats::default(),
            harness_stats: HarnessStats::default(),
            barrier_seq: 0,
        }
    }

    /// Rincian reset, `END_PAUSE`, dan penghalang log O5 sejauh ini (W7).
    pub fn harness_stats(&self) -> HarnessStats {
        self.harness_stats.clone()
    }

    /// Rincian tunggu antrean job sejauh ini (W7).
    pub fn jobs_stats(&self) -> JobsStats {
        let mut st = self.jobs_stats.clone();
        if let Some(p) = &self.queue_probe {
            st.persistent_reads = p.persistent_reads;
            st.fallback_reads = p.fallback_reads;
            st.notes = p.notes.clone();
        }
        st
    }

    /// Batalkan memo idle O3: dipanggil sebelum setiap interaksi dengan server (request, login/logout, reset, realtime).
    fn touch(&mut self) {
        self.jobs_idle_valid = false;
    }

    /// O4: sisi A dan B dijalankan serentak? Hanya oracle vs Karat tanpa [`Options::serial_sides`], dan tidak saat
    /// membandingkan rekaman self-check berurutan.
    pub fn concurrent_sides(&self) -> bool {
        !self.cfg.self_check && !self.opts.serial_sides && self.replay.is_none()
    }

    /// Mode eksekusi sisi run ini (O4), untuk log dan ringkasan.
    pub fn sides_mode(&self) -> SidesMode {
        if self.cfg.self_check {
            SidesMode::SelfCheck
        } else if self.opts.serial_sides {
            SidesMode::Serial
        } else {
            SidesMode::Concurrent
        }
    }

    /// Masker `secret` per sisi sejak reset terakhir, untuk dbdiff penuh (lihat field `secrets`).
    pub fn secret_masks(&self) -> [Vec<(String, String)>; 2] {
        self.secrets.clone()
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// Kedua sisi untuk satu eksekusi skenario: `${uniq}` baru, masker `<UNIQ>`/`<DB>`, dan `volatile`.
    fn new_sides(&mut self, sc: &Scenario) -> Result<[Side; 2], String> {
        self.seq += 1;
        let uniq = format!("{}{}", self.opts.uniq_base, self.seq);
        let (ua, ub, masks) = if self.cfg.self_check {
            let (a, b) = (format!("{uniq}a"), format!("{uniq}b"));
            let m = vec![a.clone(), b.clone()];
            (a, b, m)
        } else {
            (uniq.clone(), uniq, Vec::new())
        };
        let volatile =
            if (self.cfg.self_check || self.opts.volatile_always) && !sc.volatile.is_empty() {
                let joined = sc
                    .volatile
                    .iter()
                    .map(|r| format!("(?:{r})"))
                    .collect::<Vec<_>>()
                    .join("|");
                Some(Regex::new(&joined).map_err(|e| format!("volatile: {e}"))?)
            } else {
                None
            };
        let db_a = self.cfg.a_db.as_ref().and_then(db::database_name);
        let db_b = self.cfg.b_db.as_ref().and_then(db::database_name);
        let a = Side::new(
            &self.cfg.a,
            sc,
            &SideSetup {
                run_id: &self.cfg.run_id,
                uniq: &ua,
                uniq_masks: &masks,
                db_name: db_a,
                volatile: volatile.clone(),
            },
        )?;
        let b = Side::new(
            &self.cfg.b,
            sc,
            &SideSetup {
                run_id: &self.cfg.run_id,
                uniq: &ub,
                uniq_masks: &masks,
                db_name: db_b,
                volatile,
            },
        )?;
        Ok([a, b])
    }

    /// Jalankan satu skenario. Dengan `--karat-log` (H5), baris D-4 log Karat diatribusikan ke langkahnya: ekor log
    /// dibaca sebelum dan sesudah tiap langkah ([`Runner::run_step`]) dan sekali lagi di akhir skenario, sesudah
    /// penghalang log O5 ([`Runner::log_barrier`], [`KaratLog::barrier`]) atau jeda [`logattr::END_PAUSE`] (tanpa
    /// penghalang, skenario ber-langkah realtime, atau penghalang yang gagal).
    pub async fn run(&mut self, l: &Loaded) -> ScenarioReport {
        let Some(klog) = self.opts.karat_log.clone() else {
            return self.run_scenario(l).await;
        };
        self.log = Some(LogRun {
            tail: LogTail::at_end(&klog.path),
            attr: Attribution::default(),
        });
        let mut report = self.run_scenario(l).await;
        let Some(mut run) = self.log.take() else {
            return report;
        };
        let mut tail = Vec::new();
        let barrier = if klog.barrier {
            Some(self.log_barrier(&mut run.tail, &mut tail).await)
        } else {
            None
        };
        // Handler socket.io Karat tidak terdaftar di `karat_http::tasks`, jadi penanda tidak menunggunya.
        let realtime = l.scenario.steps.iter().any(|st| st.realtime.is_some());
        if !matches!(barrier, Some(Ok(()))) || realtime {
            tokio::time::sleep(logattr::END_PAUSE).await;
            self.harness_stats.end_pause_seconds += logattr::END_PAUSE.as_secs_f64();
        }
        let n = l.scenario.steps.len().min(report.steps.len());
        tail.extend(run.tail.read_new());
        let phase = if n == 0 { Phase::Setup } else { Phase::After };
        run.attr.add(n.saturating_sub(1), phase, &tail);
        let strict = klog.strict_for(l.scenario.milestone());
        if let Some(Err(why)) = &barrier {
            // Gagal tertutup, juga untuk langkah DEV: tanpa penanda, baris D-4 terlambat milik langkah mana pun di
            // skenario ini bisa terbaca skenario berikutnya.
            let line = logattr::barrier_failure(strict, why);
            match report.steps[..n].last_mut() {
                Some(last) => {
                    if strict {
                        last.status = StepStatus::Fail;
                    }
                    last.lines.push(line);
                }
                None => {
                    report.setup_error = Some(match report.setup_error.take() {
                        Some(e) => format!("{e}; {line}"),
                        None => line,
                    });
                }
            }
        }
        let orphan = logattr::apply(&mut report.steps[..n], run.attr, strict);
        if !orphan.is_empty() {
            let joined = orphan.join("; ");
            report.setup_error = Some(match report.setup_error.take() {
                Some(e) => format!("{e}; {joined}"),
                None => joined,
            });
        }
        if let Some(e) = run.tail.error
            && let Some(first) = report.steps.first_mut()
        {
            // Log yang tidak terbaca tidak boleh membuat mode tegas hijau palsu.
            let prefix = if strict {
                first.status = StepStatus::Fail;
                logattr::PREFIX_FAIL
            } else {
                logattr::PREFIX_REPORT
            };
            first
                .lines
                .push(format!("{prefix}: log Karat tidak terbaca: {e}"));
        }
        report
    }

    /// O5 (K-M5-58; ADR 0009 "Usulan O5"): penghalang log akhir skenario. Kirim [`logattr::BARRIER_PATH`] ber-header
    /// [`logattr::BARRIER_HEADER`] ke sisi Karat (`cfg.b`; self-check Karat: proses yang sama dengan sisi A), lalu cari
    /// baris penanda di ekor log `tail` (baris yang terbaca ditambahkan ke `lines` untuk atribusi). `karat serve`
    /// (`karat_http::log_barrier`) menulis baris itu sesudah semua task terdaftarnya selesai dan sebelum menjawab, jadi
    /// begitu respons tiba semua baris siklus request dan after-response skenario ini sudah ada di log.
    ///
    /// Job worker: sesudah penanda tidak ada siklus request yang bisa meng-enqueue lagi, jadi satu pembacaan antrean
    /// Karat bernilai nol cukup. Job pindah dari antrean ke registri `started` secara atomik (`karat-jobs`
    /// `lua/dequeue.lua`) dan worker menulis baris galatnya sebelum ack (`karat_jobs::worker::run_job`, `finish`), jadi
    /// nol berarti semua baris job skenario ini sudah tertulis. Bila tidak nol, tunggu idle biasa
    /// ([`oracle_jobs::wait_idle`], batas [`Options::jobs_settle`]). Memo idle O3 yang masih sah berarti tidak ada
    /// interaksi sesudah antrean terbukti kosong. Request penanda sendiri (Guest tanpa cookie, `ping`) tidak
    /// meng-enqueue job, jadi tidak membatalkan memo.
    async fn log_barrier(
        &mut self,
        tail: &mut LogTail,
        lines: &mut Vec<String>,
    ) -> Result<(), String> {
        let start = Instant::now();
        self.barrier_seq += 1;
        let id = format!("o5-{}-{}", self.opts.uniq_base, self.barrier_seq);
        let r = self.log_barrier_at(&id, tail, lines).await;
        self.harness_stats.log_barrier_count += 1;
        self.harness_stats.log_barrier_seconds += start.elapsed().as_secs_f64();
        if r.is_err() {
            self.harness_stats.log_barrier_failures += 1;
        }
        r
    }

    async fn log_barrier_at(
        &mut self,
        id: &str,
        tail: &mut LogTail,
        lines: &mut Vec<String>,
    ) -> Result<(), String> {
        let req = HttpRequest {
            method: "GET".into(),
            target: logattr::BARRIER_PATH.into(),
            headers: vec![(logattr::BARRIER_HEADER.into(), id.to_owned())],
            body: Vec::new(),
        };
        let status = send(&self.cfg.b, &req, logattr::BARRIER_TIMEOUT)
            .await
            .map_err(|e| {
                format!(
                    "penghalang log {id}: request penanda ke {} gagal: {e}",
                    self.cfg.b.label
                )
            })?
            .status;
        let from = lines.len();
        lines.extend(tail.read_new());
        match lines[from..]
            .iter()
            .find_map(|l| logattr::barrier_mark(l, id))
        {
            None => {
                return Err(format!(
                    "penghalang log {id}: baris penanda tidak ada di log Karat sesudah respons HTTP {status} \
                     (`karat serve` tanpa KARAT_LOG_BARRIER=1, RUST_LOG di atas info, atau --karat-log bukan log \
                     proses ini)"
                ));
            }
            Some(m) if !m.idle => {
                return Err(format!(
                    "penghalang log {id}: {} task Karat masih berjalan sesudah batas tunggu penanda (idle=false)",
                    m.pending
                ));
            }
            Some(_) => {}
        }
        if self.jobs_idle_valid {
            return Ok(());
        }
        let karat = self.opts.karat_jobs.clone();
        let label = karat.label();
        let queued = karat
            .pending()
            .await
            .map_err(|e| format!("penghalang log {id}: antrean job {label}: {e}"))?;
        if queued > 0 {
            let deadline = Instant::now() + self.opts.jobs_settle;
            oracle_jobs::wait_idle(|| karat.pending(), deadline)
                .await
                .map_err(|e| format!("penghalang log {id}: antrean job {label}: {e}"))?;
        }
        Ok(())
    }

    async fn run_scenario(&mut self, l: &Loaded) -> ScenarioReport {
        let sc = &l.scenario;
        let mut report = ScenarioReport {
            name: sc.name.clone(),
            path: l.path.clone(),
            user: sc.user().to_owned(),
            milestone: sc.milestone().to_owned(),
            generated: l.generated,
            setup_error: None,
            steps: Vec::new(),
        };
        if self.opts.counter_refuse.contains(&l.rel) {
            // Review G1 B-5: menyisip ke DocType ber-counter (M4-D21 d) menggeser counter oracle hidup; penjaga counter
            // baru mendeteksinya sesudah terjadi. Dilaporkan gagal, tanpa request apa pun.
            report.setup_error = Some(
                "TIDAK-DIJALANKAN: menyisip ke DocType ber-counter (M4-D21 d) di oracle hidup yang tidak dipulihkan; \
                 butuh DIFFTEST_RESTORE=all"
                    .to_owned(),
            );
            return report;
        }
        let reset = sc.isolation() == Isolation::Reset;
        self.ddl_run = reset && sc.ddl;
        self.schema_cache = [None, None];
        if reset && let Err(why) = self.reset_ready() {
            // H8: tanpa pemulihan, skenario tidak boleh menyentuh counter bersama oracle hidup. Dilaporkan sebagai
            // kegagalan supaya exit tidak hijau palsu (docs/m3/suite.md jebakan 4).
            report.setup_error = Some(format!("TIDAK-DIJALANKAN: isolation: reset {why}"));
            return report;
        }
        let dbdiff = self.dbdiff_on(l);
        let mut sides = match self.new_sides(sc) {
            Ok(s) => s,
            Err(e) => {
                report.setup_error = Some(e);
                return report;
            }
        };
        // Tunda sesudah reset (scheduler mati), bukan sebelumnya: aktivasi skenario sebelumnya (mis. `--repeat`)
        // masih ter-commit sampai reset ini.
        let tick_guard = crate::scenario::activates_scheduler(sc);
        if reset && self.cfg.self_check {
            self.run_sequential(l, sides, dbdiff, tick_guard, &mut report)
                .await;
            return report;
        }
        let db_compare = dbdiff || sc.steps.iter().any(|s| !s.db_check.is_empty());
        if ip_probe_needed(sc.user() == "Guest", reset, db_compare, &self.client_ips) {
            // K-M5-66 butir 5: sebelum reset, supaya login probe tidak meninggalkan residu.
            self.probe_client_ips(sc).await;
        }
        if reset && let Err(e) = self.reset_pair().await {
            report.setup_error = Some(e);
            return report;
        }
        if tick_guard {
            self.scheduler_tick_guard(&sc.name).await;
        }
        if sc.user() != "Guest" {
            self.touch();
            let errs = login_sides(
                &mut sides,
                sc.user(),
                self.cfg.timeout,
                self.concurrent_sides(),
            )
            .await;
            if !errs.is_empty() {
                report.setup_error = Some(errs.join("; "));
                return report;
            }
        }
        if db_compare {
            let user = (sc.user() != "Guest").then(|| sc.user());
            self.learn_client_ip(&mut sides, user).await;
        }
        let mut snaps: [Option<Result<Option<Snap>, String>>; 2] = [None, None];
        if dbdiff {
            if self.concurrent_sides() {
                // O4: snapshot "sebelum" kedua sisi serentak (koneksi baru per sisi).
                let (a, b) = tokio::join!(self.dbdiff_begin(0), self.dbdiff_begin(1));
                snaps = [Some(a), Some(b)];
            } else {
                for (i, slot) in snaps.iter_mut().enumerate() {
                    *slot = Some(self.dbdiff_begin(i).await);
                }
            }
        }
        for (i, step) in sc.steps.iter().enumerate() {
            let r = self.run_step(l, i, step, &mut sides).await;
            report.steps.push(r);
        }
        // Selisih diambil sebelum logout teardown: jendela dbdiff = langkah skenario saja (login/logout setup
        // menulis tabSessions/tabActivity Log/tabUser di luar skenario).
        let mut deltas = Vec::with_capacity(2);
        if dbdiff {
            deltas.extend(self.dbdiff_end_pair(snaps).await);
        }
        // Skema dibaca sebelum logout teardown, sesudah antrean job oracle idle (dbdiff_end atau di sini).
        let schemas = if self.ddl_run {
            let mut out = Vec::with_capacity(2);
            for i in 0..2 {
                let cached = self.schema_cache[i].take();
                out.push(match cached {
                    Some(c) => c,
                    None => self.schema_delta(i).await,
                });
            }
            Some(out)
        } else {
            None
        };
        // Juga skenario Guest: langkah login-nya membuat sesi (review G3 E-1); tanpa sesi teardown tidak mengirim apa pun.
        self.touch();
        teardown_sides(&mut sides, self.cfg.timeout, self.concurrent_sides()).await;
        if dbdiff {
            let rb = deltas.pop().unwrap_or_else(|| Err("-".into()));
            let ra = deltas.pop().unwrap_or_else(|| Err("-".into()));
            let tol = sc.ts_tolerance.unwrap_or(DEFAULT_TS_TOLERANCE) as f64;
            let st = self.dbdiff_report([ra, rb], &mut sides, tol).await;
            report.steps.push(st);
        }
        if let Some(mut s) = schemas {
            let b = s.pop().unwrap_or_else(|| Err("-".into()));
            let a = s.pop().unwrap_or_else(|| Err("-".into()));
            report.steps.push(self.schema_report([a, b]));
        }
        self.ddl_run = false;
        report
    }

    /// Selisih skema sisi `i` terhadap DB pristine (skenario `ddl: true`). Self-check: satu DB (sisi A) untuk kedua
    /// fase.
    async fn schema_delta(&mut self, i: usize) -> Result<SchemaReport, String> {
        if self.is_oracle_side(i) {
            self.wait_oracle_jobs(Instant::now() + self.opts.jobs_settle)
                .await?;
        }
        let r =
            self.opts.reset.clone().ok_or_else(|| {
                "dbdiff skema butuh isolation: reset yang dikonfigurasi".to_owned()
            })?;
        let idx = if self.cfg.self_check { 0 } else { i };
        let side = r.sides[idx].clone()?;
        let admin = match &r.admin {
            ResetDb::Mysql(o) => (**o).clone(),
            ResetDb::Fake(_) => MySqlConnectOptions::new(),
        };
        self.opts.schema.delta(&admin, &r.pristine, &side.db).await
    }

    /// Langkah [`SCHEMA_STEP`]: selisih skema terhadap pristine kedua sisi harus sama baris per baris.
    fn schema_report(&self, deltas: [Result<SchemaReport, String>; 2]) -> StepReport {
        let labels = [&self.cfg.a.label, &self.cfg.b.label];
        let mut lines = Vec::new();
        match &deltas {
            [Ok(a), Ok(b)] => {
                for (only, label, other) in [
                    (&a.lines, labels[0], &b.lines),
                    (&b.lines, labels[1], &a.lines),
                ] {
                    for l in only.iter().filter(|l| !other.contains(l)) {
                        lines.push(format!("skema hanya di {label} (terhadap pristine): {l}"));
                    }
                }
            }
            _ => {
                for (label, d) in labels.iter().zip(&deltas) {
                    if let Err(e) = d {
                        lines.push(format!("dbdiff skema di {label}: {e}"));
                    }
                }
            }
        }
        StepReport {
            name: SCHEMA_STEP.to_owned(),
            status: if lines.is_empty() {
                StepStatus::Pass
            } else {
                StepStatus::Fail
            },
            http: None,
            deviation: None,
            lines,
        }
    }

    /// dbdiff skenario berlaku? (`--db-diff`, `db_diff` skenario, bawaan `write/**`; self-check hanya bila berurutan).
    fn dbdiff_on(&self, l: &Loaded) -> bool {
        let sc = &l.scenario;
        let mode = sc.db_diff.as_ref().map(crate::scenario::DbDiff::mode);
        if self.opts.db_diff == DbDiffPolicy::Off || mode == Some(crate::scenario::DbDiffMode::Off)
        {
            return false;
        }
        if self.cfg.self_check && sc.isolation() != Isolation::Reset {
            return false; // kedua sisi menulis DB yang sama secara berselang-seling
        }
        mode == Some(crate::scenario::DbDiffMode::Auto)
            || self.opts.db_diff == DbDiffPolicy::All
            || l.rel.starts_with("write/")
    }

    /// `isolation: reset` bisa dijalankan? Self-check hanya butuh sisi A (satu DB).
    fn reset_ready(&self) -> Result<(), String> {
        let Some(r) = &self.opts.reset else {
            return Err(
                "butuh DB pristine (DIFFTEST_PRISTINE_DB) dan pemulihan (DIFFTEST_RESTORE=all)"
                    .to_owned(),
            );
        };
        let need: &[usize] = if self.cfg.self_check { &[0] } else { &[0, 1] };
        for &i in need {
            if let Err(why) = &r.sides[i] {
                let label = if i == 0 {
                    &self.cfg.a.label
                } else {
                    &self.cfg.b.label
                };
                return Err(format!("di {label}: {why}"));
            }
        }
        Ok(())
    }

    /// Label sisi `i` (`oracle`, `karat`, `oracle#2`) untuk pesan galat.
    fn side_label(&self, i: usize) -> &str {
        if i == 0 {
            &self.cfg.a.label
        } else {
            &self.cfg.b.label
        }
    }

    /// Reset kedua sisi sebelum login skenario `isolation: reset` oracle vs Karat (H8); galat `reset <label>: <pesan>`.
    /// Berurutan (`serial_sides`): sisi A lalu sisi B, berhenti di kegagalan pertama (perilaku sebelum O4). O4:
    /// [`Runner::reset_pair_concurrent`]. Rincian W7: dua reset, detik dinding pasangan.
    async fn reset_pair(&mut self) -> Result<(), String> {
        if !self.concurrent_sides() {
            for i in 0..2 {
                if let Err(e) = self.reset_side(i).await {
                    return Err(format!("reset {}: {e}", self.side_label(i)));
                }
            }
            return Ok(());
        }
        let start = Instant::now();
        let r = self.reset_pair_concurrent().await;
        self.harness_stats.reset_count += 2;
        self.harness_stats.reset_seconds += start.elapsed().as_secs_f64();
        r
    }

    /// O4: reset kedua sisi serentak. Pemeriksaan tanpa efek kedua sisi lebih dulu (konfigurasi sisi, pagar oracle
    /// hidup M5-D18 h): bila salah satu gagal, tidak ada sisi yang direset dan semua galat dilaporkan. Lalu antrean job
    /// ditunggu idle sekali (sama dengan jalur berurutan: tunggu di reset sisi A mencakup antrean oracle dan Karat, W5,
    /// sebelum sisi A dan sisi B direset), DB pristine dibaca sekali, dan pemulihan DB, cache, serta berkas tiap sisi
    /// berjalan serentak lewat koneksi admin sendiri. Kegagalan satu sisi tidak membatalkan sisi lain; keduanya
    /// dilaporkan.
    async fn reset_pair_concurrent(&mut self) -> Result<(), String> {
        let Some(r) = self.opts.reset.clone() else {
            return Err(format!(
                "reset {}: reset tidak dikonfigurasi",
                self.side_label(0)
            ));
        };
        let inside = (self.opts.inside_window)();
        let mut errs = Vec::new();
        let mut cfgs: [Option<ResetSide>; 2] = [None, None];
        for (i, cfg) in cfgs.iter_mut().enumerate() {
            match r.sides[i]
                .clone()
                .and_then(|side| live_oracle_fence(&side, inside).map(|()| side))
            {
                Ok(side) => *cfg = Some(side),
                Err(e) => errs.push(format!("reset {}: {e}", self.side_label(i))),
            }
        }
        let [Some(sa), Some(sb)] = cfgs else {
            return Err(errs.join("; "));
        };
        // Job oracle (dan Karat) yang masih jalan bisa menulis setelah reset (gaps V12).
        let deadline = Instant::now() + self.opts.reset_jobs_settle;
        if let Err(e) = self.wait_oracle_jobs(deadline).await {
            return Err(format!("reset {}: {e}", self.side_label(0)));
        }
        if let Err(e) = self.ensure_pristine(&r).await {
            return Err(format!("reset {}: {e}", self.side_label(0)));
        }
        let [slot_a, slot_b] = &mut self.admin;
        let pristine = self.pristine.as_ref();
        let (ra, rb) = tokio::join!(
            reset_exec(&r.admin, slot_a, pristine, &sa, 0),
            reset_exec(&r.admin, slot_b, pristine, &sb, 1),
        );
        // O3: reset (DB, cache, berkas) membatalkan memo antrean idle.
        self.touch();
        for (i, res) in [ra, rb].into_iter().enumerate() {
            match res {
                // DB sisi ini kembali pristine: nilai `secret` skenario sebelumnya tidak ada lagi di DB.
                Ok(_) => self.secrets[i].clear(),
                Err(e) => errs.push(format!("reset {}: {e}", self.side_label(i))),
            }
        }
        if errs.is_empty() {
            Ok(())
        } else {
            Err(errs.join("; "))
        }
    }

    /// [`Runner::reset_side_inner`] dengan rincian waktu W7.
    async fn reset_side(&mut self, i: usize) -> Result<String, String> {
        let start = Instant::now();
        let r = self.reset_side_inner(i).await;
        self.harness_stats.reset_count += 1;
        self.harness_stats.reset_seconds += start.elapsed().as_secs_f64();
        r
    }

    /// H8: tunggu job oracle, pulihkan tabel sisi `i` dari pristine, lalu kosongkan cache sisi itu (jalur berurutan dan
    /// self-check; satu koneksi admin, slot 0, seperti sebelum O4).
    async fn reset_side_inner(&mut self, i: usize) -> Result<String, String> {
        let Some(r) = self.opts.reset.clone() else {
            return Err("reset tidak dikonfigurasi".to_owned());
        };
        let side = r.sides[i].clone()?;
        // M5-D18 h butir 1: pagar kedua di titik eksekusi (yang pertama di `main.rs:reset_setup`).
        live_oracle_fence(&side, (self.opts.inside_window)())?;
        if self.is_oracle_side(i) {
            // Job oracle yang masih jalan bisa menulis setelah reset (gaps V12).
            self.wait_oracle_jobs(Instant::now() + self.opts.reset_jobs_settle)
                .await?;
        }
        self.ensure_pristine(&r).await?;
        let summary = reset_exec(
            &r.admin,
            &mut self.admin[0],
            self.pristine.as_ref(),
            &side,
            i,
        )
        .await?;
        // DB sisi ini kembali pristine: nilai `secret` skenario sebelumnya tidak ada lagi di DB.
        self.secrets[i].clear();
        // O3: reset (DB, cache, berkas) membatalkan memo antrean idle.
        self.touch();
        Ok(summary)
    }

    /// Keadaan DB pristine (dibaca sekali per run lewat koneksi admin slot 0); tiruan tidak butuh.
    async fn ensure_pristine(&mut self, r: &ResetSetup) -> Result<(), String> {
        let ResetDb::Mysql(opts) = &r.admin else {
            return Ok(());
        };
        if self.pristine.is_some() {
            return Ok(());
        }
        let conn = open_admin(&mut self.admin[0], opts).await?;
        let p = dbdiff::load_pristine(conn, &r.pristine)
            .await
            .map_err(|e| e.to_string())?;
        self.pristine = Some(p);
        Ok(())
    }

    /// Sisi `i` adalah oracle (job asinkron RQ): sisi A, atau kedua sisi pada self-check.
    fn is_oracle_side(&self, i: usize) -> bool {
        i == 0 || self.cfg.self_check
    }

    /// Tunda skenario `name` yang menyalakan scheduler oracle sampai jauh dari tick ([`scheduler_tick_wait`]).
    async fn scheduler_tick_guard(&mut self, name: &str) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let Some(wait) = scheduler_tick_wait(now.as_secs_f64()) else {
            return;
        };
        println!(
            "  jeda tick scheduler oracle sebelum {name} (activate_scheduler, tick {ORACLE_SCHEDULER_TICK_SECS} dtk): \
             {:.1} dtk",
            wait.as_secs_f64()
        );
        tokio::time::sleep(wait).await;
        self.harness_stats.scheduler_tick_waits += 1;
        self.harness_stats.scheduler_tick_seconds += wait.as_secs_f64();
    }

    /// Snapshot "sebelum" dbdiff sisi `i` (`None` bila sumber selisih tiruan). Hanya membaca `self`, jadi O4 bisa
    /// membuat snapshot kedua sisi serentak.
    async fn dbdiff_begin(&self, i: usize) -> Result<Option<Snap>, String> {
        if self.opts.fake_delta.is_some() {
            return Ok(None);
        }
        let opts = if i == 0 {
            &self.cfg.a_db
        } else {
            &self.cfg.b_db
        };
        let Some(opts) = opts.clone() else {
            return Err(
                "database sisi ini tidak dikonfigurasi (--oracle-db / --karat-db / --karat-sites)"
                    .to_owned(),
            );
        };
        if self.ddl_run {
            return DdlSnapshot::begin(&opts)
                .await
                .map(|s| Some(Snap::Ddl(s)))
                .map_err(|e| e.to_string());
        }
        Snapshot::begin(&opts)
            .await
            .map(|s| Some(Snap::Plain(s)))
            .map_err(|e| e.to_string())
    }

    /// Selisih kedua sisi sejak [`Runner::dbdiff_begin`] (akhir skenario). Berurutan: [`Runner::dbdiff_end`] sisi A
    /// (menunggu antrean job oracle dan Karat idle) lalu sisi B. O4: antrean ditunggu sekali bila ada sisi yang punya
    /// snapshot (jalur berurutan menunggu sebelum sisi A, jadi sisi B selesai sesudah antrean idle juga), lalu
    /// `Snapshot::finish` kedua sisi serentak lewat koneksi DB masing-masing; galat tunggu menjadi galat sisi A seperti
    /// di jalur berurutan. Skenario `ddl: true` dan selisih tiruan tetap lewat jalur berurutan.
    async fn dbdiff_end_pair(
        &mut self,
        snaps: [Option<Result<Option<Snap>, String>>; 2],
    ) -> [Result<Delta, String>; 2] {
        let plain = |s: &Option<Result<Option<Snap>, String>>| {
            !matches!(s, Some(Ok(Some(Snap::Ddl(_)))) | Some(Ok(None)))
        };
        if !self.concurrent_sides() || self.opts.fake_delta.is_some() || !snaps.iter().all(plain) {
            let mut out = Vec::with_capacity(2);
            for (i, slot) in snaps.into_iter().enumerate() {
                out.push(match slot {
                    Some(Ok(snap)) => self.dbdiff_end(i, snap).await,
                    Some(Err(e)) => Err(e),
                    None => Err("snapshot tidak dibuat".to_owned()),
                });
            }
            let b = out.pop().unwrap_or_else(|| Err("-".into()));
            let a = out.pop().unwrap_or_else(|| Err("-".into()));
            return [a, b];
        }
        let [sa, sb] = snaps;
        let take = |s: Option<Result<Option<Snap>, String>>| -> Result<Snapshot, String> {
            match s {
                Some(Ok(Some(Snap::Plain(snap)))) => Ok(snap),
                Some(Err(e)) => Err(e),
                Some(Ok(_)) => Err("snapshot tidak ada".to_owned()),
                None => Err("snapshot tidak dibuat".to_owned()),
            }
        };
        let (mut sa, sb) = (take(sa), take(sb));
        if sa.is_ok() || sb.is_ok() {
            let deadline = Instant::now() + self.opts.jobs_settle;
            if let Err(e) = self.wait_oracle_jobs(deadline).await {
                sa = Err(e);
            }
        }
        let [ca, cb] = &mut self.conns;
        let (ra, rb) = tokio::join!(
            finish_plain(ca, self.cfg.a_db.as_ref(), sa),
            finish_plain(cb, self.cfg.b_db.as_ref(), sb),
        );
        [ra, rb]
    }

    /// Selisih sisi `i` sejak [`Runner::dbdiff_begin`], setelah antrean job oracle idle.
    async fn dbdiff_end(&mut self, i: usize, snap: Option<Snap>) -> Result<Delta, String> {
        if self.is_oracle_side(i) {
            self.wait_oracle_jobs(Instant::now() + self.opts.jobs_settle)
                .await?;
        }
        if let Some(f) = &self.opts.fake_delta {
            return f(i);
        }
        let snap = snap.ok_or_else(|| "snapshot tidak ada".to_owned())?;
        let r = match snap {
            Snap::Plain(snap) => {
                let conn = self.conn(i).await.map_err(|e| e.to_string())?;
                snap.finish(conn).await.map_err(|e| e.to_string())
            }
            Snap::Ddl(snap) => {
                // Tabel ber-DDL: "sebelum" dari DB pristine (skema dibaca sekali, dipakai lagi oleh SCHEMA_STEP).
                let schema = self.schema_delta(i).await;
                self.schema_cache[i] = Some(schema.clone());
                let tables = schema?.tables;
                let r = self.opts.reset.clone().ok_or("reset tidak dikonfigurasi")?;
                let ResetDb::Mysql(admin) = &r.admin else {
                    return Err("dbdiff ddl butuh koneksi admin MariaDB".to_owned());
                };
                let mut pristine = db::connect(&(**admin).clone().database(&r.pristine))
                    .await
                    .map_err(|e| format!("DB pristine: {e}"))?;
                let conn = self.conn(i).await.map_err(|e| e.to_string())?;
                snap.finish(conn, &mut pristine, &tables)
                    .await
                    .map_err(|e| e.to_string())
            }
        };
        if r.is_err() {
            self.conns[i] = None;
        }
        r
    }

    /// Langkah laporan dbdiff dari selisih kedua sisi (`tol` = batas pergeseran timestamp skenario, L7-05).
    async fn dbdiff_report(
        &mut self,
        deltas: [Result<Delta, String>; 2],
        sides: &mut [Side; 2],
        tol: f64,
    ) -> StepReport {
        let labels_owned = [self.cfg.a.label.clone(), self.cfg.b.label.clone()];
        let labels = Labels {
            a: &labels_owned[0],
            b: &labels_owned[1],
        };
        let cfg = self.opts.dbdiff_cfg.clone();
        let key = if cfg.tables.values().any(|r| !r.decrypt.is_empty()) {
            self.encryption_key().await.ok()
        } else {
            None
        };
        let mut lines = Vec::new();
        let mut na = sides[0].norm.clone();
        let mut nb = sides[1].norm.clone();
        let mut report_lines = Vec::new();
        match &deltas {
            [Ok(a), Ok(b)] => {
                lines = dbdiff::compare(
                    [a, b],
                    &cfg,
                    [&mut na, &mut nb],
                    key.as_deref(),
                    labels,
                    tol,
                );
                // W4 mode laporan (S2): selisih tabel non-transaksional dicatat, tidak menentukan status langkah.
                report_lines = dbdiff::compare_report(
                    [a, b],
                    &cfg,
                    [&mut na, &mut nb],
                    key.as_deref(),
                    labels,
                    tol,
                );
            }
            _ => {
                for (label, d) in [labels.a, labels.b].iter().zip(&deltas) {
                    if let Err(e) = d {
                        lines.push(format!("dbdiff di {label}: {e}"));
                    }
                }
            }
        }
        if !lines.is_empty() {
            let mut legend = Vec::new();
            for ph in placeholders_in(&lines.join("\n")) {
                let ra = na.raw_of(&ph).unwrap_or("-");
                let rb = nb.raw_of(&ph).unwrap_or("-");
                legend.push(format!(
                    "legenda {ph}: {}={ra:?} {}={rb:?}",
                    labels.a, labels.b
                ));
            }
            lines.extend(legend);
        }
        let status = if lines.is_empty() {
            StepStatus::Pass
        } else {
            StepStatus::Fail
        };
        if !report_lines.is_empty() {
            self.harness_stats.myisam_report_scenarios += 1;
            self.harness_stats.myisam_report_lines += report_lines.len() as u64;
            lines.extend(report_lines);
        }
        StepReport {
            name: DBDIFF_STEP.to_owned(),
            status,
            http: None,
            deviation: None,
            lines,
        }
    }

    /// Self-check `isolation: reset` (H8): reset, fase sisi A, reset, fase sisi B, lalu bandingkan rekaman.
    async fn run_sequential(
        &mut self,
        l: &Loaded,
        initial: [Side; 2],
        dbdiff: bool,
        tick_guard: bool,
        report: &mut ScenarioReport,
    ) {
        let mut recs = Vec::with_capacity(2);
        for (i, init) in initial.iter().enumerate() {
            if let Err(e) = self.reset_side(0).await {
                report.setup_error = Some(format!("reset sebelum fase {}: {e}", init.target.label));
                return;
            }
            // Satu tunda untuk kedua fase (fase B dan reset sesudahnya masih di dalam SCHEDULER_TICK_BEFORE).
            if i == 0 && tick_guard {
                self.scheduler_tick_guard(&l.scenario.name).await;
            }
            let mut side = init.clone();
            match self.record_side(l, i, &mut side, dbdiff).await {
                Ok(r) => recs.push(r),
                Err(e) => {
                    report.setup_error = Some(e);
                    return;
                }
            }
        }
        let rb = recs.pop().unwrap_or_default();
        let ra = recs.pop().unwrap_or_default();
        let mut sides = initial;
        for (side, rec) in sides.iter_mut().zip([&ra, &rb]) {
            if let Some(resp) = &rec.login {
                side.absorb_cookies(resp);
            }
        }
        for (i, (side, rec)) in sides.iter_mut().zip([&ra, &rb]).enumerate() {
            if let Some(ip) = &rec.ip {
                self.client_ips[i] = Some(ip.clone());
            }
            if let Some(ip) = &self.client_ips[i] {
                side.add_value_mask(ip, "<CLIENT_IP>", Bound::Ip);
            }
        }
        let SideRecord {
            resps: resps_a,
            dumps: dumps_a,
            waits: waits_a,
            fs: fs_a,
            redis: redis_a,
            delta: delta_a,
            schema: schema_a,
            ..
        } = ra;
        let SideRecord {
            resps: resps_b,
            dumps: dumps_b,
            waits: waits_b,
            fs: fs_b,
            redis: redis_b,
            delta: delta_b,
            schema: schema_b,
            ..
        } = rb;
        self.replay = Some(Replay {
            resps: [resps_a, resps_b],
            dumps: [dumps_a, dumps_b],
            waits: [waits_a, waits_b],
            fs: [fs_a, fs_b],
            redis: [redis_a, redis_b],
        });
        for (i, step) in l.scenario.steps.iter().enumerate() {
            let r = self.run_step(l, i, step, &mut sides).await;
            report.steps.push(r);
        }
        self.replay = None;
        if dbdiff {
            let none = || Err("selisih tidak direkam".to_owned());
            let tol = l.scenario.ts_tolerance.unwrap_or(DEFAULT_TS_TOLERANCE) as f64;
            let st = self
                .dbdiff_report(
                    [delta_a.unwrap_or_else(none), delta_b.unwrap_or_else(none)],
                    &mut sides,
                    tol,
                )
                .await;
            report.steps.push(st);
        }
        if self.ddl_run {
            let none = || Err("skema tidak direkam".to_owned());
            let st =
                self.schema_report([schema_a.unwrap_or_else(none), schema_b.unwrap_or_else(none)]);
            report.steps.push(st);
        }
    }

    /// Satu fase sisi self-check berurutan: login, langkah (respons, `capture`, dump `db_check`), logout, selisih.
    async fn record_side(
        &mut self,
        l: &Loaded,
        i: usize,
        side: &mut Side,
        dbdiff: bool,
    ) -> Result<SideRecord, String> {
        let sc = &l.scenario;
        let mut rec = SideRecord::default();
        if sc.user() != "Guest" {
            self.touch();
            let resp = login(side, sc.user(), self.cfg.timeout)
                .await
                .map_err(|e| format!("login {} di {}: {e}", sc.user(), side.target.label))?;
            rec.login = Some(resp);
            if dbdiff || sc.steps.iter().any(|s| !s.db_check.is_empty()) {
                rec.ip = self.read_client_ip(i, sc.user()).await;
            }
        }
        let snap = if dbdiff {
            match self.dbdiff_begin(i).await {
                Ok(s) => s,
                Err(e) => {
                    rec.delta = Some(Err(e));
                    None
                }
            }
        } else {
            None
        };
        for (idx, step) in sc.steps.iter().enumerate() {
            let req = match build_request(sc, step, side) {
                Ok(r) => r,
                Err(e) => {
                    // Perbandingan membangun ulang request dan melaporkan kesalahan yang sama.
                    rec.resps
                        .push(Err(format!("request tidak bisa dibuat: {e}")));
                    continue;
                }
            };
            let before = self.redis_counts(i, step, side).await;
            self.touch();
            let res = exchange(sc, step, side, req, self.cfg.timeout).await;
            let Ok(x) = &res else {
                rec.resps.push(res);
                continue;
            };
            if !step.redis_check.is_empty() {
                let after = self.redis_counts(i, step, side).await;
                for (ci, d) in redis_deltas(before, after).into_iter().enumerate() {
                    rec.redis.insert((idx, ci), d);
                }
            }
            let resp = &x.resp;
            let jar_view = side.absorb_step_cookies(resp, explicit_cookie(sc, step));
            if let Ok(doc) = build_doc(resp.status, &resp.headers, &resp.body, jar_view) {
                for (name, cap) in &step.capture {
                    if let Ok(v) = capture(&doc, cap) {
                        side.vars.insert(name.clone(), v);
                    }
                }
            }
            rec.resps.push(res);
            for (ci, check) in step.db_check.iter().enumerate() {
                let w = match check.where_clause().map(|w| render_str(w, &side.vars)) {
                    Some(Err(_)) => continue, // dilaporkan saat perbandingan
                    Some(Ok(w)) => Some(w),
                    None => None,
                };
                if let Some(ms) = check.settle()
                    && let Err(e) = self
                        .wait_oracle_jobs(Instant::now() + Duration::from_millis(ms))
                        .await
                {
                    rec.waits.insert((idx, ci), e);
                }
                let rows = self
                    .dump(i, check.table(), w.as_deref(), check.columns())
                    .await
                    .map_err(|e| e.to_string());
                rec.dumps.insert((idx, ci), rows);
            }
            for (fi, check) in step.fs_check.iter().enumerate() {
                let st = self.fs_state(i, &check.path, &side.vars).await;
                rec.fs.insert((idx, fi), st);
            }
        }
        if dbdiff && rec.delta.is_none() {
            rec.delta = Some(self.dbdiff_end(i, snap).await);
        }
        if self.ddl_run {
            rec.schema = Some(match self.schema_cache[i].take() {
                Some(c) => c,
                None => self.schema_delta(i).await,
            });
        }
        self.touch();
        teardown_logout(side, self.cfg.timeout).await;
        Ok(rec)
    }

    /// Buka [`Session`] untuk user skenario `loaded` (langkahnya diabaikan): login di kedua sisi.
    pub async fn open_session(&mut self, loaded: Loaded) -> Result<Session, String> {
        let sc = &loaded.scenario;
        let mut sides = self.new_sides(sc)?;
        self.touch();
        if sc.user() != "Guest" {
            let errs = login_sides(
                &mut sides,
                sc.user(),
                self.cfg.timeout,
                self.concurrent_sides(),
            )
            .await;
            if let Some(e) = errs.into_iter().next() {
                return Err(e);
            }
        }
        Ok(Session { loaded, sides })
    }

    /// Jalankan satu langkah di sesi (`index` hanya untuk nama file `--dump`).
    pub async fn run_session_step(
        &mut self,
        session: &mut Session,
        index: usize,
        step: &Step,
    ) -> StepReport {
        for side in &mut session.sides {
            side.reset_norm();
        }
        self.run_step(&session.loaded, index, step, &mut session.sides)
            .await
    }

    /// Logout kedua sisi (hasilnya diabaikan).
    pub async fn close_session(&mut self, mut session: Session) {
        self.touch();
        teardown_sides(
            &mut session.sides,
            self.cfg.timeout,
            self.concurrent_sides(),
        )
        .await;
    }

    async fn run_step(
        &mut self,
        l: &Loaded,
        index: usize,
        step: &Step,
        sides: &mut [Side; 2],
    ) -> StepReport {
        // O3: request (dan langkah realtime) langkah ini membatalkan memo antrean idle.
        self.touch();
        // H5: baris sejak langkah sebelumnya (atau persiapan skenario) milik langkah sebelumnya.
        if let Some(run) = &mut self.log {
            let lines = run.tail.read_new();
            let (at, phase) = match index.checked_sub(1) {
                Some(prev) => (prev, Phase::After),
                None => (0, Phase::Setup),
            };
            run.attr.add(at, phase, &lines);
        }
        let rep = self.run_step_inner(l, index, step, sides).await;
        if let Some(run) = &mut self.log {
            let lines = run.tail.read_new();
            run.attr.add(index, Phase::Step, &lines);
        }
        // Jendela request (bukti awalan waktu nama hash, `normalize::ReqWindow`) hanya berlaku untuk respons dan
        // `db_check` langkah ini, tidak untuk langkah berikutnya atau dbdiff akhir skenario.
        for side in sides.iter_mut() {
            side.norm.set_window(None);
        }
        rep
    }

    async fn run_step_inner(
        &mut self,
        l: &Loaded,
        index: usize,
        step: &Step,
        sides: &mut [Side; 2],
    ) -> StepReport {
        let sc = &l.scenario;
        let labels_owned = [self.cfg.a.label.clone(), self.cfg.b.label.clone()];
        let labels = Labels {
            a: &labels_owned[0],
            b: &labels_owned[1],
        };
        let mut rep = StepReport {
            name: step.name.clone(),
            status: StepStatus::Fail,
            http: None,
            deviation: step.deviation.clone(),
            lines: Vec::new(),
        };

        let mut resps = Vec::with_capacity(2);
        // Event socket per sisi (langkah `realtime`), menjadi akar `realtime` dokumen respons.
        let mut events: [Option<Vec<Value>>; 2] = [None, None];
        // `redis_check` (G2-fix-c): selisih per sisi yang diukur run ini (bukan rekaman self-check).
        let mut redis_live: [Vec<Result<i64, String>>; 2] = [Vec::new(), Vec::new()];
        let concurrent = self.concurrent_sides();
        if concurrent {
            // O4: request kedua sisi dibangun dulu (galat bangun dilaporkan per sisi, tanpa mengirim apa pun), lalu
            // dikirim serentak; langkah realtime juga (socket, subscribe, pemicu, dan jeda per sisi berjalan
            // bersamaan). Galat kirim kedua sisi dilaporkan (kegagalan satu sisi tidak menutupi sisi lain).
            let mut reqs = Vec::with_capacity(2);
            for side in sides.iter() {
                match build_request(sc, step, side) {
                    Ok(r) => reqs.push(Some(r)),
                    Err(e) => {
                        rep.lines.push(format!(
                            "{}: request tidak bisa dibuat: {e}",
                            side.target.label
                        ));
                        reqs.push(None);
                    }
                }
            }
            let (Some(Some(rb)), Some(Some(ra))) = (reqs.pop(), reqs.pop()) else {
                return rep;
            };
            let timeout = self.cfg.timeout;
            let (ba, bb) = tokio::join!(
                self.redis_counts(0, step, &sides[0]),
                self.redis_counts(1, step, &sides[1]),
            );
            let (xa, xb) = tokio::join!(
                exchange(sc, step, &sides[0], ra, timeout),
                exchange(sc, step, &sides[1], rb, timeout),
            );
            if !step.redis_check.is_empty() {
                let (aa, ab) = tokio::join!(
                    self.redis_counts(0, step, &sides[0]),
                    self.redis_counts(1, step, &sides[1]),
                );
                redis_live = [redis_deltas(ba, aa), redis_deltas(bb, ab)];
            }
            self.harness_stats.concurrent_steps += 1;
            for (si, res) in [xa, xb].into_iter().enumerate() {
                match res {
                    Ok(x) => {
                        resps.push(x.resp);
                        events[si] = x.events;
                    }
                    Err(e) => rep.lines.push(format!("{}: {e}", sides[si].target.label)),
                }
            }
            if !rep.lines.is_empty() {
                return rep;
            }
        }
        // Berurutan (self-check, rekaman self-check, `serial_sides`): sisi A dikirim dan dijawab dulu, lalu sisi B.
        for (si, side) in sides.iter().enumerate().filter(|_| !concurrent) {
            let req = match build_request(sc, step, side) {
                Ok(r) => r,
                Err(e) => {
                    rep.lines.push(format!(
                        "{}: request tidak bisa dibuat: {e}",
                        side.target.label
                    ));
                    return rep;
                }
            };
            let res = match &self.replay {
                Some(r) => r.resps[si]
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| Err("respons tidak terekam".to_owned())),
                None => {
                    // Berurutan: selisih Redis tiap sisi diukur mengapit request sisi itu saja.
                    let before = self.redis_counts(si, step, side).await;
                    let res = exchange(sc, step, side, req, self.cfg.timeout).await;
                    if !step.redis_check.is_empty() {
                        let after = self.redis_counts(si, step, side).await;
                        redis_live[si] = redis_deltas(before, after);
                    }
                    res
                }
            };
            match res {
                Ok(x) => {
                    resps.push(x.resp);
                    events[si] = x.events;
                }
                Err(e) => {
                    rep.lines.push(format!("{}: {e}", side.target.label));
                    return rep;
                }
            }
        }
        let [ra, rb] = [&resps[0], &resps[1]];
        rep.http = Some((ra.status, rb.status));
        // K29 (G5-INT-2): nama `make_autoname("hash")` yang dibuat request ini membawa awalan waktu dari jendelanya.
        for (side, resp) in sides.iter_mut().zip([ra, rb]) {
            side.norm.set_window(resp.window);
        }
        // Selisih yang tidak pernah dimaafkan `deviation` (lihat dokumentasi modul).
        let mut hard_fail = false;
        if step.request.method == "HEAD" {
            for (side, resp) in sides.iter().zip([ra, rb]) {
                if !resp.body.is_empty() {
                    hard_fail = true;
                    rep.lines.push(format!(
                        "HEAD: body tidak kosong di {} ({} byte)",
                        side.target.label,
                        resp.body.len()
                    ));
                }
            }
        }

        // Tahap 1: dokumen mentah + capture.
        let mut parsed = Vec::with_capacity(2);
        // H6: body JSON yang gagal di-parse dicatat, tidak lagi diam (tidak menentukan status langkah).
        let mut warnings = Vec::new();
        let explicit = explicit_cookie(sc, step);
        for ((side, resp), ev) in sides.iter_mut().zip([ra, rb]).zip(&mut events) {
            let jar_view = side.absorb_step_cookies(resp, explicit);
            match build_doc_checked(resp.status, &resp.headers, &resp.body, jar_view) {
                Ok((mut d, warn)) => {
                    if let Some(w) = warn {
                        warnings.push(format!("PERINGATAN {}: {w}", side.target.label));
                    }
                    if let (Some(ev), Value::Object(m)) = (ev.take(), &mut d) {
                        m.insert(Root::Realtime.key().to_owned(), Value::Array(ev));
                    }
                    parsed.push(d);
                }
                Err(e) => {
                    rep.lines.push(e.to_string());
                    return rep;
                }
            }
        }
        for (name, cap) in &step.capture {
            for (i, (side, doc)) in sides.iter_mut().zip(&parsed).enumerate() {
                match capture(doc, cap) {
                    Ok(v) => {
                        if let Some(ph) = cap.secret() {
                            let (text, ph) = (value_text(&v), format!("<{ph}>"));
                            side.norm.add_secret(&text, &ph);
                            self.secrets[i].push((text, ph));
                        }
                        side.vars.insert(name.clone(), v);
                    }
                    Err(e) => rep
                        .lines
                        .push(format!("capture `{name}` di {}: {e}", side.target.label)),
                }
            }
        }

        // `ignore`: key body tak deterministik di oracle dibuang dari kedua sisi (juga `raw`, juga self-check).
        let mut ignored = Vec::with_capacity(step.ignore.len());
        for ig in &step.ignore {
            match ExpectPath::parse(&ig.path) {
                Ok(p) if crate::ignore::valid_path(&p) => ignored.push(p),
                Ok(_) => {
                    hard_fail = true;
                    rep.lines.push(format!(
                        "ignore `{}`: harus berakar body dan berakhir di key",
                        ig.path
                    ));
                }
                Err(e) => {
                    hard_fail = true;
                    rep.lines.push(format!("ignore `{}`: {e}", ig.path));
                }
            }
        }
        for doc in &mut parsed {
            crate::ignore::apply(doc, &ignored);
        }

        // `listdir_order` (K12): urutan `os.listdir` dikanonikkan di kedua sisi (juga `raw`, juga self-check).
        let mut listdir = Vec::with_capacity(step.listdir_order.len());
        for e in &step.listdir_order {
            match ExpectPath::parse(&e.path) {
                Ok(path) if crate::listdir::valid_path(&path) => {
                    listdir.push(crate::listdir::Entry { path, form: e.form });
                }
                Ok(_) => {
                    hard_fail = true;
                    rep.lines.push(format!(
                        "listdir_order `{}`: harus berakar body (tanpa $keys/$len)",
                        e.path
                    ));
                }
                Err(err) => {
                    hard_fail = true;
                    rep.lines.push(format!("listdir_order `{}`: {err}", e.path));
                }
            }
        }
        for (label, doc) in [labels.a, labels.b].into_iter().zip(&mut parsed) {
            for p in crate::listdir::apply(doc, &listdir) {
                hard_fail = true;
                rep.lines.push(format!("{p} di {label}"));
            }
        }

        // Tahap 2 dan 3: masker lalu token.
        let mut prepared = parsed;
        let site_file = crate::normalize::is_site_file_path(&step.request.path);
        for (side, doc) in sides.iter_mut().zip(prepared.iter_mut()) {
            // H7: ETag nginx berkas unggahan dibandingkan bagian ukurannya saja.
            if site_file && let Err(e) = crate::normalize::mask_file_etag(doc) {
                rep.lines.push(e.to_string());
                return rep;
            }
            if let Err(e) = mask(doc, &side.norm) {
                rep.lines.push(e.to_string());
                return rep;
            }
            apply_volatile(doc, &mut side.norm);
        }
        let mut na = prepared[0].clone();
        let mut nb = prepared[1].clone();
        {
            let [sa, sb] = sides_mut(sides);
            if let Err(e) = normalize_pair(&mut na, &mut nb, &mut sa.norm, &mut sb.norm) {
                rep.lines.push(e.to_string());
                return rep;
            }
        }
        let mut unordered = Vec::new();
        for p in &step.unordered {
            match ExpectPath::parse(p) {
                Ok(path) => {
                    sort_unordered(&mut na, &path);
                    sort_unordered(&mut nb, &path);
                    unordered.push(path);
                }
                Err(e) => {
                    hard_fail = true;
                    rep.lines.push(format!("unordered `{p}`: {e}"));
                }
            }
        }
        for p in &step.unordered_keys {
            match ExpectPath::parse(p) {
                Ok(path) => {
                    for (label, doc) in [(labels.a, &mut na), (labels.b, &mut nb)] {
                        if sort_keys_at(doc, &path) > 0 {
                            hard_fail = true;
                            rep.lines.push(format!(
                                "unordered_keys `{p}`: array di {label}; maksudnya `{p}[*]`?"
                            ));
                        }
                    }
                }
                Err(e) => {
                    hard_fail = true;
                    rep.lines.push(format!("unordered_keys `{p}`: {e}"));
                }
            }
        }
        // M5-D18 h: toleransi angka per path (`Retry-After` 3600 vs 3599) sebelum perbandingan.
        for (p, n) in &step.tolerance {
            match ExpectPath::parse(p) {
                Ok(path) => align_within_tolerance(&na, &mut nb, &path, *n),
                Err(e) => {
                    hard_fail = true;
                    rep.lines.push(format!("tolerance `{p}`: {e}"));
                }
            }
        }
        let tol = sc.ts_tolerance.unwrap_or(DEFAULT_TS_TOLERANCE) as f64;

        let mut body_failed = false;
        let mut raw_lines = Vec::new();
        for p in &step.expect_same {
            let path = match ExpectPath::parse(p) {
                Ok(path) => path,
                Err(e) => {
                    hard_fail = true;
                    rep.lines.push(format!("path `{p}`: {e}"));
                    continue;
                }
            };
            let (va, vb) = (path.extract(&na), path.extract(&nb));
            let d = diff_opt(p, va.as_ref(), vb.as_ref(), labels);
            if d.is_empty() {
                let in_unordered = unordered.iter().any(|u| u.covers(&path));
                if !in_unordered
                    && let (Some(x), Some(y)) =
                        (path.extract(&prepared[0]), path.extract(&prepared[1]))
                {
                    drift(p, &x, &y, tol, labels, &mut rep.lines);
                }
            } else if path.root == Root::Raw {
                raw_lines = d;
            } else {
                body_failed |= path.root == Root::Body;
                // ADR 0002: bentuk error wajib sama walau teksnya dimaafkan deviasi (Tier B).
                hard_fail |= path.root == Root::ErrorShape;
                rep.lines.extend(d);
            }
        }
        if !raw_lines.is_empty() {
            if body_failed {
                // Selisih raw hampir selalu akibat selisih body yang sudah dilaporkan; ringkas.
                rep.lines
                    .push("raw: berbeda (lihat selisih body di atas)".to_owned());
            } else {
                rep.lines.extend(raw_lines);
            }
        }

        for (ci, check) in step.db_check.iter().enumerate() {
            self.db_check(check, (index, ci), sides, tol, labels, &mut rep.lines)
                .await;
        }
        for (fi, check) in step.fs_check.iter().enumerate() {
            self.fs_check(check, (index, fi), sides, labels, &mut rep.lines)
                .await;
        }
        for (ci, check) in step.redis_check.iter().enumerate() {
            let got = |si: usize| -> Result<i64, String> {
                match &self.replay {
                    Some(r) => r.redis[si]
                        .get(&(index, ci))
                        .cloned()
                        .unwrap_or_else(|| Err("selisih tidak terekam".to_owned())),
                    None => redis_live[si]
                        .get(ci)
                        .cloned()
                        .unwrap_or_else(|| Err("selisih tidak diukur".to_owned())),
                }
            };
            rep.lines
                .extend(compare_redis(check, [got(0), got(1)], labels));
        }

        if let Some(dir) = &self.cfg.dump_dir {
            dump_step(dir, l, index, &labels_owned, &na, &nb);
        }

        if !rep.lines.is_empty() {
            let mut legend = Vec::new();
            for ph in placeholders_in(&rep.lines.join("\n")) {
                let ra = sides[0].norm.raw_of(&ph).unwrap_or("-");
                let rb = sides[1].norm.raw_of(&ph).unwrap_or("-");
                legend.push(format!(
                    "legenda {ph}: {}={ra:?} {}={rb:?}",
                    labels.a, labels.b
                ));
            }
            rep.lines.extend(legend);
        }
        let excused = step.deviation.is_some() && !self.cfg.self_check && !hard_fail;
        rep.status = match (rep.lines.is_empty(), excused) {
            (true, _) => StepStatus::Pass,
            (false, true) => StepStatus::Deviation,
            (false, false) => StepStatus::Fail,
        };
        rep.lines.extend(warnings);
        rep
    }

    /// Jumlah elemen setiap kunci `redis_check` langkah di sisi `i` (kosong bila langkah tanpa `redis_check`).
    async fn redis_counts(&self, i: usize, step: &Step, side: &Side) -> Vec<Result<i64, String>> {
        let mut out = Vec::with_capacity(step.redis_check.len());
        for check in &step.redis_check {
            out.push(self.redis_count(i, check, &side.vars).await);
        }
        out
    }

    /// `LLEN`/`ZCARD` `<db>|<key>` di sumber Redis sisi `i` (hanya baca). Oracle hidup hanya di dalam jendela.
    async fn redis_count(
        &self,
        i: usize,
        check: &crate::scenario::RedisCheck,
        vars: &Vars,
    ) -> Result<i64, String> {
        let key = render_str(&check.key, vars).map_err(|e| e.to_string())?;
        let cmd = check.kind.command();
        match &self.opts.redis[i] {
            None => Err("sumber Redis sisi ini tidak dikonfigurasi".to_owned()),
            Some(RedisSource::Fake(f)) => f(i, cmd, &key),
            Some(RedisSource::Tcp { addr, db }) => {
                crate::oracle_jobs::redis_int_tcp(addr, &[cmd, &format!("{db}|{key}")]).await
            }
            Some(RedisSource::OracleCompose { project, db }) => {
                if !(self.opts.inside_window)() {
                    return Err(
                        "TIDAK-DIJALANKAN: baca redis-cache oracle hidup di luar jendela oracle (M5-D18 h)"
                            .to_owned(),
                    );
                }
                crate::oracle_jobs::redis_int_compose(project, &[cmd, &format!("{db}|{key}")]).await
            }
        }
    }

    /// H2: keadaan berkas satu entri `fs_check` di kedua sisi (rekaman pada self-check berurutan).
    async fn fs_check(
        &mut self,
        check: &FsCheck,
        at: (usize, usize),
        sides: &[Side; 2],
        labels: Labels<'_>,
        lines: &mut Vec<String>,
    ) {
        let mut states = Vec::with_capacity(2);
        for (i, side) in sides.iter().enumerate() {
            let label = if i == 0 { labels.a } else { labels.b };
            let st = match &self.replay {
                Some(r) => r.fs[i]
                    .get(&at)
                    .cloned()
                    .unwrap_or_else(|| Err("keadaan berkas tidak terekam".to_owned())),
                None => self.fs_state(i, &check.path, &side.vars).await,
            };
            match st {
                Ok(s) => states.push(s),
                Err(e) => {
                    lines.push(format!("fs_check `{}` di {label}: {e}", check.path));
                    return;
                }
            }
        }
        lines.extend(crate::fsdiff::compare(
            &check.path,
            check.sha256.as_deref(),
            check.absent,
            [&states[0], &states[1]],
            [labels.a, labels.b],
        ));
    }

    /// `sha256` berkas `path` (di-render dengan variabel sisi) di sisi `i`, `None` bila tidak ada.
    async fn fs_state(&self, i: usize, path: &str, vars: &Vars) -> Result<Option<String>, String> {
        let rel = render_str(path, vars).map_err(|e| e.to_string())?;
        let src = self.opts.fs[i].as_ref().ok_or_else(|| {
            "sumber berkas sisi ini tidak dikonfigurasi (oracle: proyek compose; Karat: --karat-sites)".to_owned()
        })?;
        crate::fsdiff::read_state(src, i, &rel).await
    }

    async fn db_check(
        &mut self,
        check: &DbCheck,
        at: (usize, usize),
        sides: &mut [Side; 2],
        tol: f64,
        labels: Labels<'_>,
        lines: &mut Vec<String>,
    ) {
        let table = check.table();
        let mut wheres: [Option<String>; 2] = [None, None];
        for (i, side) in sides.iter().enumerate() {
            match check.where_clause().map(|w| render_str(w, &side.vars)) {
                Some(Err(e)) => {
                    lines.push(format!("db_check {table} di {}: {e}", side.target.label));
                    return;
                }
                Some(Ok(w)) => wheres[i] = Some(w),
                None => {}
            }
        }
        // H5: tulisan asinkron oracle (job RQ setelah commit) harus selesai dulu; tanpa ini keadaan antara yang
        // kebetulan sama di kedua sisi (mis. Version belum terhapus di keduanya) lolos sebagai "sama".
        // Self-check berurutan: dump sudah diambil di fase sisinya (setelah menunggu job), satu percobaan saja.
        let replaying = self.replay.is_some();
        if let Some(r) = &self.replay {
            for w in &r.waits {
                if let Some(e) = w.get(&at) {
                    lines.push(format!("db_check {table}: {e}"));
                }
            }
        }
        let deadline = check
            .settle()
            .filter(|_| !replaying)
            .map(|ms| Instant::now() + Duration::from_millis(ms));
        if let Some(dl) = deadline
            && let Err(e) = self.wait_oracle_jobs(dl).await
        {
            lines.push(format!("db_check {table}: {e}"));
        }
        loop {
            let attempt = match self.db_attempt(check, at, &wheres, sides, labels).await {
                Ok(a) => a,
                Err(errs) => {
                    lines.extend(errs);
                    return;
                }
            };
            let path = format!("db[{table}]");
            let d = diff_opt(
                &path,
                Some(&attempt.norm[0]),
                Some(&attempt.norm[1]),
                labels,
            );
            let expired = deadline.is_none_or(|dl| Instant::now() >= dl);
            if d.is_empty() || expired || replaying || !attempt.notes.is_empty() {
                let [sa, sb] = attempt.side_norm;
                sides[0].norm = sa;
                sides[1].norm = sb;
                lines.extend(attempt.notes);
                if d.is_empty() {
                    drift(&path, &attempt.raw[0], &attempt.raw[1], tol, labels, lines);
                } else {
                    if let Some(ms) = check.settle().filter(|_| !replaying) {
                        lines.push(format!("db[{table}]: masih berbeda setelah settle {ms} ms"));
                    }
                    lines.extend(d);
                }
                return;
            }
            tokio::time::sleep(self.opts.settle_poll).await;
        }
    }

    /// Satu dump kedua sisi: baris → `decrypt` → urut H1 (kunci dimasker sisi) → masker → `volatile` →
    /// normalisasi berpasangan. Normalisasi memakai salinan state sisi; pemanggil memasangnya hanya untuk percobaan
    /// terakhir (`settle` tidak menggeser nomor placeholder).
    async fn db_attempt(
        &mut self,
        check: &DbCheck,
        at: (usize, usize),
        wheres: &[Option<String>; 2],
        sides: &[Side; 2],
        labels: Labels<'_>,
    ) -> Result<DbAttempt, Vec<String>> {
        let table = check.table();
        let mut notes = Vec::new();
        let mut raw = Vec::with_capacity(2);
        let mut norms = Vec::with_capacity(2);
        for (i, side) in sides.iter().enumerate() {
            let label = if i == 0 { labels.a } else { labels.b };
            let recorded = self.replay.as_ref().map(|r| r.dumps[i].get(&at).cloned());
            let mut rows = match recorded {
                Some(Some(r)) => {
                    r.map_err(|e| vec![format!("db_check {table} di {label}: {e}")])?
                }
                Some(None) => {
                    return Err(vec![format!(
                        "db_check {table} di {label}: dump tidak terekam"
                    )]);
                }
                None => self
                    .dump(i, table, wheres[i].as_deref(), check.columns())
                    .await
                    .map_err(|e| vec![format!("db_check {table} di {label}: {e}")])?,
            };
            if !check.decrypt().is_empty() {
                match self.encryption_key().await {
                    Ok(key) => decrypt_rows(&mut rows, check.decrypt(), &key, |msg| {
                        notes.push(format!("db_check {table} di {label}: {msg}"));
                    }),
                    Err(e) => notes.push(format!("db_check {table}: decrypt: {e}")),
                }
            }
            let norm = side.norm.clone();
            let mut dump = db::finish(&mut rows, &|s: &str| {
                norm.mask_str(s).unwrap_or_else(|| s.to_owned())
            });
            let mut norm = norm;
            mask_plain(&mut dump, &norm);
            apply_volatile(&mut dump, &mut norm);
            raw.push(dump);
            norms.push(norm);
        }
        let (mut da, mut db) = (raw[0].clone(), raw[1].clone());
        let mut nb = norms.pop().unwrap_or_default();
        let mut na = norms.pop().unwrap_or_default();
        normalize_pair(&mut da, &mut db, &mut na, &mut nb).map_err(|e| vec![e.to_string()])?;
        let rb = raw.pop().unwrap_or_default();
        let ra = raw.pop().unwrap_or_default();
        Ok(DbAttempt {
            raw: [ra, rb],
            norm: [da, db],
            side_norm: [na, nb],
            notes,
        })
    }

    async fn dump(
        &mut self,
        side: usize,
        table: &str,
        where_clause: Option<&str>,
        columns: Option<&[String]>,
    ) -> Result<Vec<DumpRow>, DbError> {
        if let DbSource::Fake(f) = &self.opts.db {
            let mut rows = f(side, table, where_clause)?;
            if let Some(cols) = columns {
                for r in &mut rows {
                    r.values.retain(|k, _| cols.contains(k));
                }
            }
            return Ok(rows);
        }
        let conn = self.conn(side).await?;
        let r = db::fetch_rows(conn, table, where_clause, columns).await;
        if r.is_err() {
            // Koneksi mungkin rusak; buka ulang di pemakaian berikutnya.
            self.conns[side] = None;
        }
        r
    }

    /// Koneksi autocommit ke DB sisi `side` (dibuka sekali, dibuka ulang setelah error).
    async fn conn(&mut self, side: usize) -> Result<&mut MySqlConnection, DbError> {
        let opts = if side == 0 {
            &self.cfg.a_db
        } else {
            &self.cfg.b_db
        };
        open_conn(&mut self.conns[side], opts.as_ref()).await
    }

    /// H2: IP klien tiap sisi dari `tabUser.last_ip` user skenario (ditulis login setup:
    /// `sessions.py: update_user_metadata`) menjadi masker `<CLIENT_IP>`. Oracle melihat gateway docker, Karat
    /// `127.0.0.1` (M2-D17). Gagal membaca DB diabaikan: `db_check` berikutnya melaporkannya sendiri. Tanpa user
    /// (skenario Guest/token) atau bila `last_ip` kosong, IP sisi yang dipelajari skenario sebelumnya dipakai
    /// (`client_ips`).
    async fn learn_client_ip(&mut self, sides: &mut [Side; 2], user: Option<&str>) {
        for (i, side) in sides.iter_mut().enumerate() {
            if let Some(user) = user
                && let Some(ip) = self.read_client_ip(i, user).await
            {
                self.client_ips[i] = Some(ip);
            }
            if let Some(ip) = &self.client_ips[i] {
                side.add_value_mask(ip, "<CLIENT_IP>", Bound::Ip);
            }
        }
    }

    /// K-M5-66 butir 5 (gladi G4 W8): skenario Guest `isolation: reset` yang membandingkan isi DB (mis.
    /// `write/auth/login_lockout`, `tabActivity Log.ip_address`) dulu bergantung pada skenario ber-user sebelumnya di
    /// run yang sama untuk masker `<CLIENT_IP>`; di subset tanpa skenario seperti itu IP oracle (gateway docker) dan
    /// Karat (`127.0.0.1`) tidak dimasker. Probe ini login [`IP_PROBE_USER`] di kedua sisi, membaca `last_ip`-nya
    /// ([`Self::learn_client_ip`], `frappe/auth.py:LoginManager.post_login`, kolom yang sama dengan login setup), lalu
    /// logout. Dipanggil sebelum reset skenario (residu login dipulihkan reset). Gagal login hanya dicetak: dbdiff
    /// skenario lalu melaporkan beda IP-nya sendiri, tidak disembunyikan.
    async fn probe_client_ips(&mut self, sc: &Scenario) {
        let mut probe = match self.new_sides(sc) {
            Ok(s) => s,
            Err(e) => {
                println!("  catatan: probe <CLIENT_IP> tidak dijalankan: {e}");
                return;
            }
        };
        self.touch();
        let concurrent = self.concurrent_sides();
        let errs = login_sides(&mut probe, IP_PROBE_USER, self.cfg.timeout, concurrent).await;
        if errs.is_empty() {
            self.learn_client_ip(&mut probe, Some(IP_PROBE_USER)).await;
        }
        teardown_sides(&mut probe, self.cfg.timeout, concurrent).await;
        let learned: Vec<String> = self
            .client_ips
            .iter()
            .zip([&self.cfg.a.label, &self.cfg.b.label])
            .map(|(ip, label)| format!("{label}={}", ip.as_deref().unwrap_or("?")))
            .collect();
        println!(
            "  probe <CLIENT_IP> (K-M5-66 butir 5, login {IP_PROBE_USER} sebelum reset): {}{}",
            learned.join(", "),
            if errs.is_empty() {
                String::new()
            } else {
                format!("; {}", errs.join("; "))
            }
        );
    }

    /// `tabUser.last_ip` user di DB sisi `i` (kosong/gagal = `None`).
    async fn read_client_ip(&mut self, i: usize, user: &str) -> Option<String> {
        let where_clause = format!("`name` = '{}'", user.replace('\'', "''"));
        let cols = ["last_ip".to_owned()];
        let rows = self
            .dump(i, "tabUser", Some(&where_clause), Some(&cols))
            .await
            .ok()?;
        match rows.first().and_then(|r| r.values.get("last_ip")) {
            Some(Value::String(ip)) if !ip.trim().is_empty() => Some(ip.trim().to_owned()),
            _ => None,
        }
    }

    /// Tunggu antrean job RQ oracle idle, paling lama [`Options::jobs_settle`] (dipakai sebelum dbdiff penuh, K17).
    pub async fn settle_oracle_jobs(&mut self) -> Result<(), String> {
        self.wait_oracle_jobs(Instant::now() + self.opts.jobs_settle)
            .await
    }

    /// Isolasi opt-in dbdiff penuh (K-M5-73 b, `suite::Exec::isolate`): pulihkan kedua DB, cache, dan berkas ke
    /// pristine sesudah skenario ber-`full_dbdiff.isolate`, dengan jalur yang sama dengan reset sebelum skenario
    /// `isolation: reset` (H8; pagar oracle hidup M5-D18 h, tunggu antrean job). Self-check: sisi A saja (satu DB).
    pub async fn isolate_reset(&mut self) -> Result<(), String> {
        self.reset_ready().map_err(|e| format!("reset {e}"))?;
        if self.cfg.self_check {
            return self
                .reset_side(0)
                .await
                .map(|_| ())
                .map_err(|e| format!("reset {}: {e}", self.side_label(0)));
        }
        self.reset_pair().await
    }

    /// Tunggu antrean job RQ oracle dan antrean job Karat idle (masing-masing dua pembacaan nol berturut-turut) sampai
    /// `deadline`, serentak (`tokio::join!`, W5); keduanya wajib sukses. Memo O3: bila antrean sudah terbukti idle dan
    /// belum ada interaksi dengan server sesudahnya ([`Runner::touch`]), langsung kembali.
    async fn wait_oracle_jobs(&mut self, deadline: Instant) -> Result<(), String> {
        if self.jobs_idle_valid {
            self.jobs_stats.memo_hits += 1;
            return Ok(());
        }
        let start = Instant::now();
        let karat = self.opts.karat_jobs.clone();
        let karat_wait = async move {
            let label = karat.label();
            oracle_jobs::wait_idle(|| karat.pending(), deadline)
                .await
                .map_err(|e| format!("{label}: {e}"))
        };
        let (a, b) = tokio::join!(self.wait_oracle_queue(deadline), karat_wait);
        self.jobs_stats.waits += 1;
        self.jobs_stats.seconds += start.elapsed().as_secs_f64();
        a?;
        b?;
        self.jobs_idle_valid = true;
        Ok(())
    }

    /// Tunggu antrean RQ oracle saja (lihat [`Runner::wait_oracle_jobs`]).
    async fn wait_oracle_queue(&mut self, deadline: Instant) -> Result<(), String> {
        match &self.opts.jobs {
            JobsProbe::Off => Ok(()),
            JobsProbe::Fake(f) => {
                let f = f.clone();
                oracle_jobs::wait_idle(|| std::future::ready(f()), deadline).await
            }
            JobsProbe::Docker => {
                let Some(project) = self.opts.oracle_compose.clone() else {
                    return Ok(());
                };
                oracle_jobs::wait_idle(|| oracle_jobs::pending_jobs(&project), deadline).await
            }
            JobsProbe::Redis(addr) => {
                let addr = addr.clone();
                oracle_jobs::wait_idle(|| oracle_jobs::pending_jobs_tcp(&addr), deadline).await
            }
            JobsProbe::Persistent => {
                let Some(project) = self.opts.oracle_compose.clone() else {
                    return Ok(());
                };
                let probe = self
                    .queue_probe
                    .get_or_insert_with(|| oracle_jobs::QueueProbe::docker(&project));
                oracle_jobs::wait_idle_on(probe, deadline).await
            }
        }
    }

    /// `encryption_key` untuk `decrypt` (dicari sekali per run): opsi/`DIFFTEST_ENCRYPTION_KEY`, lalu config site
    /// Karat (`DIFFTEST_KARAT_SITES`, bawaan `var/sites-difftest`; host `DIFFTEST_KARAT_HOST`, bawaan
    /// `karat.localhost`), lalu `site_config.json` oracle lewat `docker compose exec backend cat` (hanya baca). Kedua
    /// sisi memakai kunci yang sama (`scripts/karat-env.sh` menyalin kunci oracle, M2-D19).
    async fn encryption_key(&mut self) -> Result<String, String> {
        if let Some(k) = &self.key {
            return k.clone();
        }
        let found = self.find_encryption_key().await;
        self.key = Some(found.clone());
        found
    }

    async fn find_encryption_key(&self) -> Result<String, String> {
        if let Some(k) = &self.opts.encryption_key {
            return Ok(k.clone());
        }
        let env = |k: &str, d: &str| {
            std::env::var(k)
                .ok()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| d.to_owned())
        };
        let sites = PathBuf::from(env("DIFFTEST_KARAT_SITES", "var/sites-difftest"));
        let host = env("DIFFTEST_KARAT_HOST", "karat.localhost");
        if let Ok(Some(k)) = db::encryption_key_from_site(&sites, &host) {
            return Ok(k);
        }
        let Some(project) = &self.opts.oracle_compose else {
            return Err(format!(
                "encryption_key tidak ada (DIFFTEST_ENCRYPTION_KEY, {}/{host}/site_config.json)",
                sites.display()
            ));
        };
        let path = format!(
            "/home/frappe/frappe-bench/sites/{}/site_config.json",
            self.cfg.a.host
        );
        let out = oracle_jobs::read_backend_file(project, &path).await?;
        serde_json::from_str::<Value>(&out)
            .ok()
            .and_then(|v| {
                v.get("encryption_key")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .filter(|k| !k.is_empty())
            .ok_or_else(|| format!("encryption_key tidak ada di {path} oracle"))
    }
}

/// Hasil satu percobaan dump `db_check`.
struct DbAttempt {
    /// Dump termasker per sisi sebelum token (untuk cek pergeseran timestamp).
    raw: [Value; 2],
    /// Dump ternormalisasi.
    norm: [Value; 2],
    /// State normalisasi sisi setelah percobaan ini.
    side_norm: [SideNorm; 2],
    /// Masalah yang membuat langkah gagal walau isi sama (dekripsi gagal).
    notes: Vec<String>,
}

/// H7: ganti token Fernet di kolom `cols` dengan plaintext (`utils/password.py: decrypt`). Token yang gagal
/// didekripsi dibiarkan dan dilaporkan lewat `note` (langkah gagal, bukan panik); `NULL` dilewati.
fn decrypt_rows(rows: &mut [DumpRow], cols: &[String], key: &str, mut note: impl FnMut(String)) {
    for (i, r) in rows.iter_mut().enumerate() {
        for col in cols {
            match r.values.get_mut(col) {
                None => note(format!("decrypt `{col}`: kolom tidak ada di dump")),
                Some(Value::String(s)) => match karat_auth::crypto::fernet_decrypt(s, key) {
                    Ok(plain) => *s = plain,
                    Err(e) => note(format!("decrypt `{col}` baris {i}: {e}")),
                },
                Some(_) => {}
            }
        }
    }
}

/// Koneksi autocommit di `slot` ke DB `opts` (dibuka sekali, dibuka ulang setelah error; [`Runner::conn`]).
async fn open_conn<'c>(
    slot: &'c mut Option<MySqlConnection>,
    opts: Option<&MySqlConnectOptions>,
) -> Result<&'c mut MySqlConnection, DbError> {
    let Some(opts) = opts else {
        return Err(DbError::SiteConfig {
            path: "-".into(),
            msg: "database sisi ini tidak dikonfigurasi (--oracle-db / --karat-db / --karat-sites)"
                .into(),
        });
    };
    if slot.is_none() {
        *slot = Some(db::connect(opts).await?);
    }
    slot.as_mut()
        .ok_or_else(|| DbError::NoTable("(koneksi)".to_owned()))
}

/// Koneksi admin reset di `slot` (dibuka sekali; dibuang [`reset_exec`] bila reset DB gagal).
async fn open_admin<'c>(
    slot: &'c mut Option<MySqlConnection>,
    opts: &MySqlConnectOptions,
) -> Result<&'c mut MySqlConnection, String> {
    if slot.is_none() {
        *slot = Some(db::connect(opts).await.map_err(|e| e.to_string())?);
    }
    slot.as_mut()
        .ok_or_else(|| "koneksi admin tidak ada".to_owned())
}

/// Pemulihan satu sisi (H8) sesudah antrean job idle: tabel dari DB pristine lewat koneksi admin `slot`
/// (`dbdiff::reset_db`, koneksi dibuang bila gagal), cache sisi, lalu berkas site (H3, `fsrestore::reset_files`). Dipakai
/// jalur berurutan ([`Runner::reset_side_inner`]) dan O4 ([`Runner::reset_pair_concurrent`]).
async fn reset_exec(
    admin: &ResetDb,
    slot: &mut Option<MySqlConnection>,
    pristine: Option<&dbdiff::Pristine>,
    side: &ResetSide,
    i: usize,
) -> Result<String, String> {
    let summary = match admin {
        ResetDb::Fake(f) => {
            f(i)?;
            format!("{}: tiruan", side.db)
        }
        ResetDb::Mysql(opts) => {
            let Some(p) = pristine else {
                return Err("DB pristine tidak terbaca".to_owned());
            };
            let conn = open_admin(slot, opts).await?;
            match dbdiff::reset_db(conn, &side.db, p).await {
                Ok(st) => format!(
                    "{}: {} tabel, {} sequence",
                    side.db,
                    st.tables.len(),
                    st.sequences.len()
                ),
                Err(e) => {
                    *slot = None;
                    return Err(e.to_string());
                }
            }
        }
    };
    match &side.flush {
        CacheFlush::OracleCompose(project) => oracle_jobs::flush_oracle_cache(project).await?,
        CacheFlush::OeRedis(addr) => {
            oracle_jobs::flush_oe_cache(addr).await?;
        }
        CacheFlush::KaratRedis { addr, db } => {
            dbdiff::flush_karat_redis(addr, db).await?;
        }
        CacheFlush::Fake(f) => f(i)?,
    }
    // H3: berkas site ikut kembali ke isi snapshot (M4-D1, `fsrestore::reset_files` milik S2).
    Ok(match &side.files {
        Some(files) => format!("{summary}; {}", reset_files(files).await?),
        None => summary,
    })
}

/// O4: `Snapshot::finish` satu sisi lewat koneksi `slot` (dibuang bila gagal), atau galat snapshot/tunggu sisi itu.
async fn finish_plain(
    slot: &mut Option<MySqlConnection>,
    opts: Option<&MySqlConnectOptions>,
    snap: Result<Snapshot, String>,
) -> Result<Delta, String> {
    let snap = snap?;
    let conn = open_conn(slot, opts).await.map_err(|e| e.to_string())?;
    let r = snap.finish(conn).await.map_err(|e| e.to_string());
    if r.is_err() {
        *slot = None;
    }
    r
}

/// User probe `<CLIENT_IP>` ([`Runner::probe_client_ips`]): login-nya menulis `tabUser.last_ip` di kedua sisi.
const IP_PROBE_USER: &str = "Administrator";

/// Probe `<CLIENT_IP>` perlu? Hanya skenario Guest (tanpa login setup yang mengajarkan IP) yang membandingkan isi DB
/// (dbdiff atau `db_check`), ber-`isolation: reset` (residu login probe dipulihkan reset sebelum langkah pertama), dan
/// bila IP salah satu sisi belum dipelajari skenario sebelumnya (K-M5-66 butir 5).
fn ip_probe_needed(
    guest: bool,
    reset: bool,
    db_compare: bool,
    known: &[Option<String>; 2],
) -> bool {
    guest && reset && db_compare && known.iter().any(Option::is_none)
}

/// Login setup kedua sisi (O4: serentak; berurutan bila `concurrent` salah). Galat per sisi berurutan A lalu B, format
/// `login <user> di <label>: <pesan>`; kedua sisi selalu dicoba.
async fn login_sides(
    sides: &mut [Side; 2],
    user: &str,
    timeout: Duration,
    concurrent: bool,
) -> Vec<String> {
    let results = if concurrent {
        let [a, b] = sides_mut(sides);
        let (ra, rb) = tokio::join!(login(a, user, timeout), login(b, user, timeout));
        [ra, rb]
    } else {
        let [a, b] = sides_mut(sides);
        let ra = login(a, user, timeout).await;
        let rb = login(b, user, timeout).await;
        [ra, rb]
    };
    results
        .into_iter()
        .zip(sides.iter())
        .filter_map(|(r, side)| {
            r.err()
                .map(|e| format!("login {user} di {}: {e}", side.target.label))
        })
        .collect()
}

/// Logout teardown kedua sisi ([`teardown_logout`]; O4: serentak).
async fn teardown_sides(sides: &mut [Side; 2], timeout: Duration, concurrent: bool) {
    let [a, b] = sides_mut(sides);
    if concurrent {
        tokio::join!(teardown_logout(a, timeout), teardown_logout(b, timeout));
    } else {
        teardown_logout(a, timeout).await;
        teardown_logout(b, timeout).await;
    }
}

fn sides_mut(sides: &mut [Side; 2]) -> [&mut Side; 2] {
    let [a, b] = sides;
    [a, b]
}

/// `Step::tolerance` (M5-D18 h): daun angka di `path` dokumen sisi B yang jenisnya sama dengan sisi A (keduanya angka
/// JSON, atau keduanya string angka desimal biasa) dan selisihnya `<= tol` disamakan dengan nilai sisi A, jadi
/// perbandingan `expect_same` sesudahnya lulus; selisih di atas toleransi, jenis berbeda, bentuk berbeda (panjang array,
/// objek), atau bukan angka dibiarkan dan dilaporkan diff biasa. Contoh: `headers.retry-after` `["3600"]` vs `["3599"]`
/// dengan toleransi 5 sama, `["3600"]` vs `["60"]` berbeda (`frappe/rate_limiter.py: rate_limit`: `Retry-After` =
/// `max(ttl, 1)` kunci `rl:*`, turun sedetik per detik).
fn align_within_tolerance(a: &Value, b: &mut Value, path: &ExpectPath, tol: u64) {
    let Some(va) = path.extract(a) else {
        return;
    };
    if let Some(vb) = path.get_all_mut(b).into_iter().next() {
        align_leaf(&va, vb, tol as f64);
    }
}

fn align_leaf(a: &Value, b: &mut Value, tol: f64) {
    match (a, &mut *b) {
        (Value::Array(xs), Value::Array(ys)) if xs.len() == ys.len() => {
            for (x, y) in xs.iter().zip(ys.iter_mut()) {
                align_leaf(x, y, tol);
            }
        }
        (Value::Number(x), Value::Number(y)) => {
            if let (Some(x), Some(y)) = (x.as_f64(), y.as_f64())
                && (x - y).abs() <= tol
            {
                *b = a.clone();
            }
        }
        (Value::String(x), Value::String(y)) => {
            if let (Some(x), Some(y)) = (plain_decimal(x), plain_decimal(y))
                && (x - y).abs() <= tol
            {
                *b = a.clone();
            }
        }
        _ => {}
    }
}

/// Angka desimal biasa (`-?\d+(\.\d+)?`, tanpa spasi, eksponen, `inf`, atau `NaN`), mis. nilai header `Retry-After`.
fn plain_decimal(s: &str) -> Option<f64> {
    let digits = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = match digits.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (digits, None),
    };
    let all_digits = |t: &str| !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit());
    if !all_digits(int) || frac.is_some_and(|f| !all_digits(f)) {
        return None;
    }
    s.parse().ok()
}

/// Header langkah (skenario lalu langkah; nama tidak peka huruf).
fn merged_headers(
    sc: &Scenario,
    step: &Step,
    vars: &Vars,
) -> Result<IndexMap<String, (String, String)>, String> {
    let mut out: IndexMap<String, (String, String)> = IndexMap::new();
    for (k, v) in sc.headers.iter().chain(&step.request.headers) {
        let v = render_str(v, vars).map_err(|e| e.to_string())?;
        out.insert(k.to_ascii_lowercase(), (k.clone(), v));
    }
    Ok(out)
}

fn build_request(sc: &Scenario, step: &Step, side: &Side) -> Result<HttpRequest, String> {
    let r = &step.request;
    let vars = &side.vars;
    let mut target = render_str(&r.path, vars).map_err(|e| e.to_string())?;
    if let Some(q) = &r.query {
        let q = render_value(q, vars).map_err(|e| e.to_string())?;
        if let Value::Object(m) = q {
            let qs = query_string(&m);
            if !qs.is_empty() {
                target.push(if target.contains('?') { '&' } else { '?' });
                target.push_str(&qs);
            }
        }
    }
    let mut headers = merged_headers(sc, step, vars)?;
    let (body, default_ct) = if let Some(j) = &r.json {
        let v = render_value(j, vars).map_err(|e| e.to_string())?;
        (v.to_string().into_bytes(), Some("application/json"))
    } else if let Some(f) = &r.form {
        let v = render_value(f, vars).map_err(|e| e.to_string())?;
        let body = v.as_object().map(form_body).unwrap_or_default();
        (
            body.into_bytes(),
            Some("application/x-www-form-urlencoded; charset=UTF-8"),
        )
    } else if let Some(b) = &r.body {
        (
            render_str(b, vars).map_err(|e| e.to_string())?.into_bytes(),
            None,
        )
    } else if let Some(m) = &r.multipart {
        // H1: boundary deterministik, jadi `Content-Type` ikut ditentukan body.
        let enc = crate::multipart::build(m, vars).map_err(|e| e.to_string())?;
        if !headers.contains_key("content-type") {
            headers.insert(
                "content-type".into(),
                ("Content-Type".into(), enc.content_type),
            );
        }
        (enc.body, None)
    } else {
        (Vec::new(), None)
    };
    if let Some(ct) = default_ct
        && !headers.contains_key("content-type")
    {
        headers.insert(
            "content-type".into(),
            ("Content-Type".into(), ct.to_owned()),
        );
    }
    if !headers.contains_key("cookie")
        && let Some(c) = side.jar.header()
    {
        headers.insert("cookie".into(), ("Cookie".into(), c));
    }
    Ok(HttpRequest {
        method: r.method.clone(),
        target: request_target(&target),
        headers: headers.into_values().collect(),
        body,
    })
}

/// Hasil satu langkah di satu sisi: respons HTTP dan, untuk langkah `realtime`, event socket.
#[derive(Debug, Clone)]
struct Exchange {
    resp: HttpResponse,
    events: Option<Vec<Value>>,
}

/// Kirim request langkah. Langkah ber-`realtime` (H4) lewat [`run_realtime`]: socket sisi ini dibuka sebagai
/// `realtime.as` (tanpa `as` atau sama dengan user skenario: sesi skenario; `Guest`: tanpa cookie; user lain: login
/// dengan jar terpisah lalu logout), dan `req` menjadi pemicunya.
async fn exchange(
    sc: &Scenario,
    step: &Step,
    side: &Side,
    req: HttpRequest,
    timeout: Duration,
) -> Result<Exchange, String> {
    let Some(rt) = &step.realtime else {
        let resp = send(&side.target, &req, timeout)
            .await
            .map_err(|e| e.to_string())?;
        return Ok(Exchange { resp, events: None });
    };
    let rt = render_realtime(rt, &side.vars)?;
    let mut socket_side = None;
    let socket_cookie = match rt.as_user.as_deref().filter(|u| !u.is_empty()) {
        None => side.jar.header(),
        Some(u) if u == sc.user() => side.jar.header(),
        Some("Guest") => None,
        Some(u) => {
            let mut s = side.fresh_session();
            login(&mut s, u, timeout)
                .await
                .map_err(|e| format!("login socket {u}: {e}"))?;
            let c = s.jar.header();
            socket_side = Some(s);
            c
        }
    };
    let ctx = SideCtx {
        target: side.target.clone(),
        socket_cookie,
        trigger: req,
        timeout,
    };
    let out = run_realtime(&rt, &ctx).await;
    if let Some(mut s) = socket_side {
        teardown_logout(&mut s, timeout).await;
    }
    let out = out?;
    Ok(Exchange {
        resp: out.response,
        events: Some(out.events),
    })
}

/// `RealtimeStep` dengan `${...}` di-render memakai variabel sisi.
fn render_realtime(rt: &RealtimeStep, vars: &Vars) -> Result<RealtimeStep, String> {
    let str_ = |s: &str| render_str(s, vars).map_err(|e| format!("realtime: {e}"));
    let mut subscribe = Vec::with_capacity(rt.subscribe.len());
    for emit in &rt.subscribe {
        let mut args = Vec::with_capacity(emit.len());
        for a in emit {
            args.push(render_value(a, vars).map_err(|e| format!("realtime.subscribe: {e}"))?);
        }
        subscribe.push(args);
    }
    Ok(RealtimeStep {
        as_user: rt.as_user.as_deref().map(str_).transpose()?,
        subscribe,
        expect_events: rt.expect_events.clone(),
        matches: rt
            .matches
            .iter()
            .map(|m| str_(m))
            .collect::<Result<_, _>>()?,
        within_ms: rt.within_ms,
        require: rt.require.clone(),
        expect_none: rt.expect_none,
        forbid: rt.forbid.clone(),
    })
}

#[derive(Debug, thiserror::Error)]
enum CaptureError {
    #[error("{0}")]
    Path(#[from] crate::path::PathError),
    #[error("path `{0}` tidak ada")]
    Missing(String),
    #[error("regex: {0}")]
    Regex(#[from] regex::Error),
    #[error("regex `{0}` tidak cocok")]
    NoMatch(String),
}

fn capture(doc: &Value, cap: &Capture) -> Result<Value, CaptureError> {
    let path = ExpectPath::parse(cap.path())?;
    let v = path
        .extract(doc)
        .ok_or_else(|| CaptureError::Missing(cap.path().to_owned()))?;
    let Some(re) = cap.regex() else {
        return Ok(v);
    };
    let text = match &v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let re = regex::Regex::new(re)?;
    let c = re
        .captures(&text)
        .ok_or_else(|| CaptureError::NoMatch(re.as_str().to_owned()))?;
    let m = c.get(1).or_else(|| c.get(0));
    Ok(Value::String(
        m.map(|m| m.as_str().to_owned()).unwrap_or_default(),
    ))
}

/// Login setup (tidak dibandingkan). Dicoba ulang bila 5xx atau gagal koneksi (gaps J1). Respons sukses dikembalikan
/// (direkam self-check berurutan).
async fn login(side: &mut Side, user: &str, timeout: Duration) -> Result<HttpResponse, String> {
    let pwd = default_password(user).ok_or_else(|| format!("password `{user}` tidak diketahui"))?;
    let req = HttpRequest {
        method: "POST".into(),
        target: "/api/method/login".into(),
        headers: vec![
            ("Accept".into(), "application/json".into()),
            ("Content-Type".into(), "application/json".into()),
        ],
        body: json!({"usr": user, "pwd": pwd}).to_string().into_bytes(),
    };
    let mut last = String::new();
    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        match send(&side.target, &req, timeout).await {
            Ok(resp) if resp.status == 200 => {
                side.absorb_cookies(&resp);
                return Ok(resp);
            }
            // 501 (D-4, belum didukung) tidak akan berubah bila diulang.
            Ok(resp) if matches!(resp.status, 500 | 502..=504) => {
                last = format!("status {}", resp.status);
            }
            Ok(resp) => {
                let body: String = String::from_utf8_lossy(&resp.body)
                    .chars()
                    .take(200)
                    .collect();
                return Err(format!("status {}: {body}", resp.status));
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

/// Token CSRF di halaman Desk (`frappe/www/desk.html`: `frappe.csrf_token = "{{ csrf_token }}";`), atau None.
fn csrf_in_body(body: &[u8]) -> Option<String> {
    const MARK: &[u8] = b"csrf_token = \"";
    let start = body.windows(MARK.len()).position(|w| w == MARK)? + MARK.len();
    let len = body[start..].iter().position(|b| *b == b'"')?;
    let token = std::str::from_utf8(&body[start..start + len]).ok()?;
    (!token.is_empty() && token.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then(|| token.to_owned())
}

/// Logout di akhir skenario supaya sesi tidak menumpuk. Hasilnya diabaikan.
///
/// Semua sesi yang pernah diterima sisi ini ([`Side::sessions`]) di-logout satu per satu, termasuk sesi dari langkah
/// login skenario Guest dan sesi lama yang `sid`-nya sudah diganti login berikutnya (review G3 E-1: `frappe/auth.py:
/// LoginManager.post_login` -> `frappe/sessions.py:Session.start`/`insert_session_record` membuat baris `tabSessions`
/// baru di setiap login, dan baris lama bertahan sampai `frappe/handler.py:logout` atau kedaluwarsa). Sesi jar
/// sekarang dikirim dengan seluruh jar dan token CSRF jar; sesi lain hanya dengan `sid=<sid>`. Sesi yang sudah mati
/// (di-logout langkah skenario) dijawab sebagai Guest tanpa menulis apa pun. Sisi tanpa sesi tidak mengirim request.
///
/// `frappe/handler.py:logout` hanya POST, dan `frappe/auth.py:HTTPRequest.validate_csrf_token` menolaknya
/// (`CSRFTokenError`) bila sesi sudah punya `csrf_token` (`frappe/sessions.py:get_csrf_token`, dibuat saat `/desk`
/// dibuka) tetapi header `X-Frappe-CSRF-Token` tidak cocok. Dulu teardown tanpa token meninggalkan sesi di
/// `tabSessions` oracle hidup untuk setiap skenario yang membuka `/desk` (G2-fix). Token yang terlihat di respons
/// skenario dikirim; bila logout tetap ditolak `CSRFTokenError` (400), token diambil dari `/desk` lalu dicoba sekali
/// lagi.
async fn teardown_logout(side: &mut Side, timeout: Duration) {
    let mut sessions = std::mem::take(&mut side.sessions);
    let current = side
        .jar
        .get("sid")
        .filter(|s| *s != "Guest")
        .map(str::to_owned);
    if let Some(sid) = &current
        && !sessions.iter().any(|s| &s.sid == sid)
    {
        sessions.push(SeenSession {
            sid: sid.clone(),
            csrf: None,
        });
    }
    for seen in sessions {
        let (cookie, csrf) = if current.as_deref() == Some(seen.sid.as_str()) {
            (
                side.jar
                    .header()
                    .unwrap_or_else(|| format!("sid={}", seen.sid)),
                side.csrf.clone().or(seen.csrf),
            )
        } else {
            (format!("sid={}", seen.sid), seen.csrf)
        };
        logout_session(&side.target, &cookie, csrf.as_deref(), timeout).await;
    }
}

/// Satu logout [`teardown_logout`]: POST `logout` dengan `cookie` dan token `csrf`; bila 400 (`CSRFTokenError`), token
/// diambil dari `/desk` sesi itu lalu dicoba sekali lagi.
async fn logout_session(target: &Target, cookie: &str, csrf: Option<&str>, timeout: Duration) {
    let logout = |csrf: Option<&str>| {
        let mut headers = vec![
            ("Accept".to_owned(), "application/json".to_owned()),
            ("Cookie".to_owned(), cookie.to_owned()),
        ];
        if let Some(t) = csrf {
            headers.push(("X-Frappe-CSRF-Token".to_owned(), t.to_owned()));
        }
        HttpRequest {
            method: "POST".into(),
            target: "/api/method/logout".into(),
            headers,
            body: Vec::new(),
        }
    };
    let first = send(target, &logout(csrf), timeout).await;
    // Hanya `CSRFTokenError` (400) yang dicoba ulang: `/desk` membuat token sesi bila belum ada (dan untuk
    // `user_nosettings` menulis Notification Settings), jadi tidak dibuka untuk kegagalan lain.
    if !first.as_ref().is_ok_and(|r| r.status == 400) {
        return;
    }
    let desk = HttpRequest {
        method: "GET".into(),
        target: "/desk".into(),
        headers: vec![
            ("Accept".into(), "text/html".into()),
            ("Cookie".into(), cookie.to_owned()),
        ],
        body: Vec::new(),
    };
    let token = match send(target, &desk, timeout).await {
        Ok(r) => csrf_in_body(&r.body),
        Err(_) => None,
    };
    if let Some(t) = token.filter(|t| csrf != Some(t.as_str())) {
        let _ = send(target, &logout(Some(&t)), timeout).await;
    }
}

fn dump_step(
    dir: &std::path::Path,
    l: &Loaded,
    index: usize,
    labels: &[String; 2],
    a: &Value,
    b: &Value,
) {
    let sdir = dir.join(l.scenario.name.replace('/', "__"));
    if let Err(e) = std::fs::create_dir_all(&sdir) {
        eprintln!("peringatan: tidak bisa membuat {}: {e}", sdir.display());
        return;
    }
    for (label, v) in labels.iter().zip([a, b]) {
        let label = label.replace(['/', '#'], "_");
        let file = sdir.join(format!("{:02}-{label}.json", index + 1));
        let text = serde_json::to_string_pretty(v).unwrap_or_default();
        if let Err(e) = std::fs::write(&file, text) {
            eprintln!("peringatan: tidak bisa menulis {}: {e}", file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

    fn scenario(yaml: &str) -> Scenario {
        serde_yaml_ng::from_str(yaml).unwrap()
    }

    /// K-M5-66 butir 5: probe `<CLIENT_IP>` hanya untuk skenario Guest ber-reset yang membandingkan isi DB dan bila IP
    /// salah satu sisi belum dipelajari (dulu: tidak ada probe, sehingga subset W8 `write/auth/login_lockout` gagal di
    /// `tabActivity Log.ip_address` 10.0.2.1 vs 127.0.0.1 bila tidak ada skenario ber-user sebelumnya).
    #[test]
    fn probe_client_ip_hanya_guest_reset_tanpa_ip() {
        let none: [Option<String>; 2] = [None, None];
        let half = [Some("10.0.2.1".to_owned()), None];
        let both = [Some("10.0.2.1".to_owned()), Some("127.0.0.1".to_owned())];
        assert!(ip_probe_needed(true, true, true, &none));
        assert!(ip_probe_needed(true, true, true, &half));
        assert!(
            !ip_probe_needed(true, true, true, &both),
            "IP sudah dipelajari"
        );
        assert!(
            !ip_probe_needed(false, true, true, &none),
            "user non-Guest dipelajari login setup"
        );
        assert!(
            !ip_probe_needed(true, false, true, &none),
            "tanpa reset residu login probe tertinggal"
        );
        assert!(
            !ip_probe_needed(true, true, false, &none),
            "tanpa dbdiff/db_check IP tidak dibandingkan"
        );
    }

    #[test]
    fn request_is_built_like_desk() {
        let sc = scenario(
            r#"
name: desk/x
as: Administrator
headers: { Accept: application/json, X-Requested-With: XMLHttpRequest }
steps:
  - name: a
    request:
      method: QUERY
      path: /api/method/frappe.desk.reportview.get
      headers: { Origin: "${origin}", accept: "application/json, text/javascript" }
      form: { doctype: KT Simple, fields: ["`tabKT Simple`.`name`"], start: 0 }
    expect_same: [status]
  - name: b
    request:
      method: GET
      path: /api/method/frappe.desk.form.load.getdoc
      query: { doctype: KT Simple, name: "${docname}", _: "1" }
    expect_same: [status]
"#,
        );
        let t = Target::new("oracle", "http://127.0.0.1:8020", "oracle.localhost").unwrap();
        let setup = SideSetup {
            run_id: "r1",
            uniq: "r1001",
            uniq_masks: &[],
            db_name: None,
            volatile: None,
        };
        let mut side = Side::new(&t, &sc, &setup).unwrap();
        side.jar.apply("sid=abc; Path=/");
        let req = build_request(&sc, &sc.steps[0], &side).unwrap();
        assert_eq!(req.method, "QUERY");
        assert_eq!(
            String::from_utf8(req.body).unwrap(),
            "doctype=KT+Simple&fields=%5B%22%60tabKT+Simple%60.%60name%60%22%5D&start=0"
        );
        let h: Vec<(String, String)> = req.headers;
        assert_eq!(
            h[0],
            ("accept".into(), "application/json, text/javascript".into())
        );
        assert!(h.contains(&("Origin".into(), "http://oracle.localhost:8020".into())));
        assert!(h.contains(&(
            "Content-Type".into(),
            "application/x-www-form-urlencoded; charset=UTF-8".into()
        )));
        assert!(h.contains(&("Cookie".into(), "sid=abc".into())));

        assert!(build_request(&sc, &sc.steps[1], &side).is_err());
        side.vars.insert("docname".into(), json!("d6135g609s"));
        let req = build_request(&sc, &sc.steps[1], &side).unwrap();
        assert_eq!(
            req.target,
            "/api/method/frappe.desk.form.load.getdoc?doctype=KT%20Simple&name=d6135g609s&_=1"
        );
    }

    #[test]
    fn capture_with_regex_and_missing_path() {
        let doc = json!({"raw": "<script>frappe.csrf_token = \"abc123\";</script>", "body": {"docs": [{"name": "x"}]}});
        let cap: Capture = serde_yaml_ng::from_str(
            r#"{ path: raw, regex: 'csrf_token = "([^"]+)"', secret: CSRF }"#,
        )
        .unwrap();
        assert_eq!(capture(&doc, &cap).unwrap(), json!("abc123"));
        let cap = Capture::Path("body.docs[0].name".into());
        assert_eq!(capture(&doc, &cap).unwrap(), json!("x"));
        let cap = Capture::Path("body.docs[1].name".into());
        assert!(matches!(capture(&doc, &cap), Err(CaptureError::Missing(_))));
    }

    /// Respons tiruan: `(status, header, body)` per `(method, target)`.
    type Respond =
        std::sync::Arc<dyn Fn(&str, &str) -> (u16, Vec<(String, String)>, String) + Send + Sync>;

    fn request_complete(buf: &[u8]) -> bool {
        let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
            return false;
        };
        let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
        let len = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length:"))
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(0);
        buf.len() >= end + 4 + len
    }

    /// Server HTTP/1.1 tiruan di port acak (hanya fitur tokio `net`). Mengembalikan URL-nya.
    async fn fake_server(respond: Respond) -> String {
        fake_server_head(Arc::new(move |m: &str, t: &str, _: &str| respond(m, t))).await
    }

    /// Respons tiruan yang juga melihat kepala request mentah (baris request dan header).
    type RespondHead = std::sync::Arc<
        dyn Fn(&str, &str, &str) -> (u16, Vec<(String, String)>, String) + Send + Sync,
    >;

    /// Seperti [`fake_server`], dengan kepala request diteruskan ke `respond`.
    async fn fake_server_head(respond: RespondHead) -> String {
        use std::io::ErrorKind::WouldBlock;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((sock, _)) = listener.accept().await {
                let respond = respond.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 4096];
                    while !request_complete(&buf) && sock.readable().await.is_ok() {
                        match sock.try_read(&mut tmp) {
                            Ok(0) => break,
                            Ok(n) => buf.extend_from_slice(&tmp[..n]),
                            Err(e) if e.kind() == WouldBlock => {}
                            Err(_) => break,
                        }
                    }
                    let head = String::from_utf8_lossy(&buf).into_owned();
                    let mut parts = head.split(' ');
                    let method = parts.next().unwrap_or_default().to_owned();
                    let target = parts.next().unwrap_or_default().to_owned();
                    let (status, headers, body) = respond(&method, &target, &head);
                    let mut out = format!("HTTP/1.1 {status} X\r\n");
                    for (k, v) in headers {
                        out.push_str(&format!("{k}: {v}\r\n"));
                    }
                    out.push_str(&format!(
                        "Content-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    ));
                    if method != "HEAD" {
                        out.push_str(&body);
                    }
                    let mut data = out.as_bytes();
                    while !data.is_empty() && sock.writable().await.is_ok() {
                        match sock.try_write(data) {
                            Ok(n) => data = &data[n..],
                            Err(e) if e.kind() == WouldBlock => {}
                            Err(_) => break,
                        }
                    }
                });
            }
        });
        format!("http://{addr}")
    }

    fn json_resp(
        status: u16,
        body: &str,
        extra: &[(&str, &str)],
    ) -> (u16, Vec<(String, String)>, String) {
        let mut h = vec![("Content-Type".to_owned(), "application/json".to_owned())];
        h.extend(
            extra
                .iter()
                .map(|(a, b)| ((*a).to_owned(), (*b).to_owned())),
        );
        (status, h, body.to_owned())
    }

    async fn run_pair(a: Respond, b: Respond, yaml: &str, self_check: bool) -> ScenarioReport {
        let (ua, ub) = (fake_server(a).await, fake_server(b).await);
        let cfg = Config {
            a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
            b: Target::new("karat", &ub, "karat.localhost").unwrap(),
            a_db: None,
            b_db: None,
            dump_dir: None,
            run_id: "1".into(),
            timeout: Duration::from_secs(10),
            self_check,
        };
        let l = Loaded {
            path: PathBuf::from("scenarios/read/x.yaml"),
            rel: "read/x".into(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: false,
        };
        Runner::new(cfg).run(&l).await
    }

    /// Kunci Fernet uji `karat-auth` (`crypto.rs`) dan dua token berbeda untuk plaintext yang sama
    /// (`cryptography` 50.0.2 container oracle: `Fernet._encrypt_from_parts(b"research-secret", t, iv)`).
    const FKEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
    const TOKEN_A: &str = "gAAAAABlU_EAAAAAAAAAAAAAAAAAAAAAAE-VLv1LmmtoHIRfNyl-r0pd4BTUDge3N2cswX8ewqgIY9b0Ah0KnXkZwNY3R7WskQ==";
    const TOKEN_B: &str = "gAAAAABpNoJgEBESExQVFhcYGRobHB0eHyQ28qAnDAXixikeBKfuHuR3YgjUFN_NL5rnzO7caG2k9gLsRrlpquSJvm_8LEJhRA==";

    fn test_opts(db: Option<FakeDb>, jobs: Option<FakeJobs>) -> Options {
        Options {
            uniq_base: uniq_base("1765180000", 42),
            db: db.map_or(DbSource::Mysql, DbSource::Fake),
            jobs: jobs.map_or(JobsProbe::Off, JobsProbe::Fake),
            oracle_compose: None,
            encryption_key: Some(FKEY.into()),
            volatile_always: false,
            settle_poll: Duration::from_millis(20),
            // Uji lama tanpa MariaDB; uji dbdiff memakai `fake_delta`.
            db_diff: DbDiffPolicy::Off,
            dbdiff_cfg: Arc::new(dbdiff::Config::default()),
            fake_delta: None,
            reset: None,
            jobs_settle: Duration::from_millis(200),
            reset_jobs_settle: Duration::from_millis(200),
            fs: [None, None],
            karat_log: None,
            counter_refuse: Default::default(),
            schema: Arc::new(NoSchemaDiff),
            // Tanpa token jendela: pagar oracle hidup M5-D18 h aktif di semua uji.
            inside_window: || false,
            karat_jobs: Arc::new(crate::jobs_karat::NoKaratJobs),
            // O4 bawaan (oracle vs Karat serentak); uji yang menguji jalur berurutan memasang `true`.
            serial_sides: false,
            redis: [None, None],
        }
    }

    /// Satu baris dump palsu (kunci H1 dari `creation`/`idx` bila ada).
    fn drow(pairs: &[(&str, Option<&str>)]) -> DumpRow {
        let mut values = serde_json::Map::new();
        let mut key = db::OrderKey::default();
        for (k, v) in pairs {
            values.insert((*k).to_owned(), v.map_or(Value::Null, |s| json!(s)));
            match *k {
                "creation" => key.creation = v.map(str::to_owned),
                "idx" => key.idx = v.and_then(|s| s.parse().ok()),
                _ => {}
            }
        }
        DumpRow { key, values }
    }

    /// Seperti [`run_pair`], dengan opsi runner, DB bernama (masker `<DB>`), dan path skenario `rel`.
    async fn run_with(
        a: Respond,
        b: Respond,
        rel: &str,
        yaml: &str,
        self_check: bool,
        opts: Options,
    ) -> (Runner, ScenarioReport) {
        let (ua, ub) = (fake_server(a).await, fake_server(b).await);
        let cfg = Config {
            a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
            b: Target::new("karat", &ub, "karat.localhost").unwrap(),
            a_db: Some(MySqlConnectOptions::new().database("_3e181f3821d6dfc2")),
            b_db: Some(MySqlConnectOptions::new().database(if self_check {
                "_3e181f3821d6dfc2"
            } else {
                "karat_m3s03"
            })),
            dump_dir: None,
            run_id: "1765180000".into(),
            timeout: Duration::from_secs(10),
            self_check,
        };
        let l = Loaded {
            path: PathBuf::from(format!("scenarios/{rel}.yaml")),
            rel: rel.into(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: false,
        };
        let mut r = Runner::with_options(cfg, opts);
        let rep = r.run(&l).await;
        (r, rep)
    }

    fn statuses(r: &ScenarioReport) -> Vec<StepStatus> {
        r.steps.iter().map(|s| s.status).collect()
    }

    const ONE_CHECK: &str = r#"
name: write/harness/x
milestone: M3
steps:
  - name: hapus
    request: { method: DELETE, path: /api/resource/KT Simple/x }
    expect_same: [status]
    db_check:
      - { table: tabVersion, where: "docname = 'x'", settle: 2000 }
"#;

    /// Pembaca antrean Karat tiruan (W5): jumlah job dari fungsi, pembacaan dihitung.
    struct FakeKaratJobs(FakeJobs);

    impl crate::jobs_karat::KaratJobsProbe for FakeKaratJobs {
        fn pending<'a>(&'a self) -> crate::jobs_karat::BoxFuture<'a, Result<u64, String>> {
            let r = (self.0)();
            Box::pin(async move { r })
        }

        fn label(&self) -> String {
            "karat_m5s03|karat:jobs".into()
        }
    }

    const TWO_STEPS_TWO_CHECKS: &str = r#"
name: write/harness/x
milestone: M3
steps:
  - name: hapus
    request: { method: DELETE, path: /api/resource/KT Simple/x }
    expect_same: [status]
    db_check:
      - { table: tabVersion, where: "docname = 'x'", settle: 2000 }
      - { table: tabComment, where: "reference_name = 'x'", settle: 2000 }
  - name: hapus lagi
    request: { method: DELETE, path: /api/resource/KT Simple/y }
    expect_same: [status]
    db_check:
      - { table: tabVersion, where: "docname = 'y'", settle: 2000 }
"#;

    /// O3: memo antrean idle. Tunggu kedua di langkah yang sama tidak membaca antrean lagi; request langkah berikutnya
    /// membatalkan memo; job yang muncul sesudah request tetap ditunggu. W5: antrean Karat dibaca serentak dan wajib
    /// idle juga.
    #[tokio::test]
    async fn memo_idle_dibatalkan_request_dan_job_baru_tetap_ditunggu() {
        use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
        let probes = Arc::new(AtomicU64::new(0));
        let p = probes.clone();
        // Pembacaan ke-3 (tunggu langkah kedua, sesudah request baru) melihat satu job baru.
        let jobs: FakeJobs = Arc::new(move || Ok(if p.fetch_add(1, SeqCst) == 2 { 1 } else { 0 }));
        let karat = Arc::new(AtomicU64::new(0));
        let k = karat.clone();
        let mut opts = test_opts(Some(Arc::new(|_, _, _| Ok(Vec::new()))), Some(jobs));
        opts.karat_jobs = Arc::new(FakeKaratJobs(Arc::new(move || {
            k.fetch_add(1, SeqCst);
            Ok(0)
        })));
        let (runner, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            TWO_STEPS_TWO_CHECKS,
            false,
            opts,
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass, StepStatus::Pass]);
        // Langkah 1: 2 pembacaan (nol, nol), db_check kedua dari memo. Langkah 2: 1 (job), 0, 0 = 3 pembacaan.
        assert_eq!(probes.load(SeqCst), 5);
        assert_eq!(karat.load(SeqCst), 4, "antrean Karat dua nol per tunggu");
        let st = runner.jobs_stats();
        assert_eq!((st.waits, st.memo_hits), (2, 1));

        // Tanpa memo (kontrol mutasi): setiap db_check membaca ulang, jadi pembacaan bertambah.
        let probes = Arc::new(AtomicU64::new(0));
        let p = probes.clone();
        let jobs: FakeJobs = Arc::new(move || {
            p.fetch_add(1, SeqCst);
            Ok(0)
        });
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            &TWO_STEPS_TWO_CHECKS.replace(
                "      - { table: tabComment, where: \"reference_name = 'x'\", settle: 2000 }\n",
                "",
            ),
            false,
            test_opts(Some(Arc::new(|_, _, _| Ok(Vec::new()))), Some(jobs)),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass, StepStatus::Pass]);
        assert_eq!(
            probes.load(SeqCst),
            4,
            "dua tunggu, masing-masing dua pembacaan"
        );

        // Antrean Karat sibuk: tunggu gagal walau antrean oracle idle.
        let mut opts = test_opts(
            Some(Arc::new(|_, _, _| Ok(Vec::new()))),
            Some(Arc::new(|| Ok(0))),
        );
        opts.karat_jobs = Arc::new(FakeKaratJobs(Arc::new(|| Ok(2))));
        opts.jobs_settle = Duration::from_millis(100);
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            ONE_CHECK,
            false,
            opts,
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        assert!(
            r.steps[0]
                .lines
                .iter()
                .any(|l| l.contains("karat_m5s03|karat:jobs")),
            "{:?}",
            r.steps[0].lines
        );
    }

    #[tokio::test]
    async fn settle_waits_for_oracle_jobs_then_redumps_until_equal() {
        use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
        // Job oracle: 2 pembacaan sibuk lalu idle. Dump oracle: Version masih ada di 2 dump pertama
        // (job baru jalan setelah idle terbaca), Karat (sinkron, DEV-29) sudah kosong.
        let probes = Arc::new(AtomicU64::new(0));
        let dumps = Arc::new(AtomicU64::new(0));
        let (p, d) = (probes.clone(), dumps.clone());
        let jobs: FakeJobs = Arc::new(move || Ok(if p.fetch_add(1, SeqCst) < 2 { 1 } else { 0 }));
        let db: FakeDb = Arc::new(move |side, _, _| {
            if side == 0 && d.fetch_add(1, SeqCst) < 2 {
                Ok(vec![drow(&[
                    ("name", Some("umv75k0a0b")),
                    ("docname", Some("x")),
                ])])
            } else {
                Ok(Vec::new())
            }
        });
        let (_, r) = run_with(
            fixed(202, r#"{"message":"ok"}"#, &[]),
            fixed(202, r#"{"message":"ok"}"#, &[]),
            "write/harness/x",
            ONE_CHECK,
            false,
            test_opts(Some(db), Some(jobs)),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
        assert!(probes.load(SeqCst) >= 4, "dua sibuk + dua idle");
        assert_eq!(dumps.load(SeqCst), 3, "dump diulang sampai sama");

        // Tanpa settle: dump pertama dibandingkan apa adanya (keadaan antara), gagal.
        let d2 = Arc::new(AtomicU64::new(0));
        let dd = d2.clone();
        let db: FakeDb = Arc::new(move |side, _, _| {
            if side == 0 && dd.fetch_add(1, SeqCst) < 2 {
                Ok(vec![drow(&[
                    ("name", Some("umv75k0a0b")),
                    ("docname", Some("x")),
                ])])
            } else {
                Ok(Vec::new())
            }
        });
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            &ONE_CHECK.replace(", settle: 2000", ""),
            false,
            test_opts(Some(db), None),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
    }

    #[tokio::test]
    async fn settle_reports_timeout_and_busy_jobs() {
        // Oracle tidak pernah menghapus: selisih dilaporkan setelah batas waktu.
        let db: FakeDb = Arc::new(|side, _, _| {
            Ok(if side == 0 {
                vec![drow(&[
                    ("name", Some("umv75k0a0b")),
                    ("docname", Some("x")),
                ])]
            } else {
                Vec::new()
            })
        });
        let yaml = ONE_CHECK.replace("settle: 2000", "settle: 150");
        let started = Instant::now();
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            &yaml,
            false,
            test_opts(Some(db), None),
        )
        .await;
        assert!(started.elapsed() >= Duration::from_millis(150));
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        let lines = r.steps[0].lines.join("\n");
        assert!(
            lines.contains("masih berbeda setelah settle 150 ms"),
            "{lines}"
        );
        assert!(lines.contains("db[tabVersion]"), "{lines}");
        // Antrean job oracle tidak pernah idle: gagal walau dump sama (keadaan antara tidak bisa dipercaya).
        let jobs: FakeJobs = Arc::new(|| Ok(3));
        let empty: FakeDb = Arc::new(|_, _, _| Ok(Vec::new()));
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            &yaml,
            false,
            test_opts(Some(empty.clone()), Some(jobs)),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        assert!(
            r.steps[0].lines[0].contains("belum idle saat batas waktu habis (3 job)"),
            "{:?}",
            r.steps[0].lines
        );
        // Pembaca antrean gagal (docker tidak tersedia): gagal dengan alasannya.
        let jobs: FakeJobs = Arc::new(|| Err("docker: izin ditolak".into()));
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            &yaml,
            false,
            test_opts(Some(empty), Some(jobs)),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        assert!(r.steps[0].lines[0].contains("oracle_jobs_idle: docker: izin ditolak"));
    }

    const VOLATILE: &str = r#"
name: write/naming/x
milestone: M3
volatile: ['KTS-\d{5}']
steps:
  - name: insert
    request: { method: POST, path: /api/resource/KT Submittable }
    expect_same: [status, body, raw]
"#;

    #[tokio::test]
    async fn volatile_only_in_self_check() {
        let a = || fixed(200, r#"{"data":{"name":"KTS-00010","title":"x"}}"#, &[]);
        let b = || fixed(200, r#"{"data":{"name":"KTS-00011","title":"x"}}"#, &[]);
        let run = |self_check: bool, always: bool| async move {
            let mut o = test_opts(None, None);
            o.volatile_always = always;
            run_with(a(), b(), "write/naming/x", VOLATILE, self_check, o)
                .await
                .1
        };
        let r = run(true, false).await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
        // Oracle vs Karat: literal (counter sama setelah pemulihan).
        let r = run(false, false).await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        assert!(
            r.steps[0].lines[0].contains("KTS-00010"),
            "{:?}",
            r.steps[0].lines
        );
        // DIFFTEST_VOLATILE=always (run tanpa pemulihan oracle).
        let r = run(false, true).await;
        assert_eq!(statuses(&r), [StepStatus::Pass]);
        // Tanpa volatile di skenario, self-check pun gagal.
        let mut o = test_opts(None, None);
        o.volatile_always = true;
        let (_, r) = run_with(
            a(),
            b(),
            "write/naming/x",
            &VOLATILE.replace("volatile: ['KTS-\\d{5}']\n", ""),
            true,
            o,
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
    }

    /// Server yang memantulkan target request di body (untuk melihat `${uniq}` yang dikirim).
    fn echo() -> Respond {
        Arc::new(|_: &str, target: &str| {
            json_resp(200, &json!({"target": target}).to_string(), &[])
        })
    }

    #[tokio::test]
    async fn uniq_is_per_execution_literal_or_masked() {
        let yaml = r#"
name: write/harness/x
milestone: M3
vars: { t: "e2e-${uniq}-nama" }
steps:
  - name: a
    request: { method: GET, path: "/x/${t}" }
    expect_same: [status, body, raw]
"#;
        // Self-check: nilai berbeda per sisi, keduanya <UNIQ>.
        let (mut runner, r) = run_with(
            echo(),
            echo(),
            "write/harness/x",
            yaml,
            true,
            test_opts(None, None),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
        // Oracle vs Karat: sama di kedua sisi, unik per eksekusi skenario.
        let (_, r) = run_with(
            echo(),
            echo(),
            "write/harness/x",
            yaml,
            false,
            test_opts(None, None),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass]);
        let l = Loaded {
            path: PathBuf::from("scenarios/write/harness/x.yaml"),
            rel: "write/harness/x".into(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: false,
        };
        let s1 = runner.new_sides(&l.scenario).unwrap();
        let s2 = runner.new_sides(&l.scenario).unwrap();
        let t = |s: &Side| s.vars["t"].as_str().unwrap().to_owned();
        // uniq_base("1765180000", 42) = "176518000000042", lalu nomor eksekusi (1 dipakai run di atas).
        assert_eq!(t(&s1[0]), "e2e-1765180000000422a-nama");
        assert_eq!(t(&s1[1]), "e2e-1765180000000422b-nama");
        assert_eq!(t(&s2[0]), "e2e-1765180000000423a-nama");
        // Self-check: kedua nilai disamarkan di kedua sisi (list yang memuat dokumen sisi lain tetap simetris).
        let mut v = json!({"a": t(&s1[0]), "b": t(&s1[1])});
        mask_plain(&mut v, &s1[1].norm);
        assert_eq!(v, json!({"a": "e2e-<UNIQ>-nama", "b": "e2e-<UNIQ>-nama"}));
    }

    #[tokio::test]
    async fn decrypt_compares_plaintext() {
        let yaml = r#"
name: write/validate/x
milestone: M3
steps:
  - name: simpan
    request: { method: GET, path: /x }
    expect_same: [status]
    db_check:
      - { table: __Auth, where: "doctype = 'KT Types'", decrypt: [password] }
"#;
        let fake = |ta: &'static str, tb: &'static str| -> FakeDb {
            Arc::new(move |side, _, _| {
                let tok = if side == 0 { ta } else { tb };
                Ok(vec![drow(&[
                    ("doctype", Some("KT Types")),
                    ("name", Some("e2e-1-p")),
                    ("fieldname", Some("password")),
                    ("password", Some(tok)),
                    ("encrypted", Some("1")),
                ])])
            })
        };
        let run = |db: FakeDb, yaml: String| async move {
            run_with(
                fixed(200, "{}", &[]),
                fixed(200, "{}", &[]),
                "write/validate/x",
                &yaml,
                false,
                test_opts(Some(db), None),
            )
            .await
            .1
        };
        // Token beda (IV dan waktu acak per sisi), plaintext sama.
        let r = run(fake(TOKEN_A, TOKEN_B), yaml.to_owned()).await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
        // Tanpa decrypt: token dibandingkan apa adanya.
        let r = run(
            fake(TOKEN_A, TOKEN_B),
            yaml.replace(", decrypt: [password]", ""),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        // Token rusak: selisih eksplisit, bukan panik, walau kedua sisi sama-sama rusak.
        let r = run(fake("bukan-token", "bukan-token"), yaml.to_owned()).await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        assert!(
            r.steps[0]
                .lines
                .iter()
                .any(|l| l.contains("decrypt `password` baris 0: InvalidToken")),
            "{:?}",
            r.steps[0].lines
        );
    }

    /// Server dengan login/logout (cookie `sid`) dan respons tetap untuk path lain.
    fn with_login(sid: &'static str, body: &'static str) -> Respond {
        Arc::new(move |_: &str, target: &str| {
            if target == "/api/method/login" {
                let cookie = format!("sid={sid}; Expires=Mon, 14 Dec 2026 07:02:49 GMT; Path=/");
                json_resp(
                    200,
                    r#"{"message":"Logged In"}"#,
                    &[("Set-Cookie", cookie.as_str())],
                )
            } else {
                json_resp(200, body, &[])
            }
        })
    }

    /// Nilai header request `name` (tidak peka huruf) dari kepala mentah.
    fn head_header(head: &str, name: &str) -> Option<String> {
        head.split("\r\n\r\n")
            .next()?
            .lines()
            .skip(1)
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim()
                    .eq_ignore_ascii_case(name)
                    .then(|| v.trim().to_owned())
            })
    }

    /// Server bergaya Frappe untuk K-G1-5: login memberi `sid=<sid>`; request ber-`Authorization` (token) dijawab
    /// `Set-Cookie: sid=Guest` seperti oracle (`curl` token ke `get_logged_user`); `/api/method/logout` memberi
    /// `sid=Guest`. `get_logged_user` menjawab user dari `Authorization` atau cookie `sid`. Header `Cookie` setiap
    /// request `get_logged_user` dicatat.
    fn frappe_like(sid: &'static str, seen: Arc<Mutex<Vec<String>>>) -> RespondHead {
        Arc::new(move |_: &str, target: &str, head: &str| {
            let guest = "sid=Guest; Expires=Mon, 14 Dec 2099 07:02:49 GMT; Max-Age=612000; HttpOnly; Path=/";
            if target == "/api/method/login" {
                let cookie = format!("sid={sid}; Expires=Mon, 14 Dec 2099 07:02:49 GMT; Path=/");
                return json_resp(
                    200,
                    r#"{"message":"Logged In"}"#,
                    &[("Set-Cookie", cookie.as_str())],
                );
            }
            if target == "/api/method/logout" {
                return json_resp(200, "{}", &[("Set-Cookie", guest)]);
            }
            let cookie = head_header(head, "cookie").unwrap_or_default();
            seen.lock().unwrap().push(cookie.clone());
            if head_header(head, "authorization").is_some() {
                return json_resp(
                    200,
                    r#"{"message":"user_limited@example.com"}"#,
                    &[("Set-Cookie", guest)],
                );
            }
            let user = if cookie.contains(&format!("sid={sid}")) {
                "Administrator"
            } else {
                "Guest"
            };
            json_resp(200, &format!(r#"{{"message":"{user}"}}"#), &[])
        })
    }

    /// K-G1-5 (review G1 B-2): `Set-Cookie: sid=Guest` dari langkah ber-`Cookie` eksplisit (langkah token gaya
    /// `write/api/doc_method`) tidak menimpa jar skenario; langkah berikutnya tetap mengirim `sid` user skenario.
    /// Langkah tanpa `Cookie` eksplisit (token yang membawa jar, logout) tetap memperbarui jar seperti browser. Akar
    /// `cookies` langkah eksplisit = jar + `Set-Cookie`.
    #[tokio::test]
    async fn explicit_cookie_step_does_not_overwrite_scenario_jar() {
        const SID_A: &str = "aaaaaaaaaa1111111111aaaaaaaaaa1111111111aaaaaaaaaa111111";
        const SID_B: &str = "bbbbbbbbbb2222222222bbbbbbbbbb2222222222bbbbbbbbbb222222";
        let yaml = r#"
name: read/x
as: Administrator
steps:
  - name: sesi
    request: { method: GET, path: /api/method/frappe.auth.get_logged_user }
    expect_same: [status, body]
  - name: token
    request:
      method: GET
      path: /api/method/frappe.auth.get_logged_user
      headers: { Authorization: "token k:s", Cookie: "" }
    expect_same: [status, body, headers.set-cookie, cookies]
  - name: cookie eksplisit saja
    request:
      method: GET
      path: /api/method/frappe.auth.get_logged_user
      headers: { cookie: "sid=Guest" }
    expect_same: [status, body]
  - name: sesi lagi
    request: { method: GET, path: /api/method/frappe.auth.get_logged_user }
    expect_same: [status, body, cookies]
  - name: token tanpa Cookie eksplisit (jar ikut, Set-Cookie diterapkan seperti browser)
    request:
      method: GET
      path: /api/method/frappe.auth.get_logged_user
      headers: { authorization: "token k:s" }
    expect_same: [status, body]
  - name: logout memperbarui jar
    request: { method: POST, path: /api/method/logout }
    expect_same: [status, cookies]
  - name: sesudah logout
    request: { method: GET, path: /api/method/frappe.auth.get_logged_user }
    expect_same: [status, body]
"#;
        let (seen_a, seen_b) = (Arc::default(), Arc::default());
        let (ua, ub) = (
            fake_server_head(frappe_like(SID_A, Arc::clone(&seen_a))).await,
            fake_server_head(frappe_like(SID_B, Arc::clone(&seen_b))).await,
        );
        let cfg = Config {
            a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
            b: Target::new("karat", &ub, "karat.localhost").unwrap(),
            a_db: None,
            b_db: None,
            dump_dir: None,
            run_id: "1".into(),
            timeout: Duration::from_secs(10),
            self_check: false,
        };
        let l = Loaded {
            path: PathBuf::from("scenarios/read/x.yaml"),
            rel: "read/x".into(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: false,
        };
        let r = Runner::new(cfg).run(&l).await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        for st in &r.steps {
            assert_eq!(st.status, StepStatus::Pass, "{}: {:?}", st.name, st.lines);
        }
        for (seen, sid) in [(&seen_a, SID_A), (&seen_b, SID_B)] {
            let seen: Vec<String> = seen.lock().unwrap().clone();
            let own = format!("sid={sid}");
            // 1 sesi, 2 `Cookie: ""` eksplisit, 3 cookie eksplisit, 4 sesi, 5 token + jar skenario, 7 sesudah logout.
            assert_eq!(seen.len(), 6, "{seen:?}");
            assert_eq!(seen[0], own);
            assert_eq!(seen[1], "");
            assert_eq!(seen[2], "sid=Guest");
            assert_eq!(
                seen[3], own,
                "sid=Guest langkah ber-Cookie eksplisit tidak menimpa jar"
            );
            assert_eq!(
                seen[4], own,
                "langkah token tanpa Cookie eksplisit membawa jar skenario"
            );
            assert_eq!(
                seen[5], "sid=Guest",
                "logout tanpa header eksplisit tetap memperbarui jar"
            );
        }
    }

    /// Server bergaya Frappe untuk CSRF teardown: login memberi `sid`; `/desk` (dan `/app/tanpa-token`, yang membuat
    /// token tanpa mencetaknya) memberi sesi `csrf_token`; logout POST ditolak 400 bila sesi bertoken dan header
    /// `X-Frappe-CSRF-Token` tidak cocok (`frappe/auth.py:validate_csrf_token`). `log` mencatat hasil logout.
    fn csrf_like(log: Arc<Mutex<Vec<String>>>) -> RespondHead {
        let token: Arc<Mutex<Option<&'static str>>> = Arc::default();
        Arc::new(move |_: &str, target: &str, head: &str| {
            const TOKEN: &str = "c0ffee11deadbeef";
            match target {
                "/api/method/login" => json_resp(
                    200,
                    r#"{"message":"Logged In"}"#,
                    &[("Set-Cookie", "sid=s1; Path=/")],
                ),
                "/desk" => {
                    *token.lock().unwrap() = Some(TOKEN);
                    let html = format!("<script>frappe.csrf_token = \"{TOKEN}\";</script>");
                    (200, vec![("Content-Type".into(), "text/html".into())], html)
                }
                "/app/tanpa-token" => {
                    *token.lock().unwrap() = Some(TOKEN);
                    json_resp(200, "{}", &[])
                }
                "/api/method/logout" => {
                    let sent = head_header(head, "x-frappe-csrf-token");
                    let saved = *token.lock().unwrap();
                    if saved.is_some_and(|t| sent.as_deref() != Some(t)) {
                        log.lock().unwrap().push(format!("400 {sent:?}"));
                        return json_resp(400, r#"{"exc_type":"CSRFTokenError"}"#, &[]);
                    }
                    log.lock().unwrap().push(format!("200 {sent:?}"));
                    json_resp(200, "{}", &[("Set-Cookie", "sid=Guest; Path=/")])
                }
                _ => json_resp(200, "{}", &[]),
            }
        })
    }

    /// Teardown logout membawa token CSRF sesi (dulu sesi yang membuka `/desk` tertinggal di `tabSessions` oracle):
    /// token dari respons skenario dipakai langsung; token yang tidak terlihat diambil dari `/desk` sesudah 400.
    #[tokio::test]
    async fn teardown_logout_membawa_token_csrf() {
        for (path, want) in [
            ("/desk", vec!["200 Some(\"c0ffee11deadbeef\")"]),
            (
                "/app/tanpa-token",
                vec!["400 None", "200 Some(\"c0ffee11deadbeef\")"],
            ),
            ("/api/method/ping", vec!["200 None"]),
        ] {
            let yaml = format!(
                "name: read/x\nas: Administrator\nsteps:\n  - name: a\n    request: {{ method: GET, path: {path} }}\n    expect_same: [status]\n"
            );
            let log_a: Arc<Mutex<Vec<String>>> = Arc::default();
            let log_b: Arc<Mutex<Vec<String>>> = Arc::default();
            let (ua, ub) = (
                fake_server_head(csrf_like(Arc::clone(&log_a))).await,
                fake_server_head(csrf_like(Arc::clone(&log_b))).await,
            );
            let cfg = Config {
                a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
                b: Target::new("karat", &ub, "karat.localhost").unwrap(),
                a_db: None,
                b_db: None,
                dump_dir: None,
                run_id: "1".into(),
                timeout: Duration::from_secs(10),
                self_check: false,
            };
            let l = Loaded {
                path: PathBuf::from("scenarios/read/x.yaml"),
                rel: "read/x".into(),
                scenario: serde_yaml_ng::from_str(&yaml).unwrap(),
                generated: false,
            };
            let r = Runner::new(cfg).run(&l).await;
            assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
            for log in [&log_a, &log_b] {
                assert_eq!(*log.lock().unwrap(), want, "{path}");
            }
        }
        assert_eq!(
            csrf_in_body(b"x frappe.csrf_token = \"ab12\"; y").as_deref(),
            Some("ab12")
        );
        assert_eq!(csrf_in_body(b"csrf_token = \"\""), None);
        assert_eq!(csrf_in_body(b"csrf_token = \"a b\""), None);
        assert_eq!(csrf_in_body(b"tanpa"), None);
    }

    /// Server login bergaya Frappe untuk review G3 E-1: setiap `POST /api/method/login` memberi `sid` baru (`s1`,
    /// `s2`, ...; `frappe/sessions.py:Session.start`), `/desk` mencetak token CSRF sesi, dan `logout` mencatat `sid` dan
    /// token yang dikirim.
    fn multi_login(log: Arc<Mutex<Vec<String>>>) -> RespondHead {
        let next: Arc<Mutex<u32>> = Arc::default();
        Arc::new(move |_: &str, target: &str, head: &str| match target {
            "/api/method/login" => {
                let mut n = next.lock().unwrap();
                *n += 1;
                let cookie = format!("sid=s{}; Path=/", *n);
                json_resp(
                    200,
                    r#"{"message":"Logged In"}"#,
                    &[("Set-Cookie", cookie.as_str())],
                )
            }
            "/desk" => {
                let html = "<script>frappe.csrf_token = \"tok2\";</script>".to_owned();
                (200, vec![("Content-Type".into(), "text/html".into())], html)
            }
            "/api/method/logout" => {
                let cookie = head_header(head, "cookie").unwrap_or_default();
                let csrf = head_header(head, "x-frappe-csrf-token");
                log.lock().unwrap().push(format!("{cookie} {csrf:?}"));
                json_resp(200, "{}", &[("Set-Cookie", "sid=Guest; Path=/")])
            }
            _ => json_resp(200, "{}", &[]),
        })
    }

    /// Review G3 E-1: skenario Guest (tanpa `as:`) yang login di langkahnya dulu tidak pernah di-logout, dan hanya
    /// `sid` jar terakhir yang di-logout untuk skenario lain. Sekarang setiap sesi yang diterima sisi itu di-logout
    /// sekali: sesi lama yang diganti login kedua (`sid=s1`), sesi jar sekarang dengan token CSRF-nya (`s2`), dan sesi
    /// dari langkah ber-`Cookie: ""` eksplisit yang tidak masuk jar (`s3`). Skenario tanpa login tidak mengirim logout.
    #[tokio::test]
    async fn teardown_logout_semua_sesi_juga_skenario_guest() {
        let yaml_login = r#"
name: read/x
steps:
  - { name: login 1, request: { method: POST, path: /api/method/login, json: { usr: a, pwd: b } }, expect_same: [status] }
  - { name: login 2, request: { method: POST, path: /api/method/login, json: { usr: a, pwd: b } }, expect_same: [status] }
  - { name: desk, request: { method: GET, path: /desk }, expect_same: [status] }
  - name: login eksplisit
    request: { method: POST, path: /api/method/login, headers: { Cookie: "" }, json: { usr: a, pwd: b } }
    expect_same: [status]
"#;
        let yaml_guest = r#"
name: read/x
steps:
  - { name: ping, request: { method: GET, path: /api/method/ping }, expect_same: [status] }
"#;
        for (yaml, want) in [
            (
                yaml_login,
                vec!["sid=s1 None", "sid=s2 Some(\"tok2\")", "sid=s3 None"],
            ),
            (yaml_guest, vec![]),
        ] {
            let log_a: Arc<Mutex<Vec<String>>> = Arc::default();
            let log_b: Arc<Mutex<Vec<String>>> = Arc::default();
            let (ua, ub) = (
                fake_server_head(multi_login(Arc::clone(&log_a))).await,
                fake_server_head(multi_login(Arc::clone(&log_b))).await,
            );
            let cfg = Config {
                a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
                b: Target::new("karat", &ub, "karat.localhost").unwrap(),
                a_db: None,
                b_db: None,
                dump_dir: None,
                run_id: "1".into(),
                timeout: Duration::from_secs(10),
                self_check: false,
            };
            let l = Loaded {
                path: PathBuf::from("scenarios/read/x.yaml"),
                rel: "read/x".into(),
                scenario: serde_yaml_ng::from_str(yaml).unwrap(),
                generated: false,
            };
            let r = Runner::new(cfg).run(&l).await;
            assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
            for log in [&log_a, &log_b] {
                assert_eq!(*log.lock().unwrap(), want);
            }
        }
    }

    #[test]
    fn explicit_cookie_detects_scenario_and_step_headers() {
        let sc = scenario(
            r#"
name: read/x
steps:
  - { name: a, request: { method: GET, path: /a }, expect_same: [status] }
  - { name: b, request: { method: GET, path: /b, headers: { COOKIE: "" } }, expect_same: [status] }
  - { name: c, request: { method: GET, path: /c, headers: { Authorization: "token a:b" } }, expect_same: [status] }
  - { name: d, request: { method: GET, path: /d, headers: { Accept: text/html } }, expect_same: [status] }
"#,
        );
        let got: Vec<bool> = sc.steps.iter().map(|st| explicit_cookie(&sc, st)).collect();
        assert_eq!(got, [false, true, false, false]);
        let sc = scenario(
            r#"
name: read/x
headers: { cookie: "" }
steps:
  - { name: a, request: { method: GET, path: /a }, expect_same: [status] }
"#,
        );
        assert!(explicit_cookie(&sc, &sc.steps[0]));
    }

    #[tokio::test]
    async fn client_ip_sid_hash_and_db_name_are_masked_per_side() {
        const SID_A: &str = "aaaaaaaaaa1111111111aaaaaaaaaa1111111111aaaaaaaaaa111111";
        const SID_B: &str = "bbbbbbbbbb2222222222bbbbbbbbbb2222222222bbbbbbbbbb222222";
        let yaml = r#"
name: write/harness/x
as: Administrator
milestone: M3
steps:
  - name: a
    request: { method: GET, path: /x }
    expect_same: [status, body]
    db_check:
      - { table: tabSessions, where: "user = 'Administrator'" }
"#;
        let db: FakeDb = Arc::new(|side, table, where_clause| {
            let (ip, sid) = if side == 0 {
                ("10.0.2.1", SID_A)
            } else {
                ("127.0.0.1", SID_B)
            };
            Ok(match table {
                "tabUser" => {
                    assert_eq!(where_clause, Some("`name` = 'Administrator'"));
                    vec![drow(&[
                        ("last_ip", Some(ip)),
                        ("name", Some("Administrator")),
                    ])]
                }
                _ => vec![drow(&[
                    ("user", Some("Administrator")),
                    ("sid", Some(karat_auth::session::hash_sid(sid).as_str())),
                    (
                        "sessiondata",
                        Some(format!("{{\"session_ip\":\"{ip}\"}}").as_str()),
                    ),
                ])],
            })
        });
        let a = with_login(
            SID_A,
            r#"{"exception":"(1146, \"Table '_3e181f3821d6dfc2.tabNope' doesn't exist\")"}"#,
        );
        let b = with_login(
            SID_B,
            r#"{"exception":"(1146, \"Table 'karat_m3s03.tabNope' doesn't exist\")"}"#,
        );
        let (_, r) = run_with(
            a,
            b,
            "write/harness/x",
            yaml,
            false,
            test_opts(Some(db), None),
        )
        .await;
        // IP klien (`tabUser.last_ip` setelah login), sha256(sid), dan nama DB di pesan 1146 tersamar per sisi.
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
    }

    /// IP klien yang dipelajari skenario ber-login dipakai skenario Guest/token berikutnya (tanpa login setup):
    /// `tabUser.last_ip` user lain yang ditulis login sebelumnya tersamar per sisi, nilai lain tetap dibandingkan.
    #[tokio::test]
    async fn client_ip_remembered_for_guest_scenarios() {
        let admin = r#"
name: write/harness/x
as: Administrator
milestone: M3
steps:
  - name: a
    request: { method: GET, path: /x }
    expect_same: [status]
    db_check:
      - { table: tabUser, where: "name = 'Administrator'", columns: [name, last_ip] }
"#;
        let guest = |extra: &str| {
            format!(
                r#"
name: write/harness/y
milestone: M3
steps:
  - name: a
    request: {{ method: GET, path: /x }}
    expect_same: [status]
    db_check:
      - {{ table: tabUser, where: "name = 'user_limited@example.com'{extra}", columns: [name, last_ip] }}
"#
            )
        };
        let db: FakeDb = Arc::new(|side, table, where_clause| {
            assert_eq!(table, "tabUser");
            let ip = if side == 0 { "10.0.2.1" } else { "127.0.0.1" };
            let user = if where_clause.is_some_and(|w| w.contains("Administrator")) {
                "Administrator"
            } else {
                "user_limited@example.com"
            };
            // Klausa ` and 1` menandai kasus IP berbeda nyata di sisi Karat.
            let ip = if side == 1 && where_clause.is_some_and(|w| w.contains(" and 1")) {
                "127.0.0.2"
            } else {
                ip
            };
            Ok(vec![drow(&[("name", Some(user)), ("last_ip", Some(ip))])])
        });
        let a = with_login(
            "cccccccccc3333333333cccccccccc3333333333cccccccccc333333",
            r#"{"message":"ok"}"#,
        );
        let b = with_login(
            "dddddddddd4444444444dddddddddd4444444444dddddddddd444444",
            r#"{"message":"ok"}"#,
        );
        let (mut r, rep) = run_with(
            a,
            b,
            "write/harness/x",
            admin,
            false,
            test_opts(Some(db), None),
        )
        .await;
        assert_eq!(
            statuses(&rep),
            [StepStatus::Pass],
            "{:?}",
            rep.steps[0].lines
        );
        for (extra, want) in [("", StepStatus::Pass), ("' and 1 and '1", StepStatus::Fail)] {
            let l = Loaded {
                path: PathBuf::from("scenarios/write/harness/y.yaml"),
                rel: "write/harness/y".into(),
                scenario: serde_yaml_ng::from_str(&guest(extra)).unwrap(),
                generated: false,
            };
            let rep = r.run(&l).await;
            assert_eq!(statuses(&rep), [want], "{extra}: {:?}", rep.steps[0].lines);
        }
    }

    const RESET_YAML: &str = r#"
name: write/naming/x
milestone: M3
isolation: reset
steps:
  - name: a
    request: { method: POST, path: /api/resource/KT%20Series }
    expect_same: [status, body]
  - name: b
    request: { method: POST, path: /api/resource/KT%20Series }
    expect_same: [status, body]
"#;

    /// Skenario shared warisan (M3) yang menyisip ke DocType ber-counter (KT Series), untuk uji `counter_refuse`.
    const SHARED_COUNTER_YAML: &str = r#"
name: write/naming/x
milestone: M3
steps:
  - name: a
    request: { method: POST, path: /api/resource/KT%20Series }
    expect_same: [status, body]
"#;

    /// Server "counter": tiap POST menaikkan counter bersama dan mengembalikan namanya; dicatat di `log`.
    fn counter_server(
        label: &'static str,
        n: Arc<AtomicU64>,
        log: Arc<Mutex<Vec<String>>>,
    ) -> Respond {
        Arc::new(move |method: &str, target: &str| {
            if target.starts_with("/api/method/login") || target.starts_with("/api/method/logout") {
                return json_resp(200, r#"{"message":"ok"}"#, &[]);
            }
            let v = n.fetch_add(1, SeqCst) + 1;
            log.lock().unwrap().push(format!("{label} {method} {v}"));
            json_resp(
                200,
                &json!({"data": {"name": format!("KT-{v:04}")}}).to_string(),
                &[],
            )
        })
    }

    fn fake_reset(
        n: Arc<AtomicU64>,
        log: Arc<Mutex<Vec<String>>>,
        what: &'static str,
    ) -> FakeReset {
        Arc::new(move |i| {
            if what == "db" {
                n.store(0, SeqCst);
            }
            log.lock().unwrap().push(format!("reset-{what} {i}"));
            Ok(())
        })
    }

    fn reset_setup(
        n: &Arc<AtomicU64>,
        log: &Arc<Mutex<Vec<String>>>,
        b: Result<(), &str>,
    ) -> ResetSetup {
        let side = |db: &str| ResetSide {
            db: db.to_owned(),
            flush: CacheFlush::Fake(fake_reset(n.clone(), log.clone(), "cache")),
            files: None,
            live_oracle: false,
        };
        ResetSetup {
            admin: ResetDb::Fake(fake_reset(n.clone(), log.clone(), "db")),
            pristine: "karat_m3s04_pristine".into(),
            sides: [
                // Sisi A tiruan bukan DB oracle hidup (awalan `karat_`): pagar M5-D18 h diuji terpisah.
                Ok(side("karat_m3s04_oracle")),
                b.map(|()| side("karat_m3s04")).map_err(str::to_owned),
            ],
        }
    }

    #[tokio::test]
    async fn isolation_reset_without_restore_is_not_run() {
        // Tanpa DB pristine: TIDAK-DIJALANKAN, gagal (bukan hijau palsu), tanpa request apa pun.
        let n = Arc::new(AtomicU64::new(7));
        let log = Arc::new(Mutex::new(Vec::new()));
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            true,
            test_opts(None, None),
        )
        .await;
        assert!(r.failed());
        assert!(r.steps.is_empty());
        let e = r.setup_error.unwrap();
        assert!(
            e.starts_with("TIDAK-DIJALANKAN: isolation: reset butuh DB pristine"),
            "{e}"
        );
        // Oracle hidup tanpa izin pemulihan (DIFFTEST_RESET=karat): sisi oracle ditolak dengan alasannya.
        let mut opts = test_opts(None, None);
        let mut setup = reset_setup(&n, &log, Ok(()));
        setup.sides[0] = Err("oracle hidup, pemulihan tidak diizinkan".into());
        opts.reset = Some(setup);
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            false,
            opts,
        )
        .await;
        assert_eq!(
            r.setup_error.as_deref(),
            Some(
                "TIDAK-DIJALANKAN: isolation: reset di oracle: oracle hidup, pemulihan tidak diizinkan"
            )
        );
        assert!(log.lock().unwrap().is_empty());
        assert_eq!(n.load(SeqCst), 7);
    }

    /// Review G1 B-5: skenario shared warisan yang menyisip ke DocType ber-counter ditolak sebelum request apa pun bila
    /// `counter_refuse` memuatnya (oracle hidup tanpa pemulihan); skenario lain tetap jalan.
    #[tokio::test]
    async fn counter_legacy_refused_without_oracle_restore() {
        let n = Arc::new(AtomicU64::new(7));
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut opts = test_opts(None, None);
        opts.counter_refuse.insert("write/naming/x".to_owned());
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            SHARED_COUNTER_YAML,
            false,
            opts.clone(),
        )
        .await;
        assert!(r.failed());
        assert!(r.steps.is_empty());
        assert_eq!(
            r.setup_error.as_deref(),
            Some(
                "TIDAK-DIJALANKAN: menyisip ke DocType ber-counter (M4-D21 d) di oracle hidup yang tidak dipulihkan; \
                 butuh DIFFTEST_RESTORE=all"
            )
        );
        assert!(log.lock().unwrap().is_empty());
        assert_eq!(n.load(SeqCst), 7);
        // Skenario lain (rel berbeda) tetap dijalankan.
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/y",
            SHARED_COUNTER_YAML,
            false,
            opts,
        )
        .await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        assert!(!log.lock().unwrap().is_empty());
    }

    /// L7-04: nilai `capture` ber-`secret` dikumpulkan per sisi untuk dbdiff penuh dan dibuang saat reset sisi itu.
    #[tokio::test]
    async fn secret_masks_accumulate_until_reset() {
        const SECRET_YAML: &str = r#"
name: write/harness/s
milestone: M3
steps:
  - name: a
    request: { method: POST, path: /api/resource/KT%20Series }
    expect_same: [status]
    capture:
      nm: { path: body.data.name, secret: NM }
"#;
        let n = Arc::new(AtomicU64::new(0));
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut opts = test_opts(None, None);
        opts.reset = Some(reset_setup(&n, &log, Ok(())));
        let (mut r, rep) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/harness/s",
            SECRET_YAML,
            false,
            opts,
        )
        .await;
        assert!(rep.setup_error.is_none(), "{:?}", rep.setup_error);
        let m = r.secret_masks();
        assert_eq!(m[0], [("KT-0001".to_owned(), "<NM>".to_owned())]);
        assert_eq!(m[1], [("KT-0002".to_owned(), "<NM>".to_owned())]);
        // Skenario `isolation: reset` memulihkan kedua DB: masker skenario sebelumnya dibuang.
        let l = Loaded {
            path: PathBuf::from("scenarios/write/naming/x.yaml"),
            rel: "write/naming/x".into(),
            scenario: serde_yaml_ng::from_str(RESET_YAML).unwrap(),
            generated: false,
        };
        r.run(&l).await;
        assert!(r.secret_masks().iter().all(Vec::is_empty));
    }

    /// M5-D18 h butir 1: sisi oracle hidup tanpa token jendela tidak di-reset, tidak di-flush, dan skenario
    /// `TIDAK-DIJALANKAN` tanpa request apa pun; dengan token jendela yang aktif reset berjalan.
    #[tokio::test]
    async fn pagar_oracle_hidup_reset_tanpa_token_tidak_dijalankan() {
        let n = Arc::new(AtomicU64::new(5));
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut opts = test_opts(None, None);
        let mut setup = reset_setup(&n, &log, Ok(()));
        if let Ok(side) = &mut setup.sides[0] {
            side.live_oracle = true;
        }
        opts.reset = Some(setup);
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            false,
            opts.clone(),
        )
        .await;
        let e = r.setup_error.clone().unwrap_or_default();
        assert!(
            e.contains("TIDAK-DIJALANKAN") && e.contains("jendela oracle"),
            "{e}"
        );
        assert!(r.failed());
        assert!(log.lock().unwrap().is_empty(), "{:?}", log.lock().unwrap());
        assert_eq!(n.load(SeqCst), 5);
        // Self-check (kedua sisi oracle hidup) juga ditolak sebelum fase sisi A.
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            true,
            opts.clone(),
        )
        .await;
        assert!(
            r.setup_error
                .unwrap_or_default()
                .contains("TIDAK-DIJALANKAN")
        );
        assert!(log.lock().unwrap().is_empty());
        // Di dalam jendela: reset sisi oracle hidup berjalan.
        opts.inside_window = || true;
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            false,
            opts,
        )
        .await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        assert_eq!(log.lock().unwrap()[..2], ["reset-db 0", "reset-cache 0"]);
    }

    /// Pembaca skema tiruan: DB sisi → selisih terhadap pristine.
    type SchemaFn = dyn Fn(&str) -> Result<SchemaReport, String> + Send + Sync;
    struct FakeSchema(Arc<SchemaFn>);

    impl SchemaDiffer for FakeSchema {
        fn delta<'a>(
            &'a self,
            _admin: &'a MySqlConnectOptions,
            pristine: &'a str,
            target: &'a str,
        ) -> BoxFuture<'a, Result<SchemaReport, String>> {
            let r = if pristine == "karat_m3s04_pristine" {
                (self.0)(target)
            } else {
                Err(format!("pristine salah: {pristine}"))
            };
            Box::pin(async move { r })
        }
    }

    const DDL_YAML: &str = r#"
name: write/customize/x
milestone: M5
isolation: reset
ddl: true
steps:
  - name: a
    request: { method: POST, path: /api/resource/KT%20Series }
    expect_same: [status]
"#;

    fn schema_of(lines: &[&str]) -> Result<SchemaReport, String> {
        Ok(SchemaReport {
            lines: lines.iter().map(|l| (*l).to_owned()).collect(),
            tables: ["tabKT Customize".to_owned()].into(),
        })
    }

    /// docs/m5/plan.md tahap S3: skenario `ddl: true` mendapat langkah `dbdiff (skema)` yang membandingkan selisih skema
    /// kedua sisi terhadap pristine; skenario reset tanpa `ddl` tidak.
    #[tokio::test]
    async fn ddl_menambah_langkah_dbdiff_skema() {
        let col = "kolom `tabKT Customize`.`x` hanya di B";
        let run = |schema: Arc<dyn SchemaDiffer>, yaml: &'static str, self_check: bool| async move {
            let n = Arc::new(AtomicU64::new(5));
            let log = Arc::new(Mutex::new(Vec::new()));
            let mut opts = test_opts(None, None);
            opts.reset = Some(reset_setup(&n, &log, Ok(())));
            opts.schema = schema;
            let (_, r) = run_with(
                counter_server("A", n.clone(), log.clone()),
                counter_server("B", n.clone(), log.clone()),
                "write/customize/x",
                yaml,
                self_check,
                opts,
            )
            .await;
            r
        };
        let same: Arc<dyn SchemaDiffer> =
            Arc::new(FakeSchema(Arc::new(move |_| schema_of(&[col]))));
        let r = run(same.clone(), DDL_YAML, false).await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        let last = r.steps.last().unwrap();
        assert_eq!(last.name, SCHEMA_STEP);
        assert_eq!(last.status, StepStatus::Pass, "{:?}", last.lines);
        // Self-check: kedua fase membaca DB sisi A.
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        let rec: Arc<dyn SchemaDiffer> = Arc::new(FakeSchema(Arc::new(move |db| {
            s2.lock().unwrap().push(db.to_owned());
            schema_of(&[col])
        })));
        let r = run(rec, DDL_YAML, true).await;
        assert_eq!(r.steps.last().unwrap().status, StepStatus::Pass);
        assert_eq!(
            *seen.lock().unwrap(),
            ["karat_m3s04_oracle", "karat_m3s04_oracle"]
        );
        // Sisi B tanpa kolom: gagal dengan baris yang hanya di sisi A.
        let diff: Arc<dyn SchemaDiffer> = Arc::new(FakeSchema(Arc::new(move |db| {
            if db == "karat_m3s04" {
                schema_of(&[])
            } else {
                schema_of(&[col])
            }
        })));
        let r = run(diff, DDL_YAML, false).await;
        let last = r.steps.last().unwrap();
        assert_eq!(last.status, StepStatus::Fail);
        assert!(
            last.lines[0].contains("skema hanya di") && last.lines[0].contains(col),
            "{:?}",
            last.lines
        );
        // Pembaca gagal: gagal, bukan lulus.
        let r = run(Arc::new(NoSchemaDiff), DDL_YAML, false).await;
        assert_eq!(r.steps.last().unwrap().status, StepStatus::Fail);
        // Reset tanpa ddl: tanpa langkah skema.
        let r = run(same, RESET_YAML, false).await;
        assert!(r.steps.iter().all(|s| s.name != SCHEMA_STEP));
    }

    /// Uji integrasi DB `DdlSnapshot` + `SchemaDumpDiff` (skenario `ddl: true`): DB sementara `<db>_s3p` (pristine) dan
    /// `<db>_s3t` (sisi) di server site uji, `ALTER TABLE ADD COLUMN` + sisip di antara `begin` dan `finish`. Isi
    /// "sebelum" tabel ber-DDL dari pristine (snapshot biasa gagal ERROR 1412), tabel lain lewat snapshot, dan selisih
    /// skema menyebut kolom baru. Butuh `KARAT_TEST_SITES` (pola `tests/dbdiff_db.rs`; admin `KARAT_TEST_ADMIN_DB`,
    /// bawaan root oracle); tanpa itu dilewati.
    #[tokio::test]
    async fn ddl_snapshot_dan_skema_terhadap_db_nyata() {
        let Some(sites) = std::env::var_os("KARAT_TEST_SITES") else {
            eprintln!("dilewati: KARAT_TEST_SITES tidak diset");
            return;
        };
        let site = db::options_from_site(std::path::Path::new(&sites), "karat.localhost").unwrap();
        let base = db::database_name(&site).unwrap();
        let admin = match std::env::var("KARAT_TEST_ADMIN_DB") {
            Ok(url) => db::options_from_url(&url).unwrap(),
            Err(_) => db::options_from_url(&format!(
                "mysql://root:karat-oracle@{}:{}",
                site.get_host(),
                site.get_port()
            ))
            .unwrap(),
        };
        let (p, t) = (format!("{base}_s3p"), format!("{base}_s3t"));
        let mut c = db::connect(&admin).await.unwrap();
        for d in [&p, &t] {
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS `{d}`; CREATE DATABASE `{d}`; \
                 CREATE TABLE `{d}`.`tabKT Customize` (name varchar(140) PRIMARY KEY, title varchar(140)) ENGINE=InnoDB; \
                 CREATE TABLE `{d}`.`tabNote` (name varchar(140) PRIMARY KEY) ENGINE=InnoDB; \
                 INSERT INTO `{d}`.`tabKT Customize` VALUES ('a', 'A'); INSERT INTO `{d}`.`tabNote` VALUES ('n1')"
            )))
            .execute(&mut c)
            .await
            .unwrap();
        }
        let topts = admin.clone().database(&t);
        let snap = DdlSnapshot::begin(&topts).await.unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "ALTER TABLE `{t}`.`tabKT Customize` ADD COLUMN custom_x int NOT NULL DEFAULT 0; \
             INSERT INTO `{t}`.`tabKT Customize` VALUES ('b', 'B', 7); INSERT INTO `{t}`.`tabNote` VALUES ('n2')"
        )))
        .execute(&mut c)
        .await
        .unwrap();
        let schema = SchemaDumpDiff.delta(&admin, &p, &t).await.unwrap();
        let mut after = db::connect(&topts).await.unwrap();
        let mut pristine = db::connect(&admin.clone().database(&p)).await.unwrap();
        let delta = snap.finish(&mut after, &mut pristine, &schema.tables).await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS `{p}`; DROP DATABASE IF EXISTS `{t}`"
        )))
        .execute(&mut c)
        .await
        .unwrap();
        let delta = delta.unwrap();
        assert!(schema.tables.contains("tabKT Customize"), "{schema:?}");
        assert!(
            schema.lines.iter().any(|l| l.contains("custom_x")),
            "{schema:?}"
        );
        // Tabel ber-DDL: semua baris berubah bentuk (kolom baru), sebelum dari pristine (1 baris), sesudah 2 baris.
        let kt = &delta.tables["tabKT Customize"];
        assert_eq!((kt.removed.len(), kt.added.len()), (1, 2), "{kt:?}");
        // Tabel tanpa DDL: lewat snapshot konsisten, hanya baris baru.
        let note = &delta.tables["tabNote"];
        assert_eq!((note.removed.len(), note.added.len()), (0, 1), "{note:?}");
    }

    /// K-M5-45 (d) (P3 handoff-s16): tabel yang di-ALTER lalu kembali ke skema pristine (ADD lalu DROP COLUMN dengan
    /// `ALGORITHM=COPY`, pola `write/customize/unique_orphan` tanpa langkah akhir) tidak ada di selisih skema, dan
    /// snapshot atasnya menjawab ERROR 1412 atau isi sekarang. "Sebelum" tabel yang isinya saat `begin` = pristine
    /// (checksum) kini dari pristine; tabel yang isinya saat `begin` berbeda dari pristine tetap lewat snapshot (tidak
    /// pernah isi pristine yang salah). DB sementara `<db>_k45p`/`<db>_k45t`; butuh `KARAT_TEST_SITES`, tanpa itu
    /// dilewati.
    #[tokio::test]
    async fn ddl_snapshot_tabel_kembali_ke_skema_pristine() {
        let Some(sites) = std::env::var_os("KARAT_TEST_SITES") else {
            eprintln!("dilewati: KARAT_TEST_SITES tidak diset");
            return;
        };
        let site = db::options_from_site(std::path::Path::new(&sites), "karat.localhost").unwrap();
        let base = db::database_name(&site).unwrap();
        let admin = match std::env::var("KARAT_TEST_ADMIN_DB") {
            Ok(url) => db::options_from_url(&url).unwrap(),
            Err(_) => db::options_from_url(&format!(
                "mysql://root:karat-oracle@{}:{}",
                site.get_host(),
                site.get_port()
            ))
            .unwrap(),
        };
        let (p, t) = (format!("{base}_k45p"), format!("{base}_k45t"));
        let exec = |sql: String| sqlx::raw_sql(sqlx::AssertSqlSafe(sql));
        let setup = format!(
            "DROP DATABASE IF EXISTS `{p}`; DROP DATABASE IF EXISTS `{t}`; CREATE DATABASE `{p}`; CREATE DATABASE `{t}`; \
             CREATE TABLE `{p}`.`tabKT Customize` (name varchar(140) PRIMARY KEY, title varchar(140)) ENGINE=InnoDB; \
             CREATE TABLE `{p}`.`tabNote` (name varchar(140) PRIMARY KEY) ENGINE=InnoDB; \
             INSERT INTO `{p}`.`tabKT Customize` VALUES ('a', 'A'); INSERT INTO `{p}`.`tabNote` VALUES ('n1'); \
             CREATE TABLE `{t}`.`tabKT Customize` LIKE `{p}`.`tabKT Customize`; CREATE TABLE `{t}`.`tabNote` LIKE `{p}`.`tabNote`; \
             INSERT INTO `{t}`.`tabKT Customize` SELECT * FROM `{p}`.`tabKT Customize`; \
             INSERT INTO `{t}`.`tabNote` SELECT * FROM `{p}`.`tabNote`"
        );
        // ADD lalu DROP COLUMN di antara `begin` dan `finish`: skema akhir = pristine. `ALGORITHM=COPY` membangun ulang
        // tabel (snapshot 1412 atau isi sekarang); `INSTANT` tidak (snapshot tetap benar).
        let alter_back = |alg: &str| {
            format!(
                "ALTER TABLE `{t}`.`tabKT Customize` ADD COLUMN custom_x int NOT NULL DEFAULT 0, ALGORITHM={alg}; \
                 INSERT INTO `{t}`.`tabKT Customize` (name, title) VALUES ('b', 'B'); \
                 ALTER TABLE `{t}`.`tabKT Customize` DROP COLUMN custom_x, ALGORITHM={alg}; \
                 INSERT INTO `{t}`.`tabNote` VALUES ('n2')"
            )
        };
        let topts = admin.clone().database(&t);
        let run = |extra_before: Option<String>, alter: String| {
            let (admin, topts, p, t, setup) = (
                admin.clone(),
                topts.clone(),
                p.clone(),
                t.clone(),
                setup.clone(),
            );
            async move {
                let mut c = db::connect(&admin).await.unwrap();
                exec(setup).execute(&mut c).await.unwrap();
                if let Some(sql) = extra_before {
                    exec(sql).execute(&mut c).await.unwrap();
                }
                let snap = DdlSnapshot::begin(&topts).await.unwrap();
                exec(alter).execute(&mut c).await.unwrap();
                let schema = SchemaDumpDiff.delta(&admin, &p, &t).await.unwrap();
                let mut after = db::connect(&topts).await.unwrap();
                let mut pristine = db::connect(&admin.clone().database(&p)).await.unwrap();
                let delta = snap.finish(&mut after, &mut pristine, &schema.tables).await;
                (schema, delta)
            }
        };
        let mut results = Vec::new();
        for _ in 0..3 {
            results.push(run(None, alter_back("COPY")).await);
        }
        // tabNote berbeda dari pristine saat `begin`: tetap lewat snapshot (n0 ada di "sebelum").
        let (_, note_snap) = run(
            Some(format!("INSERT INTO `{t}`.`tabNote` VALUES ('n0')")),
            alter_back("COPY"),
        )
        .await;
        // tabKT Customize berbeda dari pristine saat `begin` (ALTER INSTANT, snapshot benar): "sebelum" memuat `z`,
        // bukan isi pristine (yang akan memberi dua baris tambahan).
        let (_, kt_snap) = run(
            Some(format!(
                "INSERT INTO `{t}`.`tabKT Customize` VALUES ('z', 'Z')"
            )),
            alter_back("INSTANT"),
        )
        .await;
        let mut c = db::connect(&admin).await.unwrap();
        exec(format!(
            "DROP DATABASE IF EXISTS `{p}`; DROP DATABASE IF EXISTS `{t}`"
        ))
        .execute(&mut c)
        .await
        .unwrap();
        for (schema, delta) in results {
            assert!(schema.tables.is_empty(), "{schema:?}");
            let delta = delta.unwrap();
            for table in ["tabKT Customize", "tabNote"] {
                let d = &delta.tables[table];
                assert_eq!((d.removed.len(), d.added.len()), (0, 1), "{table}: {d:?}");
            }
        }
        let delta = note_snap.unwrap();
        for table in ["tabKT Customize", "tabNote"] {
            let d = &delta.tables[table];
            assert_eq!((d.removed.len(), d.added.len()), (0, 1), "{table}: {d:?}");
        }
        let kt = &kt_snap.unwrap().tables["tabKT Customize"];
        assert_eq!((kt.removed.len(), kt.added.len()), (0, 1), "{kt:?}");
    }

    #[test]
    fn pagar_oracle_hidup_mengenali_proyek_compose() {
        let side = |flush: CacheFlush, files: Option<FilesReset>, live: bool| ResetSide {
            db: "karat_m5s03_oe".into(),
            flush,
            files,
            live_oracle: live,
        };
        let fake: FakeReset = Arc::new(|_| Ok(()));
        // Pengosong cache lewat compose oracle = oracle hidup walau `live_oracle` salah.
        let compose = side(
            CacheFlush::OracleCompose("karat-oracle".into()),
            None,
            false,
        );
        assert!(
            live_oracle_fence(&compose, false)
                .unwrap_err()
                .starts_with("TIDAK-DIJALANKAN")
        );
        assert!(live_oracle_fence(&compose, true).is_ok());
        let files = side(
            CacheFlush::Fake(fake.clone()),
            Some(FilesReset::Oracle {
                project: "lain".into(),
                host: "oracle.localhost".into(),
                tar: "f.tar".into(),
            }),
            false,
        );
        assert!(live_oracle_fence(&files, false).is_err());
        // OE dan Karat: tidak terkena pagar.
        let oe = side(
            CacheFlush::OeRedis("127.0.0.1:19803".into()),
            Some(FilesReset::Local {
                site_dir: "/tmp/oe".into(),
                tar: "f.tar".into(),
            }),
            false,
        );
        assert!(live_oracle_fence(&oe, false).is_ok());
        assert!(
            live_oracle_fence(&side(CacheFlush::Fake(fake.clone()), None, true), false).is_err()
        );
        // DB tanpa awalan `karat_` = DB site oracle hidup (`fsrestore::is_live_oracle_db`, S2).
        let mut live_db = side(CacheFlush::Fake(fake), None, false);
        live_db.db = "_3e181f3821d6dfc2".into();
        assert!(live_oracle_fence(&live_db, false).is_err());
        assert!(live_oracle_fence(&live_db, true).is_ok());
    }

    #[tokio::test]
    async fn isolation_reset_resets_both_sides_before_login() {
        let n = Arc::new(AtomicU64::new(5));
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut opts = test_opts(None, None);
        opts.reset = Some(reset_setup(&n, &log, Ok(())));
        // Urutan antarsisi A lalu B (counter bersama berselang-seling) hanya pasti di jalur berurutan; O4 diuji di
        // `o4_reset_dulu_lalu_urutan_per_sisi` dan tests/runner_o4.rs.
        opts.serial_sides = true;
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            false,
            opts,
        )
        .await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        // Kedua sisi direset sebelum request pertama; counter bersama server uji lalu berselang-seling.
        let log = log.lock().unwrap().clone();
        assert_eq!(
            log[..4],
            ["reset-db 0", "reset-cache 0", "reset-db 1", "reset-cache 1"]
        );
        assert_eq!(log[4..], ["A POST 1", "B POST 2", "A POST 3", "B POST 4"]);
        assert_eq!(statuses(&r), [StepStatus::Fail, StepStatus::Fail]);
    }

    /// O4 (S3b): reset kedua sisi selesai sebelum request pertama; sesudahnya urutan request per sisi tetap (A1 sebelum
    /// A2, B1 sebelum B2), sedangkan urutan antarsisi bebas (counter bersama server uji tidak lagi pasti berselang-seling).
    #[tokio::test]
    async fn o4_reset_dulu_lalu_urutan_per_sisi() {
        let n = Arc::new(AtomicU64::new(5));
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut opts = test_opts(None, None);
        opts.reset = Some(reset_setup(&n, &log, Ok(())));
        let (runner, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            false,
            opts,
        )
        .await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        assert_eq!(runner.sides_mode(), SidesMode::Concurrent);
        assert_eq!(runner.harness_stats().concurrent_steps, 2);
        assert_eq!(runner.harness_stats().reset_count, 2);
        let log = log.lock().unwrap().clone();
        let mut resets = log[..4].to_vec();
        resets.sort();
        assert_eq!(
            resets,
            ["reset-cache 0", "reset-cache 1", "reset-db 0", "reset-db 1"]
        );
        for side in ["A", "B"] {
            let seen: Vec<&String> = log[4..].iter().filter(|l| l.starts_with(side)).collect();
            assert_eq!(seen.len(), 2, "{log:?}");
        }
        assert_eq!(log.len(), 8, "{log:?}");
    }

    /// Kunci laporan untuk membandingkan mode O4 dan berurutan: galat setup dan per langkah (nama, status, HTTP,
    /// baris).
    fn report_key(r: &ScenarioReport) -> Vec<String> {
        let mut out = vec![format!("setup {:?}", r.setup_error)];
        for s in &r.steps {
            out.push(format!(
                "{} {:?} {:?} {:?}",
                s.name, s.status, s.http, s.lines
            ));
        }
        out
    }

    /// O4 (S3b, docs/m5/ci.md 7.5 "korpus replay"): korpus skenario terhadap server tiruan deterministik (tanpa keadaan
    /// bersama antarsisi) menghasilkan laporan identik dalam mode serentak dan berurutan, termasuk langkah yang lulus,
    /// gagal, `deviation`, `ignore`, `unordered`, capture berantai, `HEAD`, dan galat bentuk.
    #[tokio::test]
    async fn o4_korpus_identik_serentak_dan_berurutan() {
        use StepStatus::{Deviation as D, Fail as F, Pass as P};
        let corpus: Vec<(Respond, Respond, &str, Vec<StepStatus>)> = vec![
            (
                echo(),
                echo(),
                r#"
name: read/o4/echo
as: Guest
steps:
  - name: a
    request: { method: GET, path: "/api/method/ping", query: { u: "${uniq}" } }
    capture: { t: body.target }
    expect_same: [status, body]
  - name: b
    request: { method: GET, path: "/api/method/x", query: { prev: "${t}" } }
    expect_same: [status, body]
"#,
                vec![P, P],
            ),
            (
                fixed(200, r#"{"message":{"a":1,"b":[3,1,2]}}"#, &[]),
                fixed(200, r#"{"message":{"a":2,"b":[1,2,3]}}"#, &[]),
                r#"
name: read/o4/beda
as: Guest
steps:
  - name: beda
    request: { method: GET, path: /api/method/x }
    expect_same: [status, body]
  - name: urut
    request: { method: GET, path: /api/method/x }
    unordered: [body.message.b]
    expect_same: [body.message.b]
  - name: abaikan
    request: { method: GET, path: /api/method/x }
    ignore: [{ path: body.message.a, deviation: DEV-1 }]
    expect_same: [body.message.a]
"#,
                vec![F, P, P],
            ),
            (
                fixed(
                    417,
                    r#"{"exc_type":"ValidationError","_server_messages":"[\"a\"]"}"#,
                    &[],
                ),
                fixed(
                    417,
                    r#"{"exc_type":"ValidationError","_server_messages":"[\"b\"]"}"#,
                    &[],
                ),
                r#"
name: read/o4/dev
as: Guest
steps:
  - name: dev
    request: { method: GET, path: /api/method/x }
    deviation: DEV-1
    expect_same: [status, body]
  - name: kepala
    request: { method: HEAD, path: /api/method/x }
    expect_same: [status]
"#,
                vec![D, P],
            ),
        ];
        for (a, b, yaml, want) in corpus {
            let mut keys = Vec::new();
            for serial in [false, true] {
                let mut opts = test_opts(None, None);
                opts.serial_sides = serial;
                let (runner, r) =
                    run_with(a.clone(), b.clone(), "read/o4/x", yaml, false, opts).await;
                assert_eq!(
                    runner.harness_stats().concurrent_steps,
                    if serial { 0 } else { r.steps.len() as u64 },
                    "{yaml}"
                );
                assert_eq!(statuses(&r), want, "serial={serial} {yaml}: {:#?}", r.steps);
                keys.push(report_key(&r));
            }
            assert_eq!(keys[0], keys[1], "{yaml}");
        }
    }

    /// O4 (S3b): self-check tetap berurutan walau `serial_sides` salah (satu oracle melayani kedua sisi).
    #[tokio::test]
    async fn o4_self_check_tetap_berurutan() {
        let (runner, r) = run_with(
            echo(),
            echo(),
            "read/o4/x",
            "name: read/o4/x\nas: Guest\nsteps:\n  - name: a\n    request: { method: GET, path: /api/method/x }\n    expect_same: [status, body]\n",
            true,
            test_opts(None, None),
        )
        .await;
        assert_eq!(runner.sides_mode(), SidesMode::SelfCheck);
        assert!(!runner.concurrent_sides());
        assert_eq!(runner.harness_stats().concurrent_steps, 0);
        assert_eq!(statuses(&r), [StepStatus::Pass]);
    }

    /// G2: reset menunggu antrean job oracle sampai `reset_jobs_settle`, bukan `jobs_settle` dbdiff. Antrean yang baru
    /// idle sesudah batas dbdiff tetap menghasilkan reset yang sah; antrean yang tidak pernah idle tetap gagal.
    #[tokio::test]
    async fn isolation_reset_waits_reset_jobs_settle() {
        let n = Arc::new(AtomicU64::new(5));
        let log = Arc::new(Mutex::new(Vec::new()));
        // Empat pembacaan pertama masih ada job (±800 ms dengan jeda 200 ms), sesudahnya idle.
        let calls = Arc::new(AtomicU64::new(0));
        let c = calls.clone();
        let jobs: FakeJobs = Arc::new(move || Ok(u64::from(c.fetch_add(1, SeqCst) < 4)));
        let mut opts = test_opts(None, Some(jobs));
        opts.reset = Some(reset_setup(&n, &log, Ok(())));
        opts.reset_jobs_settle = Duration::from_secs(10);
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            false,
            opts,
        )
        .await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        assert_eq!(log.lock().unwrap()[0], "reset-db 0");
        // Batas reset sama dengan batas dbdiff uji (200 ms): antrean yang sama gagal sebelum reset.
        let log2 = Arc::new(Mutex::new(Vec::new()));
        let calls = Arc::new(AtomicU64::new(0));
        let c = calls.clone();
        let jobs: FakeJobs = Arc::new(move || Ok(u64::from(c.fetch_add(1, SeqCst) < 4)));
        let mut opts = test_opts(None, Some(jobs));
        opts.reset = Some(reset_setup(&n, &log2, Ok(())));
        let (_, r) = run_with(
            counter_server("A", n.clone(), log2.clone()),
            counter_server("B", n.clone(), log2.clone()),
            "write/naming/x",
            RESET_YAML,
            false,
            opts,
        )
        .await;
        let e = r.setup_error.unwrap_or_default();
        assert!(
            e.contains("belum idle saat batas waktu habis (1 job)"),
            "{e}"
        );
        assert!(log2.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn isolation_reset_self_check_runs_sides_sequentially() {
        // Self-check: reset, semua langkah sisi A, reset, semua langkah sisi B, lalu bandingkan rekaman.
        // Counter direset di antara fase sehingga kedua sisi melihat KT-0001, KT-0002 (lulus).
        let n = Arc::new(AtomicU64::new(5));
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut opts = test_opts(None, None);
        opts.reset = Some(reset_setup(&n, &log, Err("tidak dipakai self-check")));
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            true,
            opts,
        )
        .await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        assert_eq!(
            statuses(&r),
            [StepStatus::Pass, StepStatus::Pass],
            "{:?}",
            r.steps
        );
        assert_eq!(
            *log.lock().unwrap(),
            [
                "reset-db 0",
                "reset-cache 0",
                "A POST 1",
                "A POST 2",
                "reset-db 0",
                "reset-cache 0",
                "B POST 1",
                "B POST 2",
            ]
        );
    }

    /// Selisih dbdiff tiruan: satu baris `tabKT Series` per sisi dengan nama dan `title` tertentu.
    fn delta_of(rows: [(&'static str, &'static str); 2]) -> FakeDelta {
        Arc::new(move |i| {
            let (name, title) = rows[i];
            let mut d = Delta::default();
            d.tables.insert(
                "tabKT Series".into(),
                dbdiff::TableDelta {
                    removed: Vec::new(),
                    added: vec![drow(&[
                        ("name", Some(name)),
                        ("title", Some(title)),
                        ("creation", Some("2026-12-08 10:00:00.000000")),
                    ])],
                },
            );
            Ok(d)
        })
    }

    #[tokio::test]
    async fn dbdiff_compares_scenario_deltas() {
        let yaml = r#"
name: write/insert/x
milestone: M3
steps:
  - name: a
    request: { method: GET, path: /x }
    expect_same: [status]
"#;
        let run = |delta: FakeDelta, policy: DbDiffPolicy, rel: &'static str| {
            let mut opts = test_opts(None, None);
            opts.db_diff = policy;
            opts.fake_delta = Some(delta);
            async move { run_with(echo(), echo(), rel, yaml, false, opts).await.1 }
        };
        // Selisih sama di kedua sisi: lulus.
        let r = run(
            delta_of([("KT-0003", "e2e-a"), ("KT-0003", "e2e-a")]),
            DbDiffPolicy::Auto,
            "write/insert/x",
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass, StepStatus::Pass]);
        assert_eq!(r.steps[1].name, DBDIFF_STEP);
        // Berbeda: langkah dbdiff gagal dan menyebut tabelnya.
        let r = run(
            delta_of([("KT-0003", "e2e-a"), ("KT-0003", "e2e-b")]),
            DbDiffPolicy::Auto,
            "write/insert/x",
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass, StepStatus::Fail]);
        let text = r.steps[1].lines.join("\n");
        assert!(text.contains("tabKT Series"), "{text}");
        // Bukan write/** dan kebijakan auto: tidak ada langkah dbdiff; `all` menyalakannya.
        let r = run(
            delta_of([("KT-0003", "e2e-a"), ("KT-0003", "e2e-b")]),
            DbDiffPolicy::Auto,
            "read/x",
        )
        .await;
        assert_eq!(r.steps.len(), 1);
        let r = run(
            delta_of([("KT-0003", "e2e-a"), ("KT-0003", "e2e-b")]),
            DbDiffPolicy::All,
            "read/x",
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass, StepStatus::Fail]);
        // Self-check shared tidak menjalankan dbdiff.
        let mut opts = test_opts(None, None);
        opts.db_diff = DbDiffPolicy::All;
        opts.fake_delta = Some(delta_of([("a", "x"), ("b", "y")]));
        let (_, r) = run_with(echo(), echo(), "write/insert/x", yaml, true, opts).await;
        assert_eq!(r.steps.len(), 1);
    }

    #[tokio::test]
    async fn dbdiff_error_on_one_side_fails() {
        let yaml = r#"
name: write/insert/x
milestone: M3
steps:
  - name: a
    request: { method: GET, path: /x }
    expect_same: [status]
"#;
        let mut opts = test_opts(None, None);
        opts.db_diff = DbDiffPolicy::Auto;
        opts.fake_delta = Some(Arc::new(|i| {
            if i == 1 {
                Err("koneksi ditolak".into())
            } else {
                Ok(Delta::default())
            }
        }));
        let (_, r) = run_with(echo(), echo(), "write/insert/x", yaml, false, opts).await;
        assert_eq!(statuses(&r), [StepStatus::Pass, StepStatus::Fail]);
        assert_eq!(r.steps[1].lines, ["dbdiff di karat: koneksi ditolak"]);
    }

    #[tokio::test]
    async fn child_rows_order_does_not_depend_on_hash_names() {
        let yaml = r#"
name: write/child/x
milestone: M3
steps:
  - name: a
    request: { method: GET, path: /x }
    expect_same: [status]
    db_check: [{ table: tabKT Child, where: "parent = 'KTP-1'" }]
"#;
        let c = "2026-12-08 10:00:00.000001";
        let db: FakeDb = Arc::new(move |side, _, _| {
            let names = if side == 0 {
                ["a0000aaaa1", "b0000bbbb2"]
            } else {
                ["d0000dddd4", "c0000cccc3"]
            };
            // Urutan SQL `name` berbeda per sisi; idx ganda.
            Ok(vec![
                drow(&[
                    ("name", Some(names[0])),
                    ("creation", Some(c)),
                    ("idx", Some("1")),
                    ("qty", Some("2")),
                ]),
                drow(&[
                    ("name", Some(names[1])),
                    ("creation", Some(c)),
                    ("idx", Some("1")),
                    ("qty", Some("1")),
                ]),
            ])
        });
        let (_, r) = run_with(
            echo(),
            echo(),
            "write/child/x",
            yaml,
            false,
            test_opts(Some(db), None),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
    }

    /// v1 Tier B (K6b ADR 0002): pesan MariaDB 1064 memuat teks SQL klien.
    const ORACLE_1064: &str = r#"{"exception":"MySQLdb.ProgrammingError: (1064, \"You have an error in your SQL syntax; near 'REGEX x' at line 1\")","exc_type":"ProgrammingError","exc":"[\"Traceback\"]"}"#;
    const KARAT_1064: &str = r#"{"exception":"MySQLdb.ProgrammingError: (1064, \"You have an error in your SQL syntax; near 'REGEXP ?' at line 1\")","exc_type":"ProgrammingError","exc":"[\"x\"]"}"#;
    const KARAT_1054: &str = r#"{"exception":"MySQLdb.OperationalError: (1054, \"Unknown column 'x' in 'WHERE'\")","exc_type":"ProgrammingError","exc":"[\"x\"]"}"#;

    const TIER_B: &str = r#"
name: read/x
steps:
  - name: regex
    request: { method: GET, path: /api/method/frappe.client.get_list }
    expect_same: [error_shape, body, raw]
    deviation: DEV-23
"#;

    fn fixed(
        status: u16,
        body: &'static str,
        extra: &'static [(&'static str, &'static str)],
    ) -> Respond {
        std::sync::Arc::new(move |_: &str, _: &str| json_resp(status, body, extra))
    }

    #[tokio::test]
    async fn deviation_excuses_text_but_not_error_shape() {
        // Teks Tier B berbeda, bentuk sama: DEV.
        let r = run_pair(
            fixed(500, ORACLE_1064, &[]),
            fixed(500, KARAT_1064, &[]),
            TIER_B,
            false,
        )
        .await;
        let st = &r.steps[0];
        assert_eq!(st.status, StepStatus::Deviation, "{:?}", st.lines);
        assert!(st.lines.iter().any(|l| l.starts_with("body.exception")));
        assert!(!r.failed());
        // Kelas di exception berbeda: error_shape berbeda, deviasi tidak memaafkan.
        let r = run_pair(
            fixed(500, ORACLE_1064, &[]),
            fixed(500, KARAT_1054, &[]),
            TIER_B,
            false,
        )
        .await;
        let st = &r.steps[0];
        assert_eq!(st.status, StepStatus::Fail, "{:?}", st.lines);
        assert!(
            st.lines
                .iter()
                .any(|l| l.contains("error_shape.exception: oracle=\"MySQLdb.ProgrammingError\"")),
            "{:?}",
            st.lines
        );
        // Status berbeda juga terlihat di error_shape.
        let r = run_pair(
            fixed(500, ORACLE_1064, &[]),
            fixed(417, ORACLE_1064, &[]),
            TIER_B,
            false,
        )
        .await;
        assert_eq!(r.steps[0].status, StepStatus::Fail);
    }

    #[tokio::test]
    async fn self_check_does_not_excuse_deviation() {
        let r = run_pair(
            fixed(500, ORACLE_1064, &[]),
            fixed(500, KARAT_1064, &[]),
            TIER_B,
            true,
        )
        .await;
        assert_eq!(r.steps[0].status, StepStatus::Fail);
        assert!(r.failed());
        let same = run_pair(
            fixed(500, ORACLE_1064, &[]),
            fixed(500, ORACLE_1064, &[]),
            TIER_B,
            true,
        )
        .await;
        assert_eq!(
            same.steps[0].status,
            StepStatus::Pass,
            "{:?}",
            same.steps[0].lines
        );
    }

    /// RULE2-0/RULE2-2 (review M2): `added` v2 meta hanya dari worker oracle yang baru membangun FormMeta. Dengan
    /// `deviation` self-check gagal dan selisih lain ikut dimaafkan; `ignore` membuang key itu saja di semua mode.
    #[tokio::test]
    async fn ignore_strips_key_in_all_modes_and_keeps_rest_strict() {
        const WITH_ADDED: &str = r#"{"data":{"name":"User","links":[{"link_doctype":"Contact","added":false,"group":"P"}]}}"#;
        const WITHOUT: &str =
            r#"{"data":{"name":"User","links":[{"link_doctype":"Contact","group":"P"}]}}"#;
        const OTHER: &str =
            r#"{"data":{"name":"User","links":[{"link_doctype":"Kontak","group":"P"}]}}"#;
        const SPACED: &str =
            r#"{"data": {"name":"User","links":[{"link_doctype":"Contact","group":"P"}]}}"#;
        let ignore = r#"
name: read/x
steps:
  - name: v2 meta
    request: { method: GET, path: /api/v2/doctype/User/meta }
    expect_same: [status, body, raw]
    ignore: [{ path: "body.data.links[*].added", deviation: DEV-22 }]
"#;
        let deviation = r#"
name: read/x
steps:
  - name: v2 meta
    request: { method: GET, path: /api/v2/doctype/User/meta }
    expect_same: [status, body, raw]
    deviation: DEV-22
"#;
        // Self-check (oracle#1 dengan `added`, oracle#2 tanpa): deviation gagal, ignore lulus.
        let r = run_pair(
            fixed(200, WITH_ADDED, &[]),
            fixed(200, WITHOUT, &[]),
            deviation,
            true,
        )
        .await;
        assert_eq!(r.steps[0].status, StepStatus::Fail);
        for self_check in [true, false] {
            let r = run_pair(
                fixed(200, WITH_ADDED, &[]),
                fixed(200, WITHOUT, &[]),
                ignore,
                self_check,
            )
            .await;
            assert_eq!(
                r.steps[0].status,
                StepStatus::Pass,
                "{:?}",
                r.steps[0].lines
            );
        }
        // Selisih lain: deviation memaafkannya (DEV), ignore tidak (FAIL), di body maupun hanya di raw.
        let r = run_pair(
            fixed(200, WITH_ADDED, &[]),
            fixed(200, OTHER, &[]),
            deviation,
            false,
        )
        .await;
        assert_eq!(r.steps[0].status, StepStatus::Deviation);
        for other in [OTHER, SPACED] {
            let r = run_pair(
                fixed(200, WITH_ADDED, &[]),
                fixed(200, other, &[]),
                ignore,
                false,
            )
            .await;
            assert_eq!(r.steps[0].status, StepStatus::Fail, "{other}");
            assert!(r.failed());
        }
    }

    #[tokio::test]
    async fn unordered_keys_allow_and_head_end_to_end() {
        let yaml = r#"
name: read/x
steps:
  - name: v2 bintang
    request: { method: GET, path: /api/v2/document/KT Simple }
    expect_same: [status, body, "body.data[0].$keys"]
    unordered_keys: ["body.data[*]"]
  - name: tanpa unordered_keys
    request: { method: GET, path: /api/v2/document/KT Simple }
    expect_same: [body]
  - name: lupa [*]
    request: { method: GET, path: /api/v2/document/KT Simple }
    expect_same: [status]
    unordered_keys: [body.data]
    deviation: DEV-14
  - name: 405
    request: { method: POST, path: /api/v2/doctype/KT Simple/meta }
    expect_same: [status, headers.allow]
  - name: head
    request: { method: HEAD, path: /api/v2/document/KT Simple }
    expect_same: [status, headers.content-length, headers.content-type]
"#;
        let a: Respond = std::sync::Arc::new(|m: &str, _: &str| match m {
            "POST" => json_resp(405, "", &[("Allow", "GET, HEAD")]),
            _ => json_resp(
                200,
                r#"{"data":[{"name":"kt-simple-seed-1","title":"Alpha","qty":1}]}"#,
                &[],
            ),
        });
        let b: Respond = std::sync::Arc::new(|m: &str, _: &str| match m {
            "POST" => json_resp(405, "", &[("Allow", "HEAD, GET")]),
            _ => json_resp(
                200,
                r#"{"data":[{"qty":1,"name":"kt-simple-seed-1","title":"Alpha"}]}"#,
                &[],
            ),
        });
        let r = run_pair(a, b, yaml, false).await;
        let st: Vec<_> = r.steps.iter().map(|s| s.status).collect();
        assert_eq!(
            st,
            [
                StepStatus::Pass,
                StepStatus::Fail,
                StepStatus::Fail,
                StepStatus::Pass,
                StepStatus::Pass
            ],
            "{:#?}",
            r.steps
        );
        assert!(r.steps[1].lines[0].contains("urutan key berbeda"));
        // Salah tulis path tidak dimaafkan deviasi.
        assert!(
            r.steps[2].lines[0].contains("maksudnya `body.data[*]`"),
            "{:?}",
            r.steps[2].lines
        );
    }

    #[tokio::test]
    async fn listdir_order_end_to_end() {
        let yaml = r#"
name: read/x
steps:
  - name: __templates beda urutan
    request: { method: GET, path: /t }
    expect_same: [status, body, raw]
    listdir_order: [{ path: "body.docs[0].__templates", form: keys, source: "desk/form/meta.py:FormMeta.add_html_templates" }]
  - name: tanpa listdir_order
    request: { method: GET, path: /t }
    expect_same: [body, raw]
  - name: satu template hilang
    request: { method: GET, path: /hilang }
    expect_same: [body, raw]
    listdir_order: [{ path: "body.docs[0].__templates", form: keys, source: "desk/form/meta.py:FormMeta.add_html_templates" }]
  - name: script page
    request: { method: GET, path: /s }
    expect_same: [body, raw]
    listdir_order: [{ path: "body.docs[0].script", form: js_templates, source: "core/doctype/page/page.py:Page.load_assets" }]
  - name: bentuk salah tidak dimaafkan deviasi
    request: { method: GET, path: /t }
    expect_same: [status]
    listdir_order: [{ path: "body.docs[0].name", form: keys, source: "desk/form/meta.py:FormMeta.add_html_templates" }]
    deviation: DEV-14
"#;
        let t = |order: &[&str]| {
            let m: Vec<String> = order
                .iter()
                .map(|k| format!("\"{k}\":\"<p>{k}</p>\""))
                .collect();
            format!(
                "{{\"docs\":[{{\"name\":\"Audit Trail\",\"__templates\":{{{}}}}}]}}",
                m.join(",")
            )
        };
        let s = |order: &[&str]| {
            let mut script = String::new();
            for k in order {
                script.push_str(&format!("frappe.templates[\"{k}\"] = '<p>{k}</p>';\n"));
            }
            script.push_str("frappe.pages[\"p\"].on_page_load = 1;");
            serde_json::json!({ "docs": [{ "name": "p", "script": script }] }).to_string()
        };
        let (ta, tb) = (t(&["audit_trail", "rows"]), t(&["rows", "audit_trail"]));
        let (ha, hb) = (t(&["audit_trail", "rows"]), t(&["rows"]));
        let (sa, sb) = (s(&["c", "a", "b"]), s(&["b", "c", "a"]));
        let a: Respond = std::sync::Arc::new(move |_: &str, p: &str| match p {
            "/hilang" => json_resp(200, &ha, &[]),
            "/s" => json_resp(200, &sa, &[]),
            _ => json_resp(200, &ta, &[]),
        });
        let b: Respond = std::sync::Arc::new(move |_: &str, p: &str| match p {
            "/hilang" => json_resp(200, &hb, &[]),
            "/s" => json_resp(200, &sb, &[]),
            _ => json_resp(200, &tb, &[]),
        });
        let r = run_pair(a, b, yaml, false).await;
        let st: Vec<_> = r.steps.iter().map(|s| s.status).collect();
        assert_eq!(
            st,
            [
                StepStatus::Pass,
                StepStatus::Fail,
                StepStatus::Fail,
                StepStatus::Pass,
                StepStatus::Fail
            ],
            "{:#?}",
            r.steps
        );
        assert!(r.steps[1].lines[0].contains("urutan key berbeda"));
        assert!(
            r.steps[2].lines.iter().any(|l| l.contains("audit_trail")),
            "{:?}",
            r.steps[2].lines
        );
        assert!(
            r.steps[4].lines[0].contains("bukan objek"),
            "{:?}",
            r.steps[4].lines
        );
    }

    #[test]
    fn failed_report_flags() {
        let mut r = ScenarioReport {
            name: "x".into(),
            path: PathBuf::new(),
            user: "Guest".into(),
            milestone: "M1".into(),
            generated: false,
            setup_error: None,
            steps: vec![StepReport {
                name: "a".into(),
                status: StepStatus::Deviation,
                http: None,
                deviation: Some("DEV-1".into()),
                lines: vec!["x".into()],
            }],
        };
        assert!(!r.failed());
        r.steps[0].status = StepStatus::Fail;
        assert!(r.failed());
    }

    /// Desidetik Unix saat ini (`int(time.time() * 10)`).
    fn now_ds() -> i64 {
        let t = std::time::SystemTime::now();
        crate::normalize::ReqWindow::from_times(t, t).start_ds
    }

    /// `frappe/model/naming.py: _get_timestamp_prefix` (tanpa `request_part`) untuk desidetik `ds`.
    fn ts_prefix(ds: i64) -> String {
        const B32HEX: &[u8; 32] = b"0123456789abcdefghijklmnopqrstuv";
        [10, 5, 0]
            .iter()
            .map(|sh| char::from(B32HEX[usize::try_from((ds >> sh) & 31).unwrap()]))
            .collect()
    }

    /// Insert gagal (`frappe.client.insert`) yang mencetak nama hash hanya di teks exception, dengan bagian acak huruf
    /// semua. Awalan: `None` = jam saat request ditangani (nama buatan request itu), `Some(p)` = awalan tetap.
    ///
    /// Setiap request memakai bagian acak berikutnya dari `suffixes` (berputar), seperti
    /// `frappe/model/naming.py:make_autoname` ("hash") yang mengacak ulang per dokumen. Bagian acak yang sama di dua
    /// request berturut-turut membuat nama langkah 2 identik dengan nama langkah 1 bila keduanya jatuh di desidetik
    /// yang sama di satu sisi saja, sehingga sisi itu memakai pemetaan langkah 1 dan sisi lain nama baru (flake G4-fix
    /// isu terbuka 1, bukan perilaku oracle).
    fn mandatory_named(prefix: Option<String>, suffixes: &'static [&'static str]) -> Respond {
        let calls = Arc::new(AtomicU64::new(0));
        std::sync::Arc::new(move |_: &str, _: &str| {
            let p = prefix.clone().unwrap_or_else(|| ts_prefix(now_ds()));
            let i = usize::try_from(calls.fetch_add(1, SeqCst)).unwrap() % suffixes.len();
            let name = format!("{p}{}", suffixes[i]);
            let body = json!({"exception": format!("frappe.exceptions.MandatoryError: [KT Validate, {name}]: item"),
                              "exc_type": "MandatoryError"})
            .to_string();
            json_resp(417, &body, &[])
        })
    }

    const MANDATORY_TEXT: &str = r#"
name: write/harness/hash_text
milestone: M3
steps:
  - name: insert gagal, nama hanya di teks
    request: { method: POST, path: /api/method/frappe.client.insert, json: { doc: { doctype: KT Validate } } }
    expect_same: [status, body.exception]
  - name: insert gagal lagi
    request: { method: POST, path: /api/method/frappe.client.insert, json: { doc: { doctype: KT Validate } } }
    expect_same: [status, body.exception]
"#;

    #[tokio::test]
    async fn window_request_bukti_awalan_waktu_nama_hash() {
        // K29 (G5-INT-2): nama yang dibuat selama request (awalan = jam saat itu) dikenali walau bagian acaknya huruf
        // semua di kedua sisi; `8e7d349` `write/validate/mandatory` langkah 8.
        let r = run_pair(
            mandatory_named(None, &["vcetbic", "qhnkdpa"]),
            mandatory_named(None, &["cksvobd", "tgmuelr"]),
            MANDATORY_TEXT,
            false,
        )
        .await;
        assert_eq!(
            statuses(&r),
            [StepStatus::Pass, StepStatus::Pass],
            "{:?}",
            r.steps
        );
        // Kontrol negatif: awalan huruf semua yang tetap, 200-3000 detik dari sekarang (bukan nama buatan request itu),
        // tetap dibandingkan literal.
        let now = now_ds();
        let far = (2_000..30_000)
            .map(|d| ts_prefix(now + d))
            .find(|p| p.bytes().all(|c| c.is_ascii_lowercase()))
            .unwrap();
        let r = run_pair(
            mandatory_named(Some(far.clone()), &["vcetbic", "qhnkdpa"]),
            mandatory_named(Some(far), &["cksvobd", "tgmuelr"]),
            MANDATORY_TEXT,
            false,
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail, StepStatus::Fail]);
    }

    #[tokio::test]
    async fn send_mencatat_jendela_request() {
        let handled = Arc::new(Mutex::new(Vec::new()));
        let h = handled.clone();
        let url = fake_server(std::sync::Arc::new(move |_: &str, _: &str| {
            if let Ok(mut v) = h.lock() {
                v.push(now_ds());
            }
            json_resp(200, "{}", &[])
        }))
        .await;
        let target = Target::new("x", &url, "x.localhost").unwrap();
        let req = HttpRequest {
            method: "GET".into(),
            target: "/".into(),
            headers: vec![],
            body: vec![],
        };
        let resp = send(&target, &req, Duration::from_secs(10)).await.unwrap();
        let w = resp.window.unwrap();
        let at = handled.lock().unwrap()[0];
        assert!(w.start_ds <= at && at <= w.end_ds, "{w:?} {at}");
    }

    /// H5: log Karat palsu (baris tracing JSON) ditulis server sisi B; skenario di bawah dan di atas gerbang.
    #[tokio::test]
    async fn atribusi_log_d4_per_langkah_dan_gerbang() {
        const D4: &str = r#"{"level":"ERROR","fields":{"message":"exception","error":"NotImplementedError: Karat M1: tiruan","path":"/api/method/d4"},"span":{"method":"GET","path":"/api/method/d4"}}"#;
        let dir = std::env::temp_dir().join(format!(
            "karat-runner-log-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("karat-serve.log");
        std::fs::write(&log, format!("{D4}\n")).unwrap();
        let karat: Respond = {
            let log = log.clone();
            Arc::new(move |_: &str, target: &str| {
                let append = |line: String| {
                    use std::io::Write;
                    let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
                    writeln!(f, "{line}").unwrap();
                };
                if target.starts_with("/api/method/d4") {
                    append(D4.to_owned());
                    append(r#"{"level":"INFO","fields":{"message":"selesai"}}"#.to_owned());
                }
                if target.starts_with("/api/method/later") {
                    // Efek asinkron (job after-commit): muncul setelah respons, ditangkap jeda akhir.
                    let log = log.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(50));
                        use std::io::Write;
                        let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
                        writeln!(f, "{}", D4.replace("tiruan", "lambat")).unwrap();
                    });
                }
                json_resp(200, r#"{"message":"ok"}"#, &[])
            })
        };
        let yaml = |ms: &str| {
            format!(
                "name: read/harness/log\nmilestone: {ms}\nsteps:\n  - name: bersih\n    request: {{ method: GET, path: /api/method/ok }}\n    expect_same: [status, body]\n  - name: stub\n    request: {{ method: GET, path: /api/method/d4 }}\n    expect_same: [status, body]\n  - name: lambat\n    request: {{ method: GET, path: /api/method/later }}\n    expect_same: [status, body]\n"
            )
        };
        let run = |ms: &'static str, gate: Option<u32>| {
            let karat = karat.clone();
            let log = log.clone();
            let yaml = yaml(ms);
            async move {
                let mut opts = test_opts(None, None);
                opts.karat_log = Some(KaratLog {
                    path: log,
                    gate,
                    barrier: false,
                });
                run_with(
                    fixed(200, r#"{"message":"ok"}"#, &[]),
                    karat,
                    "read/harness/log",
                    &yaml,
                    false,
                    opts,
                )
                .await
                .1
            }
        };
        // Bergerbang, gerbang M4: tegas.
        let r = run("M3", Some(4)).await;
        assert_eq!(
            statuses(&r),
            [StepStatus::Pass, StepStatus::Fail, StepStatus::Fail],
            "{:#?}",
            r.steps
        );
        assert!(
            r.steps[0].lines.is_empty(),
            "baris sebelum skenario tidak ikut"
        );
        assert_eq!(r.steps[1].lines.len(), 1, "{:?}", r.steps[1].lines);
        assert_eq!(
            r.steps[1].lines[0],
            "GAGAL D4-LOG: GET /api/method/d4: NotImplementedError: Karat M1: tiruan"
        );
        assert!(
            r.steps[2].lines[0].starts_with("GAGAL D4-LOG [sesudah langkah]: ")
                && r.steps[2].lines[0].ends_with("Karat M1: lambat"),
            "{:?}",
            r.steps[2].lines
        );
        // Di atas gerbang M4: hanya laporan.
        let r = run("M5", Some(4)).await;
        assert_eq!(statuses(&r), [StepStatus::Pass; 3], "{:#?}", r.steps);
        assert!(r.steps[1].lines[0].starts_with("D4-LOG (laporan): GET /api/method/d4"));
        // Gerbang M3: laporan walau bergerbang.
        let r = run("M3", Some(3)).await;
        assert_eq!(statuses(&r), [StepStatus::Pass; 3]);
        assert_eq!(crate::logattr::count_lines(&r.steps), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// O4 (S3b, uji negatif atribusi H5): baris D-4 yang ditulis sisi Karat selama sisi oracle masih menjawab (oracle
    /// ditahan 300 ms di langkah yang sama) tetap milik langkah itu, bukan langkah sesudahnya, karena batas langkah tetap
    /// serial; laporan identik dengan mode berurutan. Runtime multi-thread supaya penahan server tiruan tidak menahan
    /// sisi lain.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn o4_atribusi_log_d4_saat_sisi_lain_lambat() {
        const D4: &str = r#"{"level":"ERROR","fields":{"message":"exception","error":"NotImplementedError: Karat M1: o4","path":"/api/method/stub"},"span":{"method":"GET","path":"/api/method/stub"}}"#;
        let dir = std::env::temp_dir().join(format!(
            "karat-runner-o4log-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("karat-serve.log");
        std::fs::write(&log, "").unwrap();
        let karat: Respond = {
            let log = log.clone();
            Arc::new(move |_: &str, target: &str| {
                if target.starts_with("/api/method/stub") {
                    use std::io::Write;
                    let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
                    writeln!(f, "{D4}").unwrap();
                }
                json_resp(200, r#"{"message":"ok"}"#, &[])
            })
        };
        let oracle: Respond = Arc::new(|_: &str, target: &str| {
            if target.starts_with("/api/method/stub") {
                std::thread::sleep(Duration::from_millis(300));
            }
            json_resp(200, r#"{"message":"ok"}"#, &[])
        });
        let yaml = "name: read/harness/o4log\nmilestone: M3\nsteps:\n  - name: bersih\n    request: { method: GET, path: /api/method/ok }\n    expect_same: [status, body]\n  - name: stub\n    request: { method: GET, path: /api/method/stub }\n    expect_same: [status, body]\n  - name: sesudah\n    request: { method: GET, path: /api/method/ok }\n    expect_same: [status, body]\n";
        let mut keys = Vec::new();
        for serial in [false, true] {
            let mut opts = test_opts(None, None);
            opts.serial_sides = serial;
            opts.karat_log = Some(KaratLog {
                path: log.clone(),
                gate: Some(4),
                barrier: false,
            });
            let (runner, r) = run_with(
                oracle.clone(),
                karat.clone(),
                "read/harness/o4log",
                yaml,
                false,
                opts,
            )
            .await;
            assert_eq!(runner.concurrent_sides(), !serial);
            assert_eq!(
                statuses(&r),
                [StepStatus::Pass, StepStatus::Fail, StepStatus::Pass],
                "serial={serial}: {:#?}",
                r.steps
            );
            assert_eq!(
                r.steps[1].lines,
                ["GAGAL D4-LOG: GET /api/method/stub: NotImplementedError: Karat M1: o4"]
            );
            assert!(r.steps[2].lines.is_empty(), "{:?}", r.steps[2].lines);
            keys.push(report_key(&r));
        }
        assert_eq!(keys[0], keys[1]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Karat tiruan O5 (K-M5-58) yang menulis log JSON seperti `karat serve`: `later` menulis baris D-4 500 ms sesudah
    /// respons dari task terdaftar (pola after-response, dihitung `tasks`), `enqueue` menulis baris D-4 400 ms sesudah
    /// respons dari "worker" (tidak dihitung `tasks`, terlihat di antrean `jobs`), `slow` menjawab sesudah 600 ms, dan
    /// `ping` ber-header penanda menunggu `tasks` nol lalu menulis baris penanda (mode `barrier`: `None` = server tanpa
    /// penanda, `Some(idle)` = nilai `idle` yang ditulis).
    struct O5Karat {
        log: PathBuf,
        tasks: Arc<AtomicU64>,
        jobs: Arc<AtomicU64>,
        barrier: Option<bool>,
    }

    const O5_D4: &str = r#"{"level":"ERROR","fields":{"message":"exception","error":"NotImplementedError: Karat M1: NAMA","path":"/api/method/x"},"span":{"method":"GET","path":"/api/method/x"}}"#;

    fn o5_append(log: &std::path::Path, line: &str) {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).open(log).unwrap();
        writeln!(f, "{line}").unwrap();
    }

    impl O5Karat {
        fn respond(self) -> RespondHead {
            let me = Arc::new(self);
            Arc::new(move |_: &str, target: &str, head: &str| {
                let late = |name: &'static str, ms: u64, counter: &Arc<AtomicU64>| {
                    counter.fetch_add(1, SeqCst);
                    let (log, counter) = (me.log.clone(), counter.clone());
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(ms));
                        o5_append(&log, &O5_D4.replace("NAMA", name));
                        counter.fetch_sub(1, SeqCst);
                    });
                };
                if target.starts_with("/api/method/later") {
                    late("lambat", 500, &me.tasks);
                } else if target.starts_with("/api/method/enqueue") {
                    late("job", 400, &me.jobs);
                } else if target.starts_with("/api/method/slow") {
                    std::thread::sleep(Duration::from_millis(600));
                } else if target.starts_with(crate::logattr::BARRIER_PATH)
                    && let Some(want_idle) = me.barrier
                    && let Some(id) = head.lines().find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case(crate::logattr::BARRIER_HEADER)
                            .then(|| v.trim().to_owned())
                    })
                {
                    let until = Instant::now() + Duration::from_secs(5);
                    while me.tasks.load(SeqCst) > 0 && Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    o5_append(
                        &me.log,
                        &format!(
                            r#"{{"level":"INFO","fields":{{"message":"penghalang log","log_barrier":"{id}","idle":{want_idle},"pending":{}}},"target":"karat_http::log_barrier","span":{{"method":"GET","path":"/api/method/ping","name":"request"}}}}"#,
                            u64::from(!want_idle)
                        ),
                    );
                }
                json_resp(200, r#"{"message":"ok"}"#, &[])
            })
        }
    }

    /// Dua skenario berurutan dengan satu `Runner` (oracle tiruan selalu 200) terhadap Karat tiruan `karat`.
    async fn o5_run(
        karat: RespondHead,
        opts: Options,
        scenarios: &[(&str, &str)],
    ) -> (Runner, Vec<ScenarioReport>) {
        let ua = fake_server(fixed(200, r#"{"message":"ok"}"#, &[])).await;
        let ub = fake_server_head(karat).await;
        let cfg = Config {
            a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
            b: Target::new("karat", &ub, "karat.localhost").unwrap(),
            a_db: None,
            b_db: None,
            dump_dir: None,
            run_id: "1765180000".into(),
            timeout: Duration::from_secs(10),
            self_check: false,
        };
        let mut r = Runner::with_options(cfg, opts);
        let mut reps = Vec::new();
        for (rel, yaml) in scenarios {
            let l = Loaded {
                path: PathBuf::from(format!("scenarios/{rel}.yaml")),
                rel: (*rel).into(),
                scenario: serde_yaml_ng::from_str(yaml).unwrap(),
                generated: false,
            };
            reps.push(r.run(&l).await);
        }
        (r, reps)
    }

    fn o5_log_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "karat-runner-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("karat-serve.log"), "").unwrap();
        dir
    }

    const O5_SC1: &str = "name: read/harness/o5a\nmilestone: M3\nsteps:\n  - name: bersih\n    request: { method: GET, path: /api/method/ok }\n    expect_same: [status, body]\n  - name: pemicu\n    request: { method: GET, path: /api/method/PEMICU }\n    expect_same: [status, body]\n";
    const O5_SC2: &str = "name: read/harness/o5b\nmilestone: M3\nsteps:\n  - name: lama\n    request: { method: GET, path: /api/method/slow }\n    expect_same: [status, body]\n  - name: bersih\n    request: { method: GET, path: /api/method/ok }\n    expect_same: [status, body]\n";

    fn o5_opts(log: &std::path::Path, barrier: bool, jobs: Arc<AtomicU64>) -> Options {
        let mut opts = test_opts(None, None);
        opts.karat_log = Some(KaratLog {
            path: log.to_path_buf(),
            gate: Some(4),
            barrier,
        });
        opts.karat_jobs = Arc::new(FakeKaratJobs(Arc::new(move || Ok(jobs.load(SeqCst)))));
        opts.jobs_settle = Duration::from_secs(5);
        opts
    }

    /// O5 uji negatif wajib (K-M5-58): baris D-4 yang ditulis terlambat sesudah respons terakhir skenario, oleh task
    /// sesudah respons (500 ms) atau oleh worker (400 ms, terlihat di antrean job Karat), tetap teratribusi ke
    /// skenario pemicunya dengan penghalang log; skenario berikutnya bersih. Tanpa penghalang (jeda `END_PAUSE` 200 ms)
    /// baris yang sama salah teratribusi ke skenario berikutnya: bukti uji ini menangkap kelas galat yang dicegah O5.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn o5_baris_d4_terlambat_milik_skenario_pemicu() {
        for (trigger, name) in [("later", "lambat"), ("enqueue", "job")] {
            let sc1 = O5_SC1.replace("PEMICU", trigger);
            let scenarios = [
                ("read/harness/o5a", sc1.as_str()),
                ("read/harness/o5b", O5_SC2),
            ];
            let want = format!(
                "GAGAL D4-LOG [sesudah langkah]: GET /api/method/x: NotImplementedError: Karat M1: {name}"
            );
            // Dengan penghalang: milik langkah terakhir skenario pemicu.
            let dir = o5_log_dir("o5");
            let log = dir.join("karat-serve.log");
            let jobs = Arc::new(AtomicU64::new(0));
            let karat = O5Karat {
                log: log.clone(),
                tasks: Arc::new(AtomicU64::new(0)),
                jobs: jobs.clone(),
                barrier: Some(true),
            };
            let (runner, reps) =
                o5_run(karat.respond(), o5_opts(&log, true, jobs), &scenarios).await;
            assert_eq!(
                statuses(&reps[0]),
                [StepStatus::Pass, StepStatus::Fail],
                "{trigger}: {:#?}",
                reps[0].steps
            );
            assert_eq!(reps[0].steps[1].lines, [want.as_str()], "{trigger}");
            assert_eq!(
                statuses(&reps[1]),
                [StepStatus::Pass; 2],
                "{trigger}: {:#?}",
                reps[1].steps
            );
            assert_eq!(crate::logattr::count_lines(&reps[1].steps), 0, "{trigger}");
            let st = runner.harness_stats();
            assert_eq!(
                (st.log_barrier_count, st.log_barrier_failures),
                (2, 0),
                "{trigger}: {st:?}"
            );
            assert_eq!(st.end_pause_seconds, 0.0, "{trigger}: {st:?}");
            std::fs::remove_dir_all(&dir).unwrap();

            // Tanpa penghalang (jalan kembali END_PAUSE): skenario pemicu hijau palsu, baris pindah ke skenario 2.
            let dir = o5_log_dir("o5pause");
            let log = dir.join("karat-serve.log");
            let jobs = Arc::new(AtomicU64::new(0));
            let karat = O5Karat {
                log: log.clone(),
                tasks: Arc::new(AtomicU64::new(0)),
                jobs: jobs.clone(),
                barrier: Some(true),
            };
            let (runner, reps) =
                o5_run(karat.respond(), o5_opts(&log, false, jobs), &scenarios).await;
            assert_eq!(
                statuses(&reps[0]),
                [StepStatus::Pass; 2],
                "{trigger}: {:#?}",
                reps[0].steps
            );
            assert_eq!(
                crate::logattr::count_lines(&reps[1].steps),
                1,
                "{trigger}: {:#?}",
                reps[1].steps
            );
            assert!(
                reps[1].steps[0].lines[0].ends_with(&format!("Karat M1: {name}")),
                "{trigger}: {:?}",
                reps[1].steps[0].lines
            );
            let st = runner.harness_stats();
            assert_eq!(st.log_barrier_count, 0);
            assert!((st.end_pause_seconds - 0.4).abs() < 1e-9, "{st:?}");
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// O5 uji negatif wajib (K-M5-58): penanda yang tidak bisa dibuktikan menggagalkan skenario bergerbang dengan tegas
    /// (langkah terakhir `GAGAL D4-LOG`, juga langkah DEV), lalu harness jatuh ke jeda `END_PAUSE`: server tanpa
    /// penanda (`karat serve` tanpa `KARAT_LOG_BARRIER=1`), penanda `idle=false` (task Karat masih berjalan sesudah batas
    /// tunggunya), dan request penanda yang gagal (server mati). Di atas gerbang atau gerbang < M4: hanya laporan.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn o5_tanpa_penanda_gagal_tegas() {
        let sc = O5_SC1.replace("PEMICU", "ok");
        for (barrier, why) in [
            (
                None,
                "baris penanda tidak ada di log Karat sesudah respons HTTP 200",
            ),
            (
                Some(false),
                "1 task Karat masih berjalan sesudah batas tunggu penanda (idle=false)",
            ),
        ] {
            for (milestone, gate, strict) in [("M3", 4, true), ("M5", 4, false), ("M3", 3, false)] {
                let dir = o5_log_dir("o5miss");
                let log = dir.join("karat-serve.log");
                let jobs = Arc::new(AtomicU64::new(0));
                let karat = O5Karat {
                    log: log.clone(),
                    tasks: Arc::new(AtomicU64::new(0)),
                    jobs: jobs.clone(),
                    barrier,
                };
                let mut opts = o5_opts(&log, true, jobs);
                if let Some(k) = opts.karat_log.as_mut() {
                    k.gate = Some(gate);
                }
                let sc = sc.replace("milestone: M3", &format!("milestone: {milestone}"));
                let (runner, reps) =
                    o5_run(karat.respond(), opts, &[("read/harness/o5a", sc.as_str())]).await;
                let last = &reps[0].steps[1];
                let ctx = format!("{barrier:?} {milestone} gate {gate}: {:#?}", reps[0].steps);
                assert_eq!(reps[0].steps[0].status, StepStatus::Pass, "{ctx}");
                assert_eq!(
                    last.status,
                    if strict {
                        StepStatus::Fail
                    } else {
                        StepStatus::Pass
                    },
                    "{ctx}"
                );
                assert_eq!(last.lines.len(), 1, "{ctx}");
                let prefix = if strict {
                    "GAGAL D4-LOG"
                } else {
                    "D4-LOG (laporan)"
                };
                assert!(
                    last.lines[0]
                        .starts_with(&format!("{prefix} [sesudah langkah]: penghalang log o5-"))
                        && last.lines[0].contains(why)
                        && last.lines[0].ends_with("(O5, K-M5-58)"),
                    "{ctx}"
                );
                let st = runner.harness_stats();
                assert_eq!(
                    (st.log_barrier_count, st.log_barrier_failures),
                    (1, 1),
                    "{ctx}"
                );
                assert!((st.end_pause_seconds - 0.2).abs() < 1e-9, "{ctx}");
                std::fs::remove_dir_all(&dir).unwrap();
            }
        }
        let dev = "name: read/harness/o5dev\nmilestone: M3\nsteps:\n  - name: dev\n    request: { method: GET, path: /api/method/ok }\n    expect_same: [status, body]\n    deviation: DEV-1\n";
        let loaded = Loaded {
            path: PathBuf::from("scenarios/read/harness/o5dev.yaml"),
            rel: "read/harness/o5dev".into(),
            scenario: serde_yaml_ng::from_str(dev).unwrap(),
            generated: false,
        };
        // Langkah DEV (respons beda, dimaafkan) pun gagal tegas bila penanda tidak terbukti.
        let dir = o5_log_dir("o5dev");
        let log = dir.join("karat-serve.log");
        let karat = O5Karat {
            log: log.clone(),
            tasks: Arc::new(AtomicU64::new(0)),
            jobs: Arc::new(AtomicU64::new(0)),
            barrier: None,
        };
        let ua = fake_server(fixed(200, r#"{"message":"beda"}"#, &[])).await;
        let ub = fake_server_head(karat.respond()).await;
        let cfg = |b: &str| Config {
            a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
            b: Target::new("karat", b, "karat.localhost").unwrap(),
            a_db: None,
            b_db: None,
            dump_dir: None,
            run_id: "1765180000".into(),
            timeout: Duration::from_secs(10),
            self_check: false,
        };
        let mut r =
            Runner::with_options(cfg(&ub), o5_opts(&log, true, Arc::new(AtomicU64::new(0))));
        let rep = r.run(&loaded).await;
        assert_eq!(rep.steps[0].status, StepStatus::Fail, "{:#?}", rep.steps);
        assert_eq!(rep.steps[0].deviation.as_deref(), Some("DEV-1"));
        assert!(
            rep.steps[0]
                .lines
                .iter()
                .any(|x| x.starts_with("GAGAL D4-LOG [sesudah langkah]: penghalang log o5-")),
            "{:#?}",
            rep.steps
        );
        // Request penanda yang gagal (Karat mati): pesan menyebut request penanda.
        let mut r = Runner::with_options(
            cfg("http://127.0.0.1:9"),
            o5_opts(&log, true, Arc::new(AtomicU64::new(0))),
        );
        let rep = r.run(&loaded).await;
        assert_eq!(rep.steps[0].status, StepStatus::Fail, "{:#?}", rep.steps);
        assert!(
            rep.steps[0].lines.iter().any(|x| x
                .starts_with("GAGAL D4-LOG [sesudah langkah]: penghalang log o5-")
                && x.contains("request penanda ke karat gagal")),
            "{:#?}",
            rep.steps
        );
        assert_eq!(r.harness_stats().log_barrier_failures, 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// H6 (acceptance 5.7): body sedalam 300 dan 1.100 tingkat di-capture dan dibandingkan (thread ber-stack
    /// besar seperti `main.rs`); daun berbeda tetap gagal.
    #[test]
    fn body_dalam_dicapture_dan_dibandingkan() {
        crate::normalize::on_big_stack("uji-runner-h6", || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                for n in [300usize, 1_100] {
                    let deep = |leaf: &str| {
                        format!(
                            r#"{{"message":{{"name":"dalam-{n}","deep":{}"{leaf}"{}}}}}"#,
                            "[".repeat(n),
                            "]".repeat(n)
                        )
                    };
                    let respond = |leaf: &'static str| -> Respond {
                        let body = deep(leaf);
                        Arc::new(move |_: &str, target: &str| {
                            if target.starts_with("/api/method/deep") {
                                json_resp(200, &body, &[])
                            } else if target.contains(&format!("dalam-{n}")) {
                                json_resp(200, r#"{"message":"tertangkap"}"#, &[])
                            } else {
                                json_resp(404, r#"{"message":"capture hilang"}"#, &[])
                            }
                        })
                    };
                    let yaml = "name: read/harness/deep\nmilestone: M3\nsteps:\n  - name: dalam\n    request: { method: GET, path: /api/method/deep }\n    expect_same: [status, body]\n    capture: { d: body.message.name }\n  - name: pakai capture\n    request: { method: GET, path: '/api/method/echo/${d}' }\n    expect_same: [status, body]\n";
                    let r = run_pair(respond("x"), respond("x"), yaml, false).await;
                    assert_eq!(
                        statuses(&r),
                        [StepStatus::Pass, StepStatus::Pass],
                        "{n}: {:#?}",
                        r.steps
                    );
                    assert!(
                        r.steps.iter().all(|s| s.lines.is_empty()),
                        "{n}: {:#?}",
                        r.steps
                    );
                    let r = run_pair(respond("x"), respond("y"), yaml, false).await;
                    assert_eq!(statuses(&r)[0], StepStatus::Fail, "{n}: {:#?}", r.steps);
                }
                // Lebih dalam dari batas: dibandingkan sebagai string, dengan PERINGATAN.
                let too = format!(
                    "{}1{}",
                    "[".repeat(crate::normalize::MAX_JSON_DEPTH + 5),
                    "]".repeat(crate::normalize::MAX_JSON_DEPTH + 5)
                );
                let body: &'static str = Box::leak(too.into_boxed_str());
                let yaml = "name: read/harness/deep2\nmilestone: M3\nsteps:\n  - name: terlalu dalam\n    request: { method: GET, path: /api/method/deep }\n    expect_same: [status, body]\n";
                let r = run_pair(fixed(200, body, &[]), fixed(200, body, &[]), yaml, false).await;
                assert_eq!(statuses(&r), [StepStatus::Pass], "{:#?}", r.steps);
                assert!(
                    r.steps[0]
                        .lines
                        .iter()
                        .any(|l| l.starts_with("PERINGATAN oracle: body JSON gagal di-parse")),
                    "{:#?}",
                    r.steps[0].lines
                );
            });
        })
        .unwrap();
    }

    /// H7: HTTP-date header (`Last-Modified` berkas nginx) menjadi `<HTTPDATE>`; pergeserannya dibatasi
    /// `ts_tolerance`.
    #[tokio::test]
    async fn httpdate_header_dengan_toleransi() {
        let file = |lm: &'static str, etag: &'static str| -> Respond {
            Arc::new(move |_: &str, _: &str| {
                (
                    200,
                    vec![
                        ("Content-Type".to_owned(), "text/plain".to_owned()),
                        ("Last-Modified".to_owned(), lm.to_owned()),
                        ("ETag".to_owned(), etag.to_owned()),
                    ],
                    "isi".to_owned(),
                )
            })
        };
        let yaml = |tol: u64| {
            format!(
                "name: read/harness/httpdate\nmilestone: M3\nts_tolerance: {tol}\nsteps:\n  - name: berkas\n    request: {{ method: GET, path: /files/a.txt }}\n    expect_same: [status, headers.last-modified, headers.etag, body]\n"
            )
        };
        let a = file("Fri, 11 Dec 2026 02:36:15 GMT", "\"6b1b6187-3\"");
        let b = file("Fri, 11 Dec 2026 02:36:39 GMT", "\"6b1b619f-3\"");
        let r = run_pair(a.clone(), b.clone(), &yaml(300), false).await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:#?}", r.steps);
        let r = run_pair(a.clone(), b, &yaml(10), false).await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
        assert!(
            r.steps[0]
                .lines
                .iter()
                .any(|l| l.contains("timestamp bergeser 24 detik (batas 10)")),
            "{:#?}",
            r.steps[0].lines
        );
        // Ukuran berbeda di ETag: gagal walau mtime disamarkan.
        let c = file("Fri, 11 Dec 2026 02:36:15 GMT", "\"6b1b6187-4\"");
        let r = run_pair(a, c, &yaml(300), false).await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
    }

    /// M5-D18 h: `tolerance: { headers.retry-after: 5 }` membuat 3600 vs 3599 (dan batas 3600 vs 3595) sama, tetapi
    /// 3600 vs 60, 3600 vs 3594, dan nilai bukan angka tetap berbeda; tanpa `tolerance` 3600 vs 3599 gagal. Juga
    /// berlaku pada self-check; nama header tidak peka huruf.
    #[tokio::test]
    async fn retry_after_dengan_toleransi() {
        let limited = |ttl: &'static str| -> Respond {
            Arc::new(move |_: &str, _: &str| {
                (
                    429,
                    vec![
                        ("Content-Type".to_owned(), "application/json".to_owned()),
                        ("Retry-After".to_owned(), ttl.to_owned()),
                    ],
                    r#"{"exc_type":"RateLimitExceededError"}"#.to_owned(),
                )
            })
        };
        let yaml = |expect: &str, tolerance: &str| {
            format!(
                "name: write/auth/rate\nmilestone: M5\nsteps:\n  - name: kuota habis\n    request: {{ method: POST, path: /api/method/frappe.www.login.send_login_link }}\n    expect_same: [status, body, {expect}]\n{tolerance}"
            )
        };
        let tol5 = "    tolerance: { headers.retry-after: 5 }\n";
        let pass = |r: &ScenarioReport| statuses(r) == [StepStatus::Pass];
        let base = limited("3600");
        for (other, expect_pass) in [
            ("3600", true),
            ("3599", true),
            ("3595", true),
            ("3594", false),
            ("60", false),
            ("3599s", false),
            ("3.6e3", false),
        ] {
            let r = run_pair(
                base.clone(),
                limited(other),
                &yaml("headers.retry-after", tol5),
                false,
            )
            .await;
            assert_eq!(pass(&r), expect_pass, "{other}: {:#?}", r.steps);
        }
        // Tanpa toleransi: 3599 berbeda (perilaku lama, tetap ketat).
        let r = run_pair(
            base.clone(),
            limited("3599"),
            &yaml("headers.retry-after", ""),
            false,
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
        assert!(
            r.steps[0]
                .lines
                .iter()
                .any(|l| l.contains("retry-after") && l.contains("3599")),
            "{:#?}",
            r.steps[0].lines
        );
        // Nama header dalam toleransi tidak peka huruf (`headers.Retry-After`).
        let r = run_pair(
            base.clone(),
            limited("3598"),
            &yaml(
                "headers.retry-after",
                "    tolerance: { headers.Retry-After: 5 }\n",
            ),
            false,
        )
        .await;
        assert!(pass(&r), "{:#?}", r.steps);
        // Self-check (kedua sisi server A lalu B berurutan) memakai aturan yang sama.
        let r = run_pair(
            base.clone(),
            limited("3599"),
            &yaml("headers.retry-after", tol5),
            true,
        )
        .await;
        assert!(pass(&r), "{:#?}", r.steps);
        // Header hanya di satu sisi: tetap berbeda.
        let none: Respond = Arc::new(|_: &str, _: &str| {
            (
                429,
                vec![("Content-Type".to_owned(), "application/json".to_owned())],
                r#"{"exc_type":"RateLimitExceededError"}"#.to_owned(),
            )
        });
        let r = run_pair(base, none, &yaml("headers.retry-after", tol5), false).await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
    }

    #[test]
    fn toleransi_angka_per_daun() {
        let path = ExpectPath::parse("body.n").unwrap();
        let doc = |v: Value| json!({ "body": { "n": v } });
        let aligned = |a: Value, b: Value, tol: u64| {
            let (da, mut db) = (doc(a), doc(b));
            align_within_tolerance(&da, &mut db, &path, tol);
            da == db
        };
        assert!(aligned(json!(10), json!(12), 2));
        assert!(!aligned(json!(10), json!(13), 2));
        assert!(aligned(json!(1.5), json!(1.0), 1));
        // Jenis berbeda (angka vs string) tidak disamakan.
        assert!(!aligned(json!(10), json!("10"), 2));
        assert!(aligned(json!("-3"), json!("-1"), 2));
        assert!(!aligned(json!(" 3"), json!("3"), 2));
        assert!(!aligned(json!("inf"), json!("inf "), 2));
        // Array per elemen; panjang berbeda dibiarkan.
        assert!(aligned(json!(["1", "2"]), json!(["2", "3"]), 1));
        assert!(!aligned(json!(["1", "2"]), json!(["1"]), 1));
        assert!(!aligned(json!({"x": 1}), json!({"x": 2}), 5));
        // Path tidak ada di salah satu sisi: tidak ada yang berubah.
        let (da, mut db) = (json!({ "body": {} }), doc(json!(1)));
        align_within_tolerance(&da, &mut db, &path, 5);
        assert_eq!(db, doc(json!(1)));
        for (s, want) in [
            ("3600", Some(3600.0)),
            ("-1.25", Some(-1.25)),
            ("1.", None),
            (".5", None),
            ("1e3", None),
            ("", None),
            ("-", None),
            ("+1", None),
        ] {
            assert_eq!(plain_decimal(s), want, "{s}");
        }
    }

    /// G2-fix-c: `redis_check` dengan sumber palsu di oracle vs Karat (serentak O4) dan self-check (rekaman per sisi).
    #[tokio::test]
    async fn redis_check_selisih_per_sisi() {
        use std::sync::atomic::{AtomicI64, Ordering};
        // G2-fix-c (permintaan handoff-s09 bagian 3): jumlah elemen kunci `<db>|<key>` dibaca sebelum dan sesudah
        // langkah per sisi; selisihnya yang dibandingkan, bukan isi absolut (sisi B mulai dari 40).
        const YAML: &str = r#"
name: write/harness/rc
milestone: M5
vars:
  q: "insert_queue_for_Error Log"
steps:
  - name: 5xx
    request: { method: GET, path: /api/method/x }
    expect_same: [status]
    redis_check:
      - { key: "${q}" }
      - { key: "insert_queue_for_Error Log", delta: 1 }
      - { key: "rl:z", kind: zset }
"#;
        // `inc[side]` = tambahan list per request di sisi itu; `asked` = (sisi, perintah, kunci).
        let run = |inc: [i64; 2], self_check: bool, configured: bool| async move {
            let counts = Arc::new([AtomicI64::new(0), AtomicI64::new(40)]);
            let asked = Arc::new(std::sync::Mutex::new(Vec::<(usize, String, String)>::new()));
            let responder = |side: usize| -> Respond {
                let counts = counts.clone();
                Arc::new(move |_: &str, _: &str| {
                    counts[side].fetch_add(inc[side], Ordering::SeqCst);
                    (500, vec![], "x".to_owned())
                })
            };
            let (c2, log) = (counts.clone(), asked.clone());
            let fake: FakeRedis = Arc::new(move |side: usize, cmd: &str, key: &str| {
                log.lock()
                    .unwrap()
                    .push((side, cmd.to_owned(), key.to_owned()));
                Ok(if cmd == "ZCARD" {
                    7
                } else {
                    c2[side].load(Ordering::SeqCst)
                })
            });
            let mut opts = test_opts(None, None);
            if configured {
                opts.redis = [
                    Some(RedisSource::Fake(fake.clone())),
                    Some(RedisSource::Fake(fake)),
                ];
            }
            let (_, rep) = run_with(
                responder(0),
                responder(1),
                "write/harness/rc",
                YAML,
                self_check,
                opts,
            )
            .await;
            let asked = asked.lock().unwrap().clone();
            (rep, asked)
        };
        for self_check in [false, true] {
            let (r, asked) = run([1, 1], self_check, true).await;
            assert_eq!(
                statuses(&r),
                [StepStatus::Pass],
                "{self_check}: {:#?}",
                r.steps
            );
            // Dua kali (sebelum, sesudah) per entri per sisi, hanya LLEN/ZCARD.
            assert_eq!(asked.len(), 12, "{asked:?}");
            assert!(asked.iter().all(|(_, c, _)| c == "LLEN" || c == "ZCARD"));
            assert!(
                asked.contains(&(1, "ZCARD".to_owned(), "rl:z".to_owned())),
                "{asked:?}"
            );
            assert!(asked.contains(&(
                0,
                "LLEN".to_owned(),
                "insert_queue_for_Error Log".to_owned()
            )));
            // Sisi B tidak menulis antrean: `same` dan `delta: 1` sama-sama gagal, entri zset tetap sama.
            let (r, _) = run([1, 0], self_check, true).await;
            assert_eq!(
                statuses(&r),
                [StepStatus::Fail],
                "{self_check}: {:#?}",
                r.steps
            );
            let lines = r.steps[0].lines.join("\n");
            let b = if self_check { "oracle#2" } else { "karat" };
            assert!(
                lines.contains(&format!(
                    "redis_check `${{q}}` (LLEN): selisih oracle=1 {b}=0"
                )) || lines.contains("redis_check `${q}` (LLEN): selisih oracle=1"),
                "{lines}"
            );
            assert!(lines.contains(", harap 1"), "{lines}");
            assert!(!lines.contains("rl:z"), "{lines}");
            // Kedua sisi menulis dua: `same` lulus, `delta: 1` gagal.
            let (r, _) = run([2, 2], self_check, true).await;
            assert_eq!(
                statuses(&r),
                [StepStatus::Fail],
                "{self_check}: {:#?}",
                r.steps
            );
            let lines = r.steps[0].lines.join("\n");
            assert!(
                lines.contains("selisih oracle=2") && lines.contains("=2, harap 1"),
                "{lines}"
            );
            assert_eq!(lines.matches("redis_check").count(), 1, "{lines}");
            // Tanpa sumber Redis: gagal dengan pesan, bukan lulus diam-diam.
            let (r, _) = run([1, 1], self_check, false).await;
            assert_eq!(
                statuses(&r),
                [StepStatus::Fail],
                "{self_check}: {:#?}",
                r.steps
            );
            assert!(
                r.steps[0]
                    .lines
                    .iter()
                    .any(|l| l.contains("tidak dikonfigurasi")),
                "{:#?}",
                r.steps
            );
        }
    }

    #[test]
    fn compare_redis_galat_baca_dilaporkan() {
        use crate::scenario::{RedisCheck, RedisDelta, RedisKind};
        let c = RedisCheck {
            key: "k".into(),
            kind: RedisKind::List,
            delta: RedisDelta::Same,
        };
        let l = Labels {
            a: "oracle",
            b: "karat",
        };
        assert!(compare_redis(&c, [Ok(3), Ok(3)], l).is_empty());
        assert_eq!(
            compare_redis(&c, [Err("putus".into()), Ok(0)], l),
            ["redis_check `k` (LLEN) di oracle: putus"]
        );
        assert_eq!(
            redis_deltas(vec![Ok(5), Err("x".into())], vec![Ok(7), Ok(1)]),
            [Ok(2), Err("sebelum langkah: x".to_owned())]
        );
    }

    /// H2 (acceptance.md 7.4): `fs_check` dengan sumber palsu per sisi, path dari `capture`, sama/beda/hilang/galat,
    /// dan self-check (keadaan direkam per sisi tepat setelah langkah sisinya).
    #[tokio::test]
    async fn fs_check_dengan_sumber_palsu() {
        use crate::fsdiff::{FakeFs, FsSource};
        use std::sync::Mutex;
        const HA: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        const HB: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        const YAML: &str = r#"
name: write/harness/x
milestone: M3
steps:
  - name: upload
    request: { method: POST, path: /api/method/upload_file }
    expect_same: [status, body]
    capture:
      disk: { path: body.message.file_url, regex: '^/private/files/(.+)$' }
    fs_check:
      - { path: "private/files/${disk}" }
      - { path: "public/files/${disk}", absent: true }
"#;
        let upload: Respond = Arc::new(|_: &str, _: &str| {
            (
                200,
                vec![("Content-Type".to_owned(), "application/json".to_owned())],
                r#"{"message":{"file_url":"/private/files/e2e-x.txt"}}"#.to_owned(),
            )
        });
        // `karat` = keadaan private/files/e2e-x.txt di sisi 1; sisi 0 selalu berisi HA. Path yang diminta dicatat.
        let run = |karat: Result<Option<&'static str>, &'static str>, self_check: bool| {
            let asked = Arc::new(Mutex::new(Vec::<(usize, String)>::new()));
            let log = asked.clone();
            let fake: FakeFs = Arc::new(move |side: usize, rel: &str| {
                log.lock().unwrap().push((side, rel.to_owned()));
                if rel != "private/files/e2e-x.txt" {
                    return Ok(None);
                }
                match (side, karat) {
                    (0, _) => Ok(Some(HA.to_owned())),
                    (_, Ok(h)) => Ok(h.map(str::to_owned)),
                    (_, Err(e)) => Err(e.to_owned()),
                }
            });
            let mut opts = test_opts(None, None);
            opts.fs = [
                Some(FsSource::Fake(fake.clone())),
                Some(FsSource::Fake(fake)),
            ];
            let upload = upload.clone();
            async move {
                let (_, rep) = run_with(
                    upload.clone(),
                    upload,
                    "write/harness/x",
                    YAML,
                    self_check,
                    opts,
                )
                .await;
                let asked = asked.lock().unwrap().clone();
                (rep, asked)
            }
        };

        let (r, asked) = run(Ok(Some(HA)), false).await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:#?}", r.steps);
        for side in 0..2 {
            assert!(
                asked.contains(&(side, "private/files/e2e-x.txt".to_owned())),
                "{asked:?}"
            );
            assert!(
                asked.contains(&(side, "public/files/e2e-x.txt".to_owned())),
                "{asked:?}"
            );
        }

        let (r, _) = run(Ok(Some(HB)), false).await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
        assert!(
            r.steps[0]
                .lines
                .iter()
                .any(|l| l.starts_with("fs[private/files/${disk}]: oracle=")),
            "{:#?}",
            r.steps[0].lines
        );

        let (r, _) = run(Ok(None), false).await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
        assert!(
            r.steps[0]
                .lines
                .iter()
                .any(|l| l
                    == "fs[private/files/${disk}] di karat: diharapkan ada, didapat tidak ada"),
            "{:#?}",
            r.steps[0].lines
        );

        let (r, _) = run(Err("docker compose exec gagal"), false).await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
        assert!(
            r.steps[0].lines.iter().any(
                |l| l == "fs_check `private/files/${disk}` di karat: docker compose exec gagal"
            ),
            "{:#?}",
            r.steps[0].lines
        );

        // Self-check: kedua sisi oracle, keadaan direkam per sisi; sama = lulus, beda = gagal.
        let (r, asked) = run(Ok(Some(HA)), true).await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:#?}", r.steps);
        assert_eq!(
            asked.iter().filter(|(s, _)| *s == 1).count(),
            2,
            "{asked:?}"
        );
        let (r, _) = run(Ok(Some(HB)), true).await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
    }

    /// Gladi ulang G4 (R2 `20261220T004710Z`): skenario `activate_scheduler` ditunda bila tick scheduler oracle
    /// (kelipatan 240 dtk Unix) kurang dari 30 dtk lagi atau belum 8 dtk berlalu; selain itu tanpa tunda.
    #[test]
    fn scheduler_tick_wait_menjauhi_tick() {
        let base = 1_797_729_120.0; // 2026-12-20 01:12:00 UTC, kelipatan 240.
        assert_eq!(base % 240.0, 0.0);
        let secs = |d: Option<Duration>| d.map(|d| (d.as_secs_f64() * 10.0).round() / 10.0);
        // Tepat di batas tick dan sesaat sesudahnya: tunggu sampai 8 dtk sesudah tick.
        assert_eq!(secs(scheduler_tick_wait(base)), Some(8.0));
        assert_eq!(secs(scheduler_tick_wait(base + 3.0)), Some(5.0));
        // Jendela aman: 8 dtk sesudah tick sampai 30 dtk sebelum tick berikut.
        assert_eq!(scheduler_tick_wait(base + 8.0), None);
        assert_eq!(scheduler_tick_wait(base + 100.0), None);
        assert_eq!(scheduler_tick_wait(base + 210.0), None);
        // Tick berikut < 30 dtk lagi: tunggu sampai 8 dtk sesudah tick berikut.
        assert_eq!(secs(scheduler_tick_wait(base + 215.0)), Some(33.0));
        assert_eq!(secs(scheduler_tick_wait(base + 239.5)), Some(8.5));
        // R2: tick 01:08:00 UTC jatuh di jendela skenario; mulai 2 dtk sebelum tick kini ditunda.
        assert_eq!(secs(scheduler_tick_wait(base - 242.0)), Some(10.0));
        // Tunda terpanjang 38 dtk.
        assert!((0..2400).all(|i| {
            scheduler_tick_wait(base + f64::from(i) / 10.0)
                .is_none_or(|d| d <= SCHEDULER_TICK_BEFORE + SCHEDULER_TICK_AFTER)
        }));
    }
}
