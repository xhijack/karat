# Serah terima M5 tahap S10 (gelombang 2): Jobs II, antrean Redis, worker, `karat worker`, migrasi DEV-29

S10 mengerjakan antrean Redis dan worker at-least-once M5 ([plan.md](plan.md) bagian 3.2 S10, M5-D9 a-c, e-g,
FR-JOB-1, FR-JOB-2, FR-CLI-1 sebagian lewat U7; K-M5-22): `RedisJobQueue` dengan skrip Lua mentah (model kunci
[jobs.md](jobs.md) 7.2), worker multi-site dengan lease/heartbeat/reaper (DEV-47), eksekusi job (retry deadlock,
timeout, Error Log), `karat worker`, migrasi empat pemakai DEV-29 ke `ctx.enqueue`, worker di harness
(`difftest.sh`, `e2e-karat.sh`, `KaratJobsProbe`), dan satu commit peralihan `KARAT_JOBS_BACKEND=redis`. Port 19310
(proses kedua 19410), DB `karat_m5s10`, OE 19710/19810/19910.

## Progres

> **PENGUMUMAN PERALIHAN (M5-D9 g, 15 Des 2026):** sejak commit "peralihan `KARAT_JOBS_BACKEND`" di tabel ini, bawaan `KARAT_JOBS_BACKEND` adalah
> `redis` (`karat_jobs::JobsBackend::parse`, `karat_difftest::jobs_karat::DEFAULT_BACKEND`, `scripts/difftest.sh`,
> `scripts/e2e-karat.sh`). `karat serve` tanpa env memakai antrean Redis `redis_queue` site (dev/CI: Redis Karat
> 6320) dan job baru jalan bila `karat worker` dengan `KARAT_SITES` yang sama menyala (`difftest.sh` dan
> `e2e-karat.sh` menyalakannya sendiri; skrip pribadi tahap: `ALLOW_KARAT_DEV=1` hanya untuk DB CI, DB `karat_m5sNN`
> tidak perlu). `KARAT_JOBS_BACKEND=inline` tetap tersedia (DEV-29), dan `karat_jobs::testing` (antrean Inline) tetap
> dipakai uji DB tahap lain. S9 dan S14: skenario ber-worker kini bisa dijalankan.

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `b00033b` |
| Baris `owners.tsv` S10 untuk hunk `crates/karat-jobs/{Cargo.toml,src/lib.rs}`, `Cargo.lock`, `crates/karat-cli/src/serve.rs`, `crates/karat-doc/tests/{delete_db,hook_order,doc_db}.rs`, dev-dependency `karat-jobs` di `crates/{karat-doc,karat-desk}/Cargo.toml` (lewat `-s ORCH`, pola S5 `6029200`; sidik `commit-own-test.sh` kasus 9) | selesai | `118d2c4`, `800f6aa` |
| `RedisJobQueue` + skrip Lua (`enqueue`, `dequeue`, `heartbeat`, `finish`, `reap`, `delete`, `truncate`) dan uji antrean Redis (dedup `test_auto_job_dedup`, `at_front`, after-commit commit vs rollback, uji semantik G1C-1 K-M5-22, `QueueOverloaded`, lease kedaluwarsa, token basi, TTL registri dari config, `job_id` ganda V1, Redis mati = galat); `KARAT_JOBS_BACKEND=redis` bisa dipilih (bawaan tetap `inline` sampai commit peralihan) | selesai | `67c427e` |
| Worker dan eksekusi (`worker.rs`, `execute.rs`, `karat-http/src/jobs_bridge.rs`): lease `job_visibility_timeout` 60 detik, heartbeat lease/3, reaper DEV-47 (`job_max_attempts` 3), timeout per job, retry deadlock maks 5 (`retry + 1` detik), Error Log lewat kait `JobErrorLog`, ack sesudah commit lalu antrean after-commit, `--burst`, shutdown hangat; uji DB (retry dengan user sama, batas ulang, timeout, galat, method tidak terdaftar, worker burst sukses/gagal/bertingkat, reaper antre ulang dan abandon) | selesai | `3f63665` |
| `karat worker [--queue] [--concurrency] [--burst] [--grace] [--db-max-connections]` (`karat-cli/src/worker.rs`, varian `Command::Worker`): butuh `KARAT_JOBS_BACKEND=redis`, menolak DB CI tanpa `ALLOW_KARAT_DEV=1`, daftar site di baris log pertama, Error Log lewat `karat_doc::error_log::log_error`; `karat serve` ber-backend redis WARN sekali bila tanpa heartbeat worker 30 detik | selesai | `8764c24` |
| Migrasi DEV-29 (M5-D9 a) ke `ctx.enqueue` dengan handler `Registry::job`: `delete_dynamic_links` (`enqueue_after_commit`, `karat_doc::delete::register_jobs` dari `karat_cli::registry`), `delete_bulk` dan `_bulk_action` (`short`, `timeout=1000`) langsung, `update_last_synced_on` (`short`, `job_id` + `deduplicate`, tanpa `flags.commit` dan dedup per request); `is_job_enqueued` nyata di boot (`legacy_gravatar_cleanup`); uji DB memasang antrean uji Inline (`delete_db`, `hook_order`, `doc_db`, `boot_db`, `pool_db`, uji widget); `docs/deps.md` kolom karat-jobs | selesai | `dada1a7` |
| Harness: `karat_jobs_idle` (`jobs_karat.rs`: `EVAL_RO` `LLEN q:*` + `ZCARD started:*` prefix DB Karat, dipilih bila `KARAT_JOBS_BACKEND=redis`; konfigurasi rusak = galat, bukan nol), worker di `difftest.sh` (log serve dan worker satu berkas O_APPEND untuk atribusi H5) dan `e2e-karat.sh` (`karat-worker.log` ikut H9 dengan batas `@M5`); bukti Karat vs Karat `write/delete/` + `write/bulk/` dengan `KARAT_JOBS_BACKEND=redis`: 17 skenario lulus, 138 job dijalankan worker | selesai | `cbaa075` |
| **Peralihan `KARAT_JOBS_BACKEND=redis`** (satu commit, diumumkan di atas untuk S9 dan S14): bawaan `redis` di `JobsBackend::parse`, `jobs_karat::DEFAULT_BACKEND`, `difftest.sh`, `e2e-karat.sh`; bukti: uji karat-jobs 25 lulus (Redis + DB), jobs_karat 4 lulus, Karat vs Karat tanpa env `KARAT_JOBS_BACKEND` untuk `write/delete/`, `write/bulk/`, `write/harness/settle_job`, `write/desk/workspace_widgets_admin`: 19 skenario lulus, 297 PASS, worker menjalankan 155 job | selesai | (commit ini) |
| K-M5-22 (review G1 4.4 S10, C4): `primary_action` "Monitor System Health" `QueueOverloaded` di-port, bukan baris stub: `RedisJobQueue::enqueue` (`queue.rs:enqueue_redis`) memasang tombol `_check_queue_size` pada pesan yang baru dilempar `run_enqueue` bila `frappe.has_permission("System Health Report")` (lewat `PermBridge::check_doctype_permission`, efek samping `message_log`/flags dibuang); uji `queue_overloaded_primary_action` (izin ada, tidak ada, tanpa jembatan); dev-dependency `karat-db` di `crates/karat-jobs/Cargo.toml` (tipe `karat_db::Row` jembatan palsu) | selesai | (commit ini) |
| Bukti peralihan di jalur E2E dan cek workspace: `scripts/e2e-karat.sh tests/desk-user-limited.spec.ts` (port 19310/19410, DB `karat_m5s10`, slot `playwright`, tanpa env `KARAT_JOBS_BACKEND`) 3 lulus, worker menyala dan menjalankan 8 job (`delete_dynamic_links` 6, `update_last_synced_on` 2), H9 kedua log bersih; worktree HEAD `6745337`: `cargo clippy --workspace --all-targets -D warnings` bersih, `cargo test --workspace` 1.674 lulus 0 gagal, `cargo deny check` ok; `cargo fmt --check` GAGAL hanya di `crates/karat-doc/src/global_search.rs` (milik S9, `b58bda6`), bukan berkas S10 | selesai | (commit ini) |
| Skenario `write/harness/settle_job_karat` (shared) dan `write/bulk/submit_missing_doc_error_log` (reset) di-commit: `--check` lulus, Karat vs Karat 2/2 (16 PASS; worker menjalankan `delete_bulk` + 11 `delete_dynamic_links` bertingkat, Error Log job `_bulk_action` dengan `metadata` `background_job`). **Self-check OE BELUM**: `scripts/oracle-sandbox.sh serve` tiga kali kode 3 (08.48-09.35 WIB, 3 x 900 detik; slot `oe` dipegang `OE-s09` sejak 08.51 lalu `OE-s14`/`OE-g1`, antre bersama S13 dan S3b), jadi juga belum: OE vs Karat dengan worker untuk skenario lama `write/delete/*`, `write/bulk/*`, `write/desk/workspace_widgets_admin`, gerbang flake `--repeat 3`, dan verifikasi OE `job_id` ganda RQ (K-M5-22). Prosedur di bagian 3 | sebagian | (commit ini) |
| ~~Belum (sisa tahap)~~: S-DESK-05 (c) bagian S10 (plan bagian 4.1): Module Onboarding yang belum selesai di `get_desktop_page` (`desk/desktop.py:Workspace.get_onboarding_doc`/`get_onboardings`, `module_onboarding.py:check_completion` yang meng-enqueue `mark_as_completed` after-commit, `onboarding_step.py:get_step_details`/`is_work_done`/`is_onboarding_done`/`can_import`) masih D-4 (`crates/karat-desk/src/nav/desktop_page.rs:onboardings`). Fixture v5 tanpa Module Onboarding/Onboarding Step dan insert lewat REST melewati controller yang belum di-port, jadi butuh uji DB (baris disisipkan SQL) atau data fixture; perkiraan 300-400 baris + uji. Teks baris S-DESK-05 tidak diubah (multi-tahap, diterapkan gerbang) | selesai (baris S-DESK-05 (c) di bawah) | |
| Lanjutan ketiga (15 Des 2026 ±14.00 WIB, HEAD `3f3fbc2`): rencana (1) port S-DESK-05 (c) bagian S10 dengan uji DB ber-golden OE (Workspace ber-blok onboarding tidak bisa ditulis lewat HTTP di Karat: controller Workspace belum di-port, jadi baris disisipkan SQL di kedua sisi dan keluaran `get_desktop_page` OE dijadikan konstanta uji), (2) prosedur OE bagian 3 begitu slot `oe` dan ambang memori res-lock terpenuhi (14.00 WIB: slot 1/2 dipegang `OE-s27` S3b, MemAvailable ±2,4-3,0 GiB di bawah ambang 3 GiB), (3) cek workspace ulang | dilanjutkan agen keempat | `c052cc9` |
| Lanjutan keempat (15 Des 2026 ±15.10 WIB, HEAD `52c08b7`): agen ketiga sempat mendapat slot `oe` (14.16 WIB) dan menjalankan self-check OE dua skenario baru (log scratch): `write/bulk/submit_missing_doc_error_log` LULUS (3 PASS), `write/harness/settle_job_karat` GAGAL di langkah 13 "oracle_jobs_idle: antrean job oracle belum idle saat batas waktu habis (21 job)" dengan `settle: 5000`; lalu agen itu terputus, container OE keluar oleh penjaga detak (detak terakhir 14.23 WIB), slot lepas sendiri. Sisa keadaan dibersihkan `oracle-sandbox.sh down --drop` (DB `karat_m5s10_oe` dihapus). Rencana: (1) diagnosis kegagalan `settle_job_karat` di OE lalu prosedur bagian 3 lengkap, (2) S-DESK-05 (c), (3) cek workspace | dilanjutkan agen kelima | `9338f76` |
| Lanjutan kelima (15 Des 2026 ±16.30 WIB, HEAD `9338f76`, biner worktree `target/wt-s10`), prosedur OE bagian 3 (slot `oe` 16.43 WIB, container `karat-m5-s10-oe-74191`, serve + worker + socketio): (1) **K-M5-22 terverifikasi**: dua `frappe.enqueue` ber-`job_id` sama tanpa `deduplicate` selagi worker OE sibuk (`test_job(s=6)` di-enqueue lebih dulu karena worker sudah menyala) -> `JOB_IDS` memuat id itu dua kali, `COUNT 2`, dan worker menulis 2 Error Log; RQ 2.6.1 mendorong dan menjalankan id ganda dua kali, sama dengan perilaku V1 `RedisJobQueue` (uji `job_id` ganda). (2) **Self-check OE**: `settle_job_karat` rancangan awal GAGAL 4 kali (belum idle 4/10/18/5 job; satu worker RQ butuh 5,4-12 detik untuk `delete_bulk` + 11 `delete_dynamic_links` di host berbeban 10-15, di atas batas `settle` 5.000 ms M3-D12) -> skenario dirancang ulang (2 dari 11 nama ada, 9 nama `${t}-xNN` dilewati `delete_doc` tanpa galat, jadi 1 + 2 job; tetap menguji rantai dua tingkat dan menambah cabang nama tidak ada) lalu self-check OE 3/3 lulus (satu tunggu 2,4-2,8 detik); `submit_missing_doc_error_log` 12 run: 9 lulus, 1 gagal batas waktu (job 5,3 detik), 2 gagal "basi" tanpa galat tunggu (sisi A lalu sisi B: `qty` 1 dan tanpa Error Log padahal probe idle; MONITOR Redis OE menunjukkan celah push->`rq:wip` 2-6 ms dan probe pertama 2-12 ms sesudah push, penyebab belum terbukti, lihat Registri). (3) **OE vs Karat dengan worker** (`--repeat 3`): set tanpa realtime 19 skenario (`write/delete/*` 13, `delete_items_bool_name`, `delete_items_edge`, `submit_missing_doc_error_log`, `settle_job_karat`, `settle_job`, `workspace_widgets_admin`) = 57 run, 56 lulus, 850 PASS, 2 FAIL; satu-satunya gagal `write/delete/link_dynamic` putaran 2 langkah 15 dan 19 "belum idle (4 job)" (beban, putaran 1 dan 3 lulus); H5 0 baris D-4, 501 Karat 0. Run lengkap 21 skenario x 3 sebelumnya 54/63: `write/bulk/submit_cancel` dan `submit_error_log` gagal ketiga putaran karena runner mengarahkan handshake socket.io ke gunicorn OE (404, `DIFFTEST_ORACLE_SOCKETIO` tidak dibaca; temuan sama S14), langkah oracle tidak jalan lalu berantai ke body/dbdiff; putaran 3 juga tiga gagal beban (`workspace_widgets_admin` dbdiff belum idle 4 job, lalu `settle_job` melihat tulisan `tabDashboard Chart` job sisa, `settle_job_karat` belum idle 1 job). Masker `tabError Log` `dbdiff.yaml` cukup untuk bentuk `metadata` oracle yang teramati (`job_name`/`kwargs.method` repr `<function _bulk_action at 0x...>`, `queue` `home-frappe-frappe-bench:short`), tidak diubah | selesai (realtime OE: jendela G2) | (commit ini) |
| **S-DESK-05 (c) bagian S10** (FR-DESK-2, FR-JOB-1): `crates/karat-desk/src/nav/onboarding.rs` (`desktop.py:Workspace.get_onboarding_doc`/`get_onboardings`; `module_onboarding.py:get_allowed_roles`/`required_steps_done`/`check_completion` -> `ctx.enqueue` `mark_as_completed` after-commit antrean `default`; `onboarding_step.py:is_done`/`is_work_done`/`is_onboarding_done`/`get_record_filters`/`get_step_details`/`can_import`) dan job `frappe.desk.doctype.module_onboarding.module_onboarding.ModuleOnboarding.mark_as_completed` (memuat ulang dokumen, memasang `modified` saat enqueue sehingga `check_if_latest` menolak dokumen yang berubah seperti dokumen ter-pickle upstream, `is_complete = True` bool sehingga Version `["is_complete", 0, true]`, `save(ignore_permissions)`); controller Module Onboarding `Ported` `on_update` (`crates/karat-doc/src/module_onboarding.rs`, baris owners ORCH `c19a618`); `get_desktop_page` memetakan DoesNotExistError dari `get_onboardings` (tidak dibungkus `handle_not_exist`) ke Error Log "Workspace Missing" + `{}` (dulu `not_exist_to_empty` keliru menjawab `[]`). Sisa D-4 baru di S-DESK-05: `step`/`module_onboarding` bukan str, Create Entry tanpa DocType yang ada, Pulse aktif, `developer_mode` (teks baris diusulkan di Registri; kolom Lokasi saja disunting S10 supaya `stub_registry` sinkron). Uji: golden OE `onboarding.golden.json` (seed SQL yang sama disisipkan ke DB OE, `POST get_desktop_page` user_limited lalu Administrator lalu workspace langkah hilang, Version dan Error Log job dari worker OE) -> uji DB `onboarding_desktop_page_golden_oe_db` dan `onboarding_langkah_hilang_workspace_missing_db` lulus, pin sidik jari manifest; bukti hidup Karat 19310 + `karat worker` atas DB `karat_m5s10` ber-seed: respons penuh (termasuk `cards`) keempat panggilan sama dengan OE, job menulis `is_complete` 1 + Version `true`, onboarding tanpa `allow_roles` gagal `MandatoryError` di kedua sisi (oracle juga), GET tidak meng-enqueue di kedua sisi. Cek workspace (worktree `target/wt-s10` di `c19a618` + berkas commit ini, `var` symlink ke `var/` utama): `cargo fmt --check` bersih (fmt `global_search.rs` S9 sudah beres), `cargo clippy --workspace --all-targets -D warnings` bersih (hanya peringatan manifest `unused dependency` `rpassword`/`fancy-regex` milik `karat-cli`/`karat-desk` yang sudah ada), `cargo test --workspace --no-fail-fast` 1.756 lulus 1 gagal = `client_write::tests::db::bulk_update_tidak_menelan_d4` (gagal di HEAD sejak `9566f0d` S9, dicatat handoff-g1fixb, bukan berkas S10), `cargo deny check` ok, `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` 13 lulus | selesai | (commit ini) |
| `docs/deviations.md` DEV-29 dipersempit (termasuk akibat `flags.commit` antrean Inline, review G1 4.4) dan DEV-47 baru; `docs/difftest.md` bagian "Worker Karat dan antrean job" (+ kalimat `settle` di bagian db_check); `scenarios/write/dbdiff.yaml` `tabError Log` masker `metadata` `background_job` (`job_id`, `job_name`, `queue`, `kwargs.method`, `kwargs.site`) dan komentar `tabDashboard Chart`; komentar DEV-29 di `write/delete/rest_basic`, `write/desk/workspace_widgets_admin`; handoff bagian 1, 2, Registri, Notice (RQ 2.6.1 BSD-2-Clause), Upstream map, Lingkungan. Bukti peralihan lebih luas: Karat vs Karat tanpa env untuk semua `write/` + `desk/` = 255 skenario, 254 lulus, 2.449 PASS; satu-satunya gagal `write/harness/ddl_modify` (Customize Form D-4 di kedua sisi, menunggu S16, tidak terkait antrean) | selesai | (commit ini) |

## 1. Antarmuka nyata

Semua di HEAD (tanpa perubahan signature `interfaces.md`; `JobQueue`, `EnqueueRequest`, `JobEnvelope`, `JobInfo`,
`run_enqueue` milik S5 dipakai apa adanya).

- `karat_jobs::{JobsBackend, BackendError, install, JOBS_BACKEND_ENV}`: `JobsBackend::parse(None | "")` = `Redis`
  sejak peralihan (`658f1a7`); `install(reg, backend, site_count)` memasang `InlineQueue` atau `RedisJobQueue`
  (klien Redis dibuat malas di runtime, tanpa koneksi saat start).
- `karat_jobs::queue`: `RedisJobQueue::{from_registry, with_clock, site_queue}` (impl `JobQueue`: `enqueue` =
  `run_enqueue` + `primary_action` QueueOverloaded, `push` tanpa cek ulang, `job_status`, `queue_len`, `delete_job`,
  `call_now`); `SiteQueue::{new, push, status, record, delete, len, ids, pending, dequeue, heartbeat, finish,
  truncate_failed, reap, worker_heartbeat, worker_gone, worker_seen_since}`; `JobsRedis::{query, eval}` (`EVALSHA`,
  cadangan `SCRIPT LOAD` saat `NOSCRIPT`); `RedisClients::get`; `JobsError::{Connection, Response}` (ke
  `FrappeError::internal`); `Outcome::{Finished, Failed(String)}`; `Dequeued`, `Reaped`, `JobRecord`;
  `redis_queue_url(site)` (bawaan `DEFAULT_REDIS_QUEUE` = `redis://127.0.0.1:11311` seperti upstream), `prefix(db)` =
  `<db>|karat:jobs:`, `failed_jobs_limit`, `unknown_job`, `monitor_system_health_action`, `ABANDONED_EXC_INFO`,
  `CONNECT_TIMEOUT` 2 detik, `RESPONSE_TIMEOUT` 5 detik.
- Skrip Lua `crates/karat-jobs/src/lua/{enqueue,dequeue,heartbeat,finish,reap,delete,truncate}.lua` (ARGV di kepala
  tiap berkas). Model kunci per DB site: `q:<antrean>` LIST, `job:<id>` HASH (`envelope`, `status`, `queue`,
  `created_at`/`enqueued_at`/`started_at`/`ended_at` ms, `attempts`, `worker`, `lease_token`, `exc_info`,
  `result_ttl`, `failure_ttl`), `started:<antrean>` ZSET tenggat lease, `finished:`/`failed:<antrean>` ZSET kedaluwarsa,
  `workers` ZSET + `worker:<nama>` HASH ber-TTL. Semua berprefiks `<db>|karat:jobs:` dan termasuk pola persisten Karat
  (tidak dihapus `clear_cache`).
- `karat_jobs::worker::{run, WorkerOptions, WorkerStats, WorkerError, spawn_worker_watch}`; konstanta
  `DEFAULT_VISIBILITY_TIMEOUT` 60, `DEFAULT_MAX_ATTEMPTS` 3, `DEFAULT_GRACE` 30 detik, `WORKER_SEEN_WINDOW` 30 detik.
  Config site yang dibaca: `redis_queue`, `job_visibility_timeout`, `job_max_attempts`, `rq_results_ttl` (bawaan 600),
  `rq_job_failure_ttl` (bawaan 7 hari), `rq_failed_jobs_limit` (bawaan 1.000), `max_queued_jobs` (lewat `run_enqueue`).
- `karat_jobs::execute::{execute, ExecOptions, Executed, MAX_RETRY (5), is_retryable, job_timeout, abandoned_error,
  log_abandoned}`.
- `karat_http::jobs_bridge::{JobErrorLog, TracingErrorLog, job_ctx, run_after_commit, db_err}`: `Ctx` job tanpa request
  (`RequestHead::none()`, user peng-enqueue, `JobInfo` di `ctx.job()`), runner after-commit job.
- `karat_cli::worker::{WorkerArgs, worker, parse_queues, PROTECTED_DBS}`; varian `Command::Worker`: `karat worker
  [--queue short,default,long] [--concurrency N] [--burst] [--grace DETIK] [--db-max-connections N]` (bawaan pool
  `concurrency + 2`); `karat serve` ber-backend `redis` memanggil `spawn_worker_watch` (WARN sekali tanpa heartbeat
  worker 30 detik).
- `karat_difftest::jobs_karat::{select, select_with, RedisKaratJobs, NoKaratJobs, backend_is_redis, karat_redis_addr,
  DEFAULT_BACKEND, PENDING_LUA, KaratJobsTarget}` (trait `KaratJobsProbe` dari S3).
- Job terdaftar (`Registry::job`): `frappe.model.delete_doc.delete_dynamic_links` (`karat_doc::delete::register_jobs`),
  `frappe.desk.reportview.delete_bulk` dan `frappe.desk.doctype.bulk_update.bulk_update._bulk_action` (karat-desk),
  `frappe.utils.dashboard.update_last_synced_on` (karat-desk, `job_id` + `deduplicate`).
- `CLI_DB_MAX_CONNECTIONS` 2 (`SiteRunner`, review G1 C12) ditinjau: cukup untuk backend `redis` (after-commit CLI hanya
  mendorong ke Redis, tanpa `Ctx` job in-process); `karat worker` memakai pool sendiri `concurrency + 2`.

## 2. Cara uji

```text
export PATH=$HOME/.cargo/bin:$PATH CARGO_BUILD_JOBS=4
# Uji unit dan DB (Redis Karat 6320, DB pribadi dari snapshot):
mysql -h127.0.0.1 -P3320 -uroot -pkarat-oracle -e 'DROP DATABASE IF EXISTS karat_m5s10'
KARAT_DB=karat_m5s10 KARAT_SITES_DIR=var/sites-karat_m5s10 scripts/karat-env.sh
KARAT_TEST_REDIS=redis://127.0.0.1:6320 KARAT_TEST_SITES=$PWD/var/sites-karat_m5s10 KARAT_DB_MAX_CONNECTIONS=4 \
  cargo test -p karat-jobs
KARAT_TEST_REDIS=redis://127.0.0.1:6320 cargo test -p karat-difftest jobs_karat
# Karat vs Karat dengan worker (bawaan backend redis; worker dinyalakan difftest.sh):
DIFFTEST_PORT=19310 DIFFTEST_DB=karat_m5s10 DIFFTEST_SITES_DIR=var/sites-karat_m5s10 DIFFTEST_RESTORE=karat \
  DIFFTEST_PRISTINE_DB=karat_m5s10_pristine KARAT_DB_MAX_CONNECTIONS=4 \
  scripts/difftest.sh --self-check --self-check-target karat --only write/delete/ --only write/bulk/ \
  --only write/harness/settle_job --only write/desk/workspace_widgets_admin
# Worker manual untuk Karat pribadi (DB karat_m5sNN tidak butuh ALLOW_KARAT_DEV):
KARAT_SITES=var/sites-karat_m5s10 KARAT_APPS=var/apps target/debug/karat worker --burst
```

Skenario dengan job terhadap OE butuh `scripts/oracle-sandbox.sh worker` sesudah `serve` (prosedur
[handoff-s02.md](handoff-s02.md) "Prosedur OE terbukti"; perintah persis di bagian 3).

## 3. Skenario

| Skenario | Isolasi | Isi | Status |
| --- | --- | --- | --- |
| `write/harness/settle_job_karat` (baru, M5) | shared | 2 KT Simple `${t}-01`/`-02` (v2 `name`), update membuat Version, `delete_items` 11 item (9 nama `${t}-xNN` tidak ada, dilewati tanpa galat) -> job `delete_bulk` -> `delete_dynamic_links` per dokumen yang terhapus dari dalam job; `db_check` `settle` 5000 atas KT Simple, Version, Deleted Document, Comment `Deleted`. Dirancang ulang 15 Des sesudah rancangan 11 dokumen gagal self-check OE (rantai 1 + 11 job melewati batas `settle`, Progres lanjutan kelima) | self-check OE 3/3; OE vs Karat 6/7 (1 gagal beban "belum idle 1 job"); Karat vs Karat lulus |
| `write/bulk/submit_missing_doc_error_log` (baru, M5) | reset | `submit_cancel_or_update_docs` `update` 20 nama (nama pertama ada, sisanya tidak): respons "enqueued", job memperbarui nama pertama (`qty` 7) lalu gagal `DoesNotExistError` di nama kedua -> Error Log `method` `frappe.desk.doctype.bulk_update.bulk_update._bulk_action` (`db_check` `settle`), dbdiff dengan masker `metadata` | self-check OE 9/12 (1 batas waktu, 2 basi tanpa galat tunggu, lihat Registri); OE vs Karat 7/7; Karat vs Karat lulus |
| `write/delete/*` (13), `write/bulk/*` (4 lama), `write/desk/workspace_widgets_admin` | sesuai berkas | dijalankan ulang dengan worker Karat; penanda `deviation: DEV-29` di `workspace_widgets_admin` langkah 20 (`body.message.last_synced_on`) dan `tabDashboard Chart` dbdiff dipertahankan karena nilainya tetap tidak deterministik di kedua sisi (waktu enqueue, dedup, worker asinkron), alasannya ditulis ulang di DEV-29 | Karat vs Karat lulus (19/19); OE vs Karat `--repeat 3`: semua tanpa realtime lulus kecuali gagal beban "belum idle" sesekali (`link_dynamic` 1/3, `workspace_widgets_admin` 1/6); `write/bulk/submit_cancel` dan `submit_error_log` (langkah realtime) tidak bisa di OE karena runner, diserahkan ke jendela G2 |

Prosedur di bawah sudah dijalankan agen kelima 15 Des 2026 (hasil di Progres "Lanjutan kelima"); sisanya hanya OE vs
Karat `write/bulk/submit_cancel` dan `write/bulk/submit_error_log` (langkah realtime) di jendela G2. Prosedur asli
(agen S10 lanjutan atau jendela G2), dari tree utama dengan biner HEAD (tree utama bisa memuat perubahan
belum di-commit tahap lain; worktree `target/wt-s10` di HEAD dengan `CARGO_TARGET_DIR=target/wt-s10-target`):

```text
S=/tmp/claude-1001/s/655688306844/scratchpad/m5-s10
export SANDBOX_STAGE=s10 SANDBOX_DB=karat_m5s10_oe SANDBOX_HTTP_PORT=19710 SANDBOX_REDIS_PORT=19810 SANDBOX_SOCKETIO_PORT=19910
scripts/oracle-sandbox.sh serve > $S/oe.env && eval "$(grep '^export ' $S/oe.env)"
# (1) K-M5-22: dua enqueue job_id sama tanpa dedup SEBELUM worker menyala, lalu hitung eksekusi.
cat > target/oe/s10/sites/research-m5-s10-dup.py <<'PY'
# K-M5-22 (review G1 4.4 S10): dua frappe.enqueue ber-job_id sama tanpa deduplicate sebelum worker menyala.
import frappe
from frappe.utils.background_jobs import enqueue, get_queue
frappe.init(site="oracle.localhost", sites_path=".")
frappe.connect()
frappe.set_user("Administrator")
for _ in range(2):
    enqueue("frappe.log_error", title="research-m5-s10-dup", job_id="research-m5-s10-dup")
frappe.db.commit()
q = get_queue("default")
print("JOB_IDS", [j for j in q.job_ids if "research-m5-s10-dup" in j])
print("COUNT", q.count)
frappe.destroy()
PY
scripts/oracle-sandbox.sh exec sh -c 'cd sites && ../env/bin/python research-m5-s10-dup.py'   # harapan JOB_IDS dua kali
scripts/oracle-sandbox.sh worker; scripts/oracle-sandbox.sh heartbeat
mysql -h127.0.0.1 -P3320 -uroot -pkarat-oracle karat_m5s10_oe -N -e \
  "select count(*) from \`tabError Log\` where method='research-m5-s10-dup'"                 # harapan 2 (RQ dua kali)
# (2) self-check OE (pristine karat_m5s10_pristine sudah ada dan cocok pristine-v5.sums):
DIFFTEST_RESET=all DIFFTEST_PRISTINE_DB=karat_m5s10_pristine DIFFTEST_ADMIN_DB=mysql://root:karat-oracle@127.0.0.1:3320 \
  DIFFTEST_KARAT_SITES=var/sites-karat_m5s10 target/debug/karat-difftest --self-check \
  --only-exact write/harness/settle_job_karat --only-exact write/bulk/submit_missing_doc_error_log
# (3) OE vs Karat dengan worker (difftest.sh menyalakan karat serve 19310 + karat worker), lalu gerbang flake:
DIFFTEST_PORT=19310 DIFFTEST_DB=karat_m5s10 DIFFTEST_SITES_DIR=var/sites-karat_m5s10 DIFFTEST_RESTORE=all \
  DIFFTEST_RESET=all DIFFTEST_PRISTINE_DB=karat_m5s10_pristine KARAT_NO_BUILD=1 \
  scripts/difftest.sh --only write/delete/ --only write/bulk/ --only-exact write/harness/settle_job_karat \
  --only-exact write/harness/settle_job --only-exact write/desk/workspace_widgets_admin --repeat 3
scripts/oracle-sandbox.sh down --drop
```

Yang perlu diperiksa di (2)/(3): `metadata` Error Log oracle untuk `_bulk_action` (`job_name`/`kwargs.method` harapan repr
`<function _bulk_action at 0x...>`, `queue` `<bench_id>:short`); bila bentuknya lain, sesuaikan masker
`scenarios/write/dbdiff.yaml` `tabError Log` (hunk S10), bukan skenarionya.

## Registri

- Tidak ada baris stub baru atau yang dihapus. `primary_action` "Monitor System Health" `QueueOverloaded` (review G1
  bagian 4.4 S10, K-M5-22) di-port (`dd4fb9d`), bukan dicatat sebagai stub. Permintaan ke ORCH/G2 (berkas tanpa
  pemilik gelombang 2): dok `crates/karat-core/src/jobs.rs:run_enqueue` langkah 7 masih menyebut "`primary_action` ...
  tidak dipasang ... tercatat di `docs/m5/handoff-s05.md`"; kini dipasang `RedisJobQueue::enqueue`
  (`crates/karat-jobs/src/queue.rs:enqueue_redis`), antrean Inline tetap tanpa tombol (batasnya tidak terjangkau
  karena `queue_len` Inline hanya menghitung envelope request itu).
- `docs/deviations.md`: DEV-29 dipersempit (S10; teks memuat akibat `flags.commit` antrean Inline, review G1 4.4) dan
  DEV-47 baru (worker at-least-once).
- Perluasan DEV-37 (milik S9, lewat gerbang): Error Log job gagal dari worker kini nyata di difftest
  (`write/bulk/submit_missing_doc_error_log`). Beda yang belum disebut teks DEV-37: `metadata.job_name` dan
  `metadata.kwargs.method` Karat = path bertitik method, oracle = `frappe.cstr(job.kwargs["method"])` = repr fungsi
  `<function _bulk_action at 0x...>` untuk `frappe.enqueue(<fungsi>)` (path bertitik hanya bila di-enqueue sebagai
  string); `metadata.queue` = `<bench_id>:<antrean>` dengan `bench_id` per sisi. `scenarios/write/dbdiff.yaml`
  `tabError Log` memasker kelimanya (`job_id`, `job_name`, `queue`, `kwargs.method`, `kwargs.site`).
- Dok basi di berkas milik tahap lain/tanpa pemilik (untuk G2): `crates/karat-cli/src/lib.rs:composed_registry` ("bawaan
  `inline`, `redis` ditolak sampai S10"), `crates/karat-jobs/src/inline.rs` kepala ("bawaan sampai peralihan S10"),
  `crates/karat-http/src/registry.rs` dok `job_queue` ("bawaan `inline`"); komentar skenario
  `scenarios/write/harness/settle_job.yaml`, `scenarios/write/desk/workspace_system_limited.yaml`, dan
  `scenarios/desk/realtime/delete_items_progress.yaml` masih menyebut Karat sinkron (DEV-29) padahal kini worker.
- Permintaan ke S3b/G2 (runner, bukan berkas S10): handshake socket.io realtime terhadap OE butuh runner membaca
  `DIFFTEST_ORACLE_SOCKETIO` (dicetak `oracle-sandbox.sh serve`); kini diarahkan ke `DIFFTEST_ORACLE_URL` (gunicorn OE,
  404), sehingga `write/bulk/submit_cancel` dan `write/bulk/submit_error_log` hanya bisa diverifikasi OE vs Karat di
  jendela G2 (oracle hidup 8020 lewat nginx). Temuan sama dengan handoff-s14 bagian 3.
- Pengamatan untuk S3b/G2 (W5 `oracle_jobs_idle`, belum terbukti cacat): dua dari dua belas self-check OE
  `write/bulk/submit_missing_doc_error_log` membaca satu sisi basi (job `_bulk_action` belum menulis) tanpa galat
  tunggu, artinya probe idle (`LLEN rq:queue:*` + `ZCARD rq:wip:*`) dua kali nol berjarak 200 ms padahal job belum
  selesai. MONITOR Redis OE selama 8 run berikutnya (semua lulus) menunjukkan celah push -> `rq:wip` 2-6 ms, jadi
  jendela "di tangan worker tetapi belum di registri" seharusnya tertutup oleh jarak 200 ms; penjelasan lain (job
  di-push sesudah probe kedua karena `enqueue` RQ di request yang belum selesai commit, atau beban host 10-15 dengan
  job tunggal OE 3-12 detik) belum diuji. Kegagalan batas waktu "belum idle" di set lama juga muncul hanya di bawah
  beban host bersama; tidak ada yang muncul di Karat vs Karat.
- **Usulan teks baris S-DESK-05 untuk gerbang (M5-D19 b; S10 hanya menambah kolom Lokasi `crates/karat-desk/src/nav/onboarding.rs:load`, `step_details`, `mark_as_completed_job`, `crates/karat-doc/src/module_onboarding.rs:on_update` supaya `stub_registry` tetap hijau, pola S15 `261e5ae`).** Kolom Perilaku butir (c) diganti menjadi: "(c) blok onboarding tanpa `onboarding_name`, tautan kartu ber-`country`, dan sisa onboarding (M5 S10 mem-port Module Onboarding yang belum selesai: `get_onboarding_doc`, `check_completion` meng-enqueue `mark_as_completed` sesudah commit, `get_step_details`, `is_work_done`): langkah dengan `step`/`module_onboarding` bukan str (`frappe.get_doc(doctype, None)`), langkah Create Entry yang `reference_document`-nya bukan DocType yang ada (`get_value` None lalu `can_import` -> `frappe.get_meta`), job `mark_as_completed` dengan telemetri Pulse aktif (`capture_onboarding_completed`, dicek sebelum menyimpan), dan `ModuleOnboarding.on_update` di `developer_mode` (`export_to_files`)". Kolom Guard: frasa "oracle v3 tidak punya ... blok onboarding" diganti "fixture tanpa Module Onboarding maupun Onboarding Step (uji DB menyisipkan barisnya sendiri); config site tanpa `pulse_api_key`, `developer_mode` 0". Kolom Lokasi seperti sekarang. "Dihapus di" tetap (butir (c) sisa tidak punya jangkar M5 baru; Pulse = telemetri, `developer_mode` = ekspor berkas modul).

## Notice

RQ 2.6.1 (BSD-2-Clause; diverifikasi dari `rq-2.6.1.dist-info/licenses/LICENSE` interpreter oracle Python 3.14.8,
`License-Expression: BSD-2-Clause`). Karat tidak menyalin kode RQ; skrip Lua dan worker meniru perilaku yang terlihat
dari luar (`Queue.enqueue_call`/`push_job_id`, `dequeue_any`, registri started/finished/failed, TTL, teks `exc_info`
"Moved to FailedJobRegistry, due to AbandonedJobError"). Usulan bagian untuk `THIRD_PARTY_NOTICES.md` (diterapkan
gerbang, sesuai kalimat bagian "Pustaka yang perilakunya ditiru"):

```text
## RQ 2.6.1 (`crates/karat-jobs/src/queue.rs`, `worker.rs`, `lua/*.lua`)

Perilaku antrean, registri job, dan teks status ditiru (bukan kode). Lisensi BSD-2-Clause:

Copyright 2012 Vincent Driessen. All rights reserved.

Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:

   1. Redistributions of source code must retain the above copyright notice,
      this list of conditions and the following disclaimer.

   2. Redistributions in binary form must reproduce the above copyright notice,
      this list of conditions and the following disclaimer in the documentation
      and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY VINCENT DRIESSEN ``AS IS'' AND ANY EXPRESS OR
IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT
SHALL VINCENT DRIESSEN OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT,
INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE
OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF
ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

The views and conclusions contained in the software and documentation are those
of the authors and should not be interpreted as representing official policies,
either expressed or implied, of Vincent Driessen.
```

## Upstream map

| Upstream | Karat |
| --- | --- |
| `frappe/utils/background_jobs.py:enqueue` (langkah 1-13), `_check_queue_size` (`primary_action`) | `karat_core::jobs::run_enqueue` (S5) + `crates/karat-jobs/src/queue.rs:enqueue_redis` |
| `get_queue`, `get_redis_conn`, `enqueue_call` (RQ `Queue.enqueue_call`, `_enqueue_job`, `push_job_id`) | `RedisJobQueue::push`, `SiteQueue::push`, `lua/enqueue.lua` |
| `get_job`, `get_job_status`, `is_job_enqueued`, `create_job_id`, `RQJob.delete` | `JobQueue::{job_status, delete_job}` impl, `SiteQueue::{status, record, delete}`, `lua/delete.lua` |
| RQ `Queue.dequeue_any`, `StartedJobRegistry` | `SiteQueue::dequeue`, `lua/dequeue.lua` (+ lease DEV-47) |
| RQ `Worker.heartbeat`/`maintain_heartbeats` | `SiteQueue::heartbeat`, `lua/heartbeat.lua`, `worker_heartbeat` |
| RQ `FinishedJobRegistry`/`FailedJobRegistry` (`result_ttl`, `failure_ttl`), `truncate_failed_registry` | `SiteQueue::finish`/`truncate_failed`, `lua/finish.lua`, `lua/truncate.lua` |
| RQ `StartedJobRegistry.cleanup` (AbandonedJobError) | `SiteQueue::reap`, `lua/reap.lua`, `execute::log_abandoned` (DEV-47) |
| `utils/background_jobs.py:execute_job` (retry deadlock/timeout maks 5, `log_error(title=method_name)`, commit) | `crates/karat-jobs/src/execute.rs:execute` |
| `start_worker`, `rq.Worker.work(burst)`, `frappe.init(site, is_job=True)` | `karat_jobs::worker::run`, `karat_http::jobs_bridge::job_ctx`, `karat_cli::worker::worker` |
| `frappe/commands/scheduler.py:start_worker` (`bench worker --queue --burst`) | `karat worker` (`crates/karat-cli/src/worker.rs`) |
| `model/delete_doc.py:delete_doc` -> `delete_dynamic_links` (`enqueue_after_commit`) | `crates/karat-doc/src/delete.rs` (enqueue + `register_jobs`) |
| `desk/reportview.py:delete_items` -> `delete_bulk` | `crates/karat-desk/src/delete_items.rs` |
| `desk/doctype/bulk_update/bulk_update.py:submit_cancel_or_update_docs` -> `_bulk_action` | `crates/karat-desk/src/bulk.rs` |
| `utils/dashboard.py:cache_source` -> `update_last_synced_on` (`job_id`, `deduplicate`) | `crates/karat-desk/src/nav/widgets.rs` |
| `boot.py` `is_job_enqueued` (`legacy_gravatar_cleanup`) | `crates/karat-desk/src/boot/keys.rs` |
| `desk/desktop.py:Workspace.get_onboarding_doc`, `get_onboardings`, `get_desktop_page` (`except DoesNotExistError` dari `get_onboardings`) | `crates/karat-desk/src/nav/onboarding.rs:onboarding_doc`, `onboardings`; `crates/karat-desk/src/nav/desktop_page.rs:desktop_page` |
| `desk/doctype/module_onboarding/module_onboarding.py:ModuleOnboarding.get_allowed_roles`, `required_steps_done`, `check_completion`, `mark_as_completed`, `capture_onboarding_completed` | `crates/karat-desk/src/nav/onboarding.rs:allowed_roles`, `required_steps_done`, `check_completion`, `mark_as_completed_job`, `pulse_enabled` |
| `module_onboarding.py:ModuleOnboarding.on_update` | `crates/karat-doc/src/module_onboarding.rs:on_update` |
| `desk/doctype/onboarding_step/onboarding_step.py:OnboardingStep.is_done`, `is_work_done`, `is_onboarding_done`, `get_record_filters`, `get_step_details`, `can_import` | `crates/karat-desk/src/nav/onboarding.rs:is_done`, `is_work_done`/`record_work_done`, `is_onboarding_done`, `record_filters`, `step_details`, `can_import` |

## Ukuran

Dihitung 15 Des 2026 di HEAD sesudah `4ee190c` (baris berkas, termasuk komentar dok; uji = modul `#[cfg(test)]`):

| Berkas | Kode | Uji |
| --- | --- | --- |
| `crates/karat-jobs/src/queue.rs` | 817 | 671 |
| `crates/karat-jobs/src/worker.rs` | 436 | 460 |
| `crates/karat-jobs/src/execute.rs` | 216 | 25 |
| `crates/karat-jobs/src/lua/*.lua` | 176 | - |
| `crates/karat-http/src/jobs_bridge.rs` | 91 | 46 |
| `crates/karat-cli/src/worker.rs` | 186 | 44 |
| `crates/karat-difftest/src/jobs_karat.rs` (harness) | 243 | 94 |
| Jumlah | ±2.165 | ±1.340 |
| S-DESK-05 (c): `crates/karat-desk/src/nav/onboarding.rs` | 424 | 218 (+ golden `onboarding.golden.json` 560 baris) |
| S-DESK-05 (c): `crates/karat-doc/src/module_onboarding.rs` | 67 | 50 |

Plan bagian 8: 1.800-2.500 (+ harness 300-500) kode, 700-1.000 uji. Kode di dalam perkiraan; uji di atas perkiraan (uji
Redis dan worker nyata). Belum termasuk hunk migrasi DEV-29 di karat-doc/karat-desk dan skrip harness.

## Lingkungan

- Mulai 14 Des 2026 malam, HEAD `02b67c7`, tree bersih; tidak ada proses `karat` atau container `karat-m5-s10-*` dari
  percobaan sebelumnya; disk root 9,8 GB tersisa.
- Lanjutan 15 Des 2026 08.20 WIB (agen S10 kedua): HEAD `effcd34`; perubahan belum di-commit milik S10 hanya empat berkas
  peralihan (diverifikasi lalu di-commit `658f1a7`). Worktree `target/wt-s10` dimajukan ke `effcd34` (patch peralihan
  diterapkan ulang; worktree hanya berisi salinan berkas S10) dan `CARGO_TARGET_DIR=target/wt-s10-target` (±10 GB di
  `/home`) dipakai ulang supaya build tidak terganggu perubahan belum di-commit tahap lain di tree utama. Disk root
  8,6 GB, `/home` 39 GB.
- DB `karat_m5s10` dipulihkan ulang dengan DROP + `karat-env.sh` tanpa `FORCE=1` (supaya `var/assets`/`var/apps`
  bersama tidak disalin ulang). Pelajaran: uji DB (`cargo test -p karat-http --test perm_two_appstate`) jangan
  dijalankan serentak dengan difftest atas DB yang sama (uji S15 itu gagal karena daftar KT Simple berubah di tengah,
  bukan karena peralihan).
- Lanjutan ketiga 15 Des 2026 ±13.55 WIB: HEAD `3f3fbc2`; tidak ada perubahan belum di-commit milik S10, tidak ada proses `karat`/worker, container `karat-m5-s10-*`, atau slot res-lock S10 dari percobaan sebelumnya. Worktree baru `target/wt-s10` di `3f3fbc2` dengan `CARGO_TARGET_DIR=target/wt-s10-target` (tree utama memuat perubahan belum di-commit S9/S11/G1-fix/G1-fix-b). DB `karat_m5s10` dari `karat-env.sh`, pristine `karat_m5s10_pristine` lewat `ensure_pristine_db` (cek manifest butuh `KARAT_DIFFTEST_BIN` karena `cargo` tidak ada di PATH skrip). Disk root 8,5 GB, `/home` 24 GB.
- Pembersihan 15 Des 09.40 WIB: tidak ada proses `karat`/worker atau container `karat-m5-s10-*` (OE tidak pernah menyala); tidak ada slot `res-lock` yang dipegang; `flush_karat_redis karat_m5s10` (32 kunci); DROP DATABASE `karat_m5s10`, `karat_m5s10_pristine` (dan `karat_m5s10_oe` bila ada), DROP USER `karat_m5s10`@`%`/`10.0.2.1`; `rm -rf var/sites-karat_m5s10`; `git worktree remove --force target/wt-s10` dan `rm -rf target/wt-s10-target` (±10 GB `/home` kembali). Agen lanjutan menyiapkan ulang: DB lewat `karat-env.sh` (bagian 2), pristine lewat `ensure_pristine_db karat_m5s10_pristine`, worktree baru bila tree utama tidak terkompilasi. Tidak ada login ke oracle hidup dan tidak ada dokumen `e2e-`/`research-m5-` di oracle hidup dari tahap ini.
- Lanjutan kelima 15 Des 2026 ±16.30-18.10 WIB (host baru reboot 16.27 WIB, beban 5-15): HEAD awal `9338f76`. Dipakai ulang dari agen sebelumnya: DB `karat_m5s10`, `karat_m5s10_pristine` (cocok `pristine-v5.sums`), `var/sites-karat_m5s10`, worktree `target/wt-s10` (dimajukan ke `9338f76` lalu `c19a618`) dengan `CARGO_TARGET_DIR=target/wt-s10-target`; uji DB di worktree butuh `var` (symlink ke `var/` utama), tanpa itu 7 uji `misc_db`/`pool_db`/`sidebar_db`/`cache_redis`/`doctype_validate` gagal palsu ("Module Desk not found"). OE `scripts/oracle-sandbox.sh` serve + worker + socketio 16.43-17.55 WIB (slot `oe` lewat `res-lock.sh hold`, detak tiap 240 detik), lalu `down --drop` (slot lepas, DB `karat_m5s10_oe` dihapus). Disk root 9,0-9,3 GB, `/home` 40 GB (80 GB sesudah target worktree dihapus). Tidak ada login ke oracle hidup dan tidak ada dokumen `e2e-`/`research-m5-` di oracle hidup dari tahap ini; skrip riset `research-m5-s10-*.py` hanya di direktori OE (terhapus `down --drop`).
- Pembersihan 15 Des ±18.10 WIB: proses `karat serve`/`worker` tahap ini berhenti (port 19310 bebas); OE turun, slot `oe` dilepas; `flush_karat_redis karat_m5s10`; DROP DATABASE `karat_m5s10`, `karat_m5s10_pristine`, `karat_m5s10_oe`, DROP USER `karat_m5s10`@`%`/`10.0.2.1`; `rm -rf var/sites-karat_m5s10`; `git worktree remove --force target/wt-s10` dan `rm -rf target/wt-s10-target`; salinan biner scratch dihapus (log scratch tetap). Agen lanjutan atau gerbang menyiapkan ulang lewat bagian 2.
