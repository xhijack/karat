# Review pembuka M5 (review G0, M5-D20): daftar periksa, temuan mentah, verifikasi

Review pembuka satu putaran per lensa atas kode HEAD M4. Isi `crates/` sama dengan `ede91dd`: commit sesudahnya hanya
menyentuh `docs/`, `CHANGELOG.md`, `CLAUDE.md`, `scripts/check-m4-docs.sh`, dan alat commit (dicek ORCH 14 Des 2026
dengan `git diff --stat ede91dd..HEAD -- crates/ scripts/ e2e/ scenarios/`). Review ini dijalankan pra-gelombang,
paralel dengan sisa bootstrap ORCH ([plan.md](plan.md) bagian 3.2 "Pra-gelombang" dan bagian 7; M5-D20). Ada dua
lensa:

- **A**: carry-over keamanan dan kelas nama bukan str;
- **B**: sapuan Desk E-15 dan daftar tombol M5.

Kepala dokumen ini (bagian 1) ditulis Bootstrap ORCH. Bagian 2 "Temuan mentah" diisi kedua reviewer. Bagian 3
"Verifikasi" diisi S1, yang memverifikasi setiap temuan secara skeptis, memberi putusan CONFIRMED, PLAUSIBLE, atau
ditolak, memilah dengan aturan K32 (jalur M5 atau keamanan → M5; masukan eksotis yang sudah fail-closed → M7),
menulis tahap pemilik, memperbaiki temuan kecil di path miliknya, lalu meng-commit bagian 2 dan 3
([owners.tsv](owners.tsv): baris S1 `docs/m5/review-g0.md`, hunk).

Aturan reviewer (M5-D20, M5-D5, M5-D6, M5-D21, plan bagian 9):

- Batas waktu ≤ 90 menit per lensa. Hasilnya daftar butir berstatus checked atau unchecked; butir unchecked dibawa
  sekali ke G1, lalu ke laporan.
- Port dan DB. Lensa A memakai port `19601` (proses kedua `19651`) dan DB `karat_m5r01`; lensa B port `19602`
  (proses kedua `19652`) dan DB `karat_m5r02`. Karat pribadi disiapkan dengan
  `KARAT_DB=<db> KARAT_SITES_DIR=var/sites-<db> scripts/karat-env.sh` (tanpa `FORCE=1`) dan
  `KARAT_DB_MAX_CONNECTIONS=4`. Binary disalin ke scratch reviewer. Redis hanya `127.0.0.1:6320` dengan prefix DB
  reviewer.
- Baca saja: tanpa commit, tanpa OE, dan tanpa tulis ke oracle hidup, termasuk dokumen `e2e-`/`research-m5-`. Akses
  oracle hidup memegang `oracle_lock_shared`. Tombol yang menulis (Execute, Skip Next Execution, Enable Scheduler,
  Toggle Theme, simpan User/Role, Customize Form Update, Change Password, dan sejenisnya) tidak diklik di oracle. Method
  tombol seperti itu dibaca dari source `reference/frappe`, lalu statusnya diperiksa hanya di Karat pribadi. Counter
  dan seed oracle (`karat-difftest counters --compare`) dicek sama sebelum dan sesudah review.
- Repo publik (K-M5-2): temuan tidak boleh memuat rahasia nyata, data pribadi, alamat email selain user fixture
  `@example.com`, atau IP publik host. Isi transkrip tidak disalin.
- Setiap butir dan temuan menyebut `path:fungsi` upstream (`reference/frappe` v16.63.1) dan path Karat.
- Pembersihan sesudah review: proses Karat, `DROP DATABASE`, `DROP USER` (`@'%'` dan `@'10.0.2.1'`), direktori
  `var/sites-<db>`, `flush_karat_redis <db>`, logout sesi oracle, dan salinan binary di scratch. Pembersihan yang
  ditolak izin dicatat di bagian 2.

## 1. Daftar periksa

Diturunkan dari plan bagian 7 (carry-over M4), bagian 1 U5 (K1–K11), bagian 3.2 "Pra-gelombang",
[docs/m4/report.md](../m4/report.md) bagian 7 dan 10, serta [docs/m4/review-g4.md](../m4/review-g4.md) bagian 6. Kolom
"Asal" menunjuk sumber butir. Status dan catatan per butir ditulis reviewer di bagian 2.

### Lensa A: carry-over keamanan dan kelas nama bukan str

| Butir | Isi | Asal |
| --- | --- | --- |
| A1 | **Inventaris jalur nama bukan str** (bool, int, float, list, dict, null sebagai nama dokumen): `frappe.client.delete`, `delete_items` (langsung dan job `delete_bulk`), elemen list `delete_doc_json`, `frappe.client.get`/`get_value`/`set_value`, `getdoc`, `savedocs`/`run_doc_method` (`docname`), `remove_encrypted_password`, `assign_to.remove`/`remove_multiple`/`set_status`, `/api/resource/<dt>/<name>` dan `/api/v2/document`. Untuk setiap jalur catat dua hal. Pertama, bentuk ikatan Karat HEAD (teks atau angka; `karat-doc/src/delete.rs:delete_name` sejak `ede91dd` mengikat `bool` sebagai angka seperti pymysql). Kedua, perilaku oracle dari source (`frappe/model/delete_doc.py:delete_from_table`, `frappe/client.py`) dan dari query baca `SELECT name FROM ... WHERE name = 0` di DB oracle. Hasilnya menjadi daftar pemanggil `name_comparable` S1 | plan 7 "bool/int sebagai nama", U5 K1, report M4 7.2/7.3, DEV-46 |
| A2 | **Filter `name` bukan str** di `reportview.get`/`get_count`/`get_list`, `frappe.client.get_list`, `search_link`, `get_group_by_count`: apakah perbandingan longgar MariaDB (`name = 1`, `name IN (true)`) bisa mengembalikan dokumen yang ditolak User Permission atau `if_owner` (`user_perm`, `user_perm2`), dibandingkan oracle (baca saja) | plan 7 "bool/int sebagai nama" |
| A3 | **`__Auth` dan password dengan nama bukan str**: `save_passwords_doc`, `remove_encrypted_password`, dan `delete_all_passwords_for`. Apakah `DELETE FROM __Auth WHERE name = <angka>` bisa menyentuh baris dokumen lain di Karat HEAD; bandingkan dengan `frappe/utils/password.py` | U5 K1 (varian `__Auth`), plan S1 DEV-46 |
| A4 | **DocType autoincrement**: int tetap sah sebagai nama (KT AutoInc). Catat jalur yang menerima string angka maupun int, supaya fail-safe DEV-46 tidak memutus perilaku sah | plan S1 (`name_comparable`) |
| A5 | **K11 `get_open_count`** (`frappe/desk/notifications.py:241-438`): verifikasi ulang di oracle (baca saja, token `user_limited` atas User miliknya) bahwa hitungan tautan dihitung `frappe.get_all` tanpa cek izin (`get_doc_count`, batas 100), padahal `reportview.get_count` Activity Log ditolak. Catat bentuk respons (`count`, `open_count`, `timeline_data`, `"?"` saat timeout) dan status Karat HEAD (501 `Karat M1:` atau D-4) sebagai masukan S7 | U5 K11, plan S7 |
| A6 | **Kandidat U5 lain di kode HEAD**: status Karat dan oracle (baca saja) untuk K5 `get_perm_info`/`get_all_roles`, K9 `get_fields_label`/`get_link_filters_from_doc_without_customisations`/`get_scheduler_status`, dan K2 `get_tagged_docs`/`get_documents_for_tag`. Catat juga apakah ada jalur M4 yang sudah membocorkan data yang sama | U5 K2, K5, K9 |
| A7 | **DEV-25, DEV-42, DEV-45 tetap fail-safe di HEAD**, termasuk jalur review G4 D-1 (`frappe.client.get_value` v1/v2, `/api/v2/document`, `reportview.get_list`) lewat satu titik `karat-db/src/query/exec.rs:mask`. Tidak boleh ada jalur baru yang melewati titik itu | report M4 bagian 10 |
| A8 | **Risiko realtime U6 yang diterima** (`list_update` membocorkan nama dokumen ke subscriber yang hanya punya read level DocType; socket tetap di room lama sesudah logout): pastikan cakupannya tidak meluas di HEAD. Petakan room yang akan dipakai jalur M5 (`docinfo_update` untuk Comment/ToDo/DocShare, Notification Log, `update_user_permissions`) sebagai masukan S14/S18/S19 | report M4 bagian 10, plan 5.3 |
| A9 | **Race cache Redis antar-tes** (S18b `2942af9`, `crates/karat-desk/tests/boot_db.rs`): inventaris uji DB di HEAD yang menyentuh kunci `roles`, `bootinfo`, `user_permissions`, `defaults`, atau L1 meta dalam biner uji paralel, tetapi tanpa prefix site per tes (pola `karat-realtime/tests/two_process.rs`) atau tanpa eksekusi serial. Daftarnya menjadi aturan tahap M5 | plan 7 "Race cache Redis antar-tes" |
| A10 | **Invalidasi cache lintas proses untuk acceptance 2**: kunci Redis apa saja yang dihapus `clear_user_cache`/`clear_cache` Karat HEAD sesudah perubahan Has Role, User Permission, atau Custom DocPerm lewat jalur M4. Adakah kunci per user atau L1 yang tertinggal (baca saja di Karat pribadi, dua proses)? Masukan untuk M5-D11 S7 | plan S7 "Cache dan invalidasi", U8 d |
| A11 | **B1/B2 pemindai PDF** (unchecked G4, tujuan M7): konfirmasi perbaikan G4-fix `feddd39` masih memenuhi kriteria (linear terhadap ukuran berkas, fail-closed) dan tidak ada fitur M5 yang menyentuh jalur PDF. Lampiran seed F8 bukan PDF, dan backup/restore `--with-files` tidak memindai isi | plan 7, review-g4 bagian 6 |
| A12 | **B4 413 chunked dan B8 PIL `strip_exif_data`** (tujuan M7): konfirmasi kriteria butir. Foto `user_image` My Settings (S18) melewati jalur unggah yang sama; pastikan M5 tidak memperluas permukaan | plan 7, review-g4 bagian 6 |
| A13 | **Butir unchecked G4 lain**: pemindai PDF linear, kunci L1 `karat-db/src/singles.rs` per nama yang diminta, dan C5 soup footer. Bila ada kebocoran, catat sebagai temuan M5; bila tidak, M7 | handoff-wave4 8.5, plan 7 |
| A14 | **Jalur keamanan yang berubah sesudah `ede91dd`**: konfirmasi `git diff ede91dd..<HEAD saat review> -- crates/` kosong. Bila tidak kosong, setiap perubahan di jalur izin, sesi, berkas, atau query ditinjau | plan 7 (daftar periksa) |
| A15 | **Kebersihan oracle hidup selama review**: `tabSessions` user seed dan counter (`tabSeries` `'' 12`, `KT- 2`, `KT-SER-2026- 3`, `KTS- 7`; DNR `kt-rule-naming` dan `kt4-dnr-*` 0; Dashboard Settings 0) sama sebelum dan sesudah. Sesi yang tertinggal dari riset M5 dicatat sebagai pengamatan untuk ORCH, bukan dihapus | M5-D21 |

### Lensa B: sapuan Desk E-15 dan daftar tombol M5

Tujuan lensa B adalah peta kerja: setiap tombol atau menu Desk yang memanggil method M5, untuk Administrator dan user
biasa (`user_limited`, `user_perm`; `user_sysmgr` baru ada sesudah fixture v5 G1). Untuk setiap tombol dicatat:

- layar, tombol atau menu, dan method;
- status oracle (200, 403, atau 417);
- status Karat HEAD: di-port, 501 `Karat M1:` (sebutkan ID stub), D-4 berjangkar, atau disembunyikan;
- tahap pemilik M5 menurut plan bagian 3.2, atau milestone M6/M7 dengan jangkar `SPEC.md`;
- apakah tombol masuk `desk-sweep-m5.spec.ts` (S24).

Sumber tombol adalah berkas JS upstream yang disebut per butir. Jumlah 501 dan baris `Karat M1:` dihitung terpisah
untuk Administrator dan user biasa. Syarat E-15 pada sapuan penuh ("nol 501, nol `Karat M1:`, nol 5xx khusus Karat")
dicatat sebagai keadaan awal, bukan sebagai gerbang.

| Butir | Isi | Asal |
| --- | --- | --- |
| B1 | **Form User, Administrator** (`frappe/core/doctype/user/user.js`). Muatan form: `getdoc` User, `get_timezones`, `get_module_profile`, RoleEditor/ModuleEditor, `frappe.apps.get_apps`, dan dashboard links (`get_open_count`). Tombol: Set User Permissions, View Permitted Documents, View Doctype Permissions (query-report M6), Change Password, Reset Password (email M6), Reset OTP Secret (`frappe.twofactor.reset_otp_secret`, M7), Impersonate, Generate Keys (`generate_keys`), Create User Email (`has_email_account`), dan Sign Out per baris sesi (`clear_session`) | plan 7 A7, gaps G7, users.md J |
| B2 | **Form User milik sendiri dan My Settings, user biasa** (`user_limited` dan `user_perm` dari menu avatar): `getdoc` User sendiri, child virtual `active_sessions` (S-DOC-16, K-G2-8), unggah `user_image`, dialog Change Password, helper JS `has_access_to_edit_user` (`user.js:480-492`, menentukan RoleEditor), Generate Keys. Bandingkan dengan form User orang lain (403 vs 501, `read/user/getdoc_user_forbidden`) | plan 7 K-G2-8, plan S7/S17/S18 |
| B3 | **Role** (`frappe/core/doctype/role/role.js`): list Role, form Role, Quick Entry Role baru, tombol Role Permissions Manager (rute `permission-manager`), Replicate Role (`replicate_role`, System Manager), serta list Role Profile dan Module Profile | plan 7 A7, plan S17 |
| B4 | **Role Permission Manager** (`frappe/core/page/permission_manager/permission_manager.js`): `get_roles_and_doctypes`, `get_permissions`, `add`, `update`, `remove`, `reset`, `get_users_with_role`, `get_standard_permissions` untuk Administrator; bentuk penolakan untuk user biasa | plan S15 |
| B5 | **User Permission** (`frappe/core/doctype/user_permission/user_permission_list.js`): list, form, dialog tambah/ubah massal (`get_user_permissions`, `add_user_permissions`, `clear_user_permissions`, `get_applicable_for_doctype_list`), dan rute dari tombol Set User Permissions di form User | plan S15/S18 |
| B6 | **Customize Form** (`frappe/custom/doctype/customize_form/customize_form.js`): pilih DocType (`fetch_to_customize` lewat `run_doc_method`), `get_row_size_utilization` di setiap refresh, form builder, tombol Update (`save_customization`), Reset to defaults, Trim Table (`get_orphaned_columns`), Reset Layout, Set Permissions, dan Go to List. Juga form Custom Field (`custom_field.js`: `get_fields_label`, Rename Fieldname) dan list Property Setter. Untuk Administrator; penolakan untuk `user_limited` (U5 K3) | plan 7 A7, customize.md W6/W9, plan S16 |
| B7 | **Scheduled Job Type** (`scheduled_job_type.json` `actions`): list dan form, aksi server Execute (`execute_event`) dan Skip Next Execution (`skip_next_execution`), virtual `next_execution`, indikator scheduler (`get_scheduler_status`), list Scheduled Job Log, dan list RQ Job/RQ Worker (K6: tetap S-QUERY-04 M7) | plan 7 A7, gaps G7, plan S11/S20 |
| B8 | **Error Log** (`error_log.js`, `error_log_list.js`): list dengan menu Clear Error Logs dan indikator `seen`, form dengan tombol Show Similar Errors dan Open reference document, `disable_save`, dan pembaruan `seen` saat `getdoc` | plan 7 A7, jobs.md, plan S9 |
| B9 | **Timeline dan sidebar form dokumen KT** (Administrator dan `user_limited`, hanya baca di oracle). Komentar: kotak komentar (`add_comment`), mention `@` (`get_names_for_mentions`), Like (`toggle_like`), edit comment (`frappe.desk.form.utils.update_comment`), hapus comment (`frappe.client.delete` Comment dari `form_timeline.js:delete_comment`). Sidebar: Assign (`assign_to.add`/`remove`), Share (`frappe.share.add`/`set_permission`/`get_users`), Follow (`follow_document`), Tags (`add_tag`, `remove_tag`, `get_tags`). List view: Add Tags dan filter tag (`get_tagged_docs`/`get_documents_for_tag`, U5 K2) | plan S14/S19, acceptance 4 |
| B10 | **Notifikasi dan ToDo**: panel lonceng (`get_notification_logs`, `mark_all_as_read`, `set_seen_value`, `mark_as_read`), form Notification Settings milik sendiri, list/form ToDo, dan filter sidebar "Assigned To" list view | plan S14/S19 |
| B11 | **Page `backups`** (`frappe/desk/page/backups/backups.js`): daftar backup, unduh `/backups/<berkas>` (U5 K7), Download Files Backup, dan Get Backup Encryption Key (`get_backup_encryption_key`, menulis `site_config.json`: jangan dipanggil di oracle). Untuk Administrator; penolakan untuk user biasa | plan 7 A7, plan S22 |
| B12 | **Halaman www yang ditautkan Desk**: `/me` → `/update-password` (S18, M5), `/update-password?key=...`, dan `/third_party_apps` (`frappe/www/me.html`, `update-password.html`, `third_party_apps.html`). Website User dan user Desk; status Karat (S-WWW-12) vs oracle | plan 7 A7, review-g4 A4 |
| B13 | **Menu avatar dan awesomebar**: My Settings, Session Defaults (M4), Toggle Theme (`switch_theme` menulis `desk_theme`: hanya Karat), Toggle Full Width, dan Log out. Awesomebar: global search (`frappe.utils.global_search.search`, `web_search`) dan "Search for ..." (S9) | plan S9/S18 |
| B14 | **Field Password dan dialog password**: `test_password_strength` saat mengetik di field Password (KT Types) dan di dialog Change Password/Set New Password (S6). Bandingkan indikator dan konsol oracle vs Karat tanpa menyimpan | plan S6 |
| B15 | **Ringkasan peta kerja**: tabel per tombol (layar, tombol, method, peran, oracle, Karat HEAD, ID stub/DEV, tahap M5 atau milestone M6/M7, masuk spec sapuan) dan jumlah 501/`Karat M1:`/5xx khusus Karat per peran. Tombol M5 yang tidak punya pemilik di plan bagian 3.2 ditandai sebagai celah untuk ORCH | plan 7 A7, gaps G7, acceptance.md (`desk-sweep-m5.spec.ts`) |

## 2. Temuan mentah

Diisi reviewer lensa A dan B. Setiap reviewer hanya menyunting subbagiannya, per hunk, dan tidak menulis ulang
berkas. Formatnya: status per butir (checked/unchecked dengan alasan), lalu temuan `A-n`/`B-n` (butir, severity usulan
blocker/major/minor, jalur upstream dan Karat, bukti yang bisa diulang, usulan milestone K32 dan tahap pemilik).
Lensa B juga menulis tabel peta kerja B15. Bagian ini di-commit S1.

### Lensa A

Reviewer lensa A (pra-gelombang, Karat pribadi `karat_m5r01` :19601, baca saja terhadap oracle hidup, ±112 panggilan
alat; dicatat S1 dari laporan reviewer, path scratch reviewer disingkat `m5-review-g0/A/`). HEAD saat review `ea88a55`,
isi `crates/` = `ede91dd`.

Status butir:

| Butir | Status | Catatan reviewer (ringkas, bukti di scratch reviewer) |
| --- | --- | --- |
| A1 | checked | Inventaris jalur nama bukan str di HEAD (diuji di :19601, dibaca dari source upstream). (1) `frappe.client.delete` (`client.py:297`, `name: str \| int`): Param STR_INT mengubah bool jadi int seperti pydantic; cabang non-child `client_write.rs:544` -> `delete.rs:76 delete_doc` mengikat Int; cabang child `child_row_parent` memakai `name_value` (`client_write.rs:438`), juga Int. Bukti: Admin `{name:true}` menghapus 3 baris `1-review-a`, `1-review-b`, `1review-c`, Deleted Document hanya untuk `1-review-a`. Nama 0/false ditolak lebih awal karena falsy (PermissionError tingkat DocType). (2) `delete_items` langsung dan lewat job `delete_bulk`: `delete_doc_json` -> `delete_name` (`delete.rs:562`; bool -> Int 0/1, elemen list/dict per item); `[0]`/`[false]` lolos dan menghapus massal (R0A-1). (3) `frappe.client.get`: `true` diikat 1, memuat `1-review-a`; izin atas dokumen termuat, tidak bocor. (4) `get_value` filters int/bool: FrappeTypeError di kedua sisi. (5) `set_value`: memuat dokumen pertama yang cocok (urutan PK); `db_update` mengikat `cstr(nama asli)` (`db.rs:858-883`), tanpa update massal. (6) `getdoc`: int diikat angka, bool jadi int (`read/getdoc_name_types`). (7) `savedocs`: nama 0/false dianggap dokumen baru; int truthy memuat dokumen pertama yang cocok (`load.rs:95`), `db_update` mengikat teks; `save_passwords_doc` mengikat Int mentah (`validate.rs:680-690`, lihat A3). (8) `run_doc_method` dn bool: 501; dn int: dokumen pertama yang cocok, izin atas dokumen itu. (9) `remove_encrypted_password` tidak di-whitelist; satu-satunya pemanggil `document.py:3488 _save_passwords`. (10) `assign_to.remove`/`remove_multiple`: 501 (S14); `set_status` tidak di-whitelist (paritas); risiko di R0A-4. (11) `/api/resource` dan `/api/v2/document` nama dari path selalu str. Oracle: pydantic `str \| int` (`typing_validations.py:171`) mengubah True jadi 1, pymysql mengirim angka; `SELECT count(*) FROM tabKT Owned WHERE name = 0` -> 10/10; `__Auth WHERE name=0` -> 16/16. Pemanggil `name_comparable` untuk S1: `delete_doc` (termasuk elemen `delete_doc_json`), exists/lock/`delete_from_table`/child `parent=?`/`__Auth`, `load::get_doc_by`, `save_passwords_doc`, getdoc/get/set_value/run_doc_method, serta `get_open_count` (R0A-3) dan `assign_to` (R0A-4) saat di-port |
| A2 | checked | Probe baca `user_perm` (KT Simple) dan `user_limited` (KT Owned, if_owner + DocShare) di reportview.get/get_count, client.get_list/get_value/get, reportview.get `in` [true,0,1], get_group_by_count, search_link dengan nilai 0, 1, true, false, "0", 0.0: Karat = oracle sesudah normalisasi exc/exc_id (diff kosong). Kondisi izin tetap di WHERE yang sama; tidak ada kebocoran |
| A3 | checked | Jalur hapus: `__Auth` dokumen lain ikut terhapus (`delete.rs:428-434` mengikat Int, setara `password.py:180`); Admin `delete_items KT Types '[0]'` -> KT Types 61 -> 0, `__Auth` KT Types 6 -> 0, KT Types Tag 90 -> 0, Deleted Document hanya `ktt-001`. Jalur simpan: `save_passwords_doc` juga mengikat Int mentah (setara `password.py:79-80`); nama 0 tidak sampai ke sana, int truthy hanya bila ada dokumen bernama numerik cocok dan `modified` cocok (fixture: tidak ada). Usul: DEV-46 mengikat teks untuk DELETE `__Auth` di kedua jalur |
| A4 | checked | KT AutoInc (bigint): getdoc/client.get/get_list dengan 1, "1", true, "1abc", 1.0 sebagai user_limited dan `/api/resource/KT AutoInc/1`: oracle = Karat (semua memuat 1; "1abc" lewat cast bigint). Tepat satu baris, tanpa risiko massal. `name_comparable` harus meneruskan int/str angka/bool/float bulat untuk autoincrement |
| A5 | checked | Oracle (token user_limited) `get_open_count doctype=User name=<dirinya>`: `external_links_found` dengan Activity Log `count` 45, `open_count` 0, sementara `reportview.get_count`/`client.get_count` Activity Log PermissionError; atas User Administrator: PermissionError. Karat HEAD 501. Masukan S7 di R0A-3 |
| A6 | checked | Karat HEAD 501 untuk ketujuh method. Oracle: K5 `get_all_roles`/`get_perm_info` terbuka; K9 `get_fields_label`, `get_link_filters_from_doc_without_customisations` -> `{}`, `get_scheduler_status` -> inactive; K2 `get_tagged_docs` (user_perm, `kt4-tag-a`) -> `kt4-simple-tag-2` di luar User Permission-nya (kebutuhan DEV-50 S19 terkonfirmasi). Jalur M4 `getdoctype Error Log` untuk user_limited sudah membuka label field dan DocPerm (paritas), jadi K5/K9 per DocType sudah terbuka; K5 memperluas ke matriks per role |
| A7 | checked | Satu titik `exec.rs:392 mask`; child query `child_query.rs:129`. Regresi di :19601: get_value v1/v2 alias, reportview.get, search_link memasker. DEV-25 dan DEV-42 masih ada. Celah di luar DEV-45: filter atas field ber-mask (R0A-2) |
| A8 | checked | `publish.rs:106-150` setara `realtime/__init__.py:55-75`; izin hanya saat subscribe (`handlers.rs:5-6, 258`). Peta room M5: `docinfo_update` Comment/Communication ke `doc:<dt>/<name>` (S14/S19), Notification Log ke `user:`, `update_user_permissions` ke `user:` (S15/S18). Assign/Share/Follow tidak mem-publish docinfo_update. Perluasan U6: R0A-5 |
| A9 | checked | Uji DB yang menyentuh kunci cache bersama: `karat-db/tests/cache_redis.rs` prefix acak (pola acuan); `boot_db.rs` serial; `karat-meta/tests/cache_redis.rs`, `karat-http/tests/after_commit.rs` serial; `perm_write_db.rs` flush prefix site; pembaca saja: `perm_db.rs`, `core_controllers.rs`, `naming_db.rs`, `query_db.rs`; `meta_db.rs:kustomisasi_dalam_transaksi` mengisi L1 dari transaksi belum commit (L1 per instance Site). Usulan aturan M5: uji yang MENULIS Has Role/User Permission/Custom DocPerm/DefaultValue atau menghapus kunci roles/bootinfo/user_permissions/defaults/masked_fields wajib prefix acak per uji atau serial, dan tidak mengisi Redis dari transaksi belum commit |
| A10 | checked | `clear_user_cache` Karat (`session.rs:228-264`) setara `cache_manager.py:59-75` kecuali `clear_notifications(user)` (Karat belum menyimpan hitungan notifikasi; S14/S19 wajib menambah bila di-cache). Jalur M4 tidak mengubah Has Role/User Permission/Custom DocPerm/DocShare (insert -> 501). Masukan M5-D11 S7: invalidasi user_permissions, roles/bootinfo, masked_fields/meta belum punya jalur. Uji dua proses tidak dijalankan |
| A11 | checked | Kode pemindai PDF tidak berubah sejak `ede91dd`; linearitas tidak diukur ulang (bersandar pada uji G4-fix). Tidak ada tahap M5 yang menyentuh PDF. Tetap M7 |
| A12 | checked | B4 (413 chunked) dan B8 (PIL `strip_exif_data`) tetap M7; unggah `user_image` My Settings memakai jalur yang sama; `/backups` hanya unduhan |
| A13 | checked | Kunci L1 singles (`singles.rs:48, 65, 88, 92`): varian huruf bisa basi sampai epoch naik, keputusan izin memakai nama kanonik; tidak bocor (M7). Soup footer: paritas bs4. Tidak ada temuan M5 |
| A14 | checked | `git diff --stat ede91dd..HEAD -- crates/ scripts/ e2e/ scenarios/`: hanya tiga skrip (`check-m4-docs.sh`, `commit-own*.sh`); `crates/` kosong |
| A15 | checked | `karat-difftest counters --compare`: 51 entri sama; tabSessions sebelum = sesudah (Administrator 5, user_limited 3, sisa riset M5, dicatat untuk ORCH, tidak dihapus); review tanpa login oracle |

Temuan:

- **R0A-1** (A1, A3; usulan blocker, security). K1 terkonfirmasi di HEAD: nama int/bool/0 di delete menghapus massal
  lintas pemilik tanpa cek izin, termasuk `__Auth` dan baris child. Path: `karat-doc/src/delete.rs`,
  `karat-desk/src/client_write.rs`, `karat-desk/src/delete_items.rs`, `karat-doc/src/validate.rs`. Upstream:
  `model/delete_doc.py:delete_doc`, `delete_from_table`, `utils/password.py:180 delete_all_passwords_for`,
  `client.py:297 delete(name: str | int)`, `utils/typing_validations.py:171`, `document.py:3488` ->
  `password.py:79 remove_encrypted_password`. Bukti (:19601): (a) user_limited `frappe.client.delete {doctype: KT
  Owned, name: 1}` -> `{}`, menghapus `1-a-own` (miliknya, pertama menurut PK), `1-admin-secret` (Administrator),
  `1perm-x` (user_perm); Deleted Document hanya `1-a-own`; bila dokumen pertama bukan miliknya: PermissionError
  (`load.rs:95` tanpa ORDER BY). (b) user_limited `delete_items KT Owned '[0]'` lalu `'[false]'` -> 11/11 KT Owned
  terhapus. (c) Administrator `delete_items KT Types '[0]'` -> KT Types, `__Auth` KT Types, KT Types Tag kosong. (d)
  Administrator `client.delete KT Simple {name: true}` -> tiga baris `1...` terhapus. Oracle (baca saja): `tabKT Owned
  WHERE name = 0` -> 10/10; `__Auth WHERE name = 0` -> 16/16. Usulan: DEV-46 `name_comparable` di `delete::delete_doc`
  dan elemen `delete_doc_json`; teks untuk `__Auth`; uji DB dan skenario reset `deviation: DEV-46`.
  `needs_write_verification: true`.
- **R0A-2** (A7; usulan major, security). Nilai field ber-mask bisa dipulihkan lewat filter LIKE (DEV-45 hanya menutup
  kolom select). Path: `karat-db/src/query/exec.rs`, `engine.rs`, `docs/deviations.md`. Upstream:
  `model/utils/mask.py:mask_dict_results`, `query_builder/utils.py:mask_fields` (hanya hasil); filter tidak diperiksa
  di `database/query.py:Engine.apply_filters` dan `model/db_query.py`. Bukti (user_limited, baca saja):
  `reportview.get_count` KT Types `masked_note like '0812%'` -> 15/15, `'0813%'` -> 0/0; `client.get_value
  {fieldname: name, filters: {masked_note: [like, '0812-3456-78%']}}` -> `ktt-004` di kedua sisi; pencarian prefiks
  per karakter memulihkan nilai utuh. Usulan: keputusan ORCH, (a) perluas DEV-45 fail-safe (filter/order_by/group_by
  atas field ber-mask untuk user tanpa hak mask ditolak atau diperlakukan seperti field permlevel tak terbaca, satu
  titik di engine) atau (b) tiru lalu masuk draf GHSA. `needs_write_verification: false`.
- **R0A-3** (A5; usulan minor, security). `get_open_count` menerima name int: izin dicek atas dokumen pertama yang
  cocok, hitungan memakai int mentah lintas induk (K11 digabung K1). Upstream: `desk/notifications.py:243
  get_open_count(name: str | int)`, `:264 get_lazy_doc(check_permission=True)`, `:383 filters[fieldname] = name` ->
  `get_doc_count` (`frappe.get_all` tanpa cek izin, limit 100). Karat HEAD 501, belum terdampak. Repro (OE): KT Simple
  `1-a` (terbaca) dan `1-b` (tidak) beserta dokumen tertaut, lalu `get_open_count doctype=KT Simple name=1`. Usulan:
  S7 memasang `name_comparable` sebelum `get_lazy_doc`. `needs_write_verification: true`.
- **R0A-4** (A1; usulan minor, security). `assign_to.remove`/`remove_multiple` dengan nama int: ToDo dokumen lain
  dibatalkan dengan `ignore_permissions` dan `allocated_to` bocor. Upstream: `desk/form/assign_to.py:199
  remove(name: str | int)`, `:208 remove_multiple(names: str)`, `:229-262 set_status` (`get_doc(...).check_permission()`
  atas dokumen pertama yang cocok, `get_value('ToDo', {reference_name: name})` int mentah, `todo.save(
  ignore_permissions=True)`, `set_value(doctype, name, 'assigned_to', None)`, `return get()` tanpa izin). Karat HEAD
  501. Repro (OE): user dengan read atas KT Simple `1-a`, ToDo terbuka milik `1-b`. Usulan: S14 `name_comparable` di
  `remove` dan setiap elemen `remove_multiple`, skenario negatif int/bool/0. `needs_write_verification: true`.
- **R0A-5** (A8; usulan minor, security). Risiko U6 meluas di M5: `docinfo_update` membawa isi Comment ke room doc yang
  keanggotaannya tidak dicek ulang. Path: `karat-realtime/src/{publish.rs,handlers.rs}`. Upstream:
  `core/doctype/comment/comment.py:107-113` (`publish_realtime('docinfo_update', {doc: self.as_dict(), ...})`),
  `realtime/__init__.py:62, 171 get_doc_room`, `handlers.js has_permission` hanya saat subscribe. Penerimaan U6 di
  Gate 2 hanya menyebut `list_update` (nama) dan socket sesudah logout; di M5 isi komentar (Comment, Like, Attachment,
  Communication) terkirim ke socket yang dulu subscribe, termasuk sesudah DocShare dicabut, User Permission berubah,
  atau logout. Usulan: ORCH memutuskan sebelum S14: perluas penerimaan U6 eksplisit atau fail-safe (DEV-38 cadangan,
  cek ulang `has_permission` per penerima). `needs_write_verification: false`.

Catatan reviewer: `frappe.client.delete` 0/false ditolak karena falsy, tetapi `delete_items` `[0]`/`[false]` menghapus
semua nama berawalan huruf, jadi DEV-46 wajib menutup elemen `delete_doc_json`; dokumen yang dicek izinnya adalah
dokumen pertama menurut urutan PK (`load.rs:95` tanpa ORDER BY); K2 terkonfirmasi di oracle; `getdoctype` M4 sudah
membuka label field dan DocPerm per DocType (paritas). Oracle hanya baca di bawah `oracle_lock_shared`, hanya API key
(tanpa login); counter oracle sebelum = sesudah (51 entri); tabSessions sisa riset (Administrator 5, user_limited 3).

### Lensa B

Reviewer lensa B (pra-gelombang, Karat pribadi `karat_m5r02` :19602, baca saja terhadap oracle hidup, ±115 panggilan
alat; dicatat S1 dari laporan reviewer, path scratch reviewer disingkat `m5-review-g0/B/`). HEAD saat mulai `ea88a55`,
saat selesai `3716bca`; `git diff ede91dd..HEAD -- crates` kosong. Peta lengkap 342 baris ada di scratch reviewer
(`b15-map.tsv`; tidak di-commit).

Status butir:

| Butir | Status | Catatan reviewer (ringkas) |
| --- | --- | --- |
| B1 | checked | Form User (Administrator): getdoc User Karat 501 `child table virtual User.active_sessions` (`load.rs:115-120`; S7+S17), oracle 200. `get_timezones`, `get_module_profile`, `frappe.apps.get_apps`, `get_all_roles`, `get_perm_info`, `has_email_account`: 501 S-HTTP-02 (S15); oracle 200 (`get_module_profile` 404 untuk profil fiktif). `get_open_count` 501 (S7). Generate Keys, Reset Password, Impersonate, `clear_session`, `change_password`, `bulk_add_roles`: 501 (S17/S18; tidak diklik di oracle). Reset OTP Secret tersembunyi selama 2FA mati (M7). View Permitted Documents/Doctype Permissions -> `query_report.get_script` 501 (M6). Role Profile -> `populate_role_profile_roles` (S17) |
| B2 | checked | My Settings v16.63.1 adalah dialog (`sidebar.js:55-66, 397-401`, `ui/user_settings_dialog.js`). `get_timezones` 501 (S15); simpan lewat `client.set_value User` Karat 501 `active_sessions` (S17+S7); `switch_theme`, `set_session_default_values` 501 (S18); `change_password` 501 (S18). getdoc User sendiri oracle 200/Karat 501 (S7); User lain oracle 403/Karat 501 (sudah tercatat: `read/user/getdoc_user_forbidden` S7). Generate Keys permlevel 1 + `only_for` (tidak tampil untuk user biasa). `has_access_to_edit_user` di `user.js:470-481` |
| B3 | checked | List Role 200 di kedua sisi; getdoc Role Admin Karat 501 (S17), L/P 403 di kedua sisi. Tab Permissions -> `permission_manager.*` 501 (S15). Tab Users/Role Profiles -> `reportview.get_list` Has Role 200 di kedua sisi. Tambah/hapus user -> `client.save User` 501 (S17). Replicate Role 501 (S17). Role Profile/Module Profile Admin 200, L/P 403 |
| B4 | checked | `getpage permission-manager` Admin 200, L/P 403 di kedua sisi; delapan method Permission Manager Karat 501 untuk semua peran (S15); oracle Admin 200, L/P 403. Untuk user biasa Karat 501 di tempat oracle 403 (D-4 S-HTTP-02 sebelum cek izin) |
| B5 | checked | List User Permission Admin 200, L/P 403; getdoc Karat 501 (S18); `get_applicable_for_doctype_list` 501 untuk semua peran (S15), oracle 200; `add_user_permissions`, `clear_user_permissions` 501 (S18); `check_applicable_doc_perm`, `linked_with.get_linked_doctypes` 501 (S15). Nama method v16.63.1 dicatat (lihat R0B-4) |
| B6 | checked | getdoc Customize Form dan `fetch_to_customize` Karat 501 (S16), oracle 200; L/P 403 di kedua sisi (paritas K3). `get_row_size_utilization`, `get_orphaned_columns`, `get_link_filters_from_doc_without_customisations`, `get_fields_label` 501 (S16); oracle untuk L: dua yang terakhir 200 (K9). Update/Reset 501 (S16). Export Customizations tersembunyi (developer_mode=0) |
| B7 | checked | List SJT 200; getdoc SJT Karat 501 (S11), oracle 200; `execute_event`, `skip_next_execution` 501 (S11/S20). `get_scheduler_status`/Enable Scheduler ada di list RQ Job (`rq_job_list.js:29-42`), 501 (S11). List RQ Job Karat 501 (M7) juga untuk L/P padahal oracle 403 (R0B-5) |
| B8 | checked | List Error Log Admin 200, L/P 403; Clear Error Logs, `get_fingerprint_stats` 501 (S9); getdoc Error Log jalur D-4 onload sesudah cek izin (`form/load.rs:141-148`); `seen` tidak diuji (tabel kosong) |
| B9 | checked | getdoc/get_docinfo KT Simple 200 di kedua sisi; `add_comment`, `toggle_like`, `update_comment`, `assign_to.*`, `share.*`, `follow_document`, tag: 501 (S14/S19). Metode baca `get_next`, `get_names_for_mentions`, `share.get_users`, tag: Karat 501, oracle 200. Sidebar Tags memakai `get_sidebar_stats` (200); `get_group_by_count _user_tags` 500 ValueError di kedua sisi (`listview.py:67-68`) |
| B10 | checked | `get_notification_logs` 200 di kedua sisi; `mark_all_as_read`, `mark_as_read`, `set_seen_value`, `trigger_indicator_hide` 501 (S19). Tab Events lonceng `get_events` Karat 501, oracle 200, tanpa pemilik (R0B-1); `get_notification_info` 501 tanpa pemilik (R0B-2). Notification Settings sendiri 200; ToDo dan filter Assigned To 200 |
| B11 | checked | `getpage backups` Admin 200, L/P 403; `get_backup_files` 501 (S22), oracle Admin 200, L/P 403; `schedule_files_backup`, `get_backup_encryption_key` 501 (S22); `/backups/<berkas>` Guest/L: oracle 403, Karat 501 (S-HTTP-06, S22) |
| B12 | **unchecked** | Desk user dan Guest diperiksa; Website User belum (user_website tanpa API key; login non-Administrator di oracle tidak diizinkan tugas) -> G1. `/me` Guest 403, L/A 200 di kedua sisi; `/update-password` oracle 200, Karat 501 (S-WWW-12 a, S18); `/third_party_apps` oracle Guest 403/L/A 200, Karat 501 (S-WWW-12 c, M7) -> R0B-6 |
| B13 | checked | Menu avatar v16.63.1: My Space, My Settings (dialog), Manage Dock, Reload, Logout (`sidebar.js:383-450`). Toggle Theme di My Settings dan `shift+ctrl+g` (`switch_theme` 501, S18); Full Width klien saja; Session Defaults get 200, set 501 (S18); Manage Dock/Edit Sidebar 501 untuk A dan L, oracle 200/417, K-b M6 (R0B-3). Awesomebar `global_search.search`/`web_search` 501 (S9); `awesomebar_search` 501 tetapi tidak terpicu selama `boot.has_awesomebar_search` palsu |
| B14 | **unchecked** | Hanya tingkat API: `test_password_strength` oracle 200, Karat 501 untuk semua peran (S6); dipicu keyup setiap kontrol Password (`password.js:28-35, 61-85`). Indikator dan konsol browser belum dibandingkan (tanpa Playwright) -> G1. Lihat R0B-7 |
| B15 | checked | Peta 342 baris (butir, layar, tombol, method, peran, oracle, Karat, pesan, pemilik). Karat HEAD 501: Administrator 90 baris (88 endpoint unik), user_limited 82 (80), user_perm 74 (72); semua membawa `Karat M1:`; 5xx selain 501 satu per peran (`_user_tags`, identik oracle). Jalur baca: oracle 200 -> Karat 501 sebanyak 46 (A), 28 (L), 21 (P); oracle 403 -> Karat 501 sebanyak 14 (L), 16 (P), sebagian besar D-4 S-HTTP-02 sebelum cek izin. Pemilik per tombol sesuai plan bagian 3.2; ke M6/M7: `query_report.get_script` M6, `reset_otp_secret` M7, RQ Job M7, `/third_party_apps` M7, dock/sidebar editor M6 (K-b). Celah tanpa pemilik: `get_events` (R0B-1), `get_notification_info` (R0B-2), `awesomebar_search` (tidak terpicu). Belum di spec sapuan S24: Manage Dock/Edit Sidebar (R0B-3), mengetik di field Password (R0B-7), `/third_party_apps` (R0B-6) |

Temuan:

- **R0B-1** (B10; usulan major, correctness). Panel lonceng memanggil `get_events` (tab Events) setiap kali dibuka;
  Karat 501 dan tanpa pemilik di rencana M5. Upstream: `desk/doctype/event/event.py:get_events` (342-344,
  `@frappe.whitelist`, `@http_cache max_age=300`); `notifications.js:on_open` meneruskan ke semua tab (80-83, 145-160).
  Bukti: GET `get_events?start=end=2026-12-14` oracle A/L 200, Karat A/L 501. Plan S19 mewajibkan
  `desk-timeline-two` membuka panel lonceng, tetapi daftar method lonceng tidak memuat `get_events`; dengan HEAD spec
  itu dan sapuan A7 melanggar M5-D2 dan E-15. Usulan: ORCH menetapkan pemilik sebelum gelombang 3 (S19 mem-port jalur
  baca `get_events`, atau baris D-4 berjangkar baru plus pengecualian spec); tambahkan ke `read/timeline` dan audit
  `oracle_methods` (S24).
- **R0B-2** (B10; usulan minor, correctness). `get_notification_info` (klik open count di dashboard form) Karat 501
  tanpa pemilik, padahal S7 menghidupkan `get_open_count`. Upstream: `desk/notifications.py:get_notification_info`
  (179-180); pemanggil `notifications.js:show_open_count_list` (205-218) dari `dashboard.js:392-393`. Bukti: oracle A/L
  200, Karat A/L 501. Usulan: tambahkan ke S7 atau D-4 berjangkar dan dikecualikan di sapuan; verifikasi pemicu Desk di
  OE.
- **R0B-3** (B13; usulan minor, registry-docs). Manage Dock (menu avatar) dan Edit Sidebar (header sidebar) Karat 501
  untuk semua Desk user; K-b M6 tidak tercantum di butir B13 maupun daftar sapuan S24. Upstream:
  `desk/doctype/dock/dock.py:get_user_dock_layer` (1273), `get_app_dock_layer` (1317), `save_user_dock` (1201);
  `custom_sidebar.py:get_sidebar_layer` (493); `sidebar.py:get_app_sidebar_layer` (895). Bukti: oracle 200 (A, L),
  `get_app_sidebar_layer` 417 dengan argumen uji; Karat 501. Keputusan M4: K-b editor navigasi tetap S-HTTP-02 (M6)
  (`docs/m4/report.md:474`, M4-D19). Usulan: S24 mendaftarkan keduanya di `desk-sweep-m5.spec.ts` sebagai D-4
  berjangkar K-b; ORCH memutuskan apakah jangkar generik S-HTTP-02 cukup menurut aturan 7b; teks B13 dikoreksi.
- **R0B-4** (B2, B3, B5, B7, B13; usulan minor, registry-docs). Beberapa butir daftar periksa lensa B tidak cocok
  dengan v16.63.1: (a) B2 menyebut `user.js:480-492`, padahal `has_access_to_edit_user` di 470 dan
  `get_roles_for_editing_user` 474-481; (b) Generate Keys permlevel 1 + `only_for`, tidak tampil untuk user biasa;
  (c) B5 `get_user_permissions` tidak ada (dialog list memanggil `check_applicable_doc_perm` dan
  `linked_with.get_linked_doctypes`, `user_permission_list.js:212, 230`); (d) B7 indikator scheduler ada di list RQ
  Job (`rq_job_list.js:29, 36-42`), bukan di SJT; (e) B3 form Role v16 punya tab Permissions dan tab Users/Role
  Profiles; (f) B13 item avatar v16.63.1 adalah My Space, My Settings (dialog), Manage Dock, Reload, Logout. Usulan:
  S1 mengoreksi teks butir di bagian 1 review-g0 atau mencatat koreksi di handoff; pemilik tahap memakai nama method
  v16.63.1.
- **R0B-5** (B7, B3; usulan minor, correctness). D-4 dijawab sebelum cek izin: list RQ Job dan simpan User orang lain
  memberi 501 kepada user biasa, padahal oracle 403. Path: `karat-desk/src/reportview.rs:1129-1137, 146-153`.
  Upstream: `desk/reportview.py:get` (controller `get_list` DocType virtual, 403 tanpa izin RQ Job); `client.py:save` ->
  `Document.save` `check_permission write`. Fail-closed, tanpa data bocor. Usulan: K32 M7 untuk RQ Job; simpan User
  selesai dengan controller User S17; catat sebagai pengecualian 501-vs-403 bila sapuan menyentuhnya.
- **R0B-6** (B12, B11; usulan minor, registry-docs). `/third_party_apps` (ditautkan dari `/me`) dan `/backups/<berkas>`:
  Karat 501 untuk Guest dan user, oracle 403/200. Upstream: `www/third_party_apps.py:get_context` (8-10: Guest ->
  PermissionError, lalu daftar OAuth Bearer Token); `www/me.html`. Bukti: `/third_party_apps` oracle Guest 403, L/A
  200; Karat 501; `/backups/zz.sql.gz` Guest/L oracle 403, Karat 501. Usulan: S24 mendaftarkan `/third_party_apps` di
  `desk-sweep-m5` sebagai D-4 berjangkar M7 (S-WWW-12 c); opsi murah S18: Guest 403 sebelum D-4; `/backups` milik S22
  (S-HTTP-06).
- **R0B-7** (B14; usulan minor, harness-false-pass). `test_password_strength` terpicu setiap keyup di kontrol Password
  apa pun (termasuk KT Types untuk user_limited); belum masuk daftar sapuan S24. Upstream:
  `core/doctype/user/user.py:test_password_strength` (1186, allow_guest); `password.js:28-35, 61-85`. Bukti: oracle
  A/L/P 200, Karat 501. Usulan: S6 port; S24 menambah langkah mengetik di field Password KT Types (user_limited) dan
  dialog Change Password (Administrator) ke `desk-sweep-m5.spec.ts`.

Catatan reviewer: oracle hanya baca di bawah kunci bersama (method baca, `run_doc_method fetch_to_customize`, halaman
www); login Administrator oracle selalu diakhiri logout (200); method tulis tidak dipanggil di oracle. Counter oracle
dan tabel terkait sama sebelum, di tengah, dan sesudah review. Pembersihan: proses dihentikan, DB dan user DB
`karat_m5r02` di-DROP, `flush_karat_redis` 33 kunci; **ditolak izin**: `rm -rf var/sites-karat_m5r02` (60K, di `var/`
yang di-gitignore) -> tindakan ORCH/user.

## 3. Verifikasi

Diisi S1 (14 Des 2026, 06.10-06.30 WIB). Bukti ulang baca saja terhadap oracle hidup di bawah `oracle_lock_shared`
(token `user_limited` dan Guest, tanpa login, tanpa method tulis; query DB oracle hanya `SELECT`) dan terhadap Karat
pribadi S1 (`karat_m5s01`, :19301, binary sesudah `7d23230`). Skrip ulang: scratch S1 `bin/verif-ro.sh` (baca saja)
dan `bin/verif-r0a1.sh` (tulis hanya DB pribadi); keluaran diringkas di tabel. Jalur yang butuh tulis ke oracle
diverifikasi di OE; OE (commit pertama S2/S3) belum tersedia saat S1 selesai, jadi diserahkan ke G1 atau tahap pemilik.

Penutupan S1 (14 Des 2026, 09.47-10.05 WIB, workflow `wf_af18f0f5-f41`) menjalankan verifikasi tulis itu di OE S1
(`scripts/oracle-sandbox.sh`, image `karat-oracle:v16.63.1`, snapshot v4, 127.0.0.1:19701, DB `karat_m5s01_oe` dengan
`worker`; tidak pernah oracle hidup) dan membandingkannya dengan Karat pribadi S1 (127.0.0.1:19301, `karat_m5s01`, biner
HEAD `f186790`). Skrip ulang: scratch penutupan S1 `verif-r0a34.sh oe|karat <tag>` dan `probe-b12.sh oe|karat`; DB OE
dipulihkan dengan `karat-difftest reset-db` sebelum setiap run ulang. Dokumen uji bernama `1-a-research-m5-s01-<tag>` dan
`1-b-research-m5-s01-<tag>` (bernilai 1 untuk MariaDB, urutan PK `1-a` lebih dulu). User Permission, User, dan ToDo
uji hanya dibuat di OE. Putusan R0A-1 (sisa), R0A-3, R0A-4, dan B12 di bawah diperbarui dari hasil itu; putusan lain
tetap, dengan rute dari keputusan ORCH pasca-gelombang 1 (K-M5-6..8, `decisions.md`).

| Temuan | Putusan | Bukti ulang S1 | Severity akhir | Milestone (K32) | Pemilik / tindakan |
| --- | --- | --- | --- | --- | --- |
| R0A-1 | **CONFIRMED** | DB oracle (baca): `tabKT Owned WHERE name = 0` -> 10 dari 10, `__Auth WHERE name = 0` -> 16 dari 16 (perbandingan numerik kolom teks). Karat sebelum perbaikan: uji `delete_db.rs:dev46_nama_bukan_str` dengan pagar dimatikan sementara gagal di kasus pertama (`delete_doc(Int(1))` mencapai lock `FOR UPDATE NOWAIT`, `QueryTimeoutError`), jadi query nama angka memang dijalankan; bukti hapus massal reviewer (a)-(d). Karat sesudah perbaikan: keempat repro (a) user_limited `client.delete KT Owned name=1` -> `DoesNotExistError`; (b) `delete_items KT Owned [0]`/`[false]` -> `[]`; (c) Administrator `delete_items KT Types [0]` -> `[]`; (d) `client.delete KT Simple name=true` -> `DoesNotExistError`; jumlah KT Owned 10, KT Types 61, `__Auth` KT Types 6, KT Types Tag 90, KT Simple 46, Deleted Document 0 sebelum = sesudah; 5 baris log `DEV-46` | blocker (keamanan) | M5 | **Diperbaiki S1** `7d23230` (DEV-46: `naming::name_comparable` di `delete::delete_doc` per nama, termasuk elemen `delete_doc_json` dan job `delete_bulk`; `naming::auth_name` untuk `DELETE __Auth` di `save_passwords_doc`; baris `docs/deviations.md`; uji unit dan DB; skenario `write/delete/non_str_name`, `write/bulk/delete_items_bool_name`). Cabang child `frappe.client.delete` (`client_write.rs:child_row_parent`) tidak diubah: upstream `row.name == name` (str vs int) selalu salah sehingga tidak ada baris yang dihapus, dan Karat (`row_name_is`) sama. Sisa ditutup penutupan S1 14 Des: self-check OE kedua skenario lulus (22 PASS, 0 FAIL, dbdiff termasuk) dan OE vs Karat pribadi lulus (14 PASS, 8 DEV, 0 FAIL, dbdiff skenario PASS); status oracle sama dengan tabel harapan `handoff-s01.md` bagian 3 |
| R0A-2 | **CONFIRMED** | Diulang baca saja: `reportview.get_count` KT Types `masked_note like '0812%'` oracle 15 / Karat 15, `'0813%'` 0 / 0; `client.get_value {fieldname: name, filters: {masked_note: [like, '0812-3456-78%']}}` -> `ktt-004` di kedua sisi; kontrol `fieldname: masked_note` -> `XXXXXXXX` di kedua sisi. Tambahan S1: `reportview.get order_by: "masked_note asc"` memberi urutan yang sama di kedua sisi (urutan berdasarkan nilai ber-mask juga terbuka) | major (keamanan: nilai ber-mask bisa dipulihkan per karakter oleh user tanpa hak unmask) | M5 (keamanan) | **Keputusan ORCH** (di luar wewenang S1, pola U5): (a) perluas DEV-45 secara fail-safe di satu titik mesin query (`karat-db/src/query`): filter, `order_by`, `group_by` atas field ber-mask untuk user tanpa hak mask ditolak atau diperlakukan seperti field permlevel tak terbaca; atau (b) tiru dan masukkan ke draf GHSA bersama DEV-25/42/45/46. Rekomendasi S1: (a), konsisten dengan DEV-45 dan K-GATE2-10; pemilik usulan G1-fix (path `karat-db/src/query/*` tidak dimiliki tahap gelombang 1) dengan skenario `read/perm/mask_filter`. **Diputuskan ORCH K-M5-6**: fail-safe, DEV-45 diperluas (meniru perlakuan upstream atas field yang tidak boleh dibaca bila jalur itu ada, selain itu `PermissionError`), dikerjakan **G1-fix**; kandidat GHSA |
| R0A-3 | **CONFIRMED** (OE, penutupan S1 14 Des) | Source dicek: `desk/notifications.py:243` `get_open_count(doctype: str, name: str \| int, ...)`, `:264` `get_lazy_doc(doctype, name, check_permission=True)`, `:383` `filters[fieldname] = name` (argumen mentah) -> `get_doc_count`. OE (a), Administrator: User `1-a-…@example.com` dan `1-b-…@example.com`, masing-masing satu ToDo `allocated_to`; `get_open_count` nama str `1-a-…` dengan `items: ["ToDo"]` memberi ToDo `count` 1, nama str `1-b-…` juga 1, dan `name: 1` (int JSON) 200 dengan ToDo `count` **2**: filter `allocated_to = 1` numerik menjumlah tautan semua User bernilai 1. OE (b), `user_perm` dengan User Permission KT Simple hanya atas `1-a-…`: GET `1-b-…` 403, `get_open_count` nama str `1-b-…` 403 `PermissionError`, sedangkan `name: 1` dan `name: true` 200 (izin dicek atas `1-a-…`, dokumen pertama menurut PK). Jadi user bisa memperoleh hitungan tautan dokumen yang tidak boleh dibacanya lewat nama int, selama ada satu dokumen bernilai sama yang boleh dibaca. Karat pribadi (S7 `0ec7594`): `name: 1`/`true` 404 `DoesNotExistError` "<DocType> 1 not found" di kedua kasus; nama str `1-b-…` untuk `user_perm` 403 seperti oracle (User, ToDo, dan User Permission uji tidak bisa dibuat di Karat: simpan 501 `Karat M1:`, milik S14/S17/S18) | minor (keamanan, metadata jumlah) | M5 | **Diperbaiki S7** `0ec7594` (`crates/karat-desk/src/misc/notifications.rs:linked_document_counts`: `name_comparable` sebelum `get_lazy_doc`). Teks perluasan baris DEV-46 dari `handoff-s07.md` diterapkan G1 (K-M5-13). Sisa: belum ada skenario tulis yang membuktikan DEV di difftest. Langkah `read/misc/get_open_count` "nama int 1" hanya mencakup kasus tanpa dokumen bernilai 1 (oracle dan Karat sama-sama 404). Usulan: skenario `isolation: reset` ber-`deviation: DEV-46` dengan dokumen bernama digit (pola `write/delete/non_str_name`), digabung dengan skenario negatif R0A-4 milik **S14**, atau dikerjakan G1-fix; pemiliknya diputuskan **ORCH** |
| R0A-4 | **CONFIRMED** (OE, penutupan S1 14 Des) | Source dicek: `desk/form/assign_to.py:199` `remove(doctype, name: str \| int, assign_to)`, `:208` `remove_multiple(doctype, names: str)` (`json.loads`), `set_status` (`:229-262`): `frappe.get_doc(doctype, name).check_permission()`, `frappe.db.get_value("ToDo", {... reference_name: name ...})`, `todo.save(ignore_permissions=True)`, `frappe.db.set_value(doctype, name, "assigned_to", None)`, `return get(...)`. OE: KT Simple `1-a-…` (User Permission `user_perm` hanya atas dokumen ini) dan `1-b-…` dengan ToDo terbuka dari `assign_to.add` Administrator ke `user_limited`. Sebagai `user_perm`: (1) `remove` nama str `1-b-…` 403; (2) `remove name: 1, assign_to: <user yang tidak ada>` 200 `[{"owner": "user_limited@example.com", "name": "<ToDo 1-b-…>"}]` tanpa perubahan, jadi penerima dan nama ToDo dokumen yang tidak boleh dibaca bocor; (3) `remove name: 1, assign_to: user_limited@example.com` 200 `[]`, ToDo `1-b-…` menjadi `Cancelled` dengan `modified_by` `user_perm`, ditambah Notification Log "Your assignment on KT Simple 1-b-… has been removed by …" untuk `user_limited`; (4) `remove_multiple names "[true]"` dan (5) `"[1]"` masing-masing membatalkan ToDo baru `1-b-…` (diberi ulang oleh Administrator). `close` (`name: str`) menolak int dengan 417 `FrappeTypeError` dari `utils/typing_validations.py:transform_parameter_types`, jadi tidak terdampak. Karat HEAD: `assign_to.add/remove/remove_multiple/close` 501 `Karat M1:` (belum terdampak) | **major** (keamanan, dinaikkan dari usulan minor): tulis lintas izin (membatalkan penugasan dokumen yang tidak boleh dibaca, dengan notifikasi atas nama pemanggil) ditambah bocor penerima; cukup satu dokumen bernilai sama yang boleh dibaca. Nama hash juga terkena (lihat catatan di bawah tabel) | M5 | **S14** (DEV-46 diperluas, plan bagian 6): `name_comparable` di `remove` dan setiap elemen `remove_multiple`, sebelum `get_doc`/`get`. Skenario negatif int/bool/0 (`isolation: reset`, pola `write/delete/non_str_name`; urutan langkah OE di atas bisa dipakai, User Permission diganti DocType `if_owner` atau seed v5 supaya tidak menulis User Permission di oracle hidup). Verifikasi oracle sudah ada di OE; S14 cukup self-check skenarionya di OE |
| R0A-5 | **CONFIRMED** (desain) | Source dicek: `core/doctype/comment/comment.py:107-113` mem-publish `docinfo_update` dengan `self.as_dict()` ke room dokumen; Karat `karat-realtime/src/publish.rs` meneruskan ke `doc:<dt>/<name>` dan izin hanya dicek saat `doc_subscribe` (`handlers.rs`), setara upstream. Beda dengan risiko yang diterima Gate 2 (K-GATE2-8): muatan M5 berisi isi komentar, bukan hanya nama | minor (risiko yang perlu diterima eksplisit) | M5 | **Keputusan ORCH sebelum S14**: perluas penerimaan U6 ke `docinfo_update` (dicatat di laporan) atau fail-safe dengan cek ulang `has_permission` per penerima (DEV-38 cadangan). Spec realtime S14/S19 memetakan room yang dipakai. **Diputuskan ORCH K-M5-7**: tiru upstream, dicatat sebagai perluasan risiko yang diterima K-GATE2-8 tanpa DEV; **S14** meniru |
| R0B-1 | **CONFIRMED** | Diulang: GET `frappe.desk.doctype.event.event.get_events?start=end=2026-12-14` (user_limited) oracle 200 `[]`, Karat 501 `Karat M1:`. `notifications.js:81-83` `on_open` memanggil `on_open` setiap tab (Notifications dan Events) | major (acceptance 4 `desk-timeline-two` membuka lonceng; sapuan E-15 M5-D2) | M5 | **ORCH menetapkan pemilik** sebelum gelombang 3; usulan S1: S19 mem-port jalur baca `get_events` (bersama method lonceng lain), ditambah ke `read/timeline` dan audit `oracle_methods` (S24). **Diputuskan ORCH K-M5-8**: pemilik **S19** |
| R0B-2 | **CONFIRMED** | Diulang: GET `frappe.desk.notifications.get_notification_info` (user_limited) oracle 200 (`open_count_doctype`, `targets`, `conditions`), Karat 501 | minor | M5 | **ORCH**; usulan S1: S7 (bersama `get_open_count`, satu modul `misc/notifications.rs`), atau D-4 berjangkar plus pengecualian sapuan. **Diputuskan ORCH K-M5-8**: pemilik **S14** (hunk `karat-desk` `misc/notifications.rs`) |
| R0B-3 | **CONFIRMED** | Diulang (user_limited): `dock.get_user_dock_layer app=frappe` oracle 200 `[]`, Karat 501; `custom_sidebar.get_sidebar_layer module=Core` oracle 200, Karat 501 | minor | M6 (K-b, M4-D19) | **S24**: daftarkan Manage Dock dan Edit Sidebar di `desk-sweep-m5.spec.ts` sebagai D-4 berjangkar K-b; **ORCH** memutuskan cukup tidaknya jangkar generik S-HTTP-02 menurut aturan 7b. **Diputuskan ORCH K-M5-8**: S24 mendaftarkan sebagai D-4 berjangkar K-b di bawah S-HTTP-02 (jangkar generik cukup) |
| R0B-4 | **CONFIRMED** dengan koreksi | grep `reference/frappe`: `user.js:470` `has_access_to_edit_user`, `:474` `get_roles_for_editing_user`. Koreksi (c): `get_user_permissions` **ada** di `core/doctype/user_permission/user_permission.py:95` tetapi tidak di-whitelist (yang di-whitelist `get_current_user_permissions`, `:89-90`). (a), (b), (d), (e), (f) cocok | minor (teks daftar periksa) | – | Bagian 1 milik ORCH: S1 tidak menyunting teks butir; koreksi dicatat di sini. Pemilik tahap (S15, S17, S18, S11) memakai nama method v16.63.1 |
| R0B-5 | **CONFIRMED** | Diulang (user_limited): `reportview.get doctype=RQ Job` oracle 403 `PermissionError`, Karat 501 `reportview DocType virtual RQ Job`. Fail-closed | minor | M7 (RQ Job, masukan fail-closed; U5 K6) | Tanpa tindakan M5 untuk RQ Job; simpan User selesai dengan controller User **S17**; **S24** mencatat pengecualian 501-vs-403 bila sapuan menyentuhnya |
| R0B-6 | **CONFIRMED** | Diulang (Guest): `/third_party_apps` oracle 403, Karat 501 (`Karat M1: halaman web /third_party_apps`); `/backups/zz.sql.gz` oracle 403 ("You need to be logged in and have System Manager Role..."), Karat 501 | minor | `/third_party_apps` M7 (S-WWW-12 c); `/backups` M5 | **S24** mendaftarkan `/third_party_apps` di sapuan (D-4 berjangkar M7); opsi Guest 403 sebelum D-4 di **S18** atas keputusan ORCH; `/backups` milik **S22** (S-HTTP-06) |
| R0B-7 | **CONFIRMED** | Diulang (Guest): `test_password_strength?new_password=abc` oracle 200 (hasil zxcvbn), Karat 501 | minor | M5 | **S6** (port, sudah direncanakan); **S24** menambah langkah mengetik di field Password KT Types (user_limited) dan dialog Change Password (Administrator) ke `desk-sweep-m5.spec.ts` |

Butir unchecked yang dibawa ke G1 (sekali, M5-D20): **B12** (Website User belum diprobe: `user_website` tanpa API key,
login non-Administrator di oracle tidak diizinkan reviewer) dan **B14** (indikator kekuatan password dan konsol browser
belum dibandingkan; butuh Playwright dan slot `res-lock.sh`). Butir checked dengan batas: A11 (linearitas pemindai PDF
tidak diukur ulang; tetap M7).

**B12 checked oleh penutupan S1 di OE** (login non-Administrator boleh di OE; `probe-b12.sh`). Status dicatat untuk
Guest / `user_website` (Website User, `home_page` `/me`) / `user_limited` (user Desk), oracle (OE) vs Karat pribadi:

- `/me`: oracle 403 "Not Permitted" / 200 / 200; Karat sama (403 / 200 / 200, isi "My Account" dan "Reset Password").
- `/update-password` dan `/update-password?key=<tidak sah>`: oracle 200 "Set Password" untuk ketiganya. Karat 501
  `Karat M1: halaman web /update-password (TemplatePage)` (S-WWW-12, M5 **S18**).
- `/third_party_apps`: oracle 403 / 200 "Third Party Apps" / 200. Karat 501 `Karat M1: halaman web /third_party_apps`
  untuk ketiganya (S-WWW-12 c, M7; rute R0B-6).

Website User dan user Desk berstatus sama di ketiga halaman, jadi tidak ada temuan baru. **Hanya B14 yang tersisa untuk
G1.**

Catatan OE untuk R0A-1/R0A-3/R0A-4: nama hash bawaan v16 (`frappe/model/naming.py:make_autoname` kunci `hash` ->
`_get_timestamp_prefix`: satu karakter dari id request lalu tiga karakter base32hex desidetik, ditambah tujuh
karakter acak) dibandingkan MariaDB sebagai angka awalan digitnya. Dua KT Owned yang dibuat berurutan di OE
(`68d97m8aip` milik Administrator, `68dpeli4e1` milik `user_limited`) keduanya cocok dengan `name = 68` (2 dari 2),
dan nama hash yang berawalan huruf bernilai 0. Jadi kelas nama bukan str juga mengenai DocType bernama hash yang
namanya tidak dipilih user. Pemanggil yang meminta `name: 68` mendapat dokumen pertama menurut PK di antara dokumen yang
dibuat dalam jendela desidetik yang sama, atau semua dokumen berawalan huruf untuk `name: 0`. `name_comparable`
(DEV-46) menolak semua nama bukan str pada DocType ber-`name` teks, sehingga perbaikan Karat (S1, S7, S14) mencakup kasus
ini. Fakta ini dicatat untuk draf GHSA yang disiapkan ORCH di luar repo.

Catatan reviewer yang dirutekan:

- A9 (aturan uji DB yang menyentuh kunci cache bersama: prefix acak per uji atau serial, tanpa mengisi Redis dari
  transaksi belum commit): usulan aturan kerja paralel untuk **ORCH** (plan bagian 9 / decisions "Perubahan
  keputusan"); relevan bagi S7 (`perm_two_appstate.rs`), S15, S17, S18.
- A10 (`clear_notifications(user)` belum punya padanan karena hitungan notifikasi tidak di-cache): **S14/S19** wajib
  menambah invalidasi bila hitungan notifikasi di-cache; invalidasi `user_permissions`, `roles`/`bootinfo`,
  `masked_fields`/meta di jalur tulis M5: **S7** (M5-D11).
- A15 dan catatan lensa B: sesi sisa riset M5 di oracle hidup (Administrator 5, `user_limited` 3) hilang di pemulihan
  G1; `var/sites-karat_m5r02` (60K) gagal dihapus reviewer B (izin ditolak): tindakan **ORCH/user**.
- R0A-2 dan R0A-5 menunggu keputusan ORCH; kandidat GHSA baru (bersama K11 `get_open_count`): R0A-2 bila opsi (b).

Perbaikan S1 dari review ini: R0A-1 (`7d23230`). Tidak ada temuan CONFIRMED kecil lain di path S1. Penutupan S1
(14 Des) tidak mengubah kode: R0A-3 sudah diperbaiki S7, dan R0A-4 menunggu port `assign_to` S14.

**B14 checked oleh G1 (14 Des 2026)** lewat spec S6 `e2e/tests/desk-password.spec.ts` (form KT Types `kt-types-seed-1`,
field Password, tanpa menyimpan) di `ci.sh full` jendela G1: TARGET=oracle **lulus** (e2e-oracle, run berpemulihan):
`test_password_strength` 200, indikator "Weak" (skor 0) untuk `admin` dan "Excellent" + `progress-bar-success` (skor 4)
untuk frasa panjang, tanpa error konsol. TARGET=karat (mode laporan @M5): indikator dan skor sama dengan oracle
(langkah 66-72 lulus), tetapi satu error konsol dari `frappe.geo.country_info.get_country_timezone_info` yang masih D-4
di Karat (dipanggil form KT Types), jadi spec gagal di langkah terakhir. Temuan baru (minor, bukan dari port S6):
method itu belum di-port; pemilik ditetapkan ORCH (`docs/m5/handoff-wave1.md` bagian 8 butir 7).
