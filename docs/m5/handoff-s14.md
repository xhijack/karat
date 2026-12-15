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
| Document Follow `Plain` (`collab::register`, satu baris di `ControllerRegistry::builtin`); hook izin `karat_perm::hooks::collab` (Document Follow `has_permission` + PQC, Tag Link PQC dengan `get_doctypes_with_read`); `follow_created_documents` di `lifecycle.rs:insert_with` (S-DOC-19 dihapus, ADR 0003 bertanda "baris dihapus", uji `d4_paths.rs:follow_created_documents` jadi uji positif); Notification Log `Ported` (`before_insert`, `after_insert`: realtime `notification`, `set_notifications_as_unseen`, pagar email S-JOB-03 baru) dan job `make_notification_logs` (`Registry::job` di `timeline::register`); skenario `write/timeline/follow` (self-check OE 20/20, OE vs Karat 19314 21/21 termasuk dbdiff) | selesai | `2ad5c45` |
| DocShare `Ported` (`docshare.rs`: `validate` dengan `validate_user`, cek share, `check_is_submittable`, cascade, `run_method("validate_share")` lewat pagar status/konfigurasi; `after_insert` Comment `Shared` dan `on_trash` Comment `Unshared` memakai fullname owner, T-1/T-2); `share.rs` penuh (`add_docshare_with`, `add_docshare`, `set_docshare_permission` dengan urutan galat `int(value)`, `check_share_permission`, `validate_user_access`, `get_share_name`, `notify_assignment` share, `get_title`); penanda `ignore_share_permission` di `ctx.ext`; Comment generik `comment::add_comment` (`Document.add_comment`) dan `notify_change` dengan `key_map` penuh (K-M5-7) plus penyaring `may_mention`; method `frappe.share.{add, set_permission, get_users}` (`timeline/share.rs`, DEV-46 `check_name`); baris DEV-46 (share dan `remove_attach`, K-M5-23); skenario `read/timeline/share_get_users` (self-check OE 11/11, OE vs Karat 11/11, oracle hidup vs Karat 11/11, counter tetap) dan `write/timeline/share` (self-check OE, OE vs Karat 19314 20/20 termasuk dbdiff dan Notification Log lewat job Inline) | selesai | `b8872f4` |
| ToDo `Ported` (`todo.rs`: `validate` dengan empat teks pesan, `on_update` `add_assign_comment` + `update_in_reference` `FOR UPDATE`, `_assign` `""` (T-16), `on_trash` hapus Communication Link) dan inti `assign_to.py` (`_add`, `set_status`, `notify_assignment`, `get`, `close_all_assignments`, `clear`); method `frappe.desk.form.assign_to.{add, add_multiple, remove, remove_multiple, close}` dan `todo.new_todo` (`karat-desk/src/timeline/assign_to.rs`, `is_endpoint_call`, DEV-46 `remove_one` lewat `name_comparable`, uji DB `dev46_remove_nama_int_tanpa_efek`); uji DB `tests/timeline_db.rs` (assign -> ToDo -> Comment -> `_assign` -> job notifikasi satu transaksi, rollback tanpa job, share notify lalu unshare; berurutan, pola `child_db.rs`); baris DEV-46 diperinci; skenario `write/timeline/assign` (self-check OE 15/15, OE vs Karat 19314 16/16 termasuk dbdiff; HEAD sebelum S14 501) | selesai | `d7b0612` |
| Skenario `write/timeline/todo_rest` (POST/PUT/DELETE ToDo lewat REST: Comment `Assigned`/`Assignment Completed` dengan `get_fullname(None)` = user sesi, "removed their assignment." oleh assignee, PUT tanpa ubah status tanpa Comment, `_seen` getdoc limited dan Admin, 403 user_perm, `new_todo`, DELETE ToDo menyisakan assignee di `_assign` karena `on_trash` berjalan sebelum baris dihapus, dicek manual di OE): self-check OE 15/15, OE vs Karat 19314 16/16 termasuk dbdiff | selesai | `5b2ae2a` |
| Skenario `write/timeline/assign_share` (assignee tanpa read di KT Owned: DocShare read + msgprint "Shared with", Notification Log Assignment; user_limited tanpa hak share 403 dan ToDo ikut rollback; assign ke Administrator tanpa Notification Log, T-12), `write/timeline/assign_bulk` (`add_multiple` dengan deskripsi kosong terbawa ke dokumen kedua T-14, duplikat, `name` bukan JSON 500 `JSONDecodeError`, `remove_multiple` dengan nama tanpa assignment), `write/timeline/delete_cascade` (hapus dokumen ber-ToDo/DocShare/Comment/Notification Log/Document Follow lewat `delete_dynamic_links`, Version DocShare tersisa, dicek di OE; Tag Link menunggu `add_tag` S19): self-check OE 8/8, 8/8, 5/5; OE vs Karat 19314 9/9, 9/9, 6/6 termasuk dbdiff | selesai | `f943eed` |
| `frappe.desk.notifications.get_notification_info` (K-M5-8, R0B-2; hunk `misc/notifications.rs`): `get_notification_config` (hook frappe, saringan `subscribed_documents`, cache hash `notification_config` per user; hook app lain D-4 lewat pagar S-DOC-12 `doc_events::notification_filters_for` yang sudah ada), `get_notifications` (`can_read`, cache `notification_count:<dt>` per user, `get_list` COUNT berizin, `get_things_todo`, `get_todays_events` dengan resolusi Event berulang satu hari dari `event.py:get_events`, PermissionError -> `clear_messages`, 1412/1684 ditelan), `conditions`/`module_doctypes`; kondisi query Communication dan Workflow Action di `karat_perm::hooks::collab` (dipakai `get_list` hitungan; `has_permission` keduanya tetap D-4); skenario `read/timeline/notification_info` (self-check OE 6/6, OE vs Karat 6/6, oracle hidup vs Karat 6/6, counter tetap) dan `write/timeline/notification_info` (cache basi sesudah `delete_dynamic_links`, langganan Notification Settings; self-check OE 14/14, OE vs Karat 19314 15/15 termasuk dbdiff); baris owners kedua skenario ikut ter-commit di `f61d526` (commit ORCH atas permintaan S9) | selesai | `37a4fc6` |
| Skenario `desk/todo_form` (getdoc ToDo seed `kt5-todo-1` oleh user_limited dua kali dan Administrator: docinfo, `_seen` settle; `get_docinfo` QUERY; 403 user_perm; savedocs ToDo baru lalu Closed; hapus oleh pemilik): self-check OE 8/8, OE vs Karat 19314 8/8. Skenario `desk/realtime/timeline_assign_events` (`docinfo_update` `assignment_logs` ke room dokumen, `notification` ke assignee sesudah job, self-assign tanpa `notification`): self-check sisi Karat 5/5 (`--self-check-target karat`, worker redis); **sisi oracle belum di-self-check**: runner mengarahkan socket.io ke `DIFFTEST_ORACLE_URL` (OE 19714 = gunicorn, handshake 500) dan tidak membaca `DIFFTEST_ORACLE_SOCKETIO` (19914), jadi diserahkan ke jendela G2 (oracle hidup lewat nginx 8020) | sebagian | (commit ini) |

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
