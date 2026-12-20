# M5: kritik kelengkapan catatan riset dan celah

Pemeriksaan silang delapan catatan riset M5 (`docs/m5/{timeline,customize,users,jobs,auth,cli,acceptance,ci}.md`,
±7.600 baris) terhadap SPEC "M5: kustomisasi dan kolaborasi" (`SPEC.md:552-562`), FR M5 (`SPEC.md:290`, `:329-330`,
`:355-357`, `:367-369`, `:392`, `:396-397`), tabel controller (`SPEC.md:411`), keputusan Gate 2
(`docs/m4/decisions.md` K-GATE2-1..16 dan baris alokasi DEV-46), `docs/stubs.md` (67 baris), `docs/deviations.md`
(DEV-1..45; DEV-46 baru dialokasikan), `docs/m4/report.md` bagian 1, 3.4, 7, 14, kode Karat HEAD `10a376d` (kode =
`ede91dd`; delapan commit sesudah stempel `9f123c9` hanya menyentuh `docs/`, `CHANGELOG.md`, `CLAUDE.md`, dan
`scripts/check-m4-docs.sh`), serta oracle v16.63.1 fixture v4 (baca saja). Ditulis 13 Des 2026 sekitar 22.40–23.45 WIB.
Format mengikuti [docs/m4/gaps.md](../m4/gaps.md). Rencana M5 (`docs/m5/plan.md`) dibangun dari kritik ini dan belum
ditulis.

Label:

- **[O]**: dicek ulang ke oracle hidup lewat HTTP (`127.0.0.1:8020`, `Host: oracle.localhost`) dengan token API
  `user_perm` dan `user_limited` (tanpa sesi cookie), di bawah `oracle_lock_shared`.
- **[O-DB]**: `SELECT` hanya-baca ke DB oracle `_3e181f3821d6dfc2` (MariaDB 127.0.0.1:3320) di bawah
  `oracle_lock_shared`.
- **[S]**: dari membaca `reference/frappe` v16.63.1 (path relatif ke `reference/frappe/`).
- **[R]**: dari kode atau dokumen repo Karat (dibaca dan di-`grep`, tidak dijalankan). Karat pribadi tidak dinyalakan:
  DB `karat_m5r9` tidak dibuat, dan port 18799 yang dialokasikan ternyata dipakai Redis oracle efemeral agen
  acceptance (bagian akhir).
- **[N]**: klaim catatan lain yang tidak saya ulang.
- **[E]**: perkiraan saya sendiri, bukan pengukuran.

## 0. Ringkasan

1. **Setiap acceptance, FR, dan controller M5 punya catatan pemegang**, tetapi delapan wilayah dipegang lebih dari satu
   catatan dengan usulan yang berbeda (bagian 3.1):
   - controller DocShare (users W9 vs timeline 5.1);
   - waktu eksekusi job notifikasi (timeline: tetap DEV-29 sinkron; jobs W10/W12: antrean nyata);
   - global search (users W18 menyerahkan ke jobs; jobs menyatakan antrean tidak pernah diisi Karat);
   - zxcvbn (users P6: crate crates.io; auth W7: port sendiri);
   - isi Error Log (users J6: DEV baru; DEV-37 sudah ada);
   - harness DDL (customize H-C1..C8, acceptance 5.4.1–5.4.2, ci O1/W4);
   - container sekali pakai image oracle dan skrip acceptance 5 (acceptance `oe.sh`/`backup-cross.sh`, cli
     `oracle-sandbox.sh`/`acceptance5.sh`, ci tahap `backup-rt`);
   - `SiteRunner` dan perintah `scheduler` CLI (cli C1/C5 vs jobs W9).
2. **12 klaim berisiko dicek ulang** (bagian 3.2, V1–V12). Sepuluh cocok; dua di antaranya membawa nuansa yang
   mengubah desain (V1 waktu dedup `enqueue_after_commit`, V6 pembuangan cache sebelum commit). Dua perlu koreksi, dan
   satu klaim lain terbukti salah lewat kode Karat:
   - acceptance 2.5 dan 6.3 butir 17 (Password field terbaca dengan `encryption_key` dari `site_config_backup`).
     **Tidak dilakukan bench**: `bench restore` tidak membaca berkas itu [S V8]. Restore silang di CI hanya lulus karena
     key fixture oracle dan Karat sama.
   - acceptance 2.5 dan cli 6 butir 4 (versi header lebih tinggi membatalkan restore non-interaktif). Hanya benar
     **tanpa `--force`**: `is_downgrade` dan `validate_database_sql` dilewati atau tidak melempar dengan `--force` [S V9].
   - acceptance 4.1: "pemanggil `clear_doctype_cache` jalur tulis (M3)". **Salah**: fungsi itu hanya dipanggil uji
     `karat-meta/tests/cache_redis.rs` [R C14]. customize benar.
   - Selain itu spec acceptance 2 langkah b (password lewat field `new_password`) bertentangan dengan source:
     `new_password` tersembunyi di v16 (C17).
3. **Celah terbesar tanpa pemilik: global search sisi request.** User (`full_name`, `username`,
   `show_name_in_global_search`), Contact (`email_id`, `first_name`, `user`), dan **ToDo** (`allocated_to`,
   `description`, `status`) punya field global search [O-DB]. Pagar `karat-doc/src/guard.rs:check_global_search`
   menjawab D-4 S-DOC-08 untuk semua simpan DocType seperti itu, kecuali File dan Report [R]. Jadi tanpa port
   `update_global_search`, insert User (acceptance 2), `create_contact`, dan `assign_to.add` (ToDo, acceptance 4) tetap
   501, begitu juga skenario `write/guard/review_global_search_child` (`milestone: M5`). timeline tidak menyebut ini sama
   sekali (G1).
4. **Form User yang sudah tersimpan memanggil `frappe.desk.notifications.get_open_count`.** Penyebabnya, User punya
   sembilan `links` (`user.json`) dan `form/dashboard.js:425-450` memanggilnya. Karat belum punya method ini [R]. users
   tidak menyebutnya; jobs W8 hanya "bila belum dikerjakan topik lain". E2E acceptance 2 akan melihat dialog 501
   sesudah simpan User (G2).
5. **Registri: 25 baris ditahan `KARAT_STUB_GATE=M5`** [N acceptance]. Bagian tanpa pemilik:
   - empat pengecualian biaya bernama ber-"Dihapus di" M5 yang disetujui Gate 2 (keluarga `dateutil`/`sqlparse`:
     S-META-09, S-QUERY-05, S-DOC-15; regex S-WWW-09);
   - controller System Settings dan Website Settings (bagian M5 S-DOC-12);
   - hook User Invitation (S-PERM-01);
   - Attachment Queue (S-DOC-17);
   - widget Custom Workspace (S-DESK-05 b).

   Dua dari enam skenario `milestone: M5` yang sudah ada bergantung pada `dateutil`/`sqlparse` (G3–G5).
6. **Kunci Redis antrean job bertabrakan dengan pembersihan cache.** jobs menaruh antrean, lease pemimpin, dan slot
   scheduler di `<db>|karat:jobs:*` dan `<db>|karat:sched:*`. Kunci itu dihapus oleh:
   - `frappe.clear_cache()` penuh (users J4: Role nonaktif, `clear_user_permissions`);
   - `karat clear-cache` dan `karat restore` (cli C3/C5);
   - eviction `allkeys-lru` Redis Karat (jobs P5).

   Upstream memisahkan `redis_queue` dari `redis_cache`, jadi pembersihan cache tidak pernah menyentuh antrean RQ
   (G6, C16).
7. **Isolasi DDL di harness dan waktu CI adalah risiko jalur kritis.** Reset dan dbdiff hari ini buta index dan gagal
   untuk kolom tambahan. ALTER menunggu MDL dengan `lock_wait_timeout` 86400 detik [N acceptance, ci]. Proyeksi
   `ci.sh full` M5 tanpa optimasi ±55 menit; dengan set wajib O1+O2+O3+O7 masih ±45,0 menit (rentang 43–48) [N ci]. Itu
   tepat di anggaran K-GATE2-12, sebelum memperhitungkan celah G1–G5.
8. **Nomor ID baru bertabrakan.**
   - DEV-47: customize (write Customize Form) dan jobs (at-least-once).
   - DEV-48: customize (`rename_fieldname`) dan jobs (izin RQ virtual).
   - DEV lain tanpa nomor: kebocoran tag (timeline), CLI `--defaults-extra-file`/`read_from_replica` (cli), isi Error Log
     (users).
   - Errata E-22 (tag di sidebar) disebut dua catatan.
   - Stub baru dari lima catatan: S-JOB-01..04, S-CLI-01/02, S-DESK-08, S-META-10, S-DOC-2x, S-AUTH-1x, S-DESK-NN (C8).
9. **Ukuran.** Jumlah perkiraan produksi delapan catatan ±30–37 ribu baris. Dikurangi tumpang tindih ±2,5–4 ribu
   (DocShare, zxcvbn, harness DDL, `SiteRunner`, endpoint password, Error Log), ditambah celah tanpa pemilik ±2,5–4,5
   ribu [E], hasilnya ±29–36 ribu baris. Dengan laju M4 (±5,8 ribu baris produksi/H) itu ±5–6 H untuk kode saja.
   Proyeksi laporan M4 adalah 5,1–10,1 H; ujung atasnya melewati 3× revisi Gate 1 untuk M5 (9–12 H). Keputusan
   `dateutil`/`sqlparse`, rename (`rename_fieldname`, hapus/rename User), dan RQ virtual (J6) bisa mendorong perkiraan
   ke atas.

## 1. Sumber yang dibaca

- Catatan M5: kedelapan `docs/m5/*.md`. Bagian 0, 4, 5, 6, dan 8 dibaca rinci. Bagian 2–3 dicek per klaim, terutama
  timeline 4–6, customize 2.1/2.7/6, users 2.1/2.8–2.13/4–6/8, jobs 2.1/4–7/8, auth 2/5/7, cli 2.1–2.5/4–6, acceptance
  0/2/3.6–3.7/4/5/6, dan ci 2.4/7.1.
- SPEC.md: FR-DB-8 (`:290`), FR-AUTH-6/7 (`:329-330`), FR-DESK-7..9 (`:355-357`), FR-JOB (`:365-370`), FR-CLI
  (`:381-402`), tabel controller (`:409-412`), M5 (`:552-562`), risiko Q2 (`:705`).
- `docs/stubs.md` (baris S-DOC-08, S-DOC-12, S-HTTP-05, S-HTTP-21, S-WWW-09, S-WWW-12, S-BOOT-18, S-META-09,
  S-QUERY-05, S-DOC-15), `docs/deviations.md` (DEV-29, DEV-37), `docs/m4/decisions.md` (K-GATE2-1..16, DEV-46),
  `docs/m4/report.md` (bagian 1, 3.4, 7.1, 14).
- Kode Karat: `crates/karat-doc/src/guard.rs:check_global_search`, `crates/karat-difftest/src/dbdiff.rs:Snapshot`,
  `crates/karat-meta/src/cache.rs` (pemanggil `clear_doctype_cache`, `metadata_version`), `scripts/redis/compose.yaml`,
  `scripts/harness.sh:oracle_lock_shared`, daftar `scenarios/**` ber-`milestone: M5`.

Upstream yang dibuka untuk memutus konflik dan mengecek klaim [S]:

| Path: fungsi | Baris | Untuk |
| --- | --- | --- |
| `frappe/utils/background_jobs.py: enqueue` | 160–247 (dedup 164–175, `create_job_id` 179, `call_directly` 197–199, `_check_queue_size` 211, after-commit 243–247) | V1 |
| `frappe/utils/scheduler.py`: `start_scheduler`, `_get_scheduler_lock_file`, `enqueue_events_for_site`, `enqueue_events`, `schedule_jobs_based_on_activity`/`is_dormant` | 35–59, 111–130, 133–150, 196–221 | V2 |
| `frappe/core/doctype/scheduled_job_type/scheduled_job_type.py`: `enqueue`, `rq_job_id`, `get_next_execution`, `execute`, `update_scheduler_log` | 71–88, 98–101, 107–144, 146–187 | V2, C15 |
| `frappe/database/schema.py`: konstanta, `DbColumn.get_definition`, `get_definition` | 13–16, 183, 212–257, 417–469 | V3 |
| `frappe/database/mariadb/database.py`: `type_map`, `rename_column`, `updatedb` | 183–218, 292–304, 472–488 | V3, V4 |
| `frappe/database/database.py`: `sql_ddl`, `commit` | 471–478, 1224–1244 | V4, V10 |
| `frappe/custom/doctype/custom_field/custom_field.py`: `on_update`, `rename_fieldname` | 216–226, 409–437 | V4 |
| `frappe/utils/redis_wrapper.py: ClientCache` | 483–520 | V5 |
| `frappe/cache_manager.py`: `clear_user_cache`, `clear_global_cache`, `clear_doctype_cache`, `clear_cache`, `reset_metadata_version` | 92–121, 132–144, 297–332, 342–346 | V5, V6, G6 |
| `frappe/core/doctype/user/user.py`: `after_insert`, `on_update`, `share_with_self`, `send_password_notification`; `user.json` (`new_password` hidden, `links`); `user.js` (tombol Change Password) | 228–231, 341–380, 484–522; 907–; 132–175 | V6, C17, G2 |
| `frappe/core/doctype/has_role/has_role.py: before_insert`; `custom_docperm/custom_docperm.py: on_update`; `frappe/client.py: insert_doc` | 23–25; 37–38; 538– | V6 |
| `frappe/core/page/permission_manager/permission_manager.py`: `add`, `update`, `remove`; `frappe/permissions.py: update_permission_property`; `doctype/doctype.py`: `validate_permissions_for_doctype`, `clear_permissions_cache` | 116–176; 674–704; 1949–1967 | V6 |
| `frappe/auth.py`: `authenticate`, `get_login_attempt_tracker`, `LoginAttemptTracker`; `frappe/exceptions.py`; `frappe/utils/password.py`: `check_password`, `delete_login_failed_cache` | 268–301, 516–639; 32–34, 224–225, 264–275; 100–135 | V7 |
| `frappe/commands/site.py`: `_restore`, `restore_backup`; `frappe/installer.py`: `_new_site`, `make_site_config` | 234–384; 40–116, 674–704 | V8, V9 |
| `frappe/utils/backups.py`: header metadata, dump | 405–420, 460–503 | V9 |
| `frappe/app.py`: `init_request`, `setup_read_only_mode` | 190–239 | V10 |
| `frappe/desk/doctype/tag/tag.py`: `add_tag`, `get_tagged_docs`, `DocTags`, `get_documents_for_tag`; `desk/doctype/tag_link/tag_link.py: get_permission_query_conditions` | 36–63, 74–120, 179–196; 35–45 | V11, V12 |
| `frappe/desk/doctype/notification_log/notification_log.py`: `enqueue_create_notification`, `make_notification_logs`, `_get_user_ids` | 133–198 | V11 |
| `frappe/handler.py: run_doc_method` | 296–332 (izin `read` 315–318) | C9 (DEV-47 customize) |
| `frappe/public/js/frappe/form/dashboard.js` (`get_open_count`) | 425–450 | G2 |

## 2. (a) Cakupan acceptance dan FR M5

### 2.1 Acceptance M5 → catatan → celah

| Acceptance | Catatan pemegang | Celah |
| --- | --- | --- |
| 1. Admin menambah Custom Field lewat Customize Form; field muncul di form dan nilainya tersimpan | customize (W1–W8, H-C1..C8), acceptance (5.1 spec `desk-customize`, 5.4.1–5.4.2, F1/F2), ci (O1 bersama H-C1, W4) | (1) Harness DDL dimiliki tiga catatan (C9). (2) `clear_doctype_cache` belum dipanggil jalur tulis mana pun [R] dan L1 meta Karat tanpa TTL (upstream 600 detik [S V5]). Langkah c spec (proses B melihat field baru) bergantung penuh pada W7 customize, termasuk pengulangan after-commit. (3) `sql_ddl`/`updatedb` meng-commit di tengah request dan `commit()` menjalankan callback after-commit saat itu juga [S V4]. Antrean `AfterCommit` Karat (realtime, job, invalidasi) harus di-flush di setiap commit tengah, bukan hanya di akhir request. (4) `in_global_search` lewat Customize Form memicu `rebuild_for_doctype` dan membuat simpan DocType itu D-4 S-DOC-08 (G1). (5) DEV-47 versi customize (tuntut `write`; upstream cukup `read` [S `handler.py:315-318`]) dan `rename_fieldname` M5 vs M7 (`SPEC.md:82`) menunggu keputusan. (6) Tabel predikat Unicode Python dan manifest `dir()` controller adalah alat baru tanpa pemilik selain customize. (7) DDL di oracle hidup hanya di run berpemulihan; pengembangan memakai OE [N acceptance] |
| 2. Admin membuat user dan role lewat Desk; permission langsung berlaku | users (W1–W19), auth (W5–W8, W10), jobs (W12 `create_contact`), timeline (DocShare), acceptance (2.2 definisi, spec `desk-user-role`, prototipe OE) | (1) **Insert User dan Contact D-4 S-DOC-08** (global search) tanpa pemilik (G1). (2) **`get_open_count`** sesudah simpan User (G2). (3) Spec acceptance langkah b ("password lewat field `new_password`" di `/desk/user/new`) bertentangan dengan source: `new_password` `hidden: 1` di v16, password diberi lewat dialog Change Password (C17). (4) Quick Entry tidak menampilkan `send_welcome_email` (bawaan 1), jadi alur Desk bawaan selalu melewati jalur Error Log tanpa Email Account (users W16, J24). Mencentang ulang hanya bisa di form penuh (C18). (5) zxcvbn di jalur kritis: setiap Password control memanggil `test_password_strength` [N auth], dan pemilik serta pendekatannya berbeda (C5). (6) Pemilik DocShare (C1) dan isi Error Log (C4). (7) "Langsung berlaku": upstream membuang cache user **sebelum** commit [S V6]. Pengulangan sesudah commit (users J3) dan `clear_user_cache` semua user (`clear_permissions_cache`) wajib, karena L1 meta Karat tanpa TTL. (8) Hapus User (users P2) dan `impersonate` (P4) butuh keputusan user; pengecualian biaya bernama baru sesudah Gate 2 wajib diputus user (K-GATE2-6). (9) Definisi uji 2 detik (acceptance Q-5) perlu diterima user |
| 3. Dua proses scheduler aktif, job terjadwal tepat sekali per jadwal | jobs (W1–W13, 7.2–7.4), acceptance (2.3 invarian I1–I4, 5.4.3), ci (O8), cli (permukaan `scheduler` CLI) | (1) FR-CLI-1 `karat worker`/`schedule` tercatat M6 (`SPEC.md:381`, `:387`). Alternatifnya dua proses `karat dev` (FR-CLI-5, M5) sudah memenuhi "dua proses scheduler" (jobs P1); menarik FR-CLI-1 ke M5 perlu dicatat di keputusan rencana. (2) "Tepat sekali" vs at-least-once DEV-47 jobs: reaper mengulang job yang worker-nya mati, jadi Scheduled Job Log kedua untuk slot yang sama bisa muncul. Definisi I1 harus dipatok di tingkat enqueue per slot (C15). (3) Lease dan slot di Redis `<db>\|karat:sched:*` terhapus `clear_cache()`, restore, `flush_karat_redis`, atau LRU (G6). (4) Tempat uji di CI berbeda: acceptance memakai tahap `jobs` paralel difftest, ci memakai tahap `rust` (C11). (5) Job uji harus method Rust terdaftar dan idempoten; acceptance mengusulkan `save_to_db` (jobs W11), jadi acceptance 3 menunggu J3/J5. (6) Uji waktu nyata di host bersama layanan produksi; hanya I1/I3/I4 invarian keras |
| 4. Comment, assignment, dan tag muncul di timeline | timeline (5.1, 7), acceptance (2.4, spec `desk-timeline`), jobs (W12 `make_notification_logs`) | (1) Tag tidak pernah di timeline upstream [S V11][N timeline O]: errata E-22 menunggu user (acceptance Q-7). (2) **ToDo ber-field global search** [O-DB], jadi `assign_to.add` D-4 S-DOC-08 sesudah ToDo `Ported` (G1, 3.3); timeline tidak menyebutnya. (3) Notification Log: DEV-29 sinkron vs antrean (C2). Di oracle job berjalan asinkron, jadi spec memakai `eventually` [N acceptance 6.4]. (4) Comment milik sendiri hanya tampil lewat realtime `docinfo_update` [N timeline], jadi realtime adalah jalur kritis (risiko U6 diterima Gate 2). (5) Tag baru di oracle hidup: timeline vs acceptance (C7). (6) Penjaga seed buta kolom `_liked_by`/`_comments`/`_user_tags`/`_assign` (C-3 review G4) ditarik ke M5 oleh acceptance, tetapi pemiliknya belum ditetapkan. (7) Subset markdown2 dan notice MIT-nya |
| 5. Backup oracle → restore ke Karat dan backup Karat → restore ke oracle | cli (C1–C10, 7.4), acceptance (2.5, 5.4.4), ci (O8), auth (2.1, 6 butir 16) | (1) Tiga usulan skrip/tahap (C10). (2) Semantik `encryption_key` (C13, V8). (3) Backup terenkripsi dan partial: M5 (cli) vs M6 (acceptance) (C12). (4) Biner eksternal `mariadb-dump`/`mariadb`/`tar`/`gpg` menjadi prasyarat runtime tanpa entri `docs/deps.md` (cli D-CLI-1). Interop klien host 10.6 ↔ server 11.8 baru diuji satu arah. (5) `karat restore` menghapus semua `<db>\|*`, termasuk antrean job (G6). (6) Tafsir "restore ke oracle" = OE dari image terpatok (acceptance Q-4, cli D-CLI-6) perlu diterima user. (7) `--force` mengubah validasi (V9). (8) Restore saat `karat serve` hidup: pool memegang koneksi DB yang di-drop [N cli] |
| DoD: CI full hijau HEAD, docs mutakhir, CHANGELOG, tanpa `TODO` tanpa issue, laporan | ci (W1, W7–W9), acceptance (5.2 registri, `check-m5-docs.sh`), customize (8 butir 7 dokumen) | (1) Anggaran 45 menit di tepi (bagian 5, baris waktu CI). (2) Baris `docs/upstream-map.md` dan `CHANGELOG.md` hanya disebut customize dan timeline; aturan `TODO` tidak disebut siapa pun (G8). (3) Penomoran DEV/errata/stub bertabrakan (C8). (4) K-GATE2-15: tidak ada push sampai user mengonfirmasi visibilitas repo, padahal DoD menulis "CI untuk commit yang di-push" (G10). (5) Notice ADR 0006 untuk zxcvbn, croniter, markdown2, data `pytz`, dan (bila diputus) dateutil/sqlparse hanya didaftar acceptance 5.5 |

### 2.2 FR, controller, dan butir Gate 2 → catatan → celah

| FR / butir | Catatan | Celah atau catatan kritik |
| --- | --- | --- |
| FR-DESK-7 timeline dan docinfo (`SPEC.md:355`) | timeline | Method tulis dan controller lengkap. Celah: ToDo global search (G1), jalur notifikasi (C2), Communication dan seed timeline di fixture v5 (F8), errata tag. K-1/K-2 kebocoran tag terverifikasi [O V12]: DEV fail-safe atau tiru menunggu keputusan |
| FR-DESK-8 Customize Form + DDL (`SPEC.md:356`) | customize, acceptance | Lihat acceptance 1. `fetch_to_customize` dan endpoint bantu sudah terverifikasi [N]. Sisi tulis semuanya [P] di DB pribadi atau [S], jadi butuh satu jendela gerbang untuk verifikasi |
| FR-DESK-9 User, Role, Role Permission (`SPEC.md:357`) | users, auth | `get_open_count` (G2), global search (G1), hook User Invitation (S-PERM-01, G4), hapus/rename User dan `impersonate` (keputusan), tombol form User/Role (sapuan A7, G7) |
| FR-DB-8 schema sync, `type_map` termasuk index dan unique (`SPEC.md:290`) | customize W1 | `type_map`/`get_definition` terverifikasi [S V3]. "Termasuk index" butuh dbdiff skema, karena index tidak mengubah `CHECKSUM TABLE` [N acceptance DB 3.4]. `DbTable.create` ditunda ke M6 (usul S-META-10). `rename_column` menghilangkan NOT NULL/DEFAULT (perilaku upstream, risiko data) |
| FR-JOB-1 `enqueue` (`SPEC.md:367`) | jobs W1, W10 | Terverifikasi [S V1]. Migrasi empat pemakai DEV-29 menyentuh skenario M3/M4 (`write/delete/*`, `write/bulk/*`). Pemanggil M5 dari topik lain (`create_contact`, `make_notification_logs`, `rebuild_for_doctype`, `schedule_files_backup`) bergantung J0. Nuansa dedup di V1 |
| FR-JOB-2 worker at-least-once, Error Log (`SPEC.md:368`) | jobs W2–W3 | DEV-47 (at-least-once) bertabrakan nomor (C8) dan berinteraksi dengan acceptance 3 (C15). Isi Error Log memperluas DEV-37 (C4). Redis 6320 `allkeys-lru` tanpa persistensi tidak cocok untuk antrean (jobs P5, G6). `tabError Log` MyISAM, jadi baris bertahan lintas rollback [O-DB V12] dan tidak terlihat dbdiff skenario [N ci W4] |
| FR-JOB-3 scheduler + lock Redis (`SPEC.md:369`) | jobs W4–W7, W13 | Upstream memakai FileLock per bench, bukan Redis [S V2]. Lease per site plus slot Lua adalah keputusan rencana (bukan DEV, tidak terlihat klien). Port croniter 6.0.0 dengan golden oracle |
| FR-AUTH-6 Password (`SPEC.md:329`) | auth W5–W6 (enkripsi M3 lewat E-14) | `ignore_save_passwords` harus ada sebelum User `Ported`. DEV-21 tetap. Semantik key saat restore (C13) |
| FR-AUTH-7 pembatasan login (`SPEC.md:330`) | auth W2 | Terverifikasi [S V7]. Oracle melihat semua host sebagai IP 10.0.2.1 [N auth], jadi skenario lockout wajib `isolation: reset`. `rate_limit`/`conf.rate_limit` (S-HTTP-13 bagian) ikut auth W3–W4 |
| FR-CLI-5 `karat dev` (`SPEC.md:392`) | jobs W9, cli C1 | Dua pemilik `SiteRunner` dan komposisi registri (C11). Sepakati sebelum jobs J4 dan cli C1 menulis kode |
| FR-CLI-9 backup/restore (`SPEC.md:396`) | cli C2–C4, C7–C10; acceptance | Lihat acceptance 5. `/backups` 500 `IndexError` dan Error Log penelusuran jalur ditiru, tetapi skenarionya `reset` |
| FR-CLI-10 perintah admin (`SPEC.md:397`) | cli C5–C6; jobs W9 (`scheduler`) | `add-system-manager` menunggu controller User. Mode baca-saja maintenance menyentuh `Tx` dan semua jalur tulis [S V10] |
| Controller User | users W1, W3, W12–W17; auth W5/W8 | Jalur kritis acceptance 2. Prasyarat: global search (G1), FR-JOB-1 (J0), DocShare (C1), zxcvbn (C5), `set_default` (W15), Permission Log umum (W10), onload lewat registri (W3) |
| Role, Has Role, Custom DocPerm, User Permission | users W5–W8 | Permission Manager: `update` membuang cache setelah commit, sedangkan `validate_permissions_for_doctype` membuangnya sebelum commit dan juga membuang cache semua user [S V6]. Has Role berdiri sendiri hanya `before_insert` (tanpa pembuangan cache) |
| DocShare | users W9, timeline 5.1 | Dua pemilik (C1) |
| Custom Field, Property Setter, Customize Form | customize W2–W5 | Lihat acceptance 1. `idx` 0-based, validasi antar Property Setter, presisi tanpa DDL: semuanya ditiru [N customize] |
| Comment, ToDo, Tag | timeline | ToDo global search (G1). Tag `Prompt` (nama bukan hash) [O-DB] bertentangan dengan aturan nama oracle hidup M4-D4 (C7) |
| Error Log | jobs W3; users W16; auth (`skip_error_log`); cli C7 | Satu pemilik penulis `log_error` (jobs) dan satu DEV (perluasan DEV-37) |
| Scheduled Job Type | jobs W5–W6 | Kuirk mutasi `cron_format` dan offset Maintenance per nama site (ignore atau variabel per sisi) [N jobs] |
| Controller tersembunyi (di luar `SPEC.md:411`) | users (Contact W17, Permission Log W10, Notification Settings), timeline (Notification Log, Tag Link, Document Follow, View Log, Version onload), jobs (Scheduled Job Log), cli (Access Log `/backups`) | Semuanya punya pemilik, tetapi ADR 0004 butir 8 menuntut daftar di laporan bagian "Beda dari SPEC". Belum ada catatan yang menyatukan daftar itu |
| K-G2-8 `active_sessions`/My Settings | users W2–W4, J20–J21, J28; auth W10 | Uji negatif eskalasi lewat My Settings dan sesi user lain wajib. `social_logins` permlevel 0 bisa ditulis user sendiri (catatan M7) |
| DEV-46 (awal M5) | auth W1, 7.1 | Gate 2 menetapkan fail-safe `delete_items` untuk item bukan str. auth memperluasnya: varian 0/false menghapus seluruh tabel [O-DB V12], `frappe.client.delete`, job `delete_bulk`, opsional `remove_encrypted_password` dan `assign_to.remove` nama int. Perluasan perlu dicatat ORCH (dan masuk draf GHSA) |

## 3. (b) Klaim yang bertentangan dan pengecekan ulang

### 3.1 Konflik antar catatan

| ID | Klaim A | Klaim B | Bukti | Putusan usul |
| --- | --- | --- | --- | --- |
| C1 | users W9: DocShare `Ported` minimal (`share_with_self`: `validate`, `after_insert`, `on_trash`), "satu pemilik bersama timeline" | timeline 5.1 butir 2: DocShare `Ported` penuh plus `share.add`/`set_permission`/`get_users` | Insert User selalu memanggil `share_with_self` [S `user.py:484-490`] | **Satu pemilik: timeline** (permukaan penuh) dengan API `add_docshare` yang dipakai users. U2/U3 users dijadwalkan sesudahnya |
| C2 | timeline 5.2: `make_notification_logs` tetap DEV-29 (sinkron sesudah commit) | jobs W10/W12: semua `frappe.enqueue` lewat antrean nyata, DEV-29 dipersempit | Upstream: `enqueue_create_notification` → `frappe.enqueue(..., enqueue_after_commit=True)` [S `notification_log.py:157-163`]; job oracle asinkron | **Satu keputusan FR-JOB-1**: `ctx.enqueue` ke antrean nyata untuk semua `frappe.enqueue`. DEV-29 tersisa untuk callback `frappe.db.after_commit` (`File._delete_file_on_disk`). Harness `karat_jobs_idle` serentak (ci W5) |
| C3 | users W18: global search User/Contact "milik topik jobs", prasyarat W1 | jobs 2.7 tabel SJT: "antrean `global_search_queue` tidak pernah diisi Karat (S-DOC-08)"; `sync_global_search` NoOp terjaga | [O-DB] field global search di User, Contact, ToDo; [R] `guard.rs:229-251`; skenario `write/guard/review_global_search_child` `milestone: M5` | **Tahap baru dengan satu pemilik** (G1): port `update_global_search` sisi request (dorong ke Redis Karat), dan `sync_global_search` nyata atau NoOp terjaga sesuai keputusan. Wajib sebelum User/ToDo `Ported` |
| C4 | users J6/P5: "DEV baru" untuk isi Error Log Karat (traceback bukan Python) | jobs 5.3: DEV-37 diperluas (metadata `background_job`, `details` SJL) | `docs/deviations.md` DEV-37 sudah mencakup `error` gaya Karat, `fingerprint` kosong, dan `metadata` bentuk `http_request` | **Perluas DEV-37**, tanpa DEV baru. Penulis tunggal `log_error` di jobs W3 |
| C5 | users W14/P6: dependency crate `zxcvbn` diterima bila property test setara | auth 7.4: port sendiri dari zxcvbn-python 4.5.0; crate ditolak (REFERENCE_YEAR 2017, regex backreference, tipe keluaran) | [N auth O] versi oracle zxcvbn 4.5.0 | **Pemilik auth W7, port sendiri.** Notice MIT per ADR 0006. users memakai API-nya |
| C6 | users W19: `/update-password` di M5 | auth 5.2: tetap S-WWW-12, M6 (dicapai lewat tautan email) | `docs/stubs.md` S-WWW-12 (a): "Dihapus di" **M5** (FR-DESK-9 `SPEC.md:357`) | **M5 (users)**. Menunda ke M6 berarti menjadwal ulang baris registri, jadi butuh keputusan user |
| C7 | timeline 5.5: Tag master baru `e2e-${uniq}-tag` plus langkah hapus eksplisit | acceptance 2.4: tidak membuat Tag baru di oracle hidup; pakai `kt4-tag-a/b` | [O-DB] Tag `autoname` `Prompt` (bukan hash); M4-D4 hanya mengizinkan dokumen bernama hash | **acceptance**. Tag baru hanya di skenario `reset` atau OE |
| C8 | customize: DEV-47 (write Customize Form), DEV-48 (`rename_fieldname`); jobs: DEV-47 (at-least-once), DEV-48 (izin RQ virtual) | timeline: DEV kebocoran tag tanpa nomor; cli: DEV CLI kecil; users: DEV Error Log; errata E-22 (timeline, acceptance); stub S-JOB-01..04, S-CLI-01/02, S-DESK-08, S-META-10, S-DOC-2x, S-AUTH-1x, S-DESK-NN | `docs/deviations.md` berakhir di DEV-45 (DEV-46 dialokasikan Gate 2); errata berakhir di E-21; stub tertinggi S-DESK-07, S-META-09 [R] | **Rencana mengalokasikan nomor per tahap sebelum gelombang 1** (pola M4 G6) |
| C9 | customize H-C1..C8: reset sadar-skema, dbdiff skema, `schema-noop.sh`, H-C8 penjaga | acceptance 5.4.1–5.4.2 (K-AC-3) dan ci O1/W4: implementasi yang sama di `dbdiff.rs`; ci mengusulkan `schema-noop` digabung ke container `roundtrip.sh` | Ukuran klona `CREATE TABLE LIKE` berbeda: ci 18,4 detik, acceptance 35 detik (keduanya [U]/[DB], derau host) | **Satu pemilik harness/CI** untuk `dbdiff.rs`, `runner.rs`, `harness.sh`, `ci.sh`, `roundtrip.sh` di gelombang 1 (pertanyaan terbuka ci). customize memakai antarmukanya |
| C10 | acceptance: `scripts/oe.sh` (bench serve) dan `scripts/backup-cross.sh` (sumber = DB `e2e-karat` sesudah spec) | cli: `scripts/oracle-sandbox.sh` dan `scripts/acceptance5.sh` (DB uji `karat_a5_*`); ci O8: tahap `backup-rt` | Ketiganya faktor dari `scripts/roundtrip.sh` | Satu skrip container sekali pakai (`oracle-sandbox.sh` dengan mode `serve` dan `restore`) dan satu skrip acceptance 5. Sumber data ditetapkan rencana |
| C11 | acceptance 5.4.6: acceptance 3 di tahap `jobs` paralel `difftest`; cli C1/C5: `SiteRunner` dan permukaan `scheduler` CLI milik cli | ci O8: acceptance 3 di tahap `rust`; jobs W9: `karat dev`/`worker`/`schedule`/`scheduler ...` | – | Tetapkan pemilik `SiteRunner` (usul jobs J0) dan tahap CI acceptance 3 (usul tahap `rust` bila < 1 menit, sesuai ci) |
| C12 | cli C2/C4: enkripsi `gpg` dan `partial-restore` di M5 | acceptance 5.6: backup terenkripsi dan partial ditunda ke M6 berjangkar FR-CLI-11 `SPEC.md:398` | FR-CLI-9 menyebut "format dan penamaan file bench" (`-enc`, `-partial` bagian dari format); jangkar `SPEC.md:398` (migrate `--all-sites`) lemah | Rencana memutus. Bila ditunda, perlu baris stub dengan jangkar yang lebih tepat atau keputusan user |
| C13 | acceptance 2.5 (a) dan 6.3 butir 17: Password field terbaca dengan `encryption_key` dari `site_config_backup`; "restore ke site Karat baru harus memakai key sumber" | cli 2.1: berkas itu "tidak dibaca `bench restore`"; auth 6 butir 16: restore silang hanya mendekripsi karena key fixture sama | [S V8] | Karat meniru bench (tidak menyalin key). Uji acceptance 5 mencatat bahwa kesamaan key adalah prasyarat lingkungan. Menyalin key otomatis = DEV baru |
| C14 | acceptance 4.1: invalidasi pub/sub dan "pemanggil `clear_doctype_cache` jalur tulis (M3)" | customize 4.x/6.4 dan users 4.3 butir 4: belum pernah dipanggil jalur tulis mana pun | [R] `grep`: pemanggil hanya `crates/karat-meta/tests/cache_redis.rs` | **customize benar.** W7 customize dan W11 users adalah pemanggil pertama |
| C15 | acceptance 2.3 I1: "per (SJT, slot) paling banyak satu eksekusi" (log worker dan Scheduled Job Log) | jobs 6.1 butir 1 (DEV-47): job yang lease-nya lewat diantre ulang sampai 3 kali; invarian 7.4 butir 5 hanya menjamin satu **enqueue** per slot | [S] `update_scheduler_log` meng-commit SJL `Start` sebelum method berjalan (`scheduled_job_type.py:168-187`), jadi eksekusi ulang menulis SJL kedua | Acceptance 3 dipatok sebagai "satu enqueue per slot, dan satu SJL `Complete` per slot bila tidak ada worker mati". Matinya worker diuji terpisah sebagai FR-JOB-2. Tafsir ini dicatat di rencana |
| C16 | jobs 7.2: semua kunci antrean dan scheduler berprefiks `<db>\|` "supaya `flush_karat_redis` berlaku" | users J4/W11: `clear_site_cache` = hapus `<db>\|*` kecuali padanan `persistent_cache_keys`; cli C3: restore hapus semua `<db>\|*`; cli C5: `clear-cache` | [S `cache_manager.py:311-316`] pembersihan memakai `frappe.cache` (`redis_cache`), bukan `redis_queue` | Lihat G6: antrean dikeluarkan dari pembersihan cache, atau masuk daftar persisten Karat |
| C17 | acceptance 5.1 spec acceptance 2 langkah b: password diisi lewat field `new_password` di `/desk/user/new` | auth 2.5 dan 7.6: `new_password` tersembunyi; password lewat dialog Change Password (`change_password` lalu simpan User) | [S `user.json`] `new_password` `hidden: 1`, section `change_password` `hidden: 1`; [S `user.js:132-175`] tombol "Change Password" hanya di dalam `if (!frm.is_new())` | **auth benar.** Spec memakai dialog Change Password sesudah user tersimpan (prototipe OE acceptance memakai API `frappe.client.insert`, bukan Desk) |
| C18 | users J24: E2E acceptance 2 melewati jalur Error Log tanpa Email Account (W16) | auth risiko terakhir: E2E menghindari cabang email dengan menghapus centang "Send Welcome Email" | Quick Entry tidak menampilkan `send_welcome_email` (bawaan 1) [N users J24] | Keduanya: Quick Entry (jalur Error Log, W16 wajib) dan form penuh tanpa centang |
| C19 | jobs 5.2: `check_for_update` M6, S-BOOT-18 dijangkar ulang (butuh keputusan) | jobs P6 dan acceptance 5.2.1: NoOp terjaga di M5, baris dihapus | Inkonsistensi di dalam jobs | Pakai default P6 (NoOp terjaga, nilai sama dengan oracle yang scheduler-nya mati) |
| C20 | cli 4: S-HTTP-05 "salah untuk bawaan v16" | `docs/stubs.md` S-HTTP-05 sudah mencatat "mode baca-saja belum ada", kelas D-4 | [S V10] | Bukan divergensi diam; baris terdaftar yang dihapus M5 (C6 cli) |

### 3.2 Klaim berisiko yang dicek ulang

Keluaran mentah ada di `/tmp/claude-1001/s/655688306844/scratchpad/m5-plan/gaps/` (`q1.sql`, `q1.out`, `http1.out`).
Token dan password disamarkan.

| # | Klaim (catatan) | Hasil |
| --- | --- | --- |
| V1 | Semantik `enqueue`: `job_id`, `deduplicate`, `enqueue_after_commit`, `QueueOverloaded` (jobs 2.1) | **Cocok, dengan nuansa** [S `background_jobs.py:160-247`]. Dedup diperiksa **saat `enqueue` dipanggil**, juga untuk `enqueue_after_commit`. Callback after-commit hanya `q.enqueue_call` tanpa cek ulang, dan `job_id` sama menimpa hash RQ. Akibatnya, dua request yang meng-enqueue `job_id` ber-dedup dalam jendela yang sama sama-sama lolos. `_check_queue_size` juga saat dipanggil. `now=True` tetap melewati dedup lebih dulu. Skrip Lua jobs 7.2 yang men-dedup **saat flush** lebih ketat dari upstream. Bedanya hanya terlihat saat balapan, tetapi harus dicatat di keputusan rencana |
| V2 | Lock scheduler upstream FileLock, bukan Redis; dedup `scheduled_job\|\|<name>` tidak atomik; `CroniterBadDateError` menghentikan sisa loop site (jobs 6.1, 6.2) | **Cocok** [S `scheduler.py:35-59`]: `FileLock(<bench>/config/scheduler_process)`, `acquire(blocking=False)`. `enqueue_events` (133–150) hanya menangkap `CroniterBadCronError`, sedangkan `enqueue_events_for_site` (111–130) menangkap semua exception dengan log, sehingga BadDate menghentikan SJT lain di site itu pada tick itu. `ScheduledJobType.enqueue` (71–88) memeriksa `is_job_enqueued` lalu `enqueue` tanpa atomisitas. `is_dormant` hanya aktif di Frappe Cloud (216–221). [O-DB] index unik `unique_scheduled_job` (frequency, cron_format, method), `cron_format` `varchar(140) NOT NULL DEFAULT ''` |
| V3 | `get_definition`/`type_map` v16 (customize 2.7) | **Cocok** [S `schema.py:417-469`, `mariadb/database.py:183-218`]: Link → `uuid` hanya bila DocType tujuan ada dan `autoname == "UUID"` (lookup DB saat DDL); Int length > 11 → `bigint(20)`; Currency/Float/Percent `decimal(length or 21, precision or 9)` dengan presisi dipotong ke lebar; varchar length < 64 dinaikkan ke 64; int length < 11 dipakai apa adanya; NOT NULL untuk Check/Int/Currency/Float/Percent (183) dan default `cint`/`flt`; `unique` dilewati untuk text/longtext dan `for_modification`. Tambahan yang tidak disebut catatan: `Duration` `decimal(21,9)` dan `Rating` `decimal(3,2)` tidak bisa dikonfigurasi (bukan `CONFIGURABLE_DECIMAL_TYPES`) |
| V4 | Custom Field = commit, lalu ALTER, lalu commit; DDL di tengah request (customize 6.2 butir 7) | **Cocok dan lebih luas** [S]: `CustomField.on_update` → `clear_cache(doctype)` + `updatedb` (216–226). `updatedb` (472–488) → `sync` → `commit()`; `alter` → `sql_ddl` (471–478) → `commit()` lalu DDL. `commit()` (1224–1244) **menjalankan `after_commit` saat itu juga**, termasuk realtime, `enqueue_after_commit`, dan pengulangan `clear_doctype_cache`. `commit()` di transaksi baca-saja menjadi `rollback()` (1226–1227). `updatedb` tidak melakukan apa pun untuk DocType Single (479–484) |
| V5 | Invalidasi meta lintas proses upstream tidak sub-detik; upstream mengulang pembuangan setelah commit (acceptance 6.2, customize 6.4) | **Cocok** [S `redis_wrapper.py:483-520`]: TTL lokal 10 menit, maksimum 1024 kunci, "Do not expect sub-second invalidation guarantees across processes". [S `cache_manager.py:132-144`]: `clear_doctype_cache` membuang segera lalu mendaftarkan ulang di `after_commit` dan `after_rollback`. `clear_cache(doctype)` juga `reset_metadata_version` (306–308), dan Karat sudah punya kuncinya [R `karat-meta/src/cache.rs:210-230`]. Dibanding upstream, Karat lebih rawan: L1 tanpa TTL dan tanpa pemanggil (C14) |
| V6 | Simpan User/Has Role dan Permission Manager → cache izin (users 2.8, acceptance 2.2) | **Cocok, dengan nuansa** [S]. `User.on_update` (341–380): `share_with_self`, `frappe.clear_cache(user)` **sebelum commit** (hash `user_cache_keys` termasuk `roles`, `user:<u>`, defaults), enqueue `create_contact` after-commit, `set_default time_zone`, dan `clear_sessions(force)` bila `user_type` berubah. `clear_user_cache` tidak menunda (92–106). `HasRole.before_insert` hanya cek duplikat. Has Role lewat `frappe.client.insert` disimpan via induk (`client.py:insert_doc`), jadi `on_update` User berjalan. Permission Manager: `update` hanya mendaftarkan `clear_cache(doctype)` di `after_commit` (143–156). Sebelum itu `update_permission_property` → `validate_permissions_for_doctype` → `clear_permissions_cache` = `clear_cache(doctype)` + `clear_user_cache()` **semua user** sebelum commit (`doctype.py:1949-1967`). `CustomDocPerm.on_update` = `clear_cache(doctype=parent)` |
| V7 | `LoginAttemptTracker` (auth 2.6) | **Cocok** [S `auth.py:268-301, 516-639`]. Kunci terkunci bila `count > max` dan `first_failure + interval > now`. Kunci dicek di konstruktor tracker, jadi percobaan saat terkunci tidak menambah hitungan. Tracker IP dibangun **sesudah** `find_by_credentials` (verifikasi password pbkdf2 tetap dikerjakan). Sukses menghapus tracker user (bila tanpa 2FA) dan IP. `SecurityException` tanpa `http_status_code` (500) dan `skip_error_log` (`exceptions.py:224-225`). `check_password(delete_tracker_cache)` hanya menghapus `login_failed_count` (`password.py:133-134`). [O-DB] `allow_consecutive_login_attempts` 10, `allow_login_after_fail` 60, `password_reset_limit` 3, `enable_password_policy` 1, `minimum_password_score` 2 |
| V8 | Enkripsi Password `__Auth` dan key saat restore silang (auth 2.1, acceptance 2.5/6.3, cli 2.1) | **Sebagian** [O-DB][S]. `__Auth`: KT Types `password` `encrypted=1` ×6, User `api_secret` `encrypted=1` ×3, User `password` `encrypted=0` ×7 (cocok auth). `restore_backup` → `_new_site(source_sql)` → `make_site_config` hanya bila `site_config.json` belum ada (`installer.py:687`). `_restore` memakai `encryption_key` hanya untuk mendekripsi backup `-enc` (`commands/site.py:274-319`). Tidak ada jalur yang membaca `site_config_backup.json`. Klaim acceptance (C13) adalah syarat operator, bukan perilaku bench |
| V9 | Format backup bench dan validasi restore (cli 2.1–2.2, acceptance 2.5) | **Cocok, dengan koreksi `--force`** [S]. Header ditulis `gzip.open(..., "wt")` lalu dump di-append `\| gzip >> file` (`backups.py:405-420, 460-503`), sehingga berkas berisi gzip dua member dan header memuat `version = frappe.__version__`. `restore_backup`: partial → `exit(1)`. `is_downgrade(...) and not force` → `click.confirm(abort=True)`, dan `validate_database_sql(_raise=not force)` (`commands/site.py:359-366`). Dengan `--force` restore jalan tanpa prompt dan tanpa menolak berkas tanpa `__Auth`. `_new_site` menyimpan `_is_scheduler_enabled(site)` sebelum drop dan `toggle_scheduler` sesudah impor (`installer.py:75, 115`) |
| V10 | Maintenance bawaan v16 = baca-saja, bukan 503 (cli 2.4) | **Cocok** [S `app.py:203-207, 224-239`]: `allow_reads_during_maintenance` bawaan True → `flags.read_only` + `db.begin(read_only=True)` (atau replica); False → `SessionStopped` 503. Ditambah V4: `commit()` di transaksi baca-saja diam-diam menjadi rollback. Karat harus meniru ini supaya Error Log `onload` (seen + commit) dan sesi tidak gagal 503 di tempat tak terduga |
| V11 | Tag bukan item timeline; notifikasi ke Administrator tidak pernah dibuat (timeline 0.2, 2.10) | **Cocok** [S `tag.py:36-50, 88-120`]: `DocTags.add` hanya membuat Tag (bila belum ada), Tag Link, dan `set_value _user_tags` `update_modified=False`, tanpa Comment/Version. [S `notification_log.py:194-198`] `_get_user_ids` memfilter `email IN users`. [O-DB] `tabUser.Administrator.email` = `admin@example.com`, jadi `for_user` "Administrator" tidak pernah cocok |
| V12 | Bug keamanan tiru/fail-safe dan cakupan DEV-46: kebocoran tag (timeline K-1/K-2), RQ Worker (jobs 6.3), `get_perm_info` (users J8), `name = 0` (auth 2.8), Error Log MyISAM (ci 2.4) | **Cocok semua** [O][O-DB][S]. Token `user_perm`: `get_tagged_docs(doctype=KT Simple, tag=%)` → `[["kt4-simple-tag-1"],["kt4-simple-tag-2"]]`; `getdoc kt4-simple-tag-1` → 403; `get_documents_for_tag(#kt4-tag-a)` → kedua nama beserta judul "Tag satu"/"Tag dua". Penyebab [S]: `get_tagged_docs` memakai `qb` mentah (60–63), PQC Tag Link hanya menyaring tingkat DocType (`tag_link.py:35-45`). Token `user_limited`: `get_perm_info(role=System Manager)` → 200 dengan matriks DocPerm; `reportview.get_count(RQ Worker)` → 200 `{"message":1}`; `frappe.utils.scheduler.get_scheduler_status` → 200 `inactive`. [O-DB] `SUM(name = 0)` = 46 dari 46 baris `tabKT Simple` dan 10 dari 10 `tabKT Owned`; `name = 1` → 0. Tiga tabel MyISAM: `tabError Log`, `tabData Import Log`, `__global_search` (337 tabel) |

### 3.3 Temuan Karat HEAD [R]

- `crates/karat-doc/src/guard.rs:check_global_search` (229–251): simpan DocType apa pun yang induk atau child-nya
  ber-`in_global_search`/`show_name_in_global_search` menjawab D-4 "simpan <DocType> (global search)", kecuali File
  dan Report (diam). Pemeriksaan berjalan sesudah `check_status`, jadi pagar ini baru terlihat sesudah User, Contact,
  dan ToDo dipromosikan. Tidak ada catatan yang menguji urutan itu (G1).
- `karat_meta::clear_doctype_cache` hanya dipanggil `crates/karat-meta/tests/cache_redis.rs` (C14).
- `frappe.desk.notifications.get_open_count` tidak ada di registri method (`grep` kosong di `crates/`) (G2).
- `crates/karat-difftest/src/dbdiff.rs:Snapshot::begin` mengambil checksum semua tabel **sebelum** `START TRANSACTION
  WITH CONSISTENT SNAPSHOT`, dan baris "sebelum" baru dibaca saat `finish`. Jadi snapshot tidak menahan MDL selama
  langkah; risikonya ERROR 1412 sesudah `MODIFY COLUMN` dan tabel MyISAM [N acceptance, ci].
- `scripts/redis/compose.yaml`: Redis Karat `--save ""`, `--appendonly no`, `maxmemory 256mb`, `allkeys-lru`. Komentar
  berkas menyatakan Redis ini meniru `redis_cache` bench, bukan `redis_queue`.
- Enam skenario `milestone: M5` yang sudah ada: `read/filter_shape/between_non_ascii` (dateutil),
  `write/naming/review_dnr_sanitize_column_upper` (sqlparse), `write/guard/review_global_search_child` (global search),
  `write/www/login_footer_topbar` (Website Settings), `read/perm/if_owner_shared` dan `read/perm/website_shared`
  (`active_sessions`). Empat pertama tidak dimiliki catatan mana pun (G1, G3, G4).

## 4. (c) Celah yang belum dipegang siapa pun

| ID | Celah | Dampak | Usulan |
| --- | --- | --- | --- |
| G1 | **Global search sisi request** (`update_global_search` dari `run_post_save_methods` mendorong ke `global_search_queue`) untuk User, Contact, ToDo, dan DocType yang dinyalakan lewat Customize Form; plus `sync_global_search`. users menyerahkan ke jobs, jobs menyatakan antrean tidak diisi, timeline tidak menyadari ToDo (C3) | Acceptance 2 (insert User, `create_contact`) dan 4 (`assign_to.add` → ToDo) tetap D-4; skenario M5 `review_global_search_child` gagal | Tahap kecil satu pemilik (usul jobs, ±300–600 baris [E]): dorong ke Redis Karat dengan bentuk antrean upstream. Untuk sync, scheduler oracle mati (`enable_scheduler` 0 [O-DB]) sehingga `__global_search` oracle tetap 0 baris; NoOp terjaga hanya bila disetujui, karena di produksi tidak setara |
| G2 | **`frappe.desk.notifications.get_open_count`** untuk dasbor form User (sembilan `links`: Contact, Access Log, Activity Log, Route History, User Permission, Document Follow, Communication, ToDo, Token Cache), SJT, dan Error Log | Dialog 501 sesudah simpan User dan di "View Full Profile" (K-G2-8); E2E acceptance 2 gagal karena nol 5xx | Pemilik users (pemakai terbesar), dipakai jobs W8. Hitungan per link memakai izin daftar user sesi (**dikoreksi**: lihat "Catatan koreksi" K1; hitungan tautan dihitung tanpa cek izin) |
| G3 | **Empat pengecualian biaya bernama ber-"Dihapus di" M5** yang disetujui Gate 2 (K-GATE2-6): keluarga `dateutil` + `sqlparse.format` (S-META-09, S-QUERY-05, S-DOC-15) dan regex Python redirect (S-WWW-09) | Gerbang registri M5 gagal di empat baris; dua skenario `milestone: M5` gagal; ±1.700–2.800 baris (acceptance 5.2.1, laporan M4 bagian 1) | Tahap "dateutil+sqlparse" dan tahap kecil `fancy-regex`, atau keputusan user menjadwal ulang ke M7 beserta skenarionya (`docs/stubs.md` melarang menjadwal ulang hanya demi gerbang) |
| G4 | **Bagian M5 S-DOC-12 tanpa pemilik**: controller System Settings (skenario `write/file/settings_reset` K-G2-7 **belum ditulis**) dan Website Settings (`write/www/login_footer_topbar`, U4a). Juga **hook User Invitation** (S-PERM-01, FR-DESK-9) | Gerbang registri dan skenario M5 gagal. System Settings juga dibaca FR-AUTH-7 dan `activate_scheduler` (jobs W8 menulisnya) | System Settings ke auth atau jobs (`activate_scheduler` menulis `enable_scheduler`), Website Settings ke tahap www kecil, User Invitation ke users |
| G5 | **Attachment Queue** (S-DOC-17, S-PERM-01) dan **widget Custom Workspace** (S-DESK-05 b) tidak ada di tabel controller M5 SPEC, tetapi barisnya ber-token M5 | Jangkar `SPEC.md:411` lemah; menjadwal ulang tanpa alasan melanggar aturan registri | Jangkar ulang ke M6 `SPEC.md:412` dengan alasan tertulis (acceptance 5.2.1) **dan** catatan keputusan user, karena perubahan jadwal sesudah Gate 2 |
| G6 | **Antrean job dan scheduler berbagi Redis cache.** Kunci `<db>\|karat:jobs:*`/`<db>\|karat:sched:*` terhapus `frappe.clear_cache()` penuh (Role nonaktif, `clear_user_permissions`), `karat clear-cache`, `karat restore`, `flush_karat_redis`, dan eviction LRU. Upstream: pembersihan cache memakai `redis_cache`; RQ di `redis_queue` | Job hilang diam-diam; slot scheduler hilang lalu bisa di-enqueue ulang; lease hilang di tengah acceptance 3 | Keputusan rencana: (a) kunci antrean di luar `delete_keys("<db>\|*")` (daftar persisten Karat), (b) `redis_queue` terpisah `noeviction` (jobs P5) untuk produksi, dan (c) uji integrasi "clear-cache tidak menghapus antrean" |
| G7 | **Sapuan Desk untuk tombol M5** (A7 review G4): User (Change Password, Reset Password yang berujung email M6, Reset OTP M7, Impersonate, View Permitted Documents, View Doctype Permissions `query-report User Doctype Permissions` M6, `frappe.client.get_single_value LDAP Settings`), Role, Customize Form (Reset/Trim Table), SJT (Execute/Skip), Error Log | Tombol yang 501 di layar admin melanggar nol 5xx E2E | Daftar tombol per form dengan status port, D-4 berjangkar, atau disembunyikan. Pemilik acceptance (spec sapuan) |
| G8 | **DoD dokumen**: baris `docs/upstream-map.md` untuk `desk/form/assign_to.py`, `desk/doctype/tag`, `share.py`, `custom/doctype/*`, `database/schema.py`, `utils/background_jobs.py`, `utils/scheduler.py`, `commands/site.py`, `utils/backups.py`, `auth.py: LoginAttemptTracker`; `CHANGELOG.md` M5; aturan `TODO`; `docs/deps.md` untuk `rpassword`, `fancy-regex`, data zxcvbn/`pytz`, dan **biner eksternal** `mariadb-dump`/`mariadb`/`tar`/`gpg`; notice ADR 0006 | DoD milestone | Tiap tahap menambah barisnya; `check-m5-docs.sh` (acceptance) memeriksa |
| G9 | **Satu daftar temuan keamanan M5 untuk GHSA** (K-GATE2-11): kebocoran tag K-1/K-2, daftar RQ Worker terbaca semua user login, `get_perm_info`/`get_all_roles` tanpa cek, Customize Form cukup `read`, injeksi DDL `rename_fieldname`, DEV-46 varian 0/false dan `frappe.client.delete`, unduhan `site_config_backup.json` lewat `/backups`, `get_backup_encryption_key` lewat GET, mention ke user tanpa akses (K-3) | Keputusan tiru atau fail-safe tersebar di lima catatan | ORCH menyusun satu tabel keputusan (tiru/DEV) untuk rencana dan draf GHSA di luar repo |
| G10 | **Push dan DoD**: K-GATE2-15 melarang push sampai user mengonfirmasi visibilitas repo; DoD menulis "CI untuk commit yang di-push". ci W8 juga ingin memindah `cost.py`/`loc.py` ke repo yang terbaca publik | Penutupan M5 tertahan di keputusan user, bukan di kode | Tanyakan ke user sebelum penutupan; sampai itu `ci.sh full` lokal tercatat di `target/ci/history.tsv` (acceptance 5.5) |
| G11 | **Sisa pembersihan riset M5** yang ditolak izin agen: `var/sites-karat_m5r5`, `var/sites-karat_m5r6`, `target/m5r8-pbk` (65 MB), container `karat-m5r6-rt`/`-redis` dan `karat-m5r7-oe`/`-redis` (masih hidup 23.14 WIB), tiga kunci RQ di Redis Karat DB 2, dan scratch `m5-plan/cli/rt/` berisi `site_config_backup.json` dengan `encryption_key` oracle | Disk root, port 18798/18799 terpakai, rahasia di scratch | Tindakan ORCH/user (lihat bagian akhir) |
| G12 | **Pertanyaan Q2 pilot** (`SPEC.md:705`, disarankan dijawab sebelum M5) | Semua catatan memakai default | Catat sebagai pertanyaan user dengan default "tanpa pilot, DocType fixture generik" di rencana |

## 5. (d) Risiko terbesar dan asumsi yang belum terbukti

| Risiko | Dampak | Mitigasi |
| --- | --- | --- |
| **Isolasi DDL di harness.** Index lolos checksum; kolom tambahan menggagalkan reset (`ERROR 1136`); `MODIFY` memicu 1412; ALTER menunggu MDL koneksi idle-in-transaction sampai 86400 detik; Custom Field yang dihapus tidak men-DROP kolom; worker gunicorn oracle bisa memegang meta basi sesudah reset [GERBANG] | CI menggantung di kedua sisi; skenario berikutnya bocor diam-diam; dbdiff "lulus palsu" | Satu pemilik harness (C9) di gelombang 1: reset sadar-skema dengan verifikasi checksum + sidik skema, dbdiff skema, `kill_idle_trx` sebelum skenario DDL, `lock_wait_timeout` sesi harness dibatasi (bukan sesi Karat), flag `ddl: true` wajib `reset`, verifikasi meta oracle sesudah reset di jendela pertama |
| **Waktu CI 45 menit.** Proyeksi ±55 menit tanpa optimasi; set wajib ±45,0 (43–48); belum termasuk G1–G5 dan migrasi DEV-29 ke async (settle tambahan). Menutup celah MyISAM bisa memerahkan suite. Derau host ±10% | Tiga run penutupan gagal anggaran tanpa memotong suite (kriteria berhenti laporan M4) | O1/O2/O3/O7 di gelombang 1 dan diukur di G1 dengan `ci-stats.py`; O4 direncanakan bersyarat sejak awal; acceptance 3/5 di luar jalur kritis |
| **Rantai ketergantungan acceptance 2.** users U3 menunggu jobs J0/J2, global search (G1), penulis Error Log (C4), auth W5/W7/W8, DocShare timeline (C1), dan `get_open_count` (G2) | Acceptance paling terkait menjadi yang terakhir terbukti | Gelombang 1: J0, DEV-46, zxcvbn, harness, fixture v5; gelombang 2: global search, DocShare, Error Log; User `Ported` paling cepat gelombang 3 |
| **"Langsung berlaku" lintas proses.** L1 meta Karat tanpa TTL, `clear_doctype_cache` tanpa pemanggil, upstream membuang sebelum commit. Pesan pub/sub yang hilang (Redis restart, subscriber putus) membuat meta basi selamanya | Revoke terlambat = temuan keamanan; E2E flake | Pengulangan sesudah commit/rollback wajib, uji integrasi dua `AppState`, pertimbangkan TTL L1 (padanan 600 detik upstream) atau cek epoch per request dengan biaya NFR-2 tercatat |
| **Antrean di Redis cache** (G6) dan at-least-once (DEV-47) | Job hilang atau jalan ganda; `make_notification_logs`/`_bulk_action` tidak idempoten | G6 (a)–(c); ack segera sesudah commit; uji kill worker hanya di uji Karat |
| **zxcvbn di jalur kritis.** Skor atau saran beda = password lemah diterima atau ditolak berbeda dari oracle; Desk memanggil `test_password_strength` di setiap Password control | Acceptance 2 dan setiap E2E yang mengetik password | Port auth W7 lebih dulu dengan property test `--property-password` terhadap oracle (baca saja, allow_guest) |
| **Jendela fixture v5.** Gabungan permintaan enam catatan (acceptance F1–F10, termasuk Custom Field/Property Setter di snapshot, empat user baru, Communication), rebuild oracle, artefak (`verify-v5.sql`, `files-v5.sha256`, `seed-docs.txt`, counter, rekaman boot) | Semua topik tertahan bila jendela terlambat; user baru mengubah hitungan dan rekaman M2–M4 | Satu daftar dari acceptance 5.3, uji kering di OE lebih dulu, jendela G1-M5 di akhir gelombang 1 |
| **Ukuran dan kriteria berhenti.** ±29–36 ribu baris produksi [E] vs proyeksi 5,1–10,1 H; aturan 3× per FR (zxcvbn, croniter, markdown2, `dateutil`) | Melewati 3× revisi Gate 1 (9–12 H) atau satu FR > 3× perkiraan → berhenti dan bertanya (CLAUDE.md) | Keputusan user di muka untuk G3, P2/P4 users, J6 RQ virtual, `rename_fieldname`; pengukuran per gelombang |
| **Oracle hidup dan agen paralel.** Alur tulis M5 (User, Role, DDL, Tag Prompt, scheduler, lockout yang mengunci IP 10.0.2.1 bersama selama 60 detik, kuota `reset_password` 3/jam, `mark_all_as_read`) hanya boleh di run berpemulihan. Riset sudah dua kali bertabrakan port (18798 dan 18799) dan meninggalkan sisa yang tidak bisa dihapus agen | Oracle bergeser atau agen saling menembak target yang salah | Tabel port tunggal di rencana, `port_in_use` di setiap skrip server, OE untuk pengembangan, penjaga C-3 ditarik ke M5 |
| **Peniruan bug keamanan.** Keputusan tiru/fail-safe tersebar (G9) | Perilaku tidak aman ikut terbawa, atau deviasi tanpa catatan | Tabel keputusan tunggal; preseden DEV-25/42/45/46 |

Asumsi yang belum terbukti:

- Reset sadar-skema (DROP + `CREATE TABLE LIKE` + `INSERT SELECT` + `ALTER SEQUENCE RESTART`) memulihkan semua tabel,
  termasuk MyISAM dan sequence, dalam skala CI. Yang sudah diukur baru 1–2 tabel di DB pribadi [N acceptance,
  customize, ci].
- `FLUSHALL` reset membuang meta `ClientCache` di semua worker gunicorn oracle (tracking invalidation) [GERBANG].
- Lease pemimpin + slot Lua tahan `SIGSTOP`/`SIGCONT` dan uji waktu nyata tidak flaky di host bersama layanan produksi.
- Port zxcvbn, croniter 6.0.0 (subset), dan subset markdown2 + detektor D-4 setara oracle untuk korpus di luar
  golden.
- Predikat Unicode CPython (`isalpha`/`isdigit`/`\w`) dan manifest `dir()` controller dari Python oracle stabil sampai
  naik tag.
- Dump `mariadb-dump` host (10.6) dan container (11.8) saling bisa diimpor di kedua arah. Yang diuji baru host → DB
  pribadi dan bentuk Karat → container [N cli].
- Estimasi O3 (probe `EVAL_RO` antrean oracle) hanya ditiru di Redis Karat [N ci].
- User menerima empat tafsir: acceptance 4 (tag di sidebar, E-22), acceptance 5 (OE sebagai "oracle"), "langsung
  berlaku" 2 detik, dan acceptance 3 di tingkat enqueue per slot (C15).

Keputusan user yang menumpuk untuk rencana M5 (default usul dalam kurung):

1. G3 `dateutil`/`sqlparse`/regex (port di M5 sesuai jadwal Gate 2).
2. Hapus User (pengecualian biaya bernama sampai M6) dan `impersonate` (port bila < 0,1 H).
3. `rename_fieldname` (port M5 dengan validasi fieldname, DEV fail-safe).
4. DEV-47 customize: tuntut `write` Customize Form (fail-safe).
5. Kebocoran tag K-1/K-2 (fail-safe).
6. RQ virtual J6 dan izinnya (tunda ke M7; bila di-port, fail-safe).
7. `get_perm_info` (tiru + GHSA).
8. Perluasan DEV-46 (ya, termasuk `frappe.client.delete`).
9. FR-CLI-1 ditarik ke M5 (ya, dicatat di keputusan).
10. Backup terenkripsi/partial (rencana memutus, C12).
11. `/update-password` (M5).
12. Errata E-22 dan tafsir acceptance 3/5 (terima).
13. Q2 (default SPEC).
14. Visibilitas repo dan push (G10).

## Data yang ditulis ke oracle selama kritik ini

- Tidak ada dokumen dibuat, diubah, atau dihapus. Tidak ada sesi cookie, `bench console`, DDL, backup, atau akses
  Redis oracle.
- `SELECT` hanya-baca ke DB `_3e181f3821d6dfc2` di bawah `oracle_lock_shared` (engine tabel, System Settings, jumlah
  baris, `tabSeries`, `__Auth` per jenis, DocType/DocField, index SJT, Comment `Deleted`, Has Role, `name = 0`).
- HTTP GET bertoken (`user_perm`, `user_limited`): `get_tagged_docs`, `getdoc` (403), `get_documents_for_tag`,
  `get_perm_info`, `frappe.utils.scheduler.get_scheduler_status`, `reportview.get_count RQ Worker`. Satu GET ke path
  salah `frappe.core.doctype.scheduled_job_type.scheduled_job_type.get_scheduler_status` dijawab 417
  `ValidationError` "Failed to get method". Sesudahnya dicek: `tabError Log` 0, `tabDeleted Document` 0. Request
  bertoken bisa memperbarui `last_active` user token, seperti di M4.
- `tabSeries` tetap `('' 12, KT- 2, KT-SER-2026- 3, KTS- 7)` sebelum dan sesudah. Custom Field 3, Property Setter 0,
  User 8, Role 30, User Permission 7, Error Log 0, SJL 0.
- Dua Comment `Deleted` untuk Error Log (`mog00vjom7` 16:17, `2sggd5co8s` 22:06) yang dilaporkan timeline masih ada.
  Tidak disentuh.

## Insiden dan pembersihan

- Port 18799 (dialokasikan untuk kritik ini) sudah dipakai `redis-server 127.0.0.1:18799` milik container
  `karat-m5r7-oe-redis` (riset acceptance). Port 18798 dipakai `bench --site oe.localhost serve` container
  `karat-m5r7-oe`. Ini insiden port ketiga di riset M5 (acceptance 9.2, ci 2.5). Kritik ini tidak menyalakan Karat
  pribadi, jadi tidak ada tabrakan baru, dan proses milik agen lain tidak disentuh.
- Tidak ada DB, user DB, `var/sites-*`, kunci Redis, sesi, atau binary yang dibuat, jadi tidak ada yang perlu
  dihapus. Tiga berkas teks kecil di scratch `m5-plan/gaps/` (`q1.sql`, `q1.out`, `http1.out`; tanpa token atau
  password) dibiarkan sebagai bukti bagian 3.2.
- Sisa riset lain yang masih ada saat diperiksa 23.14 WIB (G11, perlu ORCH/user): `var/sites-karat_m5r5`,
  `var/sites-karat_m5r6`, `target/m5r8-pbk` (65 MB), container `karat-m5r6-rt`, `karat-m5r6-rt-redis`, `karat-m5r7-oe`,
  `karat-m5r7-oe-redis` (`--rm`, berhenti sendiri lewat penjaga waktu), dan tiga kunci di Redis Karat DB 2
  (`rq:job:karat.localhost||dcd2cc20-...`, `rq:queue:home-frappe-frappe-bench:default`, `rq:queues`). Tidak ada DB atau
  user MariaDB `karat_m5*` yang tersisa.
- Tidak ada commit dan tidak ada `git add`. Satu-satunya berkas repo yang ditulis: `docs/m5/gaps.md`.

## Catatan koreksi (13 Des 2026, revisi 1 rencana M5)

Klaim di atas yang terbukti salah saat review independen rencana (`docs/m5/plan.md` bagian "Riwayat revisi", revisi 1).
Teks asli dibiarkan supaya jejak kritik tetap terbaca.

- **K1 (G2, bagian 4):** "Hitungan per link memakai izin daftar user sesi" keliru. Di
  `frappe/desk/notifications.py:241-438` izin hanya diperiksa atas dokumen induk
  (`get_lazy_doc(check_permission=True)`). Jumlah tautan eksternal dihitung `get_doc_count` = `frappe.get_all(...,
  limit=100, distinct=True, ignore_ifnull=True, order_by=None)` tanpa cek izin. `get_list` berizin hanya dipakai di
  `get_external_links_in_child_tables`, dan tautan internal = `len(names)` dari field dokumen. Ada pula
  `@frappe.read_only()` dan `execution_timeout(1)`: timeout seluruhnya menghasilkan `{"count": []}`, timeout satu
  hitungan menghasilkan `"?"`. Reviewer mengonfirmasi di oracle: token `user_limited` atas User miliknya mendapat
  Activity Log `count` 45, sedangkan `reportview.get_count` Activity Log ditolak. Rencana: S7 dan U5 K11.

## Celah penutupan M5 (S26a, 20 Des 2026)

Ditambah tahap S26a (penutupan M5, gelombang 5) atas keputusan K-M5-64 dan K-M5-78 ([decisions.md](decisions.md)),
dari [handoff-wave4.md](handoff-wave4.md) bagian 10-11, [review-g4.md](review-g4.md) bagian 4.4-4.5, dan handoff lajur
G4-fix. Bagian ini hanya mencatat celah yang dibawa ke M6/M7; teks di atas tidak diubah. Laporan
[report.md](report.md) bagian 10 merujuk daftar ini.

### C-M5-1 Langkah persiapan per sisi di difftest (K-M5-64, M6)

- **Celah.** `karat-difftest` tidak punya langkah persiapan yang berbeda per sisi (SQL atau `site_config` yang hanya
  dijalankan ke satu DB, lalu dipulihkan reset skenario). Konfigurasi yang di oracle dibuat lewat HTTP tetapi di Karat
  baru bisa dibuat sesudah controller M6 (Email Account keluar, Notification, Document Naming Rule; D-4 S-DOC-12), atau
  yang hidup di `site_config.json` (mode baca-saja `maintenance_mode`/`read_only`, S-HTTP-05), tidak bisa disiapkan
  sama di kedua sisi. Fixture v6 sengaja tidak dibuat (K-M5-52, K-M5-64).
- **Akibat di M5.** Bukti dipecah: sisi Karat lewat uji DB yang menulis konfigurasi langsung ke DB uji
  (`g3fixu_*`, `g4fixu_*`: `karat-desk --test g4fixu_account_db`, `g4fixu_login_activity_log_db`, `g4fixu_view_log_db`;
  `karat-doc --test g3fixu_autoname_db`), sisi oracle lewat skenario OE ber-`milestone: M6` yang gagal di luar gerbang
  terhadap Karat di langkah pembuatan konfigurasi: `write/user/change_password_outgoing`,
  `write/user/reset_password_outgoing`, `write/user/reset_password_guard_s_doc_08`,
  `write/user/update_password_guard_s_doc_08`, `write/naming/dnr_property_setter`. Mode baca-saja `getdoc`
  `deferred_insert` View Log (S-DOC-10, G4-fix-u butir 6) tanpa skenario sama sekali.
- **Usulan M6.** Field skenario `prepare` per sisi (mis. `prepare: [{ side: karat, sql: ... }]` atau
  `site_config: { side: both, set: {...} }`) yang hanya sah untuk `isolation: reset`, dicatat di log dan TSV seperti
  isolasi opt-in K-M5-73, dan ditolak loader bila menyentuh tabel yang dibandingkan skenario itu tanpa `deviation`.
  Begitu controller Email Account/Notification/Document Naming Rule di-port (M6 `SPEC.md:412`), kelima skenario di atas
  dinaikkan ke gerbang M6 tanpa langkah persiapan.

### C-M5-2 Celah harness dan CI lain yang diketahui

| # | Celah | Asal | Rute |
| --- | --- | --- | --- |
| 1 | `DdlSnapshot`: tabel yang tidak pristine saat begin lalu dibangun ulang `ALGORITHM=COPY` masih lewat snapshot (probe G3-fix-h 1/6 diam); tidak terjangkau skenario saat ini | review-g4 4.5 E4 | M6 |
| 2 | Penjaga A9 terduplikasi di 7 crate (uji DB yang menyentuh cache bersama) | K-M5-65 c | M7 (refaktor tanpa perubahan perilaku) |
| 3 | `DIFFTEST_ORACLE_CACHE_CLEAR=0` (pengembangan) hanya tercatat di log tahap, tidak di `target/ci/history.tsv`, jadi `check-m5-docs.sh --final` tidak bisa menolaknya; `ci.sh` tidak pernah mengisinya | handoff-g4fixh "Isu terbuka" | **Ditutup di M5** (K-M5-82 c): baris `pembersih:oracle-cache override` dan total `tidak-sah` (G4-fix-h `fd488b8`), ditolak eksplisit `check-m5-docs.sh --final` (S26b `a4161cc`) |
| 4 | Pembersih cache oracle `oracle/scripts/oracle_cache_clear.sh --target live` baru dibuktikan di OE; run pertama ke oracle hidup di gladi ulang G4 (fail-closed: worker tanpa pelanggan = tahap `difftest` GAGAL) | handoff-g4fixh "Isu terbuka" | **Ditutup di M5**: LULUS di setiap blok gladi ulang pertama dan ke-2 (`20261220T070046Z`, handoff-wave4 14.7) dan tiga run penutupan S26b (laporan bagian 13) |
| 5 | Rekaman method `@M5` campuran: dua entri (`execute_event`, `activate_scheduler`) dari OE S24 karena test tulis `desk-jobs-scheduler` dilewati di oracle hidup | handoff-wave4 bagian 10 butir 10 | rekam ulang di OE berproksi bila spec berubah |
| 6 | `heavy.sh`: proses anak yatim ikut memegang kunci giliran; sesudah `HEAVY_LOCK_WAIT` perintah berjalan tanpa giliran (dengan peringatan) | review-g4 4.5 E11 | catatan operasional ORCH |
| 7 | Sidik `ciopt` tidak mencakup config Cargo di direktori induk, `$CARGO_HOME`, atau `RUSTFLAGS` (kini tidak ada; toolchain dipin) | review-g4 4.5 E6 | M7 bila lingkungan berubah |
| 8 | Bukti difftest DEV-48 (Customize Form `write` sebelum langkah pertama): fixture tanpa role ber-read tanpa write Customize Form | review-g4 4.5 B3 | M6 (skenario OE `isolation: reset` dengan Custom DocPerm read), bukan syarat M5 |
| 9 | Runtime Submission Queue (`queue_in_background`) tidak masuk daftar periksa review G3/G4 | review-g3 4.5 lensa D, review-g4 4.4 | M7 hardening |
| 10 | Controller Document Naming Rule (`validate_fields_in_conditions`, `validate_duplicate`, `on_update`/`on_trash` `clear_doctype_map`) masih `Unported`, jadi `write/naming/dnr_property_setter` (K-M5-63 d) ber-`milestone: M6`; sisi Karat K-M5-45 b dibuktikan uji DB `g3fixu_autoname_db` | handoff-g4fixu "Permintaan" 2; K-M5-82 f (E6, baris ini ditegaskan S26b) | M6 `SPEC.md:412` (S-DOC-12) |
| 11 | `get_tagged_docs` DEV-50 menyaring per baris (biaya ±1-2 query per dokumen ber-tag, tidak ada di upstream) | `docs/bench.md` 11.6, K-M5-56 | M7 (satu query berkondisi izin, semantik DEV-50 tetap) |
| 12 | `check_path_safety` (`crates/karat-desk/src/backups.rs`; review menyebut `file/store.rs:68`) realpath gaya abspath-dulu berbeda dari `posixpath.realpath` hanya bila ada symlink di `private/backups` yang diikuti `..` | review-g4 4.5 C | M7 hardening (kasus dibuat-buat) |
| 13 | Property Setter `property_type` Int/Check bernilai di luar i64 diterima saat simpan (upstream menerima nilai apa pun), lalu meta DocType sasaran D-4 S-DOC-20 sehingga semua request yang memuat meta itu 501 (tidak diam; pulih dengan menghapus Property Setter itu). Penolakan saat simpan di `crates/karat-doc/src/custom/property_setter.rs:validate` belum ada | handoff-g4fixj "Registri (gelombang 5b)" permintaan ke ORCH; residu S-DOC-20 (VW-4, K-M5-86); butir terbuka ORCH handoff-wave4 14.14 butir 5 | M6 (putusan ORCH; bentuk DEV fail-safe atau residu data hasil migrasi pola K-M5-82 g) |
| 14 | `savedocs` jalur DDL (DocType, kustomisasi yang meng-commit implisit lewat DDL) menjalankan `send_updated_docs` -> `get_docinfo` (D-4 S-DESK-09/S-DOC-10) sesudah commit DDL; `crates/karat-desk/src/form/save.rs:commits_mid_save` sengaja hanya User (K-M5-84) | handoff-g4fixu "Permintaan ke tahap lain (gelombang 5b)"; handoff-wave4 14.14 butir 5 | M6 (putusan ORCH apakah masuk aturan ADR 0003 "D-4 sebelum commit tengah"; perluasan satu baris dengan uji pola `g4fixu_*`) |
| 15 | Tahap depan `scripts/ci.sh` (`oracle`, `rust`, `audit`, `difftest`) tanpa batas waktu keras; batas K-M5-82 c hanya untuk tahap latar | handoff-g4fixh "Isu terbuka gelombang 5b" | M6 (lajur CI; tahap depan macet kini terlihat sebagai run > 55 menit) |
| 16 | Heuristik "tanpa-cache" pembersih cache oracle bila Redis oracle restart di tengah run (W6b): tanpa bukti di run nyata | review-g4 6.5 (catatan S26b, K-M5-89 b) | M6 (uji OE dengan restart Redis cache) |
| 17 | Paritas antrean View Log baca-saja (`deferred_insert` di mode `read_only`, S-DOC-10) hanya dari kode, karena gunicorn OE meng-cache site config (P7); tanpa skenario (C-M5-1) | review-g4 6.5 (K-M5-89 b) | M6 bersama C-M5-1 (langkah persiapan `site_config` per sisi) |
| 18 | Subset regresi `--repeat` yang memuat skenario `milestone: M6`: segmen dbdiff penuh putaran terakhir ikut melihat residu skenario M6 putaran sebelumnya (`suite.rs:drive`); tidak mengenai `ci.sh full` | handoff-wave4 14.14 butir 3 (W4a) | M6 (runner: reset sesudah skenario di atas gerbang pada `--repeat`); catatan operasional di `docs/difftest.md` |
