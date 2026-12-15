# Serah terima M5 tahap S9 (gelombang 2): Error Log, `log_error`, global search, Settings

S9 mengerjakan Error Log penuh dan global search ([plan.md](plan.md) bagian 3.2 S9, M5-D16, gaps C3/C4/G1/G4,
DEV-37 diperluas): `update_global_search` (antrean Redis `global_search_queue`, `sync_value` bila Redis mati),
`sync_global_search` dan `rebuild_for_doctype` (handler job), pencabutan pagar `guard.rs:check_global_search`,
penulis tunggal `log_error_with` (`utils/error.py:log_error`), snapshot Error Log 5xx (S-HTTP-12) ke
`insert_queue_for_Error Log`, controller Error Log `Ported`, System Settings dan Website Settings `Ported`, dan
endpoint Desk Error Log. Port 19309 (proses kedua 19409), DB `karat_m5s09`, OE 19709/19809/19909.

## Progres

> **Catatan resume ORCH (15 Des 2026, untuk agen S9 berikutnya; hapus sesudah ditindaklanjuti).** Agen S9 sebelumnya
> terpotong batas pemakaian sekitar 21.50 WIB 14 Des; workflow gelombang 2 dilanjutkan dan semua tahap yang belum
> selesai berjalan lagi bersamaan. Commit S9 sejauh ini: `0ca2458`, `b58bda6`, `87ece65` (ditambah ORCH `8c27693`,
> `e2287bb`). Perubahan **belum di-commit** milik S9 dari agen sebelumnya (belum diverifikasi, periksa dulu apakah utuh
> dan lulus uji): `crates/karat-doc/src/system_settings.rs` dan `website_settings.rs` (baru), dua baris register di
> `crates/karat-doc/src/controller.rs`, baris `pub mod system_settings;`/`pub mod website_settings;` di
> `crates/karat-doc/src/lib.rs` (berkas yang sama memuat `pub mod todo;` milik S14 yang juga belum di-commit: pakai
> `--patch`), `crates/karat-doc/src/file/attach.rs`, dan baris `S-HTTP-24` di `docs/stubs.md`. Proses `karat serve`
> sisa sudah dihentikan ORCH. OE `karat-m5-s09-oe-743633` (port 19709/19809/19909, DB `karat_m5s09_oe`) masih hidup
> dengan loop heartbeat dari scratch `m5-s09/` (berhenti dengan membuat berkas `hb.stop` di direktori itu): pakai
> ulang atau turunkan menurut prosedur `handoff-s02.md`. Disk `/home` sekitar 39 GB bebas dan satu `CARGO_TARGET_DIR`
> tahap memakan 6-10 GB: buat target dir baru hanya bila sesudahnya masih >= 20 GB bebas, selain itu pakai
> `target/debug` bersama; hapus target dir pribadi di pembersihan.

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `0ca2458` |
| **Commit untuk S14 (diumumkan)**: `karat_doc::global_search::update_global_search(ctx, &DocState)` nyata dari `lifecycle::run_post_save_methods` (sesudah `notify_update`, sebelum `save_version`; LPUSH `global_search_queue` sebelum commit, `sync_value` bila Redis tidak terjangkau), pagar `guard.rs:check_global_search` dicabut untuk semua DocType (User, Contact, ToDo, File, Report, DocType biasa dan child); `sync_global_search`, `rebuild_for_doctype`, `sync_value` nyata (handler job didaftarkan bersama endpoint Error Log); `CacheBackend::{lpush, rpop}` (baris owners `8c27693`). OE vs Karat: `write/guard/review_global_search_child` 4/4, isi antrean KT Search Parent/File/Report sama byte (bagian 3) | selesai | `b58bda6` |
| **Error Log `Ported` dan penulis tunggal** (FR-JOB-2, M5-D16 a): `karat_doc::error_log::{LogErrorArgs, log_error_with, deferred_insert, log_error_snapshot, skip_error_log, clear_old_logs}` (`log_error` M4 jadi pembungkus); controller `validate` + `onload` (seen, `db_set update_modified=0`, commit di GET; tidak bila `flags.read_only`); snapshot 5xx/`developer_mode` (S-HTTP-12 dihapus) lewat `karat_http::pipeline::register_error_snapshot` ke `insert_queue_for_Error Log`, `skip_error_log` (AuthenticationError, CSRFTokenError, SecurityException, InReadOnlyMode + turunan), D-4 Karat 501 tidak di-snapshot; `karat_desk::misc::error_log` (`clear_error_logs`, `get_fingerprint_stats` + `Cache-Control` GET, job `sync_global_search`/`rebuild_for_doctype`); DEV-37 diperluas; skenario `read/jobs/error_log_fingerprint` (6/6), `write/jobs/error_log_seen` (10/10), `write/jobs/error_log_insert_limited` (5/5), `write/jobs/error_log_clear` (`reset`, 7/7) OE vs Karat; record antrean 5xx sama kolom dan urutan dengan OE | selesai | (commit ini) |
| `sync_global_search`, `rebuild_for_doctype`, `delete_for_document` (kode di `b58bda6`; handler job terdaftar di commit Error Log); skenario `write/global_search/sync` | berjalan | |
| System Settings dan Website Settings `Ported` | belum | |
| Pemanggil "Workspace Missing" (S-DESK-05 a) dan "Error Attaching File" (S-DOC-17) | belum | |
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
