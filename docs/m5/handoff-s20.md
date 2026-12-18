# Serah terima M5 tahap S20 (gelombang 3): Jobs IV, scheduler, CLI scheduler, job terjadwal, Submission Queue, acceptance 3

S20 mengerjakan Jobs IV M5 ([plan.md](plan.md) bagian 3.2 S20, M5-D9 d dan f, M5-D2 butir 3, U7, U8 b, FR-JOB-3,
FR-CLI-1, FR-CLI-5, FR-CLI-10, K-M5-35): scheduler `karat-jobs/src/scheduler.rs` (lease pemimpin Redis, slot atomik,
DEV-52, DEV-53) dan manifest `scheduler_events` (`manifest.rs`, S-JOB-01, S-JOB-02), perintah `karat schedule`,
`karat dev`, `karat scheduler ...`, job terjadwal (`deferred_insert.save_to_db`, `sync_user_settings`,
`clear_expired_sessions`, `clear_notifications`, `check_for_update` dan NoOp terjaga), Submission Queue (S-DOC-18),
uji hitam acceptance 3 `crates/karat-cli/tests/scheduler_two_procs.rs`, `dev_smoke.rs`, dan spec
`e2e/tests/desk-jobs-scheduler.spec.ts` (K-M5-35). Port 19320 (proses kedua 19420), DB `karat_m5s20` dan
`karat_m5s20_sched`, OE 19720/19820/19920.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | a0c520f |
| Manifest `scheduler_events` (`karat-jobs/src/manifest.rs`): 42 method, status Ported/NoOpGuarded/Unported/Permanen, WARN sekali per proses, handler NoOp terjaga (`monitor.flush`, `send_queued_events`, `update_link_count`, `check_for_update`), handler D-4 Unported (`register_unported`), `has_app_update_notifications` (SISMEMBER) | selesai (registrasi di `karat_cli::registry` menyusul bersama perintah CLI) | f5bc519 |
| Scheduler (`karat-jobs/src/scheduler.rs`, M5-D9 d): `get_scheduler_tick`, `sleep_duration` (240 dirata 4 menit UTC), lease pemimpin per site (skrip `sched_lease`, L = max(3 x tick, 10 s), kedaluwarsa logis jam pemanggil), skrip slot atomik `enqueue_scheduled` (cek ulang token, dedup queued/started, pagar slot, isi `enqueue.lua` dibungkus fungsi), inactive (config dibaca ulang + `tabSingles`), SJT `stopped = 0` diacak, BadCron/BadDate (DEV-52)/Abort, WARN Unported; uji `FixedClock` + Redis nyata (lease, slot, pemimpin lama bangun sesudah lease diambil) dan uji sifat urutan kejadian berbenih | selesai | 20cf24e |
| Job `sync_user_settings` (`karat-meta/src/user_settings.rs`, S-META-02): fungsi `register`. Baris pemanggil `user_settings::register(reg)` di `karat-meta/src/lib.rs` sempat ikut ter-commit G2-fix `c9b90c1` lalu dikeluarkan G2-fix `e0f57ec`; baris itu masuk lagi di commit job terjadwal di bawah | selesai | 1991dc8 |
| Perintah `karat schedule`, `karat dev`, `karat scheduler enable/disable/pause/resume/status`, `enable-scheduler`, `disable-scheduler` (`karat-cli/src/{schedule,dev,scheduler_cmd}.rs`, penolakan DB `karat_dev`/`karat_difftest`/`karat_citest` tanpa `ALLOW_KARAT_DEV=1`, daftar site di baris log pertama); job `save_to_db` + fallback `insert_record` (S-MISC-04), `clear_expired_sessions` dan `clear_notifications` (S-AUTH-10), `has_app_updates` boot dari SISMEMBER (S-BOOT-18), registrasi manifest di `karat_cli::registry`; registri: hapus S-BOOT-18, S-META-02, S-AUTH-10, S-MISC-04, tambah S-JOB-01, S-JOB-02 | selesai (status ADR 0003 menunggu ORCH, bagian Registri) | f2f2e94 |
| DEV-52 dan DEV-53 di `docs/deviations.md`; `schedule_jobs_based_on_activity`/`is_dormant` (site berdomain Frappe Cloud tanpa `developer_mode` dengan `dormant_days`: tick tidak meng-enqueue bila job terakhir < 24 jam) | selesai | 46b68f6 |
| Uji hitam acceptance 3 `crates/karat-cli/tests/scheduler_two_procs.rs` (M5-D2 butir 3, U8 b): DB pribadi `karat_m5s20_sched`, salinan sites sementara ber-`scheduler_tick_interval` 1, SJT `save_to_db` Cron `* * * * * */2` `create_log` 1 (SJT lain dihentikan sementara lalu dipulihkan), dua `karat schedule` + satu `karat worker`, `SIGSTOP` pemimpin detik 8,5, `SIGCONT` detik 22,5, `karat scheduler disable` detik 40; pemeriksa I0-I4 dari log JSON ketiga proses, sampel pemegang `<db>\|karat:sched:leader` tiap 250 ms, dan SJL; run yang terganggu host (tick macet > 1 dtk, job > 1 periode) diulang paling banyak 3 kali, galat keselamatan tidak pernah diulang; baris `acceptance:3` ke stdout. Pemeriksa diuji data sintetis (tanpa pengalihan, enqueue proses lama tanpa lease, eksekusi ganda sesudah `SIGCONT`, slot hilang tanpa catatan dedup, log sesudah disable, gangguan host). Scheduler: baris debug `tick scheduler` per tick (dipakai pemeriksa), `tz_offset_s` dibulatkan, query `is_dormant` hanya untuk domain Frappe Cloud. Route History, Access Log, API Request Log `Plain` di `ControllerRegistry::builtin` (`insert_record` `save_to_db`), uji manifest dan `insert_record` DB. Lulus tiga kali berturut-turut 16 Des 09.22-09.25 (I0 pengalihan 10,0/9,2/9,5 dtk, 12/13/14 slot grid tereksekusi, 0 digabung) | selesai | de48ea4 |
| Uji `karat dev` `crates/karat-cli/tests/dev_smoke.rs` (FR-CLI-5, A8): salinan sites ber-`scheduler_tick_interval` 1 atas DB pribadi dari pristine; `karat dev --port` (`KARAT_DEV_SMOKE_PORT`, bawaan port bebas OS supaya aman di CI; tahap memakai 19320); baris log pertama berisi daftar site; login HTTP Administrator; `execute_event` SJT `save_to_db` (`create_log` 1) -> `job selesai` di log proses yang sama dan tepat satu SJL `Complete`; `karat scheduler enable` + Cron `* * * * * */2` -> satu `slot di-enqueue` yang dikerjakan, lalu `disable`; logout; nol `Karat M1:`; SIGTERM -> exit 0 dan "sinyal berhenti diterima" dalam `--grace` 10 + 5 dtk. SJT, SJL uji, dan kunci Redis `karat:sched:*`/`karat:jobs:*` dipulihkan juga saat gagal. Lulus tiga kali (4,0-4,1 dtk) | selesai | 471b30e |
| `karat scheduler enable/disable` (`toggle_scheduler`) menerbitkan invalidasi bus L1 Singles `System Settings` sesudah commit dan rollback (D-13): `karat serve`/`karat worker` yang sedang hidup kini membaca `enable_scheduler` baru tanpa restart (temuan saat uji Submission Queue: `savedocs` Submit langsung, bukan diantre, karena L1 serve basi). Diperiksa manual di `karat_m5s20`: `get_scheduler_status` serve 19320 berubah `active` -> `inactive` -> `active` mengikuti `disable`/`enable` dari proses CLI | selesai | 5cd0a37 |
| Submission Queue (S-DOC-18 dihapus; FR-JOB-1 `queue_in_background`, `SPEC.md:367`): `crates/karat-doc/src/submission_queue.rs` (controller `Ported`: override `insert(to_be_queued_doc, action)` lewat `lifecycle::insert_with`, `after_insert` = `queue_action("background_submission")`, properti virtual `created_at`/`enqueued_by`, method `unlock_doc`; `Document.check_if_locked` di `save`/`discard`, `lock`/`unlock` berkas `sites/<site>/locks/<sha224>.lock`; job `frappe.model.document.execute_action`; `background_submission` dengan `Failed` + `exception`, `notify` realtime <= 60 dtk atau Notification Log; `queue_submission`, `get_latest_submissions`, `unlock_document` POST; `release_document_locks` hook `after_job` lewat `LockedDocuments` yang dibuang bersama `Ctx` job). Jalur: `savedocs` Submit dan `form.save.cancel` (`karat-desk/src/form/save.rs`) serta aksi massal `submit` (`bulk.rs`, pesan "Queuing {doctype} for Submission") meng-antre bila DocType ber-`queue_in_background` dan scheduler aktif. Skenario `read/jobs/submission_queue_latest` 8/8 oracle vs Karat. Uji unit SHA-224 (vektor NIST dan hashlib), signature, `format_tb`, payload, umur lock, pelepasan lock job. Manual di `karat_m5s20`: antre cancel `Finished`, submit gagal `Failed` + `exc` `MandatoryError`, aksi massal 20 dokumen: lock dilepas di akhir job `short` sebelum job `execute_action` jalan, lalu 20 `Finished` | selesai | 1f991d5 |
| Spec `e2e/tests/desk-jobs-scheduler.spec.ts` (K-M5-35, plan 5.2, `@M5`): tes baca (form Scheduled Job Type `sync_user_settings` dicari lewat `method`, grup Actions = Execute dan Skip Next Execution; daftar Scheduled Job Log; daftar RQ Job: indikator "Scheduler: Inactive" merah, Actions = Remove Failed Jobs dan Enable Scheduler), tes tulis Execute (alert "Execute Complete", tepat satu Scheduled Job Log baru `Complete` dari worker, baris daftar berindikator Complete, `last_execution` terisi) dan tes tulis Enable Scheduler (konfirmasi, alert "Enabled Scheduler", muat ulang: "Scheduler: Active" hijau tanpa tombol; pemulihan `enable_scheduler` 0 lewat `frappe.client.set_value`). Langkah tulis dilewati di oracle hidup (juga di jendela: `activate_scheduler` membangunkan container scheduler oracle). Data daftar RQ Job (`reportview.get`/`get_count` DocType virtual, D-4 S-QUERY-04 M7, `Karat M1:` menggagalkan H9) dijawab spec dengan daftar kosong di kedua target. Karat 19320 + worker: 3/3 | selesai | 3ad86f3 |
| Registri aturan 7: penanda "baris dihapus S20" di ADR 0003 untuk S-BOOT-18, S-META-02, S-AUTH-10, S-MISC-04, S-DOC-18 (baris owners.tsv lewat ORCH `afb438d`) | selesai | 6f20bbf |
| Bukti ulang di HEAD `6f20bbf` dan handoff lengkap (bagian 1-3, Notice, Upstream map, Ukuran, Lingkungan): `scheduler_two_procs` 3/3 berturut-turut (I0 10,0 dtk), `dev_smoke`, uji crate S20, `read/jobs/*` oracle hidup vs Karat 7/7, spec OE 9/9 dan Karat 9/9 (`--repeat-each=3`), oracle hidup 1 lulus + 2 dilewati; konsolidasi `deferred_insert` ganda dinilai (tidak digabung, bagian 1); tidak ada skenario S20 untuk jendela G3. Pembersihan: proses Karat/worker dimatikan, OE `down --drop` (DB `karat_m5s20_oe`, user, slot), DB `karat_m5s20` dan `karat_m5s20_sched` serta user `@'%'`/`@'10.0.2.1'` di-DROP, `var/sites-karat_m5s20*` dihapus, `flush_karat_redis` kedua DB, worktree `target/wt-s20` dan `target/wt-s20-target` dihapus, salinan binary scratch dihapus; tidak ada dokumen atau sesi tertinggal di oracle hidup | selesai | (commit ini) |

### Lanjutan kedua (catatan orchestrator, 18 Des 2026 ±10.00 WIB)

Agen lanjutan sebelumnya terhenti 16 Des ±10.30 WIB karena batas pemakaian mingguan, bukan karena galat kode. Catatan
lanjutan 16 Des di prompt sudah basi untuk butir "commit terakhir" dan "perubahan belum di-commit"; pakai catatan ini.
Orchestrator sudah mematikan proses Karat dan worker yatim, loop heartbeat, serta OE s16 dan s18 (lewat
`oracle-sandbox.sh down`). Tidak ada penahan res-lock, dan oracle hidup tidak tersentuh (`verify-v5` 0). Keputusan
user K-M5-39..42 ada di `d920828`. S20: commit terakhirmu `1f991d5` (Submission Queue). Tidak ada perubahan S20 yang
belum di-commit. Lingkungan: worktree `target/wt-s20`, DB `karat_m5s20` dan `karat_m5s20_sched`; proses `karat
serve`/`worker` port 19320 sudah dimatikan orchestrator.

## 1. Antarmuka nyata

Tidak ada signature baru di `docs/m5/interfaces.md`; semua pemakai lintas crate lewat komposisi `karat_cli::registry`.

- `karat_jobs::scheduler` (M5-D9 d): `get_scheduler_tick(&SiteConfig)` (`scheduler_tick_interval`, bawaan
  `DEFAULT_SCHEDULER_TICK` 240), `sleep_duration(tick, now_utc)`, `lease_ms(tick)` = max(3 x tick, `MIN_LEASE_MS`
  10 000), kunci `leader_key(db)` = `<db>|karat:sched:leader` dan `slot_key(db, sjt)` = `<db>|karat:sched:slot:<sjt>`
  (TTL `SLOT_TTL_SECS` 86 400), skrip Lua `LEASE`, `RELEASE`, `ENQUEUE_SCHEDULED` (cek ulang token lease, dedup
  `queued`/`started`, pagar slot, isi `enqueue.lua`), `SchedRedis`, `decide`/`Decision`, `inactive_reason`,
  `schedule_based_on_activity`/`Activity` (`is_dormant`, hanya domain `FRAPPE_CLOUD_DOMAINS`).
- `karat_jobs::manifest`: `Status` (Ported, NoOpGuarded, Unported, Permanen), `MANIFEST` (42 method `scheduler_events`
  `hooks.py`), `status_of`, `warn_skipped_once` (WARN sekali per proses per method, S-JOB-01), `register` (handler NoOp
  terjaga S-JOB-02), `register_unported` (D-4 untuk `execute_event` method Unported), `cache_sismember`, `cache_lpop`.
- `karat_cli`: perintah `karat schedule` (`ScheduleArgs`, pool DB 2), `karat dev` (`DevArgs`: serve + worker +
  scheduler satu proses, `--port`, `--grace`), `karat scheduler {enable,disable,pause,resume,status} [-f text|json]`,
  `karat enable-scheduler`/`disable-scheduler` (semua site); `scheduler_cmd::toggle_scheduler(ctx, enable)`
  menerbitkan invalidasi bus L1 Singles `System Settings` sesudah commit/rollback (D-13). `worker`, `schedule`, `dev`
  menolak `db_name` `karat_dev`/`karat_difftest`/`karat_citest` tanpa `ALLOW_KARAT_DEV=1`.
- `karat_desk::deferred_insert`: `deferred_insert(ctx, doctype, records)`, `push`, `insert_record`, `save_to_db`
  (job), `register`, jembatan `RawCache`/`install_raw_cache` (LPOP/SISMEMBER, dipasang `karat_cli::registry` dengan
  `schedule::JobsRawCache`), `sismember` (boot `has_app_updates`).
- `karat_meta::user_settings::register` (job `sync_user_settings`).
- `karat_doc::submission_queue`: `register` (controller `Ported`), `register_http` (`queue_submission`,
  `get_latest_submissions`, `unlock_document`, job `execute_action`), `queue_submission`, `check_if_locked`,
  `lock`/`unlock`, `LockedDocuments` (dilepas bersama `Ctx` job, padanan hook `after_job`
  `release_document_locks`), `get_signature`/`lock_path` (`sites/<site>/locks/<sha224>.lock`).

Konsolidasi `deferred_insert` ganda (K-M5-35): tidak digabung. `karat_desk::deferred_insert::deferred_insert` adalah
port `frappe/deferred_insert.py:deferred_insert` (records dict/list/str), sedangkan
`karat_doc::error_log::deferred_insert` port `model/document.py:Document.deferred_insert` (`set_user_and_timestamp`,
`get_valid_dict`, dipakai Error Log, snapshot 5xx, dan `log_callback_error` G2A-3). Keduanya menulis kunci yang sama
`<db>|insert_queue_for_<doctype>` dan dikosongkan job `save_to_db` yang sama; `karat-doc` tidak boleh bergantung ke
`karat-desk`. Perilaku tidak terlihat dari luar; tidak ada tindakan.

## 2. Cara uji

DB dan berkas site pribadi (tanpa `FORCE=1`, supaya `var/assets` bersama tidak disalin ulang): `DROP DATABASE
karat_m5s20` lalu `KARAT_DB=karat_m5s20 KARAT_SITES_DIR=var/sites-karat_m5s20 scripts/karat-env.sh` (sama untuk
`karat_m5s20_sched`). Build di worktree `target/wt-s20` (`CARGO_TARGET_DIR=target/wt-s20-target`), binary disalin ke
scratch.

```sh
# Acceptance 3 (uji hitam, ±47 dtk per run; baris acceptance:3 ke stdout):
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s20_sched cargo test -p karat-cli --test scheduler_two_procs -- --nocapture
# karat dev (FR-CLI-5, A8):
KARAT_DEV_SMOKE_PORT=19320 KARAT_TEST_SITES=$PWD/var/sites-karat_m5s20 cargo test -p karat-cli --test dev_smoke
# Uji FixedClock/Redis scheduler dan unit:
KARAT_TEST_REDIS=redis://127.0.0.1:6320 KARAT_TEST_SITES=$PWD/var/sites-karat_m5s20 \
  cargo test -p karat-jobs -p karat-desk -p karat-meta -p karat-doc --lib
# Skenario baca oracle hidup vs Karat (serve 19320 + worker, KARAT_JOBS_BACKEND=redis):
DIFFTEST_KARAT_URL=http://127.0.0.1:19320 DIFFTEST_KARAT_DB=mysql://root:karat-oracle@127.0.0.1:3320/karat_m5s20 \
  DIFFTEST_KARAT_SITES=var/sites-karat_m5s20 karat-difftest --only-exact read/jobs/<nama> ...
# Spec (proyek desk):
cd e2e && TARGET=karat KARAT_URL=http://karat.localhost:19320 E2E_KARAT_DB=karat_m5s20 \
  ../scripts/res-lock.sh run playwright -- npx playwright test --project=desk tests/desk-jobs-scheduler.spec.ts
../scripts/res-lock.sh run playwright -- ../scripts/e2e-oracle-local.sh tests/desk-jobs-scheduler.spec.ts --project=desk
TARGET=oracle E2E_TARGET_KIND=oe ORACLE_URL=http://oracle.localhost:19720 \
  ../scripts/res-lock.sh run playwright -- npx playwright test --project=desk tests/desk-jobs-scheduler.spec.ts
```

OE untuk spec: `SANDBOX_STAGE=s20 SANDBOX_DB=karat_m5s20_oe SANDBOX_HTTP_PORT=19720 SANDBOX_REDIS_PORT=19820
SANDBOX_SOCKETIO_PORT=19920 scripts/oracle-sandbox.sh serve` lalu `worker` (tanpa `socketio`; OE tidak punya proses
scheduler, jadi `activate_scheduler` di OE aman), `down --drop` sesudahnya.

Hasil 18 Des 2026 (HEAD `6f20bbf`, worktree):

| Uji | Hasil |
| --- | --- |
| `scheduler_two_procs` tiga run berturut-turut (14.16-14.18 WIB) | 3/3 lulus, masing-masing percobaan 1: I0 pengalihan 10,0 dtk; I1/I2 13, 12, 13 slot grid dieksekusi, 0 digabung, dedup 0; enqueue 16 = SJL 16 |
| `dev_smoke` | lulus (3,1 dtk) |
| `karat-jobs`, `karat-meta`, `karat-desk`, `karat-doc --lib`, `karat-cli --lib` (Redis dan DB) | lulus. Dua uji DB (`karat-desk` `run_scheduled_job_maintenance_lewat_worker_db`, `karat-meta --test dbutil_db`) gagal saat DB `karat_m5s20` masih memuat tulisan spec (`last_execution` SJT, System Settings disimpan ulang), lulus sesudah DB dipulihkan: bukan regresi, uji DB butuh DB pristine |
| `KARAT_STUB_GATE=M4 stub_registry` | `aturan_7_8_9_registri` lulus sesudah `6f20bbf`; `registri_dan_kode_sinkron_dua_arah` gagal untuk Lokasi milik tahap lain (bagian Registri) |
| `cargo clippy --workspace --all-targets -D warnings`, `cargo deny check` | bersih ("advisories ok, bans ok, licenses ok, sources ok") |
| `cargo fmt --all --check` | satu selisih di `crates/karat-difftest/src/main.rs:myisam_line` milik G2-fix-c (`f06ef77`), bukan S20 |
| `scripts/check-m4-docs.sh` | LULUS |

## 3. Skenario

| Skenario/spec | Self-check | Oracle vs Karat | Catatan |
| --- | --- | --- | --- |
| `read/jobs/submission_queue_latest` | oracle hidup | oracle hidup 8/8 | `get_latest_submissions` F12 KT Queued Submit |
| `read/jobs/*` (7 berkas, termasuk milik S9/S11) | - | oracle hidup 7/7, 60 PASS (18 Des, HEAD `6f20bbf`) | regresi sesudah scheduler dan Submission Queue |
| `e2e/tests/desk-jobs-scheduler.spec.ts` tes 1 (baca) | - | oracle hidup 1/1 (counter tetap), OE 1/1, Karat 1/1 | data daftar RQ Job dijawab spec (lihat kepala berkas) |
| tes 2 (Execute, SJL Complete) | - | OE 1/1, Karat 1/1; dilewati di oracle hidup | worker kedua sisi |
| tes 3 (Enable Scheduler) | - | OE 1/1, Karat 1/1; dilewati di oracle hidup | `enable_scheduler` dipulihkan |
| spec `--repeat-each=3` | - | OE 9/9, Karat 9/9 | log Karat: nol baris `Karat M1:` |

Tidak ada skenario `write/`, `desk/`, `reset`, atau `ddl` milik S20, dan langkah tulis spec tidak pernah dijalankan ke
oracle hidup (juga tidak di jendela: `activate_scheduler` membangunkan container scheduler oracle hidup, yang
meng-enqueue semua SJT yang jatuh tempo). **Untuk jendela G3 dari S20: tidak ada** (0 menit). Agen gerbang cukup
menjalankan spec di oracle hidup seperti spec lain (tes 2 dan 3 dilewati sendiri) dan uji acceptance 3 di luar kunci
eksklusif (plan bagian 3.3 G3).

Catatan untuk S24 (pemilik integrasi spec, gel. 4) dan reviewer G3: spec menjawab sendiri request `reportview.get` dan
`reportview.get_count` ber-`doctype` RQ Job dengan daftar kosong (`page.route`) di kedua target. Alasannya: Karat
menjawab daftar DocType virtual dengan D-4 S-QUERY-04 (M7), dan setiap baris `Karat M1:` di log menggagalkan H9
`e2e-karat.sh`. Yang dibandingkan tetap sama di kedua target: `onload` daftar, `get_scheduler_status`,
`get_custom_queues`, indikator, menu, dan `activate_scheduler`. Bila S-QUERY-04 di-port di M7, rute itu dibuang.

## Registri

- Dihapus: S-BOOT-18, S-META-02, S-AUTH-10, S-MISC-04, S-DOC-18 (bersama Submission Queue). Ditambah: S-JOB-01
  (`D-4+diam`, jangkar per method seperti tabel plan bagian 4.2; `Permanen (SPEC.md:73)` dan `Permanen (SPEC.md:74)`
  ditulis terpisah karena bentuk `73|74` ditolak `stub_registry`) dan S-JOB-02. Kelas S-JOB-02 `D-4+diam`, bukan
  `D-4` seperti tabel plan: `check_for_update` NoOp tanpa pagar (P6/C19) adalah perilaku diam.
- Aturan 7 (review G2 A-3): ADR 0003 tabel "Registri yang bertahan melewati M4" kini menandai kelima ID yang dihapus
  dengan "Status gel. 3: baris dihapus S20" (owners.tsv baris hunk S20 lewat commit ORCH `afb438d`, preseden S8, S9,
  S14). `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` di worktree HEAD `afb438d` + penanda:
  `aturan_7_8_9_registri` lulus; sisa kegagalan hanya `registri_dan_kode_sinkron_dua_arah` untuk Lokasi S-AUTH-13,
  S-DOC-08, S-DOC-12, S-DOC-15, S-HTTP-02, S-HTTP-24 milik tahap lain. `scripts/check-m4-docs.sh` LULUS.
- Rujukan prosa basi milik tahap lain (bukan komentar `STUB`, tidak diperiksa registri): `karat-http/src/pipeline.rs:728`
  dan `karat-desk/src/file_read.rs:161` masih menyebut S-MISC-04 sebagai belum ada.

## Notice

Tidak ada dependency baru. SHA-224 nama berkas lock Submission Queue ditulis sendiri di
`crates/karat-doc/src/submission_queue.rs` (FIPS 180-4, diuji vektor NIST), karena `karat-doc` belum bergantung pada
`sha2` (sudah ada di workspace dan `docs/deps.md`). **Permintaan ke ORCH (manifest crate, M5-D22 e):** tambahkan
`sha2.workspace = true` ke `crates/karat-doc/Cargo.toml`, lalu implementasi sendiri itu bisa diganti `sha2::Sha224`
(opsional; perilaku sama).
**Status 18 Des 2026 (ORCH pra-G3): dirute K-M5-45 (e)** ([decisions.md](decisions.md); G3-fix atau gelombang 4,
tanpa dependency baru).

## Upstream map

| Upstream | Karat |
| --- | --- |
| `utils/scheduler.py`: `start_scheduler`, `enqueue_events_for_all_sites`, `enqueue_events_for_site`, `enqueue_events`, `is_scheduler_inactive`, `is_scheduler_disabled`, `schedule_jobs_based_on_activity`, `is_dormant`, `_get_last_creation_timestamp`, `get_scheduler_tick`, `sleep_duration` | `karat-jobs/src/scheduler.rs` (lease pemimpin + slot atomik, DEV-52, DEV-53) |
| `utils/scheduler.py`: `enable_scheduler`, `disable_scheduler`, `toggle_scheduler`; `commands/scheduler.py`: `scheduler`, `enable_scheduler`, `disable_scheduler`, `start_scheduler`, `start_worker`; `karat dev` padanan `bench start` (web + worker + schedule) | `karat-cli/src/{scheduler_cmd,schedule,dev}.rs` |
| `hooks.py:scheduler_events` | `karat-jobs/src/manifest.rs` (`MANIFEST`) |
| `deferred_insert.py`: `deferred_insert`, `save_to_db`, `insert_record` | `karat-desk/src/deferred_insert.rs` |
| `model/utils/user_settings.py:sync_user_settings` | `karat-meta/src/user_settings.rs` |
| `sessions.py:clear_expired_sessions`, `desk/notifications.py:clear_notifications`, `utils/change_log.py:has_app_update_notifications`/`check_for_update` | `karat-auth` (hunk S-AUTH-10), `karat-desk/src/boot/mod.rs` (hunk S-BOOT-18), `karat-jobs/src/manifest.rs` |
| `core/doctype/submission_queue/submission_queue.py` (`SubmissionQueue.insert`, `after_insert`, `background_submission`, `notify`, `unlock_doc`, `queue_submission`, `get_latest_submissions`); `model/document.py`: `queue_action`, `get_signature`, `lock`, `unlock`, `is_locked`, `check_if_locked`, `execute_action`, `unlock_document`; `hooks.py:after_job` `utils/file_lock.py:release_document_locks` | `karat-doc/src/submission_queue.rs`, hunk `karat-doc/src/lifecycle.rs`, `karat-desk/src/form/save.rs`, `karat-desk/src/bulk.rs` |
| Desk: `rq_job_list.js` (indikator, Enable Scheduler), `scheduled_job_type.json` actions, `form.js:setup_doctype_actions`/`execute_action` | `e2e/tests/desk-jobs-scheduler.spec.ts` |

## Ukuran

Commit M5 S20 (`a0c520f`..`6f20bbf`): kode Rust +4.936/-128 baris termasuk ±1.050 baris unit test inline
(`scheduler.rs` 1.746 baris, uji mulai baris 1.085; `submission_queue.rs` 1.247, uji mulai 1.088; `manifest.rs` 537;
`deferred_insert.rs` 463); uji hitam +2.092 (`scheduler_two_procs.rs`, `dev_smoke.rs`, uji DB); spec +266; skenario +76;
docs +105. Perkiraan plan: kode 1.700-2.400 (+ Submission Queue), uji 1.000-1.450, 1 skenario + 1 spec. Kode produksi
±3.900 baris melewati perkiraan karena Submission Queue penuh (±1.100 baris: controller, lock berkas, SHA-224, tiga
jalur antre, notifikasi) dan pemeriksa invarian acceptance 3; masih di bawah 3x perkiraan.

## Lingkungan

- Sesi lanjutan 18 Des 13.41-14.4x WIB (agen lanjutan ketiga). Tidak ada proses, container, atau penahan milik S20
  yang tertinggal dari sesi sebelumnya. Worktree `target/wt-s20` dipindah ke HEAD terbaru untuk setiap build.
- `res-lock.sh`: slot `oe` menunggu ±10 menit karena laju swap-in host > 512 halaman/detik (MemAvailable ±8 GB, swap
  terpakai ±6-7 GB); slot `playwright` sesekali menunggu karena alasan yang sama. Semua slot milik S20 dilepas
  (`oracle-sandbox.sh down --drop` melepas slot `oe`).
- OE: satu kali `POST /api/method/logout` di `afterEach` dijawab 500 oleh OE (MariaDB 1020 "Record has changed since
  last read in table 'tabSessions'" di `sessions.py:delete_session`, Error Log antre di Redis OE); tes tetap lulus dan
  run berikutnya (`--repeat-each=3`) bersih. Perilaku upstream di bawah request serentak sesi yang sama, bukan spec.
- `cargo clippy` mencetak peringatan manifest "unused dependency" `rpassword` (`karat-cli`) dan `fancy-regex`
  (`karat-desk`) milik tahap lain; tidak menggagalkan `-D warnings`.
- Pembersihan sesi ini: lihat butir Progres terakhir.
