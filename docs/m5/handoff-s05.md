# Serah terima M5 tahap S5 (gelombang 1): Jobs I, kontrak antrean, kerangka CLI, `update_site_config`

S5 mengisi badan kontrak antrean M5 (J0, jobs.md 7.1; M5-D1 a, M5-D9 b dan g), antrean bawaan
`KARAT_JOBS_BACKEND=inline`, kerangka CLI (`GlobalOpts`, `get_sites`, `SiteRunner`; cli C1, M5-D15), dan
`karat_core::config::update_site_config` ([plan.md](plan.md) bagian 3.2 S5). Port 19305, DB `karat_m5s05`.
Kontrak signature: [interfaces.md](interfaces.md) bagian 1, 2, 3, dan 8.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff; `RequestHead::none()`/`is_none()` (`frappe.request` = None untuk `Ctx` job/CLI) | selesai | `a1862e9` |
| `update_site_config` (`installer.py:update_site_config`/`_update_config_file`) dan varian global `update_common_site_config` | selesai | `7ef6a11` |
| Baris `owners.tsv` S5 untuk hunk `bridge.rs`, `crates/karat-cli/Cargo.toml`, `Cargo.lock` (commit `-s ORCH` atas permintaan S5, pola S3/S8) | selesai | `6029200` |
| J0: langkah 1-13 `enqueue` di `karat_core::jobs::run_enqueue` (dedup, `create_job_id`, `now`, `validate_queue`, `_check_queue_size`, `enqueue_after_commit`) dan primitif aditif `JobQueue` | selesai | `76d6d30` |
| `Registry::job_queue`/`get_job_queue`/`jobs`, `bridge::install` memasang antrean, `push_after_commit`, `job_ctx_for`, `inherit_bridges` | selesai | `8348440` |
| Antrean Inline (`KARAT_JOBS_BACKEND=inline`), `JobsBackend`, `karat_jobs::install`, `testing::{install, drain}`, `as_job_ctx` | selesai | `8dd88c8` |
| Kerangka CLI: `karat-cli` lib + bin, `GlobalOpts`, `get_sites`, `get_site`, `SiteRunner`, `CliError`, `composed_registry`, `install_background`; `karat --version`/`--help` | selesai | `28f3dc2` |
| `docs/deps.md` kolom "Dipakai di" karat-jobs (baris owners lewat `-s ORCH` `34f3d8b`) | selesai | `43f47db` |
| `crates/karat-cli/tests/oracle_methods.rs` membaca `registry()` dari `lib.rs` (baris owners lewat `-s ORCH` `696f30d`) | selesai | `d1bf750` |
| Suite M4 terhadap Karat pribadi (bagian 3): `read/` + `www/` oracle hidup vs Karat 278/285 (3 gagal bergerbang, semuanya karena oracle hidup tidak dipulihkan); `write/` + `desk/` + `auth/` Karat vs Karat 261/262 (1 gagal: skenario M5 D-4 S9) | selesai | (commit ini) |
| `make check` (worktree bersih HEAD `f159374` + `deps.md`): fmt dan clippy workspace hijau; `cargo test --workspace --no-fail-fast` 1.525 lulus, 2 gagal (bagian "Lingkungan"), `cargo deny check` ok | selesai, dengan temuan tahap lain | (commit ini) |
| Pembersihan (bagian "Lingkungan") | selesai | (commit ini) |

## 1. Antarmuka nyata

Semua signature [interfaces.md](interfaces.md) bagian 1, 2 (lengan `Enqueue`), 3 (registri job), dan 8 ada di HEAD
persis seperti dikunci. Tambahan aditif (tanpa mengubah nama, urutan argumen, atau tipe kembali yang dikunci):

| Antarmuka | Path | Catatan |
| --- | --- | --- |
| `RequestHead::none()`, `RequestHead::is_none()` | `crates/karat-core/src/request.rs` | `frappe.request` = None (`execute_job`, perintah CLI) |
| `run_enqueue(q: &dyn JobQueue, ctx, req) -> FrappeResult<Option<JobId>>` | `crates/karat-core/src/jobs.rs` | langkah 1-13 `frappe.enqueue` untuk semua penyedia; penyedia mengisi `JobQueue::enqueue` dengan `Box::pin(run_enqueue(self, ctx, req))` |
| Primitif aditif `JobQueue`: `job_status(&Ctx, &JobId)`, `delete_job(&Ctx, &JobId)`, `queue_len(&Ctx, QueueName)`, `site_count()`, `call_now(&mut Ctx, method, kwargs)`, `push_now(&mut Ctx, env)`, `defer_after_commit(&mut Ctx, env)`, `after_push(&mut Ctx)` | `crates/karat-core/src/jobs.rs` | bawaan: galat komposisi bertipe (`job_status`, `delete_job`, `queue_len`, `call_now`), `push_now` = `push` segera, `defer_after_commit` = `AfterCommit::Enqueue`, `after_push` no-op, `site_count` 1. **S10 wajib mengisi** `job_status`, `delete_job`, `queue_len`, `call_now`, `site_count` di antrean Redis |
| `create_job_id(site, Option<&str>) -> FrappeResult<JobId>`, `uuid4()`, `JobStatus` (+ `as_str`, `parse`, `is_enqueued`), `validate_queue(&str) -> FrappeResult<QueueName>`, `max_queued_jobs(&SiteConfig, usize)`, konstanta `RQ_JOB_FAILURE_TTL`, `RQ_FAILED_JOBS_LIMIT`, `RQ_RESULTS_TTL`, `MAX_QUEUED_JOBS`, `QUEUE_STARVATION_THRESHOLD` | `crates/karat-core/src/jobs.rs` | `background_jobs.py:create_job_id`, `validate_queue`, `_check_queue_size` |
| `update_site_config(site_dir, key, value)`, `update_common_site_config(sites_dir, key, value)`; `ConfigError::{Write, LockTimeout}` | `crates/karat-core/src/config.rs` | fungsi blocking (kunci ditunggu sampai 30 detik): pemanggil async memakai `spawn_blocking` |
| `Registry::job_queue(Arc<dyn JobQueue>)`, `Registry::get_job_queue()`, `Registry::jobs()`; `RegistryError::DuplicateJobQueue` | `crates/karat-http/src/registry.rs` | satu antrean per registri |
| `bridge::install` menaruh `Arc<dyn JobQueue>` di `ctx.ext` | `crates/karat-http/src/bridge.rs` | setiap request dan `Ctx` job |
| `push_after_commit(ctx, env)` (dorong lalu `after_push`), `inherit_bridges(from, to)`, `job_ctx_for(parent, env) -> Ctx`, `as_job_ctx(job, env)`, `install_background(state, ctx)` | `crates/karat-http/src/after_commit_jobs.rs` | `inherit_bridges` dijaga uji: jembatan baru di `bridge::install` wajib ditambahkan juga |
| `InlineQueue` (`from_registry(reg, site_count)`, `queued`, `executed`, `drain_site`), `JobsBackend::{parse, from_env}`, `BackendError`, `JOBS_BACKEND_ENV`, `install(reg, backend, site_count)` | `crates/karat-jobs/src/{lib.rs,inline.rs}` | `redis` = `BackendError::NotAvailable` sampai S10 |
| `testing::drain(ctx) -> FrappeResult<usize>`, `testing::install(ctx, &Registry) -> Arc<InlineQueue>` | `crates/karat-jobs/src/testing.rs` | job berjalan di transaksi baru: data uji harus sudah di-commit; tanpa commit pakai `now: true` |
| `Cli`, `Command`, `GlobalOpts`, `CliError` (+ `exit_code`, `from_registry`), `registry()`, `composed_registry(&GlobalOpts)`, `run(Cli)` | `crates/karat-cli/src/lib.rs` | perintah baru tahap lain: varian `Command` + modul sendiri |
| `get_sites(&GlobalOpts)`, `get_site(&[String])`, `all_sites(&Path)`, `SiteRunner::{new, state, run}`, `CLI_DB_MAX_CONNECTIONS` | `crates/karat-cli/src/sites.rs` | `SiteRunner::run` mengembalikan `CliError::{IncorrectSitePath, Frappe, Db}` |
| `ServeArgs`, `serve(&GlobalOpts, ServeArgs)`, `parse_pool_size` | `crates/karat-cli/src/serve.rs` | `--sites`/`--apps` kini opsi global (tetap boleh ditulis sesudah `serve`) |

Perilaku antrean Inline (`KARAT_JOBS_BACKEND` kosong atau `inline`, bawaan sampai commit peralihan S10):

- setiap job `ctx.enqueue` menjadi satu `AfterCommit::Job` di transaksi pemanggil, dijalankan runner `karat-http`
  sesudah commit (FIFO; enqueue bertingkat ditambahkan di belakang), dengan `Ctx` runner yang dijadikan `Ctx` job
  (`as_job_ctx`: tanpa request, `frappe.local.job`), commit bila sukses, rollback dan `tracing::error!` bila gagal
  (DEV-29 sekarang, tanpa Error Log);
- enqueue langsung juga diikat ke commit dan menandai `ctx.flags.commit` (preseden `update_last_synced_on`), hasilnya
  `Some(job_id)`; `enqueue_after_commit` memberi `None`; rollback membuang keduanya;
- dedup: id yang menunggu commit di `Ctx` itu dan job yang sedang berjalan dihitung `queued`/`started`; job
  selesai/gagal dibuang dari penyimpanan;
- `now=True` (dan `async=False`): handler di `Ctx` pemanggil, nilai kembali dibuang (`Ctx::enqueue` mengembalikan
  `None`);
- `QueueOverloaded` tanpa `primary_action` "Monitor System Health" (System Health Report belum di-port);
- `KARAT_JOBS_BACKEND=redis`: `karat serve` gagal start dengan pesan bertipe sampai S10.

## 2. Cara uji

- Unit tanpa DB: `cargo test -p karat-core --lib jobs config request`, `cargo test -p karat-http --lib
  after_commit_jobs registry::tests::antrean`, `cargo test -p karat-jobs`, `cargo test -p karat-cli --lib`.
- DB pribadi (`SiteRunner`): `KARAT_DB=karat_m5s05 KARAT_SITES_DIR=var/sites-karat_m5s05 scripts/karat-env.sh`, lalu
  `KARAT_TEST_SITES=$PWD/var/sites-karat_m5s05 cargo test -p karat-cli --lib sites::tests::site_runner_db` (membuat
  dan menghapus tabel `karat_s5_runner_probe` di DB pribadi).
- Golden `update_site_config`: `config::tests::update_site_config_golden_cli` (keluaran `json.dumps(indent=1,
  sort_keys=True)` Python stdlib untuk urutan `set-config` cli.md 3.4 [C]).

## 3. Skenario

S5 tidak menambah skenario difftest: kontrak antrean, antrean Inline, dan CLI belum terlihat dari HTTP (belum ada
pemanggil `ctx.enqueue` di jalur produksi; pemakai pertama S7/S9/S14/S17 dan migrasi DEV-29 S10), jadi tidak ada
skenario yang bisa gagal terhadap Karat dan lulus terhadap oracle di tahap ini. Daftar reset/ddl untuk jendela
gerbang: kosong.

Bukti `karat serve` tidak berubah perilaku (binary dari worktree bersih `target/wt-s05`, HEAD `f159374`, DB pribadi
`karat_m5s05`, port 19305, 14 Des 2026 07.25-07.55 WIB; informatif, host bersama dengan swap ±7,9/8 GB):

- oracle hidup (tanpa pemulihan, kunci bersama, penjaga counter) vs Karat: `KARAT_NO_BUILD=1 KARAT_DB_MAX_CONNECTIONS=4
  DIFFTEST_RESTORE=karat DIFFTEST_DB=karat_m5s05 DIFFTEST_SITES_DIR=var/sites-karat_m5s05 DIFFTEST_PORT=19305
  DIFFTEST_PRISTINE_DB=karat_m5s05_pristine scripts/difftest.sh --only read/ --only www/ --milestone M4`: 285 skenario,
  278 lulus, 3 gagal bergerbang, 4 gagal di luar gerbang (M5); counter oracle tetap (51 entri). Tiga yang bergerbang:
  `read/bench/points` dan `read/bench/points_limited` (`isolation: reset`, sisi oracle `TIDAK-DIJALANKAN` di luar
  jendela) dan `www/desk_boot` langkah 1 dan 3 `boot.telemetry_site_age` oracle 7 vs Karat 8: Administrator dibuat
  2026-12-07 di kedua DB, sehingga nilai benar 14 Des = 8; oracle menyajikan `bootinfo` dari cache Redis oracle yang
  tidak di-FLUSHALL sejak 13 Des (oracle hidup tidak dipulihkan). Ketiganya tidak terkait S5. `write/`, `desk/`,
  `auth/` tidak dijalankan terhadap oracle hidup (menulis dokumen bukan `e2e-`, sesi, dan tracker login; M5-D21);
- Karat vs Karat (`--self-check --self-check-target karat --only write/ --only desk/ --only auth/ --milestone M4`,
  reset dengan pristine pribadi): 262 skenario, 261 lulus; satu gagal `write/guard/review_global_search_child`
  (milestone M5, D-4 global search milik S9). Runner after-commit (`AfterCommit::Job`, DEV-29) dan realtime tetap
  jalan (tunggu antrean job 260 kali, 52 detik).

## Registri

- `docs/stubs.md`: tidak ada baris baru, dihapus, atau berubah. Jalur yang belum di-port memberi galat bertipe, bukan
  respons hardcode: `KARAT_JOBS_BACKEND=redis` (`BackendError::NotAvailable`, start gagal sampai S10), job yang tidak
  didaftarkan lewat `Registry::job` (`ImportError` tercatat, galat komposisi), dan primitif `JobQueue` yang tidak diisi
  penyedia (`FrappeError::internal`).
- `docs/deviations.md`: tidak ada baris baru. Antrean Inline mempertahankan perilaku **DEV-29** yang sudah tercatat
  (job sesudah commit sebelum respons, terikat commit, kegagalan hanya dicatat). DEV-29 dipersempit oleh S10 (plan
  bagian 6). Usulan kalimat tambahan untuk S10 atau gerbang, bila DEV-29 diperbarui sebelum peralihan: "Sejak M5 S5,
  pemanggil `ctx.enqueue` dengan `KARAT_JOBS_BACKEND=inline` mengikuti perilaku yang sama; enqueue langsung juga
  diikat ke commit dan menandai `flags.commit`".
- `QueueOverloaded` tanpa `primary_action` "Monitor System Health" (DocType System Health Report belum di-port):
  usulan S10 memasang `primary_action` lewat jembatan izin saat antrean Redis membuat batas ini terjangkau. Tidak
  terlihat dengan antrean Inline (job tidak pernah menumpuk di penyimpanan).

## Notice

Tidak ada pustaka pihak ketiga baru yang perilakunya ditiru. Yang ditiru: perilaku `frappe` (MIT, sudah di
`THIRD_PARTY_NOTICES.md`); format `str(uuid.uuid4())` dan `json.dumps(indent=1, sort_keys=True)` dari pustaka standar
CPython (PSF, sudah tercatat di ADR 0006 sejak M4); semantik kunci `filelock.UnixFileLock` (`flock`, poll 0,05 detik,
timeout 30 detik) dari `filelock` 4.2.12 (MIT; koreksi G1-fix-b atas catatan awal "3.x (Unlicense, domain publik)",
review G1 G1C-2, K-M5-26: diverifikasi dari `filelock-4.2.12.dist-info` image oracle). Usulan untuk G1: satu kalimat
atribusi `filelock` di bagian inventaris ADR 0006 (tanpa teks lisensi wajib; diterapkan di bagian "Tidak butuh bagian
tersendiri" `THIRD_PARTY_NOTICES.md`).

## Upstream map

Baris baru untuk [docs/upstream-map.md](../upstream-map.md) (path relatif `reference/frappe/frappe/`):

| Area | Upstream | Status |
| --- | --- | --- |
| Antrean job, kontrak J0 (`karat-core::jobs`, `karat-jobs::{inline, testing}`, `karat-http::after_commit_jobs`, tahap S5 M5) | `utils/background_jobs.py` | ada. `enqueue` langkah 1-13 (`run_enqueue`), `create_job_id`, `validate_queue`, `_check_queue_size`/`_site_count` (`max_queued_jobs`), `get_queues_timeout` (`QueueName::default_timeout`), konstanta `RQ_*`/`MAX_QUEUED_JOBS`/`QUEUE_STARVATION_THRESHOLD`, `is_job_enqueued`/`get_job_status` (`JobStatus::is_enqueued`, `JobQueue::job_status`), bagian awal `execute_job` (`job_ctx_for`/`as_job_ctx`: `frappe.init(is_job=True)` tanpa `frappe.request`, `set_user`, `frappe.local.job`). Antrean Inline = DEV-29; antrean Redis, worker, retry, timeout, Error Log job: S9/S10 |
| Config site tulis (`karat-core::config::{update_site_config, update_common_site_config}`, tahap S5 M5) | `installer.py`, `utils/synchronization.py` | ada. `update_site_config`, `_update_config_file` (koersi, `json.dumps(indent=1, sort_keys=True)`, `<f>.<pid>.tmp`, `copymode`, `os.replace`), `filelock` (`locks/site_config.lock` site, `config/site_config.lock` global, timeout 30 detik, `LockTimeoutError`) |
| Kerangka CLI (`karat-cli::{lib, sites, serve}`, tahap S5 M5) | `utils/bench_helper.py`, `commands/__init__.py`, `utils/__init__.py` | ada. `bench_helper.py` (`app_group` -> `GlobalOpts`, `get_sites`), `commands/__init__.py` (`pass_context` -> kode keluar 2 `CliError`, `get_site`), `utils/__init__.py::get_sites` (`all_sites`); pola `frappe.init`/`frappe.connect`/`frappe.db.commit`/`frappe.destroy` perintah `commands/*` -> `SiteRunner::run`. `--profile` tidak di-port |

## Lingkungan

- Build dan uji panjang dari worktree bersih `target/wt-s05` (HEAD `f159374`, target sendiri di dalamnya, symlink `var`
  ke `var/` utama), karena working tree utama memuat perubahan belum di-commit tahap lain yang sesekali tidak
  terkompilasi (`karat-core/src/cache.rs` S8, `karat-auth` S7/S8, `karat-doc` S7). Worktree dihapus di akhir (`git
  worktree remove --force` sesudah symlink `var` dilepas; 8,6 GB). `cargo fmt -p` tidak dipakai lagi sesudah commit
  kedua (memformat ulang seluruh crate); berkas S5 diformat dengan `rustfmt --edition 2024 <berkas>`.
- Temuan tahap lain di HEAD (tidak disentuh S5, dilaporkan ke ORCH):
  - `crates/karat-cli/tests/deps_registry.rs` GAGAL di `f159374`: `serde_json` dan `thiserror` dipakai `karat-zxcvbn`
    (S6) tanpa `karat-zxcvbn` di kolom "Dipakai di" `docs/deps.md`; sudah diperbaiki S6 di `9ca0e0f`;
  - `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` GAGAL aturan 7: `S-AUTH-03` masih di tabel ADR
    0003 "Registri yang bertahan melewati M4" sesudah S8 menghapus barisnya (`225712f`) tanpa penanda "baris dihapus";
  - `cargo test --workspace` (tanpa `--no-fail-fast`) berhenti di kegagalan pertama itu, jadi `make check` merah
    sampai keduanya diperbaiki.
- Pembersihan: proses Karat 19305 dimatikan harness (tidak ada proses S5 tersisa); `DROP DATABASE karat_m5s05`,
  `karat_m5s05_pristine`; `DROP USER IF EXISTS 'karat_m5s05'@'%'` dan `@'10.0.2.1'`; `flush_karat_redis karat_m5s05`
  (8 kunci); `rm -rf var/sites-karat_m5s05`; worktree beserta binary dan log `karat-serve-19305.log` dihapus. Tidak
  ada OE, slot `res-lock.sh`, container, atau dokumen di oracle hidup; tidak ada sesi oracle baru dari run S5
  (`tabSessions` hanya sisa riset 13 Des). Tidak ada penolakan izin.
- Host: swap terpakai 7,8-8,2 dari 8,2 GB sepanjang tahap (di atas ambang 6 GiB `res-lock.sh`); disk root 10-11 GB.

## Ukuran

Produksi Rust S5 (`scripts/report/loc.py stages`, judul commit `(S5)`): ±1.814 baris ditambah, 268 dihapus; sekitar
350 baris di antaranya pemindahan `karat-cli/src/main.rs` ke `serve.rs`/`lib.rs`, jadi baris baru ±1.450 terhadap
perkiraan plan bagian 8 950-1.350 (±1,1x batas atas). Uji ±1.500 baris (plan 400-500): uji palsu `run_enqueue`,
antrean Inline, golden `update_site_config`, dan `SiteRunner` DB.

## Catatan untuk tahap berikutnya

- **S10**: isi primitif `JobQueue` di antrean Redis (`job_status`, `delete_job`, `queue_len`, `site_count`, `call_now`;
  `push`/`push_now` bawaan sudah benar untuk Redis: dorong segera) dan panggil `run_enqueue` dari `enqueue`; pasang di
  `karat_jobs::install` cabang `JobsBackend::Redis` (sekarang `BackendError::NotAvailable`); `push_after_commit`
  sudah memanggil `after_push` (no-op untuk Redis). Worker membangun `Ctx` job dengan `after_commit_jobs::job_ctx_for`
  (induk dari `SiteRunner::state()` lewat `install_background`) atau `as_job_ctx`. Pertimbangkan `primary_action`
  `QueueOverloaded` saat batas antrean menjadi terjangkau.
- **Pemakai `ctx.enqueue` (S7, S9, S14, S17)**: daftarkan handler lewat `Registry::job(JobSpec::new(method, h))` di
  `register` crate; uji memakai `karat_jobs::testing::{install, drain}` (butuh dev-dependency path `karat-jobs`, baris
  `Cargo.toml` crate itu lewat ORCH) dan commit dulu sebelum `drain`.
- **S20/S21/S22**: perintah baru = varian `karat_cli::Command` + modul sendiri; site lewat `get_sites`/`get_site`,
  kerja DB lewat `SiteRunner::run`, config lewat `update_site_config` (blocking: `spawn_blocking`).
- `crates/karat-cli/tests/oracle_methods.rs` kini membaca `crates/karat-cli/src/lib.rs:registry`.
