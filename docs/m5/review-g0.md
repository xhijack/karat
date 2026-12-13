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

### Lensa B

## 3. Verifikasi

Diisi S1: putusan per temuan (CONFIRMED, PLAUSIBLE, atau ditolak, dengan bukti ulang), severity akhir, milestone,
tahap pemilik atau M7, perbaikan kecil yang dikerjakan S1 di path miliknya (commit), dan butir unchecked yang dibawa
ke G1.
