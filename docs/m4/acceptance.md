# Riset M4: acceptance, registri stub E-15, fixture v4, sisa review L1, dan harness

Tanggal: 11 Desember 2026. HEAD `2db826c` (tree bersih). Upstream `v16.63.1` (`042b589`). Oracle fixture v3.

Tanda bukti di seluruh dokumen:

- **[O]**: diverifikasi ke oracle hidup (curl, Playwright, klien socket.io polling, MariaDB, atau `bench console` di
  dalam transaksi yang di-rollback).
- **[K]**: diverifikasi ke instans Karat pribadi HEAD `2db826c` (DB `karat_m4r7`, port 18397, sudah dibersihkan).
- **[S]**: hanya dari membaca source upstream `reference/frappe`.
- **[R]**: dari dokumen atau kode repo Karat (dibaca, tidak dijalankan).

Dokumen ini melengkapi `docs/m4/boot.md` dan `docs/m4/www.md` (ditulis paralel). Untuk bagian yang dimiliki topik lain
(boot, www, list, files, realtime) dokumen ini hanya mencatat apa yang dibutuhkan acceptance dan merujuk topiknya.

## 0. Ringkasan temuan

1. **Acceptance butir 1 terhalang di langkah pertama**: `GET /desk` sebagai `user_limited` dijawab 501 [K] (guard rekaman
   S-BOOT-01, sama dengan `docs/m4/boot.md`). Setelah boot, alur E2E yang diverifikasi di oracle masih memanggil
   **sembilan method yang belum ada di Karat** [K]: `frappe.desk.search.search_link`,
   `frappe.client.validate_link_and_fetch`, `frappe.desk.form.linked_with.get_submitted_linked_docs`,
   `frappe.desk.form.load.get_docinfo`, `frappe.desk.form.load.get_user_info_for_viewers`,
   `frappe.core.api.file.get_max_file_size`,
   `frappe.integrations.doctype.google_settings.google_settings.get_file_picker_settings`, `upload_file` (multipart, 501
   S-HTTP-03), dan `frappe.desk.desktop.get_desktop_page`. Ditambah `/private/files/*` (501, S-HTTP-06) dan
   `frappe.realtime.has_permission`/`get_user_info` (501, S-RT-02). Bagian 4.2.
2. **Upload lampiran menyeret dua stub yang tidak dijadwalkan M4** [O][K][S]:
   - `File.after_insert` → `add_comment_in_reference_doc("Attachment")` → Comment bertipe `Attachment`. Controller
     Comment Karat menjawab D-4 untuk tipe di `key_map` `notify_change` (`crates/karat-doc/src/comment.rs`), padahal
     tipe ini mengirim realtime `docinfo_update` (teramati di oracle: `add` lalu `update`).
   - Sesudah upload, setiap `docinfo` (respons savedocs Submit, `frappe.desk.form.save.cancel`, `getdoc`,
     `get_docinfo`) memuat `attachment_logs` dari `tabComment`. `docinfo.rs` menjawab D-4 bila ada baris Comment apa pun
     (S-DOC-10, M5).

   Jadi **S-DOC-12 (bagian Comment) dan S-DOC-10 wajib dipecah di batas M4**, karena keduanya dibutuhkan controller File
   (`SPEC.md:410`) dan FR-API-7 (`SPEC.md:342`). Rencana sebelumnya hanya mencatat pemecahan S-BOOT-22, S-QUERY-03,
   S-DOC-12 (File), dan S-PERM-01.
3. **Syarat (4) E-15 "difftest `desk/` nol 5xx" tidak bisa dibaca harfiah** [R]. Suite `desk/` sekarang sengaja memuat
   langkah yang oracle sendiri jawab 500, misalnya KeyError, TypeError, AttributeError, dan error MariaDB
   (`desk/savedocs_errors`, `savedocs_db_errors`, `savedocs_datetime_types`, `savedocs_numbers`, `route_history`,
   `savedocs_link_types`, `savedocs_shadow_keys`). Usul tafsir: nol 501, nol log `Karat M1:`, dan nol 5xx yang hanya
   terjadi di Karat. 5xx yang meniru oracle didaftar di laporan Gate 2. Perlu keputusan user (Q-A1).
4. **Bug upstream yang memberi 5xx di jalur user terbatas** [O]: `GET /api/resource/Number Card` sebagai `user_limited`
   menjawab 500 `ProgrammingError` 1064 (PQC Number Card merender `IN ()`). E2E user terbatas tidak boleh menyentuh
   jalur ini. Skenario yang menirunya ditempatkan di `read/`, bukan `desk/` (lihat bagian 6). *Koreksi review G1
   A-3/D-1: berlaku di fixture v3; sejak fixture v4 jalur ini 200 untuk semua user uji, dan cabang `IN ()` diuji DB
   (`perm_db.rs: number_card_tanpa_report_diizinkan_1064`).*
5. **Fixture v3 cukup untuk inti acceptance 1 dan 2** [O DB]:
   - KT User punya `create`/`submit`/`cancel`/`delete` atas KT Submittable.
   - Role `All` punya `create`/`write`/`delete` atas File.
   - Target Link (KT Submittable, KT Disable) terbaca.

   Kelemahannya: `user_limited` membaca **ke-17** DocType KT non-child, jadi di modul Karat Fixtures tidak ada beda
   tampilan dengan Administrator. Bukti "hanya DocType yang diizinkan terlihat" sekarang hanya bertumpu pada DocType
   inti (Error Log, DocType, Role). Fixture v4 sebaiknya menambah `KT Restricted` (bagian 5.5).
6. **Submit/cancel KT Submittable di oracle hidup menggeser counter `KTS-`**, tetapi `delete_doc` →
   `update_naming_series` → `revert_series_if_last` mengembalikannya bila dokumen yang dihapus adalah nomor terakhir.
   Terverifikasi di transaksi yang di-rollback [O]: `KTS-` 7 → insert `KTS-00008` (8) → submit, cancel, hapus → 7. E2E
   wajib menghapus dokumennya di `afterAll`, dalam urutan KT Ref Doc, File, lalu KT Submittable.
7. **Realtime dua arah terverifikasi** [O]:
   - `list_update` sampai ke Administrator yang membuka list saat `user_limited` menyimpan.
   - `doc_update` sampai ke `user_limited` yang membuka form saat Administrator menyimpan; form bersih memuat ulang
     sendiri.
   - `docinfo_update` dikirim saat lampiran ditambah atau dihapus.
   - `doc_viewers` dikirim saat dua user membuka form yang sama.

   Karat menerima `doctype_subscribe` tetapi tidak pernah emit [K]. Klien socket.io **lewat transport polling** cukup
   untuk harness difftest, tanpa dependency websocket baru [O][K].
8. **Nama berkas upload bergantung isi disk** [S]: `generate_file_name` memakai `os.path.exists`. `restore_oracle` dan
   `isolation: reset` sekarang hanya memulihkan DB, jadi berkas sisa E2E/skenario di disk container mengubah nama berkas
   berikutnya. Harness M4 wajib memulihkan `public/files` dan `private/files` di kedua sisi (bagian 7.1).
9. **Registri E-15** [R][K]: dari 82 baris, 27 bertoken ≤ M4 dan 4 campuran (cocok dengan skrip hitung ADR 0003).
   Hanya 6 dari 55 baris yang melewati M4 yang sudah menyebut jangkar `path:baris` di kolom "Dihapus di". Kelas guard
   per baris hanya ada di tabel ADR 0003, tidak diperiksa mesin. Gerbang `KARAT_STUB_GATE=M4` saat ini hanya menegakkan
   syarat (1). Bagian 5.3 dan 5.4.
10. **Sisa review L1 (22 butir)**: 12 butir masuk M4, termasuk 5 yang cukup ditutup administratif, dan 10 butir masuk
    jalur hardening M7. Probe sekarang ([O]+[K]) menutup tiga butir (offset `+05:30:xx`, nama int di DocType UUID
    jalur baca, dan '10:30.5' = D-4). Probe juga menemukan **satu divergensi diam baru**: key klien `__json__` di REST
    v1 POST menghasilkan 500 HTML di oracle tanpa menulis apa pun, sedangkan Karat menjawab 200 dan menyisipkan
    dokumen (bagian 5.6).
11. **NFR-2 belum punya pemilik topik**. `oha` tidak terpasang, dan `docs/bench.md` belum ada. Sampel kasar dengan
    build debug [O][K]: list `KT Simple` (c=8) Karat 471 rps vs oracle 263 rps (1,8x). p99 `getdoc` (c=1) Karat 26,7 ms
    vs oracle 24,8 ms. RSS Karat 48 MB. Pengukuran resmi butuh build release (bagian 5.8).

## 1. Sumber upstream yang dibaca

| Path | Fungsi (baris) | Dipakai untuk |
| --- | --- | --- |
| `frappe/handler.py` | `upload_file` (132-241), `check_write_permission` (244-258) | urutan cek Guest/izin, multipart, `.temp-` di disk |
| `frappe/core/doctype/file/file.py` | `after_insert` (148), `on_trash` (319), `save_file` (895-975), `save_file_on_filesystem` (977), `check_max_file_size`, `add_comment_in_reference_doc` (1034-1040) | efek samping File, Comment `Attachment`, dedup `content_hash` |
| `frappe/core/doctype/file/utils.py` | `generate_file_name` (219-234), `get_file_name` (237-243) | nama berkas bergantung `os.path.exists` |
| `frappe/utils/response.py` | `json_handler` (222, `__json__` 234-235), `download_private_file` (294-307), `send_private_file` (327-345) | key `__json__`, `/private/files` + `X-Accel-Redirect`, Access Log |
| `frappe/core/doctype/access_log/access_log.py` | `make_access_log` (49-77) | `deferred_insert` setiap GET berkas privat |
| `frappe/core/doctype/comment/comment.py` | `after_insert` (59), `validate` (69), `on_update` (76), `notify_change` (94-112), `has_permission` (134), `get_document_comments` (181), `update_comment_in_doc` (222) | Comment `Attachment` → `docinfo_update` |
| `frappe/desk/form/load.py` | `get_docinfo` (94-138), `add_comments` (141-175), `get_comments` (264-292), `get_user_info_for_viewers` (545) | docinfo memuat `attachment_logs` |
| `frappe/desk/form/linked_with.py` | `get_submitted_linked_docs` (21-) | dipanggil Desk sebelum Cancel |
| `frappe/desk/form/save.py` | `cancel` (59) | aksi Cancel Desk |
| `frappe/desk/search.py` | `search_link` (41) | Link autocomplete |
| `frappe/client.py` | `validate_link_and_fetch` (436) | validasi Link Desk v16 (bukan `validate_link`) |
| `frappe/core/api/file.py` | `get_max_file_size` (85-90) | FileUploader |
| `frappe/integrations/doctype/google_settings/google_settings.py` | `get_file_picker_settings` (29-40) | FileUploader |
| `frappe/model/document.py` | `notify_update` (1816-1836) | `doc_update` + `list_update` after-commit |
| `frappe/model/naming.py` | `revert_series_if_last` (435-486) | counter kembali saat hapus |
| `frappe/model/delete_doc.py` | `update_naming_series` (262-270) | pemanggil revert |
| `frappe/realtime/__init__.py` | `publish_realtime` (30-90), `flush_realtime_log`, `emit_via_redis`, `has_permission` (126-128), `get_user_info` (151-164) | room dan event |
| `realtime/handlers.js` | `frappe_handlers` (`doctype_subscribe`, `doc_subscribe`, `doc_open`, `notify_subscribed_doc_users`) | izin subscribe, `doc_viewers` |
| `frappe/database/schema.py` | `get_definition` (415-445) | Link ke DocType UUID = kolom `uuid` |
| `frappe/database/database.py` | `Database.rollback` (1260-1281) | verifikasi revert di transaksi rollback |
| `frappe/public/js/frappe/ui/toolbar/search_utils.js` | `get_doctypes` (192-) memakai `boot.user.can_read/can_search/can_create` (215) | awesomebar |
| `frappe/public/js/frappe/ui/toolbar/awesome_bar.js` | `setup_search_modal` (19-80), `setup_event_listeners` (100-) | selector E2E |
| `frappe/public/js/frappe/ui/keyboard.js` | shortcut `ctrl+k` (239) | membuka awesomebar |
| `frappe/public/js/frappe/list/list_view.js` | `setup_realtime_updates` (2622-2660), `process_document_refreshes` (2667-) | `list_update` → `reportview.get` dengan filter `name in` |
| `frappe/public/js/frappe/model/model.js` | `init` (152-182) | `doc_update` → `debounced_reload_doc` atau pesan konflik |
| `frappe/public/js/frappe/form/form.js` | `savesubmit` (983), `savecancel` (1028-1057), `_cancel` (1191-) | dialog konfirmasi |
| `frappe/public/js/frappe/ui/messages.js` | `frappe.confirm` (30-60) | tombol Yes/No |
| `frappe/public/js/frappe/file_uploader/FileUploader.vue` | default `private` (442), `upload_file` XHR (692-720) | bentuk multipart Desk |
| `frappe/public/js/frappe/form/sidebar/attachments.js` | (17) `.add-attachment-btn` | selector E2E |

## 2. Perilaku presisi

### 2.1 Di mana Desk menampilkan daftar DocType [O]

Diukur dengan Playwright pada tiga user. `user_limited` dan `user_perm` identik untuk semua permukaan berikut.

| Permukaan | Sumber data | Administrator | user_limited / user_perm |
| --- | --- | --- | --- |
| Boot `frappe.boot.user.can_read` | `boot.py` → `get_user` (topik boot) | 229 DocType, 17 KT | 69 DocType, 17 KT (semua KT non-child) |
| Awesomebar (Ctrl+K, `#navbar-search`) | `search_utils.js:get_doctypes` dari `can_read`/`can_search`/`can_create` di boot | — | "KT" memberi 25 baris "KT … List/Report/New". "Role", "Error Log", "DocType", dan "System Settings" hanya memberi "Search for X" (plus "DocType Layout List" untuk "DocType", "Personal Data Download Request List" untuk "Role"). "File" memberi "File List" dan "New File" |
| Desktop `/desk` (ikon app) | `boot.app_data`, `getpage?name=desktop` | ikon "Framework" | kosong (kedua app `on_apps_screen: false`) |
| Workspace (`boot.workspaces.pages`) | `get_workspaces` | 9: Flow, Build, Users, Website, Integrations, Automation, Printing, System, Email | 7: tanpa Flow dan Users |
| Sidebar modul (`boot.module_sidebars`) | `resolve_sidebar` | 15 shell | 13 shell (tanpa Flow, System) |
| Sidebar list `/desk/kt-simple` | modul Karat Fixtures | 15 item KT, item "Flow Ctrl+I", "2 more not shown" | 15 item KT yang sama, tanpa Flow dan tanpa baris "more not shown" |
| Route DocType tanpa izin (`/desk/error-log`) | router Desk: bukan `can_read` → diperlakukan Page | — | `getpage?name=error-log` 403 `PermissionError` "No permission for Page", plus satu error console "Failed to load resource: … 403" |
| Link field (`search_link`) | `desk/search.py:search_link` | — | hasil terfilter izin dan User Permission. Menu "Create a new X" hanya bila `can_create` |

Akibat untuk E2E:

- Bandingkan daftar literal yang diambil dari oracle (spec dijalankan ke kedua target, jadi ekspektasi tervalidasi di
  oracle).
- Untuk route tanpa izin, izinkan tepat satu error console 403 yang diharapkan.
- Jangan membuka `/desk/users` atau `/desk/karat-fixtures` sebagai user terbatas. Oracle sendiri menghasilkan
  getpage 403 dan error console di sana (`docs/m4/boot.md` bagian 0).

### 2.2 Alur E2E acceptance 1 di oracle (user_limited) [O]

Urutan request Desk yang terekam (Playwright, 11 Des 2026; daftar metode unik per user di bagian 3.1):

1. `GET /login`, `POST /api/method/login` (`cmd=login&usr=…&pwd=…`) →
   `{"message":"Logged In","home_page":"desk","full_name":"User Terbatas"}`.
2. `GET /desk` 200 (±101 KB). CSRF dibuat. Lalu XHR `get_session_default_values`,
   `get_notification_logs?limit=20` (dua kali), dan `getpage?name=desktop`.
3. Socket.io polling, lalu upgrade websocket. CONNECT `40/oracle.localhost,`.
4. `/desk/kt-ref-doc/new`: `getdoctype?doctype=KT Ref Doc&with_parent=1`, `getdoc?doctype=KT Ref Doc&name=new`.
5. Fokus ke field Link `ref_sub` → `GET search_link?txt=&doctype=KT Submittable&ignore_user_permissions=0&reference_doctype=KT Ref Doc&page_length=10&link_fieldname=ref_sub`.
   Setelah mengetik: **`QUERY`** `search_link` dengan body form yang sama dan `txt=KTS-0000`. Dropdown berisi 8 baris
   `div[role="option"]`, lalu "Create a new KT Submittable" dan "Advanced Search".
6. Memilih nilai → `GET frappe.client.validate_link_and_fetch?doctype=KT Submittable&docname=KTS-00004&fields_to_fetch=[]`
   → `{"message":{"name":"KTS-00004"}}`.
7. Ctrl+S → `POST savedocs` (`doc={…"name":"new-kt-ref-doc-…","__islocal":1,…}&action=Save`) → 200, URL berpindah ke
   `/desk/karat-fixtures/kt-ref-doc/<nama>`.
8. Upload: klik `.add-attachment-btn` → `POST get_file_picker_settings` (`{"message":{}}`) dan `POST get_max_file_size`
   (`{"message":26214400}`). Dialog `.modal.show .file-uploader`. Default **Private**, dengan tombol "Set all public"
   dan "Upload".
   - `POST /api/method/upload_file` `multipart/form-data` dengan header `X-Frappe-CSRF-Token`.
   - Respons memuat dokumen File: `is_private: 1`, `file_url: /private/files/<nama>`, `folder: Home/Attachments`,
     `content_hash` md5, `file_type: TXT`.
   - Lalu `QUERY get_docinfo` (`doctype=…&name=…`).
9. Berkas privat: `GET <file_url>` di sesi pemilik → 200 `text/plain`,
   `Cache-Control: private,max-age=3600,stale-while-revalidate=86400`. Guest → 403 HTML werkzeug "You don't have
   permission to access this file". Upstream juga mengantrekan Access Log lewat `deferred_insert` [S].
10. Submit: tombol `Submit` → dialog "Permanently Submit <nama>?" (tombol `es-button btn-modal-primary` "Yes") →
    `POST savedocs action=Submit` → 200, dengan respons `docs` + `docinfo` + `_server_messages`. Docinfo berisi 23
    key, termasuk `attachment_logs`.
11. Cancel: tombol `Cancel` → `POST get_submitted_linked_docs` (`{"message":{"docs":[],"count":0,"truncated":false}}`)
    → dialog "Permanently Cancel <nama>?" → `POST frappe.desk.form.save.cancel` (`doctype=…&name=…`) → 200, `docs` +
    `docinfo`, dengan `docstatus: 2`. Lalu `GET frappe.client.is_document_amended`.

Penilaian izin user_limited untuk alur ini [O DB]: lihat tabel `tabDocPerm` di bagian 3.4.

### 2.3 Upload lampiran: efek samping lengkap [O][S]

1. `upload_file`:
   - Bila Guest, cek `allow_guests_to_upload_files`. Bila tidak, `check_write_permission(doctype, docname)` lewat
     `get_lazy_doc(..., check_permission="write")`; untuk dokumen yang belum ada, `new_doc(doctype).check_permission`.
   - Berkas ditulis ke `.temp-<nama>` lalu dibaca dan dihapus.
   - User tanpa akses Desk dibatasi `ALLOWED_MIMETYPES`.
   - Terakhir `File.save(ignore_permissions=False)`.
2. `File.save_file`:
   - `check_max_file_size` (`get_max_file_size`: System Settings `max_file_size` MB, lalu conf, lalu 25 MiB).
   - Dedup: dicari File lain dengan `content_hash` dan `is_private` sama, milik siapa pun. Bila berkasnya ada di disk,
     `file_url`-nya dipakai ulang.
   - Bila tidak, `generate_file_name`: nama asli bila belum ada di disk, `nama + content_hash[-6:]` bila sudah ada, dan
     sufiks acak bila keduanya sudah ada.
3. `File.after_insert` → `create_attachment_record` → `add_comment_in_reference_doc("Attachment", <a href=…>)` → Comment
   `comment_type: Attachment`:
   - `validate` men-sanitasi konten;
   - `after_insert` menjalankan `notify_mentions` (tanpa mention = no-op) dan `notify_change("add")`;
   - `on_update` menjalankan `notify_change("update")`, karena `is_new()` sudah False saat `on_update` dipanggil dari
     insert.

   Realtime oracle mengirim **dua** `docinfo_update` (`add`, lalu `update`). `doc` di payload memuat
   `"__unsaved": 1`, dan konten Comment memuat ikon `<i class="fa fa-lock text-warning"></i>` untuk berkas privat.
4. Hapus File (`on_trash`) → Comment `Attachment Removed` → dua `docinfo_update`, ditambah `doc_update` induk.
   Berkas di disk dihapus bila tidak dipakai File lain (diverifikasi: direktori kosong lagi setelah pembersihan).
5. Hapus dokumen induk → Comment `Deleted` + `Deleted Document`. Comment `Attachment` ikut terhapus.

### 2.4 Realtime dua browser [O]

Bingkai socket.io yang terekam (Playwright, A = Administrator, L = user_limited, dokumen KT Ref Doc):

| Waktu (ms) | Ke | Bingkai |
| --- | --- | --- |
| 23275 | A keluar | `["doctype_subscribe","KT Ref Doc"]` (list dibuka) |
| 27524 | A masuk | `["list_update",{"doctype":"KT Ref Doc","name":"7tle9lv88h","user":"user_limited@example.com"}]` (L menyimpan baru) |
| 27559 | L keluar | `["doc_subscribe",…]`, `["doc_open",…]` |
| 32460/32489 | L masuk | `["docinfo_update",{"action":"add"…"comment_type":"Attachment"…}]`, lalu `"action":"update"` |
| 35344 | A dan L masuk | `["doc_viewers",{"doctype":"KT Ref Doc","docname":"7tle9lv88h","users":["user_limited@example.com","Administrator"]}]` |
| 38073 | A dan L masuk | `["doc_update",{"doctype":"KT Ref Doc","modified":"…","name":"7tle9lv88h"}]` (A menyimpan; form L bersih memuat ulang, judul L menjadi `…-adm`) |
| 42741 / 46813 | A dan L masuk | `doc_update` sesudah Submit dan Cancel oleh L |

Catatan:

- L tidak menerima `list_update` KT Ref Doc karena L tidak membuka list-nya (`list_view.js:setup_realtime_updates`
  hanya subscribe saat list dibuka).
- Insert, update, dan delete masing-masing memancarkan `list_update`. Contoh dari klien polling (`user_limited`
  subscribe `KT Simple`, Administrator POST/PUT/DELETE lewat REST): tiga bingkai
  `["list_update",{"doctype":"KT Simple","name":"bo5subm8il","user":"Administrator"}]`.

### 2.5 Efek samping per alur

| Alur | DB | Redis | Disk |
| --- | --- | --- | --- |
| Save KT Submittable | `tabKT Submittable` baru, `tabSeries` `KTS-` +1 | `events` pub (`doc_update`, `list_update`) | — |
| Submit / Cancel (`track_changes=1`) | `tabVersion`, `docstatus` | `events` | — |
| Upload | `tabFile`, `tabComment` (Attachment) | `events` (`docinfo_update` ×2) | `private/files/<nama>` (dan `.temp-` sementara) |
| GET berkas privat | — | `insert_queue_for_Access Log` (`deferred_insert`) [S] | — |
| Hapus File | `tabFile` −1, `tabComment` (Attachment Removed), `tabDeleted Document` | `events` | berkas dihapus |
| Hapus KTS (nomor terakhir) | `tabSeries` `KTS-` −1, `tabDeleted Document`, `tabComment` (Deleted) | `events` | — |
| Login user uji | `tabSessions`, `tabActivity Log`, `tabUser.last_login/last_ip/last_active` | sesi | — |

### 2.6 Kecukupan izin fixture v3 [O DB]

Baris `tabDocPerm` yang dipakai acceptance (role KT User kecuali disebut):

| DocType | read | write | create | submit | cancel | delete | amend | Catatan |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| KT Submittable | 1 | 1 | 1 | 1 | 1 | 1 | 1 | submit dan cancel cukup |
| KT Ref Doc | 1 | 1 | 1 | 1 | 1 | 1 | 1 | Link `ref_sub` → KT Submittable, child Link `sub` |
| KT Disable | 1 | 1 | 1 | 0 | 0 | 1 | 0 | target Link kedua |
| File (role `All`) | 1 | 1 | 1 | – | – | 1 | – | upload cukup |
| KT Types, KT Tree | 1 | 0 | 0 | 0 | 0 | 0 | 0 | target Link read-only, tanpa menu "Create a new" |
| KT Public | Guest read | | | | | | | terbaca `user_limited` lewat role Guest |

Kesimpulan:

- Acceptance 1 dan 2 bisa dijalankan dengan fixture v3.
- Untuk bukti negatif di dalam modul fixture (sidebar, awesomebar, "Create a new"), fixture v4 perlu DocType KT yang
  hanya boleh dibaca System Manager (bagian 5.5, F1).
- `user_perm` menambah variasi User Permission pada Link autocomplete [O]: `search_link` KT Simple dari KT Validate
  hanya memberi `kt-m2-002` dan `kt-simple-seed-1`, dan `validate_link_and_fetch` untuk `kt-simple-seed-2` memberi
  `{"message":{}}`.

### 2.7 Syarat (4) E-15 dibandingkan isi suite `desk/` [R]

Langkah `desk/` yang oracle-nya 500 (dikutip dari komentar skenario):

- `savedocs_errors`: action tak dikenal (KeyError), `__islocal` tanpa name (AttributeError), tanpa doctype
  (ValueError), dan tanpa action (TypeError);
- `savedocs_db_errors` (DataError 1264, OperationalError 1292);
- `savedocs_numbers` (inf, ProgrammingError);
- `savedocs_datetime_types` (TypeError);
- `route_history` (TypeError, JSONDecodeError);
- `savedocs_link_types` (AssertionError);
- `savedocs_shadow_keys` (TypeError not callable).

Semua langkah ini meniru bug atau perilaku upstream yang terlihat dari luar (CLAUDE.md "Gaya port"). Tafsir yang
konsisten dengan ADR 0003 (tujuannya mendeteksi stub, bukan melarang meniru oracle):

- nol respons **501** di skenario `desk/` bergerbang dan di E2E;
- nol baris log `Karat M1:` dari `karat serve` selama E2E `user_limited` dan selama skenario `desk/`;
- nol 5xx **yang hanya ada di sisi Karat** (Karat ≥ 500 sementara oracle < 500). Langkah seperti ini sudah gagal
  sebagai beda respons;
- 5xx yang meniru oracle dicetak sebagai daftar terpisah dan dilampirkan ke laporan Gate 2;
- E2E tetap ketat: nol 5xx sama sekali, karena alurnya dipilih supaya oracle juga tidak 5xx.

## 3. Contoh nyata dari oracle

Cookie, token CSRF, dan secret disamarkan.

### 3.1 Metode unik per user dalam satu alur penuh [O]

```text
user_limited:
  GET  /login, /desk, /desk/kt-simple, /desk/error-log, /desk/kt-ref-doc/new           200
  POST /api/method/login                                                            200
  GET  …session_default_settings.get_session_default_values                         200 x4
  GET  …notification_log.get_notification_logs                                      200 x6
  GET  frappe.desk.desk_page.getpage                                                200, 403 (name=error-log)
  GET  frappe.desk.form.load.getdoctype / getdoc                                    200
  GET  frappe.desk.listview.get_list_settings, frappe.desk.reportview.get_list      200
  QUERY frappe.desk.reportview.get                                                  200
  GET  frappe.desk.reportview.get_count                                             200
  GET+QUERY frappe.desk.search.search_link                                          200
  GET  frappe.client.validate_link_and_fetch                                        200
  POST frappe.desk.form.save.savedocs (Save, Submit)                                200
  POST …google_settings.get_file_picker_settings, frappe.core.api.file.get_max_file_size  200
  POST upload_file (multipart)                                                      200
  QUERY frappe.desk.form.load.get_docinfo, get_user_info_for_viewers                200
  POST frappe.desk.form.linked_with.get_submitted_linked_docs, frappe.desk.form.save.cancel  200
  GET  frappe.client.is_document_amended                                            200
Administrator (browser kedua):
  … + POST frappe.desk.doctype.route_history.route_history.deferred_insert          200
```

### 3.2 Upload

```http
POST /api/method/upload_file
Content-Type: multipart/form-data; boundary=----WebKitFormBoundary…
X-Frappe-CSRF-Token: <CSRF>
(file=research-m4-….txt, is_private=1, folder=Home/Attachments, total_file_size=34, doctype=KT Ref Doc, docname=…)

200 {"message": {"name": "1f29250e79", "owner": "user_limited@example.com", "creation": "2026-12-11 10:06:28.205522",
 "modified": "…", "modified_by": "user_limited@example.com", "docstatus": 0, "idx": 0,
 "file_name": "research-m4-1796958355486.txt", "is_private": 1, "file_type": "TXT", "is_home_folder": 0,
 "is_attachments_folder": 0, "file_size": 34, "file_url": "/private/files/research-m4-1796958355486.txt",
 "folder": "Home/Attachments", "is_folder": 0, "attached_to_doctype": "KT Ref Doc", "attached_to_name": "5moiqna452",
 "content_hash": "592ebe7627a2d73b30002102c3520aa6", "uploaded_to_dropbox": 0, "uploaded_to_google_drive": 0,
 "doctype": "File"}}
```

`GET /private/files/research-m4-….txt` (sesi pemilik): `200 text/plain`,
`cache-control: private,max-age=3600,stale-while-revalidate=86400`. Guest: `403 text/html`
`<h1>Forbidden</h1><p>You don&#39;t have permission to access this file</p>`.

### 3.3 Probe metode alur acceptance (token `user_limited`) [O][K]

| Request | Oracle | Karat `2db826c` |
| --- | --- | --- |
| `GET search_link?txt=KTS-0000&doctype=KT Submittable&…` | 200, 8 baris `{value, description, label}` | 501 `Karat M1: method frappe.desk.search.search_link` |
| `GET frappe.client.validate_link_and_fetch?doctype=KT Submittable&docname=KTS-00004&fields_to_fetch=[]` | 200 `{"message":{"name":"KTS-00004"}}` | 501 |
| `POST …google_settings.get_file_picker_settings` | 200 `{"message":{}}` | 501 |
| `POST frappe.core.api.file.get_max_file_size` | 200 `{"message":26214400}` | 501 |
| `POST …linked_with.get_submitted_linked_docs` (`KTS-00004`) | 200 `{"message":{"docs":[],"count":0,"truncated":false}}` | 501 |
| `GET frappe.desk.form.load.get_docinfo?doctype=KT Submittable&name=KTS-00004` | 200 `{"docinfo":{…}}` | 501 |
| `GET …get_user_info_for_viewers?users=["Administrator"]` | 200 `{"message":{"Administrator":{…}}}` | 501 |
| `GET getpage?name=error-log` | 403 `PermissionError` "No permission for Page" | 403 sama |
| `GET frappe.desk.desktop.get_desktop_page?page={"name":"Build",…}` | 200 | 501 |
| `GET frappe.client.is_document_amended` | 200 `{}` | 200 `{}` |
| `GET /api/resource/Number Card` | **500** `ProgrammingError` 1064 (bug upstream) | 501 (S-PERM-01) |
| `GET /private/files/research-m4-nope.txt` | 403 HTML werkzeug | 501 `Karat M1: route …` |
| `GET /files/research-m4-nope.txt` | 404 halaman web | 501 `Karat M1: halaman web …` |
| `POST /api/method/upload_file` (multipart) | (tidak dijalankan ke seed) | 501 `Karat M1: multipart/form-data` |
| `GET /api/method/upload_file` | 403 "Not permitted" | 403 (tanpa traceback `exc`, lihat `docs/m4/www.md`) |
| `GET frappe.realtime.has_permission?doctype=KT Simple&name=kt-simple-seed-1` | 200 `{"message":true}` | 501 (S-RT-02) |
| `GET frappe.realtime.has_permission?doctype=Error Log&name=x` | 403 | 501 |
| `GET frappe.realtime.get_user_info` (tanpa `X-Frappe-Socket-Secret`) | 200 `{"message":{}}` | 501 |
| `GET /socket.io/?EIO=4&transport=polling` | 200 `0{"sid":…20 char,…"pingInterval":25000,"pingTimeout":20000,"maxPayload":1000000}` | 200, bentuk sama, sid 16 char |
| `GET /desk` (sesi `user_limited`) | 200 | **501** boot (S-BOOT-01) |

### 3.4 Izin dan fixture (MariaDB oracle)

```text
tabDocPerm (KT User): KT Submittable read/write/create/submit/cancel/delete/amend = 1; KT Ref Doc sama;
File role All: read/write/create/delete = 1; KT Types: read/select/report saja; KT Tree: read/select saja.
tabFile: 14 baris (Home, Home/Attachments, 12 lampiran URL https://example.com milik KT Types). Disk public/files dan
private/files kosong.
tabSeries: '' 12, KT- 2, KT-SER-2026- 3, KTS- 7.
```

### 3.5 Klien socket.io polling (Python, tanpa websocket) [O][K]

```text
oracle: GET  /socket.io/?EIO=4&transport=polling → 0{"sid":"fVq5…","upgrades":["websocket"],…}
        POST 40/oracle.localhost,                → ok
        GET                                      → 40/oracle.localhost,{"sid":"ObBG…"}   (sid socket ≠ sid engine)
karat:  GET  … → 0{"sid":"uUTE…",…};  POST 40/karat.localhost, → ok
        GET  → 2            (ping lebih dulu; oracle tidak)
        GET  → 40/karat.localhost,{"sid":"uUTE…"} (sid socket = sid engine)
```

Dengan `doctype_subscribe` KT Simple, oracle memancarkan `list_update` untuk insert, update, dan delete REST
Administrator. Karat diam (S-RT-01).

### 3.6 Probe butir sisa L1 (Administrator, sesi cookie) [O][K]

| Request | Oracle | Karat |
| --- | --- | --- |
| `POST /api/resource/KT Simple` `{"title":"research-m4-json","__json__":"x"}` | **500** HTML `Internal Server Error`; tidak ada baris tersimpan | **200**, dokumen tersisip |
| `POST /api/resource/KT Validate` `posting_dt: "2026-01-01 10:00:00+05:30:xx"` | 500 `OperationalError` 1292 | sama (beda hanya nama DB) |
| idem `"+05:30:15"` | 500 1292 | sama |
| `PUT /api/resource/KT Validate/<n>` `start_time: "10:30.5"` | 200. Kolom menjadi `10:30:00.500000`, Version `["start_time","10:00:00","10:30:30"]` | 501 `Karat M1: get_time untuk "10:30.5"` (S-DOC-15) |
| `POST frappe.client.get_value` `{"doctype":"KT UUID","filters":5,…}` | 417 `FrappeTypeError` | sama |
| `POST frappe.client.get` `{"doctype":"KT UUID","name":5}` | 500 4078 `uuid and int` | sama |
| `GET /api/resource/KT UUID/5` | 404 | sama |

### 3.7 Counter seri saat hapus [O, transaksi di-rollback]

```text
SEBELUM (('KTS-', 7),)  INSERT KTS-00008 (('KTS-', 8),)  CANCEL docstatus 2
SETELAH HAPUS (('KTS-', 7),) None  SETELAH ROLLBACK (('KTS-', 7),)
```

## 4. Keadaan Karat sekarang (`2db826c`)

### 4.1 Yang sudah nyata [R][K]

- Login, sesi, CSRF, `/desk` Administrator, getdoctype, getdoc, savedocs (Save, Submit, Update),
  `frappe.desk.form.save.cancel`, list (`reportview.get`/`get_count`/`get_list`, `get_list_settings`),
  `is_document_amended`, route history, dan `getpage` (403 untuk user tanpa izin Page sama dengan oracle).
- `/socket.io`: handshake, CONNECT, room awal, event client diterima. Tidak pernah emit (S-RT-01).
- Antrean after-commit membuang item Realtime (S-DOC-09, `crates/karat-http/src/after_commit.rs`).
- E2E M1 (`e2e/tests/desk-slice.spec.ts`, `desk-realtime.spec.ts`, `www-login.spec.ts`, `reach.spec.ts`): semua sebagai
  Administrator; `helpers.ts:watchErrors` mencatat error console dan respons ≥ 500. Log `target/e2e-karat/karat-serve.log`
  run CI terakhir: 0 baris `Karat M1:` [R].
- Difftest: 383 skenario. Yang berlabel M4: `read/fields/edge_keywords_irregular`, `read/reportview/doctype_non_str`,
  `read/reportview/update_non_str_keys`, dan `write/api/csrf_user_desk`. Yang berlabel M5: tiga (`between_non_ascii`,
  `if_owner_shared`, `website_shared`). Suite `desk/` berisi 17 skenario, semuanya Administrator atau Guest; tidak
  ada yang `user_limited`.
- Log `target/difftest/karat-serve.log` run CI terakhir: 29 baris `Karat M1:`. Semuanya dari skenario di atas gerbang
  M3 (reportview non-str, `update` non-str keys, ekspresi SQL, `between` non-ASCII, docinfo comments, boot
  `user_limited`) [R].

### 4.2 Yang stub atau D-4 di jalur acceptance [K]

| Langkah acceptance | Hambatan Karat | Baris stub |
| --- | --- | --- |
| `/desk` user_limited | 501 boot | S-BOOT-01..13, S-BOOT-22 |
| Link autocomplete | `search_link`, `validate_link_and_fetch` 501 | S-HTTP-02 (method belum di-port) |
| Upload | multipart 501, `upload_file` v2, controller File, Comment `Attachment`, `get_max_file_size`, `get_file_picker_settings` | S-HTTP-03, S-HTTP-20, S-DOC-12, S-DOC-17, S-HTTP-02 |
| Lihat lampiran | `/private/files` 501, hook `has_permission` File | S-HTTP-06, S-PERM-01 |
| Respons sesudah upload (savedocs Submit, cancel, getdoc, `get_docinfo`) | docinfo dengan baris Comment → D-4 | S-DOC-10 |
| Cancel | `get_submitted_linked_docs` 501 | S-HTTP-02 |
| Realtime dua browser | tidak emit; `get_user_info_for_viewers` 501 (dipanggil saat `doc_viewers`) | S-RT-01, S-DOC-09, S-HTTP-02 |
| Workspace / desktop | `get_desktop_page` 501; PQC Number Card/Dashboard Chart D-4 | S-HTTP-02, S-PERM-01 |

### 4.3 Yang salah atau berisiko

- **Divergensi diam `__json__`** [O][K]: REST v1 create dengan key `__json__` disisipkan Karat (200), sedangkan oracle 500
  tanpa menulis (bagian 5.6, L1a-3).
- **Harness**:
  - body respons lebih dalam dari 128 tingkat jatuh diam-diam menjadi string
    (`crates/karat-difftest/src/normalize.rs:535-538`, `serde_json::from_str(...).unwrap_or_else(|_| String)`);
  - pemulihan DB tidak menyentuh berkas di disk;
  - tidak ada multipart, langkah socket.io, maupun pemeriksaan log D-4 per langkah.
- **`stub_registry.rs`**: aturan 6 hanya memeriksa token ≤ n. Syarat (2) jangkar dan syarat (3) kelas guard E-15 tidak
  diuji mesin. Tidak ada uji yang memastikan baris yang bertahan tercantum di tabel ADR 0003.
- **Socket.io Karat** [K]: ping `2` dikirim sebelum ack CONNECT dan sid socket sama dengan sid engine. Desk tidak
  terpengaruh, tetapi harness realtime harus mentoleransi keduanya (topik realtime menilai perlu tidaknya ditiru).

## 5. Kebutuhan M4

### 5.1 Wajib nyata (acuan acceptance dan FR)

| # | Kebutuhan | Acuan | Pemilik (usul) |
| --- | --- | --- | --- |
| A1 | Boot nyata untuk System User non-Administrator; `/desk` user_limited 200 | acc. 1 `SPEC.md:546`, FR-DESK-1/2 `:349-350` | boot |
| A2 | `search_link` (GET dan QUERY), `validate_link_and_fetch`, menu "Create a new" mengikuti `can_create` | acc. 1, FR-DESK-5 `:353` | list (Link) |
| A3 | `get_submitted_linked_docs` (minimal tanpa dokumen tertaut; cabang `_cancel_all` untuk KT Ref Doc submitted yang menaut KT Submittable) | acc. 1, FR-DESK-3 `:351` | list (form). Belum ada topik yang jelas memilikinya; orchestrator menetapkan |
| A4 | `upload_file` v1/v2 multipart, controller File, `get_max_file_size`, `get_file_picker_settings`, `/private/files` + cek izin, `/files` publik | acc. 1, FR-API-6/7 `:341-342`, controller File `:410` | files |
| A5 | Comment tipe `Attachment`/`Attachment Removed`: `notify_change` → `docinfo_update` (dua event), `get_document_comments` + hook `has_permission` Comment, docinfo `attachment_logs` | acc. 1 (upload), `:410`, `:342` | files |
| A6 | `get_docinfo`, `get_user_info_for_viewers` | acc. 1 dan 2 | files / realtime |
| A7 | Emit `list_update`, `doc_update`, `docinfo_update`, dan `doc_viewers` dengan izin subscribe (`has_permission`); bridge Redis `events` antar-proses | acc. 2 `:547`, FR-RT-1..4 `:376-379` | realtime |
| A8 | `frappe.realtime.has_permission` dan `get_user_info` HTTP (murah, [O] bentuk respons di 3.3) | S-RT-02 | realtime |
| A9 | `get_desktop_page` dan PQC Dashboard/Number Card/Dashboard Chart (desktop dan workspace untuk user terbatas) | acc. 1 "hanya DocType diizinkan", FR-DESK-6 `:354` | boot |
| A10 | Registri E-15 memenuhi empat syarat; `stub_registry` menegakkan syarat 1-3; cek otomatis syarat 4 | acc. 3 `:548` + E-15 | acceptance |
| A11 | `docs/bench.md` NFR-2 | acc. 4 `:549`, NFR-2 `:461` | acceptance (belum ada topik) |
| A12 | Laporan Gate 2 | acc. 5 `:550` | orchestrator, masukan dari acceptance |
| A13 | Harness: multipart, berkas di disk, socket.io polling, log D-4 per langkah, batas rekursi body, gerbang M4 | DoD, syarat (4) E-15 | acceptance |
| A14 | E2E `user_limited`, `user_perm`, dan dua browser (bagian 7.3) | acc. 1-2 | acceptance |
| A15 | Butir sisa L1 yang masuk M4 (bagian 5.6) | K32 | acceptance (tahap L1-sisa) |

### 5.2 Boleh ditunda (dengan jangkar)

| Bagian | Perilaku Karat setelah M4 | Jangkar | Alasan |
| --- | --- | --- | --- |
| Comment `comment_type = Comment` (`markdown()`), Communication, `additional_timeline_content`, `track_views`/`track_seen` di docinfo | D-4 | M5 `SPEC.md:355` (FR-DESK-7) | Alur M4 tidak membuat Comment biasa |
| Controller Comment untuk tipe `Comment`, `Like`, `Assigned`, `Assignment Completed` | D-4 | M5 `SPEC.md:411` | idem |
| `cancel_all_linked_docs` (cancel berantai, `_cancel_all_in_background`) | D-4 | M5 `SPEC.md:367` (FR-JOB-1, enqueue) untuk cabang latar; cabang sinkron dinilai topik list | Fixture tanpa rantai submitted lebih dari satu tingkat |
| Pemicu Google Drive Picker (`google_settings.enable=1`) | D-4 | M7 `SPEC.md:81` (integrasi OAuth) | Oracle `{}` |
| Access Log ke DB (`deferred_insert` → `save_to_db`) | antrean Redis saja | M5 `SPEC.md:369` (FR-JOB-3, sama dengan S-MISC-04) | Oracle juga scheduler mati |

### 5.3 Registri stub: 82 baris terhadap empat syarat ADR 0003 B+

Hitungan mesin (skrip lampiran ADR 0003, `git show HEAD:docs/stubs.md`) [K]:

- total 82;
- lewat M4 55 (murni > M4: 51; campuran 4: S-BOOT-22, S-QUERY-03, S-DOC-12, S-PERM-01);
- semua ≤ M4: 27;
- token M3: 0.

Jangkar `path:baris` di kolom "Dihapus di" baru ada di 6 baris: S-HTTP-21, S-AUTH-09, S-DOC-12, S-DOC-13, S-DOC-15,
S-DOC-20.

Keterangan kolom:

- "Sekarang": token kolom "Dihapus di".
- "Kelas": kelas guard dari tabel ADR 0003 (D-4 atau diam). "≤M4" berarti baris tidak ada di tabel itu.
- "Tindakan M4": hapus, pecah, tetap (tulis ulang kolom dengan jangkar), atau dinilai.
- "Sisa sesudah M4": jangkar yang wajib tertulis di kolom.
- "Pemilik": topik riset M4.

| # | ID | Sekarang | Kelas | Tindakan M4 | Sisa sesudah M4 | Pemilik |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | S-HTTP-02 | M6 | D-4 | Tetap. Method yang dipakai alur Desk user biasa keluar dari jalur ini (daftar 4.2/5.1) | M6 `SPEC.md:385` (FR-SDK-3); method controller `SPEC.md:404-412` | semua topik; acceptance mengaudit daftar method E2E |
| 2 | S-HTTP-03 | M4 | ≤M4 | Hapus (multipart) | — | files |
| 3 | S-HTTP-04 | M4 | ≤M4 | Hapus (ErrorPage, W4) | — | www |
| 4 | S-HTTP-05 | M5 | D-4 (503) | Tetap + jangkar | M5 `SPEC.md:397` (FR-CLI-10); `SPEC.md:399` (FR-CLI-12) | acceptance (kolom) |
| 5 | S-HTTP-06 | M4 | ≤M4 | Pecah: `/private/files` dihapus | `/backups*` M5 `SPEC.md:396` (FR-CLI-9); `/.well-known` M7 `SPEC.md:81` | files + www |
| 6 | S-HTTP-08 | M5 | diam | Hapus: port `log_api_requests` lewat `deferred_insert` (±15 baris, www.md 5.3); efek antreannya ikut S-MISC-04 | (S-MISC-04) | acceptance/pipeline |
| 7 | S-HTTP-12 | M5 | diam | Tetap + jangkar | M5 `SPEC.md:411` (Error Log), `SPEC.md:368` (FR-JOB-2) | acceptance (kolom) |
| 8 | S-HTTP-13 | M5 | D-4 + diam | Pecah: `rate_limit` berjangkar; CORS dinilai (usul port di M4, `app.py` CORS ±40 baris); `monitor`, `enable_frappe_logger`, dan `read_from_replica` dibuat fail-closed lalu diusulkan sebagai pengecualian biaya bernama | `rate_limit` M5 `SPEC.md:330`; sisanya Gate 2 | acceptance/pipeline |
| 9 | S-HTTP-18 | M6 | D-4 | Tetap + jangkar | M6 `SPEC.md:385` | — |
| 10 | S-HTTP-19 | M7 | D-4 | Dinilai: MCP tidak disebut SPEC (E-5/U4). Usul pengecualian bernama, atau user menambah non-goal | Gate 2 (Q-A4) | acceptance |
| 11 | S-HTTP-20 | M4 | ≤M4 | Hapus (`upload_file` v2) | — | files |
| 12 | S-HTTP-21 | M5/M6/M7 | D-4 | Tetap. `as_csv` (tanpa jangkar) diusulkan di-port di M4 (`build_csv_response`, murah) | `SPEC.md:82`, `:411`, `:404-412`, `:336` | acceptance (L1-sisa) |
| 13 | S-WWW-01 | M4 | ≤M4 | Pecah (W2/W3). Sisanya menjadi S-WWW-12 berjangkar ditambah non-goal (Q-W1 www) | `SPEC.md:357/359/361/81`; non-goal `SPEC.md:74` (perlu keputusan) | www |
| 14 | S-WWW-02 | M5 | D-4 | Tanpa jangkar: pengecualian bernama (Q-W2) atau port | Gate 2 | www |
| 15 | S-WWW-03 | M7 | diam | Tetap + jangkar | M7 `SPEC.md:80` | — |
| 16 | S-WWW-04 | M5 | D-4 | Seperti S-WWW-02 | Gate 2 | www |
| 17 | S-WWW-05 | M5 | D-4 | Ubah menjadi "Saat app" | D-12 `docs/m1/decisions.md:23` | www |
| 18 | S-WWW-07 | M4 | ≤M4 | Hapus (W9) | — | www |
| 19 | S-WWW-09 | M5 | D-4 | Tanpa jangkar: pengecualian bernama atau non-goal | Gate 2 | www |
| 20 | S-WWW-10 | M5 | D-4 | Hapus (W12, Website Route Meta) | — | www |
| 21 | S-WWW-11 | M7 | D-4 | Tetap + jangkar | M7 `SPEC.md:81` | — |
| 22-34 | S-BOOT-01..13 | M4 | ≤M4 | Hapus (13 baris) | — | boot |
| 35 | S-BOOT-14 | M7 | D-4 | Tetap; guard dipersempit (tidak bergantung user dan fingerprint 23 tabel) | M7 `SPEC.md:80` | boot |
| 36 | S-BOOT-16 | M6 | D-4 | Tetap; guard dipersempit | M6 `SPEC.md:361` | boot |
| 37 | S-BOOT-18 | M5 | diam | Tetap + jangkar | M5 `SPEC.md:367-369` | — |
| 38 | S-BOOT-19 | M5 | D-4 | Perbaiki kolom: SPEC menaruh migrate di M6 | M6 `SPEC.md:390` (FR-CLI-3) | acceptance (kolom) |
| 39 | S-BOOT-22 | M4/M5/M6 | D-4 | Pecah: bagian M4 dihapus, sisanya S-BOOT-27..29 (boot.md 5.3) | hook app lain M6 `SPEC.md:383`; setup wizard `SPEC.md:389` (bila K-c disetujui); Frappe Cloud/Pulse Gate 2 | boot |
| 40 | S-BOOT-26 | M5 | D-4 | Hapus (W10) | — | www |
| 41 | S-META-02 | M5 | diam | Tetap + jangkar | M5 `SPEC.md:369` | — |
| 42 | S-META-05 | M6 | D-4 | Tetap + jangkar | M6 `SPEC.md:359` | — |
| 43 | S-META-06 | Saat app | D-4 | Tetap + jangkar | `docs/m1/decisions.md:23`; `SPEC.md:383` | — |
| 44 | S-META-07 | Saat app | D-4 | idem | idem | — |
| 45 | S-META-08 | M5 | D-4 (DoesNotExist) | Perbaiki kolom: install/migrate di SPEC adalah M6 | M6 `SPEC.md:389-390` | acceptance (kolom) |
| 46 | S-META-09 | M5 | D-4 | Tanpa jangkar. Usul: gabung ke pengecualian bernama "keluarga `dateutil`" bersama S-DOC-15 dan S-QUERY-05; bagian `sqlparse.format` (L1c-41) menjadi pengecualian bernama tersendiri | Gate 2 (Q-A4) | acceptance |
| 47 | S-QUERY-03 | M4/M7 | D-4 | Pecah: bagian M4 dihapus (skenario M4 `edge_keywords_irregular`, `doctype_non_str` menjadi bergerbang) | virtual M7 `SPEC.md:83` | list |
| 48 | S-QUERY-04 | M7 | D-4 | Tetap + jangkar | M7 `SPEC.md:83` | — |
| 49 | S-QUERY-05 | M5 | D-4 | Tanpa jangkar: keluarga `dateutil` | Gate 2 | acceptance |
| 50 | S-QUERY-06 | Saat app | D-4 | Tetap + jangkar | `docs/m1/decisions.md:23` | — |
| 51 | S-QUERY-07 | M7 | D-4 | Putuskan kata "dinilai": usul tetap D-4 permanen berjangkar NFR-1 (Karat tidak menyisipkan teks klien ke SQL, jadi 1064/injeksi oracle tidak ditiru) | `SPEC.md:460` (NFR-1) | list |
| 52 | S-QUERY-08 | M7 | D-4 | (2) berjangkar. (1) `doctype` dict di filter dinilai: usul pengecualian bernama (masukan eksotis, fail-closed) | `SPEC.md:460`; Gate 2 | list |
| 53 | S-QUERY-09 | M4 | ≤M4 | Hapus (skenario M4 `update_non_str_keys`) | — | list |
| 54 | S-AUTH-03 | M5 | diam | Tetap + jangkar | M5 `SPEC.md:330` | — |
| 55 | S-AUTH-09 | M6 | D-4 | Tetap (sudah berjangkar) | `SPEC.md:45`, `:412` | — |
| 56 | S-AUTH-10 | M5 | diam | Tetap + jangkar | M5 `SPEC.md:369` | — |
| 57 | S-AUTH-11 | M7 | D-4 | Tetap + jangkar | M7 `SPEC.md:81` | — |
| 58 | S-AUTH-12 | M7 | D-4 | Tetap + jangkar | M7 `SPEC.md:81` | — |
| 59 | S-AUTH-13 | M5/M6 | D-4 | Bagian email berjangkar; setup wizard dinilai | email M6 `SPEC.md:370`, `:412`; setup wizard `SPEC.md:389` (usul, sama dengan K-c boot) | boot/www |
| 60 | S-AUTH-14 | M6 | D-4 | Tetap + jangkar | M6 `SPEC.md:383`; D-12 | — |
| 61 | S-RT-01 | M4 | ≤M4 | Hapus | — | realtime |
| 62 | S-RT-02 | M4 | ≤M4 | Hapus (port `has_permission`/`get_user_info`, bentuk [O] di 3.3) | — | realtime |
| 63 | S-MISC-01 | M5/M7 | D-4 | Ekor "baris tanpa `ref_doctype`" di-port sebagai tiruan error `frappe.scrub(None)`; bagian terjemahan tetap | M7 `SPEC.md:80` | boot |
| 64 | S-MISC-02 | M4 | ≤M4 | Hapus (W10 boot) | — | boot |
| 65 | S-MISC-03 | M4 | ≤M4 | Pecah (boot.md 5.3) | Jinja page lain "Saat app" D-12; field virtual M7 `SPEC.md:83` | boot |
| 66 | S-MISC-04 | M5 | diam + D-4 | Tetap + jangkar (ditambah API Request Log dari S-HTTP-08 dan Access Log `/private/files`) | M5 `SPEC.md:369` | — |
| 67 | S-MISC-05 | M7 | diam | Tetap + jangkar | M7 `SPEC.md:80` | — |
| 68 | S-DOC-08 | M5/M6 | D-4 | Tetap + jangkar | `SPEC.md:34` (D9), `:45` (Q1), `:359`, `:411-412` | — |
| 69 | S-DOC-09 | M4 | ≤M4 | Hapus | — | realtime |
| 70 | S-DOC-10 | M5 | D-4 | **Pecah (baru)**: Comment non-`Comment` (Attachment, Attachment Removed; usul juga Shared/Unshared, Info/Edit/Label, Like, Workflow yang tidak butuh `markdown()`) nyata di M4 | Comment `Comment`, Communication, `additional_timeline_content`, views/seen: M5 `SPEC.md:355` | files |
| 71 | S-DOC-12 | M4/M5/M6/M7 | D-4 | Pecah: File dihapus; **Comment `Attachment`/`Attachment Removed`** nyata (dipicu File); Number Card dan Dashboard Chart `Internal(Load)` (boot K-a) | M5 `SPEC.md:411`, M6 `:412`, M7 `:83` | files (+ boot) |
| 72 | S-DOC-13 | M7 | D-4 | Pengecualian bernama (Gate 2) | ADR 0003 | — |
| 73 | S-DOC-14 | M6 | D-4 | Tetap + jangkar | `SPEC.md:45` | — |
| 74 | S-DOC-15 | M5 | D-4 | Pengecualian bernama (Gate 2). Bukti baru L1b-4 [O][K] | ADR 0003 | — |
| 75 | S-DOC-16 | M7 | D-4 | Tetap + jangkar | `SPEC.md:83` | — |
| 76 | S-DOC-17 | M4 | ≤M4 | Hapus | — | files |
| 77 | S-DOC-18 | M5 | diam | Tetap + jangkar | `SPEC.md:367` | — |
| 78 | S-DOC-19 | M5 | D-4 | Tetap + jangkar | `SPEC.md:355` | — |
| 79 | S-DOC-20 | M7 | D-4 | Pengecualian bernama (Gate 2) | ADR 0003 | — |
| 80 | S-PERM-01 | M4-M6/M7 | D-4 | Pecah. Dihapus: Comment, File (files); Dashboard, Dashboard Chart, Number Card, Dashboard Settings, Workspace, Dock, Custom Sidebar (boot); Contact, Address (list). Dinilai karena belum bermilestone di kolom: Notification Settings dan Event (usul port M4, hook kecil, keduanya terbaca `user_limited` lewat awesomebar), Attachment Queue (files) | Communication/User Email M6 `SPEC.md:412`; Workflow Action M6 `:359`; Prepared Report M6 `:360`; User Invitation M5 `:357`; Tag Link M5 `:411`; Document Follow M5 `:355`; virtual M7 `:83` | files/boot/list |
| 81 | S-PERM-02 | M6 | D-4 | Tetap + jangkar | `SPEC.md:45` | — |
| 82 | S-DESK-01 | M4 | ≤M4 | Hapus (runner M3-D4/DEV-29) | — | list |

Proyeksi penutupan M4:

- **24 baris** dihapus utuh: S-HTTP-03, -04, -20, S-WWW-07, -10, S-BOOT-01..13, S-BOOT-26, S-QUERY-09, S-RT-01, -02,
  S-MISC-02, S-DOC-09, -17, S-DESK-01. Ditambah S-HTTP-08 lewat port, jadi 25.
- Baris dipecah: S-HTTP-06, S-WWW-01, S-MISC-03, S-BOOT-22, S-QUERY-03, S-DOC-10, S-DOC-12, S-PERM-01.
- Baris baru usulan topik lain: S-WWW-12, S-BOOT-27..29, S-DESK-02, S-AUTH-15.

Registri akhir sekitar **57–62 baris**, semuanya > M4 atau "Saat app", berjangkar, dan berkelas guard. Baris tanpa
jangkar yang menjadi usulan pengecualian bernama baru ke user (Gate 2):

- S-WWW-02, -04, -09;
- S-HTTP-13 (`monitor`/logger/replica), S-HTTP-19;
- S-META-09, S-QUERY-05 (keluarga `dateutil`), bagian `sqlparse` S-META-09;
- S-QUERY-08(1);
- Frappe Cloud/Pulse dari S-BOOT-22.

Tambah tiga yang sudah ada (S-DOC-13, -15, -20).

### 5.4 `stub_registry` dan gerbang `KARAT_STUB_GATE=M4`

Uji sekarang (`crates/karat-cli/tests/stub_registry.rs`) [R]:

- aturan 1-4: komentar `STUB` dan kolom Lokasi sinkron dua arah;
- aturan 5: token `M<n>` atau "Saat app" wajib ada;
- aturan 6: dengan gerbang, tidak ada token ≤ n.

Dengan `KARAT_STUB_GATE=M4` di HEAD, aturan 6 gagal untuk 31 baris (27 ≤ M4 dan 4 campuran). Hasil ini diturunkan
dengan regex yang sama di skrip hitung ADR 0003. Uji tidak dibangun ulang karena `target/debug/deps` sudah dipangkas,
dan membangunnya berarti kompilasi penuh.

Perubahan yang diperlukan:

1. **Aturan 7, jangkar** (aktif bila gerbang ≥ M4): setiap baris wajib memenuhi salah satu syarat berikut:
   - kolom "Dihapus di"-nya memuat `SPEC\.md:\d+` atau `docs/m1/decisions\.md:23` (D-12);
   - ID-nya ada di daftar pengecualian bernama yang diurai dari tabel ADR 0003 bagian "Pengecualian biaya bernama"
     (baris `| S-…`).

   Pesan galat menyebut ID dan E-15 syarat (2).
2. **Aturan 8, kelas guard** (aktif bila gerbang ≥ M4): setiap baris punya kelas guard `D-4`, `diam`, atau `D-4+diam`.
   Usul: tambah kolom "Kelas" sebelum "Dihapus di". Parser sekarang mengambil `cells[1]` dan sel terakhir, jadi kolom
   baru di tengah aman. Bila tabel ADR 0003 dipertahankan, uji memastikan himpunan ID baris tersisa sama dengan
   himpunan ID tabel "Registri yang bertahan melewati M4" dan kelasnya sama. Lebih sederhana memindahkan kelas ke
   `docs/stubs.md` dan membuat tabel ADR merujuknya (satu sumber kebenaran).
3. **Aturan 9, tidak ada "dinilai" tersisa**: kolom tidak boleh memuat kata "dinilai" saat gerbang ≥ M4. S-HTTP-19,
   S-QUERY-07, dan S-QUERY-08 sekarang memuatnya, jadi M4 wajib memutuskan ketiganya.
4. Uji parser baru: registri uji dengan baris berjangkar, tanpa jangkar, pengecualian bernama, kelas hilang, dan
   "dinilai", masing-masing untuk gerbang M3 dan M4.
5. Mode transisi: selama M4 berjalan, `KARAT_STUB_GATE` tetap mengikuti `KARAT_MILESTONE=M3`. Aturan 7-9 dijalankan
   juga dalam mode laporan (`KARAT_STUB_REPORT=1`: cetak tanpa gagal), supaya kemajuan terlihat di log CI sebelum
   gerbang dinaikkan.

### 5.5 Fixture v4

**Kebutuhan terkumpul** (F = diusulkan dokumen ini, B = `docs/m4/boot.md` 5.4, W = `docs/m4/www.md` 5.4).

| # | Isi | Untuk | Catatan |
| --- | --- | --- | --- |
| F1 | `KT Restricted` (hash; DocPerm hanya System Manager) + 1 seed `kt4-restricted-1` | acc. 1 bukti negatif: sidebar modul, awesomebar, `getdoctype` 403, `search_link` 403 dari Link | Admin melihatnya, user_limited tidak |
| F2 | `KT Attach` (hash, submittable, `track_changes=1`, KT User semua hak). Field: `title`; `attach` (Attach, `allow_on_submit`); `attach_image` (Attach Image); `notes` (Text Editor); `restricted` (Link → KT Restricted); `tree` (Link → KT Tree, target read-only); `masked_amount` (Currency, `mask=1`, permlevel 0) | files (`attached_to_field`, `attach_files_to_document`, data URL S-DOC-17); L1a-2 (SUBMIT/UAS bentuk Attach + Version); Link tanpa "Create a new"; mask numerik jalur baca (isu terbuka M3 report 11) | Hash supaya E2E/skenario aman di oracle hidup |
| F3 | `KT Attach Public` (`make_attachments_public=1`, `max_attachments=1`) | files: default publik FileUploader, batas lampiran | |
| F4 | File seed + berkas di disk: publik dan privat terlampir ke `kt-simple-seed-1`; privat terlampir ke `kt4-restricted-1`; privat tanpa lampiran milik Administrator; privat milik user_limited; satu PNG kecil; folder `Home/kt4-folder` | FR-API-6 (`/files`, `/private/files` 200/403), daftar File, gambar (thumbnail/optimize) | Butuh tar berkas dan pemulihan berkas (7.1) |
| F5 | `KT Rule V4` (hash) + DNR: kondisi atas field Table (L1c-31), field JSON dengan nilai list/dict (repr, L1c-44), field Datetime (L1b-3); prioritas berbeda untuk prefix berbeda | L1c-31, L1c-44, L1b-3 | Kondisi non-error |
| F6 | `KT Rule Err` + DNR `docstatus > "0"` | L1c-43 (TypeError `DocStatus`) | Setiap insert gagal, jadi DocType sendiri |
| F7 | `KT Rule Col` + DNR field berhuruf besar `Category` (Karat D-4 S-META-09) dan DNR field `a,b` (DataError) di DocType kedua bila perlu | L1c-41 | Error di setiap insert |
| F8 | `KT Time Parent` (field `kt_simple` bertipe **Time**) + child `KT Time Row` (field `title` default `:KT Simple`) | L1d-42 (ValueError timedelta saat PUT menambah baris) | |
| F9 | `KT V4 Misc` (hash), field: `nolabel_qty` (Float, `non_negative`, label NULL); `kt_single` (Link → KT Single) + `single_int` (fetch_from Single); field berdefault `:KT Single` bernama sama dengan field KT Single; `uuid_ref` (Link → KT UUID, kolom `uuid`) | L1b-03, L1b-04, L1d-21, L1c-2 | |
| F10 | `KT Json Name` (autoname `format:KTJ-{payload}`, `payload` JSON) | L1c-4 | Nilai list/dict: repr vs JSON |
| F11 | `KT Search Parent` + child `KT Search Row` (field `in_global_search=1`) | L1a-21 (Karat D-4 S-DOC-08, skenario M5) | |
| F12 | Single `KT Single V4`, diisi hanya lewat `frappe.db.set_single_value` (tanpa baris `name`) | L1e-02 | Skenario `isolation: reset` |
| F13 | Opsional: dua KT Simple bernama berawalan angka (`5abc…`, `5xyz…`) | isu "varchar vs int multi-cocok" (M3 report 11) | |
| B1-B13 | Workspace KT (shortcut, kartu, quick list, Number Card, Dashboard Chart, Custom HTML Block), workspace ber-role dan privat, dokumen `Sidebar`, Report non-standard, Custom Role, Dashboard, Custom Sidebar/Workspace, Dock, `block_modules`, Custom Icon, Letter Head/Web Form, `user_nosettings`, opsional Desktop Icons | boot (FR-DESK-6) | `docs/m4/boot.md` 5.4 |
| W1-W2 | Website Route Meta route `me`; `time_zone` user_website | www (opsional) | `docs/m4/www.md` 5.4 |
| (list, files, realtime) | menyusul dari dokumen topiknya | | Digabung sebelum jendela |

**Prosedur jendela eksklusif.** Basisnya `docs/m2/infra.md` 5.3 langkah 1-10, ditambah koreksi S2 M2/M3 dan tiga
langkah baru untuk berkas. Perkiraan 60-90 menit.

1. Kunci daftar isi (semua topik) dan commit `oracle/apps/karat_fixtures` (JSON DocType, `patches/seed_v4.py`,
   `patches.txt`).
   - Nama seed berawalan `kt4-`, `creation` unik, dan tidak menyentuh seed lama, counter, sequence, atau DNR yang ada.
   - Semua DocType baru tidak menyentuh `tabSeries` atau sequence (hash, Prompt, field, UUID, atau `format` tanpa `#`).
2. Umumkan jendela. `restore_oracle`, lalu hapus `public/files` dan `private/files` di container (berkas sisa E2E).
3. `DOCKER_BUILDKIT=0 oracle/build.sh`, lalu `make oracle-up`. Hanya lapis fixture yang dibangun ulang.
4. `bench --site oracle.localhost migrate`. Scheduler tetap mati. Tunggu antrean job kosong (`show-pending-jobs`;
   `create_contact` untuk user baru).
5. `fixtures/verify-v4.sql` (memuat cek v3 utuh + cek baru, `JUMLAH BEDA 0`). Tambahan baru:
   `fixtures/files-v4.sha256` untuk berkas di disk.
6. `FORCE=1 scripts/snapshot.sh` diperluas: selain `snapshot.sql.gz`, ekspor
   `sites/oracle.localhost/{public,private}/files` ke `fixtures/files.tar` yang deterministik
   (`tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner`).
7. `scripts/record-boot.sh` dan `scripts/record-page-desktop.sh` (guard S-BOOT-01 berubah karena `tabDocType`,
   Workspace, dan Sidebar bertambah). Langkah ini tidak perlu bila port boot topik boot sudah masuk lebih dulu.
8. `karat-difftest gen` (file `read/meta/getdoctype_all_*` dan `meta_v2_*` bertambah).
9. `FORCE=1 scripts/karat-env.sh` diperluas: ekstrak `fixtures/files.tar` ke `$SITES_DIR/$SITE/`.
10. `scripts/ci.sh full`, lalu satu commit berisi:
    - snapshot, tar berkas, verify, dan rekaman boot;
    - `docs/difftest.md` bagian "Data fixture (snapshot v4)";
    - baris DocType uji di `CLAUDE.md`.

    Umumkan agar agen menjalankan ulang `FORCE=1 KARAT_DB=<db> … scripts/karat-env.sh`.

**Dampak.**

- **Snapshot**: `tabDocType`, `tabDocPerm`, `tabFile`, `tabDocument Naming Rule`, `tabWorkspace`, `tabSidebar`, `tabUser`
  (+ `user_nosettings`), dan `tabContact` (job `create_contact`) bertambah.
- **Rekaman boot**: sha guard S-BOOT-01 berubah. Selama boot belum di-port, `/desk` Administrator di Karat 501 sampai
  direkam ulang. Karena itu langkah 7 wajib, atau fixture v4 dijadwalkan sesudah port boot.
- **Skenario lama**: perbandingan oracle vs Karat tetap sah karena kedua sisi dari snapshot yang sama. Yang berisiko
  hanya ekspektasi literal:
  - `fixtures/verify-v3.sql` (dipertahankan di v4);
  - pola nama seperti `ktt-%`. Prefix `kt4-` menghindarinya;
  - 7 skenario yang membaca `tabUser`/User. Daftar user bertambah satu, tetapi sama di kedua sisi;
  - spec E2E dengan daftar literal (bagian 7.3, diambil dari oracle sesudah v4).
- **DNR**: hanya di DocType baru. `write/naming/naming_rule.yaml` tidak terdampak.
- **Berkas**: tanpa pemulihan berkas (7.1), seed F4 bisa hilang atau tertimpa oleh uji yang menghapus File.

### 5.6 Sisa review L1 (K32, 22 butir)

Aturan pilah K32: M4 bila butir menyentuh jalur M4, butuh fixture v4, atau butuh oracle berpemulihan. M7 bila
masukannya eksotis dan sudah fail-closed (D-4) atau tercatat sebagai deviasi. "Tutup" berarti tidak ada kerja kode;
cukup dicatat di laporan Gate 2 beserta buktinya, dan dikunci satu skenario murah bila belum ada.

| Butir | Tujuan | Alasan (satu kalimat) | Tahap/topik pemilik | Cara verifikasi |
| --- | --- | --- | --- | --- |
| L1a-1 urutan `set` vs `_validate_non_negative` (KT Types, efek Select/MultiSelect) | M4 | Hanya butuh request tulis ke oracle, yang dilarang bagi agen review tetapi boleh bagi pelaksana (KT Validate hash punya `non_negative` dan Select) | L1-sisa | `write/validate/review_error_order_nonneg_select`: satu update memicu dua error, `expect_same [status, body]` |
| L1a-2 SUBMIT/SUBMIT_INSERT/UAS bentuk Attach (`attach_files_to_document`) + `track_changes` dengan nilai berubah | M4 | Menyentuh jalur controller File (S-DOC-17 M4) dan butuh DocType submittable ber-Attach (F2) | files | `write/lifecycle/review_shadow_attach_submit` (submit, UAS ganti Attach, Version `get_formatted`), dbdiff `tabFile`/`tabVersion` |
| L1a-3 key klien `__json__` di REST v1 | **M4 (perbaikan)** | **Divergensi diam terverifikasi** [O][K]: oracle 500 HTML tanpa tulisan, Karat 200 dan menyisipkan dokumen | L1-sisa (`karat_doc::shadow`) | `write/api/review_shadow_json_key`: POST/PUT v1 dengan `__json__`, `expect_same [status, raw]`, `db_check` judul `${uniq}` kosong |
| L1a-4 `frappe.client.insert` cabang child dengan key yang menutupi method | M7 | Kelas L1a-31 yang sudah D-4 (S-HTTP-21 bagian b) | — | Uji DB Karat: insert child dengan key `save` mencapai `shadow::reach`, lalu 501 dan tanpa tulisan |
| L1a-5 `frappe.client.bulk_update` | M7 | D-4 fail-closed (L3-01, `bulk_update_tidak_menelan_d4`) | — | Uji yang ada |
| L1b-1 ambang absolut RecursionError per jalur HTTP (konstanta 948) | M4 | Desk cancel (`frappe.desk.form.save.cancel`) adalah jalur M4; ambangnya diperkirakan dari Save (974) dan belum diukur | L1-sisa | Skenario kalibrasi `write/validate/review_email_recursion_paths`: kedalaman ambang ±1 untuk `run_doc_method`, desk cancel, dan UAS REST di KT Validate (hash). Konstanta 948 dipetakan atau dihapus |
| L1b-2 offset `+05:30:xx` / `+05:30:15` | M4 (tutup) | Terverifikasi sama [O][K]: kedua sisi 500 `OperationalError` 1292 | L1-sisa | Kunci dengan dua langkah di skenario `write/validate/review_iso_basic_time` |
| L1b-3 `naming/rule.rs` `get_datetime` (dulu baris 327) untuk teks L1b-41/42 | M7 | Kode memakai `validate::get_datetime` (port `fromisoformat` K30) [R]: teks non-ISO dan Time dari DB → D-4 S-DOC-15/S-META-09; datetime ber-zona berakhir D-4 di validasi | — | Uji unit `naming::rule::tests` dengan korpus L1b-41/42; skenario DNR Datetime (F5) di M4 bila fixture v4 ada |
| L1b-4 diff Version untuk `'10:30.5'` | M7 (ikut S-DOC-15) | Terverifikasi [O][K]: oracle 200, kolom `10:30:00.5`, Version `10:30:30`; Karat 501 D-4, fail-closed | — | Probe 3.6 dicatat sebagai bukti pengecualian S-DOC-15 di Gate 2 |
| L1c-1 akar L1c-42 di jalur baca M2 (nama int pada DocType UUID) | M4 (tutup) | Terverifikasi sama [O][K]: `get_value` 417, `frappe.client.get` 500 4078 `uuid and int`, REST GET 404 | L1-sisa | Kunci dengan `read/naming/uuid_int_name_read` (tiga langkah 3.6) |
| L1c-2 Link ke DocType UUID (kolom `uuid`, 4078 untuk nilai int) | M4 | Butuh fixture v4 (F9); upstream `schema.py:get_definition` 424-432 membuat kolom `uuid` [S] | L1-sisa | `SHOW COLUMNS` oracle dan DB Karat, lalu `write/naming/review_link_uuid` (UUID sah, int 5, teks non-UUID) |
| L1c-3 protokol biner sqlx | M4 (tutup) | Sudah dicakup `write/naming/review_uuid_int_name`, lulus CI `774ece3` | — | Lulus di gerbang M4 |
| L1c-4 `_field_autoname`/`format:{field}` dengan list/dict untuk field JSON | M4 | Butuh fixture v4 (F10) | L1-sisa | `write/naming/review_autoname_json` |
| L1c-5 `sqlparse.strip_comments` pada `Condition.field` | M7 | Sudah D-4 S-META-09 lewat L1c-41 | — | Uji unit `sanitize_column_field_kondisi` + kasus `--` dan `/* */` |
| L1d-1 `delete_items` `json_loads_arg` | M7 | Kini lewat `json_loads_stdlib` [R] (`crates/karat-desk/src/delete_items.rs:21`): integer di luar 64-bit D-4 S-DOC-20 | — | Uji yang ada (L1d-43) |
| L1d-2 `copy_with_fieldlevel_read_permissions_masked` vs `get_valid_dict` dua kali | M4 | Respons tulis user terbatas atas field ber-mask/permlevel adalah klien biasa, bukan masukan eksotis; butuh oracle berpemulihan (`ktt-shared-1` seed) | L1-sisa (izin/mask) | `write/perm/review_mask_all_fieldtypes` (`isolation: reset`): user_limited PUT `ktt-shared-1` semua fieldtype, `expect_same [status, body]` |
| L1d-3 field Babel selain y/M/d/H/m/s | M7 | Tidak terjangkau masukan klien dengan `date_format` fixture; locale lain sudah S-MISC-05 M7 `SPEC.md:80` | — | Perluas korpus `crates/karat-doc/tests/format_oracle.rs` dari `bench console` (baca saja) |
| L1d-4 gema `__run_link_triggers` | M4 (tutup) | Dicakup `write/api/review_orjson_fallback`, lulus CI Gerbang 6 | — | Lulus di gerbang M4; dirapikan setelah perbaikan harness rekursi (7.1 H6) |
| L1e-1 paket terikat Karat 16-25 MiB | M7 | Batas MariaDB/mysqlclient (kelas DEV-30); masukan eksotis | — | Perluas DEV-30 dengan uji unit `from_db_error` 1153 |
| L1e-2 Version `track_changes` > 16 MiB | M7 | Bagian L1e-42/DEV-30 | — | Catatan di DEV-30 |
| L1e-3 lebar format ratusan MB sampai GB | M7 | DEV-30; membebani host bersama | — | Tidak diuji di host bersama |
| L1e-4 sisi Karat L1e-41/42 dari kode saja | M4 (tutup) | Kini dicakup `write/validate/list_dict` langkah 15-20 dan `review_text_packet` | — | Lulus di gerbang M4. Sisa 16-25 MiB = L1e-1 |

Jumlah: M4 = 12 (5 di antaranya tutup administratif), M7 = 10.

**Skenario end-to-end untuk temuan yang baru punya uji unit atau DB** (semua butuh fixture v4):

| Temuan | Fixture | Skenario usulan | Milestone skenario | Catatan |
| --- | --- | --- | --- | --- |
| L1c-31 | F5 | `write/naming/review_dnr_table_condition` | M4 | Kondisi `items` list (kosong vs terisi) memilih prefix |
| L1c-41 | F7 | `write/naming/review_dnr_sanitize_column` | M4 (langkah DataError) / M5 (langkah huruf besar: Karat D-4 S-META-09) | Pecah menjadi dua skenario agar bagian M4 bergerbang |
| L1c-43 | F6 | `write/naming/review_dnr_docstatus_typeerror` | M4 | Pesan TypeError `DocStatus` vs `str` |
| L1c-44 | F5 | `write/naming/review_dnr_json_repr` | M4 | Nilai dict/list dicocokkan sebagai repr |
| L1d-42 | F8 | `write/child/review_default_ref_timedelta` | M4 | Insert, lalu PUT menambah baris → 500 `ValueError: Unsupported filters type: timedelta` |
| L1a-21 | F11 | `write/guard/review_global_search_child` | M5 (S-DOC-08) | Oracle 200, Karat 501. Uji DB Karat-only menegaskan fail-closed dan log `Karat M1:` |
| L1b-03 | F9 | `write/validate/review_label_null` | M4 | Pesan memuat `None` |
| L1b-04 | F9 | `write/validate/review_fetch_from_single` | M4 | Nilai fetch di-cast (25/1234.5/1) |
| L1d-21 | F9 | `write/child/review_default_ref_single` | M4 | Default dari Single di-cast |
| L1e-02 | F12 | `write/lifecycle/review_single_without_name` | M4, `isolation: reset` | Save Single tanpa baris `name` → 200, tidak jatuh ke insert |

### 5.7 Perbaikan harness batas rekursi `serde_json` 128

`normalize.rs:535-538` mengubah body JSON yang gagal di-parse menjadi string tanpa pesan. Usul:

- Parse dengan `serde_json::Deserializer::from_str` + `disable_recursion_limit()`. Ini butuh fitur crate
  `unbounded_depth`, yaitu perubahan dependency lewat orchestrator dan `docs/deps.md` (Q-A5).
- Batas kedalaman eksplisit 2.000 dengan pemindaian iteratif lebih dulu.
- Parse, normalisasi, perbandingan, dan drop dijalankan di thread berstack besar (`std::thread::Builder::stack_size`
  64 MiB), karena `expand_embedded`, normalizer, `diff`, dan `Drop` untuk `Value` juga rekursif, dan thread tokio
  hanya ber-stack 2 MiB.
- Body JSON yang tetap gagal di-parse dicatat sebagai `PERINGATAN` di laporan langkah, tidak lagi diam.
- Uji: body sedalam 300 dan 1.100 tingkat dapat di-capture dan dibandingkan.
- `write/api/review_orjson_fallback` lalu bisa dibandingkan lewat `body`, bukan hanya `headers.content-length`.

### 5.8 NFR-2 (acceptance 4) dan laporan Gate 2 (acceptance 5)

- **Alat**: `oha` (SPEC strategi testing, `SPEC.md:592`) belum terpasang. `cargo install oha` adalah alat, bukan
  dependency crate; catat di `docs/deps.md` bagian alat.
- **Build release**: dibutuhkan untuk pengukuran yang sah. Disk root tinggal ±12 GB, jadi pangkas dulu dengan
  `scripts/prune-target.sh` atau pakai target di disk `/mnt` (perlu keputusan).
- **Protokol usulan** (`scripts/bench.sh`, hasil ke `docs/bench.md`):
  - mesin sama, jendela sepi;
  - oracle gunicorn 2 worker × 4 thread (`gthread`) [O]; Karat release dengan pool DB 8 (K18);
  - endpoint `GET /api/resource/KT Simple` dengan token `user_limited` dan Administrator, pada c = 8, 32, dan 64,
    masing-masing 30 detik, sesudah pemanasan 10 detik;
  - `getdoc` KT Simple `kt-simple-seed-1` pada c = 1 dan 8 untuk p99;
  - memori idle: `VmRSS` proses `karat serve` sesudah pemanasan dan 60 detik idle (oracle: container backend 463 MiB
    untuk master + 2 worker [O]).
- **Sampel kasar sekarang** (debug, klien Python, 5 detik) [O][K]:

  | Ukuran | Oracle | Karat debug |
  | --- | --- | --- |
  | list KT Simple, c=8 | 263 rps (p50 29,1 ms, p99 70,7 ms) | 471 rps (p50 16,4 ms, p99 28,8 ms) |
  | `getdoc`, c=1 | 64,8 rps, p99 24,8 ms | 64,6 rps, p99 26,7 ms |
  | RSS | — | 48 MB |

  Kemungkinan klien Python menjadi pembatas.
- **Risiko**: p99 `getdoc` setara oracle di build debug. Build release kemungkinan lebih cepat, tetapi belum terbukti.
  Bila ≥ 3x tidak tercapai, SPEC menyebut angka NFR-2 "target awal yang direvisi setelah benchmark pertama di M4"
  (`SPEC.md:456`), jadi hasilnya masuk laporan Gate 2, bukan alasan menunda.
- **Masukan laporan Gate 2** dari topik ini:
  - stempel CI (`target/ci/history.tsv`) dan tiga run berturut-turut;
  - tabel E-15 akhir (bagian 5.3) dan usulan pengecualian bernama;
  - daftar 5xx yang meniru oracle di `desk/` (2.7);
  - pemilahan L1 (5.6) dan data konvergensi 13/11/11/13 (K32);
  - hasil NFR-2;
  - daftar deviasi (DEV-1..25, DEV-27..30, ditambah yang baru di M4);
  - biaya dan kecepatan aktual per gelombang.

## 6. Jebakan, kasus tepi, dan bug upstream yang harus ditiru

1. **Dua `docinfo_update` per Comment** (`add`, lalu `update`), dengan `doc.__unsaved: 1` [O]. Karat harus meniru
   urutan dan isinya, karena klien Desk memproses keduanya.
2. **Nama berkas bergantung disk** [S]: `generate_file_name` memberi sufiks `content_hash[-6:]` bila nama sudah ada,
   dan sufiks acak bila sufiks itu juga sudah ada. Dedup `content_hash` lintas pemilik dan lintas dokumen bisa membuat
   lampiran baru memakai `file_url` milik File lain. Skenario dan E2E wajib memakai isi unik (`${uniq}` atau stempel
   waktu).
3. **`.temp-<nama>`** ditulis lalu dihapus di direktori files. Uji disk harus mengabaikan berkas `.temp-*` yang
   tertinggal bila request gagal di tengah.
4. **Header berkas berasal dari nginx** di oracle (`X-Accel-Redirect` untuk privat, `try_files` untuk publik) [O]:
   `ETag` bergaya nginx (`"<mtime hex>-<size hex>"`), `Last-Modified` dari mtime, `Server: nginx`. Karat sudah meniru ini
   untuk `/assets` [O][K]. Mtime berkas upload berbeda di kedua sisi, jadi normalizer perlu token `<HTTPDATE>` dengan
   toleransi dan pembanding `ETag` bagian ukuran saja.
5. **Access Log** setiap GET berkas privat lewat `deferred_insert` [S]: antrean Redis, bukan DB (scheduler oracle mati).
6. **Revert counter** (`revert_series_if_last`) hanya untuk nomor terakhir. E2E di oracle wajib menghapus dokumennya
   sendiri, dan KT Ref Doc yang menautnya harus dihapus lebih dulu karena `check_if_doc_is_linked` pada Delete
   menolak. Bila E2E terputus di tengah, counter tertinggal naik sampai `restore_oracle` berikutnya (tahap CI
   `difftest` sesudah `e2e-oracle`).
7. **Bug oracle PQC Number Card** (500 1064 untuk `user_limited`) [O]. Ditiru di Karat bila PQC di-port. Tidak boleh ada
   di E2E atau suite `desk/`; skenarionya di `read/perm/`.
8. **Route tanpa izin menjadi `getpage` 403 dan satu error console** [O]. `watchErrors` harus menerima daftar error yang
   diharapkan.
9. **Sidebar user terbatas tanpa "N more not shown"** padahal Administrator punya [O]. Ekspektasi E2E diambil per user
   dari oracle, bukan disamakan.
10. **Link autocomplete memakai method `QUERY`** untuk `search_link` sesudah fokus pertama (GET) [O]. Karat sudah
    menerima `QUERY` (`reportview.get`), tetapi registrasi method baru harus mengizinkannya.
11. **Selector Desk v16 yang terverifikasi** [O]:
    - opsi Link: `[data-fieldname=X] [role="option"]` (bukan `li`);
    - awesomebar: `.awesomplete ul li`;
    - dialog konfirmasi: tombol "Yes" `es-button btn-modal-primary` (bukan `.btn-primary`);
    - dialog upload: `.modal.show .file-uploader input[type=file]`, lalu tombol footer "Upload";
    - tombol form: `getByRole('button', { name: 'Submit' | 'Cancel', exact: true })`;
    - indikator status tidak andal; pakai `cur_frm.doc.docstatus` atau respons savedocs.
12. **Socket.io Karat**: ping sebelum ack CONNECT dan sid socket sama dengan sid engine [K]. Harness polling harus
    mengabaikan paket `2`/`3` dan tidak membandingkan sid.
13. **E2E oracle berjalan sebelum `difftest` di `ci.sh full`** (`stages=(oracle rust audit e2e-oracle difftest …)`) [R].
    Spec baru yang menulis ke oracle aman di CI karena difftest memulihkan oracle sesudahnya. Di luar CI, `make e2e
    TARGET=oracle` menulis ke oracle hidup, jadi pembersihan `afterAll` wajib.
14. **Log D-4 tidak selalu disertai 5xx**: job after-commit yang gagal D-4 hanya dicatat (`after_commit.rs`,
    "job after-commit gagal") dan respons tetap 200. Inilah alasan syarat (4) memakai log, bukan status.
15. **Uji paralel memakai proses Karat yang sama** dengan skenario. Atribusi log per langkah harus berhenti selama fase
    paralel.
16. **`FR-DESK-5` di SPEC menyebut `validate_link`**, sedangkan Desk v16 memanggil `frappe.client.validate_link_and_fetch`
    [O]. Kandidat errata, bersama "Workspace Sidebar" di FR-DESK-6 (`docs/m4/boot.md`).

## 7. Usulan desain

### 7.1 Harness (`crates/karat-difftest`, `scripts/`)

| # | Perubahan | Posisi | Catatan |
| --- | --- | --- | --- |
| H1 | `Request.multipart: { fields: {k: v}, files: [{field, filename, content, content_type}] }`, boundary deterministik, `content` di-render template (`${uniq}`) | `scenario.rs` (skema + `--check`), `http.rs` (encoder) | Tanpa dependency baru (body dirakit manual) |
| H2 | `fs_check: [{ path: "private/files/${f}", sha256? , absent? }]` per langkah: oracle lewat `docker compose exec -T backend sh -c 'sha256sum …'` (baca saja), Karat lewat `DIFFTEST_KARAT_SITES/<site>/…` | `runner.rs`, modul baru `fsdiff.rs` | Nama berkas dari `capture` |
| H3 | Pemulihan berkas: `restore_oracle` + `reset_db` + `karat-env.sh`/`restore_karat_db` mengosongkan dan mengekstrak `fixtures/files.tar` di kedua sisi | `scripts/harness.sh`, `dbdiff::reset_db`, `scripts/karat-env.sh`, `scripts/snapshot.sh` | Oracle: `docker compose exec -u frappe backend`, hanya di jendela pemulihan |
| H4 | Klien socket.io **polling** (engine.io v4): `realtime: { as, subscribe: [["doctype_subscribe","KT Simple"]], expect_events: [...], within_ms }` | modul baru `sio.rs` di atas klien HTTP yang ada | Tanpa websocket. Paket dipisah `\x1e`, `2` dibalas `3`, sid tidak dibandingkan, payload dinormalisasi |
| H5 | Atribusi log D-4: `--karat-log PATH` (env `DIFFTEST_KARAT_LOG`, diisi `scripts/difftest.sh` dengan `$serve_log`). Offset dicatat sebelum dan sesudah langkah, plus jeda 200 ms di akhir skenario. Baris `Karat M1:` pada skenario bergerbang membuat langkah `GAGAL D4-LOG` | `runner.rs`, `report.rs` | Dihentikan selama `parallel`. Ringkasan: jumlah baris per skenario, 501 Karat, dan 5xx tiruan oracle (daftar Gate 2) |
| H6 | Batas rekursi body (5.7) | `normalize.rs`, `runner.rs` | Fitur `unbounded_depth` lewat orchestrator |
| H7 | Token `<HTTPDATE>` dan `ETag` nginx untuk `/files` dan `/private/files` | `normalize.rs` | Toleransi sama dengan `ts_tolerance` |
| H8 | `scripts/ci.sh`: `MILESTONE` bawaan `M4` saat penutupan; `KARAT_STUB_GATE` ikut | `ci.sh` | 4 skenario M4 yang ada menjadi bergerbang |
| H9 | `scripts/e2e-karat.sh`: sesudah Playwright, `grep -n 'Karat M1:' "$logdir/karat-serve.log"` → gagal; proses Karat kedua (port 8023, Redis sama) untuk spec realtime FR-RT-4 (`KARAT_URL_B`) | `e2e-karat.sh` | Oracle: kedua browser satu URL |
| H10 | `stub_registry` aturan 7-9 (5.4) + mode laporan | `crates/karat-cli/tests/stub_registry.rs` | |
| H11 | `--only desk/` dan ringkasan "5xx tiruan oracle" dicetak terpisah | `main.rs`/`report.rs` | Masukan laporan Gate 2 |

### 7.2 Skenario difftest (milik acceptance; topik lain menambah miliknya)

| File | Isi singkat | User | Isolasi |
| --- | --- | --- | --- |
| `desk/limited/desk_boot` | `GET /desk` (boot ternormalisasi, CSRF capture) dan XHR sesudah load | user_limited, user_perm | shared |
| `desk/limited/not_permitted` | `getdoctype` Error Log 403, `getpage` error-log 403, `reportview.get` DocType tanpa izin 403, `search_link` ke KT Restricted 403 (v4) | user_limited | shared |
| `desk/limited/link_search` | `search_link` GET/QUERY, `validate_link_and_fetch` (termasuk `{}` untuk user_perm) | user_limited, user_perm | shared |
| `desk/limited/submit_cancel` | savedocs Save/Submit KT Submittable, `get_submitted_linked_docs`, `save.cancel`, `is_document_amended`, delete (revert counter) | user_limited | reset (`volatile: KTS-\d{5}`) |
| `desk/limited/upload_attach` | multipart `upload_file` (privat dan publik), `get_docinfo`, GET berkas (pemilik 200, Guest 403), hapus File, `fs_check` | user_limited | shared (KT Attach hash, isi `${uniq}`) |
| `desk/limited/realtime_list` | H4: subscribe `KT Simple` sebagai user_limited, Administrator insert/update/delete → tiga `list_update` | user_limited + Administrator | shared |
| `desk/limited/realtime_doc` | `doc_subscribe`/`doc_open`, save → `doc_update`, upload → dua `docinfo_update`, dua viewer → `doc_viewers` | user_limited + Administrator | shared |
| `write/api/review_shadow_json_key` | L1a-3 | Administrator | shared |
| `write/validate/review_error_order_nonneg_select`, `review_email_recursion_paths`, `write/lifecycle/review_shadow_attach_submit`, `write/naming/review_link_uuid`, `review_autoname_json`, `write/perm/review_mask_all_fieldtypes`, `read/naming/uuid_int_name_read` | butir L1 M4 (5.6) | campuran | sesuai butir |
| 10 skenario fixture v4 untuk temuan uji unit | tabel 5.6 kedua | campuran | sesuai butir |
| `write/harness/multipart_echo`, `write/harness/fs_check`, `write/harness/realtime_poll` | self-test H1, H2, H4 terhadap oracle (`--self-check --repeat 2`) | Administrator | shared |

### 7.3 E2E Playwright

Ketiga spec dijalankan ke kedua target (project `desk`), dengan ekspektasi literal dari oracle. `helpers.ts` diperluas:

- `login(page, user)` untuk tiga user uji;
- `watchErrors(page, { allow: [...] })`;
- `collectSocketFrames(page)` (`page.on("websocket")`, bingkai `42…`);
- `apiAs(context)` untuk pembersihan dengan CSRF dari `frappe.csrf_token`.

1. **`e2e/tests/desk-user-limited.spec.ts`** (acceptance 1, `user_limited`):
   - a. Login. `/desk` dimuat tanpa error console dan tanpa 5xx. Desktop tanpa ikon app.
     `frappe.boot.user.can_read` sama dengan daftar oracle (69 entri; disimpan di `e2e/tests/data/limited-can-read.json`,
     dibangkitkan dari oracle).
   - b. Awesomebar:
     - "KT" memuat "KT Simple List" dan "New KT Simple";
     - "Error Log", "DocType", "Role", dan "System Settings" hanya memberi "Search for …";
     - dengan fixture v4, "KT Restricted" tidak memberi "List".
   - c. Sidebar `/desk/kt-simple` sama dengan daftar oracle per user. Dengan v4, tidak ada "KT Restricted".
   - d. `/desk/error-log`: `getpage` 403, dialog "No permission for Page", dan tepat satu error console 403 yang
     diizinkan.
   - e. Buat KT Submittable (`e2e-<ts>`, amount). Unggah lampiran lewat `.add-attachment-btn` (privat):
     - baris lampiran tampil;
     - `GET file_url` di konteks user 200 dan di konteks Guest 403.
   - f. Submit (dialog "Yes"). `cur_frm.doc.docstatus === 1`.
   - g. Buat KT Ref Doc. Link `ref_sub`:
     - ketik `KTS-`, dropdown memuat nama KTS baru, pilih;
     - `validate_link_and_fetch` 200;
     - simpan draft.
   - h. Kembali ke KTS, klik Cancel: `get_submitted_linked_docs` (`docs: []`), "Yes", `docstatus === 2`.
   - i. `afterAll` lewat API, dengan urutan wajib: hapus KT Ref Doc, File, lalu KTS (revert `KTS-`).
   - Semua respons < 500, nol error console di luar daftar izin.
2. **`e2e/tests/desk-user-perm.spec.ts`**: Link `kt_simple` di KT Validate baru hanya menawarkan `kt-m2-002` dan
   `kt-simple-seed-1`. Nilai `kt-simple-seed-2` yang diketik ditolak (`validate_link_and_fetch` `{}` → field
   dikosongkan atau ditandai tidak sah; perilaku UI tepatnya direkam dari oracle saat menulis spec).
3. **`e2e/tests/desk-realtime-two.spec.ts`** (acceptance 2). Konteks A = Administrator. Konteks B = `user_limited`, di
   Karat lewat `KARAT_URL_B` (proses kedua) supaya FR-RT-4 ikut teruji.
   - a. B membuka `/desk/kt-simple`. A membuat KT Simple `e2e-rt-<ts>` lewat form. Dalam 10 detik baris baru muncul di
     list B tanpa navigasi (bingkai `list_update` terekam di B).
   - b. B membuka form dokumen itu. A mengubah judul dan menyimpan. Dalam 10 detik nilai input judul B berubah
     (`doc_update`, lalu `getdoc`), tanpa dialog konflik.
   - c. A dan B membuka form yang sama. Bingkai `doc_viewers` memuat kedua user. B menerima
     `get_user_info_for_viewers` 200.
   - d. A mengunggah lampiran. B menerima dua `docinfo_update`, dan lampiran tampil di sidebar B.
   - e. `afterAll`: hapus File lalu KT Simple lewat API.
4. **`e2e/tests/desk-realtime.spec.ts`** (M1) dipertahankan. Komentar "Server tidak wajib emit" diperbarui.
5. **`e2e-karat.sh`**: cek log `Karat M1:` (H9). `make e2e` dan `ci.sh e2e-oracle` menjalankan project `desk` yang
   sama, jadi tidak perlu project baru.

### 7.4 Unit test yang perlu

- `stub_registry`: aturan 7-9 dengan registri uji (lulus/gagal per gerbang), pengurai tabel pengecualian ADR 0003.
- `karat-difftest`:
  - encoder multipart deterministik dan escape nama berkas;
  - pemecah paket engine.io polling (`\x1e`, ping/pong, `40/<ns>,{…}`, `42/<ns>,[…]`);
  - atribusi log (log palsu dengan offset, baris JSON `tracing`, skenario di atas dan di bawah gerbang);
  - parse body dalam 300 dan 1.100 tingkat;
  - token `<HTTPDATE>`/`ETag`;
  - `fs_check` dengan sumber palsu.
- `karat-doc`: shadow `__json__` (jalur REST v1 create/update), dan uji DB Karat-only untuk L1a-4 dan L1a-21
  (fail-closed + baris log).

## 8. Perkiraan ukuran dan urutan kerja

| Bagian | Produksi | Uji | Skenario/spec |
| --- | --- | --- | --- |
| Harness H1-H11 (Rust + bash) | 1.400-1.800 baris | 600-800 baris | 3 self-test |
| `stub_registry` aturan 7-9 | — | 250-350 baris (uji) | — |
| Fixture v4 (bagian F; B/W dari topik lain) | 1.200-1.800 baris JSON DocType + 250-350 baris Python seed + 150 baris SQL verify | — | — |
| Perbaikan L1a-3 `__json__` | 30-60 baris | 40 baris | 1 |
| Skenario L1-sisa M4 + fixture v4 untuk uji-unit | — | — | ±17 skenario |
| Skenario `desk/limited/*` | — | — | 7 |
| E2E | — | 650-800 baris TS | 3 spec |
| Registri dan dokumen (`docs/stubs.md` 82 baris, ADR 0003, `docs/bench.md`, Gate 2) | — | — | — |
| `scripts/bench.sh` | 120-180 baris | — | — |

Total topik acceptance: sekitar 3.000-4.200 baris (tanpa JSON fixture) dan sekitar 30 skenario/spec. Biaya dominan ada
di harness realtime (H4) dan pemulihan berkas (H3).

Urutan kerja:

1. **Gelombang 1 (fondasi, paralel dengan topik lain)**:
   - H3 (pemulihan berkas) dan perluasan `snapshot.sh`, lebih dulu, karena fixture v4 F4 bergantung padanya;
   - H6, H1, H2, H5 dalam mode laporan, H10 dalam mode laporan;
   - spec E2E ditulis dan dibuktikan lulus terhadap oracle (gagal terhadap Karat sebagai target integrasi);
   - perbaikan L1a-3.
2. **Jendela fixture v4** (satu kali): isi digabung dari semua topik sesudah dokumen riset final. Bila port boot belum
   masuk, termasuk rekam ulang boot.
3. **Gelombang 2-3**: H4 (socket.io polling) setelah topik realtime menetapkan antarmuka emit; skenario `desk/limited/*`
   per topik; skenario L1-sisa dan fixture v4; tulis ulang kolom registri per baris saat topiknya selesai.
4. **Gerbang penutupan**:
   - `KARAT_MILESTONE=M4` dan `KARAT_STUB_GATE=M4` dengan aturan 7-9 tegas;
   - log D-4 tegas (H5, H9);
   - `scripts/bench.sh` dengan build release, lalu `docs/bench.md`;
   - tiga run `ci.sh full` berturut-turut;
   - laporan Gate 2.

## Pertanyaan terbuka

- **Q-A1** (user): tafsir syarat (4) E-15 untuk suite `desk/` yang sengaja memuat 5xx tiruan oracle (2.7). Usul: nol
  501, nol log `Karat M1:`, nol 5xx khusus Karat. 5xx tiruan didaftar di Gate 2. Perlu dituangkan sebagai catatan
  E-15 atau errata baru.
- **Q-A2** (orchestrator): spec E2E yang membuat KT Submittable menulis counter `KTS-` di oracle hidup, lalu
  memulihkannya lewat hapus. Disetujui dengan syarat `afterAll` dan urutan CI sekarang?
- **Q-A3** (user, Gate 2): usulan pengecualian bernama tambahan: keluarga `dateutil` (S-META-09, S-QUERY-05, bersama
  S-DOC-15), `sqlparse.format`, S-QUERY-08(1), S-HTTP-13 (`monitor`, logger, replica), S-HTTP-19 (MCP), dan
  S-WWW-02/04/09 (www Q-W2).
- **Q-A4** (orchestrator): fitur `serde_json/unbounded_depth` untuk harness (5.7).
- **Q-A5** (orchestrator): pemilik `get_submitted_linked_docs`, `search_link`, dan `validate_link_and_fetch` (FR-DESK-3/5)
  bila dokumen topik list tidak mencakupnya.
- **Q-A6** (user): errata FR-DESK-5 (`validate_link` → `validate_link_and_fetch`).
- **Q-A7** (orchestrator): lokasi target build release untuk NFR-2 (disk root ±12 GB) dan jendela pengukuran di host
  bersama.

## Lampiran A. Metode dan berkas sementara

Semua berkas di `/tmp/claude-1001/s/655688306844/scratchpad/m4-plan/acceptance/`:

- `pw/explore.cjs`: alur penuh dua konteks. Hasilnya `pw/oracle-explore.json` (request, bingkai socket.io, error) dan
  tangkapan layar `pw/oracle-*.png`.
- `pw/surfaces.cjs` → `pw/oracle-surfaces.json`: permukaan DocType untuk tiga user.
- `pw/dbg_link.cjs`: struktur dropdown Link.
- `karat/probe.sh`, `karat/probe_ro.sh`: probe metode (3.3).
- `karat/l1probe.sh`: probe L1 (3.6).
- `karat/sio_poll.py`, `karat/sio_dbg.py`: klien socket.io polling.
- `karat/mini_bench.py`: sampel NFR-2.
- `revert_check.py`: verifikasi revert counter di `bench console`, dengan rollback.
- `boot_lim.json`: boot `user_limited`.
- `hitung_stub.py`: skrip lampiran ADR 0003.

## Lampiran B. Pembersihan yang dilakukan

- **Karat pribadi**:
  - proses `karat serve` port 18397 dimatikan (pid 1541299, port bebas);
  - `DROP DATABASE karat_m4r7` (tidak ada `_pristine`) dan `DROP USER 'karat_m4r7'@'%'`;
  - `var/sites-karat_m4r7` dihapus;
  - prefix Redis `karat_m4r7|*` dikosongkan (11 kunci) lewat `flush_karat_redis`.
- **Oracle**: semua dokumen `research-m4-*` buatan riset ini sudah dihapus:
  - KT Ref Doc: 6, termasuk satu sisa run yang terputus (`46du8qh5tv`), dihapus terpisah;
  - File: 4, dihapus lewat dokumen File, jadi berkas di disk ikut terhapus. `public/files` dan `private/files` kosong;
  - KT Validate `cultjk8de5` dan KT Simple `bo5subm8il`.

  Pemeriksaan akhir:
  - 0 KT Ref Doc;
  - 0 File/Comment `research-m4%`;
  - 0 KT Simple/KT Validate/KT Submittable `research-m4%`;
  - `tabSeries` tetap (`''` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7);
  - `kto-admin-4` dan `ktt-shared-1` utuh.

  KT Submittable tidak pernah dibuat di oracle hidup; revert counter hanya diuji di transaksi yang di-rollback. Skrip
  `/tmp/research-m4-revert_check.py` di container dihapus.
- **Efek samping yang tertinggal di oracle** (bukan dokumen buatan langsung; hilang saat `restore_oracle`):
  - baris `tabDeleted Document` untuk KT Ref Doc dan File yang dihapus;
  - Comment `Deleted` (8: 6 KT Ref Doc, 1 KT Simple, 1 KT Validate; `reference_name` NULL). Version dokumen riset tidak
    tersisa;
  - `tabActivity Log` dan `tabSessions` login user uji;
  - `last_login`/`last_ip`.
- Cookie jar sementara dihapus dari scratch.
