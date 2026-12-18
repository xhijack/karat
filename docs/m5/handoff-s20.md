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
| Spec `e2e/tests/desk-jobs-scheduler.spec.ts` (K-M5-35, plan 5.2, `@M5`): tes baca (form Scheduled Job Type `sync_user_settings` dicari lewat `method`, grup Actions = Execute dan Skip Next Execution; daftar Scheduled Job Log; daftar RQ Job: indikator "Scheduler: Inactive" merah, Actions = Remove Failed Jobs dan Enable Scheduler), tes tulis Execute (alert "Execute Complete", tepat satu Scheduled Job Log baru `Complete` dari worker, baris daftar berindikator Complete, `last_execution` terisi) dan tes tulis Enable Scheduler (konfirmasi, alert "Enabled Scheduler", muat ulang: "Scheduler: Active" hijau tanpa tombol; pemulihan `enable_scheduler` 0 lewat `frappe.client.set_value`). Langkah tulis dilewati di oracle hidup (juga di jendela: `activate_scheduler` membangunkan container scheduler oracle). Data daftar RQ Job (`reportview.get`/`get_count` DocType virtual, D-4 S-QUERY-04 M7, `Karat M1:` menggagalkan H9) dijawab spec dengan daftar kosong di kedua target. Karat 19320 + worker: 3/3 | selesai | (commit ini) |

### Lanjutan kedua (catatan orchestrator, 18 Des 2026 ±10.00 WIB)

Agen lanjutan sebelumnya terhenti 16 Des ±10.30 WIB karena batas pemakaian mingguan, bukan karena galat kode. Catatan
lanjutan 16 Des di prompt sudah basi untuk butir "commit terakhir" dan "perubahan belum di-commit"; pakai catatan ini.
Orchestrator sudah mematikan proses Karat dan worker yatim, loop heartbeat, serta OE s16 dan s18 (lewat
`oracle-sandbox.sh down`). Tidak ada penahan res-lock, dan oracle hidup tidak tersentuh (`verify-v5` 0). Keputusan
user K-M5-39..42 ada di `d920828`. S20: commit terakhirmu `1f991d5` (Submission Queue). Tidak ada perubahan S20 yang
belum di-commit. Lingkungan: worktree `target/wt-s20`, DB `karat_m5s20` dan `karat_m5s20_sched`; proses `karat
serve`/`worker` port 19320 sudah dimatikan orchestrator.

## 1. Antarmuka nyata

Diisi selama tahap.

## 2. Cara uji

Diisi selama tahap.

## 3. Skenario

Diisi selama tahap.

## Registri

- Dihapus: S-BOOT-18, S-META-02, S-AUTH-10, S-MISC-04, S-DOC-18 (bersama Submission Queue). Ditambah: S-JOB-01
  (`D-4+diam`, jangkar per method seperti tabel plan bagian 4.2; `Permanen (SPEC.md:73)` dan `Permanen (SPEC.md:74)`
  ditulis terpisah karena bentuk `73|74` ditolak `stub_registry`) dan S-JOB-02. Kelas S-JOB-02 `D-4+diam`, bukan
  `D-4` seperti tabel plan: `check_for_update` NoOp tanpa pagar (P6/C19) adalah perilaku diam.
- **Permintaan ke ORCH (aturan 7, review G2 A-3):** `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry`
  menolak kelima ID yang dihapus karena tabel ADR 0003 "Registri yang bertahan melewati M4" belum bertanda
  "baris dihapus", dan `docs/m5/owners.tsv` tidak memberi S20 hunk di `docs/adr/0003-stub-m1-melewati-m4.md`
  (preseden S8, S9, S14). Patch siap pakai (lima sel status miring, pola S9) disimpan di luar repo; isi tiap tanda:
  S-BOOT-18 `has_app_update_notifications` SISMEMBER + `check_for_update` NoOp (S-JOB-02); S-META-02 `1991dc8`
  `sync_user_settings`; S-AUTH-10 `clear_expired_sessions` di-port, `setup_boot_cache` tanpa pembaca; S-MISC-04
  `save_to_db` + `insert_record`; S-DOC-18 Submission Queue di-port (`submission_queue.rs`), tiga jalur antre bila
  scheduler aktif. Dengan patch itu sisa kegagalan `stub_registry` di HEAD hanya milik tahap lain
  (diperiksa 16 Des di worktree HEAD `9edb7b4` + patch: hanya `registri_dan_kode_sinkron_dua_arah` gagal, untuk
  Lokasi S-AUTH-13, S-DOC-08, S-DOC-12, S-DOC-15, S-HTTP-02, S-HTTP-24 milik tahap lain).
- Rujukan prosa basi milik tahap lain (bukan komentar `STUB`, tidak diperiksa registri): `karat-http/src/pipeline.rs:728`
  dan `karat-desk/src/file_read.rs:161` masih menyebut S-MISC-04 sebagai belum ada.

## Notice

Diisi selama tahap.

## Upstream map

Diisi selama tahap.

## Ukuran

Diisi selama tahap.

## Lingkungan

Diisi selama tahap.
