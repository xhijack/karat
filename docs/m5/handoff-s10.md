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
| Skenario `write/harness/settle_job_karat`, `write/bulk/submit_missing_doc_error_log`; skenario lama `write/delete/*`, `write/bulk/*`, `write/desk/workspace_widgets_admin` dengan worker | belum | |
| `docs/deviations.md` DEV-29 dipersempit dan DEV-47; `docs/difftest.md` bagian worker | belum | |

## 1. Antarmuka nyata

(diisi sesudah kode masuk)

## 2. Cara uji

(diisi sesudah kode masuk)

## 3. Skenario

(diisi sesudah skenario masuk)

## Registri

(diisi)

## Notice

(diisi)

## Upstream map

(diisi)

## Ukuran

(diisi di akhir tahap)

## Lingkungan

- Mulai 14 Des 2026 malam, HEAD `02b67c7`, tree bersih; tidak ada proses `karat` atau container `karat-m5-s10-*` dari
  percobaan sebelumnya; disk root 9,8 GB tersisa.
