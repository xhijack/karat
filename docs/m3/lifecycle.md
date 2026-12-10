# M3 riset: lifecycle dokumen (FR-DOC-1, FR-DOC-2, FR-DOC-9)

Riset 8 Des 2026 terhadap oracle Frappe v16.63.1 (`042b589`) dan source `reference/frappe` pada tag yang sama.
Cakupan: `insert`, `save`/`_save`, `submit`, `cancel`, update after submit, `discard`, amend, `delete`, urutan hook
(termasuk `doc_events`), `track_changes` -> `tabVersion`, efek samping DB/Redis/realtime, dan cara Karat
membangunnya di atas slice M1/M2 (`karat-doc`, `karat-desk/form/save.rs`, `karat-perm`, `karat-http`).
Topik lain yang bersinggungan (naming dan `tabSeries`, child table FR-DOC-6, validasi FR-DOC-3, permission jalur
tulis, REST tulis, cek link FR-DOC-11) hanya dibahas sejauh lifecycle membutuhkannya.

Penanda verifikasi dipakai di seluruh dokumen:

- **[O-HTTP]**: diverifikasi lewat HTTP ke oracle (curl/requests, dokumen `research-*`, lalu dihapus).
- **[O-konsol]**: diverifikasi lewat `bench console` dalam transaksi yang di-rollback. `Document.run_method`,
  `frappe.db.sql`, `frappe.publish_realtime`, `frappe.enqueue`, dan `frappe.cache.delete_value` dibungkus
  pencatat (`scratchpad/m3-lifecycle/trace_lib.py`), jadi urutan hook, SQL, event realtime, dan job tercatat apa adanya.
- **[S]**: hanya dari membaca source.

**Catatan penutupan M3 (S16, 10 Desember 2026).** Dokumen ini catatan riset pra-implementasi; temuan perilaku
upstream tetap berlaku, tetapi pernyataan tentang Karat dan status stub adalah keadaan 8 Desember. Keadaan akhir:
semua butir bagian 4.1 sudah di-port (S6 lifecycle/dispatcher/transisi, S8 child, S11 Version, S12 hapus/backlinks,
S13 REST tulis dan `run_doc_method`, S14 `frappe.client` tulis dan savedocs). Stub yang disebut di sini dihapus:
S-DOC-04 (`e641409`, sisa ke S-DOC-13/14/15/16/19), S-DOC-07 (`b6e682e`), S-DOC-11 (`5ec1b87`), S-DOC-06
(`eb919d6`), S-DOC-01 (`dbb2351`, sisa ke S-DOC-12), S-HTTP-17 (`c1a992b`, sisa ke S-HTTP-21). Registri berlaku:
[docs/stubs.md](../stubs.md); antarmuka: [interfaces.md](interfaces.md); serah terima:
[handoff-wave3.md](handoff-wave3.md).

## 0. Ringkasan temuan

1. Urutan hook per operasi direkam dari oracle dan cocok dengan source (bagian 2.3 sampai 2.10). Untuk DocType
   fixture, hook `doc_events["*"]` bawaan frappe hanya menjalankan SELECT konfigurasi, tanpa tulisan
   [O-konsol]. `karat_fixtures` tidak punya `doc_events` [S].
2. Insert tidak pernah membuat `tabVersion`, kecuali dokumen amendment (dibandingkan dengan `amended_from`) atau
   `flags.updater_reference` [O-HTTP]. Save tanpa perubahan juga tidak membuat Version, tetapi `modified` tetap
   naik [O-konsol].
3. Nilai di `changed` dan `row_changed` diformat `format_value` hanya bila truthy. Nilai falsy disimpan mentah:
   `["amount","Rp 5,00","Rp 7,50"]`, `["qty",0,"3"]`. Sebaliknya `name` dan `docstatus` disimpan sebagai int
   mentah: `["docstatus",1,2]` [O-HTTP].
4. Baris child baru selalu membawa `__unsaved: 1` di respons dan di `added` Version, karena `_set_defaults`
   menyalin template `new_doc`. Kolom `creation`-nya sama dengan `creation` induk, bukan waktu baris ditambahkan
   [O-konsol].
5. Server tidak menomori ulang `idx` child yang dikirim klien: baris ber-`idx` 5 tetap 5. Bunyi FR-DOC-6
   "idx diurutkan ulang" hanya berlaku untuk `Document.remove()`/`append(position=)`, jadi kandidat errata
   [O-konsol]. Perubahan urutan baris tidak menghasilkan Version.
6. Delete berjalan lewat beberapa langkah: `on_trash` dan `on_change` dulu, baru cek link. Revert `tabSeries`
   hanya terjadi bila dokumen yang dihapus adalah nomor terakhir. Setelah itu `tabDeleted Document` ditulis lewat
   `db_insert` saja, lalu `tabComment` `Deleted` lewat insert penuh. Job `delete_dynamic_links` di-enqueue
   **setelah commit** dan menghapus `tabVersion`, `tabComment`, `tabToDo`, `tabDocShare`, dan lainnya milik
   dokumen itu secara async di worker [O-HTTP, O-konsol].
7. Bug upstream yang terlihat dari luar dan harus ditiru:
   - `savedocs` action `Cancel` membalas pesan hijau "Saved" [O-konsol].
   - `discard` tidak mengirim realtime dan tidak membuat Version [O-HTTP].
   - Pesan `('Invalid docstatus', 3)` berbentuk repr tuple [O-HTTP].
   - `docstatus: "abc"` dijawab 500 `ValueError` [O-HTTP].
   - `revert_series_if_last` tidak pernah cocok untuk `format:KTP-{#####}`, karena kunci seri yang dipakai `""`
     [O-konsol].
8. Prasyarat yang belum ada di repo:
   - ADR strategi controller Python (Gate 1 keputusan 4).
   - Antrean after-commit di `Ctx`.
   - Dispatcher hook. Saat ini `save.rs` hanya berkomentar "controller kosong".
   - Child table di `DocState`.

## 1. Sumber upstream yang dibaca

`document.py` di v16.63.1 sudah memuat isi `base_document.py` (file itu tinggal shim 8 baris), jadi `db_insert`,
`db_update`, `get_valid_dict`, dan `as_dict` dikutip dari `document.py`.

| Path:fungsi | Baris | Isi yang dipakai |
| --- | --- | --- |
| `frappe/model/document.py:Document.insert` | 677-766 | Urutan insert |
| `document.py:check_if_locked` / `is_locked` | 768-792 / 481-489 | Lock antrean (Submission Queue) |
| `document.py:save` / `_save` | 794-857 | Urutan update, `ignore_version = frappe.in_test` |
| `document.py:validate_amended_from`, `copy_attachments_from_amended_from` | 859-885 | Amend |
| `document.py:update_children`, `update_child_table` | 887-928 | DELETE `NOT IN`, lalu `db_update` per baris |
| `document.py:has_value_changed`, `get_value_before_save`, `get_doc_before_save` | 936-968 | API controller |
| `document.py:set_new_name` | 970-994 | Pemicu naming, `flags.name_set`, `__newname` |
| `document.py:set_title_field`, `update_single` | 1000-1035 | Single: `DELETE` + `INSERT` per field |
| `document.py:set_user_and_timestamp`, `set_docstatus` | 1037-1070 | `modified`, `owner`, `creation` child, `currently_saving` |
| `document.py:_validate` | 1072-1102 | Validasi bawaan, `optional_fields` |
| `document.py:validate_set_only_once` | 1147-1175 | `creation`/`owner` termasuk set-once |
| `document.py:validate_higher_perm_levels` | 1294-1317 | Reset field permlevel |
| `document.py:_set_defaults` | 1344-1359 | Template `new_doc` untuk dokumen dan baris baru |
| `document.py:check_if_latest` | 1361-1392 | `TimestampMismatchError` |
| `document.py:check_docstatus_transition`, `_check_transition_permission` | 1394-1437 | Tabel transisi |
| `document.py:set_parent_in_children`, `set_name_in_children`, `validate_update_after_submit` | 1439-1463 | |
| `document.py:_validate_links` | 1488-1507 | Dilewati untuk `cancel` |
| `document.py:run_method`, `run_notifications` | 1562-1643 | Dispatcher hook |
| `document.py:_submit`, `_cancel`, `submit`, `cancel`, `discard`, `delete` | 1645-1710 | |
| `document.py:run_before_save_methods`, `load_doc_before_save`, `run_post_save_methods` | 1712-1800 | Hook per action |
| `document.py:clear_cache`, `reset_seen`, `notify_update`, `db_set` | 1802-1897 | |
| `document.py:check_no_back_links_exist`, `save_version`, `hook` | 1903-1986 | Cek link saat cancel, Version, komposisi hook |
| `document.py:append`, `remove`, `_init_child` | 2460-2561 | `idx`, `__islocal` child |
| `document.py:get_valid_dict`, `as_dict`, `as_json` | 2603-2807 | Kolom tulis, key privat |
| `document.py:db_insert`, `db_update` | 2830-2963 | SQL INSERT/UPDATE, duplikat, data terlalu panjang |
| `document.py:_validate_update_after_submit`, `get_formatted`, `get_value` | 3396-3431, 3537-3568, 3656-3663 | |
| `document.py:clear_document_cache` | 4051-4070 | Redis `document_cache::*` (oracle) |
| `frappe/core/doctype/version/version.py:update_version_info`, `set_diff`, `for_insert`, `get_diff` | 29-225 | Bentuk diff |
| `frappe/utils/formatters.py:format_value` | 26-153 | Format nilai di diff |
| `frappe/model/delete_doc.py:delete_doc` | 24-249 | Urutan delete |
| `delete_doc.py:add_to_deleted_document`, `update_naming_series`, `delete_from_table`, `check_permission_and_not_submitted` | 252-327 | |
| `delete_doc.py:get_linked_docs`, `check_if_doc_is_linked`, `delete_dynamic_links`, `insert_feed` | 331-616 | |
| `frappe/model/naming.py:set_new_name`, `revert_series_if_last`, `_set_amended_name` | 141-198, 435-488, 561-578 | |
| `frappe/model/create_new.py:make_new_doc` | 34-47 | Template ber-`__islocal`/`__unsaved` |
| `frappe/model/docstatus.py:DocStatus` | 1-31 | `class DocStatus(int)` |
| `frappe/desk/form/save.py:savedocs`, `cancel`, `discard`, `send_updated_docs`, `set_local_name` | 16-117 | Endpoint Desk |
| `frappe/client.py:set_value`, `insert`, `insert_many`, `save`, `submit`, `cancel`, `delete`, `bulk_update`, `insert_doc`, `delete_doc` | 183-323, 538-579 | |
| `frappe/api/v1.py:create_doc`, `update_doc`, `delete_doc` | 42-70 | REST v1 tulis |
| `frappe/api/v2.py:create_doc`, `update_doc`, `delete_doc` | 174-217 | REST v2 tulis |
| `frappe/hooks.py:doc_events` | 221-277 | Hook `*` bawaan |
| `frappe/utils/global_search.py:update_global_search` | 244-288 | Antrean Redis `global_search_queue` |
| `frappe/desk/form/document_follow.py:_follow_document` | 28-80 | `follow_created_documents` |
| `frappe/core/doctype/comment/comment.py:Comment.validate`, `after_insert`, `on_update`, `notify_change` | 59-113 | Feed "Deleted" |
| `frappe/__init__.py:as_json` | 1437-1462 | `sort_keys`, `ensure_ascii`, indent 1 |
| `oracle/apps/karat_fixtures/karat_fixtures/hooks.py` | 1-9 | Tanpa `doc_events` |

Kode Karat yang dibaca:

- `crates/karat-doc/src/{lib,save,version,format,guard,controller,shadow,db,naming,validate}.rs`
- `crates/karat-desk/src/form/save.rs`
- `crates/karat-desk/src/{client.rs,rest/*}`
- `crates/karat-http/src/pipeline.rs` (`unported_endpoint`, commit/rollback)
- `crates/karat-core/src/ctx.rs`
- `crates/karat-sdk/src/{hooks,perm_hooks}.rs`
- `docs/m2/interfaces.md` bagian 6, 9, dan 13
- `docs/stubs.md`

## 2. Perilaku presisi

### 2.1 Pintu masuk dan operasinya

| Endpoint | Operasi upstream | Catatan |
| --- | --- | --- |
| `frappe.desk.form.save.savedocs` `action=Save` | `get_doc(dict)` lalu `doc.save()` (insert bila `__islocal` atau tanpa `name`) | Pesan hijau "Saved" [O-HTTP] |
| `savedocs action=Submit` | `doc.docstatus=1` lalu `doc.submit()` (atau `queue_submission` bila `meta.queue_in_background` dan scheduler aktif) | Pesan "Submitted" [O-HTTP] |
| `savedocs action=Update` | `doc.submit()` dengan docstatus sudah 1, menjadi `update_after_submit` | Pesan juga "Submitted" [O-HTTP] |
| `savedocs action=Cancel` | `get_doc(dict)`, lalu **`frappe.get_doc(doctype, name)` dari DB** (nilai klien dibuang), `docstatus=2`, `doc.save()` | Pesan hijau **"Saved"** (bug, `save.py:54`) [O-konsol] |
| `frappe.desk.form.save.cancel(doctype, name, workflow_state_fieldname, workflow_state)` | `get_doc`, (workflow state), `doc.cancel()` | Pesan merah "Cancelled", `docs`+`docinfo` [O-HTTP] |
| `frappe.desk.form.save.discard(doctype, name)` | `get_doc`, `doc.discard()` | Pesan merah "Discarded" [O-HTTP] |
| `frappe.client.insert`/`insert_many`/`save`/`submit`/`cancel`/`delete`/`set_value`/`bulk_update` | Lihat `client.py` baris 183-323 | `submit` dict lama tanpa `modified` menghasilkan `TimestampMismatchError` [O-konsol] |
| `POST /api/resource/<dt>` (v1) | `frappe.new_doc(dt, **data).insert()` | |
| `PUT /api/resource/<dt>/<n>` | `get_doc(for_update=True)`, `check_permission("write")`, `update(data)`, `save()`, lalu simpan induk bila child | |
| `DELETE /api/resource/<dt>/<n>` | `frappe.delete_doc(dt, n, ignore_missing=False)` | 202 `{"data":"ok"}` [O-HTTP] |
| `POST/PATCH/PUT/DELETE /api/v2/document/...` | `v2.py:174-217` (`delete` lewat `frappe.client.delete_doc`) | 202 `{"data":"ok"}` untuk DELETE [O-HTTP] |
| `run_doc_method`, `/api/resource/<dt>/<n>?run_method=submit`, v2 `.../method/submit` | Method whitelisted `Document.submit`/`cancel`/`discard` | Riset: S-HTTP-17. Nyata sejak S13 (`73a0281`, `c1a992b`); `rename`/`add_comment`/method controller tetap D-4 S-HTTP-21 |

Semua endpoint tulis di atas berjalan dalam satu transaksi request. Commit terjadi di akhir untuk metode tak-aman
(`app.py`). Callback after-commit (realtime, job, invalidasi cache) dijalankan sesudah commit.

### 2.2 Dispatcher hook (FR-DOC-2)

`Document.run_method(method)` (`document.py:1562`) melakukan langkah ini:

1. `method` yang diawali `_` ditolak dengan `Exception`.
2. `fn` memanggil `getattr(self, method)` bila `method in self.__dict__` atau atributnya callable. Akibatnya key
   klien bernama sama (mis. `"validate": 1`) menghasilkan `TypeError ... not callable`. Inilah mekanisme
   `karat-doc/src/shadow.rs`.
3. `Document.hook(fn)` menyusun komposisi (`document.py:1937-1986`) dengan urutan:
   - method controller;
   - `doc_events[doctype][method]`;
   - `doc_events["*"][method]`.

   Handler `doc_events` dipanggil `f(doc, method, *args)`. Handler tanpa argumen `method` dipanggil `f(doc)`
   (`_accepts_method_argument`). Selama handler berjalan, `frappe.db._disable_transaction_control += 1`, sehingga
   commit/rollback di dalam hook menjadi no-op. Nilai kembali digabung: dict di-`update`, nilai lain menimpa, dan
   `None` tidak mengubah apa pun.
4. Sesudah itu, untuk setiap method, `run_notifications(method)` (Notification aktif), `run_webhooks`,
   `run_server_script_for_doc_event`, dan `run_automations` dijalankan.

`doc_events` yang aktif di oracle [O-konsol: `frappe.get_doc_hooks()`]:

- Key: `*`, `Event`, `Contact`, `DocType`, `Page`, `DocShare`.
- `karat_fixtures` tidak menyumbang apa pun.
- Isi `*` (`hooks.py:221-260`):

| Event | Handler `*` |
| --- | --- |
| `after_insert` | `frappe.flow.triggers.dispatch` |
| `on_update` | `clear_doctype_notifications`, `process_workflow_actions`, `attach_files_to_document`, `assignment_rule.apply`, `assignment_rule.update_due_date`, `apply_permissions_for_non_standard_user_type`, `make_perm_log`, `sqlite_search.update_doc_index`, `flow.triggers.dispatch` |
| `on_submit` | `flow.triggers.dispatch` |
| `on_cancel` | `clear_doctype_notifications`, `process_workflow_actions`, `assignment_rule.apply`, `flow.triggers.dispatch` |
| `on_trash` | `clear_doctype_notifications`, `process_workflow_actions`, `sqlite_search.delete_doc_index`, `attachment_queue.unlink_deleted_document`, `flow.triggers.dispatch` |
| `on_update_after_submit` | `process_workflow_actions`, `assignment_rule.apply`, `assignment_rule.update_due_date`, `attach_files_to_document` |
| `on_change` | `milestone_tracker.evaluate_milestone` |
| `after_rename` | `clear_doctype_notifications` |
| `after_delete` | `permission_log.make_perm_log` |

Untuk KT Submittable, KT Parent, dan KT Simple, handler-handler ini hanya menjalankan SELECT [O-konsol, trace t1/t2]:

- `tabNotification`
- `tabDocument Naming Rule`
- `tabFlow Trigger`
- `tabAutomation Flow`
- `tabAssignment Rule` (dua kali)
- `tabMilestone Tracker`

Tidak ada INSERT/UPDATE dan tidak ada Activity Log. Event yang tidak dipakai lifecycle tetapi harus ada di daftar
`Event` Rust: `before_change` (dari `db_set`), `before_discard`, `on_discard`, `onload`, dan `before_rename`/`after_rename`
(rename, M6).

### 2.3 Insert (`Document.insert`, `document.py:677-766`)

Urutan langkah (insert biasa, `_action="save"`). Kecuali disebut lain, tiap langkah [O-konsol] untuk KT Submittable
dan KT Parent:

1. `flags.in_print` membuat proses keluar tanpa apa-apa. Lalu `flags.notifications_executed = []` diisi, dan
   argumen `ignore_permissions`/`ignore_links`/`ignore_mandatory` (bila bukan `None`) disalin ke `flags`.
2. `__islocal = True`.
3. `_set_defaults()`: `update_if_missing(frappe.new_doc(doctype, as_dict=True))`. Hanya key yang nilainya `None` di
   dokumen yang diisi, termasuk `__unsaved: 1` dari template (`create_new.py:45`). Untuk tiap baris child baru,
   template child diterapkan sama. Lewati bila `frappe.flags.in_import`.
4. `set_user_and_timestamp()` (bagian 2.12).
5. `set_docstatus()`: properti `docstatus` menjadi `DocStatus(value or 0)`, yaitu `int(value)` Python, dan
   disalin ke semua child.
6. `check_permission("create")`. Untuk user selain Administrator: `has_permission`, lalu `PermissionError` 403
   dengan `check_doctype_permission` dan `flags.error_message`.
7. `check_if_latest()` (bagian 2.11). Dokumen baru tidak punya `_doc_before_save`, sehingga
   `check_docstatus_transition(0)`: docstatus 0 menjadi `save`; 1 menjadi `submit` (cek izin `submit`);
   2 menjadi `DocstatusTransitionError`.
8. `_validate_links()`: semua Link dan Dynamic Link induk dan child, `LinkValidationError`/`CancelledLinkError`.
9. `run_method("before_insert")`.
10. `set_new_name()` (`naming.set_new_name` per dokumen):
    - `run_method("before_naming")`.
    - Bila ada `amended_from`, `_set_amended_name` dan **tanpa** `autoname`.
    - Selain itu Document Naming Rule, lalu `run_method("autoname")`, lalu opsi autoname, dengan fallback hash.
    - Dilanjutkan untuk tiap child: `before_naming`, `autoname`, nama hash.
    - Langkah ini dilewati bila `flags.name_set`.
11. `set_parent_in_children()`, `validate_higher_perm_levels()`.
12. `flags.in_insert = True`, `run_before_save_methods()` (bagian 2.5), `_validate()`, `set_docstatus()`, lalu
    `flags.in_insert = False`.
13. Penulisan:
    - Single memakai `update_single` (bagian 2.14).
    - Selain itu `db_insert()`: `INSERT INTO tab<dt> (kolom valid urut meta) VALUES (...)`.
    - Lalu `db_insert` per child (urutan `get_all_children`).
    - Duplikat PK menghasilkan `DuplicateEntryError`, dengan msgprint "Duplicate Name" "`{dt} <b>{name}</b> already exists`".
      Untuk autoname `hash`, nama diulang sampai 5 kali.
14. `reset_computed_child_tables()`, `run_method("after_insert")`.
15. `flags.in_insert = True`. Bila `amended_from`: `validate_amended_from()` ("Amendment Not Allowed" bila asalnya
    bukan docstatus 2) dan `copy_attachments_from_amended_from()` (SELECT `tabFile` [O-konsol]).
    `relink_mismatched_files`. `run_post_save_methods()` (bagian 2.5). `flags.in_insert = False`.
16. Hapus `__islocal` dan `__unsaved` dari **induk** saja. Child tetap membawa `__unsaved: 1` di `as_dict`.
17. `follow_created_documents` milik user truthy (dan bukan migrate/install/setup wizard) memicu `_follow_document`
    (bagian 2.18).

Urutan hook insert yang terekam [O-konsol]:

| Dokumen | Urutan |
| --- | --- |
| KT Submittable draft | `before_insert`, `before_naming`, `autoname`, `before_validate`, `validate`, `before_save`, INSERT, `after_insert`, `on_update`, `on_change` |
| KT Submittable docstatus 1 | `before_insert`, `before_naming`, `autoname`, `before_validate`, `validate`, `before_submit`, INSERT, `after_insert`, `on_update`, `on_submit`, `on_change` |
| KT Parent + 2 baris | `before_insert`, `before_naming`, `autoname` (induk), `KT Child.before_naming`, `KT Child.autoname` (dua kali), `before_validate`, `validate`, `before_save`, INSERT induk, INSERT child 1, INSERT child 2, `after_insert`, `on_update`, `on_change` |
| Amendment | `before_insert`, `before_naming` (**tanpa `autoname`**), `before_validate`, `validate`, `before_save`, INSERT, `after_insert`, (validate_amended_from), `on_update`, Version, `on_change` |

`flags.in_insert` bernilai True saat `before_validate`/`validate`/`before_save`, False saat `after_insert`, dan True
lagi saat `on_update`/`on_submit`/`on_change` [O-konsol]. Nilai ini dibaca `run_notifications`: event
"Value Change" tidak berlaku saat insert.

### 2.4 Save/update (`Document._save`, `document.py:798-857`)

1. `flags.in_print` membuat proses keluar. Lalu `flags.notifications_executed = []` dan
   `flags.ignore_version = frappe.in_test` (bila argumennya `None`).
2. `__islocal` atau tanpa `name` membuat proses pindah ke `insert()`.
3. `check_if_locked()`: lock file `<site>/locks/<signature>` dari antrean submit. Lock yang ada dan berumur kurang
   dari `DOCUMENT_LOCK_EXPIRY` menghasilkan `DocumentLockedError` "Document Queued".
4. `_set_defaults()` (hanya baris child baru), `_restore_masked_fields_from_db()`, dan
   `check_permission("write")`.
5. `set_user_and_timestamp()`, `set_docstatus()`, dan `check_if_latest()`. Langkah terakhir menentukan `_action`
   (`save`/`submit`/`update_after_submit`/`cancel`) dan menjalankan `SELECT * ... FOR UPDATE` induk dan tiap child
   table [O-konsol].
6. `set_parent_in_children()`, `set_name_in_children()` (baris baru tanpa nama: `before_naming` + `autoname` child
   [O-konsol]), `validate_higher_perm_levels()`, `_validate_links()` (dilewati untuk `cancel`).
7. `run_before_save_methods()`. `_validate()` kecuali `cancel`. `validate_update_after_submit()` bila
   `update_after_submit`. `set_docstatus()`.
8. Single memakai `update_single`. Selain itu `db_update()`:
   `UPDATE tab<dt> SET <semua kolom valid kecuali name>=%s WHERE name=%s` (semua kolom ditulis ulang, termasuk
   `owner`, `creation`, `idx`) [O-konsol].
9. `update_children()` untuk tiap field Table non-virtual:
   - `DELETE FROM tab<child> WHERE parent=%s AND parenttype=%s AND parentfield=%s [AND name NOT IN (<baris lama yang
     masih ada>)]`. Tanpa baris lama, semua baris dihapus. DocType di `flags.ignore_children_type` dilewati.
   - `db_update()` per baris: baris lama memakai UPDATE, baris baru (`__islocal`) memakai INSERT [O-konsol].
10. `reset_computed_child_tables()`, `run_post_save_methods()`, dan hapus `__unsaved` induk.

Hook update draft [O-konsol]: `before_validate`, `validate`, `before_save`, UPDATE (+ child), `on_update`, Version,
`on_change`.

### 2.5 `run_before_save_methods` dan `run_post_save_methods` per action

`run_before_save_methods` (`document.py:1712-1742`):

1. `reset_seen()` (bila `track_seen`): `UPDATE _seen = '["<user>"]'` tanpa mengubah `modified`.
2. `before_validate` untuk `save` dan `submit` saja. Langkah ini jalan **sebelum** pemeriksaan `ignore_validate`.
3. `flags.ignore_validate` membuat proses kembali di sini, termasuk melewati `set_title_field`.
4. Event per action:

| `_action` | Event |
| --- | --- |
| `save` | `validate`, `before_save` |
| `submit` | `validate`, `before_submit` |
| `cancel` | `before_cancel` |
| `update_after_submit` | `before_update_after_submit` |

5. `set_title_field()`.

`run_post_save_methods` (`document.py:1766-1800`):

1. Event per action:

| `_action` | Event |
| --- | --- |
| `save` | `on_update` |
| `submit` | `on_update`, `on_submit` |
| `cancel` | `on_cancel`, lalu `check_no_back_links_exist()` (`check_if_doc_is_linked(method="Cancel")` + dinamis; hanya dokumen **submitted** yang menahan, field `amended_from` diabaikan; dilewati bila `flags.ignore_links`) |
| `update_after_submit` | `on_update_after_submit` |

2. `clear_cache()`. Di oracle ini `DELETE` Redis `document_cache::<dt>::<name>`, diulang after-commit dan
   after-rollback [O-konsol].
3. `notify_update()` (bila `flags.notify_update` tidak False): `doc_update {modified, doctype, name}` ke room
   dokumen, plus `list_update {doctype, name, user}` bila DocType bukan `read_only`/`issingle`/`istable`. Keduanya
   `after_commit=True` [O-konsol].
4. `update_global_search(doc)`: `LPUSH global_search_queue` bila ada field `in_global_search` atau
   `show_name_in_global_search`, docstatus ≤ 1, dan dokumen tidak `disabled` [S].
5. `save_version()` (bagian 2.16).
6. `run_method("on_change")`.
7. Hapus `(doctype, name)` dari `frappe.flags.currently_saving`.

### 2.6 Submit dan update after submit

- Submit dari draft (`savedocs Submit`, `doc.submit()`, `frappe.client.submit`):
  - `docstatus=1` lalu `save()`. `check_docstatus_transition(0)` dengan `self.docstatus=1` menghasilkan
    `_action="submit"` dan `_check_transition_permission("submit")`. Fungsi itu memanggil
    `check_permission("submit")` pada nilai baru, lalu `frappe.has_permission(dt, "submit", doc_before_save,
    throw=True)` pada dokumen lama.
  - Hook [O-konsol]: `before_validate`, `validate`, `before_submit`, UPDATE, `on_update`, `on_submit`, Version
    `[["docstatus",0,1]]`, `on_change`.
- Submit dokumen baru (`insert` dengan docstatus 1, `frappe.client.submit` dengan dict baru): jalurnya `insert`
  dengan `_action="submit"`, tanpa Version [O-konsol].
- Update after submit (`savedocs Update`, `save()` pada docstatus 1):
  - `check_docstatus_transition(1)` dengan `self.docstatus=1` menghasilkan `_action="update_after_submit"` dan cek
    izin `submit`.
  - Hook [O-konsol]: `before_update_after_submit` (tanpa `before_validate`), `_validate()` tetap jalan,
    `validate_update_after_submit()`, UPDATE, `on_update_after_submit`, Version (bila ada diff), `on_change`.
  - `validate_update_after_submit()` (`document.py:3396-3431`) memuat ulang dokumen (`SELECT *` kedua, tanpa
    `FOR UPDATE` [O-konsol]). Untuk tiap key `as_dict()` yang field-nya tidak `allow_on_submit` dan tidak virtual:
    - Bila nilai lama atau baru truthy dan `cast_fieldtype(nilai_baru) != nilai_db`, hasilnya
      `UpdateAfterSubmitError` dengan judul "Cannot Update After Submit" dan pesan
      `"{Row #idx: atau ''} Not allowed to change <strong>{label}</strong> after submission from <strong>{db}</strong> to <strong>{baru}</strong>"`.
    - Contoh nyata dengan spasi di depan: `" Not allowed to change <strong>Amount</strong> after submission from <strong>7.5</strong> to <strong>99.0</strong>"`.
      Nilainya `str()` Python dari float hasil `flt` [O-HTTP].
    - Untuk field Table, hanya jumlah barisnya yang dibandingkan. Baris baru di tabel `allow_on_submit` tidak
      divalidasi.
    - `flags.ignore_validate_update_after_submit` melewati seluruh langkah ini.
  - Update tanpa perubahan tetap menulis UPDATE dengan `modified` baru, tetapi tanpa Version [O-HTTP].
- Docstatus 0 dikirim untuk dokumen submitted (`savedocs Save`) menghasilkan `DocstatusTransitionError`
  "Cannot change docstatus from 1 (Submitted) to 0 (Draft)", 417 tanpa `_server_messages` [O-HTTP].

### 2.7 Cancel

- `doc.cancel()`/`_cancel()` menetapkan `docstatus=2` lalu `save()`. `check_docstatus_transition(1)` dengan
  `self.docstatus=2` menghasilkan `_action="cancel"` dan cek izin `cancel`, dua kali seperti submit.
- Hook [O-konsol]: `before_cancel` (tanpa `before_validate`, tanpa `_validate`, tanpa `_validate_links`), UPDATE,
  `on_cancel`, `check_no_back_links_exist`, Version `[["docstatus",1,2]]`, `on_change`.
- `check_no_back_links_exist` menjalankan banyak SELECT `get_link_fields`/`get_dynamic_link_map` untuk semua
  DocType [O-konsol].
- Cancel dokumen yang sudah cancelled: previous docstatus 2 menghasilkan `ValidationError`
  "Cannot edit cancelled document", 417 tanpa `_server_messages`. Hal yang sama berlaku untuk `savedocs Save` pada
  dokumen cancelled [O-HTTP].
- `savedocs Cancel` memuat ulang dokumen dari DB sehingga nilai klien diabaikan. Version-nya hanya
  `[["docstatus",1,2]]` dan pesannya "Saved" hijau [O-konsol].
- `frappe.desk.form.save.cancel` mengisi `workflow_state` bila workflow aktif (DocType fixture tanpa workflow) dan
  memakai `queue_submission` bila `queue_in_background` [S].

### 2.8 Discard (`document.py:1675-1693`)

1. `_action="discard"`, `check_if_locked()`, `set_user_and_timestamp()` (memasukkan dokumen ke `currently_saving`),
   `check_if_latest()` (cek `modified` tetap jalan, transisi docstatus dilewati).
2. Docstatus selain draft menghasilkan `ValidationError(_("Only draft documents can be discarded"), docstatus)`,
   sehingga pesan `str(exc)` berbentuk repr tuple `('Only draft documents can be discarded', 1)` [O-konsol].
3. `has_permission(dt, "write", name, throw=True)` bila tidak `ignore_permissions`.
4. `run_method("before_discard")`. `db_set("docstatus", 2)`:
   - `modified` **tidak** diperbarui lagi karena dokumen ada di `currently_saving`; nilai dari langkah 1 dipakai.
   - `load_doc_before_save` sudah ada.
   - `run_method("before_change")`.
   - `UPDATE tab<dt> SET docstatus=2, modified=%s, modified_by=%s WHERE name=%s` [O-konsol].
   - `run_method("on_change")`.
5. `del _action`, `run_method("on_discard")`.
6. Hasil [O-HTTP]: **tanpa** Version, **tanpa** realtime `doc_update`/`list_update` (`db_set(notify=False)`), dan
   `clear_document_cache` dari `set_value`. Respons `desk discard`: `docs` (docstatus 2) + `docinfo` + pesan merah
   "Discarded".

### 2.9 Amend

Desk membuat salinan di klien (`frappe.model.copy_doc`) dan mengirim `savedocs Save` dengan dokumen baru yang
membawa `amended_from=<asal>`. Server hanya melihat insert [O-HTTP]:

- Naming: `_set_amended_name`. Asal tanpa `amended_from` menghasilkan `<asal>-1`. Asal yang sudah amendment
  `X-n` menghasilkan `X-(n+1)`. Bila `Amended Document Naming Settings`/`default_amend_naming` bernilai
  "Default Naming", seri biasa dipakai. `autoname` tidak dipanggil.
- `validate_amended_from` dan salin lampiran dijalankan setelah `after_insert`.
- Version dibandingkan dengan `frappe.get_doc(dt, amended_from)`:
  `[["amended_from","","KTS-00008"],["name","KTS-00008","KTS-00008-1"],["docstatus",2,0]]`. Field yang sama
  (`title`, `amount`) tidak muncul. Link di-`cstr`, jadi `None` menjadi `""` [O-HTTP].
- Untuk child table di diff amend, baris lama dicocokkan lewat atribut `_amended_from` baris baru
  (`old_row_name_field`). Tanpa atribut itu, semua baris menjadi `added` dan baris lama `removed` [S].
- Menghapus dokumen asal selama amendment masih ada: `get_linked_docs(method="Delete")` menemukan
  `amended_from` di dokumen lain, sehingga `LinkExistsError` 417 [O-HTTP].

### 2.10 Delete (`delete_doc.py:24-249`, DocType selain `DocType` dan bukan virtual)

Pemanggil: REST v1 (`ignore_missing=False`), v2 dan `frappe.client.delete` (lewat `client.delete_doc`; child table
dihapus lewat induk lalu `parent.save()`), dan `Document.delete()`.

1. `frappe.db.exists(dt, name)` (`SELECT name ... LIMIT 1`). Bila tidak ada, hasilnya `DoesNotExistError` (404)
   untuk `ignore_missing=False`, atau `return False`.
2. `SELECT name ... FOR UPDATE NOWAIT` [O-konsol]. Bila terkunci, hasilnya `QueryTimeoutError` dengan
   "This document can not be deleted right now as it's being modified by another user. Please try again after
   some time."
3. `get_doc` (+ child), `update_flags`.
4. `check_permission_and_not_submitted`: user selain Administrator dan tanpa `ignore_permissions` menjalani
   `check_permission("delete")`. Bila `is_submittable` dan docstatus 1, msgprint `raise_exception` "`{dt} {name}:
   Submitted Record cannot be deleted. You must <a href='https://docs.frappe.io/erpnext/user/manual/en/delete-submitted-document' target='_blank'> Cancel </a> it first.`"
   (417). Di `_server_messages`, HTML-nya sudah dibersihkan menjadi `href=\"...\" rel=\"noopener noreferrer\"`,
   sedangkan `exception` memuat teks mentah [O-HTTP].
5. `flags.force_delete`. Kecuali `ignore_on_trash`: `run_method("on_trash")`, `flags.in_delete=True`,
   `run_method("on_change")`. Keduanya jalan **sebelum** cek link [O-konsol].
6. Kecuali `force`, `check_if_doc_is_linked` + `check_if_doc_is_dynamically_linked` menghasilkan `LinkExistsError`
   "Cannot delete or cancel because {dt} <a href=...>{name}</a> is linked with {dt2} <a ...>{name2}</a> " (spasi
   di akhir). DocType yang punya field `enabled`/`disabled` mendapat pesan "You can disable this {0} instead of
   deleting it." [O-HTTP untuk varian pertama].
7. `update_naming_series(doc)`: autoname `naming_series:` memakai `doc.naming_series`. Selain
   `Prompt`/`field`/`hash`/`autoincrement`, `revert_series_if_last(meta.autoname, name)` dipakai:
   `SELECT current FROM tabSeries WHERE name=<prefix> FOR UPDATE`, lalu `UPDATE ... current-1` bila nomor nama sama
   dengan `current` [O-konsol]:
   - `KTS-00009` (current 9) menjadi 8.
   - `KTS-00008-1` tidak di-revert (`cint("00008-1")=0`).
   - `format:KTP-{#####}` di-SELECT dengan kunci `'format:KTP-{#####}'` yang tidak ada, jadi tidak pernah di-revert.
8. `delete_from_table`:
   - `DELETE FROM tab<dt> WHERE name=%s`. Untuk Single, yang dihapus `tabSingles`.
   - Lalu `DELETE FROM tab<child> WHERE parenttype=%s AND parent=%s` untuk tiap child table non-virtual [O-konsol].
9. `run_method("after_delete")`.
10. `remove_all(dt, name, from_delete=True)`: SELECT `tabFile` lampiran, lalu hapus File (controller File, M4)
    [O-konsol untuk SELECT].
11. `frappe.enqueue("frappe.model.delete_doc.delete_dynamic_links", doctype, name, enqueue_after_commit=True)`
    [O-konsol]. Job ini (`delete_doc.py:542-558`):
    - Menghapus baris `Submission Queue`, `ToDo` (`reference_type`), `Email Unsubscribe`, `DocShare`, `Version`,
      `Comment`, `View Log`, `Document Follow`, dan `Notification Log` milik dokumen itu.
    - Menghapus `Communication Link`.
    - Mengosongkan referensi `Communication` dan `Activity Log` (`reference_*` dan `timeline_*`) menjadi NULL.
    - Di oracle, worker sudah menyelesaikannya saat SELECT pertama sesudah respons (Version 0 baris) [O-HTTP].
12. `DELETE FROM __Auth WHERE doctype AND name` (password), `clear_cache` (Redis `document_cache`),
    `DELETE FROM __global_search WHERE doctype AND name`, `DELETE FROM tabTag Link WHERE document_type AND
    document_name` [O-konsol].
13. Kecuali `delete_permanently`, `add_to_deleted_document`:
    - `frappe.get_doc(doctype="Deleted Document", deleted_doctype, deleted_name, data=doc.as_json(),
      owner=session.user).db_insert()`.
    - **Hanya** `db_insert`: `before_naming` dan `autoname` untuk nama hash, tanpa validate atau Version.
    - `data` = `frappe.as_json(doc.as_dict())`: indent 1, `sort_keys`, `ensure_ascii`, separator `(",", ": ")`,
      null dipertahankan, child di key field Table, key privat truthy (`_user_tags`, `_liked_by`, ...) ikut
      [O-HTTP/O-konsol].
14. Kecuali `frappe.flags.in_patch`:
    - `notify_update()`: `doc_update` membawa `modified` lama + `list_update`.
    - `insert_feed(doc)`: `Comment` insert penuh dengan `ignore_permissions`, `comment_type="Deleted"`,
      `reference_doctype=dt`, `subject="{dt} {name}"`, `reference_name` NULL, `content` NULL.
      `Comment.validate` mengisi `comment_email = session.user`; `full_name` bukan kolom.
    - `insert_feed` dilewati untuk DocType dengan `no_feed_on_delete` (Comment sendiri) [O-HTTP].

Hook delete [O-konsol]: `on_trash`, `on_change` (`in_delete=True`), (cek link), DELETE, `after_delete`, lalu
`Deleted Document.before_naming`/`autoname`, lalu lifecycle insert `Comment` lengkap.

### 2.11 `check_if_latest` dan transisi docstatus

`check_if_latest` (`document.py:1361-1392`):

1. `load_doc_before_save(raise_exception=True)`: `frappe.get_doc(dt, name, for_update=True)` untuk dokumen lama.
   Dokumen yang sudah dihapus menghasilkan `DoesNotExistError`. Tiap baris child mendapat `_doc_before_save` baris
   lama dengan nama yang sama.
2. Tanpa `_action`, `_action="save"` dipakai.
3. Tanpa dokumen lama (insert, bukan discard): `check_docstatus_transition(0)`.
4. Bila `get_datetime(previous.modified) != get_datetime(self._original_modified)`, msgprint `raise_exception`
   `TimestampMismatchError` "Error: {name} ({dt}) has been modified after you have opened it. Please refresh to
   get the latest document.", 417 dengan `_server_messages` [O-HTTP].
   - `_original_modified` adalah nilai `modified` dari klien sebelum ditimpa.
   - Klien yang tidak mengirim `modified` (mis. `frappe.client.submit` dict parsial) gagal di sini [O-konsol].
   - REST `update_doc` memuat dokumen dari DB dulu, jadi `modified` klien hanya ikut bila dikirim.
5. Bukan Single dan bukan discard: `check_docstatus_transition(previous.docstatus)`.

Tabel `check_docstatus_transition(to=docstatus lama)` dengan `self.docstatus` = nilai baru:

| Lama \ baru | 0 | 1 | 2 | lain |
| --- | --- | --- | --- | --- |
| 0 (atau insert) | `save` | `submit` + izin submit | `DocstatusTransitionError` "Cannot change docstatus from 0 (Draft) to 2 (Cancelled)" | `ValidationError(("Invalid docstatus", n))` |
| 1 | `DocstatusTransitionError` "Cannot change docstatus from 1 (Submitted) to 0 (Draft)" | `update_after_submit` + izin submit | `cancel` + izin cancel | `ValidationError` tuple |
| 2 | `ValidationError` "Cannot edit cancelled document" (apa pun nilai baru) | sama | sama | sama |

Koersi `docstatus` memakai `DocStatus(value or 0)` = `int()` Python, bukan `cint` [O-HTTP lewat REST v1 POST]:

| Nilai | Hasil |
| --- | --- |
| `"abc"` | 500 `ValueError: invalid literal for int() with base 10: 'abc'` |
| `3` | 417 `ValidationError: ('Invalid docstatus', 3)` tanpa `_server_messages` |
| `2` | 417 `DocstatusTransitionError` |

Nilai berikut hanya dari source [S]:

| Nilai | Hasil |
| --- | --- |
| `"1.0"` | `ValueError` |
| `1.7` | 1 |
| `true` | 1 |
| `""`/`null` | 0 |
| list | `TypeError` |

Seri tidak terpakai karena gagal sebelum naming [O-HTTP].

### 2.12 `set_user_and_timestamp`, `modified`, `owner`

`document.py:1037-1063`:

1. `_original_modified = self.modified`.
2. Kecuali (`flags.keep_user_and_timestamp` dan `modified` sudah ada): `modified = now()` (mikrodetik, zona waktu
   sistem) dan `modified_by = session.user`.
3. Dokumen baru, kecuali install/patch/migrate atau (`keep_user_and_timestamp` dan `creation` ada):
   `creation = modified`, `owner = modified_by`. Nilai `owner`/`creation` dari klien ditimpa.
4. Untuk tiap child:
   - `modified` dan `modified_by` = induk.
   - `owner` diisi induk bila kosong.
   - `creation` diisi `creation` **induk** bila kosong. Baris yang ditambahkan belakangan pun memakai `creation`
     induk: baris baru `KTP-00001` mendapat `creation 2026-12-01 03:00:01.000001` [O-konsol].
5. `frappe.flags.currently_saving.append((dt, name))`. Untuk insert, `name` masih `None` sehingga yang masuk
   adalah `(dt, None)`. Setelah naming, `run_post_save_methods` mencoba menghapus `(dt, name)` yang tidak ada di
   list. Efeknya hanya pada `db_set` di hook (tidak menaikkan `modified`); request-scoped [S].

`modified_by` mengikuti user yang melakukan aksi. Contoh: cancel oleh `user_limited` menghasilkan
`modified_by=user_limited@example.com` sementara `owner` tetap Administrator [O-HTTP].

### 2.13 Child table dalam lifecycle

- Konstruksi dari dict: `init_child_tables`, lalu `extend`, lalu `append`, lalu `_init_child` (`document.py:2533`):
  - `parent`, `parenttype`, `parentfield` ditimpa dari induk.
  - `docstatus` `None` menjadi 0.
  - Baris tanpa `name` mendapat `__islocal=1` + `__temporary_name` hash 10.
  - `append` hanya mengisi `idx = len(table)` bila `idx` falsy; **tidak** ada penomoran ulang. `idx` 5 dari klien
    tersimpan 5 [O-konsol].
- `savedocs` `set_local_name`: baris `__islocal` mendapat `localname = name` lalu `name = None`. Nama hash diberikan
  `set_new_name` child.
- `_set_defaults` menerapkan template child (default field + `__unsaved: 1` + `__islocal: 1`) ke baris baru.
- `set_docstatus` dan `set_user_and_timestamp` disalin ke child, begitu juga `set_parent_in_children`.
- Penulisan update: DELETE `NOT IN`, lalu UPDATE baris lama, lalu INSERT baris baru, dalam urutan list [O-konsol].
  Baris yang dihapus klien hilang. Baris yang dibalik urutannya hanya berubah `idx`-nya **tanpa** Version.
- Respons memuat child lengkap dengan `doctype` dan `__unsaved: 1` untuk baris baru, tanpa `localname` baris
  [O-konsol].
- `frappe.client.insert` dengan dict child (`parenttype`, `parent`, `parentfield` wajib; bila tidak,
  `ValidationError` "Parenttype, Parent and Parentfield are required to insert a child record") memanggil
  `parent.append()` lalu `parent.save()`, dan mengembalikan **induk**.
- `frappe.client.delete` untuk child memanggil `parent.remove(row)` (yang menomori ulang `idx`) lalu
  `parent.save()`. Hasilnya Version `removed` [O-konsol]. Tanpa izin write induk, hasilnya `DoesNotExistError`.

### 2.14 Single (`update_single`, `document.py:1020-1035`)

Single ditulis ulang seluruhnya [O-konsol, KT Single, rollback]:

- `DELETE FROM tabSingles WHERE doctype=%s`, lalu satu `INSERT INTO tabSingles (doctype, field, value)` per key
  `get_valid_dict()`. Urutan barisnya `name`, `owner`, `creation`, `modified`, `modified_by`, `docstatus`, `idx`,
  lalu field.
- `creation` ditulis NULL karena `is_new()` palsu saat update. `idx` ditulis sebagai teks `"0"`, docstatus int 0.
- `frappe.db.value_cache.pop(dt)` dijalankan.
- Karat juga harus memanggil `singles::invalidate` saat menulis dan `singles::clear_cache` setelah commit (M2-D4,
  interfaces.md bagian 13). Hasil M3 (`b3d4665`, temuan review L5-02): `update_single` dan cabang Single di
  `delete_from_table` mendaftarkan invalidasi lewat `single.rs:invalidate_after_tx` ke antrean after-commit **dan**
  after-rollback, karena `frappe.db.value_cache` upstream hidup per request sehingga nilai yang tidak pernah di-commit
  tidak pernah menetap; sisa di `karat-db` (L1 diisi dari transaksi yang sudah menulis `tabSingles`) dicatat di
  `docs/m3/report.md` bagian isu terbuka.

### 2.15 Flags

| Flag | Efek | Verifikasi |
| --- | --- | --- |
| `ignore_permissions` | Melewati `check_permission`, `_check_transition_permission` kedua, `validate_higher_perm_levels`, cek delete | [S]; Version insert memakai ini [O-konsol] |
| `ignore_validate` | Hanya melewati event `validate`/`before_save`/`before_submit`/`before_cancel`/`before_update_after_submit` dan `set_title_field`; `before_validate` dan `_validate()` (mandatory dsb.) tetap jalan | [O-konsol]: tanpa `title` tetap `MandatoryError` |
| `ignore_mandatory` | `_validate_mandatory` dilewati | [O-konsol]: KT Simple tanpa title tersimpan |
| `ignore_links` | `_validate_links` dan `check_no_back_links_exist` dilewati | [O-konsol]: `user="nobody@x"` tersimpan |
| `ignore_version` | `save_version` dilewati. `save()` menimpanya dengan `frappe.in_test` bila argumen `None`, jadi flag yang di-set manual sebelum `save()` **hilang** | [S] |
| `ignore_validate_update_after_submit` | Melewati `validate_update_after_submit` | [S] |
| `ignore_children_type` | Child DocType itu tidak di-DELETE di `update_child_table` | [S] |
| `keep_user_and_timestamp` | Mempertahankan `modified`/`creation` yang sudah ada | [S] |
| `notify_update` (default True) | False membuat `notify_update` di post-save dilewati | [S] |
| `name_set` | `set_new_name` dilewati (v2 `create_doc` dengan `name` str/int) | [S] |
| `in_insert`, `in_delete` | Dibaca `run_notifications` dan controller | [O-konsol] |
| `updater_reference`, `via_data_import` | Masuk diff Version; `updater_reference` membuat Version untuk insert (`for_insert`) | [S]; tidak terjangkau HTTP untuk fixture |
| `ignore_on_trash`, `force`, `delete_permanently`, `for_reload` | Argumen `delete_doc` | [S] |

Flag dari klien: REST v1/v2 `update_doc` membuang key `flags`, dan `bulk_update` juga. Untuk `frappe.client.insert`
dan `savedocs`, `flags` termasuk `RESERVED_KEYWORDS` di `Document.update`, jadi diabaikan (sudah ada di `karat-doc`).

### 2.16 Version (FR-DOC-9)

`save_version` (`document.py:1911-1935`):

- Tidak ada Version bila salah satu berlaku: tanpa `meta.track_changes`, doctype `Version`, `flags.ignore_version`,
  `frappe.flags.in_install`, atau (tanpa `_doc_before_save` dan `in_patch`).
- `doc_to_compare` = `_doc_before_save`. Bila kosong dan ada `amended_from`, dipakai `get_doc(dt, amended_from)`.
- Tanpa pembanding dan tanpa `updater_reference`, proses kembali tanpa Version. Ini kasus semua insert biasa
  [O-HTTP].
- `version.update_version_info(old, new)`: `set_diff` atau `for_insert`, lalu `version.insert(ignore_permissions=True)`.
  Insert ini menjalani lifecycle penuh Version: `before_insert`, ..., `on_update` dengan semua hook `*`,
  `notify_update` (`doc_update` + `list_update` untuk Version), lalu `on_change` [O-konsol].

Bentuk `data` = `frappe.as_json(diff, indent=None, separators=(",", ":"))`: `sort_keys=True`, `ensure_ascii=True`
(non-ASCII menjadi `\uXXXX`), kompak. Key teratas berurutan `added`, `changed`, `data_import`, `removed`,
`row_changed`, `updater_reference`, ditambah `impersonated_by`/`audit_user` bila ada di sesi.

`get_diff(old, new)` (`version.py:102-225`):

1. Untuk tiap `df` di `new.meta.fields`, kecuali no-value non-Table dan virtual:
   1. Link/Dynamic Link di-`cstr` (`None` menjadi `""`). Kosong (`""`) di Date/Datetime/Time dengan lama `None`
      menjadi `None`.
   2. Field Table: baris baru dicocokkan dengan nama baris lama.
      - Tidak cocok: `added.append([fieldname, row.as_dict()])`. Isinya `__unsaved` bila ada, kunci terurut.
      - Cocok: `get_diff(for_child=True)`. Bila ada `changed`, `row_changed.append((fieldname, index_baru, row.name, changed))`.
        Urutannya index **lalu** nama, berlawanan dengan docstring.
      - Baris lama yang tidak ditemukan: `removed.append([fieldname, row.as_dict()])`.
   3. Nilai lain yang `!=` (semantik Python, `0 == 0.0`): bila fieldtype bukan Markdown Editor/Text Editor/Code/HTML
      Editor, tiap sisi yang **truthy** diganti `get_formatted`. Bila setelah format masih berbeda:
      - Link ke DocType ber-`show_title_field_in_link` memakai judul (`frappe.db.get_values`).
      - Selain itu `changed.append((fieldname, old, new))`.
2. Bukan child: `name` lalu `docstatus` ditambahkan mentah bila berbeda.
3. Diff kosong menghasilkan `None`, sehingga Version tidak dibuat.

Contoh nyata:

- Update title+amount [O-HTTP]:
  `{"added":[],"changed":[["title","research-lc-http-1","research-lc-http-1b"],["amount","Rp 5,00","Rp 7,50"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}`
- Submit: `[["docstatus",0,1]]`. Cancel: `[["docstatus",1,2]]`. Amend: `[["amended_from","","KTS-00008"],["name","KTS-00008","KTS-00008-1"],["docstatus",2,0]]` [O-HTTP].
- Child [O-konsol, KT Parent, satu save: ubah qty baris 1, hapus baris 2, tambah baris "c", total 5 ke 6]:

```json
{"added":[["items",{"__unsaved":1,"amount":0.0,"creation":"2026-12-08 08:43:43.585489","docstatus":0,"doctype":"KT Child","idx":2,"item":"c","modified":"2026-12-08 08:43:43.725913","modified_by":"Administrator","name":"i0toiiphe0","owner":"Administrator","parent":"KTP-00013","parentfield":"items","parenttype":"KT Parent","qty":5.0,"rate":0.0}]],"changed":[["total","Rp 5,00","Rp 6,00"]],"data_import":null,"removed":[["items",{"amount":0.0,"creation":"2026-12-08 08:43:43.585489","docstatus":0,"doctype":"KT Child","idx":2,"item":"b","modified":"2026-12-08 08:43:43.585489","modified_by":"Administrator","name":"i0s7k2bilr","owner":"Administrator","parent":"KTP-00013","parentfield":"items","parenttype":"KT Parent","qty":3.0,"rate":4.0}]],"row_changed":[["items",0,"i0s034l8um",[["qty","1","7"]]]],"updater_reference":null}
```

Hal yang perlu dicatat dari contoh di atas:

- Float tanpa `options` diformat dengan presisi 0 bila bagian desimalnya nol (`"1"`, `"7"`).
- Currency memakai mata uang default `IDR`, `number_format` `#.###,##`, simbol `Rp` (System Settings snapshot).
- Data dan Select memakai teks apa adanya (`_()` identitas untuk `en`). Date memakai `date_format` (`07-12-2026`).
- Int memakai `cstr(cint(v))` (`"3"`).
- Text sederhana: `\n` menjadi `<br>`.

Format lengkap ada di `formatters.py:26-153`. M1 sudah mem-port sebagian (`karat-doc/src/format.rs`, S-DOC-06
menyisakan Datetime, Time, Duration, Markdown, Table MultiSelect, dan Currency ber-`options`).

`docinfo.versions` di respons `savedocs`/`cancel` menampilkan 10 Version terbaru (`name`, `owner`, `creation`,
`data`, urut `creation desc`) [O-HTTP].

### 2.17 API untuk controller Rust

Controller yang di-port kelak membutuhkan padanan fungsi berikut [S]:

- `get_doc_before_save()`.
- `has_value_changed(f)`: True bila tidak ada dokumen lama. Datetime/date/timedelta lama membuat nilai baru
  dikonversi dulu.
- `get_value_before_save(f)`.
- `db_set(f, v, update_modified, notify, commit)`. Langkahnya: `before_change`, `frappe.db.set_value`, `on_change`,
  tanpa Version. `modified` tidak naik bila dipanggil dari hook post-save (`currently_saving`).
- `flags`, dan `_action`, yang dibaca controller ERPNext secara luas.

### 2.18 Efek samping per operasi

| Tabel/state | Insert | Update | Submit | UAS | Cancel | Discard | Delete |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `tab<dt>` (+child) | INSERT | UPDATE semua kolom; child DELETE/UPDATE/INSERT | UPDATE | UPDATE | UPDATE | UPDATE `docstatus, modified, modified_by` | DELETE induk + child |
| `tabVersion` | Tidak (kecuali amend/`updater_reference`) | Bila ada diff | `[docstatus,0,1]` | Bila ada diff | `[docstatus,1,2]` | Tidak | Dihapus job after-commit |
| `tabSeries` | `+1` sesuai autoname (topik naming) | Tidak | Tidak | Tidak | Tidak | Tidak | `-1` bila nomor terakhir |
| `tabDeleted Document` | | | | | | | INSERT (kecuali `delete_permanently`) |
| `tabComment` | | | | | | | INSERT `Deleted`; baris lain milik dokumen dihapus job |
| `tabActivity Log` | Tidak ada | Tidak ada | Tidak ada | Tidak ada | Tidak ada | Tidak ada | Referensi di-NULL-kan job |
| `tabToDo` | Hanya lewat Assignment Rule (dipagari) | sama | sama | sama | sama (`close_all_assignments`) | | Dihapus job |
| `_user_tags`, `_assign`, `_liked_by`, `_comments` | Tidak termasuk kolom valid, jadi tidak ditulis (NULL) | Tidak disentuh | | | | | `tabTag Link` dihapus |
| `_seen` | | `reset_seen` bila `track_seen` | sama | sama | sama | | |
| `tabDocument Follow` | Bila `follow_created_documents` | | | | | | Dihapus job |
| `__Auth`, `__global_search` | Password field dan antrean global search | sama | | | | | DELETE |
| `tabFile` | Salin lampiran saat amend | | | | | | `remove_all` |

`tabActivity Log` tidak pernah ditulis lifecycle dokumen: tidak ada INSERT di semua trace [O-konsol].
`_user_tags`/`_assign` tidak termasuk `get_valid_dict` (`meta.get_valid_fields` hanya default + field data)
[O-konsol SQL INSERT/UPDATE tanpa kolom itu].

Redis:

- **Oracle**: `document_cache::<dt>::<name>` dihapus (sekarang + after-commit + after-rollback); `notifications::<dt>`
  (client cache); `global_search_queue`; pub/sub realtime; antrean RQ (`delete_dynamic_links`).
- **Karat** tidak meng-cache dokumen (S-DOC-09) dan difftest tidak membandingkan Redis. Yang wajib di M3 hanya:
  - invalidasi Single (`singles::*`) saat Single ditulis;
  - invalidasi cache per request `karat-perm`/defaults yang memang berasal dari DocType yang ditulis. Ini topik
    permission tulis; menyimpan dokumen KT tidak mengubah apa pun.

Realtime: setiap save/submit/cancel/delete menghasilkan `doc_update` + `list_update` after-commit. Version dan
Comment yang di-insert ikut mempublikasikan event sendiri. Discard tidak menghasilkan apa pun [O-konsol]. Kirimnya
M4 (S-DOC-09), tetapi antreannya sebaiknya dibangun di M3.

Global search: dipagari S-DOC-08 (tidak ada field `in_global_search` di fixture).

Follow:

- `_follow_document` (`document_follow.py:28-80`) berlaku bila `User.follow_created_documents`.
- Ia kembali tanpa efek untuk DocType tertentu/log, DocType tanpa `track_changes` (toast "Can't follow since
  changes are not tracked."), Administrator (toast "Administrator can't follow"), user tanpa izin read, dan user
  dengan `document_follow_notify=0` (toast).
- Selain itu `Document Follow` di-insert dengan toast "Following document {0}". Toast adalah msgprint `alert`, jadi
  muncul di `_server_messages`.
- Semua user uji bernilai 0 [O-DB].

### 2.19 Respons dan error

| Kasus | Status | `exc_type` | `_server_messages` | Bukti |
| --- | --- | --- | --- | --- |
| `savedocs` sukses | 200 | | Saved/Submitted (hijau, `alert`) | [O-HTTP] |
| desk `cancel`/`discard` sukses | 200 | | Cancelled/Discarded (merah, `alert`) | [O-HTTP] |
| REST v1/v2 DELETE sukses | 202 `{"data":"ok"}` | | | [O-HTTP] |
| `modified` basi | 417 | `TimestampMismatchError` | ada (`raise_exception`, `__frappe_exc_id`) | [O-HTTP] |
| docstatus 1 ke 0 | 417 | `DocstatusTransitionError` | tidak ada | [O-HTTP] |
| Edit dokumen cancelled | 417 | `ValidationError` "Cannot edit cancelled document" | tidak ada | [O-HTTP] |
| Ubah field non-`allow_on_submit` | 417 | `UpdateAfterSubmitError` | ada, judul "Cannot Update After Submit" | [O-HTTP] |
| Hapus dokumen submitted | 417 | `ValidationError` | ada, HTML dibersihkan | [O-HTTP] |
| Hapus dokumen yang dirujuk | 417 | `LinkExistsError` | ada, HTML dibersihkan | [O-HTTP] |
| `docstatus` 3 / `"abc"` | 417 / 500 | `ValidationError` tuple / `ValueError` | tidak ada | [O-HTTP] |
| Discard non-draft | 417 | `ValidationError` tuple | tidak ada | [O-konsol] |
| Tanpa izin | 403 | `PermissionError` | "User ... does not have doctype access via role permission for document ..." (user_website, submit) | [O-konsol] |
| Dokumen tidak ada (REST v1 DELETE, `client.delete`) | 404 | `DoesNotExistError` | ada | [S] |

Body sukses `savedocs`, `cancel`, dan `discard` berbentuk `{"docs":[<as_dict + localname untuk dokumen baru>],
"docinfo":{...}, "_server_messages":"[...]"}`. `docinfo` dihitung **setelah** simpan [O-HTTP].

### 2.20 Administrator dan user terbatas

| Aspek | Administrator | User terbatas (`user_limited`, role KT User) |
| --- | --- | --- |
| Izin create/write/submit/cancel/delete | Bypass di `has_permission`; bypass langsung di `check_permission_and_not_submitted` (delete) | `has_permission` nyata (KT Submittable: KT User punya semua hak termasuk submit/cancel/amend) [O-HTTP] |
| `validate_higher_perm_levels` | Dilewati | Reset field permlevel tanpa akses write (KT Simple `secret_note` permlevel 1) |
| Transisi | Izin submit/cancel dicek dua kali (nilai baru, lalu dokumen lama) | sama |
| `owner`/`modified_by`/Deleted Document `owner`/Comment `comment_email` | Administrator | Email user [O-HTTP] |
| Follow | Selalu "Administrator can't follow" | Tergantung `follow_created_documents` |

Saat riset, `user_limited` berhasil cancel dokumen milik Administrator, submit amendment, insert lewat v2, discard,
dan DELETE v1 [O-HTTP]. `user_website` gagal submit dengan 403 [O-konsol].

## 3. Contoh nyata dari oracle

Semua dijalankan 8 Des 2026 09:04 dengan `scratchpad/m3-lifecycle/http_run.py`. Log lengkapnya ada di `http.out`.
Dokumen `KTS-00008`, `KTS-00008-1`, dan `KTS-00009` sudah dihapus, dan `tabSeries KTS-` kembali ke 7 saat itu. Secret
disamarkan.

Login dan CSRF (cookie sesi):

```sh
curl -s -c jar -H 'Host: oracle.localhost' -H 'Content-Type: application/json' \
  -X POST http://127.0.0.1:8020/api/method/login -d '{"usr":"Administrator","pwd":"<pwd>"}'
CSRF=$(curl -s -b jar -H 'Host: oracle.localhost' http://127.0.0.1:8020/desk | sed -n 's/.*csrf_token = "\([^"]*\)".*/\1/p')
```

**A1. savedocs Save, insert (Administrator).**

```sh
curl -s -b jar -H 'Host: oracle.localhost' -H "X-Frappe-CSRF-Token: <csrf>" -H 'Accept: application/json' \
  -X POST http://127.0.0.1:8020/api/method/frappe.desk.form.save.savedocs \
  --data-urlencode 'doc={"docstatus":0,"doctype":"KT Submittable","name":"new-kt-submittable-research1","__islocal":1,"__unsaved":1,"owner":"Administrator","title":"research-lc-http-1","amount":5}' \
  --data-urlencode 'action=Save'
```

```json
200 {"docs":[{"name":"KTS-00008","owner":"Administrator","creation":"2026-12-08 09:04:43.102899","modified":"2026-12-08 09:04:43.102899","modified_by":"Administrator","docstatus":0,"idx":0,"title":"research-lc-http-1","amount":5.0,"amended_from":null,"doctype":"KT Submittable","localname":"new-kt-submittable-research1"}],
 "docinfo":{"user_info":…,"comments":[],…,"versions":[],…,"document_email":…},
 "_server_messages":"[\"{\\\"message\\\":\\\"Saved\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"green\\\",\\\"alert\\\":1}\"]"}
```

```text
mariadb> select * from `tabKT Submittable` where name='KTS-00008'
KTS-00008  2026-12-08 09:04:43.102899  2026-12-08 09:04:43.102899  Administrator  Administrator  0  0  research-lc-http-1  5.000000000  NULL  NULL NULL NULL NULL
tabSeries KTS-: 7 -> 8;  count(tabVersion docname=KTS-00008) = 0
```

**A2. savedocs Save, update `title` + `amount` 5 ke 7.5.** Payload = `docs[0]` A1 tanpa `localname`, ditambah
`__unsaved:1`. Respons 200 dengan `modified` baru. Versi baru di `docinfo.versions`:

```text
tabVersion uaj7d7f3at owner=Administrator docstatus=0
{"added":[],"changed":[["title","research-lc-http-1","research-lc-http-1b"],["amount","Rp 5,00","Rp 7,50"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}
```

**A3. `modified` basi (pakai `modified` A1).**

```json
417 {"exception":"frappe.exceptions.TimestampMismatchError: Error: KTS-00008 (KT Submittable) has been modified after you have opened it. Please refresh to get the latest document.","exc_type":"TimestampMismatchError","exc":"<traceback>",
 "_server_messages":"[\"{\\\"message\\\":\\\"Error: KTS-00008 (KT Submittable) has been modified after you have opened it. Please refresh to get the latest document.\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<hash>\\\"}\"]"}
```

**A4. savedocs Submit.** 200, `docstatus:1`, pesan "Submitted". Version `uakbpbfibc`
`{"added":[],"changed":[["docstatus",0,1]],...}`.

**A5. savedocs Update tanpa perubahan.** 200, `modified` naik (`09:04:43.985871`), pesan "Submitted",
`count(tabVersion)` tetap 2.

**A6. savedocs Update `amount: 99`.**

```json
417 {"exception":"frappe.exceptions.UpdateAfterSubmitError:  Not allowed to change <strong>Amount</strong> after submission from <strong>7.5</strong> to <strong>99.0</strong>","exc_type":"UpdateAfterSubmitError",
 "_server_messages":"[\"{\\\"message\\\":\\\" Not allowed to change <strong>Amount</strong> after submission from <strong>7.5</strong> to <strong>99.0</strong>\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Cannot Update After Submit\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<hash>\\\"}\"]"}
```

**A7. savedocs Save pada dokumen submitted.** `417 {"exception":"frappe.exceptions.DocstatusTransitionError: Cannot
change docstatus from 1 (Submitted) to 0 (Draft)","exc_type":"DocstatusTransitionError"}` tanpa `_server_messages`.

**A8. `POST /api/method/frappe.client.delete` `doctype=KT Submittable&name=KTS-00008` (submitted).**

```json
417 {"exception":"frappe.exceptions.ValidationError: KT Submittable KTS-00008: Submitted Record cannot be deleted. You must <a href='https://docs.frappe.io/erpnext/user/manual/en/delete-submitted-document' target='_blank'> Cancel </a> it first.","exc_type":"ValidationError",
 "_server_messages":"[\"{\\\"message\\\":\\\"KT Submittable KTS-00008: Submitted Record cannot be deleted. You must <a href=\\\\\\\"https://docs.frappe.io/erpnext/user/manual/en/delete-submitted-document\\\\\\\" rel=\\\\\\\"noopener noreferrer\\\\\\\"> Cancel </a> it first.\\\",...}\"]"}
```

**L1. `user_limited`: `POST /api/method/frappe.desk.form.save.cancel` `doctype=KT Submittable&name=KTS-00008`.**
200, `docs[0].docstatus=2`, `modified_by=user_limited@example.com`, pesan merah "Cancelled", `docinfo.versions`
berisi 3.

```text
KTS-00008  docstatus=2  modified=2026-12-08 09:04:44.193248  modified_by=user_limited@example.com
tabVersion uaqo5pf1ua owner=user_limited@example.com {"added":[],"changed":[["docstatus",1,2]],...}
```

Cancel lagi menghasilkan `417 ValidationError "Cannot edit cancelled document"`, tanpa `_server_messages`.

**A9. Amend (savedocs Save, dokumen baru `amended_from=KTS-00008`).** 200, `name=KTS-00008-1`,
`localname=new-kt-submittable-research2`. `tabSeries KTS-` tetap 8. Version
`{"added":[],"changed":[["amended_from","","KTS-00008"],["name","KTS-00008","KTS-00008-1"],["docstatus",2,0]],...}`.

**L4. `user_limited`: `frappe.client.delete KTS-00008` saat amendment ada.**
`417 LinkExistsError "Cannot delete or cancel because KT Submittable <a href=\"http://oracle.localhost/desk/kt-submittable/KTS-00008\">KTS-00008</a> is linked with KT Submittable <a href=\"http://oracle.localhost/desk/kt-submittable/KTS-00008-1\">KTS-00008-1</a> "`.
Di `_server_messages` ada tambahan `rel="noopener noreferrer"`.

**L5-L7. `user_limited`: insert v2, discard, DELETE v1.**

```sh
curl ... -X POST 'http://127.0.0.1:8020/api/v2/document/KT%20Submittable' -H 'Content-Type: application/json' -d '{"title":"research-lc-http-2","amount":1}'
# 200 {"data":{"name":"KTS-00009","owner":"user_limited@example.com",...,"docstatus":0,"idx":0,"title":"research-lc-http-2","amount":1.0,"amended_from":null,"doctype":"KT Submittable"}}
curl ... -X POST http://127.0.0.1:8020/api/method/frappe.desk.form.save.discard --data 'doctype=KT Submittable&name=KTS-00009'
# 200 docs[0].docstatus=2, docinfo.versions=[], pesan merah "Discarded"; tabVersion KTS-00009 = 0 baris
curl ... -X DELETE 'http://127.0.0.1:8020/api/resource/KT%20Submittable/KTS-00009'
# 202 {"data":"ok"}
```

```text
tabSeries KTS-: 9 -> 8
tabDeleted Document ub83ndth59 owner=user_limited@example.com deleted_name=KTS-00009 deleted_doctype=KT Submittable restored=0 new_name=NULL
  data = {\n "amended_from": null,\n "amount": 1.0,\n "creation": "2026-12-08 09:04:45.163689",\n "docstatus": 2,\n "doctype": "KT Submittable",\n "idx": 0,\n "modified": "2026-12-08 09:04:45.320686",\n "modified_by": "user_limited@example.com",\n "name": "KTS-00009",\n "owner": "user_limited@example.com",\n "title": "research-lc-http-2"\n}
tabComment ub8116ecl5 owner=user_limited@example.com comment_type=Deleted comment_email=user_limited@example.com subject="KT Submittable KTS-00009" comment_by=NULL reference_doctype=KT Submittable reference_name=NULL reference_owner=NULL content=NULL published=0 seen=0
```

**A10-A12.** Desk cancel `KTS-00008-1` (Version `[["docstatus",1,2]]`). `DELETE /api/v2/document/KT
Submittable/KTS-00008-1` menghasilkan 202 `{"data":"ok"}` dengan seri tetap 8. `DELETE /api/resource/KT
Submittable/KTS-00008` menghasilkan 202 dengan seri 8 ke 7. Pada SELECT pertama setelah respons,
`count(tabVersion docname in (...)) = 0`, artinya worker `delete_dynamic_links` sudah selesai.

**Konsol (rollback), child table KT Parent lewat `savedocs`** (payload Desk dengan dua baris baru, `idx` 1 dan 5):

```text
INSERT tabKT Parent (... 'KTP-00013', ..., 'research-x-p', NULL, 0.0)
INSERT tabKT Child ('jr18ej5hcr', ..., idx=1, 'a', 2.0, ...)    INSERT tabKT Child ('jr10icpil3', ..., idx=5, 'b', ...)
respons docs[0].items[*] membawa "__unsaved": 1, tanpa localname baris
update (qty baris 1 = 9, baris idx5 dihilangkan, baris baru idx 2):
DELETE FROM `tabKT Child` WHERE parent='KTP-00013' AND parenttype='KT Parent' AND parentfield='items' AND name NOT IN ('jr18ej5hcr')
UPDATE `tabKT Child` SET ... idx=1, qty=9.0 ... WHERE name='jr18ej5hcr'
INSERT `tabKT Child` ('jr1sl9c1gf', creation=<creation induk>, modified=<baru>, idx=2, 'z', ...)
Version: {"added":[["items",{"__unsaved":1,...,"idx":2,"item":"z",...}]],"changed":[],"data_import":null,"removed":[["items",{...,"idx":5,"item":"b",...}]],"row_changed":[["items",0,"jr18ej5hcr",[["qty","2","9"]]]],"updater_reference":null}
```

## 4. Kebutuhan M3

### 4.1 Wajib nyata di M3

1. **Operasi lengkap** (FR-DOC-1):
   - insert/save untuk draft, submit, update after submit, cancel, discard, amend (insert dengan `amended_from`,
     `validate_amended_from`), dan delete (non-DocType);
   - `db_set` untuk controller;
   - `get_doc`/`new_doc` dengan child table.
2. **Urutan hook identik** (FR-DOC-2), mencakup:
   - semua event di bagian 2.3 sampai 2.10, termasuk event child `before_naming`/`autoname`, Version, dan Comment
     feed;
   - dispatcher `controller -> doc_events[dt] -> doc_events["*"]` dari manifest hooks;
   - registri implementasi Rust per path;
   - path di manifest tanpa implementasi dijawab D-4 (fail closed seperti `perm_hooks`);
   - handler `*` frappe yang no-op di bawah pagar S-DOC-08 diberi tabel justifikasi.
3. **`check_if_latest`** dan tabel transisi penuh, dengan koersi `int()` Python untuk docstatus dan pesan tuple.
4. **Child table dalam lifecycle**:
   - konstruksi dari dict, defaults template (`__unsaved`), naming child;
   - `set_user_and_timestamp` child (`creation` induk);
   - `update_child_table` (DELETE `NOT IN` lalu UPDATE/INSERT);
   - `FOR UPDATE` child di `load_doc_before_save`;
   - `validate_update_after_submit` child (`Row #n:`).
5. **Single**: `update_single` + invalidasi `singles::*`.
6. **Version** (FR-DOC-9): child (`added`/`removed`/`row_changed`), amend, judul Link (`show_title_field_in_link`),
   `format_value` Datetime/Time/Duration/Currency ber-`options`, `ensure_ascii`, impersonator.
7. **Delete** (porsi lifecycle; cek link FR-DOC-11 dibagi dengan topik itu):
   - semua langkah bagian 2.10;
   - `tabDeleted Document` dengan `as_json` indent 1;
   - Comment feed `Deleted`, dengan port sempit `Comment.validate` (`comment_email`, `sanitize_html(None)`) untuk
     insert internal;
   - revert seri;
   - DELETE `__Auth`/`__global_search`/`tabTag Link`;
   - `FOR UPDATE NOWAIT` + `QueryTimeoutError`;
   - `delete_dynamic_links` sebagai pekerjaan after-commit.
8. **Antrean after-commit/after-rollback di `Ctx`**:
   - job `delete_dynamic_links` dijalankan dalam transaksi baru setelah commit (karat-jobs baru M5);
   - event realtime diantrekan (dibuang sampai M4, S-DOC-09);
   - invalidasi cache.
9. **Endpoint**:
   - `savedocs` action Submit/Update/Cancel (pesan "Saved" untuk Cancel);
   - `frappe.desk.form.save.cancel`/`discard`;
   - method `Document.submit`/`cancel`/`discard` lewat `run_doc_method`/v1 `run_method`/v2 `.../method/` (porsi M3
     S-HTTP-17; selesai S13 `c1a992b`, sisa S-HTTP-21);
   - `frappe.client.{insert, insert_many, save, submit, cancel, delete, set_value, bulk_update}` (dibagi dengan
     topik API).
10. **Pemetaan `shadow.rs` untuk jalur baru** (submit, cancel, UAS, discard, delete), direkam dari oracle dengan
    teknik yang sama seperti M1.

Stub yang terhapus (seluruh baris, atau porsi lifecycle-nya) bila butir di atas selesai. Kolom "Hasil M3" ditambah S16
saat penutupan:

| Stub | Porsi lifecycle | Catatan | Hasil M3 |
| --- | --- | --- | --- |
| S-DOC-04 | Transisi submit/cancel/UAS, Version child/amend/judul Link, `follow_created_documents` | Sisa non-lifecycle (fetch_from, title template, opsi Data, Password, `dateutil`, repr non-ASCII) milik topik validasi | Dihapus (`e641409`). Phone → S-DOC-13, Code Python → S-DOC-14, tanggal non-ISO/timedelta → S-DOC-15, Link ke DocType virtual → S-DOC-16, `follow_created_documents` → S-DOC-19 |
| S-DOC-07 | Simpan baris child, `update_single`, `DuplicateEntryError` | JSON dict/`str(dict)`/field virtual milik topik serializer | Dihapus (`b6e682e`, K13 list/dict nyata). Field dan child table virtual → S-DOC-16 |
| S-DOC-11 | `savedocs` Submit/Update/Cancel, `doc` bukan objek | `queue_in_background` perlu keputusan, lihat 4.2 | Dihapus (`5ec1b87`). `queue_in_background` → S-DOC-18 (M5) |
| S-DOC-06 | Format Version Datetime/Time/Duration/Currency `options` | Terjemahan tetap M7 | Dihapus (`eb919d6`). `_()` → perluasan S-MISC-05 (M7) |
| S-DOC-01 | Porsi M3: ADR menentukan DocType inti mana yang di-port di M3 | Baris tetap untuk M6 (SDK) | Dihapus (`dbb2351`); sisa jalur baca dan controller inti → S-DOC-12 (M4/M5/M6, virtual M7) |
| S-HTTP-17 | Method whitelisted `submit`/`cancel`/`discard` | `rename`/`add_comment` dan method controller tetap M6 | Dihapus (`c1a992b`). Sisa → S-HTTP-21: `rename` M7, `add_comment` M5, method controller M6, `as_csv` penundaan tepi FR-API-1 |

S-DOC-02 (permlevel), S-DOC-03 (naming), S-DOC-05/S-HTTP-15 (ammonia), S-HTTP-16 (REST tulis), S-HTTP-11, dan S-AUTH-09
dikerjakan topik lain (hasil M3: S-DOC-02 `85ec471`, S-DOC-03 `a5632d4`, S-DOC-05 `f2dd676`, S-HTTP-15 `1afb015`,
S-HTTP-16 `1a239fc`, S-HTTP-11 `2d8d021` dihapus; S-AUTH-09 ditulis ulang ke M6, `e641409`). Lifecycle bergantung
pada S-HTTP-15, karena pesan delete/link memuat `<a target>`, dan pada
S-DOC-02 untuk semua skenario user terbatas.

### 4.2 Boleh ditunda (dengan milestone dan alasan)

| Butir | Milestone | Alasan |
| --- | --- | --- |
| Pengiriman realtime `doc_update`/`list_update` (antrean tetap dibangun M3) | M4 (S-DOC-09) | FR-RT di M4. Desk tidak menunggu event untuk simpan sendiri |
| `queue_in_background`/Submission Queue/`check_if_locked` | M5 (job) | Butuh worker. Fixture `queue_in_background=0`. Perlu baris stub baru karena S-DOC-11 terhapus |
| `run_notifications`, webhook, Server Script DocType Event, Automation Flow, Assignment Rule, Milestone Tracker, Workflow, global search, Attach | M5/M6 (S-DOC-08 tetap) | Dipagari fail-closed. Pagar sudah ada di `guard.rs` |
| `remove_all` lampiran saat delete, salin lampiran saat amend | M4 (controller File) | Pagari: ada baris `tabFile` terlampir dijawab D-4 |
| Pembersihan `delete_dynamic_links` lewat `karat-jobs` (bukan inline) | M5 | Hasil DB sama. Inline after-commit cukup untuk M3 |
| `rename` | M6 | Tidak termasuk FR-DOC-1 |
| Controller DocType inti selain yang dibutuhkan lifecycle (Comment sempit, Version, Deleted Document) | Sesuai tabel SPEC (M4-M6) | ADR controller |
| `updater_reference`/`via_data_import` | M5 (Data Import) | Tidak terjangkau HTTP sebelum Data Import |
| Follow (`_follow_document`) | M3 bila murah, atau stub baru M5 | Semua user uji bernilai 0. Port kecil (5 cek + insert Document Follow + toast) |

## 5. Jebakan dan kasus tepi

1. **Insert tidak membuat Version.** Insert amendment selalu membuat Version (diff terhadap dokumen asal yang
   cancelled). Save tanpa perubahan tidak membuat Version, tetapi `modified` naik.
2. **Format hanya untuk nilai truthy.** `0`/`0.0`/`""`/`None` tidak diformat, jadi `["amount",0.0,"Rp 42,00"]`.
   Perbandingan memakai `!=` Python antara nilai DB bertipe dan nilai klien mentah: `"5" != 5` dianggap berubah,
   lalu setelah format sama sehingga dibuang. `0 == 0.0`.
3. **`row_changed` = `(fieldname, index, name, changed)`**, bukan urutan docstring. Index adalah posisi di list
   **baru**.
4. **`__unsaved: 1` bocor ke respons dan Version untuk baris child baru.** Untuk induk, key ini dihapus.
   `__islocal` False tidak muncul (`as_dict` hanya memuat key privat truthy).
5. **`creation` baris child baru = `creation` induk**, bukan `now()`.
6. **`idx` tidak dinomori ulang** kecuali lewat `remove()` (`frappe.client.delete` child) atau `append(position)`.
   SPEC FR-DOC-6 perlu errata.
7. **`savedocs Cancel`**: nilai klien dibuang (reload), pesan "Saved" hijau, bukan "Cancelled".
8. **Discard**: `modified` dari `set_user_and_timestamp`, UPDATE tiga kolom saja, tanpa Version, tanpa realtime.
   Pesan error repr tuple.
9. **`ValidationError` dengan dua argumen** (`"Invalid docstatus"`, `"Only draft documents can be discarded"`):
   `str(exc)` berupa repr tuple dan tanpa `_server_messages`. Error `raise` langsung (DocstatusTransitionError,
   "Cannot edit cancelled document") juga tanpa `_server_messages`. Error `msgprint(raise_exception)` membawanya.
10. **Koersi docstatus = `int()` Python**, bukan `cint`. `"abc"` menghasilkan 500 `ValueError`. Di `savedocs` nilai
    klien ditimpa action, jadi bedanya hanya terlihat di REST dan `frappe.client`.
11. **`_validate_links` sebelum `before_insert` dan sebelum naming.** Gagal Link tidak memakan seri. `ignore_links`
    juga mematikan cek link saat cancel.
12. **`before_validate` tidak jalan untuk cancel dan UAS.** `ignore_validate` tidak melewati `before_validate`
    maupun `_validate()`.
13. **Cancel tidak menjalankan `_validate()`**, jadi dokumen yang kini tidak valid tetap bisa di-cancel.
14. **Delete menjalankan `on_trash` dan `on_change` sebelum cek link.** Bila cek link gagal, efek hook ikut
    di-rollback bersama transaksi. Hook Rust tidak boleh punya efek di luar transaksi.
15. **`revert_series_if_last`** hanya untuk nama yang nomornya = `current`.
    - `KTS-.#####` di-revert.
    - `format:` tidak pernah di-revert (bug kunci `''`; tetap SELECT `FOR UPDATE` dengan kunci salah).
    - Amendment `-1` tidak di-revert.
    - Seri lain (KT Series `naming_series:`) memakai `doc.naming_series`.
16. **`delete_dynamic_links` async di oracle.** Ada jendela singkat ketika `tabVersion` masih ada setelah respons.
    Harness difftest perlu `settle` (ulangi `db_check` sampai stabil, maksimal beberapa detik) untuk langkah
    delete. Karat sebaiknya menjalankannya setelah commit sebelum respons dikirim, agar deterministik.
17. **Version dari Version dan Comment.** Insert Version dan Comment menjalankan hook `*` dan realtime sendiri.
    `save_version` tidak berlaku untuk Version. `insert_feed` tidak berlaku untuk Comment (`no_feed_on_delete`).
18. **`flags.ignore_version` di-reset `save()`** menjadi `frappe.in_test` bila argumen `None`. Controller yang
    men-set flag ini sebelum `save()` tidak berpengaruh, dan perilaku itu harus ditiru.
19. **Locking.**
    - Save: `SELECT * ... FOR UPDATE` induk dan tiap child table (urutan meta).
    - Delete: `FOR UPDATE NOWAIT`.
    - `validate_update_after_submit`: SELECT tanpa lock.
    - Seri: `SELECT current ... FOR UPDATE` lalu `UPDATE current+1` (topik naming).
20. **Pesan HTML:** `exception` memuat teks mentah, sedangkan `_server_messages` hasil `clean_html` (atribut
    `target='_blank'` diganti `rel="noopener noreferrer"`, kutip menjadi ganda). Bergantung pada port ammonia
    (S-HTTP-15).
21. **Key klien yang menutupi method** (`shadow.rs`). Jalur submit/cancel/UAS/discard memanggil method dan event
    lain (`before_submit`, `on_submit`, `before_cancel`, `validate_update_after_submit`, `check_no_back_links_exist`,
    `db_set`, ...). Tabel urutan harus direkam ulang dari oracle sebelum jalur itu dianggap identik.
22. **`frappe.client.save`/`submit` dengan dict parsial.** Tanpa `modified` menghasilkan `TimestampMismatchError`.
    Tanpa `creation` menghasilkan `CannotChangeConstantError` "Value cannot be changed for <strong>Created
    On</strong>", karena `creation`/`owner` termasuk set-once [O-konsol].
23. **`bulk_update`** mengembalikan `{"failed_docs":[{"doc":..., "exc": <traceback Python>}]}`. Teks traceback tidak
    bisa ditiru (DEV umum `exc`). Tidak ada savepoint antar dokumen [O-konsol].
24. **`insert_many`** dibatasi 200 dokumen ("Only 200 inserts allowed in one request") dan mengembalikan list nama.
25. **`_disable_transaction_control`**: hook tidak bisa commit. Di Rust, cukup jangan ekspos commit ke controller.
26. **Oracle dipakai bersama.** Saat riset, agen lain menaikkan `tabSeries` (`KTS-` 7 ke 121, `''` 12 ke 16, dan
    seri `research-par-`). Skenario self-check tanpa pemulihan tidak boleh mengandalkan nomor seri absolut.
    Tangkap nama dari respons.

## 6. Usulan desain Rust

### 6.1 Prasyarat keputusan (ADR)

Draft `docs/adr/0004-controller-python.md` (Gate 1 keputusan 4) perlu ditulis sebelum kode M3. Usulan isi:

- Controller adalah implementasi Rust per DocType, didaftarkan dalam registri. DocType yang modulnya `Karat
  Fixtures` atau kustom non-tree dianggap "Document dasar".
- Untuk DocType inti, hanya insert internal dengan perilaku yang dibutuhkan lifecycle yang di-port di M3:
  Version (tanpa event), Deleted Document (hanya `db_insert`), Comment `Deleted` (validate sempit), Document
  Follow (bila follow dipilih).
- DocType lain tetap D-4 (S-DOC-01 sampai M6).
- Siklus crate: trait butuh `DocState` (karat-doc), sementara karat-doc bergantung pada karat-sdk (manifest
  hooks). Usulan: trait + registri di `karat-doc::controller`. App Rust bergantung pada karat-doc. Manifest hooks
  (data statis) boleh tetap di karat-sdk.

### 6.2 Struktur di `karat-doc`

Struktur ini dibangun di atas `save.rs` yang sudah ada:

```rust
// lib.rs: DocState diperluas
pub enum Action { Save, Submit, Cancel, UpdateAfterSubmit, Discard }
pub struct DocFlags {
    pub ignore_permissions: bool, pub ignore_links: bool, pub ignore_mandatory: bool, pub ignore_validate: bool,
    pub ignore_version: bool, pub ignore_validate_update_after_submit: bool, pub ignore_children_type: Vec<String>,
    pub keep_user_and_timestamp: bool, pub notify_update: bool /* default true */, pub name_set: bool,
    pub in_insert: bool, pub in_delete: bool, pub force_delete: bool,
    pub updater_reference: Option<Json>, pub via_data_import: Option<Json>,
    pub notifications_executed: Vec<String>,
}
// DocState: + action: Option<Action>, flags: DocFlags, child_before_save: HashMap<(String,String), Document>,
//            children dibangun dari dict (ganti STUB S-DOC-07 di from_values)

// hooks.rs (baru): padanan run_method + Document.hook
pub enum Event { BeforeInsert, BeforeNaming, Autoname, BeforeValidate, Validate, BeforeSave, BeforeSubmit,
    BeforeCancel, BeforeUpdateAfterSubmit, AfterInsert, OnUpdate, OnSubmit, OnCancel, OnUpdateAfterSubmit,
    OnChange, OnTrash, AfterDelete, BeforeDiscard, OnDiscard, BeforeChange, Onload }
pub trait DocController: Send + Sync {
    fn run<'a>(&'a self, ctx: &'a mut Ctx, st: &'a mut DocState, ev: Event)
        -> BoxFuture<'a, FrappeResult<Option<Json>>>;            // default no-op
}
pub type DocEventHandler = for<'a> fn(&'a mut Ctx, &'a mut DocState, &'a str)
        -> BoxFuture<'a, FrappeResult<Option<Json>>>;
pub async fn run_method(ctx, st, ev) -> FrappeResult<Option<Json>>;
//   1. shadow::reach(st, ev.as_str())  2. trace::record (uji)  3. controller  4. doc_events[dt]  5. doc_events["*"]
//   (path tanpa implementasi: D-4; FRAPPE_STAR_NOOP: daftar handler `*` yang no-op di bawah guard::check_save)
//   6. run_notifications/webhooks/server script/automations: no-op di bawah pagar S-DOC-08

// lifecycle.rs (pecahan save.rs): insert, save, submit, cancel, discard, db_set, run_before_save_methods,
//   run_post_save_methods, check_if_latest, check_docstatus_transition(+_check_transition_permission),
//   validate_update_after_submit, set_user_and_timestamp (child), set_docstatus (child, int() Python)
// children.rs: init_child (idx, __islocal, __temporary_name), set_parent_in_children, set_name_in_children,
//   update_child_table, load_doc_before_save child (FOR UPDATE per Table)
// db.rs: + update_single, DuplicateEntryError (msgprint "Duplicate Name"), db_update data-too-long
// version.rs: + child diff, amend (get_doc amended_from, `_amended_from`), judul Link, for_insert
// delete.rs (baru): delete_doc(ctx, dt, name, DeleteOpts) bagian 2.10; add_to_deleted_document; insert_feed;
//   revert_series_if_last (dari modul naming); delete_dynamic_links(ctx, dt, name) untuk antrean after-commit
```

### 6.3 `karat-core`

Tambahkan `Ctx.after_commit: Vec<AfterCommit>` dan `Ctx.after_rollback`:

```rust
pub enum AfterCommit {
    Realtime { event, message, doctype, docname, room },
    Job { method, kwargs },
    Invalidate(...),
}
```

`karat-http/pipeline.rs` menjalankannya setelah commit (`Job` sinkron dalam transaksi baru) dan membuangnya saat
rollback. `frappe.flags.currently_saving` dipindah ke `ctx.flags`.

### 6.4 `karat-desk`

- `form/save.rs`: action Submit/Update/Cancel, `cancel`, `discard`.
- `client.rs`: method tulis.
- `rest/document_methods.rs`: `submit`/`cancel`/`discard` dijalankan.
- `rest/v1.rs`/`v2.rs`: create/update/delete. Ini milik topik API, tetapi semuanya memanggil `karat_doc::lifecycle`.

### 6.5 Uji urutan hook

Buat `crates/karat-doc/tests/data/hook_order.oracle.txt`:

- Isinya urutan `run_method` per skenario (KT Simple insert/update; KT Submittable insert/submit/UAS/cancel/amend/
  delete/discard; KT Parent insert/update/delete).
- Direkam dengan `trace_lib.py` dari skrip yang bisa dijalankan ulang, `scripts/record-hook-order.py` di bawah
  `oracle/`.
- Uji Rust memasang controller pencatat untuk DocType fixture, lalu membandingkan urutannya baris per baris
  (DB uji `KARAT_TEST_SITES`).

### 6.6 Skenario difftest `write/`

Semua dokumen memakai judul `e2e-difftest-*`, nama ditangkap dari respons, dan `db_check` disaring nama. Ini berlaku
untuk pemulihan maupun self-check di oracle hidup.

| File | Isi singkat | `db_check` |
| --- | --- | --- |
| `write/lifecycle_submit_cancel.yaml` (Administrator, sesi) | savedocs Save insert; Save update `title`+`amount` (Version Currency); Save `modified` basi (417); Submit; Update tanpa perubahan ("Submitted", tanpa Version); Update ubah `amount` (417 UAS); Save docstatus 0 pada submitted (417); `frappe.client.delete` submitted (417, HTML dibersihkan); desk `cancel`; desk `cancel` lagi (417); `getdoc` (`docinfo.versions`) | `tabKT Submittable` (name), `tabVersion` (docname), `tabSeries` (`name='KTS-'`, kolom `current` relatif tidak bisa, jadi hanya pada run berpemulihan) |
| `write/lifecycle_amend_delete.yaml` | Insert, Submit, Cancel; amend savedocs `amended_from` (`-1`, Version amend); Submit amendment; `client.delete` asal (417 `LinkExistsError`); cancel amendment; DELETE v2 amendment (202); DELETE v1 asal (202, revert seri); DELETE v1 lagi (404) | `tabKT Submittable`, `tabVersion` (dengan `settle`), `tabDeleted Document` (`deleted_name in`), `tabComment` (`comment_type='Deleted' AND subject IN`), `tabSeries` |
| `write/lifecycle_limited_token.yaml` (`user_limited`, header token) | POST v2 insert; savedocs Submit lewat token (tanpa CSRF, G9); desk cancel dokumen milik Administrator; insert draft, discard, discard lagi (417 tuple); DELETE v1 | Sama, plus `owner`/`modified_by` |
| `write/lifecycle_docstatus_errors.yaml` | POST v1 dengan `docstatus` 2, `"abc"`, 3, `"1.0"`, `[1]`, `"1"` (submit saat insert, lalu cancel dan delete) | `tabSeries` (tidak terpakai saat gagal), `tabVersion` |
| `write/lifecycle_child_version.yaml` (Administrator) | savedocs KT Parent dua baris (`idx` 1 dan 5); update qty, hapus, tambah baris (`added`/`removed`/`row_changed`, `__unsaved`, `creation` induk); balik urutan (tanpa Version); `frappe.client.insert` baris child (respons induk, Version `added`); `frappe.client.delete` baris child (renumber `idx`); DELETE induk (Deleted Document `items`) | `tabKT Parent`, `tabKT Child` (`parent=`), `tabVersion`, `tabDeleted Document` |
| `write/lifecycle_single.yaml` | savedocs KT Single dengan `modified` basi (417); Save valid; `getdoc` | `tabSingles` (`doctype='KT Single'`) |
| `write/lifecycle_client_methods.yaml` | `frappe.client.submit` dict baru (insert+submit); `submit` dict lama tanpa `modified` (417); `cancel`; `set_value` pada submitted (417 UAS); `set_value` field standar ("Cannot edit standard fields"); `save` dict parsial (417 `CannotChangeConstantError`); `insert_many` (2 nama); `bulk_update` (satu gagal, normalisasi `exc`) | `tabKT Submittable`, `tabKT Simple` (`name in`), `tabVersion` |
| `write/lifecycle_version_format.yaml` | PUT v1 KT Simple: ubah Int/Currency/Date/Select/Link/Text Editor/Data, nilai falsy (0, `""`, null), judul non-ASCII (`\u` escape) | `tabVersion` (`docname=`) |
| `write/lifecycle_permission.yaml` (dibagi dengan topik permission) | `user_website` insert/submit (403); `user_limited` simpan KT Simple berisi `secret_note` (reset permlevel, S-DOC-02) | `tabKT Simple` |

Untuk harness, tambahkan opsi `db_check` `{settle: <ms>}` untuk langkah yang memicu job after-commit di oracle.

### 6.7 Unit test (tanpa DB)

- `check_docstatus_transition`: 3x4 sel dan koersi `int()` Python, termasuk `"1.0"`, `"abc"`, `True`, `1.7`, `None`,
  `""`, dan list.
- `get_diff` child dan amend: fixture JSON dari oracle (contoh bagian 2.16) dan kasus `_amended_from`.
- Format semua fieldtype di `format_value`, dengan pembanding nilai oracle (perluasan `version.rs` uji M1).
- `revert_series_if_last`: `KTS-.#####` (cocok dan tidak cocok), `-1`, `format:KTP-{#####}` (kunci salah),
  `SINV-.YYYY.-.####`, prefix bertanda titik.
- `as_json` indent 1 + `sort_keys` + `ensure_ascii` untuk Deleted Document (child dan null).
- `update_child_table`: SQL dengan dan tanpa baris lama, `ignore_children_type`.
- `set_user_and_timestamp`: propagasi child, `keep_user_and_timestamp`.
- Pesan UAS: format float Python (`7.5`, `99.0`, `1e-05`), prefiks `Row #n:`, dan spasi di depan.
- Dispatcher: komposisi nilai kembali (dict di-update, non-dict menimpa), path tanpa implementasi D-4, dan urutan
  controller, `doc_events[dt]`, `*`.

## 7. Perkiraan ukuran dan urutan kerja

H = hari kerja ±5,7 jam (konvensi laporan M2). Angka di bawah hanya porsi lifecycle dari estimasi M3 2,5-3 H.

| # | Paket | Bergantung | Ukuran |
| --- | --- | --- | --- |
| 1 | ADR controller (draft) + `Event`/`DocController`/registri `doc_events`/`run_method` + rekaman `hook_order.oracle.txt` | Keputusan user | 0,2 H |
| 2 | `Ctx.after_commit`/`after_rollback` + pipeline | | 0,05 H |
| 3 | `DocState` + flags + child dari dict + defaults child + naming child + `set_user_and_timestamp`/`set_docstatus` child | 1 (dibagi topik child table) | 0,25 H |
| 4 | `check_if_latest`/transisi penuh + izin transisi + `run_before/post_save_methods` per action + UAS + `check_no_back_links_exist` | 1, 3, permission tulis | 0,15 H |
| 5 | `db.rs`: `update_child_table`, `update_single` (+ singles invalidasi), `DuplicateEntryError`, `FOR UPDATE` child | 3 | 0,1 H |
| 6 | Version: child, amend, judul Link, format sisa | 3 | 0,15 H |
| 7 | `discard`, `db_set` | 4 | 0,05 H |
| 8 | `delete.rs` + Deleted Document + Comment feed sempit + revert seri + `delete_dynamic_links` after-commit | 2, 4, cek link FR-DOC-11 | 0,2 H |
| 9 | Endpoint: savedocs Submit/Update/Cancel, desk cancel/discard, `run_doc_method` submit/cancel/discard, `frappe.client` tulis (dibagi API) | 4-8 | 0,15 H |
| 10 | Rekam ulang tabel `shadow.rs` jalur baru | 9 | 0,1 H |
| 11 | Skenario `write/lifecycle_*` (9 file) + `settle` di harness + unit test + `docs/stubs.md`/deviations | Semua | 0,3 H |
| | **Total lifecycle** | | **±1,7 H** |

Urutan yang disarankan: 1, 2, 3, 5, 4, 6, 7, 8, 9, 10, 11. Skenario untuk tiap paket ditulis lebih dulu dan
dipastikan gagal terhadap Karat (aturan "Alur per fitur"). Paket 9 dan 11 menunggu ammonia (S-HTTP-15) untuk pesan
delete/link, dan menunggu S-DOC-02 untuk skenario user terbatas.

Rentang atas bisa naik bila ADR memutuskan port controller DocType inti yang lebih luas di M3, atau bila rekaman
`shadow.rs` jalur submit/cancel melebar.

## Lampiran: artefak riset

- File scratch di `/tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/m3-lifecycle/`:
  - `trace_lib.py` dan `t1_submittable.py`/`t1.out` (insert, update, submit, UAS, cancel, amend, delete);
  - `t2_parent.py`/`t2.out` (child, delete induk, save tanpa perubahan);
  - `t3_misc.py`/`t3.out` (flags, docstatus, discard, Single, savedocs child);
  - `t4_client.py`/`t4.out` (`frappe.client` tulis);
  - `t6_savedocs_cancel.py` (savedocs Cancel, 403);
  - `http_run.py`/`http.out` (bagian 3).
- Sisa di oracle akibat delete riset (efek samping wajar delete, dokumennya sendiri sudah dihapus):
  - Baris `tabDeleted Document` dan `tabComment` `Deleted` untuk KTS-00008/-1/-00009 (09:04) dan sesi sebelumnya
    (08:44-08:47).
  - `tabSeries KTS-` kembali 7 pada 09:05. Kenaikan sesudahnya berasal dari agen lain.
