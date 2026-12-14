# Serah terima M5 tahap S14 (gelombang 2): timeline I (DocShare, ToDo, Notification Log, follow)

S14 mengerjakan timeline I M5 ([plan.md](plan.md) bagian 3.2 S14, M5-D13, M5-D9 a, U5 K1/DEV-46, K-M5-7, K-M5-8,
K-M5-23): DocShare dan `frappe.share` (pemilik tunggal, C1), ToDo dan `frappe.desk.form.assign_to`, Notification Log
lewat job `make_notification_logs`, Document Follow (`_follow_document`, `follow_created_documents`, hook izin
`karat_perm::hooks::collab`), Comment generik `add_comment(type, text)` dan `notify_change` dengan `key_map` penuh,
`frappe.desk.notifications.get_notification_info` (R0B-2). Port 19314 (proses kedua 19414), DB `karat_m5s14`, OE
19714/19814/19914.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff; signature antarmuka gelombang 2 ([interfaces.md](interfaces.md) bagian 10): `karat_doc::share::{DocShareArgs, add_docshare}` (badan sementara: insert DocShare, D-4 lewat pagar status sampai controller DocShare di-port), `karat_doc::collab::notification::enqueue_create_notification` (nyata: `ctx.enqueue` after-commit `make_notification_logs`), `karat_doc::collab::follow::{follow_document, unfollow_document, is_document_followed}` (nyata; insert Document Follow D-4 lewat pagar status sampai DocType itu `Plain`) | selesai | `aa5dee9` |
| Method `frappe.desk.form.document_follow.{update_follow, follow_document, unfollow_document}` (`karat-desk/src/timeline/follow.rs`); baris mod/register `karat-desk/src/lib.rs` ikut ter-commit di `92b41d4` (hunk S15 bersebelahan), jadi commit ini memulihkan HEAD yang terkompilasi | selesai | `e9dd81f` |
| Document Follow `Plain` (`collab::register`, satu baris di `ControllerRegistry::builtin`); hook izin `karat_perm::hooks::collab` (Document Follow `has_permission` + PQC, Tag Link PQC dengan `get_doctypes_with_read`); `follow_created_documents` di `lifecycle.rs:insert_with` (S-DOC-19 dihapus, ADR 0003 bertanda "baris dihapus", uji `d4_paths.rs:follow_created_documents` jadi uji positif); Notification Log `Ported` (`before_insert`, `after_insert`: realtime `notification`, `set_notifications_as_unseen`, pagar email S-JOB-03 baru) dan job `make_notification_logs` (`Registry::job` di `timeline::register`); skenario `write/timeline/follow` (self-check OE 20/20, OE vs Karat 19314 21/21 termasuk dbdiff) | selesai | (commit ini) |

## 1. Antarmuka nyata

Diisi selama tahap.

## 2. Cara uji

Diisi selama tahap.

## 3. Skenario

Diisi selama tahap.

## Registri

Diisi selama tahap (baris multi-tahap S-DOC-12, S-PERM-01, S-HTTP-02 untuk agen gerbang G2; AREA `JOB` di kepala
`docs/stubs.md` untuk S-JOB-03).

## Notice

Tidak ada dependency atau data pihak ketiga baru.

## Upstream map

Diisi selama tahap.

## Ukuran

Diisi di akhir tahap (plan bagian 8: S14 produksi 1.600-2.000 baris).

## Lingkungan

Diisi selama tahap.
