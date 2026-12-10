# M3 riset: hapus, cek link, amend, submit/cancel (FR-DOC-1 sebagian, FR-DOC-11)

Riset 8 Des 2026 terhadap oracle Frappe v16.63.1 dan source `reference/frappe` pada tag yang sama. Cakupan:
`frappe/model/delete_doc.py` (urutan hapus, cek link statis dan dinamis, Deleted Document, feed, revert seri,
pembersihan referensi), `frappe.client.delete`, REST `DELETE` v1/v2, hapus massal Desk (`delete_items`), transisi
submit/cancel beserta cek link balik saat cancel, amend, dan update after submit. Dokumen ini melengkapi
[lifecycle.md](lifecycle.md) (urutan hook umum, Version, `check_if_latest`, tabel transisi). Hal yang sudah
dibahas lengkap di sana hanya dirujuk.

Penanda verifikasi:

- **[O-HTTP]**: diverifikasi lewat HTTP ke oracle dengan dokumen `research-del-*`. Semua dokumen itu sudah dihapus.
- **[O-konsol]**: diverifikasi di `bench console` dalam transaksi yang di-rollback. Untuk trace SQL dipakai
  pencatat `trace_lib.py` milik riset lifecycle.
- **[S]**: hanya dari membaca source upstream.
- **[K]**: dari membaca kode Karat di HEAD (8 Des 2026, `4799701`).

## 0. Ringkasan temuan

1. Urutan `delete_doc` (non-DocType, non-virtual) [O-konsol, trace SQL]:
   1. `exists`, lalu `SELECT ... FOR UPDATE NOWAIT`, lalu `get_doc`.
   2. Cek izin `delete` (Administrator dilewati), lalu tolak bila submitted.
   3. `on_trash` dan `on_change` (`flags.in_delete`).
   4. Cek link statis, lalu cek link dinamis.
   5. Revert seri, lalu DELETE induk dan child, lalu `after_delete`.
   6. Lampiran (`remove_all`) dan enqueue `delete_dynamic_links` setelah commit.
   7. DELETE `__Auth`, `__global_search`, dan `tabTag Link`.
   8. INSERT `tabDeleted Document` (hanya `db_insert`), `notify_update`, dan feed `Comment` "Deleted".
2. Cek link untuk **Delete** memperlakukan Link statis dan dinamis secara berbeda [O-HTTP, O-konsol]:
   - Link statis tidak memfilter `docstatus`. Amendment yang sudah **cancelled** tetap menahan hapus dokumen asal.
   - Link dinamis membuang baris cancelled (`docstatus<>2`).
   - Untuk **Cancel**, hanya dokumen submitted (`docstatus=1`) yang menahan. Field `amended_from` dilewati, dan
     `ignore_linked_doctypes` milik controller berlaku.
3. Pesan `LinkExistsError` [O-HTTP]:
   - Bentuknya `Cannot delete or cancel because {dt} <a href="{url}">{name}</a> is linked with {dt2} <a href="{url2}">{name2}</a> `,
     dengan **spasi di akhir** (posisi baris kosong).
   - URL absolut memakai host request: `http://oracle.localhost/desk/kt-simple/<name>`.
   - Di `_server_messages`, `clean_html` menambah `rel="noopener noreferrer"`. Ini bergantung pada port ammonia
     (S-HTTP-15).
   - Varian "You can disable this {dt} instead of deleting it." **menambah** pesan kedua, jadi `message_log` berisi
     dua entri [O-konsol].
4. Sumber link dinamis untuk KT Simple adalah **User Permission** (`allow`/`for_value`) dan KT Types (`ref_doctype`/`ref_name`)
   [O-konsol]. Dokumen yang dirujuk User Permission tidak bisa dihapus [O-konsol].
5. Efek samping hapus [O-HTTP]:
   - Yang sinkron: `tabTag Link`, `__Auth`, `tabFile` (+ file di disk, + Deleted Document untuk File), `tabDeleted Document`,
     dan `tabComment` "Deleted".
   - Yang asinkron (job worker setelah commit): ToDo, Comment lain, Version, DocShare, View Log, Document Follow,
     Notification Log, Email Unsubscribe, Submission Queue, dan Communication Link dihapus. Referensi
     Communication dan Activity Log di-NULL-kan.
   - `_user_tags` ikut di `Deleted Document.data`, sedangkan `_assign`/`_comments` tidak.
6. Bug upstream yang terlihat dari luar dan harus ditiru:
   - `DELETE /api/resource/<child>/<row>` (v1) menghapus baris child langsung. Akibatnya ada Deleted Document dan
     Comment "Deleted" untuk baris itu, tanpa Version induk, `modified` induk tetap, dan `idx` bolong. v2 dan
     `frappe.client.delete` memakai `parent.remove()` + `save()` [O-HTTP].
   - Amend dua kali dari dokumen yang sama menghasilkan 409 `DuplicateEntryError` [O-HTTP].
   - Amend dari draft lolos insert dulu, baru ditolak "Amendment Not Allowed" setelah `after_insert` [O-HTTP].
   - `revert_series_if_last` tidak pernah cocok untuk `format:` maupun nama amendment [O-HTTP, O-konsol].
   - `frappe.client.submit` pada dokumen yang sudah submitted menjadi update after submit 200 tanpa error [O-HTTP].
7. Bentuk respons [O-HTTP]:
   - `frappe.client.delete` sukses: 200 `{}`.
   - v1/v2 DELETE sukses: 202 `{"data":"ok"}`.
   - Dokumen tidak ada: 404 `{"exc_type":"DoesNotExistError"}` (v1) / `{"errors":[{"type":"DoesNotExistError"}]}`
     (v2), tanpa pesan.
   - Baris terkunci: 500 `QueryTimeoutError` dengan `_server_messages`.
8. Fixture tidak punya field `allow_on_submit`, child table di DocType submittable, maupun DocType submittable lain
   yang me-Link KT Submittable. Akibatnya cabang UAS yang diizinkan dan cancel yang ditahan link tidak bisa diuji lewat
   HTTP. Riset memverifikasinya di konsol dengan injeksi `frappe.flags.link_fields`. Usulan fixture v3 ada di
   bagian 4.4.
9. Di Karat belum ada yang terpasang [K]:
   - REST DELETE: D-4 lewat `unported_endpoint` (S-HTTP-16).
   - `frappe.client.delete`/`submit`/`cancel` dan `frappe.desk.reportview.delete_items`: belum terdaftar, jadi
     masuk jalur D-4 S-HTTP-02.
   - Transisi submit/cancel: D-4 di `save.rs:check_docstatus_transition` (S-DOC-04).
   - Tidak ada helper link balik, `get_url`, maupun `revert_series_if_last`.
   - `clean_html` meng-escape `<a href=...>` (S-HTTP-15).

## 1. Sumber upstream yang dibaca

| Path:fungsi | Baris | Isi |
| --- | --- | --- |
| `frappe/model/delete_doc.py:delete_doc` | 24-249 | Urutan hapus, cabang DocType/virtual/Single, lock NOWAIT |
| `delete_doc.py:add_to_deleted_document` | 252-261 | `Deleted Document` lewat `db_insert` |
| `delete_doc.py:update_naming_series` | 264-270 | `naming_series:` memakai `doc.naming_series`; Prompt/field/hash/autoincrement dilewati |
| `delete_doc.py:delete_from_table` | 273-293 | `tabSingles` untuk Single; child non-virtual; `ignore_doctypes` |
| `delete_doc.py:update_flags`, `check_permission_and_not_submitted` | 296-324 | Izin `delete`, pesan submitted |
| `delete_doc.py:LinkedDocumentsOverflow`, `get_linked_docs` | 327-411 | Link statis, `method`, `limit` |
| `delete_doc.py:check_if_doc_is_linked` | 414-421 | Hanya `links[0]` |
| `delete_doc.py:get_dynamic_linked_docs`, `check_if_doc_is_dynamically_linked` | 424-523 | Link dinamis, `at_position` |
| `delete_doc.py:raise_link_exists_exception` | 526-539 | Format pesan, hack Single |
| `delete_doc.py:delete_dynamic_links`, `delete_references`, `clear_references`, `clear_timeline_references` | 542-592 | Job setelah commit |
| `delete_doc.py:insert_feed` | 595-614 | Comment "Deleted", `no_feed_on_delete` |
| `frappe/model/rename_doc.py:get_link_fields` | 457-507 | 3 query (DocField, Custom Field, Property Setter), cache `frappe.flags.link_fields` |
| `frappe/model/dynamic_links.py:dynamic_link_queries`, `get_dynamic_link_map`, `get_dynamic_links`, `fetch_distinct_link_doctypes`, `invalidate_distinct_link_doctypes` | 10-100 | Peta link dinamis, cache Redis `dynamic_link_map::<dt>::<field>` 12 jam |
| `frappe/hooks.py:ignore_links_on_delete` | 499-534 | 29 DocType yang tidak menahan hapus |
| `frappe/hooks.py:doc_events["*"]` | 221-249 | `on_trash`, `on_change`, `after_delete`, `on_cancel` |
| `frappe/__init__.py:delete_doc` | 748-782 | Pembungkus |
| `frappe/client.py:set_value`, `submit`, `cancel`, `delete` | 184, 271-294, 297-303 | |
| `frappe/client.py:insert_doc`, `delete_doc` | 538-579 | Child lewat induk (`remove` + `save`), `DoesNotExistError(doctype=)` |
| `frappe/api/v1.py:delete_doc`, `execute_doc_method`, `url_rules` | 66-70, 114-130, 146-154 | 202 `ok`; `run_method` |
| `frappe/api/v2.py:delete_doc`, `execute_doc_method` | 214-217, 225-243 | |
| `frappe/desk/reportview.py:delete_items`, `delete_bulk` | 803-859 | Bulk Desk, commit per item, rekursi |
| `frappe/desk/form/save.py:savedocs`, `cancel` | 16-80 | |
| `frappe/desk/form/linked_with.py:get_submitted_linked_docs`, `get_linked_docs_to_delete`, `collect_deletion_blockers` | 21-56, 474-516 | Pra-cek Desk |
| `frappe/model/document.py:insert` (amend) | 744-749 | `validate_amended_from` setelah `after_insert` |
| `document.py:validate_amended_from`, `copy_attachments_from_amended_from` | 859-885 | |
| `document.py:check_docstatus_transition`, `_check_transition_permission`, `validate_update_after_submit` | 1394-1463 | |
| `document.py:run_method`, `_submit`, `_cancel`, `submit`, `cancel`, `discard`, `delete` | 1562-1710 | |
| `document.py:run_post_save_methods`, `check_no_back_links_exist` | 1766-1800, 1903-1909 | Cek link balik setelah `on_cancel` |
| `document.py:__json__`, `as_dict` | 2338-2339, 2753-2803 | `no_nulls` untuk Document di respons; key privat |
| `document.py:db_insert` | 2830-2900 | `DuplicateEntryError` + msgprint "Duplicate Name" |
| `document.py:get_invalid_links`, `_get_link_doctype` | 3101-3163 | `amended_from` dikecualikan dari CancelledLinkError; invalidasi peta dinamis |
| `document.py:_validate_update_after_submit` | 3396-3431 | |
| `frappe/model/naming.py:set_new_name`, `revert_series_if_last`, `_set_amended_name` | 141-198, 435-488, 561-578 | |
| `frappe/utils/data.py:get_url`, `get_request_host`, `get_host_name_from_request`, `get_link_to_form`, `get_url_to_form`, `cint` | 1967-2152, 1166 | URL absolut di pesan |
| `frappe/desk/utils.py:slug` | 32-33 | |
| `frappe/utils/file_manager.py:remove_all` | 250-268 | Hapus File (rekursif `delete_doc`) |
| `frappe/desk/doctype/tag/tag.py:delete_tags_for_document` | 136-144 | |
| `frappe/utils/global_search.py:delete_for_document` | 500-506 | |
| `frappe/utils/password.py:delete_all_passwords_for` | 180-185 | |
| `frappe/core/doctype/comment/comment.py:Comment.after_insert`, `validate`, `on_update`, `update_comment_in_doc` | 59-113, 222-239 | Feed "Deleted" tidak menyentuh `_comments` |
| `frappe/permissions.py:handle_does_not_exist_error` | 941-957 | 404 menjadi 403 bila user tak punya hak DocType |
| `frappe/utils/response.py:report_error`, `_link_error_with_message_log` | 39-88 | 404 tanpa traceback; v2 `errors` |
| `frappe/exceptions.py:DoesNotExistError`, `LinkExistsError`, `QueryTimeoutError` | 45-50, 176, 256 | |
| `frappe/public/js/frappe/model/model.js:delete_doc` | 729-760 | Desk memanggil `frappe.client.delete` |
| `frappe/public/js/frappe/form/form.js:savecancel`, `savetrash` | 1028-1058, 1283-1303 | Pra-cek `linked_with` |

Kode Karat yang dibaca [K]:

- `crates/karat-doc/src/{lib,save,guard,controller,load,naming,serialize,version}.rs`
- `crates/karat-desk/src/{form/save.rs,client.rs,rest/v1.rs,rest/document_methods.rs,reportview.rs}`
- `crates/karat-http/src/pipeline.rs` (`unported_endpoint`, `sync_database`)
- `crates/karat-core/src/{tx,ctx,messages,json}.rs`
- `crates/karat-perm/src/errors.rs` (`check_permission` generik per `ptype`)
- `docs/m2/interfaces.md` bagian 11 (`dbutil`), `docs/stubs.md`, `docs/difftest.md`

## 2. Perilaku presisi

### 2.1 Pintu masuk

| Endpoint | Upstream | Respons sukses |
| --- | --- | --- |
| `POST\|DELETE /api/method/frappe.client.delete` (`doctype`, `name: str\|int`) | `client.delete_doc`: child lewat induk, selain itu `frappe.delete_doc(dt, n, ignore_missing=False)` | 200 `{}` [O-HTTP] |
| `DELETE /api/resource/<dt>/<n>` (v1) | `frappe.delete_doc(dt, n, ignore_missing=False)`, **tanpa** cabang child | 202 `{"data":"ok"}` [O-HTTP] |
| `DELETE /api/v2/document/<dt>/<n>` | `frappe.client.delete_doc` (cabang child) | 202 `{"data":"ok"}` [O-HTTP] |
| `POST\|DELETE /api/method/frappe.desk.reportview.delete_items` (`doctype`, `items` JSON) | `delete_bulk` (≤10) atau enqueue (>10) | 200 `{"message":[<gagal>]}` [O-HTTP] |
| `frappe.client.submit` / `cancel` | `doc.submit()` / `get_doc` + `doc.cancel()` | 200 `{"message": as_dict}` [O-HTTP] |
| `frappe.desk.form.save.cancel` / `savedocs` | lihat lifecycle.md 2.1 | |
| `POST /api/resource/<dt>/<n>` + `run_method=submit\|cancel\|discard` | `execute_doc_method`: `check_permission("write")`, `run_method` | 200 `{"data": <doc no_nulls>}` [O-HTTP] |
| `POST /api/v2/document/<dt>/<n>/method/<m>` | `check_permission(PERMISSION_MAP[POST])`, `run_method` | 200 `{"docs":[as_dict], "data": <doc no_nulls>}` [O-HTTP] |
| Desk Delete (form) | `linked_with.get_linked_docs_to_delete`, lalu `frappe.client.delete` | [S] |
| Desk Cancel (form) | `linked_with.get_submitted_linked_docs`, lalu `frappe.desk.form.save.cancel` | [S] |

Catatan:

- `data` dari `run_method` berasal dari `Document.__json__` = `as_dict(no_nulls=True)`, sehingga `amended_from: null`
  tidak muncul. `docs` v2 memakai `as_dict()` dengan null [O-HTTP].
- Desk Amend hanya menyalin dokumen di klien lalu memanggil `savedocs Save` dengan `amended_from` (lifecycle.md 2.9).

### 2.2 `delete_doc`: urutan langkah

Argumen bawaan: `force=0`, `ignore_doctypes=[]`, `for_reload=False`, `ignore_permissions=False`, `flags=None`,
`ignore_on_trash=False`, `ignore_missing=True`, `delete_permanently=False`. Semua pintu masuk HTTP memakai bawaan
kecuali `ignore_missing=False`.

1. **DocType virtual** (`is_virtual_doctype`): `get_doc`, `update_flags`, `check_permission_and_not_submitted`.
   Controller tanpa `delete()` sendiri menghasilkan `"{dt} is a Virtual DocType and must implement its own delete()
   method."` [S]. Karat: D-4 (S-DOC-01).
2. `frappe.db.exists(dt, name)`: `SELECT name FROM tab<dt> WHERE name=%s LIMIT 1` [O-konsol].
   - Untuk Single, hasilnya nama DocType bila `name == dt` [O-konsol].
   - Tidak ada dan `ignore_missing=False`: `raise frappe.DoesNotExistError(doctype=dt)` **tanpa pesan**. Hasilnya 404
     `{"exc_type":"DoesNotExistError"}` (v1) atau `{"errors":[{"type":"DoesNotExistError"}]}` (v2), tanpa
     `exception`/`exc`/`_server_messages` karena `report_error` tidak memberi traceback untuk 404 [O-HTTP].
   - `handle_does_not_exist_error` mengubahnya menjadi 403 `PermissionError` bila user tidak punya hak DocType
     (`check_doctype_permission`) [O-HTTP, `user_website`].
   - Tidak ada dan `ignore_missing=True`: `return False` tanpa efek.
3. `doctype == "DocType"`: cabang khusus (Custom Field, `__global_search`, `delete_controllers`). Karat M3: D-4.
4. Lock tanpa menunggu: `frappe.db.get_value(dt, name, for_update=True, wait=False)`, yaitu
   `SELECT name FROM tab<dt> WHERE name=%s ORDER BY creation DESC LIMIT 1 FOR UPDATE NOWAIT` [O-konsol].
   - Gagal karena `QueryTimeoutError` atau `QueryDeadlockError` ditangani `frappe.throw("This document can not be deleted
     right now as it's being modified by another user. Please try again after some time.", exc=type(error))`.
   - Hasilnya 500 (kelas tanpa `http_status_code`) dengan `_server_messages` [O-HTTP, baris dikunci sesi mariadb lain].
   - Untuk Single, query-nya `SELECT field,value FROM tabSingles WHERE field IN ('name') AND doctype=%s` tanpa lock
     [O-konsol].
5. `doc = frappe.get_doc(dt, name)`: `SELECT *` induk, lalu SELECT tiap child table `ORDER BY idx ASC`.
6. `update_flags(doc, flags, ignore_permissions)`.
7. `check_permission_and_not_submitted(doc)`:
   - Bila tidak `ignore_permissions` dan user bukan `"Administrator"`, `doc.check_permission("delete")` dijalankan
     (DocType standar: "Only the Administrator can delete a standard DocType."). System Manager pun lewat cek ini.
   - Bila `meta.is_submittable` dan docstatus 1, hasilnya `msgprint(..., raise_exception=True)` (ValidationError 417):
     `"{dt} {name}: Submitted Record cannot be deleted. You must <a href='https://docs.frappe.io/erpnext/user/manual/en/delete-submitted-document' target='_blank'> Cancel </a> it first."`
     [O-HTTP].
   - Cek submitted memakai `meta` dokumen yang dihapus. Baris child (meta tidak submittable) yang dihapus langsung
     tidak pernah ditolak walau induknya submitted [S].
8. `doc.flags.force_delete = force`. Kecuali `ignore_on_trash`: `run_method("on_trash")`, `flags.in_delete = True`,
   `run_method("on_change")` [O-konsol]. Untuk DocType fixture, hook `*` (`clear_doctype_notifications`,
   `process_workflow_actions`, `delete_doc_index`, `unlink_deleted_document`, `flow.triggers.dispatch`,
   `evaluate_milestone`) tidak menulis apa pun [O-konsol]. `run_method` juga memanggil `run_notifications`,
   `run_webhooks`, `run_server_script_for_doc_event`, `run_automations` (dipagari S-DOC-08).
9. Kecuali `force`:
   - `check_if_doc_is_linked(doc)` lalu `check_if_doc_is_dynamically_linked(doc)` (bagian 2.3-2.5).
   - `LinkExistsError` ditangkap. Bila `meta.has_field("enabled")` atau `meta.has_field("disabled")`, hasilnya
     `frappe.throw(_("You can disable this {0} instead of deleting it.").format(_(dt)), LinkExistsError)`, selain
     itu error dilempar ulang.
10. `update_naming_series(doc)` (bagian 2.6). Revert terjadi **sebelum** DELETE dan hanya bila cek link lolos.
11. `delete_from_table(dt, name, ignore_doctypes, doc)` (bagian 2.7).
12. `run_method("after_delete")` (hook `*`: `permission_log.make_perm_log`, no-op tanpa
    `get_permission_log_options`).
13. `remove_all(dt, name, from_delete=True, delete_permanently)` (bagian 2.11).
14. Kecuali `for_reload`: `frappe.enqueue("frappe.model.delete_doc.delete_dynamic_links", doctype, name,
    now=in_test|in_install|in_migrate|in_setup_wizard, enqueue_after_commit=True)` (bagian 2.10).
15. `delete_all_passwords_for`: `DELETE FROM __Auth WHERE doctype=%s AND name=%s`.
16. `doc.clear_cache()` (Redis `document_cache::<dt>::<name>`), `delete_for_document` (`DELETE FROM __global_search
    WHERE doctype AND name`), `delete_tags_for_document` (`DELETE FROM tabTag Link WHERE document_type AND
    document_name`) [O-konsol].
17. Kecuali `delete_permanently` (atau `for_reload`): `add_to_deleted_document(doc)` (bagian 2.8).
18. Kecuali `frappe.flags.in_patch`: `doc.notify_update()` (realtime `doc_update` dengan `modified` lama dan
    `list_update`, setelah commit), lalu `insert_feed(doc)` (bagian 2.9).

### 2.3 Cek link statis (`get_linked_docs`)

`get_link_fields(dt)` (cache per request di `frappe.flags.link_fields`) menjalankan tiga query **tanpa ORDER BY**
[O-konsol, trace]. Hasilnya digabung berurutan:

```sql
SELECT `name` FROM `tabDocType` WHERE `is_virtual`=1 ORDER BY `creation` DESC;
SELECT `tabDocField`.`parent`,`tabDocField`.`fieldname`,`tabDocType`.`issingle` `issingle` FROM `tabDocField`
  JOIN `tabDocType` ON `tabDocField`.`parent`=`tabDocType`.`name`
  WHERE `tabDocField`.`options`=%s AND `tabDocField`.`fieldtype`='Link' AND `tabDocType`.`is_virtual`=0 AND `tabDocField`.`is_virtual`=0;
SELECT `dt` `parent`,`fieldname`,(SELECT `tabDocType`.`issingle` FROM `tabDocType` WHERE `tabDocType`.`name`=`tabCustom Field`.`dt`) `issingle`
  FROM `tabCustom Field` WHERE `options`=%s AND `fieldtype`='Link' AND `is_virtual`=0 AND `dt` NOT IN (<virtual>);
SELECT `doc_type` `parent`,`field_name` `fieldname`,(SELECT ... `tabProperty Setter`.`doc_type`) `issingle`
  FROM `tabProperty Setter` WHERE `property`='options' AND `value`=%s AND NOT `field_name` IS NULL AND `doc_type` NOT IN (<virtual>);
```

Hasil di oracle [O-konsol]:

| Target | Link statis (urutan DB) |
| --- | --- |
| KT Simple | `KT Parent.simple`, `KT Types.ref_simple`, `KT Types Tag.simple` (child, Table MultiSelect) |
| KT Submittable | `KT Submittable.amended_from` |
| KT Tree | `KT Types.tree_node`, `KT Tree.old_parent`, `KT Tree.parent_kt_tree` |
| KT Parent, KT Types | kosong |

Daftar DocType yang diabaikan:

- Untuk `method="Delete"`: hook `ignore_links_on_delete` (29 DocType, termasuk Communication, ToDo, DocShare,
  Version, Comment, File, Tag Link, Activity Log, Workspace, Sidebar, Flow Run, ...).
- Untuk `method="Cancel"`: `doc.get("ignore_linked_doctypes")`, atribut yang di-set controller. Daftar ini **tidak**
  berlaku untuk Delete.

Untuk tiap `lf`:

1. Lewati bila `parent` termasuk yang diabaikan, atau (`fieldname=="amended_from"` dan Cancel).
2. `frappe.get_meta(parent)`. Bila `DoesNotExistError`, `clear_last_message` lalu lanjut.
3. `issingle`: `get_single_value(parent, field) == doc.name` menghasilkan `{reference_doctype: parent,
   reference_docname: parent}`, **tanpa** filter docstatus untuk method mana pun [S].
4. Selain itu: `SELECT name, docstatus[, parent, parenttype] FROM tab<parent> WHERE <field>=%s` (`order_by=None`,
   tanpa LIMIT kecuali `limit`) [O-konsol]:

   ```sql
   SELECT `name`,`docstatus` FROM `tabKT Parent` WHERE `simple`=%(param1)s
   SELECT `name`,`docstatus`,`parent`,`parenttype` FROM `tabKT Types Tag` WHERE `simple`=%(param1)s
   ```

5. Per baris:
   - `linked_parent_doctype = parenttype` bila ada `parent`, selain itu `parent` DocType. Lewati bila termasuk yang
     diabaikan.
   - Bila `method != "Delete"` dan (bukan Cancel **atau** docstatus bukan 1), lewati. Artinya Delete menerima
     **semua** docstatus, Cancel hanya submitted.
   - Bila DocType sama dan (`parent` atau `name`) `== doc.name`, lewati (rujukan ke diri sendiri) [O-konsol].
   - Selain itu, tambahkan `{doc, reference_doctype: linked_parent_doctype, reference_docname: parent or name}`.
6. `limit` (dipakai `linked_with` Desk): bila jumlah mencapai `limit`, hasilnya `LinkedDocumentsOverflow`.

`check_if_doc_is_linked` hanya memakai `links[0]`. Dengan banyak perujuk, yang dilaporkan adalah urutan field
pertama, lalu baris pertama dari query tanpa ORDER BY. Contoh: KT Simple yang dirujuk KT Parent dan KT Types
dilaporkan "linked with KT Parent" [O-HTTP].

### 2.4 Cek link dinamis (`get_dynamic_linked_docs`)

`get_dynamic_link_map()`:

- Disimpan per request di `frappe.local.dynamic_link_map`.
- Dibangun dari `dynamic_link_queries`:
  - DocField `fieldtype='Dynamic Link'` dari DocType non-virtual, `order by tabDocType.read_only,
    tabDocType.in_create`;
  - Custom Field Dynamic Link.
- Untuk DocType Single, field selalu dipetakan ke nama DocType Single itu. Selain itu, tiap nilai distinct kolom
  `options` (`select distinct <options> from tab<parent>`, cache Redis `dynamic_link_map::<parent>::<options>` 12 jam)
  menjadi key peta. Key `None` juga ada [O-konsol].
- Cache Redis dibuang saat `_validate_links` menemukan DocType tujuan baru (`invalidate_distinct_link_doctypes`,
  `document.py:3162`).

Hasil di oracle [O-konsol]:

| Target | Field dinamis (urutan) |
| --- | --- |
| KT Simple | `User Permission.for_value` (`allow`), `KT Types.ref_name` (`ref_doctype`) |
| KT Tree | `User Permission.for_value`, `KT Types.ref_name` |
| KT Types | `Comment.reference_name` (diabaikan saat Delete) |
| User | `Comment`, `KT Types`, `DocShare` |
| KT Submittable, KT Parent | kosong (sampai ada baris yang merujuknya; peta dibangun dari data) |

Untuk tiap `df`:

1. Lewati bila `df.parent` ada di `ignore_links_on_delete` (berlaku juga untuk Cancel), atau di
   `ignore_linked_doctypes` dan Cancel.
2. Single: `get_singles_dict(parent)`. Cocok bila `options` sama dan `fieldname == doc.name`, plus (Delete dan bukan
   cancelled, atau Cancel dan submitted). Hasilnya `reference_doctype = reference_docname = parent`, `at_position=""`.
3. Tabel:

   ```sql
   SELECT `name`,`docstatus`[,`parent`,`parenttype`,`idx`] FROM `tab<parent>`
     WHERE `<options>`=%s AND `<fieldname>`=%s [AND `status`='Queued' -- Submission Queue + Delete]
     AND `docstatus`<>2   -- Delete
     AND `docstatus`=1    -- Cancel
   ```

   [O-konsol]: `SELECT name,docstatus FROM tabUser Permission WHERE allow=%s AND for_value=%s AND docstatus<>2`.
4. Baris child: `reference_doctype=parenttype`, `reference_docname=parent`, `at_position="at Row: {idx}"`. Lalu cek
   ulang `ignore_links_on_delete`/`ignore_linked_doctypes` terhadap `parenttype`.

### 2.5 Pesan `LinkExistsError`

`raise_link_exists_exception(doc, ref_dt, ref_name, row="")`:

```text
_("Cannot delete or cancel because {0} {1} is linked with {2} {3} {4}").format(
    _(doc.doctype), get_link_to_form(doc.doctype, doc.name, doc.name),
    _(ref_dt) (kosong bila ref_dt == ref_name, "hack Single"), get_link_to_form(ref_dt, ref_name, ref_name), row)
```

- `get_link_to_form` = `<a href="{get_url_to_form(dt, name)}">{label}</a>`.
- `get_url_to_form` = `get_url("/desk/{quoted(slug(dt))}/{quote(cstr(name), safe='')}")`, dengan `slug` = huruf
  kecil + spasi menjadi `-`.
- Contoh: `http://oracle.localhost/desk/kt-single/KT%20Single` [O-konsol].
- `get_url`: urutannya `conf.host_name`, lalu `request.host` dengan protokol dari `X-Forwarded-Proto`, lalu
  `http://<site>`. Port ditambah bila `http_port` (atau `webserver_port` di developer mode) dan tidak ada
  `restart_supervisor_on_update`/`restart_systemd_on_update` [S]. Di oracle tidak ada port [O-HTTP].
- Untuk link biasa `row` kosong, jadi pesan diakhiri **satu spasi**. Untuk Single, `{2}` kosong sehingga ada dua spasi
  sebelum `<a`. Untuk link dinamis dari child, `{4}` = `at Row: N`.
- `frappe.throw(..., LinkExistsError)` menghasilkan msgprint `raise_exception` (judul "Message", indikator merah).
  Akibatnya `exception` v1 memuat teks mentah, sedangkan `_server_messages` memuat hasil `clean_html`:
  `<a href=\"...\" rel=\"noopener noreferrer\">` [O-HTTP].
- Varian "disable" (DocType ber-field `enabled`/`disabled`): `message_log` berisi **dua** entri, yaitu pesan "Cannot
  delete or cancel ..." lalu "You can disable this KT Single instead of deleting it.". `exception` memuat yang kedua
  [O-konsol, KT Single + link palsu].

### 2.6 Revert seri (`update_naming_series` + `revert_series_if_last`)

- `meta.autoname` diawali `naming_series:` dan `doc.naming_series` ada: `revert_series_if_last(doc.naming_series,
  name, doc)`.
- Bagian sebelum `:` bukan `Prompt`/`field`/`hash`/`autoincrement`: `revert_series_if_last(meta.autoname, name,
  doc)`. Ini juga berlaku untuk `format:...` dan `UUID`. `By fieldname` (`field:`) dilewati.

Algoritma `revert_series_if_last(key, name, doc)`:

1. Bila `".#"` ada di key: `prefix, hashes = key.rsplit(".", 1)`. Bila `#` tidak ada di `hashes` (mis.
   `SINV-.####.-2021`), `#+` dicari di key, `hashes` dibuang dari `name`, dan hash dibuang dari prefix. Selain itu
   `prefix = key`.
2. Bila `"."` ada di prefix (placeholder `.YYYY.` dsb.), panjang hasil `parse_naming_series(prefix.split("."), doc)`
   menjadi batas: `count = cint(name[batas:])`, `prefix = name[:batas]`. Selain itu `count =
   cint(name.replace(prefix, ""))`.
3. `SELECT current FROM tabSeries WHERE name=%s FOR UPDATE`. Bila `current == count`, `UPDATE tabSeries SET
   current = current - 1 WHERE name=%s`.

Hasil di oracle:

| Autoname / seri | Nama | Kunci | Hasil | Bukti |
| --- | --- | --- | --- | --- |
| `KTS-.#####` | `KTS-00008` (current 8) | `KTS-` | 8 menjadi 7 | [O-HTTP] |
| `KTS-.#####` | `KTS-00008-1`, `KTS-00008-2` | `KTS-` | `cint("00008-1")=0`, tidak revert | [O-HTTP] |
| `naming_series:` `KT-SER-.YYYY.-` | `KT-SER-2026-00004` | `KT-SER-2026-` | revert | [O-konsol] |
| `naming_series:` `KT-.####` | `KT-0003` terakhir / bukan terakhir | `KT-` | revert / hanya SELECT FOR UPDATE | [O-konsol] |
| `format:KTP-{#####}` | `KTP-00013` | `format:KTP-{#####}` (tidak ada) | tidak pernah revert; seri sebenarnya `''` tetap naik | [O-HTTP] |
| `hash`, `Prompt` | | | tanpa query | [O-konsol] |

### 2.7 `delete_from_table` dan child

- Bila `doctype != "DocType"` dan `doctype == name` (Single): `DELETE FROM tabSingles WHERE doctype=%s`
  [O-konsol, di-rollback]. Seluruh nilai Single hilang. Administrator bisa melakukannya lewat REST, sehingga skenario
  self-check tidak boleh mencobanya.
- Selain itu: `DELETE FROM tab<dt> WHERE name=%s`.
- Child: `[df.options for df in meta.get_table_fields() if not get_meta(df.options).is_virtual]` dikurangi
  `ignore_doctypes`, lalu `DELETE FROM tab<child> WHERE parenttype=%s AND parent=%s` (tanpa `parentfield`, satu per
  DocType child unik, urutan set Python) [O-konsol].
- Table MultiSelect ikut terhapus: `tabKT Types Tag` milik `research-del-t2` hilang [O-HTTP].

### 2.8 Deleted Document

`frappe.get_doc(doctype="Deleted Document", deleted_doctype, deleted_name, data=doc.as_json(), owner=session.user).db_insert()`
[O-konsol]:

- **Hanya `db_insert`**:
  - `set_new_name` (event `before_naming` dan `autoname` tanpa controller) menghasilkan nama hash;
  - `creation = modified = now()` dan `modified_by = session.user` diisi `db_insert`; `owner` dari argumen;
  - tanpa validate, tanpa Version, tanpa realtime, tanpa feed.
- Kolom: `name, owner, creation, modified, modified_by, docstatus=0, idx=0, deleted_name, deleted_doctype,
  restored=0, new_name=NULL, data`.
- Dilewati untuk `doc.doctype == "Deleted Document"` dan `in_install == "frappe"`.
- `data = frappe.as_json(doc.as_dict())`:
  - `indent=1`, `sort_keys`, `ensure_ascii`, separator `", "`/`": "`, null dipertahankan.
  - Child table ada di key fieldname-nya, berisi `as_dict` baris.
  - Key privat truthy ikut: `_user_tags`, `__islocal`, `__onload`, `_liked_by`, `__run_link_triggers`, `__unsaved`.
    **`_assign`, `_comments`, dan `_seen` tidak ikut** [O-HTTP: `_user_tags` ada, `_assign`/`_comments` tidak].
  - Nilainya bertipe hasil load DB:
    - Float/Currency/Percent/Rating menjadi float (`"rating": 0.0`);
    - Int/Check menjadi int;
    - Select kosong menjadi `""`;
    - Password berisi `"*******"` dari kolom;
    - Date menjadi `"2026-01-01"`; Datetime menjadi `str()` mikrodetik.
  - Untuk Single: `"idx": "0"` (teks dari `tabSingles`) dan `"creation": null` [O-konsol].

Contoh `data` (KT Simple, [O-HTTP]):

```json
{
 "amount": 0.0,
 "creation": "2026-12-08 09:22:59.101583",
 "docstatus": 0,
 "doctype": "KT Simple",
 "idx": 0,
 "modified": "2026-12-08 09:22:59.101583",
 "modified_by": "Administrator",
 "name": "90v8hqgeai",
 "notes": null,
 "owner": "Administrator",
 "posting_date": null,
 "qty": 0,
 "rate": 0.0,
 "secret_note": null,
 "status": "Open",
 "title": "research-del-s1",
 "user": null
}
```

### 2.9 Feed Comment "Deleted" (`insert_feed`)

Feed dilewati bila salah satu kondisi ini benar: `in_install`, `in_uninstall`, `in_import`, atau kelas controller
punya `no_feed_on_delete` (Comment, Communication, File, DocShare, Deleted Document, Data Import Log).

Bila tidak dilewati, yang dijalankan adalah `frappe.get_doc({"doctype":"Comment","comment_type":"Deleted",
"reference_doctype":dt,"subject":f"{_(dt)} {name}","full_name":get_fullname(doc.owner)}).insert(ignore_permissions=True)`.

- Insert penuh: `before_insert` ... `on_change`, hook `*`, dan realtime Comment [O-konsol].
- `get_fullname(doc.owner)` menjalankan `SELECT first_name,last_name FROM tabUser WHERE name=%s` [O-konsol].
  `full_name` bukan kolom, jadi dibuang.
- `Comment.validate`: `comment_email = session.user` (bukan owner dokumen) dan `content = sanitize_html(None)` =
  NULL.
- `after_insert`: `notify_mentions` (content kosong, no-op) dan `notify_change("add")` (tipe "Deleted" tidak ada di
  `key_map`, no-op).
- `on_update`: `update_comment_in_doc` keluar untuk tipe bukan "Comment".
- Baris hasil [O-HTTP]: `comment_type=Deleted`, `comment_email=<user>`, `subject="KT Simple 90v8hqgeai"`,
  `reference_doctype=KT Simple`, sedangkan `reference_name`, `reference_owner`, `content`, `comment_by`, dan
  `ip_address` NULL; `published=0`, `seen=0`.
- `reference_name` yang NULL membuat baris ini selamat dari `delete_dynamic_links`.

### 2.10 Job `delete_dynamic_links` (setelah commit)

Job dijalankan di worker RQ setelah commit request. Di oracle, job biasanya sudah selesai pada SELECT pertama setelah
respons, tetapi bisa terlihat setengah jalan: ToDo sudah hilang, Comment belum [O-HTTP]. Isinya raw SQL tanpa
controller (`frappe.db.delete`/`UPDATE`):

| Langkah | Tabel | Kondisi |
| --- | --- | --- |
| DELETE | `tabSubmission Queue` | `ref_doctype`, `ref_docname` |
| DELETE | `tabToDo` | `reference_type`, `reference_name` (tanpa `ToDo.on_trash`, `_assign` tidak disentuh lagi) |
| DELETE | `tabEmail Unsubscribe` | `reference_doctype`, `reference_name` |
| DELETE | `tabDocShare` | `share_doctype`, `share_name` |
| DELETE | `tabVersion` | `ref_doctype`, `docname` |
| DELETE | `tabComment` | `reference_doctype`, `reference_name` (Comment, Assigned, Attachment, Like, ...) |
| DELETE | `tabView Log` | `reference_doctype`, `reference_name` |
| DELETE | `tabDocument Follow` | `ref_doctype`, `ref_docname` |
| DELETE | `tabNotification Log` | `document_type`, `document_name` |
| DELETE | `tabCommunication Link` | `link_doctype`, `link_name` |
| UPDATE NULL | `tabCommunication` | `reference_doctype`, `reference_name` |
| UPDATE NULL | `tabActivity Log` | `reference_doctype`/`reference_name`, lalu `timeline_doctype`/`timeline_name` |

Lifecycle dokumen tidak pernah menulis `tabActivity Log`; hapus hanya me-NULL-kan referensinya [O-HTTP: tidak ada
baris].

### 2.11 Tag, password, global search, lampiran

- **`_user_tags`/Tag**: `tabTag Link` dihapus sinkron. Master `tabTag` (`research-del-tag`) tetap ada [O-HTTP].
- **Password**: baris `__Auth` (`KT Types`, `research-del-t1`, `password`) dihapus sinkron [O-HTTP].
- **Global search**: DELETE dijalankan selalu, bahkan untuk DocType tanpa field `in_global_search` [O-konsol].
- **Lampiran**: `remove_all(from_delete=True)` menjalankan `SELECT name FROM tabFile WHERE attached_to_doctype AND
  attached_to_name ORDER BY creation DESC`, lalu `frappe.delete_doc("File", fid, ignore_permissions=True,
  delete_permanently=...)` per file. Ini delete penuh rekursif dengan controller File: `on_trash` menghapus file dari
  disk. Hasilnya **Deleted Document untuk File** (tanpa feed, karena `no_feed_on_delete`) dan job
  `delete_dynamic_links` untuk File. Tidak ada Comment "Attachment Removed" [O-HTTP: `tabFile` hilang,
  `/private/files/research-del.txt` hilang dari disk, Deleted Document `File`]. Error 1054 ditelan.

### 2.12 `frappe.client.delete`, REST v1 dan v2

`client.delete_doc(doctype, name)` (dipakai `frappe.client.delete` dan v2):

1. `frappe.is_table(doctype)`:
   1. `frappe.db.get_value(dt, name, ["parenttype","parent","parentfield"])`. Bila tidak ada, `DoesNotExistError(doctype=dt)`
      dilempar. Untuk Administrator hasilnya 404. Untuk `user_website`, `handle_does_not_exist_error` lalu
      `check_doctype_permission("KT Child")` menghasilkan 403 `"Please specify a valid parent DocType for <strong>KT Child</strong>"`
      [O-HTTP].
   2. `parent = get_doc(parenttype, parent)`. Bila `parent.has_permission("write")` palsu, `DoesNotExistError(doctype=dt)`.
   3. Cari baris di `parent.get(parentfield)` dengan nama sama, lalu `parent.remove(row)` (menomori ulang `idx`) dan
      `parent.save()` (lifecycle penuh, Version `removed`, `modified` induk naik). Bila baris tidak ditemukan di
      parentfield itu, tidak terjadi apa pun dan respons tetap sukses.
   4. Tidak ada Deleted Document maupun feed untuk baris [O-HTTP].
2. Selain itu `frappe.delete_doc(dt, name, ignore_missing=False)`.

Perilaku REST:

- **v1** memanggil `frappe.delete_doc` langsung (`# TODO: child doc handling`). Untuk DocType child, baris dihapus
  sebagai dokumen berdiri sendiri [O-HTTP]:
  - Izin `delete` dicek terhadap induk lewat `parenttype` (`user_limited` sukses, `user_website` 403 "... for document
    <strong>KT Parent</strong>").
  - `DELETE FROM tabKT Child WHERE name=%s`.
  - Deleted Document `KT Child` (berisi `parent`/`parentfield`/`parenttype`) dan Comment "Deleted" `subject="KT
    Child <row>"`.
  - `modified` induk tetap, tanpa Version induk, dan `idx` baris lain tidak dinomori ulang (sisa baris ber-`idx` 2).
- **Status**: v1 dan v2 men-set `http_status_code = 202` lalu `return "ok"`. `frappe.client.delete` mengembalikan
  `None`, jadi body `{}` dengan 200.
- **Error v2** berbentuk `{"errors":[{"type", "exception": <traceback>, "message": <clean_html>, "as_table",
  "title", "indicator"}]}`. `raise_exception` dan `__frappe_exc_id` dibuang oleh `_link_error_with_message_log`.
  Bila ada pesan lain, pesan itu masuk ke `messages` [O-HTTP, S].

### 2.13 Hapus massal Desk (`frappe.desk.reportview.delete_items`)

1. `items = sorted(json.loads(form_dict.items), reverse=True)`.
2. Bila `len > 10`, hasilnya `frappe.enqueue("frappe.desk.reportview.delete_bulk", ...)` dan `return None` (body `{}`)
   [S].
3. `delete_bulk(doctype, items)`, per item:
   - `frappe.flags.in_bulk_delete = True` lalu `frappe.delete_doc(doctype, d)` (`ignore_missing=True`: item yang
     tidak ada dilewati diam-diam).
   - Bila `len(items) >= 5`, realtime `progress` dikirim.
   - Sukses: `frappe.db.commit()` per item. Gagal: `frappe.db.rollback()` lalu item dicatat sebagai gagal.
4. Bila ada yang gagal tetapi tidak semua, `clear_messages()` lalu rekursi `delete_bulk(doctype, gagal)`. Bila semua
   gagal, msgprint `realtime=True` "Failed to delete {n} documents: {..}" (judul "Bulk Operation Failed", lewat
   realtime, **tidak** di respons) dan list yang gagal dikembalikan. Bila semua sukses, msgprint realtime "Deleted
   {n} records from {doctype} doctype" dan `[]` dikembalikan.
5. Hasil nyata [O-HTTP]: tiga item (satu ter-link) menghasilkan `{"message":["<linked>"], "_server_messages":
   "[<LinkExistsError dari percobaan ulang terakhir>]"}`. Dua dokumen lain sudah di-commit dan punya Deleted Document.

### 2.14 Submit dan cancel

Tabel transisi dan hook ada di lifecycle.md 2.6, 2.7, dan 2.11. Hal yang khusus topik ini:

- Pesan transisi ilegal [O-HTTP]. Semua 417 tanpa `_server_messages` karena `raise` langsung, bukan msgprint:

  | Aksi | Hasil |
  | --- | --- |
  | `frappe.client.cancel` / `frappe.desk.form.save.cancel` pada draft | `DocstatusTransitionError` "Cannot change docstatus from 0 (Draft) to 2 (Cancelled)" |
  | `frappe.client.cancel` pada cancelled | `ValidationError` "Cannot edit cancelled document" |
  | `frappe.client.submit` (dict dari `frappe.client.get`) pada cancelled | sama |
  | `frappe.client.submit` pada submitted | **200**: menjadi `update_after_submit`, `modified` naik, tanpa Version |
  | v1 `run_method=cancel` pada cancelled | 417 "Cannot edit cancelled document" |

- `check_no_back_links_exist` berjalan di `run_post_save_methods` untuk `_action == "cancel"`, **setelah**
  `on_cancel` dan setelah UPDATE `docstatus=2`. Dilewati bila `flags.ignore_links`. Isinya `check_if_doc_is_linked(self,
  "Cancel")` lalu dinamis. Hanya perujuk submitted yang menahan:

  | Kasus | Hasil | Bukti |
  | --- | --- | --- |
  | B submitted dirujuk A submitted (field Link palsu `title` lewat `frappe.flags.link_fields`) | `LinkExistsError` "Cannot delete or cancel because KT Submittable <a ...>KTS-00008</a> is linked with KT Submittable <a ...>KTS-00009</a> " | [O-konsol] |
  | Sama, `doc.ignore_linked_doctypes=["KT Submittable"]` | cancel sukses | [O-konsol] |
  | Sama, `doc.flags.ignore_links=True` | cancel sukses | [O-konsol] |
  | Perujuk cancelled atau draft | cancel sukses (delete tetap tertahan, 2.3) | [O-konsol] |
  | Dirujuk KT Types draft lewat Dynamic Link | cancel sukses; delete setelahnya tertahan "linked with KT Types ..." | [O-konsol] |
  | `amended_from` | tidak pernah diperiksa saat Cancel (SQL ke `tabKT Submittable WHERE amended_from` tidak muncul di trace) | [O-konsol] |

- Cancel tidak menjalankan `_validate_links`/`_validate`. Submit menjalankan `_validate_links` dengan
  `CancelledLinkError` "Cannot link cancelled document: {label}: {value}" untuk Link ke dokumen submittable yang
  cancelled, kecuali `amended_from`. Contohnya submit `KTS-00008-1` yang `amended_from`-nya cancelled tetap sukses
  [O-HTTP].
- Trace cancel [O-konsol]:
  1. `SELECT *` (get_doc), lalu `SELECT * ... FOR UPDATE`, lalu `before_cancel`.
  2. `UPDATE ... docstatus=2`, lalu `on_cancel`.
  3. Query link fields, lalu `SELECT name,docstatus FROM tabKT Types WHERE ref_doctype=%s AND ref_name=%s AND
     docstatus=1`.
  4. Version `[["docstatus",1,2]]`, lalu `on_change`.
- Izin: transisi dicek dua kali (`_check_transition_permission`: dokumen baru, lalu `has_permission` pada dokumen
  lama). Fixture: KT User punya submit/cancel/amend di KT Submittable.

### 2.15 Amend

Server hanya melihat insert dokumen yang membawa `amended_from` (Desk menyalin di klien).

1. `_validate_links` berjalan sebelum naming. `amended_from` yang tidak ada menghasilkan 417 `LinkValidationError`
   "Could not find Amended From: research-del-nope", dan seri tidak terpakai [O-HTTP].
2. `set_new_name` → `_set_amended_name`:
   1. `frappe.db.get_value("Amended Document Naming Settings", {"document_type": dt}, "action", cache=True)`. Bila
      kosong, dipakai `Document Naming Settings.default_amend_naming` (snapshot: "Amend Counter").
   2. "Default Naming" membuat naming biasa dilanjutkan (autoname/seri) [S].
   3. Selain itu: bila asal punya `amended_from`, `am_id = cint(asal.split("-")[-1]) + 1` dan prefix adalah bagian
      sebelum `-` terakhir. Selain itu `<asal>-1`.
   4. Hasilnya **langsung `return`**: tanpa `autoname`, tanpa Document Naming Rule, tanpa `validate_name`.
   5. Contoh [O-HTTP]: `KTS-00008` → `KTS-00008-1` → (cancel) → `KTS-00008-2`. `tabSeries KTS-` tidak berubah.
3. Duplikat: amend kedua dari `KTS-00008` menghasilkan nama `KTS-00008-1` lagi, lalu `db_insert` gagal dengan 409
   `DuplicateEntryError` [O-HTTP]:
   - `exception` = `"('KT Submittable', 'KTS-00008-1', IntegrityError(1062, \"Duplicate entry 'KTS-00008-1' for key 'PRIMARY'\"))"`;
   - msgprint "KT Submittable <strong>KTS-00008-1</strong> already exists", judul "Duplicate Name", **tanpa**
     `raise_exception`.
4. Setelah `db_insert` dan `after_insert`: `validate_amended_from()`. Bila
   `frappe.db.get_value(dt, amended_from, "docstatus") != 2`, hasilnya `frappe.throw(msg, title="Amendment Not
   Allowed")` (ValidationError 417):
   `"<a href=\"http://oracle.localhost/desk/kt-submittable/KTS-00008\">KTS-00008</a> cannot be amended because it is not cancelled. Please cancel the document before creating an amendment."`
   Insert di-rollback dan seri tidak berubah [O-HTTP].
5. `copy_attachments_from_amended_from()`: `get_attachments(dt, amended_from)` lalu insert File baru per lampiran
   (controller File) [S].
6. Version amend dibandingkan dengan dokumen asal [O-HTTP]:
   - `[["amended_from","","KTS-00008"],["name","KTS-00008","KTS-00008-1"],["docstatus",2,0]]`;
   - untuk amend ke-2: `[["amended_from","KTS-00008","KTS-00008-1"],["name","KTS-00008-1","KTS-00008-2"],["docstatus",2,0]]`.
7. Izin: server hanya memeriksa `create` (`insert`). Hak `amend` hanya dipakai Desk untuk menampilkan tombol [S].
8. Hapus: dokumen asal tertahan selama amendment ada, **apa pun docstatus amendment**. Hapus berurutan
   `-2`, `-1`, asal berhasil, dan revert seri hanya terjadi untuk asal [O-HTTP].

### 2.16 Update after submit (`allow_on_submit`)

Rincian ada di lifecycle.md 2.6. Tambahan dari topik ini:

- `frappe.client.set_value(title)` pada dokumen submitted menghasilkan 417 `UpdateAfterSubmitError` `" Not allowed to
  change <strong>Title</strong> after submission from <strong>research-del-x</strong> to
  <strong>research-del-x2</strong>"` (spasi di depan, judul "Cannot Update After Submit") [O-HTTP].
- `set_value(amount, "5")` dengan nilai DB 5.0 menghasilkan 200 karena hasil cast sama [O-HTTP].
- Cabang `allow_on_submit` yang diizinkan, child `Row #n:`, dan "baris baru di tabel `allow_on_submit` tidak
  divalidasi" hanya dari source [S], karena fixture tidak punya field itu (bagian 4.4).
- `frappe.client.delete` baris child milik induk submitted menjalankan `parent.remove` + `save` (UAS), sehingga untuk
  tabel non-`allow_on_submit` hasilnya "Not allowed to change {label} after submission from 2 to 1" [S].
  Sebaliknya v1 DELETE child lolos karena cek submitted memakai meta child [S].

### 2.17 Administrator dan user terbatas

| Aspek | Administrator | User terbatas |
| --- | --- | --- |
| Cek izin delete | Dilewati total (`session.user == "Administrator"`) | `check_permission("delete")`: role, `if_owner`, User Permission, share (share tidak punya hak delete) |
| Pesan 403 role | | `"User <strong>user_limited@example.com</strong> does not have doctype access via role permission for document <strong>KT Types</strong>"`, `_error_message` "No permission for KT Types", tanpa `exception`/`exc` (`disable_traceback`) [O-HTTP] |
| Pesan 403 User Permission | | `_server_messages` "Not allowed for KT Simple: <name>" (tanpa indikator) + `_error_message` "You need the 'delete' permission on <strong>KT Simple</strong> <name> to perform this action.", dengan `exception` "frappe.exceptions.PermissionError" [O-HTTP, user_perm] |
| `if_owner` (KT Owned milik Administrator) | | 403 "does not have doctype access via role permission ... KT Owned" [O-HTTP] |
| Urutan | | Izin dicek **sebelum** link: user_perm mendapat 403 walau dokumen ter-link; user_limited mendapat 417 LinkExistsError [O-HTTP] |
| Deleted Document `owner`, Comment `owner`/`comment_email` | Administrator | user yang menghapus [O-HTTP] |
| Dokumen tidak ada | 404 | 404 bila punya hak DocType; 403 bila tidak (`user_website`) [O-HTTP] |

### 2.18 Efek samping DB dan Redis per operasi (topik ini)

| Tabel/state | Delete | Cancel | Amend (insert) |
| --- | --- | --- | --- |
| `tab<dt>` + child | DELETE (Single: `tabSingles`) | UPDATE `docstatus=2` | INSERT `<asal>-N` |
| `tabSeries` | `-1` bila nomor terakhir (bukan `format:`/amend) | | tidak berubah |
| `tabDeleted Document` | INSERT (+ satu per File terlampir) | | |
| `tabComment` | INSERT "Deleted"; baris lain dihapus job | | |
| `tabVersion` | dihapus job | INSERT `[docstatus,1,2]` | INSERT diff amend |
| `tabToDo`, `tabDocShare`, `tabView Log`, `tabDocument Follow`, `tabNotification Log`, `tabEmail Unsubscribe`, `tabSubmission Queue`, `tabCommunication Link` | dihapus job | | |
| `tabCommunication`, `tabActivity Log` | referensi di-NULL-kan job | | |
| `tabTag Link` | DELETE sinkron | | |
| `_user_tags`, `_assign`, `_comments`, `_liked_by` | hilang bersama baris; hanya `_user_tags`/`_liked_by` masuk `data` | | |
| `__Auth`, `__global_search` | DELETE | | |
| `tabFile` + disk | hapus rekursif | | salin File (controller File) |
| Redis oracle | `document_cache::<dt>::<name>`; baca `dynamic_link_map::*` | `document_cache` | |
| Realtime (setelah commit) | `doc_update` (`modified` lama), `list_update`, plus `doc_update`/`list_update` Comment | `doc_update`/`list_update` + Version | sama dengan insert |

## 3. Contoh nyata dari oracle

Semua dijalankan 8 Des 2026 pukul 09:22-09:30. Skrip dan log lengkap ada di
`/tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/m3-delete/` (`e1`-`e9`, `c1`-`c6`).
Secret disamarkan. Login dan CSRF mengikuti lifecycle.md bagian 3. Token API ditulis `token <key>:<secret>`.

**D1. Hapus KT Simple yang dirujuk `KT Types.ref_simple` (Administrator).** [O-HTTP]

```sh
curl -s -b jar -H 'Host: oracle.localhost' -H "X-Frappe-CSRF-Token: <csrf>" -H 'Accept: application/json' \
  -X POST http://127.0.0.1:8020/api/method/frappe.client.delete --data 'doctype=KT+Simple&name=90v8hqgeai'
```

```json
417 {"exception":"frappe.exceptions.LinkExistsError: Cannot delete or cancel because KT Simple <a href=\"http://oracle.localhost/desk/kt-simple/90v8hqgeai\">90v8hqgeai</a> is linked with KT Types <a href=\"http://oracle.localhost/desk/kt-types/research-del-t1\">research-del-t1</a> ",
 "exc_type":"LinkExistsError","exc":"<traceback>",
 "_server_messages":"[\"{\\\"message\\\":\\\"Cannot delete or cancel because KT Simple <a href=\\\\\\\"http://oracle.localhost/desk/kt-simple/90v8hqgeai\\\\\\\" rel=\\\\\\\"noopener noreferrer\\\\\\\">90v8hqgeai</a> is linked with KT Types <a href=\\\\\\\"http://oracle.localhost/desk/kt-types/research-del-t1\\\\\\\" rel=\\\\\\\"noopener noreferrer\\\\\\\">research-del-t1</a> \\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<id>\\\"}\"]"}
```

Variasi lain:

- `DELETE /api/resource/KT Simple/<n>` memberi body yang sama.
- `DELETE /api/v2/document/KT Simple/<n>` memberi `417 {"errors":[{"type":"LinkExistsError","exception":"Traceback ...","message":"Cannot delete ... rel=\"noopener noreferrer\" ... ","as_table":false,"title":"Message","indicator":"red"}]}`.
- Child Table MultiSelect (`KT Types Tag.simple`) dilaporkan sebagai "linked with KT Types <a ...>research-del-t2</a> "
  (induk).
- Dynamic Link (`KT Types.ref_name`) memberi bentuk yang sama.
- Dokumen yang dirujuk KT Parent dan KT Types memberi "linked with KT Parent <a ...>KTP-00013</a> ".
- Setelah semua gagal: `tabKT Simple` utuh dan `tabDeleted Document` tidak bertambah.

**D2. Hapus KT Types bertag, berkomentar, ber-ToDo, berlampiran, dan berpassword.** [O-HTTP]

```text
sebelum: tabKT Types research-del-t1 _user_tags='research-del-tag' _assign='["Administrator"]' _comments='[{"name": "95duql6d20"}]'
         tabTag Link 95dmmisj0n; tabComment Assigned/Comment/Attachment (3); tabToDo 95dkrk49qb; tabFile f658a9e60d;
         __Auth (KT Types, research-del-t1, password)
POST frappe.client.delete doctype=KT Types&name=research-del-t1  ->  200 {}
segera:  Tag Link 0, ToDo 0 (job sedang jalan), Comment 3 lama + 1 "Deleted", File 0, __Auth 0,
         Deleted Document 95tuet8u31 (KT Types) + 95t6cera0s (File f658a9e60d, tanpa feed)
+3 dtk:  Comment hanya "Deleted"; Version/DocShare/Activity Log/Document Follow 0; tabTag research-del-tag masih ada
Comment 95t97ak78r: comment_type=Deleted comment_email=Administrator comment_by=NULL subject='KT Types research-del-t1'
                    reference_doctype='KT Types' reference_name=NULL content=NULL published=0 seen=0
Deleted Document data: {"_user_tags": "research-del-tag", "amount": 0.0, ..., "kind": "", ..., "password": "*******",
                        ..., "rating": 0.0, ..., "tags": [], "title": "research-del-t1", "tree_node": null}
```

**D3. v1 DELETE sukses dan baris yang ditulis.** [O-HTTP]

```text
DELETE /api/resource/KT%20Simple/90v8hqgeai   -> 202 {"data":"ok"}
tabDeleted Document 9ke8pkiohq owner=Administrator creation=modified=2026-12-08 09:24:01.459270 modified_by=Administrator
                    docstatus=0 idx=0 deleted_name=90v8hqgeai deleted_doctype=KT Simple restored=0 new_name=NULL data=<2.8>
tabComment 9kelb5sk62 creation=2026-12-08 09:24:01.460944 comment_type=Deleted comment_email=Administrator subject='KT Simple 90v8hqgeai'
```

**D4. Baris child.** [O-HTTP]

```text
KT Parent KTP-00013 items: 9112fcj2q8 (idx1 a), 911u8a4g6a (idx2 b)
DELETE /api/v2/document/KT%20Child/9112fcj2q8  -> 202 {"data":"ok"}
   KT Child: 911u8a4g6a idx=1 (dinomori ulang), modified induk = modified baris = 09:24:01.941447
   Version: {"added":[],"changed":[],"data_import":null,"removed":[["items",{...,"idx":1,"item":"a",...}]],"row_changed":[],"updater_reference":null}
   Deleted Document untuk baris: 0
DELETE /api/resource/KT%20Child/911u8a4g6a     -> 202 {"data":"ok"}   (v1, tanpa cabang child)
   KT Child sisa: 9kpccuf0k9 idx=2 (tidak dinomori ulang); modified induk tetap 09:24:02.531802; tanpa Version baru
   Deleted Document KT Child 911u8a4g6a data {"amount": 0.0, ..., "parent": "KTP-00013", "parentfield": "items", "parenttype": "KT Parent", ...}
   Comment Deleted subject='KT Child 911u8a4g6a' reference_doctype='KT Child'
DELETE /api/resource/KT%20Parent/KTP-00013     -> 202; KT Child parent=KTP-00013: 0; tabSeries '' tetap; Version induk hilang (job)
```

**D5. Tidak ada, DocType tidak ada.** [O-HTTP]

```text
POST frappe.client.delete KT Simple research-del-nope        -> 404 {"exc_type":"DoesNotExistError"}
DELETE /api/resource/KT%20Simple/research-del-nope           -> 404 {"exc_type":"DoesNotExistError"}
DELETE /api/v2/document/KT%20Simple/research-del-nope        -> 404 {"errors":[{"type":"DoesNotExistError"}]}
DELETE /api/v2/document/KT%20Child/research-del-nope         -> 404 {"errors":[{"type":"DoesNotExistError"}]}
POST frappe.client.delete doctype=KT Nope                    -> 404 {"exc_type":"DoesNotExistError","_server_messages":"[{\"message\":\"DocType KT Nope not found\",...,\"raise_exception\":1,...}]"}
user_website frappe.client.delete KT Simple research-del-nope -> 403 PermissionError "... does not have doctype access via role permission for document <strong>KT Simple</strong>"
user_website v2 DELETE KT Child <ada>                         -> 403 {"errors":[{"type":"PermissionError","message":"Please specify a valid parent DocType for <strong>KT Child</strong>","as_table":false,"title":"Message"}]}
```

**D6. Izin.** [O-HTTP] User terbatas memakai `Authorization: token <key>:<secret>`.

```text
user_perm    client.delete KT Simple (bukan seed-1)  -> 403 {"exception":"frappe.exceptions.PermissionError","exc_type":"PermissionError","exc":..,
             "_server_messages":"[{\"message\":\"Not allowed for KT Simple: 9t84nvrl0u\",\"as_table\":false,\"title\":\"Message\"}]",
             "_error_message":"You need the 'delete' permission on <strong>KT Simple</strong> 9t84nvrl0u to perform this action."}
user_limited client.delete KT Types                 -> 403 {"exc_type":"PermissionError","_server_messages":"[... does not have doctype access via role permission for document <strong>KT Types</strong> ...]","_error_message":"No permission for KT Types"}
user_limited v2 DELETE KT Simple milik Administrator -> 202; Deleted Document owner=user_limited@example.com; Comment comment_email=user_limited@example.com
user_limited v1/v2 DELETE KT Child                  -> 202 (v1 langsung: Deleted Document KT Child owner user_limited)
```

**D7. Submit, cancel, amend, hapus berantai (Administrator, `frappe.client.*`).** [O-HTTP]

```text
tabSeries KTS- 7
insert X (title research-del-x)                    -> 200 KTS-00008; seri 8
client.cancel draft                                -> 417 {"exception":"frappe.exceptions.DocstatusTransitionError: Cannot change docstatus from 0 (Draft) to 2 (Cancelled)","exc_type":"DocstatusTransitionError","exc":..}
desk save.cancel draft                             -> 417 sama
insert {amended_from: KTS-00008} (draft)           -> 417 ValidationError "<a href=\"http://oracle.localhost/desk/kt-submittable/KTS-00008\">KTS-00008</a> cannot be amended because it is not cancelled. Please cancel the document before creating an amendment." (judul "Amendment Not Allowed"); seri 8
insert {amended_from: research-del-nope}           -> 417 LinkValidationError "Could not find Amended From: research-del-nope"; seri 8
client.submit                                      -> 200 docstatus 1; Version [["docstatus",0,1]]
DELETE v1 submitted                                -> 417 ValidationError "KT Submittable KTS-00008: Submitted Record cannot be deleted. You must <a href='https://docs.frappe.io/erpnext/user/manual/en/delete-submitted-document' target='_blank'> Cancel </a> it first."
client.submit lagi                                 -> 200, modified naik, Version tidak bertambah
client.set_value title                             -> 417 UpdateAfterSubmitError " Not allowed to change <strong>Title</strong> after submission from <strong>research-del-x</strong> to <strong>research-del-x2</strong>"
client.set_value amount "5"                        -> 200
desk save.cancel                                   -> 200; client.cancel lagi / client.submit -> 417 "Cannot edit cancelled document" (tanpa _server_messages)
amend X                                            -> 200 KTS-00008-1 (seri 8); Version [["amended_from","","KTS-00008"],["name","KTS-00008","KTS-00008-1"],["docstatus",2,0]]
amend X lagi                                       -> 409 DuplicateEntryError ('KT Submittable', 'KTS-00008-1', IntegrityError(1062, ...)); msgprint "KT Submittable <strong>KTS-00008-1</strong> already exists" judul "Duplicate Name"
submit + cancel KTS-00008-1; amend                 -> KTS-00008-2 (amended_from KTS-00008-1)
client.delete KTS-00008   (KTS-00008-1 cancelled ada) -> 417 LinkExistsError "... KTS-00008 ... is linked with KT Submittable ... KTS-00008-1 "
client.delete KTS-00008-1 (KTS-00008-2 draft ada)     -> 417 LinkExistsError
client.delete -2, -1                               -> 200 {} ; seri tetap 8
client.delete KTS-00008                            -> 200 {} ; seri 8 -> 7
```

**D8. Baris dikunci sesi lain.** [O-HTTP]

```sh
mariadb ... -e "START TRANSACTION; SELECT name FROM \`tabKT Simple\` WHERE name='cqcs0rb22b' FOR UPDATE; SELECT SLEEP(6); ROLLBACK;" &
```

```json
500 {"exception":"frappe.exceptions.QueryTimeoutError: This document can not be deleted right now as it's being modified by another user. Please try again after some time.",
 "exc_type":"QueryTimeoutError","exc":"<traceback>","_server_messages":"[{\"message\":\"This document can not be deleted right now ...\",...,\"indicator\":\"red\",\"raise_exception\":1,...}]"}
```

Waktu jawab 0,06 detik karena NOWAIT. Setelah lock lepas, hapus sukses.

**D9. `delete_items` dan `run_method`.** [O-HTTP]

```text
POST frappe.desk.reportview.delete_items doctype=KT Simple&items=["ar0l8t5c1g","90vg16mh7g","ar046mihdc"]
  -> 200 {"message":["90vg16mh7g"],"_server_messages":"[<LinkExistsError ... research-del-t2 ...>]"}; dua lainnya terhapus + Deleted Document
POST /api/resource/KT Submittable/KTS-00008  run_method=submit
  -> 200 {"data":{"name":"KTS-00008",...,"docstatus":1,"idx":0,"title":"research-del-y","amount":1.0,"doctype":"KT Submittable"}}   (tanpa amended_from: no_nulls)
POST /api/v2/document/KT Submittable/KTS-00008/method/cancel
  -> 200 {"docs":[{...,"docstatus":2,...,"amended_from":null,"doctype":"KT Submittable"}],"data":{...tanpa amended_from...}}
```

**D10. Konsol (rollback).** [O-konsol]

```text
cancel B (A submitted me-link B via link palsu)  ERR LinkExistsError Cannot delete or cancel because KT Submittable <a ...>KTS-00008</a> is linked with KT Submittable <a ...>KTS-00009</a>
cancel B dengan ignore_linked_doctypes=["KT Submittable"] / flags.ignore_links  OK docstatus 2
get_dynamic_linked_docs(C, "Cancel") = []; get_dynamic_linked_docs(C, "Delete") = [{reference_doctype: KT Types, reference_docname: research-del-tc, at_position: ""}]
delete KT Simple yang dirujuk User Permission   ERR LinkExistsError ... is linked with User Permission <a href=".../desk/user-permission/ahg6jml4m7">ahg6jml4m7</a>
delete KT Single dengan link palsu               ERR LinkExistsError 'You can disable this KT Single instead of deleting it.'  message_log = [pesan "Cannot delete ... KT Single <a href=\".../desk/kt-single/KT%20Single\" ...>", pesan "You can disable ..."]
delete KT Single tanpa link                      DELETE FROM tabSingles WHERE doctype='KT Single'; Deleted Document data {"company_name": ..., "creation": null, ..., "idx": "0", ...}
user_limited delete KT Single                    PermissionError
```

Trace SQL lengkap ada di `c4.out` (link check KT Simple, cancel, delete dengan revert `KTS-`) dan `c6.out` (revert
`naming_series:`).

## 4. Kebutuhan M3

### 4.1 Wajib nyata di M3

1. **`delete_doc` lengkap** (bagian 2.2) untuk DocType plain (fixture dan kustom), termasuk Single:
   - `exists` + `DoesNotExistError(doctype)` tanpa pesan, lock `FOR UPDATE NOWAIT` + `QueryTimeoutError` 500;
   - izin `delete` (non-Administrator, lewat `karat_perm::check_permission`), tolak submitted;
   - hook `on_trash`/`on_change`/`after_delete` lewat dispatcher lifecycle;
   - cek link statis dan dinamis lengkap dengan varian "disable" (dua pesan);
   - revert seri, `delete_from_table` (child, Single);
   - DELETE `__Auth`, `__global_search`, `tabTag Link`;
   - Deleted Document (`as_json` indent 1) dan feed Comment "Deleted";
   - `notify_update` diantrekan (dikirim M4).
   - Opsi `force`, `ignore_doctypes`, `ignore_permissions`, `ignore_on_trash`, `delete_permanently`, `ignore_missing`
     untuk pemanggil internal.
2. **Cek link** (FR-DOC-11) sebagai modul bersama untuk Delete dan Cancel:
   - `get_link_fields` (tiga sumber, tanpa ORDER BY, cache per request);
   - `get_dynamic_link_map` (urutan `read_only, in_create`, Single, distinct per field);
   - `ignore_links_on_delete` dari manifest hooks;
   - `ignore_linked_doctypes` (Cancel); `limit` + `LinkedDocumentsOverflow` (dipakai Desk M4);
   - pesan dengan `get_link_to_form` (port `get_url`, `get_url_to_form`, `slug`, `quote`).
3. **`delete_dynamic_links`** sebagai pekerjaan after-commit di transaksi baru (tabel di bagian 2.10). Antrean
   after-commit dibangun bersama lifecycle.md 6.3.
4. **Endpoint**:
   - `frappe.client.delete` (cabang child: `remove` + `save` dengan renumber `idx`, `DoesNotExistError` bila tanpa
     write induk);
   - REST v1 DELETE (tanpa cabang child, termasuk bug baris child) dan v2 DELETE (202 `ok`);
   - `frappe.desk.reportview.delete_items` untuk ≤10 item: commit/rollback per item, rekursi, pesan
     `realtime=True` tidak masuk respons. Hapus dari list Desk dipakai user sehari-hari.
5. **Cancel**: `check_no_back_links_exist` setelah `on_cancel`, menghormati `flags.ignore_links` dan
   `ignore_linked_doctypes` (atribut dokumen `doc.get("ignore_linked_doctypes")` dengan semantik `set.update`/`in`
   Python, bisa dikirim klien; bukan field `DocFlags` sejak `f66b711`, temuan review L2-01).
6. **Amend**: `_set_amended_name` (termasuk lookup `Amended Document Naming Settings`/`default_amend_naming` dan
   "Default Naming"), `validate_amended_from` setelah `after_insert`, pengecualian `amended_from` dari
   `CancelledLinkError` (sudah ada di `save.rs:validate_links` [K]), Version amend (lifecycle).
7. **Transisi**: pesan ilegal persis (bagian 2.14), `frappe.client.submit`/`cancel`, `run_method`
   submit/cancel/discard lewat v1/v2. Respons `data` memakai `as_dict(no_nulls=True)`.
8. **Prasyarat yang harus selesai lebih dulu**:
   - ammonia `clean_html` untuk `<a href ... target>` (S-HTTP-15);
   - antrean after-commit di `Ctx`, termasuk eksekusi saat commit **di tengah handler** (`delete_bulk`);
   - dispatcher hook dan ADR controller (lifecycle.md 6.1);
   - insert internal Comment (validate sempit) dan Deleted Document (`db_insert` saja) di bawah
     `Use::InternalInsert`.

Stub M3 yang terhapus (seluruhnya atau porsinya) oleh topik ini:

| Stub | Porsi topik ini |
| --- | --- |
| S-HTTP-16 | Rute `DELETE` v1 dan v2 (sisa POST/PUT/PATCH milik topik API) |
| S-HTTP-17 | `submit`/`cancel`/`discard` lewat `execute_doc_method` v1/v2 (sisa `rename`/`add_comment`, `run_doc_method` milik topik API) |
| S-DOC-04 | Transisi submit/cancel/update_after_submit, Version amend |
| S-DOC-03 | Naming `amended_from` (sisa mode autoname milik topik naming) |
| S-DOC-11 | `savedocs` Cancel/Submit/Update (bersama lifecycle) |
| S-DOC-01 | Porsi: `Use::Delete` untuk DocType plain, insert internal Comment "Deleted" dan Deleted Document |
| S-HTTP-15 | Prasyarat: pesan link dan submitted memuat `<a href ...>` |

### 4.2 Boleh ditunda

| Butir | Milestone | Alasan | Stub baru |
| --- | --- | --- | --- |
| `remove_all` saat ada `tabFile` terlampir, `copy_attachments_from_amended_from` | M4 (controller File, FR-API-7) | Hapus File butuh `File.on_trash` (disk, folder). Di M3 Karat belum bisa membuat lampiran (S-HTTP-20), jadi hanya baris snapshot yang bisa memicunya | Ya: D-4 bila SELECT `tabFile` berisi baris |
| `frappe.desk.form.linked_with.get_linked_docs_to_delete`, `get_submitted_linked_docs`, `delete_all_linked_docs`, `cancel_all_linked_docs` | M4 (FR-DESK) | Pra-cek dialog Desk; API dan difftest `write/` tidak memakainya. Fungsi `get_linked_docs(limit)` disiapkan di M3 | Tidak (sudah tercakup S-HTTP-02 D-4) |
| `delete_items` > 10 item (enqueue `delete_bulk`) | M5 (karat-jobs) | Butuh worker. Alternatif: jalankan setelah commit seperti `delete_dynamic_links` | Ya bila tidak dijalankan setelah commit |
| Realtime `doc_update`/`list_update`, `msgprint(realtime=True)`, `progress` bulk | M4 (S-DOC-09) | FR-RT | Tidak (S-DOC-09) |
| Hapus DocType (`doctype == "DocType"`), DocType virtual, `for_reload` | M6 | Butuh DDL/controller | Ya (porsi S-DOC-01) |
| `queue_in_background` cancel/submit | M5 | lifecycle.md 4.2 | lifecycle |
| Restore Deleted Document (`deleted_document.restore`) | M6 | Controller Deleted Document | Tidak (S-HTTP-02) |
| Cache Redis `dynamic_link_map::*` | Tidak diperlukan | Karat menghitung distinct per request. Beda hanya terlihat bila cache oracle basi (tulis lewat SQL mentah atau `ignore_links`). Catat DEV bila skenario menunjukkannya | Tidak |

### 4.3 Yang tidak boleh ikut ditunda

Tiga hal ini harus ikut M3 karena tanpanya hasil DB berbeda:

- `delete_dynamic_links`: suite `write/` membandingkan `tabVersion`/`tabComment` setelah hapus.
- Feed Comment "Deleted".
- Deleted Document.

### 4.4 Fixture v3 (perlu keputusan user)

Bagian berikut tidak terjangkau lewat HTTP dengan fixture v2:

- **UAS yang diizinkan**: field `allow_on_submit` dan child table di DocType submittable.
- **Cancel yang ditahan link** (`check_no_back_links_exist`) dan `get_submitted_linked_docs`: DocType submittable
  kedua yang punya Link (dan child Link) ke KT Submittable.
- **Pesan "You can disable"** lewat HTTP: DocType plain ber-field `disabled` yang dirujuk Link.

Usulannya `KT Submittable` + `remarks` (Small Text, `allow_on_submit`) + tabel `KT Submittable Item`
(`allow_on_submit` di salah satu field), `KT Ref Doc` (submittable, Link `ref_sub` → KT Submittable, child Link
→ KT Submittable), dan `disabled` di KT Simple atau DocType baru. Mengubah fixture berarti rebuild image oracle +
snapshot baru, jadi perlu persetujuan user. Tanpa itu, cabang tersebut hanya diuji unit test dan uji integrasi DB
Karat.

## 5. Jebakan dan kasus tepi

1. **Delete vs Cancel berbeda filter docstatus.** Link statis Delete tidak memfilter docstatus, Link dinamis Delete
   `<>2`, Cancel `=1`. Komentar upstream ("linked to a non-cancelled doc when deleting") tidak cocok dengan kode
   statis, jadi tiru kodenya.
2. **Urutan pesan bergantung urutan DB.** `get_link_fields` tanpa ORDER BY dan hanya `links[0]` yang dilaporkan.
   Karat harus menjalankan SQL yang sama (bukan iterasi meta) supaya MariaDB memilih rencana yang sama. Snapshot sama
   memberi urutan sama di kedua DB. Peta dinamis berurutan `read_only, in_create`, lalu urutan DB untuk nilai seri.
3. **Spasi di akhir pesan link** (dan dua spasi untuk Single). Pesan "disable" menambah entri kedua di `message_log`.
4. **`on_trash`/`on_change` jalan sebelum cek link.** Efek hook ikut rollback. Controller Rust tidak boleh punya efek di
   luar transaksi.
5. **Izin dicek sebelum submitted dan link.** Administrator melewati izin sepenuhnya, termasuk untuk DocType yang
   tidak punya DocPerm delete.
6. **`DoesNotExistError` tanpa pesan**: tanpa `_server_messages` dan tanpa `exception` (404). Error ini tetap
   membawa `doctype` agar `handle_does_not_exist_error` bisa mengubahnya menjadi 403.
7. **v1 DELETE child**: perlakukan baris sebagai dokumen. Hasilnya Deleted Document + Comment "Deleted" untuk baris,
   `idx` tidak dinomori ulang, dan induk tidak disentuh, termasuk induk submitted. v2/`frappe.client.delete` memakai
   induk. Izin child dicek lewat `parenttype` [O-HTTP].
8. **Child dari `frappe.client.delete` dengan baris di parentfield lain** (nama tidak ditemukan di
   `parent.get(parentfield)`) menghasilkan sukses tanpa efek.
9. **Single bisa dihapus Administrator** (`DELETE FROM tabSingles`). Jangan masukkan ke skenario self-check.
10. **Revert seri**:
    - `format:` memakai kunci autoname mentah, jadi tidak pernah revert, tetapi tetap `SELECT ... FOR UPDATE` dengan
      kunci salah.
    - Amendment memberi `cint("00008-1")=0`, jadi tidak revert.
    - `.YYYY.` memotong nama berdasarkan panjang hasil parse, bukan tanggal hari ini.
    - Revert hanya terjadi bila cek link lolos.
11. **Amend tanpa penjaga duplikat**: dua amendment dari asal yang sama menghasilkan 409. Amend dari draft baru
    gagal setelah INSERT dan `after_insert`, jadi efek hook `after_insert` ikut rollback. `validate_name` tidak
    dijalankan untuk nama amendment.
12. **`DuplicateEntryError`**: msgprint "Duplicate Name" **tanpa** `raise_exception`/`__frappe_exc_id`, dan
    `exception` berupa repr tuple tiga elemen dengan `IntegrityError(1062, ...)` MariaDB. Pesan MariaDB
    `Duplicate entry 'X' for key 'PRIMARY'` harus disusun ulang persis (Karat memakai sqlx; teksnya dari server).
13. **`frappe.client.submit` dokumen submitted** menjadi UAS 200, bukan error.
14. **Job setelah commit bisa terlihat setengah jalan di oracle.** Harness perlu `settle` (ulangi `db_check` sampai
    stabil). Karat menjalankannya setelah commit sebelum respons dikirim, supaya deterministik.
15. **`delete_bulk` commit di tengah handler.** After-commit callback upstream terpasang di `frappe.db.after_commit`
    dan dieksekusi pada **setiap** commit. Rollback per item membuang callback item itu. Antrean Karat harus
    di-flush/dibuang pada `commit_and_chain`/`rollback_and_chain` di dalam handler, bukan hanya di akhir request.
    `clear_messages` sebelum rekursi membuat hanya pesan percobaan terakhir yang tersisa.
16. **Pesan `realtime=True` tidak masuk respons.** Body sukses bulk adalah `{"message":[]}` tanpa `_server_messages`
    [S].
17. **User Permission adalah link dinamis.** Dokumen yang dipakai sebagai nilai User Permission tidak bisa dihapus.
    Skenario tidak boleh membuat User Permission di oracle hidup, karena mengubah akses user uji global selama
    agen lain berjalan.
18. **`_assign` tidak dibersihkan dari mana pun.** Dokumennya sudah terhapus. ToDo dihapus SQL mentah tanpa
    `update_in_reference`.
19. **Tipe nilai di `Deleted Document.data`** mengikuti hasil load DB (float untuk Rating/Currency, `idx` teks untuk
    Single, `kind: ""`). Serializer Karat untuk delete harus memakai dokumen yang dimuat dari DB, bukan nilai klien.
20. **Normalisasi difftest untuk `data`**: string JSON berindentasi memuat timestamp, nama hash, dan nama seri.
    Pastikan tokenizer menggantinya di dalam teks, dan nama seri ditangkap dengan `capture` ber-`secret`.
21. **URL di pesan memakai host request.** Harness menyamarkan `<HOST>`. Karat harus memakai `Host`,
    `X-Forwarded-Proto`, `host_name`, dan port dari config site persis seperti `get_url`.
22. **Lampiran**: menghapus dokumen berlampiran menghapus file fisik dan menambah Deleted Document untuk File.
    Karat M3 menjawab D-4 sebelum efek apa pun (cek `tabFile` sebelum `on_trash`), karena upstream memanggil
    `remove_all` setelah DELETE baris.
23. **Oracle dipakai bersama.** Selama riset, agen lain menaikkan `KTS-` (7 ke 11) dan `''` (12 ke 15). Skenario
    tidak boleh mengandalkan nomor absolut atau revert seri pada self-check, kecuali berjalan dengan pemulihan.

## 6. Usulan desain Rust

Desain ini dibangun di atas usulan lifecycle.md bagian 6 (dispatcher `run_method`, `Ctx.after_commit`, `DocState`
dengan flags).

### 6.1 `karat-core/src/urls.rs` (baru)

```rust
/// utils/data.py:get_url — conf host_name/hostname, request Host + X-Forwarded-Proto, http://<site>, port http_port.
pub fn get_url(ctx: &Ctx, uri: Option<&str>) -> String;
pub fn slug(doctype: &str) -> String;                                    // desk/utils.py:slug
pub fn get_url_to_form(ctx: &Ctx, doctype: &str, name: Option<&str>) -> String; // quote(name, safe="")
pub fn get_link_to_form(ctx: &Ctx, doctype: &str, name: Option<&str>, label: Option<&str>) -> String;
```

### 6.2 `karat-doc/src/links.rs` (baru, FR-DOC-11)

```rust
#[derive(Clone, Copy, PartialEq, Eq)] pub enum LinkMethod { Delete, Cancel }
pub struct LinkField { pub parent: String, pub fieldname: String, pub issingle: bool }
pub struct DynField { pub parent: String, pub fieldname: String, pub options: String }
pub struct LinkedDoc { pub reference_doctype: String, pub reference_docname: String, pub at_position: String }
pub struct Overflow; // LinkedDocumentsOverflow

pub async fn get_link_fields(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Arc<Vec<LinkField>>>;   // cache ctx.ext per request
pub async fn get_dynamic_link_map(ctx: &mut Ctx) -> FrappeResult<Arc<DynMap>>;                     // per request, tanpa Redis
pub async fn get_linked_docs(ctx, doctype, name, method, ignore_linked: &[String], limit: Option<usize>)
    -> FrappeResult<Result<Vec<LinkedDoc>, Overflow>>;
pub async fn get_dynamic_linked_docs(ctx, doctype, name, method, ignore_linked: &[String], limit: Option<usize>)
    -> FrappeResult<Result<Vec<LinkedDoc>, Overflow>>;
pub async fn check_if_doc_is_linked(ctx, st: &DocState, method: LinkMethod) -> FrappeResult<()>;
pub async fn check_if_doc_is_dynamically_linked(ctx, st: &DocState, method: LinkMethod) -> FrappeResult<()>;
pub fn link_exists_message(ctx: &Ctx, dt: &str, name: &str, ref_dt: &str, ref_name: &str, row: &str) -> String; // murni
pub fn keep_linked_row(method, link_dt, doc_dt, doc_name, item_parent: Option<&str>, docstatus: i64) -> bool;   // murni
```

- SQL ditulis sama dengan upstream (bagian 2.3/2.4) lewat `karat_db::sql`. Nilai distinct dinamis memakai `select
  distinct \`<options>\` from \`tab<parent>\``, dan `TableMissingError` ditelan.
- `ignore_links_on_delete` dibaca dari `karat_sdk::hooks::site_hooks` (sudah memuat `hooks.py` frappe untuk
  `doc_events`).
- `get_meta` gagal untuk `parent`: lanjut dan buang pesan terakhir (`clear_last_message`).

### 6.3 `karat-doc/src/delete.rs` (baru)

```rust
pub struct DeleteOpts { pub force: bool, pub ignore_doctypes: Vec<String>, pub ignore_permissions: bool,
    pub ignore_on_trash: bool, pub ignore_missing: bool, pub delete_permanently: bool }
pub enum Deleted { Missing, Done }

/// delete_doc.py:delete_doc untuk satu nama (DocType biasa dan Single; DocType/virtual: D-4).
pub async fn delete_doc(ctx: &mut Ctx, doctype: &str, name: &Value, opts: &DeleteOpts) -> FrappeResult<Deleted>;
/// client.py:delete_doc (child: parent.remove + lifecycle::save).
pub async fn client_delete_doc(ctx: &mut Ctx, doctype: &str, name: &Value) -> FrappeResult<()>;
async fn check_permission_and_not_submitted(ctx, st) -> FrappeResult<()>;
async fn delete_from_table(ctx, st, ignore_doctypes) -> FrappeResult<()>;
async fn add_to_deleted_document(ctx, st) -> FrappeResult<()>;   // as_dict(DB) -> karat_core::json::as_json -> db_insert hash
async fn insert_feed(ctx, st) -> FrappeResult<()>;               // Comment "Deleted" (Use::InternalInsert, validate sempit)
/// Job after-commit (transaksi baru); tabel bagian 2.10.
pub async fn delete_dynamic_links(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<()>;
/// reportview.py:delete_bulk: commit/rollback per item lewat ctx.db.{commit,rollback}_and_chain + flush antrean.
pub async fn delete_bulk(ctx: &mut Ctx, doctype: &str, items: Vec<String>) -> FrappeResult<Vec<String>>;
```

- Lock: `SELECT name FROM ... ORDER BY creation DESC LIMIT 1 FOR UPDATE NOWAIT`. Error 1205/1213 (deadlock) dari sqlx
  dipetakan ke `QueryTimeoutError`/`QueryDeadlockError` dengan `ctx.throw` pesan upstream (500).
- Pagar: `guard::check_delete(ctx, meta)` dengan `Use::Delete` di `controller::is_plain`, `doc_events[dt]` (D-4),
  `GUARD_SQL` (Notification/Webhook/Server Script/Workflow/Flow Trigger untuk `on_trash`/`on_cancel`),
  `meta.enable_upload_first_workflow` (D-4), dan **baris `tabFile` terlampir** (STUB baru, M4). Pagar Attach milik
  `check_save` tidak berlaku untuk delete (tidak ada `attach_files_to_document`).
- `DocState` mendapat `in_delete`, `force_delete`, dan `ignore_linked_doctypes: Vec<String>`.

### 6.4 `karat-doc/src/naming.rs` (bersama topik naming)

```rust
/// naming.py:revert_series_if_last bagian murni: (prefix kunci tabSeries, count) atau None bila tanpa '#'.
pub fn series_revert_target(key: &str, name: &str, parse_len: impl Fn(&str) -> usize) -> Option<(String, i64)>;
pub async fn revert_series_if_last(ctx: &mut Ctx, key: &str, name: &str, doc: &Document) -> FrappeResult<()>;
pub async fn update_naming_series(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()>;
pub async fn set_amended_name(ctx: &mut Ctx, doc: &mut Document, meta: &DocMeta) -> FrappeResult<bool>; // false = "Default Naming"
```

### 6.5 Lifecycle dan endpoint

- `lifecycle.rs` (lifecycle.md 6.2):
  - `cancel` memanggil `links::check_if_doc_is_linked(.., Cancel)` + dinamis setelah `on_cancel`, kecuali
    `ignore_links`;
  - insert amendment memanggil `validate_amended_from` setelah `after_insert` (pesan memakai `get_link_to_form`,
    judul "Amendment Not Allowed").
- `karat-desk/src/client.rs`:
  - `frappe.client.delete` (`methods DELETE, POST`, `doctype: str`, `name: str|int`), mengembalikan `Ok(None)` (`{}`);
  - `submit`/`cancel` (porsi lifecycle/API).
- `karat-desk/src/rest/{v1,v2}.rs`:
  - handler `V1Delete` (`delete_doc` + `ignore_missing=false`) dan `V2Delete` (`client_delete_doc`), status 202 dan
    `data: "ok"`;
  - hapus cabang `unported_endpoint` untuk keduanya.
- `rest/v1.rs:execute_doc_method` dan `v2.rs:doc_method`:
  - `submit`/`cancel`/`discard` dijalankan dengan `check_permission` sesuai method HTTP;
  - `data` = `as_dict(no_nulls)`, v2 + `docs`.
- `karat-desk/src/reportview.rs`: `frappe.desk.reportview.delete_items` (`methods POST, DELETE`). Untuk >10 item:
  `delete_bulk` setelah commit (bila dipilih) atau D-4.

### 6.6 Skenario difftest `write/` yang diusulkan

Konvensi:

- Judul `e2e-difftest-del-*`. Nama seri dan hash ditangkap (`capture` ber-`secret` untuk nama seri `KTS-`/`KTP-`).
- Nama Prompt KT Types disusun dari hash KT Simple yang ditangkap, supaya unik per sisi saat self-check.
- `db_check` dengan `settle` untuk langkah setelah hapus.
- Semua tanpa User Permission baru dan tanpa hapus Single.

| File | Isi singkat | `db_check` |
| --- | --- | --- |
| `write/delete_rest_basic.yaml` (Administrator, M3) | v1 POST KT Simple, v1 DELETE (202), v1 DELETE lagi (404), v2 DELETE tidak ada (404), `frappe.client.delete` tidak ada (404), DocType tidak ada (404 + pesan), insert lalu `frappe.client.delete` (200 `{}`), insert lalu v2 DELETE (202) | `tabKT Simple` (`name in`), `tabDeleted Document` (`deleted_name in`, semua kolom termasuk `data`), `tabComment` (`comment_type='Deleted' AND subject IN`) |
| `write/delete_link_static.yaml` | KT Simple S; KT Parent `simple=S`; hapus S lewat client/v1/v2 (417 ×3, `raw` dibandingkan); hapus KT Parent; hapus S (200); KT Simple S2 + KT Types (Prompt `e2e-del-${s2}`) `ref_simple`; hapus S2 (417 KT Types); KT Types dengan `tags` child → hapus (417 "linked with KT Types"); bersihkan | `tabKT Simple`, `tabKT Parent`, `tabKT Types`, `tabKT Types Tag` (`parent=`), `tabDeleted Document`, `tabComment` Deleted |
| `write/delete_link_dynamic.yaml` | KT Types `ref_doctype=KT Simple, ref_name=S` (417 dinamis); KT Parent + KT Types sekaligus (yang dilaporkan KT Parent, urutan statis lebih dulu); KT Submittable cancelled dirujuk KT Types draft (delete 417) | sama |
| `write/delete_child_rows.yaml` | KT Parent tiga baris: v2 DELETE child (Version `removed`, renumber), `frappe.client.delete` child, v1 DELETE child (bug: Deleted Document child, `idx` bolong, `modified` induk tetap), v2 DELETE child tidak ada (404), v1 DELETE induk (child habis, `data.items`, `tabSeries ''` tidak revert) | `tabKT Parent` (`name=`), `tabKT Child` (`parent=`), `tabVersion` (`docname=`, settle), `tabDeleted Document`, `tabComment` Deleted |
| `write/submit_cancel_amend_delete.yaml` | Urutan D7 lengkap: cancel draft (client + desk), amend dari draft dan dari nama tidak ada, submit, DELETE submitted v1/v2, submit ulang (UAS 200), `set_value` title (417) dan amount sama (200), desk cancel, cancel/submit lagi (417), amend `-1`, amend duplikat (409), submit/cancel `-1`, amend `-2`, delete berurutan (417, 417, 200, 200, 200) | `tabKT Submittable` (`name like '${x}%'`), `tabVersion` (settle), `tabDeleted Document`, `tabComment` Deleted, `tabSeries` (`name='KTS-'`, hanya run berpemulihan) |
| `write/delete_permission.yaml` (header token per langkah) | Administrator insert; `user_perm` delete (403 User Permission), `user_limited` delete KT Types (403), `user_limited` delete KT Owned milik admin (403), `user_website` delete (403) dan tidak ada (403), `user_limited` tidak ada (404), `user_perm` delete dokumen ter-link (403 sebelum link), `user_limited` delete ter-link (417), `user_limited` v2 DELETE (202, owner user_limited), `user_website` v2 DELETE child (403 parent DocType), `user_limited` v1 DELETE child (202) | `tabDeleted Document` (owner), `tabComment` (comment_email), `tabKT Simple` |
| `write/delete_items_bulk.yaml` (sesi Desk, CSRF) | Tiga KT Simple + KT Parent merujuk satu; `delete_items` (message `[ter-link]`, `_server_messages` link); `delete_items` dua item tanpa link (`[]`); `delete_items` nama tidak ada (dilewati) | `tabKT Simple`, `tabDeleted Document` |
| `write/run_method_submit_cancel.yaml` | v1 `run_method=submit` (`data` no_nulls), v2 `/method/cancel` (`docs` + `data`), v1 `run_method=cancel` lagi (417), v2 `/method/discard` draft lain, `frappe.client.delete` | `tabKT Submittable`, `tabVersion` (settle) |
| `write/delete_side_effects.yaml` (**M4**) | Tag (`add_tag`), `add_comment`, ToDo (`frappe.client.insert`), lampiran (`upload_file`) lalu hapus: Tag Link sinkron, Comment/ToDo/Version setelah settle, File + Deleted Document File | `tabTag Link`, `tabComment`, `tabToDo`, `tabFile`, `__Auth`, `tabDeleted Document` |

Prasyarat harness (difftest):

- Opsi `db_check` `settle` (lifecycle.md 6.6).
- Pastikan tokenizer timestamp dan hash juga bekerja di dalam string JSON berindentasi (`data`).
- Bila ada skenario Single/User Permission yang hanya untuk run berpemulihan, tambahkan penanda `restore_only` (opsi
  baru) supaya self-check melewatinya.

### 6.7 Unit test (tanpa DB)

- `links::keep_linked_row`: matriks method × docstatus (0/1/2) × child/bukan × rujukan diri sendiri × `amended_from`
  saat Cancel × DocType diabaikan.
- Filter dinamis: Delete `<>2`, Cancel `=1`, Submission Queue `status='Queued'` hanya Delete, `at_position` child.
- `link_exists_message`: biasa (spasi akhir), Single (dua spasi), child dinamis (`at Row: 3`), nama dengan spasi,
  `/`, `%`, dan non-ASCII di URL (`quote(safe="")`), host dengan port dan `X-Forwarded-Proto: https`.
- `series_revert_target`:

  | Kunci | Nama | Hasil |
  | --- | --- | --- |
  | `KTS-.#####` | `KTS-00012` | (`KTS-`, 12) |
  | `KTS-.#####` | `KTS-00008-1` | count 0 |
  | `KT-SER-.YYYY.-` | `KT-SER-2026-00004` | (`KT-SER-2026-`, 4) |
  | `KT-.####` | `KT-0003` | (`KT-`, 3) |
  | `format:KTP-{#####}` | `KTP-00013` | (`format:KTP-{#####}`, 0) |
  | `SINV-.####.-2021` | | |
  | `####.-2021` | | |
  | kunci tanpa `#` dan tanpa titik | | |

- `_set_amended_name`: asal tanpa amendment, `X-3` ke `X-4`, nama ber-`-` banyak (`A-B-1`), "Default Naming".
- `as_json` Deleted Document: child, null, float `0.0`/`1234.5`, Date/Datetime/Time (timedelta), Single `idx` teks,
  non-ASCII (`\u` escape), urutan key `_user_tags` sebelum huruf kecil.
- `delete_bulk`: deleter palsu dengan pola gagal (semua sukses, sebagian, semua gagal, rekursi dua tingkat), urutan
  `sorted(reverse=True)`, dan `clear_messages` sebelum rekursi.
- `get_url`: `host_name` conf, tanpa request, `http_port` vs `restart_supervisor_on_update`.

Uji integrasi DB (`KARAT_TEST_SITES`, transaksi di-rollback):

- Lock NOWAIT dengan dua koneksi (`QueryTimeoutError`).
- Hapus Single.
- `delete_dynamic_links` pada baris ToDo/Comment/Version/DocShare/Communication/Activity Log yang di-seed dengan SQL.
- User Permission sebagai link dinamis.
- Link palsu ke DocType ber-`enabled` (dua pesan).
- Cancel ditahan link submitted (injeksi daftar link field lewat parameter fungsi, seperti eksperimen konsol).
- Revert `naming_series:`.
- Urutan `get_link_fields` dibandingkan dengan rekaman oracle (`c1_links.py`, disalin ke `tests/data/` sebagai
  fixture JSON).

## 7. Perkiraan ukuran dan urutan kerja

H = hari kerja ±5,7 jam (konvensi laporan M2, sama dengan lifecycle.md). Angka ini porsi topik hapus/link/amend dan
tidak menghitung ulang paket lifecycle (dispatcher, `Ctx.after_commit`, transisi dasar, Version).

| # | Paket | Bergantung | Ukuran |
| --- | --- | --- | --- |
| 1 | `urls.rs` (`get_url`, `get_url_to_form`, `get_link_to_form`) + unit test | | 0,05 H |
| 2 | `links.rs`: link fields, peta dinamis, filter, pesan, `limit`/overflow + unit test + fixture urutan oracle | 1 | 0,25 H |
| 3 | `series_revert_target`/`revert_series_if_last`/`update_naming_series` + `set_amended_name` (bersama topik naming) | | 0,1 H |
| 4 | `delete.rs`: urutan lengkap, lock NOWAIT, Single, Deleted Document, feed Comment, `delete_dynamic_links` after-commit, pagar `check_delete` (+ stub File) | 2, 3, lifecycle paket 1-2, ammonia | 0,3 H |
| 5 | Endpoint: `frappe.client.delete` (+ child), v1/v2 DELETE, `delete_items` (flush antrean saat commit di tengah handler) | 4 | 0,15 H |
| 6 | Cancel `check_no_back_links_exist`, `validate_amended_from`, `run_method` submit/cancel/discard v1/v2 | 2, lifecycle paket 4 | 0,1 H |
| 7 | Skenario `write/` (8 file M3) + `settle`/`restore_only` di harness + uji integrasi DB | semua | 0,3 H |
| 8 | `docs/stubs.md` (hapus porsi S-HTTP-16/17, S-DOC-03/04/11; baris baru File/`delete_items` >10), `docs/upstream-map.md`, DEV bila perlu | 7 | 0,05 H |
| | **Total** | | **±1,3 H** |

Urutan yang disarankan: 1, 2, 3, lalu (setelah lifecycle paket 1-2 dan ammonia) 4, 5, 6, 7, 8. Untuk tiap paket,
skenario ditulis lebih dulu dan dipastikan gagal terhadap Karat (D-4 hari ini) serta lulus self-check oracle.

Yang bisa menaikkan angka:

- Fixture v3 disetujui (skenario cancel ter-link + UAS diizinkan, +0,1 H, ditambah rebuild oracle).
- Urutan `get_link_fields` di DB Karat ternyata berbeda dari oracle (perlu investigasi rencana query).
- Normalizer difftest perlu perluasan untuk `data` Deleted Document.

## Lampiran: artefak riset dan sisa di oracle

Semua artefak ada di `/tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/m3-delete/`:

- Pustaka: `lib.py` (sesi, token, `q.sh`).
- Skrip HTTP dan lognya:
  - `e1_links.py`/`e1.out`: link statis, child, dinamis;
  - `e2_sidefx.py`/`e2.out`: tag, komentar, ToDo, lampiran, password;
  - `e3_child_nf.py`/`e3.out`: child dan tidak ada;
  - `e4_perm.py`/`e4.out`: izin;
  - `e5_sub.py`/`e5.out`: submit, cancel, amend;
  - `e6_bulk_run.py`/`e6.out`: `delete_items` dan `run_method`;
  - `e7_cleanup.py`/`e7.out`: pembersihan, child Table MultiSelect, Version induk;
  - `e8_child_perm.py`/`e8.out`: izin child;
  - `e9_lock.py`/`e9.out`: lock NOWAIT.
- Skrip konsol (semua di-rollback):
  - `c1_links.py`: urutan link fields dan peta dinamis;
  - `c2_cancel_links.py`, `c3.py`: cancel ter-link, `ignore_linked_doctypes`, `ignore_links`, User Permission,
    `force`;
  - `c4_trace.py`/`c4.out`: trace SQL link check, cancel, revert `KTS-`;
  - `c5.py`/`c5.out`: Single dan "You can disable";
  - `c6.py`/`c6.out`: revert `naming_series:`.
- Salinan skrip konsol ada di `/tmp` container backend oracle (`c1_links.py`, `c2.py` ... `c6.py`, `trace_lib.py`).

Semua dokumen `research-del-*` (KT Simple, KT Types, KT Parent, KT Submittable, KT Owned, Tag
`research-del-tag`, ToDo, File) sudah dihapus. Sisa yang wajar sebagai efek samping hapus:

- baris `tabDeleted Document` dan `tabComment` "Deleted" untuk dokumen-dokumen itu (09:22-09:30);
- `tabSeries ''` naik karena tiga KT Parent riset (`format:` tidak pernah revert).

`tabSeries KTS-` kembali ke nilai awal setelah hapus riset. Kenaikan setelahnya berasal dari agen lain. Seri `KT-`
dan `KT-SER-2026-` tidak berubah (uji revert hanya di konsol yang di-rollback).
