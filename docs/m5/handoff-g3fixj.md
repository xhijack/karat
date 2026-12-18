# Serah terima M5 tahap G3-fix-j (gelombang 4): CLI, scheduler, core

G3-fix-j memperbaiki temuan review G3 lajur CLI, scheduler, dan core (M5-D20, K-M5-47, K-M5-53, K-M5-54;
[review-g3.md](review-g3.md) bagian 2-4), paralel dengan gelombang 4. Port 19533 (proses kedua 19538; OE
19795/19895/19995), DB `karat_m5g33` (DB OE `karat_m5g33_oe`). Path pemilik: baris `G3-fix-j` di `docs/m5/owners.tsv`
(ORCH pasca-G3 `9917a61`, `6e17c8a`).

Butir (urut prioritas, prompt tahap):

1. G3D-1 [major] (K-M5-53): pagar slot scheduler dengan semantik upstream; restore/partial-restore membersihkan
   `<db>|karat:sched:slot:*`; uji `FixedClock` untuk job yang gagal sebelum Start dan `last_execution` mundur sesudah
   restore; acceptance 3 tetap lulus.
2. Paket `mariadb.rs`/`restore.rs`: G3E-3 (SIGINT/SIGTERM/SIGHUP, berkas opsi di direktori pribadi 0700), G3E-1
   (escape `"` berkas opsi DEV-51), G3E-2 (paritas `SameFileError` `frappe/installer.py:extract_files`).
3. G3A-1: `cint` untuk teks > 4.300 digit (konstanta bersama `PY_INT_MAX_STR_DIGITS`); jalur kedua S-DOC-20.
4. K-M5-45 (e): `sha2.workspace` di `crates/karat-doc/Cargo.toml` menggantikan SHA-224 tulisan sendiri.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | (commit ini) |
| 1. G3D-1 (K-M5-53) | selesai. Pagar slot `ENQUEUE_SCHEDULED` (`crates/karat-jobs/src/scheduler.rs`) kini hanya menolak slot yang job-nya **berakhir sesudah** keadaan DB tick dibaca: `finish.lua`/`reap.lua` (abandon) menulis nilai kunci slot `<slot>:<n>` dengan `n = INCR <db>|karat:sched:ended` saat job slot itu berakhir (status apa pun), dan scheduler membaca penghitung itu **sebelum** memuat baris SJT (`SiteSnapshot.ended_seq`). Tolak (-3) hanya bila slot tersimpan ≥ slot diminta, `n` > penghitung yang dilihat tick, dan `n` ≤ penghitung sekarang (penghitung hilang tidak mengunci). Selain itu enqueue mengikuti `scheduled_job_type.py:ScheduledJobType.enqueue` (`is_event_due()` + `is_job_in_queue()`, dedup queued/started tetap): job yang gagal sebelum Start (`run_scheduled_job` `InReadOnlyMode`), ditinggalkan reaper, dihapus dari antrean, atau Start-nya gagal ditelan, dan `last_execution` yang mundur sesudah restore di-enqueue ulang tick berikutnya. Tanpa jam (TTL slot hanya pembersih). Field `sched_slot_key`/`sched_slot`/`sched_ended_key` di hash job ditulis `ENQUEUE_SCHEDULED` sesudah push dan dibuang `enqueue.lua` (enqueue biasa/`execute_event` tidak menandai slot). `crates/karat-cli/src/restore.rs:purge_site_cache` (restore dan partial-restore, `frappe/installer.py`/`commands/site.py:restore` `frappe.cache.delete_keys("")`) ikut membuang `<db>|karat:sched:slot:*` di Redis `redis_queue` lewat `SchedRedis::purge_slots` (galat hanya peringatan stderr; stdout tetap). Uji `FixedClock` + Redis nyata (`KARAT_TEST_REDIS`): `slot_gagal_sebelum_start_dienqueue_ulang_tick_berikutnya` (gagal sebelum Start, abandon reaper, delete; pandangan basi tetap `SlotTaken`) dan `last_execution_mundur_sesudah_restore` (plus `purge_slots` hanya prefix DB sendiri); keduanya gagal di HEAD awal (`SlotTaken`, scheduler.rs:1664/1713, log scratch), lulus sesudahnya; `cargo test -p karat-jobs` 64 + 1 lulus, `redis_nyata` 3 kali berturut-turut 6/6. `backup_restore.rs` `bolak_balik_db`: restore terenkripsi dan partial-restore membuang `karat:sched:slot:*`, kunci `karat:sched:*` lain tetap (dengan purge dimatikan: gagal `(true, true)` di baris 583; dengan purge: lulus, 90 dtk). Acceptance 3 `scheduler_two_procs` sekali lewat `heavy.sh` (DB `karat_m5g33`): `acceptance:3 ok`, pengalihan 9,5 dtk, 12/12 slot grid, enqueue 17 = SJL 17, percobaan 1 (bukti tiga kali di G4). **Untuk S22**: `restore.rs` berubah hanya di `purge_site_cache` (commit ini) | (commit ini) |
| 2. G3E-1/2/3 | belum | – |
| 3. G3A-1 | belum | – |
| 4. K-M5-45 (e) | belum | – |

Catatan untuk S22 (K-M5-47: S22 mulai sesudah G3-fix-j): perubahan `crates/karat-cli/src/restore.rs` dan
`crates/karat-cli/src/mariadb.rs` yang dipakai `scripts/acceptance5.sh` ditulis di baris butir 1 dan 2 beserta
commit-nya; bukti acceptance 5 diambil sesudah keduanya masuk.

## Antarmuka nyata

(diisi sesudah butir selesai)

## Registri

(diisi sesudah butir selesai)

## Lingkungan

(diisi selama dan sesudah kerja)
