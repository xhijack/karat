# Serah terima M5 tahap S11 (gelombang 2): Jobs III, cron, Scheduled Job Type, metode scheduler

S11 mengerjakan cron dan Scheduled Job Type M5 ([plan.md](plan.md) bagian 3.2 S11, FR-JOB-3 bagian SJT, controller
Scheduled Job Type `SPEC.md:411`, U5 K9, M5-D17): port croniter 6.0.0 (`karat-jobs/src/cron.rs`) dengan korpus emas
dari image oracle, `karat-jobs/src/sjt.rs` (`CRON_MAP`, `maintenance_offset`, `get_next_execution`,
`get_queue_name`), controller Scheduled Job Type `Ported` dan Scheduled Job Log `Plain` (`karat-doc`), handler job
`run_scheduled_job`, method `execute_event`/`skip_next_execution`, dan metode `frappe.utils.scheduler.{get_scheduler_status,
activate_scheduler}` serta `frappe.core.doctype.rq_job.rq_job.get_custom_queues` (`karat-desk/src/misc/scheduler.rs`).
Port 19311 (proses kedua 19411), DB `karat_m5s11`, OE 19711/19811/19911.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | cd28def |
| Baris `owners.tsv` S11 untuk hunk `Cargo.toml` crate (`sha1` di karat-jobs, `karat-jobs` di karat-doc), `Cargo.lock`, `docs/deps.md`, `crates/karat-doc/tests/d4_paths.rs` (lewat `-s ORCH`) | selesai | 667f4bd |
| Port croniter 6.0.0 (`cron.rs`) + generator korpus (`oracle/scripts/gen_croniter_golden.py`) + uji `tests/cron_golden.rs` | selesai (407 ekspresi, 227 sah, 2.380 `get_next` cocok; korpus dibangkitkan ulang identik 15 Des) | fc0b2cf |
| `sjt.rs` + uji (offset `oracle.localhost` 38, `karat.localhost` 34, port `test_scheduled_job_type.py`) | selesai (12 uji unit) | fc0b2cf |
| Controller Scheduled Job Type `Ported`, Scheduled Job Log `Plain`, `next_execution` virtual, `run_scheduled_job` | selesai (8 uji, 4 ber-DB; kelas exception croniter di `karat-core` lewat baris owners ORCH) | 4d645fe |
| Metode scheduler (`misc/scheduler.rs`: `get_scheduler_status`, `activate_scheduler`, `get_custom_queues`, registrasi `execute_event`/`skip_next_execution` dan job `run_scheduled_job`) + skenario baca `read/jobs/{scheduler_status,rq_permissions,scheduled_job_type_getdoc,scheduled_job_type_list,scheduled_job_log_list}` | selesai: self-check oracle hidup 5/5 (46 PASS), oracle hidup vs Karat pribadi 5/5 (46 PASS, 0 DEV); langkah `activate_scheduler`/`execute_event`/`skip_next_execution` dipindah ke `write/jobs/*` karena method itu reset-only (`scenario.rs:RESET_ONLY_METHODS`) | c0803e1 |
| Uji unit `misc/scheduler.rs` (`scheduler_disabled`/`scheduler_inactive`, `custom_queues`) dan uji DB jalur maintenance `run_scheduled_job` lewat `karat_jobs::execute::execute` (Error Log `method` = path job, metadata `background_job` `scheduled: true`, `Outcome::Failed`, tanpa SJL/`last_execution`) | selesai (3 uji; temuan `job_type` metadata kosong di `karat-doc/src/error_log.rs`, lihat bagian Permintaan) | fb086a4 |
| Skenario `write/jobs/{scheduled_job_type_stop,skip_next_execution,execute_event}` (reset) dan `desk/jobs_{rq_job_list,scheduled_job_type_form}` ditulis (langkah penolakan `activate_scheduler`/`execute_event`/`skip_next_execution` dari skenario baca dipindah ke sini) | ditulis, `--check` lulus; self-check OE belum (lihat baris OE) | bb2eee8 |
| Handoff bagian 1-3, Registri, Notice, Upstream map, Ukuran; baris S-QUERY-04 (teks RQ Job/RQ Worker; kolom Lokasi menyebut komentar `STUB S-QUERY-04` yang ditambah G1-fix-b `55b49bc` di `notifications.rs`, sehingga `stub_registry` sinkron lagi) | selesai | 3ade605, 6857ea6 |
| Cek HEAD `3ade605`+ di worktree `target/wt-s11`: `cargo clippy --workspace --all-targets -D warnings` bersih, `cargo test --workspace` 1.752 lulus 0 gagal, `cargo deny check` ok, `KARAT_STUB_GATE=M4 stub_registry` 13 lulus, uji DB S11 (`cron_golden` 1, `sjt` 12, `karat-doc scheduled_job_type` 8, `d4_paths` 29, `karat-desk misc::scheduler` 3) lulus; `cargo fmt --all --check` GAGAL hanya di `crates/karat-difftest/src/guard.rs:1215` (milik G1-fix-b, `34eb453`), bukan berkas S11; sesudah G1-fix-b `c73fbf5` `cargo fmt --all --check` untuk HEAD `ff23c06` bersih (kode lain tidak berubah sejak `3ade605`) | selesai | |
| Self-check Karat-vs-Karat (`--self-check-target karat`, `DIFFTEST_RESET=karat`, pristine `karat_m5s11_pristine` dicek `fixtures/pristine-v5.sums`, `karat worker` redis menyala) untuk `write/jobs/{skip_next_execution,scheduled_job_type_stop,execute_event}` dan `desk/jobs_scheduled_job_type_form`: 4/4 lulus, 52 PASS 0 FAIL 0 DEV (dbdiff ketiga skenario write lulus); `desk/jobs_rq_job_list` 6 PASS. Ini hanya membuktikan determinisme skenario dan dbdiff di Karat, bukan kesetaraan dengan oracle | selesai | |
| Self-check OE `write/jobs/*` + `desk/jobs_*`: tiga percobaan `oracle-sandbox.sh serve` (17.03-17.18, 17.18-17.33, 17.34-17.49 WIB) semuanya kode 3 (`res-lock.sh` menunggu 900 detik); kedua slot `oe` dipegang `OE-s27` (S3b, sejak 16.42 WIB) dan `OE-s10` (sejak 16.44 WIB), di percobaan 3 slot kedua pindah ke `OE-g1` (17.47 WIB); G1-fix-b dan S14 juga mengantre slot. OE `karat_m5s11_oe` tidak pernah dibuat. Diserahkan ke jendela G2 (bagian 3 "Untuk jendela G2"); lapor ORCH | diserahkan ke G2 | |

## 1. Antarmuka nyata

Semua di HEAD; tanpa perubahan signature `interfaces.md` (S11 tidak menyediakan kontrak bagian 1-10 untuk tahap lain
selain yang di bawah, semuanya baru).

- `karat_jobs::cron` (port croniter 6.0.0): `Cron::parse(expr) -> Result<Cron, CronError>` (= `croniter(expr)`),
  `Cron::get_next(start: PrimitiveDateTime) -> Result<PrimitiveDateTime, CronError>` (= `get_next(datetime,
  start_time=<naive>)`), `Cron::expanded()`; `CronError::{BadCron, NotAlpha, UnsupportedSyntax, BadDate,
  OutOfRange}` + `class_name()`, `qualified_name()`, `is_bad_cron()` (BadCron dan turunannya, yang ditangkap
  `ScheduledJobType.validate`).
- `karat_jobs::sjt`: `RUN_SCHEDULED_JOB` (path job), `CRON_MAP`, `cron_map(frequency, interval)`,
  `all_cron_format(interval)` (`*/{(scheduler_interval or 240) // 60} * * * *`), `maintenance_offset(site)` (`sha1(site)
  % 60`: `oracle.localhost` 38, `karat.localhost` 34), `rq_job_id(name)` (`scheduled_job||<name>`),
  `get_queue_name(frequency)`, `is_event_due(next, now)`, `parse_cron(expr)` (cache `lru_cache(croniter)`),
  `get_next_execution(site, frequency, cron_format, start, interval) -> Result<NextExecution, SjtError>`
  (`NextExecution { next, mutated_cron_format }`, asimetri Hourly/Daily Maintenance), `SjtError::{Cron, NoneCron,
  Type, Overflow}`.
- `karat_doc::scheduled_job_type` (controller `Ported`, `EVENTS` = validate, on_trash): `get_next_execution(ctx, doc)
  -> NextExecution { value, naive, mutated_cron_format }`, `refresh_next_execution`, `next_execution_field` (penyedia
  field virtual, registri `karat_doc::virtuals`), `is_job_in_queue`, `is_event_due`, `enqueue(ctx, doc, force)`,
  `execute(ctx, st)`, job `run_scheduled_job(ctx, kwargs)`, `doc_arg(raw)`, badan method `execute_event(ctx, raw) ->
  Json` dan `skip_next_execution(ctx, raw) -> DocState`, `cron_error`/`sjt_error` (galat croniter sebagai
  `ExcType::Croniter*`, kelas di `karat-core/src/error.rs` lewat baris owners ORCH `778dd58`), konstanta
  `STATUS_START/COMPLETE/FAILED`.
- `karat_doc::scheduled_job_log`: `Plain` (M5-D17), `DOCTYPE`.
- `karat_desk::misc::scheduler`: method `GET_SCHEDULER_STATUS` (`frappe.utils.scheduler.get_scheduler_status`),
  `ACTIVATE_SCHEDULER`, `GET_CUSTOM_QUEUES` (`frappe.core.doctype.rq_job.rq_job.get_custom_queues`), `EXECUTE_EVENT`,
  `SKIP_NEXT_EXECUTION` (param `doc` str wajib), job `run_scheduled_job` di `Registry::job`; fungsi publik
  `is_scheduler_disabled(ctx)`, `is_scheduler_inactive(ctx)`, `scheduler_disabled(config, system_settings)`,
  `scheduler_inactive(config, system_settings)`, `custom_queues(config)`. **Untuk S20** (`karat scheduler
  enable/disable/pause/resume/status`, tick scheduler): pakai `scheduler_inactive`/`scheduler_disabled` dan
  `karat_doc::scheduled_job_type::{enqueue, is_event_due}` alih-alih menulis ulang.

## 2. Cara uji

DB pribadi `karat_m5s11` (`FORCE=1 KARAT_DB=karat_m5s11 KARAT_SITES_DIR=var/sites-karat_m5s11 scripts/karat-env.sh`),
lalu dengan `KARAT_TEST_SITES=$PWD/var/sites-karat_m5s11`:

```text
cargo test -p karat-jobs --test cron_golden          # korpus croniter 6.0.0 (407 ekspresi, 2.380 get_next)
cargo test -p karat-jobs --lib sjt                   # offset, CRON_MAP, asimetri Maintenance, port test_scheduled_job_type.py
KARAT_TEST_SITES=... cargo test -p karat-doc --lib scheduled_job_type
    # next_execution_dari_snapshot_db, validate_seperti_oracle_db, skip_next_execution_menyimpan_cron_map_db,
    # execute_dan_run_scheduled_job_db (SJL Complete/Failed, create_log 0, run_scheduled_job, execute_event dedup,
    # maintenance_mode InReadOnlyMode, on_trash)
KARAT_TEST_SITES=... cargo test -p karat-desk --lib misc::scheduler
    # status_scheduler_dari_config_dan_system_settings, custom_queues_kunci_workers,
    # run_scheduled_job_maintenance_lewat_worker_db (karat_jobs::execute: Error Log background_job scheduled, failed)
oracle/scripts/gen_croniter_golden.py                # bangkitkan ulang korpus (perintah docker run --rm di kepala berkas)
```

Skenario baca (oracle hidup, kunci bersama otomatis di runner; `--only-exact` wajib, M5-D21):

```text
KARAT_DB_MAX_CONNECTIONS=4 karat serve --bind 127.0.0.1:19311 --sites var/sites-karat_m5s11
karat-difftest --self-check --only-exact read/jobs/scheduler_status --only-exact read/jobs/rq_permissions \
  --only-exact read/jobs/scheduled_job_type_getdoc --only-exact read/jobs/scheduled_job_type_list \
  --only-exact read/jobs/scheduled_job_log_list
# oracle vs Karat: tambah DIFFTEST_KARAT_URL=http://127.0.0.1:19311
#   DIFFTEST_KARAT_DB=mysql://root:karat-oracle@127.0.0.1:3320/karat_m5s11 DIFFTEST_KARAT_SITES=var/sites-karat_m5s11
```

Skenario `reset` dan `desk/` (OE, prosedur [handoff-s02.md](handoff-s02.md) "Prosedur OE terbukti"; worker kedua sisi
untuk `write/jobs/execute_event` dan `desk/jobs_scheduled_job_type_form`):

```text
export SANDBOX_STAGE=s11 SANDBOX_DB=karat_m5s11_oe SANDBOX_HTTP_PORT=19711 SANDBOX_REDIS_PORT=19811 \
  SANDBOX_SOCKETIO_PORT=19911
scripts/oracle-sandbox.sh serve > oe.env; eval "$(grep '^export ' oe.env)"; scripts/oracle-sandbox.sh worker
KARAT_DIFFTEST_BIN=<salinan> bash -c 'source scripts/harness.sh; ensure_pristine_db karat_m5s11_pristine'
karat worker --sites var/sites-karat_m5s11          # KARAT_JOBS_BACKEND bawaan redis (S10), bersama karat serve
DIFFTEST_RESET=all DIFFTEST_PRISTINE_DB=karat_m5s11_pristine \
DIFFTEST_ADMIN_DB=mysql://root:karat-oracle@127.0.0.1:3320 \
DIFFTEST_KARAT_SITES=var/sites-karat_m5s11 karat-difftest --self-check \
  --only-exact write/jobs/scheduled_job_type_stop --only-exact write/jobs/skip_next_execution \
  --only-exact write/jobs/execute_event --only-exact desk/jobs_rq_job_list \
  --only-exact desk/jobs_scheduled_job_type_form
# OE vs Karat: tambah DIFFTEST_KARAT_URL dan DIFFTEST_KARAT_DB, tanpa --self-check
scripts/oracle-sandbox.sh down --drop
```

## 3. Skenario

| Skenario | Isolasi | Status |
| --- | --- | --- |
| `read/jobs/scheduler_status` | shared | self-check oracle hidup lulus; oracle hidup vs Karat lulus (5 PASS) |
| `read/jobs/rq_permissions` | shared | self-check lulus; vs Karat lulus (3 PASS) |
| `read/jobs/scheduled_job_type_getdoc` | shared | self-check lulus; vs Karat lulus (24 PASS; job Maintenance tanpa nilai `next_execution`, beda nama site) |
| `read/jobs/scheduled_job_type_list` | shared | self-check lulus; vs Karat lulus (8 PASS; `get_group_by_count` multiset) |
| `read/jobs/scheduled_job_log_list` | shared | self-check lulus; vs Karat lulus (6 PASS) |
| `write/jobs/scheduled_job_type_stop` | reset | Karat-vs-Karat lulus (20 PASS termasuk dbdiff); self-check OE belum (slot), diserahkan ke G2 |
| `write/jobs/skip_next_execution` | reset | Karat-vs-Karat lulus (13 PASS termasuk dbdiff); self-check OE belum (slot), diserahkan ke G2 |
| `write/jobs/execute_event` | reset, worker | Karat-vs-Karat lulus (12 PASS termasuk dbdiff); verifikasi otoritatif di jendela G2 dengan worker kedua sisi (plan S11) |
| `desk/jobs_rq_job_list` | shared (desk/, OE/jendela) | Karat-vs-Karat lulus (6 PASS); self-check OE belum (slot), diserahkan ke G2; daftar RQ Job ditunda bersama D-4 S-QUERY-04 |
| `desk/jobs_scheduled_job_type_form` | reset, worker | Karat-vs-Karat lulus (7 PASS); self-check OE belum (slot), diserahkan ke G2 |

**Untuk jendela G2** (plan 3.3 G2, butir `execute_event` dengan worker di kedua sisi): jalankan kelima skenario
`write/jobs/*` dan `desk/jobs_*` di run berpemulihan dengan worker oracle dan `karat worker`. `write/jobs/execute_event`
dan `desk/jobs_scheduled_job_type_form` memakai `settle: 5000` pada db_check sesudah `execute_event`. Urutan yang
disarankan: self-check OE dulu (skenario belum pernah dijalankan terhadap oracle), lalu OE/oracle vs Karat. Titik yang
paling mungkin berbeda dan belum terbukti terhadap oracle: (a) Scheduled Job Log `Failed` untuk method yang tidak ada
(`execute_event` langkah 3): oracle gagal di `frappe.get_attr` dengan traceback Python, Karat dengan `ImportError`
(S-JOB-01/S20); db_check sengaja hanya membandingkan `status`, `scheduled_job_type`, `owner`, dan baris SJL terhapus
lagi lewat `on_trash` di langkah 4, tetapi dbdiff tetap melihat `tabDeleted Document` dari penghapusan job; (b) Version
dari `skip_next_execution` (quirk `cron_format` tersimpan) dan `savedocs` form; (c) `activate_scheduler` menulis
`pause_scheduler` ke `site_config.json` site OE (bukan DB). Bila self-check OE menunjukkan ketidakdeterministikan
oracle, perbaiki skenario (bukan longgarkan) dan catat di handoff G2.

Skenario baca `read/jobs/scheduled_job_type_getdoc` mewujudkan "`ignore` beralasan untuk `next_execution` job
Maintenance" (plan S11 syarat selesai) sebagai pilihan path `expect_same` yang menghilangkan nilai `next_execution`
(key-nya tetap dibandingkan lewat `$keys`) dengan alasan di kepala berkas: offset `sha1(site) % 60` beda karena nama site
(`oracle.localhost` 38, `karat.localhost` 34), bukan beda perilaku, jadi tidak ada DEV yang bisa dirujuk entri `ignore`
(runner mewajibkan `deviation` yang barisnya menyebut path, `scenario.rs:validate_ignore`). Nilainya diuji unit di
`sjt.rs` dan `scheduled_job_type.rs`.

## Registri

Baris milik S11 yang diubah langsung: **S-QUERY-04** (teks: daftar RQ Job dan RQ Worker di Desk disebut eksplisit,
tetap M7; method lain di halaman RQ Job di-port S11; `3ade605`), dan kolom Lokasinya kini menyebut
`crates/karat-desk/src/misc/notifications.rs:none_fieldname_external_links` (komentar `STUB S-QUERY-04` dari G1-fix-b
`55b49bc`; `6857ea6`). Bila G1-fix-b mengubah komentar itu, Lokasi ikut disesuaikan (aturan 3-4 `stub_registry`).

Baris multi-tahap (agen gerbang menerapkan, M5-D22 a):

- **S-DOC-12**: Scheduled Job Type `Ported` (`crates/karat-doc/src/scheduled_job_type.rs`, `validate`, `on_trash`) dan
  Scheduled Job Log `Plain` (`scheduled_job_log.rs`, M5-D17) keluar dari daftar controller Unported M5.
- **S-DOC-16**: `Scheduled Job Type.next_execution` nyata (penyedia `karat_doc::scheduled_job_type::next_execution_field`
  di `karat_doc::virtuals::VirtualRegistry::builtin`, dihitung saat dokumen dimuat dan di akhir `validate`; `cron_format`
  tidak dimutasi di jalur muat karena `as_dict` upstream menyerialkan `cron_format` lebih dulu, jobs.md 3.2). Uji
  `crates/karat-doc/tests/d4_paths.rs:as_dict_field_virtual` kini memakai field virtual yang tidak terdaftar (hunk S11,
  baris owners ORCH `667f4bd`).
- **S-HTTP-02**: keluar dari daftar method 501: `frappe.utils.scheduler.get_scheduler_status`, `activate_scheduler`,
  `frappe.core.doctype.rq_job.rq_job.get_custom_queues`, `frappe.core.doctype.scheduled_job_type.scheduled_job_type.
  execute_event`, `skip_next_execution` (bila disebut).
- **DEV-37** (perluasan lewat gerbang, baris S9): `details` Scheduled Job Log `Failed` (`ScheduledJobType.
  update_scheduler_log`, `frappe.get_traceback(with_context=True)`) berisi teks galat gaya Karat
  (`FrappeError::to_string`), bukan traceback Python; `debug_log` tidak ditulis (`frappe.debug_log` hanya terisi mode
  debug upstream). Error Log job `run_scheduled_job` (jalur maintenance) bermetadata `background_job` dengan
  `scheduled: true`.
- **Untuk S20 (S-JOB-01, plan 4.2)**: `execute_event` untuk Scheduled Job Type ber-method `scheduler_events` yang belum
  di-port saat ini meng-enqueue `run_scheduled_job`, lalu `frappe.get_attr` padanan (`JobQueue::call_now`) gagal
  `ImportError` sehingga SJL `Failed` (bila `create_log`) atau hanya `last_execution` (bila tidak); oracle menjalankan
  method itu. Baris S-JOB-01 S20 ("`execute_event` untuk method itu D-4") menutup beda ini. Skenario S11 menghindarinya
  (method tidak ada di kedua sisi, atau `sync_global_search` yang sudah di-port S9).

## Permintaan ke tahap lain

- **S9 (pemilik `crates/karat-doc/src/error_log.rs`) atau gerbang G2**: `metadata()` cabang `background_job` membaca
  `job_type` dari `job.kwargs["kwargs"]["job_type"]` (bentuk `queue_args` RQ upstream, `utils/error.py:
  get_error_metadata` 146-148), padahal `JobInfo.kwargs` Karat = kwargs method (`karat-http/src/after_commit_jobs.rs:
  as_job_ctx` mengisi `kwargs: env.kwargs`). Akibatnya Error Log job `run_scheduled_job` Karat ber-`job_type` `""`,
  oracle berisi path method (mis. `frappe.model.utils.user_settings.sync_user_settings`). Perbaikan satu baris:
  `job.kwargs.get("job_type")`; uji `metadata_job_dan_fingerprint` membangun `JobInfo.kwargs` dengan kunci `kwargs`
  bersarang (bentuk queue_args) sehingga tidak menangkapnya. Uji S11 `run_scheduled_job_maintenance_lewat_worker_db`
  sengaja hanya memeriksa ada-tidaknya kunci `job_type`.

## Notice

croniter 6.0.0 (port `crates/karat-jobs/src/cron.rs`; korpus emas `crates/karat-jobs/tests/data/croniter.v6.0.0.json`
dibangkitkan dari pustaka yang terpasang di image oracle). Lisensi MIT, berkas `croniter-6.0.0.dist-info/LICENSE` di
image `karat-oracle:v16.63.1` (`env/lib/python3.14/site-packages`), METADATA `Author: Matsumoto Taichi, kiorky`,
`License: MIT License`. Teks untuk `THIRD_PARTY_NOTICES.md` (agen gerbang):

```text
croniter 6.0.0 (https://github.com/kiorky/croniter)

Copyright (C) 2010-2012 Matsumoto Taichi

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

Dependency `sha1` dan `time` di karat-jobs sudah ada di workspace (tanpa crate baru; `docs/deps.md` kolom "Dipakai di").

## Upstream map

| Upstream | Karat |
| --- | --- |
| `croniter/croniter.py:croniter.__init__`, `_expand`, `expand` | `karat_jobs::cron::Cron::parse` |
| `croniter/croniter.py:croniter.get_next`, `_get_next`, `_calc` (naive, `day_or=True`) | `karat_jobs::cron::Cron::get_next` |
| `croniter/croniter.py:CroniterError`, `CroniterBadCronError`, `CroniterNotAlphaError`, `CroniterUnsupportedSyntaxError`, `CroniterBadDateError` | `karat_jobs::cron::CronError`, `karat_core::ExcType::Croniter*` |
| `frappe/core/doctype/scheduled_job_type/scheduled_job_type.py:parse_cron` (`lru_cache(croniter)`) | `karat_jobs::sjt::parse_cron` |
| `scheduled_job_type.py:ScheduledJobType.get_next_execution` (CRON_MAP, `maintenance_offset`, asimetri Maintenance) | `karat_jobs::sjt::get_next_execution`, `karat_doc::scheduled_job_type::get_next_execution` |
| `scheduled_job_type.py:ScheduledJobType.next_execution` (properti) | `karat_doc::scheduled_job_type::next_execution_field` (registri `karat_doc::virtuals`) |
| `scheduled_job_type.py:ScheduledJobType.validate`, `on_trash` | `karat_doc::scheduled_job_type::{validate, on_trash}` |
| `scheduled_job_type.py:ScheduledJobType.enqueue`, `is_event_due`, `is_job_in_queue`, `rq_job_id`, `get_queue_name` | `karat_doc::scheduled_job_type::{enqueue, is_event_due, is_job_in_queue}`, `karat_jobs::sjt::{rq_job_id, get_queue_name, is_event_due}` |
| `scheduled_job_type.py:ScheduledJobType.execute`, `log_status`, `update_scheduler_log` | `karat_doc::scheduled_job_type::{execute, log_status, update_scheduler_log}` |
| `scheduled_job_type.py:execute_event`, `skip_next_execution` | `karat_desk::misc::scheduler::{execute_event, skip_next_execution}` -> `karat_doc::scheduled_job_type::{execute_event, skip_next_execution}` |
| `scheduled_job_type.py:run_scheduled_job` | `karat_doc::scheduled_job_type::run_scheduled_job` (job terdaftar di `karat_desk::misc::scheduler::register`) |
| `frappe/core/doctype/scheduled_job_log/scheduled_job_log.py:ScheduledJobLog` | `karat_doc::scheduled_job_log` (`Plain`) |
| `frappe/utils/scheduler.py:get_scheduler_status`, `activate_scheduler`, `is_scheduler_inactive`, `is_scheduler_disabled`, `enable_scheduler`/`toggle_scheduler` | `karat_desk::misc::scheduler::{get_scheduler_status, activate_scheduler, is_scheduler_inactive, is_scheduler_disabled, scheduler_inactive, scheduler_disabled}` |
| `frappe/installer.py:update_site_config` (dari `activate_scheduler`) | `karat_core::config::update_site_config` lewat `karat_desk::misc::scheduler::update_site_config` |
| `frappe/core/doctype/rq_job/rq_job.py:get_custom_queues` | `karat_desk::misc::scheduler::{get_custom_queues, custom_queues}` |

## Ukuran dibanding plan bagian 8

Plan: 1.300-1.800 baris kode, 700-1.000 baris uji (+ korpus), ±10 skenario. Realisasi (baris berkas, kode = sebelum
`#[cfg(test)]`): kode 2.006 (`cron.rs` 989, `sjt.rs` 233, `scheduled_job_type.rs` 592, `scheduled_job_log.rs` 15,
`misc/scheduler.rs` 177), uji 1.039 (unit di berkas yang sama 939 + `tests/cron_golden.rs` 100), korpus
`croniter.v6.0.0.json` 13.600 baris, generator 224 baris, 10 skenario (5 baca, 3 reset, 2 desk). Kode 11% di atas batas
atas (croniter port lebih besar dari perkiraan: dua cabang `t1`/`t2`, `#`/`L<n>`, `R`, alias), jauh di bawah ambang 3x.

## Lingkungan

- **Proses dan port**: `karat serve` 127.0.0.1:19311 dan `karat worker` (backend Redis bawaan S10) dari salinan binary
  di scratch; keduanya dihentikan (pid sendiri), sesi Karat di-logout lebih dulu. Port 19411 tidak dipakai. OE
  19711/19811/19911 tidak pernah menyala (tiga percobaan `oracle-sandbox.sh serve` kode 3, lihat Progres), jadi tidak
  ada `down --drop` dan tidak ada slot `res-lock` yang dipegang S11 (`res-lock.sh status` dicek sesudahnya).
- **Oracle hidup**: hanya skenario baca (`read/jobs/*`, token `user_sysmgr`/`user_limited`, kunci bersama otomatis).
  Dicek sesudahnya: tidak ada Scheduled Job Type/Log ber-nama atau ber-method `e2e-`/`research-m5-`/`s11` dan tidak ada
  sesi `user_sysmgr` tertinggal.
- **DB**: `karat_m5s11` (pribadi) dan `karat_m5s11_pristine` (pristine reset, dicek `fixtures/pristine-v5.sums`)
  di-`DROP`; user DB `karat_m5s11`@`%` di-`DROP` (`@'10.0.2.1'` tidak ada, `DROP USER IF EXISTS`). `karat_m5s11_oe` tidak
  pernah dibuat.
- **Redis**: hanya 127.0.0.1:6320 prefiks `karat_m5s11|`; `flush_karat_redis karat_m5s11` menghapus 9 kunci di akhir
  (13 kunci di pemulihan antara).
- **Berkas**: `var/sites-karat_m5s11` dihapus; worktree `target/wt-s11` dilepas (`git worktree remove`) dan target
  pribadi `target/wt-s11-target` (13 GB, disk `/home`) dihapus.
- **Ditolak, perlu tindakan manual**: `rm -rf` salinan binary `karat`/`karat-difftest` dan dump difftest di direktori
  scratch sesi (`.../scratchpad/m5-s11/bin` dan `.../m5-s11/dump-kk`, sekitar 169 MB di disk root) ditolak pemeriksa
  izin dua kali (dengan variabel shell dan dengan path literal); tidak dicoba cara lain. Mohon ORCH/user menghapusnya
  (atau biarkan pembersihan scratch sesi).
- **Disk root**: 9,0 GB bebas saat dicek 17.24 WIB (di atas ambang lapor 8 GB); tidak ada build di disk root.
- **Docker**: tidak ada container yang dijalankan di sesi lanjutan ini (generator korpus memakai `docker run --rm` di
  sesi awal); tidak ada penolakan izin docker.
- **Uji**: workspace diuji di worktree pribadi pada `3ade605` (lihat Progres). Sampai HEAD `2d44f4e` satu-satunya
  perubahan berkas Rust adalah `c73fbf5` (rustfmt `guard.rs`, G1-fix-b); sisanya `docs/`, `scenarios/write/harness/`,
  `scripts/commit-own-test.sh`. `cargo fmt --all --check` HEAD `ff23c06` bersih.
