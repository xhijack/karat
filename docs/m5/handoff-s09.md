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
(bagian "Lingkungan"). Agen S9 ketiga (15 Des 2026 siang, catatan resume ORCH kedua `3722e56` ditindaklanjuti lalu
dihapus) mengerjakan cek akhir di worktree HEAD, membuang berkas sementara, dan membersihkan sumber daya `karat_m5s09*`
(butir terakhir tabel).

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `0ca2458` |
| **Commit untuk S14 (diumumkan)**: `karat_doc::global_search::update_global_search(ctx, &DocState)` nyata dari `lifecycle::run_post_save_methods` (sesudah `notify_update`, sebelum `save_version`; LPUSH `global_search_queue` sebelum commit, `sync_value` bila Redis tidak terjangkau), pagar `guard.rs:check_global_search` dicabut untuk semua DocType (User, Contact, ToDo, File, Report, DocType biasa dan child); `sync_global_search`, `rebuild_for_doctype`, `sync_value` nyata (handler job didaftarkan bersama endpoint Error Log); `CacheBackend::{lpush, rpop}` (baris owners `8c27693`). OE vs Karat: `write/guard/review_global_search_child` 4/4, isi antrean KT Search Parent/File/Report sama byte (bagian 3) | selesai | `b58bda6` |
| **Error Log `Ported` dan penulis tunggal** (FR-JOB-2, M5-D16 a): `karat_doc::error_log::{LogErrorArgs, log_error_with, deferred_insert, log_error_snapshot, skip_error_log, clear_old_logs}` (`log_error` M4 jadi pembungkus); controller `validate` + `onload` (seen, `db_set update_modified=0`, commit di GET; tidak bila `flags.read_only`); snapshot 5xx/`developer_mode` (S-HTTP-12 dihapus) lewat `karat_http::pipeline::register_error_snapshot` ke `insert_queue_for_Error Log`, `skip_error_log` (AuthenticationError, CSRFTokenError, SecurityException, InReadOnlyMode + turunan), D-4 Karat 501 tidak di-snapshot; `karat_desk::misc::error_log` (`clear_error_logs`, `get_fingerprint_stats` + `Cache-Control` GET, job `sync_global_search`/`rebuild_for_doctype`); DEV-37 diperluas; skenario `read/jobs/error_log_fingerprint` (6/6), `write/jobs/error_log_seen` (10/10), `write/jobs/error_log_insert_limited` (5/5), `write/jobs/error_log_clear` (`reset`, 7/7) OE vs Karat; record antrean 5xx sama kolom dan urutan dengan OE | selesai | `87ece65` |
| `sync_global_search`, `rebuild_for_doctype`, `delete_for_document` (kode di `b58bda6`; handler job terdaftar di `87ece65`; `delete_for_document` sudah ada di `delete.rs` sejak M3). **Skenario `write/global_search/sync`** (baru, `reset`, worker kedua sisi): insert KT Search Parent, `insert_many` gagal di dokumen kedua (dokumen pertama di-rollback, nilai antreannya tetap), `execute_event` SJT `sync_global_search` dengan `db_check` `__global_search` ber-`settle`, hapus (`delete_for_document`); self-check OE lulus dua kali (baris yatim dokumen rollback tersisa di `__global_search`, ditiru). OE vs Karat gagal di langkah 4 (`execute_event` 501, milik S11) sesuai harapan; diserahkan ke jendela G2 (bagian 3) | skenario selesai, verifikasi G2 | `5bbbe9d` |
| **System Settings dan Website Settings `Ported`** (gaps G4, bagian M5 S-DOC-12): `karat_doc::system_settings` (`validate` lengkap, `on_update` = `set_defaults` lewat `set_default` + `set_default_language`, `clear_system_settings_cache`, `update_last_reset_password_date`; DefaultValue `Plain`) dan `karat_doc::website_settings` (`validate_top_bar_items`/`footer_items`, `validate_google_settings`, `validate_redirects` subset aman, `on_update` = `frappe.clear_cache()`); sisa D-4 di baris baru S-HTTP-24 (2FA nyala, snapshot report nyala, `home_page`, regex redirect di luar subset). Skenario `write/file/settings_reset` dan `write/www/login_footer_topbar`: butir berikut | kode selesai | `73dc971` |
| **Skenario `write/file/settings_reset`** (K-G2-7, baru, `reset`) dan `write/www/login_footer_topbar`, `write/jobs/error_log_clear`: self-check OE lulus, OE 19709 vs Karat 19309 lulus 14/14, 4/4, 8/8 dengan `DIFFTEST_MYISAM=gate` (Error Log "Error Attaching File" dan "Workspace Missing" sama kolom termasuk `metadata`). Temuan sampingan, diperbaiki: (a) `file/ops.rs:enforce_public_file_restrictions` kini meniru bug upstream (`except PermissionError` bawaan Python tidak menangkap `frappe.PermissionError`: 403 tanpa pesan, bukan 417); (b) `karat-difftest` `fsrestore.rs` `RESET_SCRIPT` membuka direktori berkas milik pemroses `a+rwx` sesudah ekstrak (OE: gunicorn uid `frappe` gagal 500 menulis `.temp-*` ke direktori host 755). Baris owners ORCH `d10046c`, `f61d526` | selesai | `57e6024` |
| **"Error Attaching File"** (S-DOC-17 dipecah): `file/attach.rs:attach_files_to_document` membuang pesan validasi File (`del message_log[messages:]`) lalu `log_error_with(title "Error Attaching File", reference dokumen)`, simpan tetap berhasil; D-4 dari dalam insert tetap diteruskan. Uji DB `d4_paths::attach_gagal` dibalik (baris owners ORCH `66c3886`). Skenario `write/www/login_footer_topbar` memakainya (`footer_logo` `/files/logo.png` tidak ada; oracle menulis Error Log itu, terlihat sebagai baris `myisam laporan` di run CI `20261214T112128Z`). Komentar `STUB S-DOC-17` di `attach.rs` tinggal tanda sinkron sampai G2 mencabut lokasinya (bagian "Registri") | kode selesai | `9566f0d` |
| **"Workspace Missing" dan tautan dashboard hilang** (S-DESK-05 a): `nav/desktop_page.rs:desktop_page` untuk `page.name` str yang tidak ada = pesan `Workspace <n> not found` tetap di message_log, `log_error_with("Workspace Missing")`, hasil `{}` (`name` bukan str tetap D-4: jalur Single `get_doc_str`); `nav/desk_views.rs:linked_permitted` = chart `clear_last_message` + `log_error(f"Dashboard Chart '{n}' not found or its source DocType is missing")`, card tanpa `clear_last_message`, tautan tidak diizinkan. Uji DB `workspace_missing_menulis_error_log_db`, `dashboard_chart_hilang_menulis_error_log_db` (prefix cache acak, A9); langkah baru di `write/jobs/error_log_clear` (`reset`; OE vs Karat 8/8 di commit berikut) | selesai | `5f60e8a` |
| **Spec `e2e/tests/error-log.spec.ts`** (`@M5`): dua Error Log `e2e-` ber-fingerprint sama lewat API, daftar ber-filter fingerprint "Not Seen", form (onload seen, panel statistik Occurrences 2/First Seen/Last Seen/linimasa), "Show Similar Errors" -> a "Seen", b "Not Seen"; pembersihan Error Log dan (oracle) Deleted Document. Lulus `TARGET=oracle E2E_TARGET_KIND=oe` (OE 19709) dan `TARGET=karat` (Karat 19309), lewat konfigurasi Playwright sementara karena proyek `desk` hanya memuat `desk-*.spec.ts`: **permintaan ke S24/ORCH** menambah proyek (mis. `{ name: "m5", testMatch: /error-log\.spec\.ts/ }`) di `e2e/playwright.config.ts`. Di OE, galat konsol "Error connecting to socket.io" diizinkan (socket.io OE tidak satu origin), oracle hidup dan Karat tidak. Ikut: `write/www/login_footer_topbar` kini memulihkan footer/top bar di langkah akhir (runner tidak me-reset sesudah skenario reset; spec Desk sesudahnya sempat memuat `/files/logo.png` 500 di OE), OE vs Karat 5/5 | selesai | `91a7253` |
| **W4 MyISAM dibalik ke bergerbang** (M5-D3, plan G2 "W4 MyISAM dibalik (S9)"): `dbdiff::MyisamMode` bawaan `Gate`, `DIFFTEST_MYISAM=report` tetap sebagai jalan kembali (baris owners ORCH `21a16d7`); paragraf W4 `docs/difftest.md`. Bukti: semua 209 skenario `write/` OE vs Karat dalam mode laporan (15 Des 09.04-10.27 WIB): 191 lulus; baris `myisam laporan` hanya dari `write/bulk/submit_error_log` (sisi OE tidak menjalankan langkah realtime: runner mengirim handshake socket.io ke `DIFFTEST_ORACLE_URL`, bukan ke socket.io OE, jadi 404/500; di run CI G1 oracle hidup skenario ini 0 baris) dan `write/global_search/sync` (`milestone: M5`, menunggu `execute_event` S11). Satu-satunya selisih MyISAM run CI G1 (`write/www/login_footer_topbar`) lulus OE vs Karat dengan bawaan baru. 18 skenario gagal di run itu karena artefak OE (realtime 6, `write/harness/ddl_*` 3, `review_dnr_sanitize_column_upper` U3 S23, `review_email_recursion*` 500 oracle vs 417, `settle_job_karat` S10, `review_global_search_child` antrean job OE belum idle, lalu lulus diulang) atau akibat `settings_reset` yang dulu tidak memulihkan setelan unggah (`zip_limits`, `zip_unzip`, lalu lulus diulang sesudah langkah pemulihan ditambahkan) | selesai | `07ccfb3` |
| **Cek akhir dan pembersihan** (agen S9 ketiga, 15 Des siang): `make check` di worktree HEAD `1d524d1` (`target/wt-s09` dengan target dir sendiri, karena working tree utama memuat perubahan belum di-commit tahap lain) hijau: fmt, clippy `-D warnings` (dua peringatan manifest `unused dependency` milik tahap lain, tidak menggagalkan: `rpassword` di karat-cli, `fancy-regex` di karat-desk), `cargo test --workspace` 1713 lulus 0 gagal; `cargo deny check` ok; `KARAT_STUB_GATE=M4 stub_registry` 13 lulus; uji DB bagian 2 dengan `KARAT_TEST_SITES=var/sites-karat_m5s09` lulus (karat-doc 15, `d4_paths::attach_gagal` 1, `nav::desktop_page` 3, karat-difftest `fsrestore`/`dbdiff::` 31). Perbaikan uji: `global_search::tests::disable_global_search_tidak_mengantre_db` kini membuang kunci prefix acaknya sebelum assert (sebelumnya setiap run, juga oleh agen lain yang menjalankan uji karat-doc, meninggalkan `defaults::__default` dan `defaults::Administrator` di Redis Karat bersama; 12 kunci sisa `karat_test_s09_*` dihapus; A9, K-M5-9); sesudahnya 8 run berturut-turut 0 kunci sisa. Berkas tak terlacak `e2e/playwright.s09-tmp.config.ts` dibuang (resep di bagian 2). Permintaan baru di bagian 3: langkah selisih antrean Redis (S3b/G2) dan verifikasi W4 `write/bulk/submit_error_log` (G2). Pembersihan: bagian "Lingkungan" | selesai | (commit ini) |

## 1. Antarmuka nyata

Semua aditif terhadap [interfaces.md](interfaces.md) bagian 10 (signature terkunci `log_error_with`, `LogErrorArgs`,
`update_global_search` tidak berubah). Permintaan ke ORCH/G2: catat tambahan di bawah saat mencocokkan HEAD.

| Antarmuka | Path:fungsi | Upstream |
| --- | --- | --- |
| `update_global_search(ctx, &DocState)`, `global_search_value(&DocState) -> Option<Json>`, `get_global_search_fields(&DocMeta)`, `get_formatted_value`, `disabled(&Ctx)`, `QUEUE = "global_search_queue"` | `crates/karat-doc/src/global_search.rs` | `utils/global_search.py:update_global_search` 244-288, `get_formatted_value` 291-335 |
| `sync_value_in_queue(ctx, &Json)` (LPUSH; `CacheError::Connection` -> `sync_value`), `sync_value(ctx, &Json)` (`INSERT ... ON DUPLICATE KEY UPDATE`), `sync_global_search(ctx) -> usize`, `rebuild_for_doctype(ctx, doctype)` | idem | `sync_value_in_queue` 444-451, `sync_value` 454-496, `sync_global_search` 373-410, `rebuild_for_doctype` 67-153 |
| `CacheBackend::{lpush, rpop}`, `SiteCache::{lpush_raw, rpop_raw}` | `crates/karat-core/src/cache.rs`, `crates/karat-db/src/cache/backend.rs` | `frappe.cache.lpush/rpop` |
| `LogErrorArgs { title, message, reference_doctype, reference_name, defer_insert, exc }`, `log_error_with(ctx, args) -> Option<String>` (nama Error Log; `None` bila ditunda), `deferred_insert(ctx, &mut DocState)`, `log_error_snapshot(ctx, &FrappeError)`, `skip_error_log(ExcType) -> bool`, `clear_old_logs(ctx, days) -> u64`, `log_error(ctx, title, err)` (pembungkus M4), `QUEUE = "insert_queue_for_Error Log"` | `crates/karat-doc/src/error_log.rs` | `utils/error.py:log_error` 36-104, `log_error_snapshot` 163-174, `model/document.py:Document.deferred_insert`, `frappe/exceptions.py` `skip_error_log`, `error_log.py:clear_old_logs` |
| Controller Error Log `Ported` (`validate`, `onload`) | `crates/karat-doc/src/error_log.rs:ErrorLogController` | `core/doctype/error_log/error_log.py:ErrorLog` |
| `ErrorSnapshotFn`, `register_error_snapshot(f)` (dipanggil `karat_desk::misc::error_log::register`), snapshot di `handle_exception` untuk status >= 500 atau `developer_mode` | `crates/karat-http/src/pipeline.rs` | `app.py:handle_exception` 431-432 |
| Method `frappe.core.doctype.error_log.error_log.{clear_error_logs, get_fingerprint_stats}`, job `frappe.utils.global_search.{sync_global_search, rebuild_for_doctype}` (`SYNC_GLOBAL_SEARCH`, `REBUILD_FOR_DOCTYPE`) | `crates/karat-desk/src/misc/error_log.rs:register` | `error_log.py`, `utils/global_search.py` |
| Controller System Settings `Ported` (`validate`, `on_update`), `set_default(ctx, key, &Value)` (`__default`), DefaultValue `Plain` | `crates/karat-doc/src/system_settings.rs` | `system_settings.py:SystemSettings`, `defaults.py:set_default`/`add_default` |
| Controller Website Settings `Ported` (`validate`, `on_update`) | `crates/karat-doc/src/website_settings.rs` | `website_settings.py:WebsiteSettings` |
| "Error Attaching File" | `crates/karat-doc/src/file/attach.rs:attach_files_to_document` | `core/doctype/file/utils.py:attach_files_to_document` 339-405 |
| "Workspace Missing"; tautan dashboard hilang | `crates/karat-desk/src/nav/desktop_page.rs:desktop_page`, `nav/desk_views.rs:linked_permitted` | `desk/desktop.py:get_desktop_page` 367-395, `dashboard.py:get_permitted_charts`/`get_permitted_cards` |
| `enforce_public_file_restrictions` meniru bug upstream (403 tanpa pesan) | `crates/karat-doc/src/file/ops.rs` | `core/doctype/file/file.py:File.enforce_public_file_restrictions` 243-250 |
| `RESET_SCRIPT` membuka direktori berkas `a+rwx` sesudah ekstrak | `crates/karat-difftest/src/fsrestore.rs` | harness (OE M5-D18) |

Pemakaian untuk tahap berikutnya:

- **S10/S11/S17/S20**: tulis Error Log lewat `log_error_with` (bukan insert langsung); job gagal memakai metadata
  `background_job` otomatis bila `Ctx::job()` terisi. Snapshot 5xx sudah terpasang di pipeline (antrean Redis
  `insert_queue_for_Error Log`, ke DB hanya lewat job `save_to_db`: penyedia `save_to_db` milik S11/S20).
- **S14/S16/S17**: dokumen ber-field `in_global_search` otomatis antre lewat `lifecycle::run_post_save_methods`; S16
  (Customize Form) memanggil job `rebuild_for_doctype` lewat `ctx.enqueue` (`REBUILD_FOR_DOCTYPE`, antrean `long`).
- **S11 (`execute_event`) dan S20 (scheduler)**: handler `sync_global_search` sudah terdaftar (`SYNC_GLOBAL_SEARCH`);
  skenario `write/global_search/sync` menunggu `execute_event`.
- **S23 (regex Python U3)**: baris S-HTTP-24 (d) (`website_settings.rs:validate_redirects`, subset pola) dihapus/
  dipersempit bersama S-WWW-09.

## 2. Cara uji

DB pribadi `karat_m5s09` (`FORCE=1 KARAT_DB=karat_m5s09 KARAT_SITES_DIR=var/sites-karat_m5s09 scripts/karat-env.sh`),
lalu dengan `KARAT_TEST_SITES=$PWD/var/sites-karat_m5s09`:

- `cargo test -p karat-doc --lib` (termasuk `error_log::tests::{metadata_job_dan_fingerprint,
  snapshot_5xx_ke_antrean_redis_db, log_error_membersihkan_notification_count_db}`,
  `global_search::tests::{update_global_search_antre_sebelum_commit_db, disable_global_search_tidak_mengantre_db}`,
  `website_settings::tests::pola_redirect_aman`, `system_settings::tests::cint_nilai_dokumen`).
- `cargo test -p karat-doc --test d4_paths -- attach_gagal`.
- `cargo test -p karat-desk --lib nav::desktop_page` (`workspace_missing_menulis_error_log_db`,
  `dashboard_chart_hilang_menulis_error_log_db`; prefix cache acak per uji, A9).
- `cargo test -p karat-difftest --lib fsrestore` (`sisi_lokal_direktori_berkas_terbuka`).
- Skenario OE (prosedur `handoff-s02.md` "Prosedur OE terbukti"; OE s09 butuh `worker` dan `socketio`, dan
  `DIFFTEST_ORACLE_SOCKETIO=http://127.0.0.1:19909` di env runner): self-check `DIFFTEST_RESET=all
  DIFFTEST_PRISTINE_DB=karat_m5s09_pristine DIFFTEST_ADMIN_DB=mysql://root:karat-oracle@127.0.0.1:3320
  DIFFTEST_KARAT_SITES=var/sites-karat_m5s09 karat-difftest --self-check --only-exact <skenario>`; OE vs Karat tambah
  `DIFFTEST_KARAT_URL=http://127.0.0.1:19309 DIFFTEST_KARAT_DB=mysql://root:karat-oracle@127.0.0.1:3320/karat_m5s09`
  (Karat pribadi: `karat serve --bind 127.0.0.1:19309` + `karat worker` dengan `KARAT_SITES=var/sites-karat_m5s09`).
  Untuk `write/www/login_footer_topbar` samakan `socketio_port` di `var/sites-karat_m5s09/common_site_config.json`
  dengan port socket.io OE (19909), karena `/login` merender `window.socketio_port` (artefak OE, bukan selisih).
- `DIFFTEST_MYISAM=gate` untuk membandingkan tabel MyISAM (`tabError Log`, `__global_search`, `tabData Import Log`).
  Sejak `07ccfb3` itu bawaan; `DIFFTEST_MYISAM=report` hanya jalan kembali.
- Spec `e2e/tests/error-log.spec.ts`: sampai S24 menambah proyek di `e2e/playwright.config.ts`, pakai konfigurasi
  sementara tak terlacak di `e2e/` yang dibuang sesudah dipakai (berkas `e2e/playwright.s09-tmp.config.ts` agen kedua
  sudah dibuang, tidak pernah di-commit), mis.
  `import base from "./playwright.config"; import { defineConfig } from "@playwright/test"; export default
  defineConfig({ ...base, projects: [{ name: "s09-error-log", testMatch: /error-log\.spec\.ts/ }] });`, lalu
  `npx playwright test -c <berkas>` dengan `TARGET=karat` (Karat pribadi) atau `TARGET=oracle E2E_TARGET_KIND=oe
  ORACLE_URL=http://oracle.localhost:<197NN>` (baris export `oracle-sandbox.sh serve`, slot `playwright` lewat
  `scripts/res-lock.sh`).

## 3. Skenario

| Skenario | Isolasi | Status |
| --- | --- | --- |
| `write/guard/review_global_search_child` (sudah ada) | shared | OE vs Karat 4/4 (`b58bda6`), isi antrean sama byte |
| `read/jobs/error_log_fingerprint` (baru) | shared, baca | OE vs Karat 6/6 (`87ece65`) |
| `write/jobs/error_log_seen` (baru) | shared (OE/jendela) | OE vs Karat 10/10 (`87ece65`) |
| `write/jobs/error_log_insert_limited` (baru) | shared | OE vs Karat 5/5 (`87ece65`) |
| `write/jobs/error_log_clear` (baru; langkah "Workspace Missing" `5f60e8a`) | **reset** | self-check OE lulus; OE vs Karat 8/8 (`DIFFTEST_MYISAM=gate`) |
| `write/file/settings_reset` (baru, K-G2-7) | **reset** | self-check OE lulus; OE vs Karat 15/15 (bawaan `gate`, langkah akhir memulihkan setelan unggah); sebelum `73dc971` gagal di langkah 3 (D-4 simpan System Settings) |
| `write/www/login_footer_topbar` (sudah ada) | **reset** | self-check OE lulus; OE vs Karat 5/5 (bawaan `gate`, `socketio_port` disamakan, langkah akhir memulihkan footer/top bar); Error Log "Error Attaching File" sama kolom |
| `write/global_search/sync` (baru) | **reset**, worker kedua sisi | self-check OE lulus 2x; OE vs Karat gagal di langkah 4 (`execute_event` 501, S11) sesuai harapan |
| `e2e/tests/error-log.spec.ts` (baru, `@M5`) | Playwright | lulus OE dan Karat (lihat Progres); butuh proyek Playwright (S24) |

**Daftar untuk jendela G2** (oracle hidup vs Karat; semua sudah lulus self-check OE): `write/jobs/error_log_clear`,
`write/file/settings_reset`, `write/www/login_footer_topbar`, `write/global_search/sync` (sesudah S11 `execute_event`;
worker di kedua sisi), `write/jobs/error_log_seen`. Prosedur: jendela `G2-wave2` (plan 3.3), `scripts/difftest.sh` dengan
`DIFFTEST_RESET=all --only-exact <skenario>`; bandingkan juga dengan `DIFFTEST_MYISAM=gate`.

**Verifikasi W4 bergerbang di G2** (syarat selesai S9 "skenario M3/M4 yang menulis Error Log tetap lulus dengan aturan
DEV-37"): `write/bulk/submit_error_log` (M4, `reset`) belum lulus OE vs Karat dengan bawaan `gate` di tingkat tahap
karena artefak OE (langkah realtime sisi OE tidak jalan, bagian Progres baris W4); di run CI G1 oracle hidup skenario itu
0 baris `myisam laporan`. Agen G2 menjalankannya di jendela bersama seluruh `write/` (bawaan `gate`, tanpa
`DIFFTEST_MYISAM=report`); selisih MyISAM baru = isu pemilik S9 (plan bagian 10, risiko "Penutupan celah MyISAM"), bukan
pelonggaran.

**Permintaan ke S3b (pemilik `runner.rs`/`scenario.rs` gel. 2) atau G2: langkah selisih antrean Redis.** Syarat selesai
S9 "skenario 5xx memeriksa antrean Redis `insert_queue_for_Error Log`, bukan `tabError Log`" (plan 3.2 S9) dan catatan
ORCH "membandingkan SELISIH antrean, bukan isi absolut" belum bisa diotomasi di skenario karena runner tidak punya langkah
baca Redis. Yang sudah ada: `write/jobs/error_log_insert_limited` langkah 4 memeriksa `tabError Log` tetap kosong sesudah
5xx (OE vs Karat 5/5); uji Karat `error_log::tests::snapshot_5xx_ke_antrean_redis_db` (prefix cache acak, jadi jumlah =
selisih) memeriksa satu record berkolom upstream dan `skip_error_log`; record antrean OE vs Karat dibandingkan manual di
`87ece65` (kolom dan urutan sama). Usulan bentuk: field langkah `redis_check: [{ key: "insert_queue_for_Error Log",
delta: same }]` (atau `delta: 1`); runner membaca `LLEN <db_name>|<key>` sebelum dan sesudah langkah per sisi (oracle:
`frappe.cache.rpush` ke `f"{db_name}|{key}"`, `utils/redis_wrapper.py:RedisWrapper.make_key` 60-70 dan
`deferred_insert.py:deferred_insert` 15-25; OE satu Redis 198NN untuk cache/queue lewat `DIFFTEST_ORACLE_REDIS`, oracle
hidup `redis-cache` lewat `docker compose exec`; Karat 127.0.0.1:6320 prefix DB-nya), membandingkan selisihnya, dan
hanya memakai perintah baca (`LLEN`, `EVAL_RO`) seperti `oracle_jobs.rs`. Scheduler oracle mati (`enable_scheduler` 0,
`save_to_db` di `hooks.py:292` tidak jalan), jadi selisih stabil. Sesudah langkah itu ada, S9 (atau pemilik skenario
saat itu) menambah `redis_check` ke langkah 4 `error_log_insert_limited` dan menghapus kalimat "runner belum punya langkah
baca Redis" di komentarnya.

## Registri

Baris milik S9 yang diubah langsung: **S-HTTP-12** dihapus (`87ece65`, status ADR 0003); **S-HTTP-24** baru
(`73dc971`, alokasi cadangan plan 4.2: sisa D-4 System/Website Settings).

Baris multi-tahap (agen gerbang menerapkan, M5-D22 a):

- **S-DOC-08**: Lokasi buang `crates/karat-doc/src/guard.rs:check_global_search` (fungsi dihapus `b58bda6`). Teks: buang
  "atau field `in_global_search`/`show_name_in_global_search` (induk maupun DocType child ...)" dan kalimat "Diam (M4 S10,
  S9): File ... dan Report ... disimpan tanpa `update_global_search` ...": global search nyata sejak M5 S9
  (`karat_doc::global_search`, M5-D16 b), jadi kelas menjadi `D-4` (bukan `D-4+diam`). Jangkar User Type non-standar
  (plan bagian 6 baris S-DOC-08, aturan 7b): usulan S9 = M6 `SPEC.md:412` (DocType bawaan di luar tabel controller M5,
  sama dengan jangkar "Controller M6" S-DOC-12); keputusan gerbang.
- **S-DOC-12**: teks: System Settings dan Website Settings `Ported` (M5 S9, gaps G4; sisa D-4 di S-HTTP-24), DefaultValue
  `Plain`; Error Log `Ported` (bukan lagi `Internal`).
- **S-DOC-17**: Lokasi buang `crates/karat-doc/src/file/attach.rs:attach_files_to_document`; teks buang
  "`attach_files_to_document` yang insert File-nya gagal (... `log_error("Error Attaching File")` ...) dijawab D-4"
  (nyata sejak `9566f0d`); sisa Attachment Queue (`unlink_deleted_document`) dengan jangkar M6 `SPEC.md:412` (U4 b).
  Sesudah diterapkan, komentar tanda sinkron `STUB S-DOC-17` di `attach.rs` (Err branch) dihapus (pemilik hunk S9 atau
  agen gerbang).
- **S-DESK-05**: Lokasi buang `crates/karat-desk/src/nav/desk_views.rs:linked_permitted`; teks (a) dipersempit:
  "workspace yang tidak ada" dan "tautan Dashboard Chart/Number Card yang hilang" nyata sejak `5f60e8a`; sisa (a) =
  `page.name` bukan str (`get_cached_doc("Workspace", None)` memuat "Workspace" lewat jalur Single), usulan jangkar M7
  (hardening `SPEC.md:577`, tepi tipe argumen). Sesudah diterapkan, komentar tanda sinkron `STUB S-DESK-05` di
  `linked_permitted` dihapus.
- **S-HTTP-02**: `frappe.core.doctype.error_log.error_log.{clear_error_logs, get_fingerprint_stats}` keluar dari daftar
  method 501 (bila disebut).
- **DEV-37** (baris S9, `87ece65`): sudah diperluas (fingerprint md5 gaya Karat, metadata `background_job`, record 5xx).

## Notice

Tidak ada pustaka pihak ketiga baru; semua logika port dari frappe (MIT, sudah tercantum di `THIRD_PARTY_NOTICES.md`).
Crate `regex` (sudah ada di `docs/deps.md`) dipakai `website_settings.rs` untuk memeriksa subset pola redirect.

## Upstream map

| Upstream | Karat |
| --- | --- |
| `frappe/utils/global_search.py:update_global_search`, `get_formatted_value`, `sync_value_in_queue`, `sync_value`, `sync_global_search`, `rebuild_for_doctype` | `karat_doc::global_search` |
| `frappe/model/delete_doc.py:delete_doc` -> `delete_for_document` | `karat_doc::delete` (sejak M3) |
| `frappe/utils/error.py:log_error`, `log_error_snapshot`, `get_error_metadata` | `karat_doc::error_log::{log_error_with, log_error_snapshot, metadata}` |
| `frappe/model/document.py:Document.deferred_insert` | `karat_doc::error_log::deferred_insert` |
| `frappe/app.py:handle_exception` (snapshot 5xx) | `karat_http::pipeline::{register_error_snapshot, error_snapshot}` |
| `frappe/core/doctype/error_log/error_log.py:ErrorLog.validate`, `onload`, `clear_old_logs`, `clear_error_logs`, `get_fingerprint_stats` | `karat_doc::error_log`, `karat_desk::misc::error_log` |
| `frappe/core/doctype/system_settings/system_settings.py:SystemSettings` | `karat_doc::system_settings` |
| `frappe/defaults.py:set_default`, `add_default`; `frappe/cache_manager.py:clear_defaults_cache` | `karat_doc::system_settings::set_default` |
| `frappe/website/doctype/website_settings/website_settings.py:WebsiteSettings` | `karat_doc::website_settings` |
| `frappe/core/doctype/file/utils.py:attach_files_to_document` (cabang `except Exception`) | `karat_doc::file::attach::attach_files_to_document` |
| `frappe/desk/desktop.py:get_desktop_page` (`except DoesNotExistError`) | `karat_desk::nav::desktop_page::desktop_page` |
| `frappe/desk/doctype/dashboard/dashboard.py:get_permitted_charts`, `get_permitted_cards` | `karat_desk::nav::desk_views::linked_permitted` |

## Ukuran dibanding plan bagian 8

Plan: kode 1.200-1.800, uji 600-800, ±8 skenario + 1 spec. Nyata (commit S9 M5): kode produksi ±1.900 baris
(`error_log.rs` 423, `global_search.rs` 545, `system_settings.rs` 428, `website_settings.rs` 182,
`misc/error_log.rs` 145, hunk lain ±170), uji ±870 baris (modul uji lima berkas itu, `desktop_page.rs`, `d4_paths.rs`,
`fsrestore.rs`), 8 skenario (6 baru, 2 diubah) + 1 spec. Sedikit di atas plan karena System Settings `validate` lengkap
dan uji DB prefix acak (A9).

## Lingkungan

- Agen S9 kedua (15 Des 2026): OE `karat-m5-s09-oe-743633` milik agen pertama masih hidup tanpa slot (slot `oe` sudah
  lepas, kedua slot dipegang S14/S15), jadi diturunkan (`oracle-sandbox.sh down`, DB `karat_m5s09_oe` disimpan) dan
  loop heartbeat lama dihentikan (`hb.stop`); lalu `serve` ulang menunggu slot (OE `karat-m5-s09-oe-3007389`, slot
  `OE-s09`).
- Commit ORCH `f61d526` (baris owners `file/ops.rs` S9) ikut membawa dua baris owners S14 (`notification_info`) dan
  sidik kasus 9 S14 28 -> 30 yang sedang ditulis agen lain di working tree pada saat yang sama (berkas dibaca dari
  working tree). Isi commit konsisten (uji `commit-own-test.sh` 495 lulus); S14 sudah meng-commit kerjanya sesudahnya
  (`37a4fc6`). Pelajaran: commit berkas bersama ORCH lewat `--patch` meski berkas tampak bersih.
- Agen S9 ketiga (15 Des 2026 siang): tidak ada proses, OE, maupun slot S9 yang tersisa (DB `karat_m5s09_oe` sudah
  tidak ada). Container `jolly_goldwasser` (image `karat-oracle:v16.63.1`, `--rm`, network none, `python -I -` dari
  stdin, CPU ±99% sejak 09.32 WIB) bukan milik S9 (S9 tidak memakai generator CPython) dan tidak disentuh; dicatat untuk
  ORCH. Kedua slot `oe` dipegang S3b dan S13 dan `MemAvailable` di ambang 3 GiB, jadi tidak ada OE baru: verifikasi tulis
  lanjutan diserahkan ke jendela G2 (bagian 3). Pembersihan selesai: `DROP DATABASE` `karat_m5s09` dan
  `karat_m5s09_pristine`, `DROP USER` `karat_m5s09@'%'` (`@'10.0.2.1'` tidak ada), `rm -rf var/sites-karat_m5s09`,
  `flush_karat_redis karat_m5s09` (8 kunci), kunci uji `karat_test_s09_*` (12), worktree `target/wt-s09` (symlink
  `var`/`reference` dibuang dulu) beserta `target/wt-s09-target`. **Ditolak izin sesi**: `rm -rf` scratch `m5-s09`
  (±170 MB di disk root: salinan binary `bin/karat` 116 MB dan `bin/karat-difftest` 60 MB milik agen kedua, log Karat,
  patch, pesan commit; proses `karat.pid`/`hb.pid` di dalamnya sudah mati). Tindakan manual user atau ORCH: hapus
  direktori scratch `m5-s09` itu.
