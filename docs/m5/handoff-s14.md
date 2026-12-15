# Serah terima M5 tahap S14 (gelombang 2): timeline I (DocShare, ToDo, Notification Log, follow)

S14 mengerjakan timeline I M5 ([plan.md](plan.md) bagian 3.2 S14, M5-D13, M5-D9 a, U5 K1/DEV-46, K-M5-7, K-M5-8,
K-M5-23): DocShare dan `frappe.share` (pemilik tunggal, C1), ToDo dan `frappe.desk.form.assign_to`, Notification Log
lewat job `make_notification_logs`, Document Follow (`_follow_document`, `follow_created_documents`, hook izin
`karat_perm::hooks::collab`), Comment generik `add_comment(type, text)` dan `notify_change` dengan `key_map` penuh,
`frappe.desk.notifications.get_notification_info` (R0B-2). Port 19314 (proses kedua 19414), DB `karat_m5s14`, OE
19714/19814/19914.

## Progres

Catatan resume ORCH 15 Des 2026 13.20 WIB sudah ditindaklanjuti agen lanjutan kedua (lihat baris "Cek akhir" di bawah
dan bagian 3 "Prosedur jendela G2"): self-check sisi oracle `desk/realtime/timeline_assign_events` dan penerapan
Registri adalah pekerjaan jendela G2, bukan syarat selesai tahap; permintaan lintas tahap tercatat di bagian Registri.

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
| Skenario `desk/todo_form` (getdoc ToDo seed `kt5-todo-1` oleh user_limited dua kali dan Administrator: docinfo, `_seen` settle; `get_docinfo` QUERY; 403 user_perm; savedocs ToDo baru lalu Closed; hapus oleh pemilik): self-check OE 8/8, OE vs Karat 19314 8/8. Skenario `desk/realtime/timeline_assign_events` (`docinfo_update` `assignment_logs` ke room dokumen, `notification` ke assignee sesudah job, self-assign tanpa `notification`): self-check sisi Karat 5/5 (`--self-check-target karat`, worker redis); **sisi oracle belum di-self-check**: runner mengarahkan socket.io ke `DIFFTEST_ORACLE_URL` (OE 19714 = gunicorn, handshake 500) dan tidak membaca `DIFFTEST_ORACLE_SOCKETIO` (19914), jadi diserahkan ke jendela G2 (oracle hidup lewat nginx 8020, prosedur bagian 3; keputusan ORCH resume 15 Des: bukan syarat selesai tahap) | sebagian (sisi oracle: jendela G2) | `1cdf602` |
| Handoff bagian 1-3, Registri, Upstream map, Ukuran, Lingkungan; pembersihan | selesai | `7d0eb0c` |
| Cek akhir agen lanjutan kedua (15 Des 2026 16.40-17.50 WIB, sesudah host reboot 16.27 WIB) pada HEAD `9338f76` di worktree `target/wt-s14`: `cargo fmt --all --check` 0 (berkas S9 `global_search.rs` sudah rapi), `cargo clippy --workspace --all-targets -- -D warnings` 0, `cargo test --workspace` 0 (92 biner, 1746 lulus, tanpa DB), `cargo deny check` ok, `KARAT_STUB_GATE=M4 stub_registry` 13/13, `karat-difftest --check` 0; uji DB terhadap `karat_m5s14` yang dipulihkan ulang dari snapshot: `karat-doc --test timeline_db` 3/3, `karat-doc --lib todo` 4/4, `karat-desk --lib timeline` 5/5, `karat-desk --lib notification_info` 3/3, `karat-perm --lib hooks` 33/33; `read/timeline/{share_get_users,notification_info}` oracle hidup vs Karat 19314 (worker redis) 17/17, counter 86 entri tetap, `tabSessions` oracle 0. Run OE ulang untuk skenario tulis tidak didapat (slot `oe` kode 3 tiga kali, lihat Lingkungan), jadi bukti OE vs Karat terakhir tetap HEAD `6abe36a` (path dan hunk S14 tidak berubah sesudahnya; satu-satunya commit di berkas S14 sejak itu adalah hunk `get_open_count` G1-fix-b `55b49bc` di `misc/notifications.rs`); prosedur jendela G2 di bagian 3 | selesai | (commit ini) |

## 1. Antarmuka nyata

Antarmuka gelombang 2 yang dikunci S1 ([interfaces.md](interfaces.md) bagian 10) cocok dengan HEAD:

| Antarmuka | Path | Catatan |
| --- | --- | --- |
| `DocShareArgs { read, write, submit, share, everyone, notify: bool }`, `add_docshare(ctx, doctype: &str, name: &str, user: Option<&str>, args: DocShareArgs, ignore_permissions: bool) -> FrappeResult<Document>` | `crates/karat-doc/src/share.rs` | `share.py:add_docshare`; `ignore_permissions` = `flags={"ignore_share_permission": True}`. Konsumen S17 (`share_with_self`), S19 |
| `SharePerms { write, submit, share, everyone, notify: i64, custom: Vec<(String, i64)> }`, `add_docshare_with(ctx, doctype, name: &Value, user, &SharePerms, ignore_share_permission) -> FrappeResult<DocState>`, `set_docshare_permission(ctx, doctype, name: &Value, user, permission_to, value: &Json, everyone: i64, ignore_share_permission) -> FrappeResult<Option<DocState>>`, `check_share_permission`, `validate_user_access`, `get_share_name`, `notify_assignment`, `get_title`, `get_title_html`, `fullname`, `bold`, `py_int` | `crates/karat-doc/src/share.rs` | bentuk `cint` apa adanya untuk method whitelisted (`str \| bool \| int`) dan ptype kustom (`get_doctype_ptype_map`) |
| `enqueue_create_notification(ctx, users: &[String], doc: &Json) -> FrappeResult<()>`, `split_users(&str) -> Vec<String>`, `MAKE_NOTIFICATION_LOGS` | `crates/karat-doc/src/collab/notification.rs` | `ctx.enqueue` after-commit; handler job didaftarkan `karat_desk::timeline::register`. Konsumen S19 (mention) |
| `follow_document(ctx, doctype, doc_name, user) -> FrappeResult<Option<Document>>`, `unfollow_document`, `is_document_followed`, `LOG_TYPES`, `NOT_FOLLOWED` | `crates/karat-doc/src/collab/follow.rs` | `document_follow.py:_follow_document`; `None` = `return False` |
| `make_notification_logs(ctx, doc, users)`, `job_args(kwargs)`, `get_user_ids`, `set_notifications_as_unseen`, `is_notifications_enabled`, `has_outgoing_email_account`, `resolve_app_for_doctype` | `crates/karat-doc/src/notification_log.rs` | controller Notification Log `Ported` |
| `comment::add_comment(ctx, reference_doctype, reference_name: &Value, comment_type, text, comment_email, comment_by) -> FrappeResult<DocState>`, `notify_change_key`, `NOTIFY_CHANGE_TYPES`, `may_mention` | `crates/karat-doc/src/comment.rs` | `Document.add_comment` dan `Comment.notify_change` (K-M5-7). Konsumen S19 |
| `todo::{add(ctx, &mut args, ignore_permissions, validate_assignees), set_status(ctx, doctype, name: &Value, todo, assign_to, status, ignore_permissions), notify_assignment, get, close_all_assignments, clear, update_in_reference}` | `crates/karat-doc/src/todo.rs` | `assign_to.py` inti; `close_all_assignments`/`clear` untuk pemanggil Rust (konsumen S17 hapus User, M6 Workflow) |
| Method `frappe.desk.form.assign_to.{add, add_multiple, remove, remove_multiple, close}`, `frappe.desk.doctype.todo.todo.new_todo`, `frappe.share.{add, set_permission, get_users}`, `frappe.desk.form.document_follow.{update_follow, follow_document, unfollow_document}`, job `make_notification_logs` | `crates/karat-desk/src/timeline/{assign_to,share,follow,mod}.rs` | `timeline::register` dari `karat_desk::register` |
| Method `frappe.desk.notifications.get_notification_info` | `crates/karat-desk/src/misc/notifications.rs` (hunk) | K-M5-8, R0B-2 |
| Hook `has_permission` Document Follow; `permission_query_conditions` Tag Link, Document Follow, Communication, Workflow Action | `crates/karat-perm/src/hooks/collab.rs` | Communication dan Workflow Action hanya kondisi query (dipakai hitungan `get_notification_info`); `has_permission` keduanya D-4 |

## 2. Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
KARAT_DB=karat_m5s14 KARAT_SITES_DIR=var/sites-karat_m5s14 FORCE=1 scripts/karat-env.sh
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s14 cargo test -p karat-doc --test timeline_db   # berurutan (SERIAL)
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s14 cargo test -p karat-doc --lib todo
KARAT_TEST_SITES=$PWD/var/sites-karat_m5s14 cargo test -p karat-desk --lib timeline     # DEV-46 assign/share
cargo test -p karat-desk --lib notification_info                                        # saringan, Event, DDL
cargo test -p karat-perm --lib hooks                                                    # PQC collab
```

Skenario terhadap OE (prosedur [handoff-s02.md](handoff-s02.md) "Prosedur OE terbukti"): `serve` + `worker` (job
`make_notification_logs`, `delete_dynamic_links`), DB pristine `karat_m5s14_pristine`, lalu sebelum setiap run OE vs
Karat pulihkan kedua DB dengan `karat-difftest reset-db --target karat_m5s14_oe|karat_m5s14 --pristine
karat_m5s14_pristine` (tanpa itu dbdiff gagal karena `tabUser.last_active` dari run sebelumnya). Karat pribadi sejak
peralihan S10 (`658f1a7`) butuh `karat worker` di samping `karat serve` (`KARAT_JOBS_BACKEND=redis`, log satu berkas
O_APPEND, pola `scripts/difftest.sh:start_worker`); tanpa worker job notifikasi dan `delete_dynamic_links` tidak pernah
jalan. Perintah: `karat-difftest --self-check --only write/timeline/ --only read/timeline/` (OE), lalu tanpa
`--self-check` dengan `DIFFTEST_KARAT_URL=http://127.0.0.1:19314`.

## 3. Skenario

| Skenario | Self-check | Oracle vs Karat | Catatan |
| --- | --- | --- | --- |
| `read/timeline/share_get_users` | OE 11/11 | OE 11/11, oracle hidup 11/11 (counter tetap) | baca saja |
| `read/timeline/notification_info` | OE 6/6 | OE 6/6, oracle hidup 6/6 (counter tetap) | hitungan Error Log Administrator/user_sysmgr tidak dibandingkan (bergantung 5xx skenario lain) |
| `write/timeline/follow` | OE 20/20 | OE 21/21 | |
| `write/timeline/share` | OE | OE 20/20 | |
| `write/timeline/assign` | OE 15/15 | OE 16/16 | |
| `write/timeline/todo_rest` | OE 15/15 | OE 16/16 | |
| `write/timeline/assign_share` | OE 8/8 | OE 9/9 | |
| `write/timeline/assign_bulk` | OE 8/8 | OE 9/9 | langkah 5 500 tiruan (`JSONDecodeError`) |
| `write/timeline/delete_cascade` | OE 5/5 | OE 6/6 | Tag Link menunggu `add_tag` S19 |
| `write/timeline/notification_info` | OE 14/14 | OE 15/15 | menulis Notification Settings user_limited (OE/jendela saja) |
| `desk/todo_form` | OE 8/8 | OE 8/8 | menulis `_seen` ToDo seed |
| `desk/realtime/timeline_assign_events` | sisi Karat 5/5 | belum | runner tidak membaca `DIFFTEST_ORACLE_SOCKETIO` (OE 19714 gunicorn: handshake 500); self-check oracle di jendela G2 |

Run gabungan terakhir (15 Des 09.0x WIB, worker Karat redis): `--only write/timeline/ --only read/timeline/` OE vs Karat
10 skenario S14 lulus, 129 langkah (yang gagal hanya `write/timeline/getdoc_seen` milik S7: `isolation: reset` tanpa
`DIFFTEST_RESET`). **Untuk jendela G2** (skenario `write/` dan `desk/` tidak pernah ke oracle hidup di luar jendela):
semua baris di atas kecuali dua `read/`, ditambah self-check oracle `desk/realtime/timeline_assign_events` lewat nginx
8020. Skenario `write/timeline/notification_info` dan `desk/todo_form` menulis Notification Settings dan `_seen` seed,
jadi oracle dipulihkan sesudah jendela (prosedur gerbang biasa).

### Prosedur jendela G2 (skenario S14)

Untuk agen gerbang G2 di jendela `G2-wave2` (oracle hidup 8020 lewat nginx, jadi socket.io dan HTTP satu origin
`oracle.localhost`; worker dan scheduler oracle hidup berjalan):

```sh
source scripts/harness.sh
oracle_window_begin G2-wave2            # atau ambil alih: export KARAT_ORACLE_WINDOW="$(oracle_window_token)"
export KARAT_ORACLE_WINDOW="$(oracle_window_token)"
# 1. Self-check sisi oracle realtime (belum pernah dijalankan; sisi Karat 5/5):
karat-difftest --self-check --only-exact desk/realtime/timeline_assign_events
# 2. Self-check lalu oracle vs Karat (Karat gerbang + `karat worker`, KARAT_JOBS_BACKEND=redis) untuk skenario tulis S14:
karat-difftest --self-check --only write/timeline/ --only desk/todo_form --only desk/realtime/timeline_assign_events
karat-difftest --only write/timeline/ --only desk/todo_form --only desk/realtime/timeline_assign_events
# 3. Pulihkan oracle sesudahnya (Notification Settings user_limited, `_seen` kt5-todo-1, Comment/ToDo/DocShare e2e-):
#    restore_oracle + verify-v5 + counters --compare, lalu oracle_dirty_clear dan oracle_window_end.
```

Yang diharapkan di skenario realtime: `docinfo_update` (`assignment_logs` `add`, lalu `update` sesudah `remove`)
diterima socket user_limited dalam 3 detik; `notification` hanya muncul sesudah worker oracle menjalankan
`make_notification_logs` (event tanpa nama dokumen, jadi langkah itu tanpa `match`); self-assign Administrator tidak
mengirim `notification`. Bila perintah 1 gagal karena selisih nyata (bukan handshake), skenario diperbaiki pemilik S14 atau G2
lewat `-s S14`, bukan dilonggarkan. Di luar jendela, alternatif OE butuh runner yang membaca `DIFFTEST_ORACLE_SOCKETIO`
(permintaan ke S3b/G2) atau proxy satu origin di depan OE (`/socket.io/` ke 199NN, lainnya ke 197NN).

## Registri

Untuk agen gerbang G2 (baris multi-tahap, M5-D19 b, M5-D22 a):

- **S-PERM-01**: pindahkan Tag Link (`permission_query_conditions`) dan Document Follow (`has_permission` +
  `permission_query_conditions`, `karat_perm::hooks::collab`, M5 S14) dari "Belum" ke "Di-port"; tambahkan kondisi query
  Communication (`get_permission_query_conditions_for_communication`) dan Workflow Action (`get_permission_query_conditions`)
  sebagai di-port (S14, untuk hitungan `get_notification_info`), sementara `has_permission` Communication/User Email dan
  Workflow Action tetap "Belum" (M6). Tabel submodul di kepala `hooks/mod.rs` sudah menyebut `collab`.
- **S-DOC-12**: DocShare `Ported` (b8872f4), ToDo `Ported` (d7b0612), Notification Log `Ported` dan Document Follow `Plain`
  (2ad5c45) keluar dari daftar `Unported`; `get_notification_info` memakai pagar hook `notification_config` app lain yang
  sudah ada (`doc_events.rs:notification_filters_for`), tanpa lokasi baru.
- **S-HTTP-02**: method yang kini ada (sapuan): `frappe.desk.form.assign_to.{add, add_multiple, remove, remove_multiple,
  close}`, `frappe.desk.doctype.todo.todo.new_todo`, `frappe.share.{add, set_permission, get_users}`,
  `frappe.desk.form.document_follow.{update_follow, follow_document, unfollow_document}`,
  `frappe.desk.notifications.get_notification_info`.
- **S-JOB-03** (baris S14, sudah ada sejak 2ad5c45): AREA `JOB` perlu ditambahkan ke daftar AREA D-5 di kepala
  `docs/stubs.md` (plan bagian 4.2).
- **S-DOC-19**: dihapus (2ad5c45, ADR 0003 bertanda "baris dihapus").
- **DEV-46** (hunk S14): lokasi `share.rs:check_name` dan `file_api.rs:remove_attach` (K-M5-23, b8872f4) serta
  `timeline/assign_to.rs:remove_one` (d7b0612) sudah tertulis.

Permintaan ke pemilik berkas lain (bukan path S14):

- `crates/karat-auth/src/session.rs:clear_user_cache` (komentar "Karat tidak menyimpan hitungan notifikasi di Redis"):
  sejak `get_notification_info` Karat menyimpan hash `notification_count:<dt>` (field user). Upstream
  `cache_manager.py:clear_user_cache(user)` memanggil `desk/notifications.py:clear_notifications(user)` (`hdel_names`
  `notification_count:<grup>` untuk user, atau hapus kunci untuk semua user). Tanpa itu hitungan basi bisa bertahan
  sesudah login/clear cache di Karat padahal di oracle dibuang (hanya bila data berubah tanpa `clear_doctype_notifications`,
  mis. `delete_dynamic_links`). Grup = `for_doctype` frappe (Error Log, Communication, ToDo, Event, Workflow Action).
- `crates/karat-doc/src/doc_events.rs:clear_doctype_notifications` (komentar "Karat tidak pernah menulis kunci itu
  (`get_notification_info` belum di-port)"): komentar kini basi; perilakunya (hapus `notification_count:<dt>`) tetap benar.
- Runner (S3b/G2): realtime OE butuh `DIFFTEST_ORACLE_SOCKETIO` untuk handshake socket.io (lihat bagian 3).

## Notice

Tidak ada dependency atau data pihak ketiga baru.

## Upstream map

| Upstream | Karat |
| --- | --- |
| `frappe/share.py` (`add`, `add_docshare`, `remove`, `set_permission`, `set_docshare_permission`, `get_users`, `check_share_permission`, `validate_user_access`, `get_share_name`, `notify_assignment`) | `crates/karat-doc/src/share.rs`, `crates/karat-desk/src/timeline/share.rs` |
| `frappe/core/doctype/docshare/docshare.py` | `crates/karat-doc/src/docshare.rs` |
| `frappe/desk/doctype/todo/todo.py` (`ToDo`, `new_todo`) | `crates/karat-doc/src/todo.rs`, `crates/karat-desk/src/timeline/assign_to.rs` |
| `frappe/desk/form/assign_to.py` | `crates/karat-doc/src/todo.rs` (inti), `crates/karat-desk/src/timeline/assign_to.rs` (method) |
| `frappe/desk/doctype/notification_log/notification_log.py` (controller, `enqueue_create_notification`, `make_notification_logs`, `get_title`, `get_title_html`, `set_notifications_as_unseen`) | `crates/karat-doc/src/notification_log.rs`, `crates/karat-doc/src/collab/notification.rs`, `crates/karat-doc/src/share.rs` |
| `frappe/desk/form/document_follow.py` (`_follow_document`, `unfollow_document`, `follow_document`, `update_follow`, `is_document_followed`) | `crates/karat-doc/src/collab/follow.rs`, `crates/karat-desk/src/timeline/follow.rs` |
| `frappe/model/document.py:Document.add_comment`, `frappe/core/doctype/comment/comment.py:notify_change` | `crates/karat-doc/src/comment.rs` |
| `frappe/desk/notifications.py:get_notification_info`, `get_notifications`, `get_notifications_for_doctypes`, `get_notification_config`; `frappe/core/notifications.py`; `frappe/desk/doctype/event/event.py:get_events` (hitungan satu hari) | `crates/karat-desk/src/misc/notifications.rs` |
| `email/doctype/document_follow/document_follow.py:has_permission`/`get_permission_query_conditions`, `desk/doctype/tag_link/tag_link.py:get_permission_query_conditions`, `communication.py:get_permission_query_conditions_for_communication`, `workflow_action.py:get_permission_query_conditions` | `crates/karat-perm/src/hooks/collab.rs` |

## Ukuran

Produksi S14 (tanpa modul uji) sekitar 3.650 baris: `karat-doc` share/docshare/todo/notification_log/collab ±2.130,
`comment.rs` ±140 (hunk), `karat-desk/src/timeline` ±600, `misc/notifications.rs` hunk `get_notification_info` ±460,
`karat-perm/src/hooks/collab.rs` ±300. Plan bagian 8: 1.600-2.000 baris, jadi ±1,8-2,3 kali (di bawah ambang 3 kali
CLAUDE.md). Penyebabnya: `get_notification_info` (R0B-2, K-M5-8, tidak ada di perkiraan awal) termasuk resolusi Event
berulang dan dua kondisi query (Communication, Workflow Action) yang ternyata wajib karena semua user bisa membaca kedua
DocType itu; urutan galat `cint`/`int` share dan pesan ToDo/assign ditiru per cabang. Uji: `tests/timeline_db.rs` 341,
uji unit ±430.

## Lingkungan

- 15 Des 2026 (resume sesudah batas pemakaian): worktree `target/wt-s14` dan `CARGO_TARGET_DIR=target/wt-s14-target`
  (±6,4 GB) dipakai ulang, dimajukan ke HEAD per commit (skrip sinkron di scratch). OE `karat-m5-s14-oe-*` (19714/19814/19914,
  DB `karat_m5s14_oe`, slot oe lewat `res-lock.sh hold`), worker OE, socket.io OE (dicoba untuk realtime).
- `ensure_pristine_db` di working tree utama gagal membangun `karat-difftest` (perubahan tahap lain yang belum di-commit);
  dengan `KARAT_DIFFTEST_BIN=<salinan scratch>` manifest pristine cocok.
- Uji DB `timeline_db.rs` sempat gagal 1213/1020 ketika berjalan serentak (DELETE ... IN (SELECT ...) di pembersihan);
  kini berurutan. Sisa data dari run gagal membuat `defaults::tests::db_get_value_dispatch_tipe` gagal (`KT Simple` nama
  numerik 0 cocok dokumen uji), jadi DB pribadi dipulihkan ulang sesudahnya.
- `karat-desk --test misc_db getpage_desktop_dengan_translation` gagal di worktree ("Module Desk not found", path app
  relatif terhadap akar repo); tidak terkait S14.
- Di tengah tahap HEAD sempat gagal `cargo clippy -D warnings` di `crates/karat-doc/src/system_settings.rs`
  (`unnecessary_first_then_check`, S9; clippy berkas S14 diperiksa dengan tambalan lokal sementara di worktree, tidak
  di-commit). Pada HEAD `6abe36a` clippy workspace hijau; `cargo fmt --check` masih gagal hanya di
  `crates/karat-doc/src/global_search.rs` (milik S9), jadi `make check` workspace belum hijau karena berkas itu.
- Baris owners skenario `notification_info` (S14) ikut ter-commit di `f61d526` (commit ORCH atas permintaan S9 yang
  mengambil berkas utuh), bersama sidik `commit-own-test.sh` kasus 9 (S14 28 -> 30); isinya sesuai.
- Disk root ±8,5 GB bebas selama tahap (scratch binary ±175 MB di root).
- 15 Des 2026 sore (agen lanjutan kedua): host reboot 16.27 WIB; container `karat-oracle-*` sudah dinyalakan pihak lain
  sebelum agen ini mulai (16.38 WIB, `oracle_is_dirty` bersih). Pendahulu yang terputus reboot meninggalkan worktree
  `target/wt-s14` (52c08b7, target ±2,1 GB), DB `karat_m5s14` + user `@'%'`, dan `var/sites-karat_m5s14`, tanpa proses
  atau OE yang hidup; semuanya dipakai ulang (worktree dimajukan ke `9338f76`, DB di-DROP lalu dipulihkan dari snapshot
  tanpa `FORCE=1`), lalu dibersihkan.
- Slot `oe` tidak didapat tiga kali berturut-turut (16.59-17.49 WIB, `res-lock.sh` kode 3 sesudah 900 detik): pemegang
  `OE-s27` (S3b, sejak 16.42 WIB) dan `OE-s10` (sejak 16.44 WIB), lalu `OE-g1` (sejak 17.47 WIB); beberapa agen
  lain ikut antre. Dilaporkan ke ORCH lewat laporan akhir; tidak ada ambang yang dilonggarkan.
- Pembersihan 17.50 WIB: `karat serve`/`karat worker` 19314 dihentikan (port 19314/19714/19814/19914 bebas), DROP
  `karat_m5s14` dan `karat_m5s14_pristine` serta user `karat_m5s14@'%'` (`@'10.0.2.1'` tidak ada), `rm -rf
  var/sites-karat_m5s14`, `flush_karat_redis karat_m5s14` (24 kunci), `git worktree remove target/wt-s14` dan `rm -rf
  target/wt-s14-target`; OE tidak pernah dinyalakan (tidak ada `target/oe/s14`). Berkas kunci
  `target/locks/pristine-karat_m5s14_pristine.lock` dibiarkan (pola tahap lain). `rm -rf` salinan binary scratch
  `/tmp/claude-1001/s/655688306844/scratchpad/m5-s14/bin` (±172 MB, disk root) ditolak izin sesi: tindakan manual user.
