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
| Job `sync_user_settings` (`karat-meta/src/user_settings.rs`, S-META-02): fungsi `register` yang dipanggil baris `user_settings::register(reg)` di `karat-meta/src/lib.rs` (baris itu ikut ter-commit G2-fix `c9b90c1`, sehingga HEAD sempat tidak terkompilasi sampai commit ini) | selesai | (commit ini) |

## 1. Antarmuka nyata

Diisi selama tahap.

## 2. Cara uji

Diisi selama tahap.

## 3. Skenario

Diisi selama tahap.

## Registri

Diisi selama tahap.

## Notice

Diisi selama tahap.

## Upstream map

Diisi selama tahap.

## Ukuran

Diisi selama tahap.

## Lingkungan

Diisi selama tahap.
