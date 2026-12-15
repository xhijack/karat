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
| Skenario `write/harness/settle_job_karat`, `write/bulk/submit_missing_doc_error_log` (ditulis, lulus Karat vs Karat 2/2, 16 PASS; belum di-commit sampai self-check OE); skenario lama `write/delete/*`, `write/bulk/*`, `write/desk/workspace_widgets_admin` dengan worker OE vs Karat dan `--repeat 3` | berjalan (menunggu slot `oe`: dipegang S09 dan S14, antre bersama S13 dan S3b sejak 08.48) | |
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

(diisi sesudah skenario masuk)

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

## Ukuran

(diisi di akhir tahap)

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
