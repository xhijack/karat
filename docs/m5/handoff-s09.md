# Serah terima M5 tahap S9 (gelombang 2): Error Log, `log_error`, global search, Settings

S9 mengerjakan Error Log penuh dan global search ([plan.md](plan.md) bagian 3.2 S9, M5-D16, gaps C3/C4/G1/G4,
DEV-37 diperluas): `update_global_search` (antrean Redis `global_search_queue`, `sync_value` bila Redis mati),
`sync_global_search` dan `rebuild_for_doctype` (handler job), pencabutan pagar `guard.rs:check_global_search`,
penulis tunggal `log_error_with` (`utils/error.py:log_error`), snapshot Error Log 5xx (S-HTTP-12) ke
`insert_queue_for_Error Log`, controller Error Log `Ported`, System Settings dan Website Settings `Ported`, dan
endpoint Desk Error Log. Port 19309 (proses kedua 19409), DB `karat_m5s09`, OE 19709/19809/19909.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `0ca2458` |
| **Commit untuk S14 (diumumkan)**: `karat_doc::global_search::update_global_search(ctx, &DocState)` nyata dari `lifecycle::run_post_save_methods` (sesudah `notify_update`, sebelum `save_version`; LPUSH `global_search_queue` sebelum commit, `sync_value` bila Redis tidak terjangkau), pagar `guard.rs:check_global_search` dicabut untuk semua DocType (User, Contact, ToDo, File, Report, DocType biasa dan child); `sync_global_search`, `rebuild_for_doctype`, `sync_value` nyata (handler job didaftarkan bersama endpoint Error Log); `CacheBackend::{lpush, rpop}` (baris owners `8c27693`). OE vs Karat: `write/guard/review_global_search_child` 4/4, isi antrean KT Search Parent/File/Report sama byte (bagian 3) | selesai | (commit ini) |
| Signature `karat_doc::error_log::{LogErrorArgs, log_error_with}` (interfaces.md bagian 10) | berjalan | |
| `log_error_with` penuh (`deferred_insert` bila `flags.read_only`/`defer_insert`), snapshot Error Log 5xx (S-HTTP-12), `skip_error_log` | belum | |
| Controller Error Log `Ported` (`onload` seen, `clear_error_logs`, `get_fingerprint_stats`, `clear_old_logs`) | belum | |
| `sync_global_search`, `rebuild_for_doctype`, `delete_for_document` | belum | |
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
