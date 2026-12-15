# Serah terima M5 tahap S9 (gelombang 2): Error Log, `log_error`, global search, Settings

S9 mengerjakan Error Log penuh dan global search ([plan.md](plan.md) bagian 3.2 S9, M5-D16, gaps C3/C4/G1/G4,
DEV-37 diperluas): `update_global_search` (antrean Redis `global_search_queue`, `sync_value` bila Redis mati),
`sync_global_search` dan `rebuild_for_doctype` (handler job), pencabutan pagar `guard.rs:check_global_search`,
penulis tunggal `log_error_with` (`utils/error.py:log_error`), snapshot Error Log 5xx (S-HTTP-12) ke
`insert_queue_for_Error Log`, controller Error Log `Ported`, System Settings dan Website Settings `Ported`, dan
endpoint Desk Error Log. Port 19309 (proses kedua 19409), DB `karat_m5s09`, OE 19709/19809/19909.

## Progres

Agen S9 kedua melanjutkan sejak 15 Des 2026 pagi (catatan resume ORCH `effcd34` ditindaklanjuti): perubahan belum
di-commit agen pertama diperiksa, dilengkapi, dan di-commit per butir di bawah; OE `karat-m5-s09-oe-743633` dipakai ulang
(bagian "Lingkungan").

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `0ca2458` |
| **Commit untuk S14 (diumumkan)**: `karat_doc::global_search::update_global_search(ctx, &DocState)` nyata dari `lifecycle::run_post_save_methods` (sesudah `notify_update`, sebelum `save_version`; LPUSH `global_search_queue` sebelum commit, `sync_value` bila Redis tidak terjangkau), pagar `guard.rs:check_global_search` dicabut untuk semua DocType (User, Contact, ToDo, File, Report, DocType biasa dan child); `sync_global_search`, `rebuild_for_doctype`, `sync_value` nyata (handler job didaftarkan bersama endpoint Error Log); `CacheBackend::{lpush, rpop}` (baris owners `8c27693`). OE vs Karat: `write/guard/review_global_search_child` 4/4, isi antrean KT Search Parent/File/Report sama byte (bagian 3) | selesai | `b58bda6` |
| **Error Log `Ported` dan penulis tunggal** (FR-JOB-2, M5-D16 a): `karat_doc::error_log::{LogErrorArgs, log_error_with, deferred_insert, log_error_snapshot, skip_error_log, clear_old_logs}` (`log_error` M4 jadi pembungkus); controller `validate` + `onload` (seen, `db_set update_modified=0`, commit di GET; tidak bila `flags.read_only`); snapshot 5xx/`developer_mode` (S-HTTP-12 dihapus) lewat `karat_http::pipeline::register_error_snapshot` ke `insert_queue_for_Error Log`, `skip_error_log` (AuthenticationError, CSRFTokenError, SecurityException, InReadOnlyMode + turunan), D-4 Karat 501 tidak di-snapshot; `karat_desk::misc::error_log` (`clear_error_logs`, `get_fingerprint_stats` + `Cache-Control` GET, job `sync_global_search`/`rebuild_for_doctype`); DEV-37 diperluas; skenario `read/jobs/error_log_fingerprint` (6/6), `write/jobs/error_log_seen` (10/10), `write/jobs/error_log_insert_limited` (5/5), `write/jobs/error_log_clear` (`reset`, 7/7) OE vs Karat; record antrean 5xx sama kolom dan urutan dengan OE | selesai | `87ece65` |
| `sync_global_search`, `rebuild_for_doctype`, `delete_for_document` (kode di `b58bda6`; handler job terdaftar di `87ece65`; `delete_for_document` sudah ada di `delete.rs` sejak M3). **Skenario `write/global_search/sync`** (baru, `reset`, worker kedua sisi): insert KT Search Parent, `insert_many` gagal di dokumen kedua (dokumen pertama di-rollback, nilai antreannya tetap), `execute_event` SJT `sync_global_search` dengan `db_check` `__global_search` ber-`settle`, hapus (`delete_for_document`); self-check OE lulus dua kali (baris yatim dokumen rollback tersisa di `__global_search`, ditiru). OE vs Karat gagal di langkah 4 (`execute_event` 501, milik S11) sesuai harapan; diserahkan ke jendela G2 (bagian 3) | skenario selesai, verifikasi G2 | (commit ini) |
| **System Settings dan Website Settings `Ported`** (gaps G4, bagian M5 S-DOC-12): `karat_doc::system_settings` (`validate` lengkap, `on_update` = `set_defaults` lewat `set_default` + `set_default_language`, `clear_system_settings_cache`, `update_last_reset_password_date`; DefaultValue `Plain`) dan `karat_doc::website_settings` (`validate_top_bar_items`/`footer_items`, `validate_google_settings`, `validate_redirects` subset aman, `on_update` = `frappe.clear_cache()`); sisa D-4 di baris baru S-HTTP-24 (2FA nyala, snapshot report nyala, `home_page`, regex redirect di luar subset). Skenario `write/file/settings_reset` dan `write/www/login_footer_topbar`: butir berikut | kode selesai | `73dc971` |
| **Skenario `write/file/settings_reset`** (K-G2-7, baru, `reset`) dan `write/www/login_footer_topbar`, `write/jobs/error_log_clear`: self-check OE lulus, OE 19709 vs Karat 19309 lulus 14/14, 4/4, 8/8 dengan `DIFFTEST_MYISAM=gate` (Error Log "Error Attaching File" dan "Workspace Missing" sama kolom termasuk `metadata`). Temuan sampingan, diperbaiki: (a) `file/ops.rs:enforce_public_file_restrictions` kini meniru bug upstream (`except PermissionError` bawaan Python tidak menangkap `frappe.PermissionError`: 403 tanpa pesan, bukan 417); (b) `karat-difftest` `fsrestore.rs` `RESET_SCRIPT` membuka direktori berkas milik pemroses `a+rwx` sesudah ekstrak (OE: gunicorn uid `frappe` gagal 500 menulis `.temp-*` ke direktori host 755). Baris owners ORCH `d10046c`, `f61d526` | selesai | `57e6024` |
| **"Error Attaching File"** (S-DOC-17 dipecah): `file/attach.rs:attach_files_to_document` membuang pesan validasi File (`del message_log[messages:]`) lalu `log_error_with(title "Error Attaching File", reference dokumen)`, simpan tetap berhasil; D-4 dari dalam insert tetap diteruskan. Uji DB `d4_paths::attach_gagal` dibalik (baris owners ORCH `66c3886`). Skenario `write/www/login_footer_topbar` memakainya (`footer_logo` `/files/logo.png` tidak ada; oracle menulis Error Log itu, terlihat sebagai baris `myisam laporan` di run CI `20261214T112128Z`). Komentar `STUB S-DOC-17` di `attach.rs` tinggal tanda sinkron sampai G2 mencabut lokasinya (bagian "Registri") | kode selesai | `9566f0d` |
| **"Workspace Missing" dan tautan dashboard hilang** (S-DESK-05 a): `nav/desktop_page.rs:desktop_page` untuk `page.name` str yang tidak ada = pesan `Workspace <n> not found` tetap di message_log, `log_error_with("Workspace Missing")`, hasil `{}` (`name` bukan str tetap D-4: jalur Single `get_doc_str`); `nav/desk_views.rs:linked_permitted` = chart `clear_last_message` + `log_error(f"Dashboard Chart '{n}' not found or its source DocType is missing")`, card tanpa `clear_last_message`, tautan tidak diizinkan. Uji DB `workspace_missing_menulis_error_log_db`, `dashboard_chart_hilang_menulis_error_log_db` (prefix cache acak, A9); langkah baru di `write/jobs/error_log_clear` (`reset`; OE vs Karat 8/8 di commit berikut) | selesai | `5f60e8a` |
| Skenario dan spec `error-log.spec.ts` | belum | |
| W4 MyISAM bergerbang (paling lambat G2) | belum | |

## 1. Antarmuka nyata

Diisi sesudah commit kode (signature tepat dan padanan upstream).

## 2. Cara uji

## 3. Skenario

## Registri

## Notice

## Upstream map

## Ukuran dibanding plan bagian 8

## Lingkungan
