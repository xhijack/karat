# Riset M5: timeline dan kolaborasi (FR-DESK-7, Comment, ToDo, Tag, DocShare, Like, follow, acceptance 4)

Status: riset selesai, siap dipakai rencana M5 (13 Des 2026). Topik: FR-DESK-7 (`SPEC.md:355`), controller Comment,
ToDo, Tag, DocShare (`SPEC.md:411`), acceptance M5 butir 4 (`SPEC.md:561`). Upstream `v16.63.1` (`042b5897`), oracle
image `a5e0c81e96d6` dengan fixture v4.

Penanda bukti di seluruh dokumen:

- **[O]** diverifikasi ke oracle hidup (HTTP, socket.io lewat harness difftest, Playwright, MariaDB, atau bench console
  di transaksi yang di-rollback). Tanggal probe: 13 Des 2026 (percobaan pertama sore, lanjutan malam).
- **[S]** hanya dari membaca source upstream.
- **[K]** diverifikasi di Karat pribadi (`karat_m5r1`, binary `target/debug/karat` dari HEAD M4).
- **[GV]** perlu verifikasi di jendela gerbang (jalur yang dilarang di oracle hidup: mengubah User, scheduler, dsb.).

Ringkasan temuan yang menentukan desain:

1. Desk tidak menambahkan comment ke timeline dari respons `add_comment`. Comment baru, log assignment, dan like muncul
   di timeline form milik penulisnya sendiri **hanya lewat event realtime `docinfo_update`** (`form.js` 2447-2478,
   `footer.js` 55-78). Acceptance 4 lewat Desk karena itu bergantung pada `Comment.notify_change` + room dokumen
   socket.io (sudah nyata sejak M4 S12). [O][S]
2. Tag **tidak pernah** muncul di timeline upstream: `add_tag` tidak membuat Comment maupun Version; tag tampil di
   sidebar form (bagian "Tags") dan `docinfo.tags`. Teks timeline oracle untuk dokumen ber-tag tidak memuat tag. Bunyi
   acceptance 4 perlu errata (usulan di bagian 5.6). [O]
3. Isi Comment tipe `Comment` di docinfo melewati `frappe.utils.markdown` (`utils/__init__.py:808`), bukan
   `utils/data.py:markdown`: teks ber-tag HTML (keluaran Quill Desk) dikembalikan apa adanya lalu `sanitize_html`
   (sudah di-port); hanya teks tanpa tag yang lewat `markdown2` 2.5.5 dengan extras. Port markdown2 cukup subset plus
   D-4 untuk sintaks di luar subset. [O]
4. Notification Log (assignment, mention, share) dibuat lewat `frappe.enqueue(make_notification_logs,
   enqueue_after_commit=True)` di antrean `default`, bukan di transaksi request. Tergantung keputusan FR-JOB (DEV-29
   tetap sinkron sesudah commit, atau worker nyata). [O][S]
5. Dua bug upstream yang terlihat dan menyentuh keamanan: `get_tagged_docs` dan `get_documents_for_tag` membocorkan nama
   (dan judul) dokumen yang tidak boleh dibaca user (User Permission, `if_owner`). Diverifikasi dengan `user_perm`
   (403 di `getdoc`, tetapi nama dan judul `kt4-simple-tag-1/2` keluar). Usul DEV fail-safe (preseden DEV-25/42/45/46)
   dan masuk daftar GHSA. [O]
6. Bug upstream tanpa sisi keamanan yang harus ditiru: unshare `everyone` menulis "un-shared this document with
   Administrator" (`get_fullname(None)` = user sesi); komentar Shared/Unshared memakai `owner` DocShare, bukan user
   sesi; `toggle_like` dengan `add` selain `"Yes"` selalu unlike; unlike/hapus Comment menulis `_liked_by`/`_comments`
   `"[]"` walau sebelumnya NULL; `format(..., alert=True)` di pesan assign sehingga pesan bukan toast. [O]
7. Semua method tulis timeline di Karat kini 501 D-4 (S-HTTP-02, belum terdaftar); controller ToDo, Tag, DocShare
   `Unported` ("simpan X (controller Python)"); Comment `Internal` sempit. Jalur baca docinfo sudah sama dengan oracle
   untuk dokumen tanpa Comment tipe `Comment`. [K]

## 1. Sumber upstream

Semua path relatif ke `reference/frappe` (tag `v16.63.1`).

| Path | Fungsi (baris) |
| --- | --- |
| `frappe/desk/form/utils.py` | `add_comment` (27-50), `update_comment` (53-68), `update_comment_publicity` (71-78), `get_next` (81-146), `_sort_field_fallback` (149-163), `remove_attach` (20-24, sudah M4) |
| `frappe/desk/form/assign_to.py` | `get` (27-41, tidak whitelisted), `add` (44-60), `is_endpoint_call` (63-69), `_add` (72-161), `add_multiple` (164-173), `close_all_assignments` (176-195), `remove` (198-204), `remove_multiple` (207-218), `close` (221-226), `set_status` (229-258), `clear` (261-283), `notify_assignment` (286-325), `format_message_for_assign_to` (328-329) |
| `frappe/desk/doctype/todo/todo.py` | `ToDo.validate` (40-66), `on_update` (68-72), `on_trash` (74-76), `add_assign_comment` (78-82), `delete_communication_links` (84-86), `update_in_reference` (88-135), `get_permission_query_conditions` (149-161), `has_permission` (164-172), `new_todo` (175-177) |
| `frappe/desk/doctype/tag/tag.py` | `check_user_tags` (25-32), `add_tag` (35-40), `add_tags` (43-50), `remove_tag` (53-56), `get_tagged_docs` (59-63), `get_tags` (66-71), `DocTags` (74-133), `delete_tags_for_document` (136-144), `update_tags` (147-175), `get_documents_for_tag` (178-198), `get_tags_list_for_awesomebar` (201-203) |
| `frappe/desk/doctype/tag_link/tag_link.py` | `TagLink.clear_cache` (25-28), `get_permission_query_conditions` (35-45), `has_tags` (48-54) |
| `frappe/desk/like.py` | `toggle_like` (15-27), `_toggle_like` (30-67), `remove_like` (70-89), `add_comment` (92-94) |
| `frappe/share.py` | `add` (21-47), `validate_user_access` (50-57), `add_docshare` (60-101), `remove` (104-108, tidak whitelisted), `set_permission` (111-123), `set_docshare_permission` (126-160), `get_users` (163-167), `_get_users` (170-180), `get_shared` (183-214), `get_share_name` (231-241), `check_share_permission` (244-278), `notify_assignment` (281-302) |
| `frappe/core/doctype/docshare/docshare.py` | `validate` (34-39), `cascade_permissions_downwards` (41-45), `get_doc` (47-50), `validate_user` (52-56), `check_share_permission` (58-62), `check_is_submittable` (64-70), `after_insert` (72-81), `on_trash` (83-93), `on_doctype_update` (96-98) |
| `frappe/core/doctype/comment/comment.py` | `Comment.after_insert` (59-67), `validate` (69-74), `on_update` (76-88), `on_trash` (90-92), `notify_change` (94-113), `remove_comment_from_cache` (115-121), `has_permission` (134-160, M4), `get_permission_query_conditions` (163-178, M4), `get_document_comments` (181-219, M4), `update_comment_in_doc` (222-239), `get_comments_from_parent` (242-263), `update_comments_in_parent` (266-299) |
| `frappe/desk/notifications.py` | `notify_mentions` (460-504), `extract_mentions` (507-524) |
| `frappe/desk/doctype/notification_log/notification_log.py` | `before_insert` (40-58), `after_insert` (60-69), `_resolve_app_for_doctype` (80-92), `get_skip_email_types`/`get_self_notify_types` (95-102), `get_permission_query_conditions`/`has_permission` (105-118, M2), `get_title`/`get_title_html` (121-130), `enqueue_create_notification` (133-163), `make_notification_logs` (166-178), `_notification_exists` (181-191), `_get_user_ids` (194-198), `send_notification_email` (201-230), `get_email_header` (233-244), `get_notification_logs` (254-277, M4), `mark_all_as_read`/`mark_as_read`/`_mark_as_read` (280-301), `trigger_indicator_hide` (304-306), `set_notifications_as_unseen` (309-313) |
| `frappe/desk/doctype/notification_settings/notification_settings.py` | `is_notifications_enabled` (41-45), `is_email_notifications_enabled` (48-52), `is_email_notifications_enabled_for_type` (70-...) |
| `frappe/desk/form/document_follow.py` | `update_follow` (12-20), `follow_document` (23-25), `_follow_document` (28-79), `unfollow_document`/`_unfollow_document` (82-100), `get_message`, `send_email_alert`, `send_document_follow_mails` (103-140, scheduler) |
| `frappe/email/doctype/document_follow/document_follow.py` | `get_permission_query_conditions`, `has_permission` (hook, belum di-port Karat) |
| `frappe/desk/form/load.py` | `getdoc` (23-58), `get_docinfo` (93-138), `add_comments` (141-175), `get_milestones` (178-188), `get_attachments` (191-205), `get_versions` (243-252), `get_communications` (255-261), `get_comments` (264-292), `_get_communications` (295-307), `get_communication_data` (310-397), `get_assignments` (400-410), `get_view_logs` (418-431), `get_tags` (434-447), `get_document_email` (450-458), `get_additional_timeline_content` (461-470), `update_user_info` (521-541) |
| `frappe/model/document.py` | `run_post_save_methods` (1766-1801: `clear_cache`, `notify_update`, `save_version`), `notify_update` (1816-1838), `save_version` (1911-1934), `add_comment` (2065-2087, whitelisted), `add_seen` (2089-2104), `add_viewed` (2106-2132), `get_liked_by` (2172-2177), `get_assigned_users` (2278-2290), `add_tag`/`remove_tag`/`get_tags` (2292-2308) |
| `frappe/model/delete_doc.py` | `delete_dynamic_links` (542-559: ToDo, DocShare, Version, Comment, Document Follow, Notification Log, Communication Link), `delete_tags_for_document` dipanggil di 235 |
| `frappe/model/naming.py` | `validate_name` (501-528: karakter `<>` ditolak, untuk nama Tag) |
| `frappe/core/doctype/version/version.py` | `onload` (78-99), `_generate_html_diff` (232-246, `difflib.HtmlDiff`), `_should_generate_html_diff` (249-253) |
| `frappe/core/doctype/file/utils.py` | `extract_images_from_html` (255-312; sudah di-port M4 `karat-doc/src/file/attach.rs`) |
| `frappe/utils/__init__.py` | `markdown(text, sanitize=True, linkify=True)` (808-819) |
| `frappe/utils/data.py` | `md_to_html` (2619-2636, markdown2 + extras), `is_html` (1624-1628), `sbool` (1218-1240) |
| `frappe/utils/html_utils.py` | `has_html_tags` (137-139), `sanitize_html` (156-201; parameter `linkify` tidak dipakai) |
| `frappe/database/utils.py` | `commit_after_response` (202-222; dipakai `add_seen`, `add_viewed`) |
| `frappe/utils/redis_wrapper.py` | `ClientCache` (483-...; `has_tags` memakai `client_cache` ber-TTL 10 menit, nilai None tidak di-cache) |
| JS Desk | `public/js/frappe/form/footer/footer.js` (55-78 kotak komentar), `form/footer/form_timeline.js` (render; `update_comment` 718, `frappe.client.delete` 750, `update_comment_publicity` 774, `get_communications` 140), `form/form.js` (2447-2478 handler `docinfo_update`; `get_next` 1684), `form/sidebar/form_sidebar.js` (`reload_docinfo` 263-279, tag editor 201-215), `form/sidebar/assign_to.js` (69, 88, 353, 361, 425), `form/sidebar/share.js` (73 `get_users`, 176 `add`, 206 `set_permission`), `ui/like.js` (15-40), `ui/tag_editor.js` (44, 57, 89, 115), `ui/toolbar/tag_utils.js` (37, 98), `form/toolbar.js` (`follow` 1048-1066), `list/bulk_operations.js` (498 `add_tags`) |

Metadata DocType yang relevan [O] (bench console `H6`, JSON DocType):

| DocType | `track_changes` | `track_seen` | `track_views` | Penamaan | Role permission |
| --- | --- | --- | --- | --- | --- |
| Comment | 1 | 0 | 0 | hash | System Manager, Website Manager (rwcdsr) |
| ToDo | 1 | 1 | 0 | hash, `title_field` description | All (rwcdsr), System Manager (rwcsr); hook `has_permission`/PQC |
| DocShare | 1 | 0 | 0 | hash, `read_only`, `in_create` | System Manager |
| Tag | 0 | 0 | 0 | Prompt (nama = tag) | System Manager, All (rwcsr) |
| Tag Link | 0 | 0 | 0 | hash, `read_only` | System Manager, All (rwcsr); PQC doctype-level |
| Notification Log | 0 | 1 | 0 | hash, `in_create` | All (r, s, report); hook `has_permission`/PQC |
| Document Follow | 0 | 0 | 0 | hash, `in_create`, `read_only` | System Manager, Desk User; hook `has_permission`/PQC |
| KT Simple (fixture) | 1 | 0 | 0 | hash, `title_field` title | KT User |

Manifest controller (`crates/karat-doc/data/core_controllers.v16.63.1.json`): Comment hook `after_insert`, `on_trash`,
`on_update`, `validate`; ToDo `on_trash`, `on_update`, `validate`; DocShare `after_insert`, `on_trash`, `validate`;
Notification Log `after_insert`, `before_insert`; Tag, Tag Link, Document Follow, View Log tanpa hook (Tag Link hanya
override `clear_cache`); Version `onload`.

Hook terkait [O] (`H1`-`H8`): `notification_self_notify_types` = `["Alert"]`, `notification_skip_email_types` =
`["Alert"]`, `get_doctype_ptype_map()` = `{"User": ["impersonate"]}`, `additional_timeline_content` = `[]` (frappe
dan karat_fixtures tanpa hook), `_resolve_app_for_doctype("KT Simple")` = `karat_fixtures`, Administrator
`document_follow_notify` = 0. Fixture v4 [O DB]: tidak ada Email Account (jadi tidak ada email notifikasi maupun
`document_email`), Notification Type `Mention`, `Energy Point`, `Assignment`, `Share`, `Alert`; semua user
`follow_*_documents` = 0 dan `document_follow_notify` = 0; `allowed_in_mentions` = 1 kecuali `user_disabled`; Tag seed
`kt4-tag-a`, `kt4-tag-b`; Tag Link 3; ToDo 2; Comment seed: Assigned 2, Attachment 17, Shared 11 (tidak ada tipe
`Comment`, `Like`); Notification Log 0; Document Follow 0.

## 2. Perilaku presisi

### 2.1 Urutan request Desk

Membuka form (`/desk/kt-simple/<name>`, Administrator) [O] (Playwright, percobaan pertama):

1. `GET frappe.core.doctype.session_default_settings.session_default_settings.get_session_default_values`
2. `GET frappe.desk.form.load.getdoctype?doctype=KT Simple&with_parent=1`
3. `GET frappe.desk.form.load.getdoc?doctype=KT Simple&name=<n>` (docinfo ikut di respons `getdoc`)
4. `GET frappe.desk.doctype.notification_log.notification_log.get_notification_logs?limit=20`
5. socket.io `doc_subscribe` dan `doctype_subscribe` (M4).

Aksi timeline/sidebar dan request-nya (semua `application/x-www-form-urlencoded`, header CSRF) [O]:

| Aksi Desk | Request | Isi form yang dikirim Desk |
| --- | --- | --- |
| Kotak komentar, tombol Comment | `POST frappe.desk.form.utils.add_comment` | `reference_doctype`, `reference_name`, `content=<div class="ql-editor read-mode"><p>…</p></div>`, `comment_email=<user>`, `comment_by=<fullname>` |
| Edit komentar | `POST frappe.desk.form.utils.update_comment` | `name`, `content` |
| Hapus komentar | `POST frappe.client.delete` (`doctype=Comment`, `name`) | sudah nyata M3; Comment `Internal` sehingga D-4 di Karat |
| Publish/unpublish komentar | `POST frappe.desk.form.utils.update_comment_publicity` | `name`, `publish` |
| Ikon hati | `POST frappe.desk.like.toggle_like` | `doctype`, `name`, `add=Yes`/`No` |
| Assign (`+` di "Assigned To") | `GET frappe.desk.search.search_link?doctype=User&filters={"user_type":"System User","enabled":1}&page_length=0&include_image=1` per ketikan, lalu `POST frappe.desk.form.assign_to.add` | `assign_to_me=0`, `assign_to=["u"]`, `description=<div class="ql-editor read-mode"><p><judul dokumen></p></div>` (dialog mengisi judul), `doctype`, `name`, `bulk_assign=false`, `re_assign=false`; `priority` tidak dikirim bila select kosong |
| Hapus assignment (x pada avatar) | `POST frappe.desk.form.assign_to.remove` | `doctype`, `name`, `assign_to` |
| Tandai selesai (ToDo milik sendiri) | `POST frappe.desk.form.assign_to.close` | `doctype`, `name`, `assign_to` |
| Tambah tag | `QUERY frappe.desk.doctype.tag.tag.get_tags` (`doctype`, `txt`) per ketikan, lalu `POST …tag.add_tag` | `tag`, `dt`, `dn` |
| Hapus tag | `POST …tag.remove_tag` | `tag`, `dt`, `dn` |
| Share (sidebar) | `GET frappe.share.get_users`, `POST frappe.share.add`, `POST frappe.share.set_permission`, lalu `reload_docinfo` (`QUERY frappe.desk.form.load.get_docinfo`) saat dialog ditutup bila ada perubahan | |
| Follow (menu …) | `POST frappe.desk.form.document_follow.update_follow` | `doctype`, `doc_name`, `following=!is_document_followed` |
| Panah record berikut/sebelum | `GET frappe.desk.form.utils.get_next` | `doctype`, `value`, `prev`, `filters`, `sort_field`, `sort_order` |
| Muat lebih banyak komunikasi | `QUERY frappe.desk.form.load.get_communications` | `doctype`, `name`, `start`, `limit` |
| Bel notifikasi | `GET get_notification_logs`, `POST …mark_as_read`/`mark_all_as_read`, `trigger_indicator_hide` | |
| Awesomebar `#tag` | `GET …tag.get_tags_list_for_awesomebar`, `…tag.get_documents_for_tag` | |
| List view aksi massal | `POST …tag.add_tags`, `…assign_to.add_multiple`, `…assign_to.remove_multiple` | |

Metode `QUERY` adalah method HTTP kustom Desk untuk `frappe.call` ber-`type: "QUERY"` (sudah ditangani pipeline M4).

Setelah aksi, pembaruan tampilan:

- `add_comment`: callback hanya mengosongkan kotak. Baris timeline datang dari `docinfo_update` `add` (key `comments`)
  ke socket penulis sendiri (`form.js` 2447-2478 mem-push `doc` ke `frappe.model.docinfo[dt][dn][key]` lalu
  `timeline.refresh()`). [S][O realtime]
- `assign_to.add/remove`: `render(r.message)` memperbarui avatar sidebar dari respons; baris timeline
  "Administrator assigned …" datang dari `docinfo_update` key `assignment_logs`. [S][O]
- `toggle_like`: kelas tombol dan `_liked_by` lokal diperbarui dari callback; baris "Liked" datang dari
  `docinfo_update` key `like_logs`. [S][O]
- `add_tag`: `on_change` tag editor memperbarui sidebar dari daftar lokal; tidak ada event realtime. [O]
- Share: tidak ada event; dialog memanggil `reload_docinfo` saat ditutup. [O][S]

### 2.2 `add_comment` [O][S]

`@frappe.whitelist(methods=["POST", "PUT"])`, kelima argumen wajib (tanpa default).

1. `frappe.get_lazy_doc(reference_doctype, reference_name, check_permission=True)`: tanpa hak `read` = 403
   `PermissionError` (bentuk sama dengan `get_docinfo` M4).
2. Comment baru: `comment_type="Comment"`, `comment_email=frappe.session.user`, `comment_by=get_fullname()` (argumen
   `comment_email`/`comment_by` dari klien **diabaikan**; B2 mengirim `x@example.com`/`Siapa Saja`, tersimpan
   `Administrator`/`Administrator`), `content=extract_images_from_html(reference_doc, content, is_private=True)`
   (data URL gambar menjadi File privat terlampir ke dokumen rujukan, yang lewat controller File membuat Comment
   `Attachment`).
3. `insert(ignore_permissions=True)` -> controller Comment (2.4).
4. `follow_commented_documents` user truthy -> `_follow_document` (2.11).
5. Respons `{"message": <as_dict Comment>}`: key `name, owner, creation, modified, modified_by, docstatus, idx,
   comment_type, comment_email, comment_by, published, seen, reference_doctype, reference_name, content, doctype`
   (nilai None dibuang serializer; `ip_address`, `reference_owner`, `subject` tidak tampil karena None).

Galat: GET = 403 `PermissionError: Not permitted` (`is_valid_http_method`); argumen kurang = 500 `TypeError:
add_comment() missing 2 required positional arguments: 'comment_email' and 'comment_by'` (oracle juga menulis Error
Log, S-HTTP-12); tanpa read = 403.

### 2.3 `update_comment`, `update_comment_publicity`, hapus Comment [O][S]

`update_comment(name, content)` (whitelisted tanpa batas method; Desk memakai POST):

1. `frappe.get_doc("Comment", name)` (tidak ada = 404 `DoesNotExistError`), **tanpa** cek izin Comment.
2. User bukan `Administrator` dan bukan `owner` -> 403 `PermissionError: Comment can only be edited by the owner`.
3. Ada `reference_doctype`+`reference_name` -> `get_lazy_doc(..., check_permission=True)` (read) lalu
   `extract_images_from_html`; tanpa rujukan -> `content` apa adanya.
4. `save(ignore_permissions=True)`: `validate` (sanitize), `on_update` (`update_comment_in_doc` keluar karena sudah
   tercatat, `notify_change("update")`, `notify_mentions` dengan `previous_content` bila isi berubah), `save_version`
   (Comment `track_changes`=1: Version `{"changed":[["content", lama, baru]], …}` [O B5]).
5. Respons `{}` (fungsi mengembalikan None).

`update_comment_publicity(name: str, publish: bool)`: bukan owner dan tanpa role System Manager -> **417**
`ValidationError: Comment publicity can only be updated by the original author or a System Manager.`; `publish`
divalidasi pydantic `int | bool | float` (`"abc"` -> 417 `FrappeTypeError`, `"true"` lolos); `published=int(publish)`,
`save(ignore_permissions=True)` (Version untuk perubahan `published`). Respons `{}`. Tidak ada cek read dokumen
rujukan.

Hapus: Desk memanggil `frappe.client.delete` Comment. Izin role: hanya System Manager dan Website Manager; owner
biasa ditolak 403 (`user_limited`: "does not have doctype access via role permission for document Comment", B8b).
`Comment.on_trash`: `remove_comment_from_cache` (tulis ulang `_comments` induk tanpa nama ini, juga untuk tipe selain
`Comment`), `notify_change("delete")`. `no_feed_on_delete=True` (tanpa Comment `Deleted`), tetapi baris Deleted
Document dibuat (B31, C2C2). Respons 202 `{"data": "ok"}`.

### 2.4 Controller Comment penuh [O][S]

- `validate`: `comment_email` kosong -> user sesi; `content = sanitize_html(content, always_sanitize=True,
  disallowed_tags=["form","input","button"])` (sudah di-port M3/M4: `karat_core::html`). B3: `<script>x</script>`
  terbuang.
- `after_insert`: `notify_mentions(reference_doctype, reference_name, content, source_doctype="Comment",
  source_name=name)` (2.10) lalu `notify_change("add")`.
- `on_update` (insert juga memanggil `on_update`): `update_comment_in_doc` (hanya tipe `Comment` dengan rujukan dan
  isi: tambah `{"name": n}` ke JSON `_comments` induk bila belum ada; `update_comments_in_parent` memotong ke 100 entri
  terakhir, membuang semua key selain `name`, `json.dumps` default `[{"name": "a"}, {"name": "b"}]`,
  `frappe.db.set_value(..., update_modified=False)`, dilewati untuk DocType Single dan virtual, `clear_cache(route)`
  bila dokumen punya `route`); `notify_change("update")` bila `not is_new()` (selalu benar setelah `db_insert`, jadi
  insert menerbitkan dua event: `add` lalu `update`); `notify_mentions` dengan `previous_content` bila
  `get_doc_before_save()` ada dan isinya berubah (hanya mention baru).
- `on_trash`: lihat 2.3.
- `notify_change(action)`: `key_map` Like->`like_logs`, Assigned/Assignment Completed->`assignment_logs`,
  Comment->`comments`, Attachment/Attachment Removed->`attachment_logs`; tipe lain (Shared, Unshared, Info, …) tidak
  menerbitkan apa pun. `publish_realtime("docinfo_update", {"doc": self.as_dict(), "key": key, "action": action},
  doctype=reference_doctype, docname=reference_name, after_commit=True)`.
- Kolom `_comments` setelah semua Comment dihapus: `"[]"` (bukan NULL) [O C2C2]; setelah unlike pada dokumen tanpa
  komentar: `_comments` `"[]"` [O C2L3].
- Insert lewat `frappe.get_doc({...}).insert()` tanpa `comment_by`: `comment_by` None, `comment_email` user sesi [O
  C2C1].

### 2.5 docinfo `comments`: markdown [O][S]

`load.py:add_comments` mengubah `content` setiap Comment tipe `Comment` dengan `frappe.utils.markdown` yang aktif
adalah `utils/__init__.py:markdown(text, sanitize=True, linkify=True)` (menimpa `utils/data.py:markdown` lewat
`from frappe.utils.data import *` lalu definisi ulang):

1. `html = text` bila `is_html(text)` (regex `HTML_TAG_PATTERN`) dan (`"<!-- markdown -->"` tidak ada di teks **atau**
   `has_html_tags(text)`); selain itu `md_to_html(text)` = `markdown2.markdown(text or "", extras={fenced-code-blocks,
   tables, header-ids, toc, highlightjs-lang, html-classes {table: "table table-bordered", img: "screenshot"}})`
   (markdown2 2.5.5; `MarkdownError` -> None).
2. `sanitize=True`: hapus semua `<!-- markdown -->`, lalu `sanitize_html(html, linkify=True)` (tanpa
   `always_sanitize`: JSON atau teks tanpa tag dikembalikan apa adanya; `linkify` tidak dipakai upstream).

Konsekuensi: isi dari Desk (Quill, selalu `<div class="ql-editor read-mode">…`) tidak menyentuh markdown2 [O B4].
Hanya isi tanpa tag dari API (atau insert server) yang butuh markdown2. Korpus oracle `md.py` (26 kasus, `sanitize_html`
penyimpanan lalu `frappe.utils.markdown`) [O]:

| Isi tersimpan | Hasil docinfo |
| --- | --- |
| `halo` | `<p>halo</p>\n` |
| `halo dunia\nbaris dua` | `<p>halo dunia\nbaris dua</p>\n` |
| `a\n\nb` | `<p>a</p>\n\n<p>b</p>\n` |
| `a  \nb` | `<p>a<br>\nb</p>\n` |
| `*miring* **tebal** `` `kode` `` | `<p><em>miring</em> <strong>tebal</strong> <code>kode</code></p>\n` |
| `# judul` | `<h1 id="judul">judul</h1>\n` |
| `- satu\n- dua` | `<ul>\n<li>satu</li>\n<li>dua</li>\n</ul>\n` |
| `x_y_z dan snake_case` | `<p>x<em>y</em>z dan snake_case</p>\n` (quirk markdown2) |
| `a < b & c` (tersimpan `a &lt; b &amp; c`) | `<p>a &lt; b &amp; c</p>\n` |
| `http://example.com` | `<p>http://example.com</p>\n` (tanpa autolink) |
| `<p>sudah html</p>` | apa adanya |
| `teks <!-- markdown --> lagi` | `<p>teks  lagi</p>\n` |
| (kosong) | `<p></p>\n` |
| `    indent kode` | `<pre><code>indent kode\n</code></pre>\n` |
| `> kutip` (tersimpan `&gt; kutip`) | `<p>&gt; kutip</p>\n` |
| `[tautan](http://a.b)` | `<p><a href="http://a.b" rel="noopener noreferrer">tautan</a></p>\n` (rel dari nh3) |
| `a\tb` | `<p>a   b</p>\n` (tab ke kolom 4) |
| `baris1\r\nbaris2` (tersimpan `\n`) | `<p>baris1\nbaris2</p>\n` |
| `<b>x</b> *y*` | `<b>x</b> *y*` (ada tag: markdown tidak jalan) |

Catatan: penyimpanan (`Comment.validate`, `always_sanitize`) sudah mengubah `<`, `>`, `&` menjadi entitas, jadi teks
yang sampai ke markdown2 tidak pernah memuat `<` mentah kecuali komentar HTML. `get_comments` (264-292) memakai
konversi yang sama (tidak dipanggil Desk).

### 2.6 `toggle_like` [O][S]

`toggle_like(doctype: str, name: str, add: str | bool = False)` -> `_toggle_like`:

1. `frappe.has_permission(doctype, "read", doc=name, throw=True)` (user_perm tanpa read: 403 B12b).
2. `liked_by = json.loads(_liked_by)` atau `[]`.
3. `add == "Yes"` (string persis; `True`, `1`, `"true"` tidak sama): user belum ada -> append, `doc.add_comment("Like",
   _("Liked"))` (Comment `Like`, `comment_by` None, isi `Liked`), lalu `_follow_document` bila
   `follow_liked_documents`. Sudah ada -> tidak ada Comment baru.
4. Selain itu: user ada -> remove dan `remove_like`: `frappe.delete_doc("Comment", [Like milik user sesi],
   ignore_permissions=True, force=True)` (Deleted Document dibuat; `on_trash` menulis `_comments`).
5. **Selalu** `set_value(_liked_by, json.dumps(liked_by), update_modified=False)` (Single: `set_single_value`). Jadi
   unlike pada dokumen yang tidak di-like menulis `"[]"` [O C2L1]; `add=1` = unlike [O C2L3].
6. Respons `{}`. Kolom hilang (`ProgrammingError` missing column) -> `add_column` DDL lalu ulang (tidak terjadi di DocType
   standar; Karat: D-4).

### 2.7 Tag [O][S]

`add_tag(tag, dt, dn, color=None)` -> `DocTags(dt).add(dn, tag)`, respons `{"message": tag}` (argumen asli, bukan nama
Tag yang tersimpan):

1. `tl = (get_value(dt, dn, "_user_tags", ignore=1) or "").strip().split(",")`.
2. `tag not in tl` (peka huruf): append; `frappe.db.exists("Tag", tag)` (collation tak peka huruf) salah -> insert Tag
   `{"name": tag}` (`validate_name`: strip, `<`/`>` = 417 `NameError`); lalu `update(dn, tl)`.
3. `update`: `tags = ",".join(unique(filter(None, tl)))`; `set_value(_user_tags, tags, update_modified=False)` **sebelum**
   cek izin; `update_tags(get_lazy_doc(dt, dn), tags)`: `doc.check_permission("write")` (gagal = 403, transaksi di-rollback
   sehingga `_user_tags` dan Tag baru batal [O B16]); `new_tags = {t.strip() for t in split}`; Tag Link lama dari
   `frappe.get_list("Tag Link", …)` (PQC Tag Link berlaku); Tag Link baru diinsert per tag dengan `title =
   doc.get_title() or ""`; Tag Link yang hilang dihapus `frappe.db.delete`.
4. Link Tag Link.tag dikoreksi huruf oleh validasi Link: `_user_tags` = `KT4-TAG-A` tetapi Tag Link.tag = `kt4-tag-a`
   [O C1T].
5. Tag ber-koma (`a,b`): Tag master `a,b` dibuat, `_user_tags` dipecah menjadi `a` dan `b`, insert Tag Link pertama
   gagal 417 `LinkValidationError: Could not find Document Tag: <a atau b>` (urutan iterasi `set` Python, jadi nama
   di pesan tidak deterministik) dan semuanya di-rollback [O C1T2].

`remove_tag(tag, dt, dn)`: `update(dn, [x for x in tl if x.lower() != tag.lower()])` (tak peka huruf [O B15]); respons
`{}`; cek `write` sama. `add_tags(tags, dt, docs)`: JSON list, loop `add`, respons `{}`.

Baca:

- `get_tags(doctype, txt)`: `frappe.get_list("Tag", filters=[["name","like",f"%{txt}%"]])` (perm Tag: All read, jadi
  semua user melihat semua tag; `doctype` diabaikan) lalu `sorted(filter(t and txt.casefold() in t.casefold()))`
  [O A4].
- `get_tags_list_for_awesomebar()`: `get_list("Tag", pluck="name", order_by=None)` [O A5].
- `get_documents_for_tag(tag)`: buang karakter pertama (`#`), `get_list("Tag Link", filters={"tag": tag}, fields=[…])`
  (PQC Tag Link hanya menyaring per DocType yang bisa dibaca) -> `[{doctype, name, content=title}]` [O A5b, S2].
- `get_tagged_docs(doctype, tag)`: `frappe.has_permission(doctype, throw=True)` (tingkat DocType) lalu query mentah
  `SELECT name FROM tab<dt> WHERE _user_tags LIKE <tag>`, hasil list of list `[["n"], …]` tanpa izin per dokumen
  [O A6, S1]. Tanpa read DocType: 403 [O S6].
- docinfo `tags`: `has_tags(doctype)` (ada Tag Link untuk DocType, di-cache `client_cache`; nilai None tidak di-cache
  sehingga tidak pernah basi ke arah "tidak ada"), lalu `",".join(get_all("Tag Link", pluck="tag"))` urut default
  `creation desc` (`kt4-tag-b,kt4-tag-a`) [O A1].

### 2.8 Assignment dan ToDo [O][S]

`add(args=None)` whitelisted; `frappe.call` membuang kwargs yang tidak ada di signature sehingga `args` None dan
`_add` membaca `frappe.local.form_dict`. `validate_assignees` benar hanya bila endpoint yang dilayani adalah
`frappe.desk.form.assign_to.add`.

Untuk setiap `assign_to` di `frappe.parse_json(args["assign_to"])`:

1. `frappe.get_doc(doctype, name).check_permission()` (read).
2. `validate_assignees`: `share.validate_user_access(assign_to, "Allocated To")` (hanya bila pemanggil punya User
   Permission atas DocType User; selain itu lolos).
3. Ada ToDo `Open` dengan `allocated_to` sama -> masuk daftar duplikat.
4. Selain itu: `description` kosong setelah `strip_html` dan tanpa `<img` -> `"Assignment for {doctype} {name}"`
   (mengubah `args` sehingga notifikasi memakai teks ini) [O B19, C2A]; insert ToDo `allocated_to`, `reference_type`,
   `reference_name=str(name)`, `description`, `priority=args.get("priority","Medium")` (nilai di luar High/Medium/Low =
   417 `ValidationError: Priority cannot be "true". It should be one of "High", "Medium", "Low"` [O C1A]),
   `status=Open`, `date=args.get("date", nowdate())`, `assigned_by=args.get("assigned_by", user sesi)`,
   `assignment_rule`.
5. DocType punya field `assigned_to` -> `set_value(assigned_to, assign_to)` (update_modified default True).
6. `frappe.has_permission(doc=doc, user=assign_to)` salah -> System Settings `disable_document_sharing` truthy = 417
   "Missing Permission"; selain itu `share.add_docshare(doctype, name, assign_to)` (read; pemanggil butuh hak `share`)
   [O B23b].
7. `follow_assigned_documents` milik assignee -> `_follow_document`.
8. `notify_assignment(assigned_by, allocated_to, …, action="ASSIGN", description=args["description"])`.

Sesudah loop: pesan `msgprint` (bukan alert, karena `alert=True` salah masuk ke `str.format`): `Shared with the
following Users with Read access:<br><br><user display id>` dan `Already in the following Users ToDo list:<br><br>…`
[O B18, B23b]. Respons `{"message": get(args)}` = `frappe.get_all("ToDo", fields=["allocated_to as owner","name"],
filters={reference_type, reference_name, status not in (Cancelled, Closed)}, limit=5)` urut default ToDo (creation
desc) [O B17-B19].

ToDo controller:

- `validate`: baru -> `_assignment = {"text": "{assigned_by fullname} self assigned this task: {description}"` bila
  `assigned_by == allocated_to`, selain itu `"{assigned_by fullname} assigned {allocated_to fullname}: {description}"`,
  `"comment_type": "Assigned"}`; lama dan `status` berubah (dibanding DB) -> `"{fullname} removed their assignment."`
  bila `allocated_to == user sesi`, selain itu `"Assignment of {allocated fullname} removed by {sesi fullname}"`, tipe
  `Assignment Completed` [O B21, B22, C3].
- `on_update`: `add_assign_comment` (`get_doc(reference).add_comment(type, text)`, deskripsi HTML masuk mentah lalu
  disanitasi Comment) lalu `update_in_reference`: `get_values("ToDo", {reference, status not in (Cancelled, Closed),
  allocated_to is set}, "allocated_to", pluck=True, for_update=True)`, dibalik, `set_value(_assign, json.dumps(list) or
  "", update_modified=False)` (Single: `set_single_value`). `_assign` kosong = `""`, bukan NULL [O B22, C3]; isi
  `["user_limited@example.com"]` [O C1].
- `on_trash`: `delete_communication_links` (hapus `tabCommunication Link` ToDo), `update_in_reference`.
- Version untuk perubahan status (`track_changes`) [O B22, C3]. `getdoc` ToDo menjalankan `add_seen` (`track_seen`):
  `_seen` JSON ditulis sesudah respons, berurutan menurut pembaca [O C2/C4: `["user_limited@example.com",
  "Administrator"]`].
- Izin: role ToDo bukan otomatis (`All`, `Guest`, `Administrator`, `Desk User` dibuang) atau user adalah
  `allocated_to`/`assigned_by`/`owner` (sudah di-port M2: `karat_perm::hooks::core`).

`remove(doctype, name, assign_to)` -> `set_status(..., todo="", status="Cancelled")`; `close` hanya bila `assign_to ==
user sesi` (selain itu 417 `ValidationError: Only the assignee can complete this to-do.` [O B20]) lalu `set_status(...,
"Closed")`. `set_status`: `check_permission()` (read), cari ToDo pertama `{reference, allocated_to, status != status}`
(jadi ToDo yang sudah `Closed` ikut di-`Cancelled` oleh `remove`), simpan status, `notify_assignment(... action
"CLOSE")`; `DoesNotExistError` ditelan; field `assigned_to` dikosongkan; respons `get(...)` (bisa `[]`, juga untuk user
tanpa ToDo [O B22b]).

`notify_assignment(assigned_by, allocated_to, doc_type, doc_name, action, description)`: keluar bila salah satu kosong,
self-assign, atau assignee nonaktif (`get_value` None untuk user tak dikenal -> `AttributeError` 500, tetapi insert ToDo
sudah gagal lebih dulu dengan `LinkValidationError`). Subjek ASSIGN: `<strong>{sesi full_name}</strong> assigned a new
task <strong>{doctype}</strong> <b class="subject-title">{title}</b> to you`; CLOSE: `Your assignment on
<strong>{doctype}</strong> <b class="subject-title">{title}</b> has been removed by <strong>{sesi}</strong>`;
`email_content = "<div>{description}</div>"` atau None; `type=Assignment`, `from_user` = user sesi;
`enqueue_create_notification(allocated_to, doc)` (2.10). `get_title`: `title_field` meta atau `name`.

`add_multiple(args)`: `json.loads(args["name"])`, `_add(..., validate_assignees=True)` per nama, respons `{}`.
`remove_multiple(doctype, names)`: per nama `get(...)` lalu `remove` per assignment (limit 5).

### 2.9 Share dan DocShare [O][S]

`add(doctype, name, user=None, read=1, write=0, submit=0, share=0, everyone=0, notify=0, **kwargs)`:

1. `validate_user_access(user, "User")` (User Permission atas User).
2. `add_docshare`: `user` None -> user sesi (B28c: share dengan diri sendiri); `share_perms = {read: 1, write, submit,
   share}` (`cint`), plus `kwargs` untuk ptype kustom DocType (`get_doctype_ptype_map`: hanya `User: impersonate`).
3. `check_share_permission(doctype, name, share_perms)`: tanpa hak `share` -> 403 `No permission to share KT Owned
   kto-admin-4` [O B27b]; untuk setiap `read`/`write`/`submit`(+kustom) yang diminta dan tidak dimiliki -> 403
   ``You cannot share `submit` on KT Simple `<n>` as you do not have `submit` permission on `KT Simple` `` [O B27].
4. DocShare yang ada (`everyone=1` dicari dengan `everyone`, selain itu dengan `user`) dimuat, atau baru; `update(perms)`;
   `save(ignore_permissions=True)`.
5. `notify_assignment(user, doctype, name, everyone, notify)`: hanya bila `notify` truthy dan bukan `everyone`:
   Notification Log `Share` `<strong>{sesi}</strong> shared a document <strong>{doctype}</strong> <b
   class="subject-title">{title}</b> with you` [O B24].
6. `follow_shared_documents` milik user -> `_follow_document` (kecuali share User ke dirinya).
7. Respons `{"message": <DocShare as_dict>}` (`user` hilang untuk `everyone` karena None) [O B24, B28].

DocShare controller: `validate_user` (`everyone` -> `user=None`; tanpa user -> `MandatoryError: User is mandatory for
Share`), `check_share_permission` (flag `ignore_share_permission`; `You need to have "Share" permission`),
`check_is_submittable` (`submit` pada DocType tidak submittable -> 417 `ValidationError: Cannot share
<strong>{name}</strong> with submit permission as the doctype <strong>{dt}</strong> is not submittable`, hanya tercapai
oleh user yang lolos cek `submit`, mis. Administrator yang `has_permission(submit)`-nya True) [O C3P, C3SERR],
`cascade_permissions_downwards` (`share`/`write`/`submit` -> `read=1`; `submit` -> `write=1`),
`run_method("validate_share", self)` pada dokumen rujukan. `after_insert`: Comment `Shared` `"{fullname(self.owner)}
shared this document with {fullname(self.user)}"` atau `"… with everyone"`. `on_trash`: cek izin share (kecuali flag),
Comment `Unshared` `"{fullname(self.owner)} un-shared this document with {fullname(self.user)}"`; untuk `everyone`
`get_fullname(None)` = user sesi, jadi teksnya "with Administrator" [O B28b]. `no_feed_on_delete=True`; Deleted
Document dibuat. Version untuk perubahan izin [O C1V: `{"changed":[["write",1,0]]}`]. Tidak ada realtime (Shared dan
Unshared di luar `key_map`; DocShare `read_only` sehingga tanpa `list_update`) [O rt langkah 10].

`set_permission(doctype, name, user, permission_to, value=1, everyone=0)`: `value` truthy -> `validate_user_access`;
`check_share_permission` (perms `{permission_to: value}` atau None); tidak ada share: `value` truthy ->
`add_docshare(..., **{permission_to: 1})`, selain itu None (respons `{}` [O B26b]); ada: set nilai, `read=0` juga
mengenolkan write/submit/share, `save()`, lalu bila semua nol `delete()` (respons `{}` [O B26]); selain itu respons
DocShare (`modified` baru) [O B25].

`get_users(doctype, name)`: `get_lazy_doc` (tanpa cek izin; tidak ada = 404) lalu `_get_users`: tanpa read -> `[]`
[O A3 user_perm]; selain itu `get_all("DocShare", fields=["*"], …)` (semua kolom termasuk `_user_tags` dsb. bernilai
null) [O A3]. Karat sudah punya `karat_perm::share::get_users` untuk docinfo.

### 2.10 Notification Log, mention, realtime `notification` [O][S]

`enqueue_create_notification(users, doc, dedupe_on=None)`: `in_install` -> keluar; `users` str dipecah koma; `set`;
`frappe.enqueue("frappe.desk.doctype.notification_log.notification_log.make_notification_logs", doc=doc, users=users,
now=frappe.in_test, enqueue_after_commit=not frappe.in_test)` (antrean `default`, job terpisah sesudah commit request).

`make_notification_logs(doc, users)`: `_get_user_ids(users)` = User `enabled=1` dengan `email IN users` (berdasar
**email**, bukan name) yang `is_notifications_enabled` (Notification Settings `enabled`, None = True); per user:
dedupe (opsional), Notification Log baru `update(doc)`, `for_user=user`, insert hanya bila `for_user != from_user` atau
tipe di `notification_self_notify_types` (`Alert`). Jadi close oleh assignee sendiri (`from_user` = assignee) tidak
membuat log [S, cocok dengan O B21].

Controller: `before_insert` mencerminkan `title`<->`subject` dan `description`<->`email_content`, `app =
_resolve_app_for_doctype(document_type)` [O: `karat_fixtures`]; `after_insert`: `publish_realtime("notification",
after_commit=True, user=for_user)` (data `{}` [O rt langkah 8]), `set_notifications_as_unseen` (Notification Settings
`seen=0`, update_modified False), email bila `is_email_notifications_enabled_for_type` dan ada Email Account outgoing
(fixture: tidak ada, jadi tidak pernah) [O DB]. Contoh baris [O B19]: `type=Assignment`, `subject=title=<strong>
Administrator</strong> assigned a new task <strong>KT Simple</strong> <b class="subject-title">research-m5-…-a</b> to
you`, `email_content=description=<div>Assignment for KT Simple lfm0pc96a3</div>`, `app=karat_fixtures`, `read=0`.

`notify_mentions` (Comment `after_insert`/`on_update`): `extract_mentions` = BeautifulSoup `html.parser`,
`find_all(class_="mention")` (kelas berganda juga cocok, tag apa pun), `data-is-group="true"` -> anggota User Group
(tidak ada -> dilewati), selain itu `mention["data-id"]` (atribut tidak ada -> `KeyError` 500, transaksi batal [O
C2M]); `previous_content` -> hanya mention baru; recipients = `get_value("User", {enabled:1, name, user_type: "System
User", allowed_in_mentions: 1}, "email")` (None untuk yang gagal, dibuang `_get_user_ids`); doc `type=Mention`,
`source_doctype=Comment`, `source_name`, `subject=<strong>{sesi}</strong> mentioned you in a comment in <strong>{dt}
</strong> <b class="subject-title">{title}</b>`, `email_content = content` [O B29]. Tidak ada cek izin baca bagi user
yang di-mention (lihat 6.2).

`mark_as_read(docname)`, `mark_all_as_read()`: `set_value("Notification Log", {…, for_user: sesi, read: 0}, "read", 1,
update_modified=False)`, dilewati bila `frappe.flags.read_only`; respons `{}`. `trigger_indicator_hide()`: realtime
`indicator_hide` ke user sesi. [S] (Karat: 501 untuk `mark_all_as_read` [K].)

### 2.11 Document Follow [O][S]

`update_follow(doctype, doc_name, following: bool | str)`: `sbool(following)` (`"true"`/`"1"` -> True, `"false"`/`"0"`
-> False, lainnya tetap string truthy); True -> `follow_document` -> `bool(hasil)`; False -> `unfollow_document`,
respons `false`. `_follow_document(doctype, doc_name, user)` berurutan:

1. DocType di (Communication, ToDo, Email Unsubscribe, File, Comment, Email Account, Email Domain) atau `log_types` ->
   False tanpa pesan.
2. `track_changes` 0 -> toast `Can't follow since changes are not tracked.`
3. `user == "Administrator"` -> toast `Administrator can't follow` [O A10].
4. Tanpa read -> False.
5. `document_follow_notify` 0 -> toast `Document follow is not enabled for this user.` [O A10b].
6. Belum diikuti dan punya hak create Document Follow -> insert, toast `Following document {name}`, kembalikan doc
   (respons `true`).

Toast = `msgprint(alert=1)` di `_server_messages`. `unfollow`: hapus Document Follow pertama milik user (`force`),
toast `Un-following document {name}`; tidak ada -> `false` tanpa pesan [O A10c]. Email ringkasan follow dijalankan
scheduler (`send_hourly_updates`/`daily`/`weekly`) dan butuh Email Queue (M6). Jalur 6 butuh user dengan
`document_follow_notify=1`: tidak ada di fixture v4 dan dilarang diubah di oracle hidup [GV].

`_follow_document` dipanggil dari `add_comment`, `toggle_like`, `assign_to._add`, `share.add_docshare`, dan insert
dokumen (`follow_created_documents`, S-DOC-19), masing-masing bergantung flag `follow_*` user.

### 2.12 `get_next` [O][S]

`get_next(doctype, value, prev, filters=None, sort_order="desc", sort_field="creation")`: `prev=int(prev)`; nilai sort
dokumen `value` dibaca `frappe.db.get_value` **tanpa** cek izin; `_sort_field_fallback` (kolom standar dan numerik:
tanpa IFNULL; Date/Datetime `0001-01-01`, Time `00:00:00`, lainnya `""`, field tak dikenal `""`); arah: `prev ==
(sort_order.lower() == "asc")` -> `sort < cur OR (sort = cur AND name < value)` urut desc, selain itu kebalikannya;
`frappe.qb.get_query(doctype, filters, fields=["name"], ignore_permissions=False)` (izin dan User Permission berlaku)
`LIMIT 1`. Ada -> `{"message": name}`; tidak ada -> `msgprint("No further records")` dan respons hanya
`_server_messages` [O A7-A7d, S7]. `sort_field` kolom tak dikenal -> galat SQL 1054 (500) [S].

### 2.13 Version, Activity Log, view/seen [O][S]

- `docinfo.versions`: 10 Version terbaru (hanya bila `track_changes`) sudah nyata M4. Timeline merender diff di klien
  (`version_timeline_content_builder.js`). Version dibuat `save_version` untuk update DocType ber-`track_changes`,
  termasuk Comment, ToDo, DocShare (lihat contoh di atas).
- Activity Log tidak masuk docinfo/timeline form di v16; baris "You created this · You last edited this" dari
  `creation`/`modified` dokumen.
- `getdoc` memanggil `add_viewed` (View Log insert lewat `commit_after_response`, hanya `track_views`) dan `add_seen`
  (`_seen` JSON, hanya `track_seen`, bukan Single). Karat: D-4 seluruh `getdoc` untuk DocType ber-`track_views`/
  `track_seen` (ToDo, Notification Log, Event, Communication, …) [K: `getdoc ToDo` 501].
- Membuka form Version menjalankan `Version.onload`: no-op kecuali ada perubahan multi-baris atau > 80 karakter
  (`difflib.HtmlDiff.make_table`).

### 2.14 Realtime per aksi [O] (harness difftest, socket `user_limited`, langkah `write/research/timeline_rt`)

| Aksi | Event ke room `doc:<dt>/<dn>` | Event lain |
| --- | --- | --- |
| `add_comment` | `docinfo_update` `add` lalu `update`, key `comments`, `doc` = as_dict Comment dengan `__unsaved: 1` (keduanya) | `list_update` Comment (siaran, tidak dibandingkan, M4-D14) |
| `update_comment` | `docinfo_update` `update` (tanpa `__unsaved`) | |
| hapus Comment | `docinfo_update` `delete` | |
| like `Yes` | `docinfo_update` `add`+`update`, key `like_logs` | |
| like `No` | `docinfo_update` `delete` (Comment Like dihapus) | |
| `add_tag` | tidak ada | |
| `assign_to.add` | `docinfo_update` `add`+`update`, key `assignment_logs` (Comment Assigned) | `notification` `{}` ke user assignee (dari job), `list_update` ToDo |
| `assign_to.remove` | `docinfo_update` `add`+`update`, Comment `Assignment Completed` `Assignment of User Terbatas removed by Administrator` | `notification` ke assignee (CLOSE) |
| `share.add` (`notify=0`) | tidak ada | `notification` bila `notify=1` |

Bentuk `doc` di event: semua kolom Comment termasuk yang None (`ip_address`, `reference_owner`, `subject`), `seen`,
`published`, `docstatus`, `idx`, `doctype`. Karat sudah meniru ini untuk Comment lampiran (`comment.rs:notify_change`).

### 2.15 Penghapusan dokumen rujukan [O][S]

`delete_doc` dokumen ber-timeline: `delete_tags_for_document` (Tag Link) sinkron, lalu job after-commit
`delete_dynamic_links` menghapus ToDo, DocShare, Version, Comment, Document Follow, Notification Log, dan Communication
Link yang merujuknya (Karat M3 sudah memport `delete_dynamic_links`, DEV-29). Version milik ToDo/Comment/DocShare
(`ref_doctype` ToDo dst.) tidak ikut terhapus, kecuali ToDo/Comment itu sendiri dihapus lewat `delete_doc` [O rc: Version
ToDo hilang saat ToDo dihapus]. Hapus ToDo lewat REST membuat feed `Deleted` (`subject="ToDo <n>"`) dan Deleted Document
[O C5].

## 3. Contoh request/response nyata

Semua dari oracle `http://127.0.0.1:8020` (`Host: oracle.localhost`), cookie dan token disamarkan. Dokumen riset
bernama hash berjudul `research-m5-*` dan sudah dihapus beserta jejaknya (Version, feed `Deleted`, Deleted Document;
bagian 9). Skrip dan keluaran mentah ada di scratch topik (`ra.py`, `rb.py`, `rc.py`, `rs.py`, `c2.py`, `md.py`,
`h.py`, `pw.cjs`, skenario `sc/write/research/timeline_rt.yaml`); scratch tidak permanen, ringkasan berikut adalah
catatan resminya.

### 3.1 Jalur baca [O]

```text
GET /api/method/frappe.desk.form.load.getdoc?doctype=KT Simple&name=kt4-simple-tag-1   (Administrator)
200 {"docs":[{..., "_user_tags":"kt4-tag-a,kt4-tag-b"}],
     "docinfo":{"user_info":{"Administrator":{...}}, "comments":[], "share_logs":[],
       "assignment_logs":[{"name":"kt4-comment-9","creation":"2026-12-01 23:01:49.000109",
         "content":"Administrator self assigned this task: kt4 todo Administrator","owner":"Administrator",
         "comment_type":"Assigned","published":0}],
       "attachment_logs":[], "info_logs":[], "like_logs":[], "workflow_logs":[], "doctype":"KT Simple",
       "name":"kt4-simple-tag-1", "attachments":[], "communications":[], "automated_messages":[], "versions":[],
       "assignments":[{"name":"kt4-todo-1","owner":"Administrator","description":"kt4 todo Administrator","status":"Open"}],
       "permissions":{...}, "shared":[], "views":[], "additional_timeline_content":[], "milestones":[],
       "is_document_followed":null, "tags":"kt4-tag-b,kt4-tag-a", "document_email":null},
     "_link_titles":{}}
```

Karat [K] identik untuk A1 (Administrator) dan A2 (`get_docinfo` user_limited, `permissions` ber-`if_owner`).

```text
GET /api/method/frappe.share.get_users?doctype=KT Owned&name=kto-admin-4
  Administrator/user_limited: 200 {"message":[{"name":"24iajkta13", ..., "user":"user_limited@example.com",
    "share_doctype":"KT Owned","share_name":"kto-admin-4","read":1,"write":1,"share":0,"submit":0,"everyone":0,
    "notify_by_email":1,"_user_tags":null,"_comments":null,"_assign":null,"_liked_by":null,"impersonate":0}]}
  user_perm (tanpa read): 200 {"message":[]}
GET …tag.get_tags?doctype=KT Simple&txt=          -> 200 {"message":["kt4-tag-a","kt4-tag-b"]}   (semua user)
GET …tag.get_tags?doctype=KT Simple&txt=TAG-B     -> 200 {"message":["kt4-tag-b"]}
GET …tag.get_tags_list_for_awesomebar             -> 200 {"message":["kt4-tag-a","kt4-tag-b"]}
GET …tag.get_documents_for_tag?tag=#kt4-tag-a     -> 200 {"message":[{"doctype":"KT Simple","name":"kt4-simple-tag-2",
                                                      "content":"Tag dua"},{"doctype":"KT Simple","name":"kt4-simple-tag-1","content":"Tag satu"}]}
GET …tag.get_tagged_docs?doctype=KT Simple&tag=%kt4-tag-a% -> 200 {"message":[["kt4-simple-tag-1"],["kt4-simple-tag-2"]]}
GET …tag.get_tagged_docs?doctype=KT Restricted&tag=%  (user_limited) -> 403 PermissionError
GET frappe.desk.form.utils.get_next?doctype=KT Simple&value=kt4-simple-tag-1&prev=0 -> 200 {"message":"kt-m2-040"}
GET …get_next … prev=1&filters=[["KT Simple","name","like","kt4-simple-tag%"]]&sort_field=name&sort_order=asc
  -> 200 {"_server_messages":"[\"{\\\"message\\\":\\\"No further records\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\"}\"]"}
GET …get_next (user_perm) -> 200 {"message":"kt-m2-002"}
GET frappe.desk.form.load.get_communications?doctype=KT Simple&name=kt4-simple-tag-1 -> 200 {"message":[]}; user_perm 403
GET frappe.desk.form.assign_to.get, POST frappe.share.remove -> 403 "Function <strong>…</strong> is not whitelisted." (Karat sama)
POST frappe.desk.form.document_follow.update_follow (Administrator, following=1)
  -> 200 {"message":false,"_server_messages":"[\"{\\\"message\\\":\\\"Administrator can't follow\\\",…,\\\"alert\\\":1}\"]"}
POST …document_follow.follow_document (user_limited)
  -> 200 {"message":false,"_server_messages":"[…\"Document follow is not enabled for this user.\"…\"alert\":1…]"}
POST …update_follow following=0 (user_limited, tidak mengikuti) -> 200 {"message":false}
```

Kebocoran tag untuk user terbatas [O] (`user_perm`, yang mendapat 403 di `getdoc kt4-simple-tag-1`):

```text
GET …tag.get_tagged_docs?doctype=KT Simple&tag=%        -> 200 {"message":[["kt4-simple-tag-1"],["kt4-simple-tag-2"]]}
GET …tag.get_documents_for_tag?tag=#kt4-tag-a           -> 200 {"message":[{…"name":"kt4-simple-tag-2","content":"Tag dua"},
                                                              {…"name":"kt4-simple-tag-1","content":"Tag satu"}]}
GET frappe.desk.reportview.get_sidebar_stats?stats=["_user_tags"]&doctype=KT Simple
                                                         -> 200 {"message":{"stats":{"_user_tags":[["No Tags",2]]}}}  (menurut izin)
GET frappe.desk.form.load.getdoc?doctype=KT Simple&name=kt4-simple-tag-1 -> 403
```

### 3.2 Jalur tulis aman di dokumen riset [O]

Dokumen `KT Simple` `lfm0pc96a3` (judul `research-m5-tl-yipmf-a`) dan `KT Restricted` `lhsq0ktrpg`:

```text
POST frappe.desk.form.utils.add_comment  reference_doctype=KT Simple&reference_name=lfm0pc96a3
     &content=<div class="ql-editor read-mode"><p>research-m5 komentar <b>tebal</b></p></div>
     &comment_email=x@example.com&comment_by=Siapa Saja
200 {"message":{"name":"lfnbfljque","owner":"Administrator","creation":"…","modified":"…","modified_by":"Administrator",
  "docstatus":0,"idx":0,"comment_type":"Comment","comment_email":"Administrator","comment_by":"Administrator",
  "published":0,"seen":0,"reference_doctype":"KT Simple","reference_name":"lfm0pc96a3",
  "content":"<div class=\"ql-editor read-mode\"><p>research-m5 komentar <b>tebal</b></p></div>","doctype":"Comment"}}
DB: tabKT Simple._comments = [{"name": "lfnbfljque"}], modified tidak berubah; tidak ada Version untuk insert.
POST add_comment content=research-m5 plain *miring* dan `kode` <script>x</script>
  -> tersimpan "research-m5 plain *miring* dan `kode` "; docinfo: "<p>research-m5 plain <em>miring</em> dan <code>kode</code> </p>\n"
POST update_comment name=lfomghefcu&content=<p>research-m5 diubah</p> -> 200 {}
  Version Comment: {"added":[],"changed":[["content","research-m5 plain *miring* dan `kode` ","<p>research-m5 diubah</p>"]],
                    "data_import":null,"removed":[],"row_changed":[],"updater_reference":null}
POST update_comment (user_limited, bukan pemilik) -> 403 "PermissionError: Comment can only be edited by the owner"
POST update_comment_publicity (user_limited) -> 417 "ValidationError: Comment publicity can only be updated by the original author or a System Manager."
POST update_comment_publicity publish=true (Admin) -> 200 {} ; publish=abc -> 417 FrappeTypeError
     "Argument 'publish' in 'frappe.desk.form.utils.update_comment_publicity' should be of type 'int | bool | float' but got 'str' instead."
POST add_comment (user_limited) -> 200, comment_email user_limited@example.com, comment_by "User Terbatas"
DELETE /api/resource/Comment/<milik user_limited> (user_limited) -> 403 _error_message "No permission for Comment"
POST add_comment (user_perm, tanpa read) -> 403 PermissionError
POST add_comment tanpa comment_email/comment_by -> 500 "TypeError: add_comment() missing 2 required positional arguments: 'comment_email' and 'comment_by'"
GET  add_comment -> 403 "PermissionError: Not permitted"
POST frappe.desk.like.toggle_like add=Yes -> 200 {}; _liked_by ["Administrator"]; Comment Like "Liked" comment_by NULL
POST toggle_like add=Yes lagi -> 200 {} (tanpa Comment baru); user_limited Yes -> 200 {}
POST toggle_like add=No (Admin) -> 200 {}; _liked_by ["user_limited@example.com"]; Like Administrator terhapus
POST toggle_like (user_perm) -> 403
POST …tag.add_tag tag=kt4-tag-a -> 200 {"message":"kt4-tag-a"}; _user_tags "kt4-tag-a";
     Tag Link {document_type: KT Simple, document_name, tag: kt4-tag-a, title: research-m5-tl-yipmf-a}
POST add_tag tag=research-m5-tl-yipmf&color=#ff0000 -> 200 {"message":"research-m5-tl-yipmf"}; Tag baru (description NULL)
POST add_tag (user_limited, tag sama) -> 200 {"message":"research-m5-tl-yipmf"}
POST remove_tag tag=KT4-TAG-A -> 200 {}; _user_tags "research-m5-tl-yipmf"
POST add_tag (user_perm) -> 403; _user_tags tidak berubah (rollback)
POST frappe.desk.form.assign_to.add assign_to=["Administrator"]&description=<p>research-m5 tugas sendiri</p>&assign_to_me=1
  -> 200 {"message":[{"owner":"Administrator","name":"lft7iu4g10"}]}
  ToDo: status Open, priority Medium, date 2026-12-13, assigned_by Administrator, assigned_by_full_name Administrator
  Comment Assigned: "Administrator self assigned this task: <p>research-m5 tugas sendiri</p>"; _assign ["Administrator"]
POST assign_to.add (duplikat) -> 200 {"message":[…], "_server_messages":"[…Already in the following Users ToDo list:<br><br>Administrator…]"}
POST assign_to.add assign_to=["user_limited@example.com"]&description=&priority=High&date=2027-01-15
  -> 200 {"message":[{"owner":"user_limited@example.com","name":"lfuf8p6lu2"},{"owner":"Administrator","name":"lft7iu4g10"}]}
  Comment: "Administrator assigned User Terbatas: Assignment for KT Simple lfm0pc96a3"
  Notification Log (sesudah job): type Assignment, for_user user_limited, from_user Administrator,
    subject=title "<strong>Administrator</strong> assigned a new task <strong>KT Simple</strong> <b class=\"subject-title\">research-m5-tl-yipmf-a</b> to you",
    email_content=description "<div>Assignment for KT Simple lfm0pc96a3</div>", app karat_fixtures, read 0
POST assign_to.close assign_to=user_limited (Admin) -> 417 "ValidationError: Only the assignee can complete this to-do."
POST assign_to.close (user_limited) -> 200 {"message":[{"owner":"Administrator","name":"lft7iu4g10"}]}
  ToDo Closed, modified_by user_limited; Comment Assignment Completed "User Terbatas removed their assignment."
POST assign_to.remove assign_to=Administrator -> 200 {"message":[]}; ToDo Cancelled; _assign ""
POST assign_to.remove assign_to=nobody@example.com -> 200 {"message":[]}
Version ToDo: {"changed":[["status","Open","Cancelled"]],…} dan {"changed":[["status","Open","Closed"]],…}
POST assign_to.add (KT Restricted, user_limited tanpa read)
  -> 200 {"message":[{"owner":"user_limited@example.com",…}],
          "_server_messages":"[…Shared with the following Users with Read access:<br><br>user_limited@example.com…]"}
  DocShare read=1 write=0 notify_by_email=1; Comment: Assigned lalu Shared "Administrator shared this document with User Terbatas"
POST frappe.share.add user=user_perm@example.com&read=1&write=1&share=0&notify=1
  -> 200 {"message":{"name":"lhtp1sb8h6",…,"user":"user_perm@example.com","share_doctype":"KT Simple",
         "share_name":"lfm0pc96a3","read":1,"write":1,"share":0,"submit":0,"everyone":0,"notify_by_email":1,
         "impersonate":0,"doctype":"DocShare"}}
  Comment Shared "Administrator shared this document with User Permission"; Notification Log Share untuk user_perm
POST share.set_permission permission_to=write&value=0 -> 200 {"message":{…,"write":0,"modified":"<baru>"}}
POST share.set_permission permission_to=read&value=0 -> 200 {}; DocShare dihapus; Comment Unshared "… un-shared this document with User Permission"
POST share.set_permission read 0 tanpa share -> 200 {}
POST share.add submit=1 (user_limited) -> 403 "You cannot share `submit` on KT Simple `lfm0pc96a3` as you do not have `submit` permission on `KT Simple`"
POST share.add KT Owned kto-admin-4 (user_limited tanpa share) -> 403 "No permission to share KT Owned kto-admin-4"
POST share.add everyone=1 -> 200 (tanpa key user); Comment "Administrator shared this document with everyone"
POST share.set_permission user=&everyone=1&permission_to=read&value=0 -> 200 {}; Comment "Administrator un-shared this document with Administrator"
POST share.add (tanpa user) -> 200, user Administrator; Comment "Administrator shared this document with Administrator"
POST add_comment dengan <span class="mention" data-id="user_limited@example.com" …>
  -> Notification Log Mention: source_doctype Comment, source_name <comment>, subject "<strong>Administrator</strong>
     mentioned you in a comment in <strong>KT Simple</strong> <b class=\"subject-title\">research-m5-tl-yipmf-a</b>",
     email_content = isi comment
DELETE /api/resource/Comment/lfnbfljque (Admin) -> 202 {"data":"ok"}; _comments tanpa nama itu; Deleted Document dibuat
```

ToDo lewat REST (dokumen `6i3t3jlcik`, ToDo `6i3rukert8`) [O rc]:

```text
POST /api/resource/ToDo {"description":"research-m5-todo-x","allocated_to":"user_limited@example.com",
                         "reference_type":"KT Simple","reference_name":"6i3t3jlcik"}
  -> 200 {"data":{…,"status":"Open","priority":"Medium","date":"2026-12-13","allocated_to":…,"description":…,"doctype":"ToDo"}}
  _assign ["user_limited@example.com"]; Comment Assigned "Administrator assigned User Terbatas: research-m5-todo-x"
GET getdoc ToDo (user_limited) -> 200 docinfo ToDo (permissions export 0, versions []); _seen ["user_limited@example.com"] sesudah respons
PUT /api/resource/ToDo/6i3rukert8 {"status":"Closed"} (user_limited) -> 200; _assign ""; Comment "User Terbatas removed their assignment."
GET getdoc ToDo (Admin) -> _seen ["user_limited@example.com", "Administrator"]
DELETE /api/resource/ToDo/6i3rukert8 (user_limited, allocated) -> 202; Comment Deleted subject "ToDo 6i3rukert8"; Deleted Document; Version ToDo ikut terhapus
```

Bench console di transaksi yang di-rollback (`c2.py`) [O]: `C1V` Version DocShare `[["write",1,0]]`; `C1T` tag beda huruf;
`C1T2ERR LinkValidationError Could not find Document Tag: research-m5-y`; `C1AERR ValidationError Priority cannot be "true"…`;
`C2L1 ('[]', None)`; `C2L2 ('["Administrator"]', None)`; `C2L3 ('[]', '[]') 0`; `C2A` deskripsi `<p></p>` -> `Assignment for
KT Simple <n>`; `C2MERR KeyError 'data-id'`; `C2M2 ['a@b.c', 'Administrator']`; `C2F 'Administrator' 'nobody@example.com'`;
`C2C1`/`C2C2` `_comments` dan Deleted Document. `C1END None None None` (semuanya di-rollback). `c3.py`: `C3P True`
(Administrator `has_permission(submit)` pada KT Simple), `C3SERR ValidationError Cannot share <strong>…</strong> with submit
permission as the doctype <strong>KT Simple</strong> is not submittable`, `C3N None`, `C3END None`.

### 3.3 Realtime [O]

Langkah harness `write/research/timeline_rt` (12 langkah, self-check lulus terhadap oracle, `expect_same: [status, body,
realtime]`), dump disamarkan (`<H1>` dokumen, `<H2>` comment):

```json
{"event":"docinfo_update","data":{"action":"add","key":"comments","doc":{"__unsaved":1,"comment_by":"Administrator",
 "comment_email":"Administrator","comment_type":"Comment","content":"<p>research-m5 rt</p>","creation":"<TS2>",
 "docstatus":0,"doctype":"Comment","idx":0,"ip_address":null,"modified":"<TS2>","modified_by":"Administrator",
 "name":"<H2>","owner":"Administrator","published":0,"reference_doctype":"KT Simple","reference_name":"<H1>",
 "reference_owner":null,"seen":0,"subject":null}}}
{"event":"docinfo_update","data":{"action":"update","key":"comments","doc":{"__unsaved":1, … sama …}}}
{"event":"notification","data":{}}                                   (assign ke user_perm, socket user_perm tanpa subscribe)
```

Langkah `add_tag` dan `share` (notify 0): tidak ada event (`expect_none` lulus).

### 3.4 Desk [O] (Playwright, tulisan di-abort sebelum sampai server)

Teks timeline dokumen riset setelah semua aksi B (urutan tampilan, terbaru di atas):

```text
Activity / Show all activity / New Email
You commented · 4 minutes ago  (isi mention)
Administrator shared this document with Administrator · …
Administrator un-shared this document with Administrator · …
Administrator shared this document with everyone · …
Administrator un-shared this document with User Permission · …
Administrator shared this document with User Permission · …
Administrator removed their assignment. · …
User Terbatas removed their assignment. · …
Administrator assigned User Terbatas: Assignment for KT Simple lfm0pc96a3 · …
Administrator self assigned this task: research-m5 tugas sendiri · …
User Terbatas Liked · …
User Terbatas commented · … / research-m5 dari limited
You commented · … · Published / research-m5 diubah
You created this · … / You last edited this · …
```

Sidebar: `Assign`, `Attachments`, `Tags` + `research-m5-tl-yipmf`, `Share`, `Last Edited By You`, `Created By You`. Tag
hanya di sidebar; timeline tidak memuat tag.

## 4. Keadaan Karat sekarang

Nyata [K][S]:

- `frappe.desk.form.load.get_docinfo` dan docinfo di `getdoc` (`karat-desk/src/form/docinfo.rs`, M4 S13): 23 key urutan
  upstream, Comment non-`Comment` dibagi tujuh list lewat `get_document_comments` dengan hook Comment, `shared` dari
  `karat_perm::share::get_users`, `assignments`, `versions`, `milestones`, `is_document_followed`, `tags`
  (`has_tags` tanpa cache: setara), `document_email`, `user_info`. Hasil A1/A2 identik dengan oracle.
- `frappe.desk.form.load.get_user_info_for_viewers`, `get_notification_logs` (`karat-desk/src/misc/notification_log.rs`).
- Controller Comment sempit (`karat-doc/src/comment.rs`, status `Internal(InternalInsert)`): `validate` penuh,
  `after_insert`/`on_update` untuk tipe `Attachment`/`Attachment Removed` (menerbitkan `docinfo_update` dengan
  `__unsaved`), no-op untuk tipe di luar `key_map` tanpa mention (feed `Deleted`), selain itu D-4.
- Hook izin: Comment (`karat_perm::hooks::comment`), ToDo dan Notification Log (`hooks::core`).
- `sanitize_html` (`karat_core::html`), `extract_images_from_html` (`karat-doc/src/file/attach.rs`), insert Version
  (`karat-doc/src/version.rs`), `delete_dynamic_links` sebagai job after-commit (`karat-doc/src/delete.rs`, DEV-29),
  `notify_update` (`doc_update` + `list_update`, `lifecycle.rs:465`), realtime room dokumen dan user (M4 S12), antrean
  after-commit `AfterCommit::Job` dan `run_ready`, tugas sesudah respons (`karat_http::spawn_after_response`).

Stub/D-4 [K]:

| Jalur | Respons Karat sekarang | Baris stub |
| --- | --- | --- |
| `add_comment`, `update_comment`, `update_comment_publicity`, `toggle_like`, `add_tag`, `remove_tag`, `get_tags`, `get_tags_list_for_awesomebar`, `get_documents_for_tag`, `get_tagged_docs`, `assign_to.add/remove/close`, `share.add/set_permission/get_users`, `update_follow`, `follow_document`, `get_next`, `get_communications`, `mark_all_as_read` | 501 `NotImplementedError: Karat M1: method <m>` | S-HTTP-02 |
| `POST /api/resource/Comment`, `/ToDo`, `/Tag` | 501 `simpan Comment/ToDo/Tag (controller Python)` | S-DOC-12 |
| `getdoc ToDo` | 501 `getdoc ToDo (onload controller Python)` (cek `track_seen` juga D-4) | S-DOC-12, S-DOC-10 |
| `run_doc_method` `add_comment` | 501 `run_method KT Simple.add_comment` | S-HTTP-21 (a) |
| docinfo dokumen ber-Comment tipe `Comment`, ber-Communication, DocType ber-`track_views`/`track_seen` | 501 | S-DOC-10 |
| insert dengan `follow_created_documents` | 501 | S-DOC-19 |
| `get_list` Tag Link / Document Follow untuk non-Administrator (hook PQC belum di-port) | 501 | S-PERM-01 |
| hapus Comment dari klien (`frappe.client.delete`, `DELETE /api/resource/Comment`) | 501 (Comment `Internal`, `on_trash` di manifest) | S-DOC-12 |

Yang salah: tidak ada perilaku diam yang keliru di area ini; semuanya fail-closed. Catatan kecil: urutan `assignments`
di docinfo Karat memakai `ORDER BY creation DESC` eksplisit, sama dengan urutan default ToDo upstream.

## 5. Kebutuhan M5

### 5.1 Wajib nyata

Acuan: FR-DESK-7 (`SPEC.md:355`), controller M5 (`SPEC.md:411`), acceptance 4 (`SPEC.md:561`), alur Desk acceptance 2
(user baru mendapat assignment/share).

1. Method whitelisted (registri `karat-desk`): `frappe.desk.form.utils.{add_comment, update_comment,
   update_comment_publicity, get_next}`, `frappe.desk.like.toggle_like`, `frappe.desk.doctype.tag.tag.{add_tag,
   add_tags, remove_tag, get_tags, get_tagged_docs, get_documents_for_tag, get_tags_list_for_awesomebar}`,
   `frappe.desk.form.assign_to.{add, add_multiple, remove, remove_multiple, close}`, `frappe.share.{add,
   set_permission, get_users}`, `frappe.desk.form.document_follow.{update_follow, follow_document,
   unfollow_document}`, `frappe.desk.doctype.notification_log.notification_log.{mark_as_read, mark_all_as_read,
   trigger_indicator_hide}`, `frappe.desk.form.load.get_communications`, `frappe.desk.doctype.todo.todo.new_todo`,
   `Document.add_comment` lewat `run_doc_method` (S-HTTP-21 a).
2. Controller penuh: Comment (`Ported`: `validate`, `after_insert`, `on_update`, `on_trash`, `notify_change` semua
   tipe, `update_comment_in_doc`/`remove_comment_from_cache`, `notify_mentions`); ToDo (`Ported`); DocShare (`Ported`);
   Notification Log (`Ported`: `before_insert`, `after_insert` tanpa email karena tanpa Email Account, lihat 5.2);
   Tag, Tag Link, Document Follow, View Log `Plain` (manifest tanpa hook; `TagLink.clear_cache` hanya membuang cache
   `has_tags` yang tidak dimiliki Karat).
3. Hook izin: Tag Link PQC, Document Follow `has_permission` dan PQC (`karat_perm::hooks`, submodul baru `collab`).
4. docinfo: Comment tipe `Comment` dengan `frappe.utils.markdown` (jalur HTML penuh, markdown2 subset, D-4 di luar
   subset), Communication beserta `attachments` JSON, `add_seen`/`add_viewed` di `getdoc` (sesudah respons).
5. Realtime: `docinfo_update` semua `key_map`, `notification` dari Notification Log, `indicator_hide`.
6. Notification Log lewat job `make_notification_logs` (bentuk eksekusi mengikuti keputusan FR-JOB-1, 5.2).
7. `_follow_document` lengkap (dipakai `add_comment`, like, assign, share, insert `follow_created_documents`: hapus
   S-DOC-19).
8. Desk: acceptance 4 lewat E2E (comment, assignment, tag, plus like dan share) untuk Administrator dan user terbatas.

### 5.2 Boleh ditunda

| Bagian | Ke | Jangkar | Alasan |
| --- | --- | --- | --- |
| Email notifikasi (`send_notification_email`), email Document Follow (`send_document_follow_mails`, scheduler) | M6 | `SPEC.md:370` (FR-JOB-4), `SPEC.md:412` (Email Queue, Email Account) | Butuh Email Queue/Account; fixture tanpa Email Account sehingga cabangnya tidak tercapai. Pagar: Email Account outgoing ada -> D-4 di `after_insert` Notification Log |
| `Version.onload` HTML diff (`difflib.HtmlDiff`) untuk perubahan multi-baris/> 80 karakter | M6 | `SPEC.md:412` ("sisanya", S-DOC-12) | Hanya membuka form Version; no-op-nya bisa di-port M5 (Version `Internal(Load)` sempit) |
| `additional_timeline_content` hook app lain | Saat app | D-12 `docs/m1/decisions.md:23` | frappe dan karat_fixtures tanpa hook |
| Mention grup (`data-is-group`, User Group) | M5 bila murah, selain itu M6 | `SPEC.md:412` | Butuh controller User Group; D-4 bila ada `data-is-group="true"` |
| `add_column` saat kolom `_liked_by`/`_user_tags`/`_assign` hilang | M6 | `SPEC.md:358` (FR-DESK-10, DocType lewat Desk) | DocType standar selalu punya kolom; DocType kustom baru M6 |
| DocType virtual (`is_virtual_doctype` di `_comments`) | M7 | `SPEC.md:83` | Virtual DocType ditunda |
| Hook `validate_share` controller DocType inti selain yang di-port | M6 | `SPEC.md:412` | `run_method("validate_share")` pada DocType `Unported` -> D-4 lewat dispatcher |

Keputusan FR-JOB-1 yang memengaruhi topik ini (milik riset `jobs.md`): `enqueue_after_commit` notifikasi dan
`delete_dynamic_links` tetap DEV-29 (sinkron sesudah commit request, deterministik untuk difftest) atau masuk antrean
worker nyata. Rekomendasi topik ini: tetap DEV-29 untuk `make_notification_logs` di M5 (latensi lebih rendah, tidak
terlihat beda selain urutan waktu; difftest menunggu oracle dengan `settle`/`settle_oracle_jobs`), kecuali FR-JOB-1
menetapkan semua `frappe.enqueue` lewat antrean.

### 5.3 Baris stub yang terhapus atau terpecah

- S-DOC-10: dihapus bagian Comment tipe `Comment` (markdown), Communication, `track_views`/`track_seen`. Sisa:
  `additional_timeline_content` -> "Saat app (D-12)"; markdown2 di luar subset (baris baru `S-DESK-NN` M6 atau
  pengecualian, lihat 7.3); judul link dari Single tetap di baris asalnya.
- S-DOC-12: Comment, ToDo, Tag, DocShare keluar dari daftar `Unported`; Notification Log, Tag Link, Document Follow,
  View Log juga. Version `onload` HTML diff tetap (M6).
- S-DOC-19: dihapus (`follow_created_documents` nyata).
- S-HTTP-02: tidak dihapus (masih ada method lain), teks "keluar dari jalur ini" ditambah daftar 5.1 butir 1.
- S-HTTP-21 (a): `add_comment` keluar; `rename` tetap (M7).
- S-PERM-01: Tag Link dan Document Follow masuk daftar port.
- Baris baru yang mungkin: email notifikasi (D-4 bila Email Account outgoing ada, M6 `SPEC.md:412`), markdown2 di luar
  subset (D-4, M6), mention grup (D-4).

### 5.4 Fixture v5

1. Dokumen timeline seed `kt5-timeline-1` (KT Simple) dengan: Comment tipe `Comment` HTML Quill, teks markdown
   (paragraf, emphasis, list, header), `published=1`, komentar milik `user_limited`; Like (`_liked_by` + Comment
   `Like`); ToDo `Closed` dan `Cancelled` di samping `Open`; DocShare `everyone`; Version beberapa perubahan. Untuk
   skenario `read/` tanpa menulis oracle.
2. Communication + Communication Link + File lampiran Communication pada `kt5-timeline-2` (docinfo `communications`,
   `automated_messages`, `get_communications` paging).
3. User baru `user_follow@example.com` (KT User, `document_follow_notify=1`, semua `follow_*_documents=1`,
   `document_follow_frequency=Daily`) untuk jalur follow, karena user fixture tidak boleh diubah di oracle hidup.
4. User dengan Notification Settings `enabled=0` (atau pakai `user_nosettings` untuk cabang "tanpa settings") untuk
   `is_notifications_enabled`.
5. DocType fixture dengan field `assigned_to` (Link User) untuk cabang `set_value(assigned_to)` di assign/remove, dan
   satu DocType fixture tanpa `track_changes` untuk toast follow.
6. Opsional: User Group dengan anggota untuk mention grup.

### 5.5 Kebutuhan harness

- Isolasi: semua skenario tulis memakai dokumen `e2e-${uniq}` bernama hash (M4-D4). Tag master baru wajib bernama
  `e2e-${uniq}-tag` dan dihapus di akhir (Tag `Prompt`, bukan hash: perlu pengecualian aturan nama atau langkah hapus
  eksplisit). `mark_all_as_read` mengubah semua log user: `isolation: reset` atau user khusus.
- Job async oracle: `db_check` ber-`settle` untuk `tabNotification Log`, `tabVersion`, `tabDeleted Document`
  (`settle_oracle_jobs` sudah ada).
- Realtime: langkah `realtime` sudah cukup (`docinfo_update`, `notification`, `expect_none`). `list_update` Comment/ToDo
  tidak dibandingkan (M4-D14).
- Normalisasi: nama comment/ToDo/DocShare hash (`<Hn>`), `creation`/`modified` (`<TSn>`), `date` ToDo = hari ini
  (zona sistem `Asia/Jakarta`); pesan `LinkValidationError` tag ber-koma tidak deterministik (bandingkan `exc_type`
  saja); `user_info` docinfo berurutan `set` Python (sudah ditangani M4 S13).
- 500 tiruan oracle (`add_comment` argumen kurang, mention tanpa `data-id`): aturan H11/E-18 untuk 5xx tiruan dan Error
  Log (S-HTTP-12, topik lain).
- E2E: dua browser (Administrator dan `user_limited`) di oracle dan Karat dua proses (H9), basis
  `e2e/tests/desk-realtime-two.spec.ts`.
- Tidak butuh DDL, multi-proses scheduler, atau backup untuk topik ini.

### 5.6 Errata yang diusulkan

Acceptance 4 (`SPEC.md:561`) "Comment, assignment, dan tag muncul di timeline": upstream tidak pernah menaruh tag di
timeline (tag di sidebar form dan `docinfo.tags`; `add_tag` tidak membuat Comment/Version) [O 3.4]. Usul bunyi errata:
"Comment dan assignment muncul di timeline form; tag muncul di sidebar form (bagian Tags) dan list view", diuji E2E di
oracle dan Karat. Nomor errata ditetapkan rencana M5 (berikutnya sesudah E-21).

## 6. Jebakan, kasus tepi, bug upstream

### 6.1 Bug upstream yang terlihat dan harus ditiru (tanpa sisi keamanan)

| # | Perilaku | Bukti |
| --- | --- | --- |
| T-1 | Unshare DocShare `everyone`: Comment `Unshared` "… un-shared this document with {user sesi}" (`get_fullname(None)`) | [O B28b] |
| T-2 | Teks Shared/Unshared memakai `fullname(DocShare.owner)`, bukan user sesi; owner Comment = user sesi | [S docshare.py 72-93], [O ra2: "User Terbatas shared … with Administrator"] |
| T-3 | Pesan assign `Shared with …`/`Already in …` bukan toast (`alert=True` masuk `str.format`) | [O B18, B23b] |
| T-4 | `toggle_like` `add` selain string `"Yes"` = unlike; `_liked_by` selalu ditulis (`"[]"` walau tadinya NULL) | [O C2L1, C2L3] |
| T-5 | Hapus Comment tipe apa pun menulis `_comments` (NULL menjadi `"[]"`) | [O C2L3, C2C2] |
| T-6 | `assign_to.remove` mengubah ToDo `Closed` menjadi `Cancelled` (filter `status != "Cancelled"`) dan mengirim notifikasi CLOSE | [S assign_to.py 236-250] |
| T-7 | Tag ber-koma: Tag master tercipta lalu 417 `LinkValidationError` dengan nama tag yang tidak deterministik (iterasi `set`), semuanya di-rollback | [O C1T2] |
| T-8 | `add_tag` mengembalikan argumen apa adanya; `_user_tags` menyimpan huruf argumen sedangkan Tag Link.tag dikoreksi ke nama Tag | [O C1T, B13] |
| T-9 | Mention tanpa `data-id` -> 500 `KeyError: 'data-id'`, comment batal | [O C2M] |
| T-10 | `add_comment` mewajibkan `comment_email`/`comment_by` (500 `TypeError` bila kurang) tetapi mengabaikan nilainya | [O B2, B9b] |
| T-11 | `update_comment` bukan pemilik = 403; `update_comment_publicity` bukan pemilik = 417 `ValidationError` | [O B6, B7a] |
| T-12 | Notifikasi assignment/share ke user yang `name`-nya bukan email (Administrator) tidak pernah dibuat: `_get_user_ids` mencocokkan `email IN users` | [O ra2: assign dan share `notify=1` ke Administrator, Notification Log 0] |
| T-13 | Respons assign `get()` dibatasi 5 baris; `remove_multiple` hanya memproses 5 assignment pertama | [S] |
| T-14 | Deskripsi kosong mengubah `args["description"]` di tempat sehingga notifikasi memakai teks "Assignment for …" | [O B19] |
| T-15 | Self-assign tidak membuat notifikasi; close oleh assignee sendiri tidak membuat log (`for_user == from_user`) | [O B17, B21] |
| T-16 | `_assign` kosong ditulis `""`, bukan NULL | [O B22, C3] |
| T-17 | `get_next` tanpa hasil: respons tanpa `message`, hanya `_server_messages` "No further records" | [O A7b] |
| T-18 | `docinfo.user_info` berurutan iterasi `set` Python (acak per proses gunicorn) | [O B30], sudah ditangani M4 |

### 6.2 Bug atau celah yang menyentuh keamanan

| # | Temuan | Usul |
| --- | --- | --- |
| K-1 | `get_tagged_docs(doctype, tag)` hanya mengecek izin tingkat DocType lalu menjalankan `LIKE` mentah atas semua baris: nama dokumen yang ditolak User Permission/`if_owner`/izin per dokumen bocor, dan `tag` adalah pola `LIKE` bebas (`%` = semua dokumen ber-tag). `user_perm` (403 di `getdoc kt4-simple-tag-1`) mendapat `[["kt4-simple-tag-1"],["kt4-simple-tag-2"]]`. [O S1, S1b] | **DEV baru fail-safe** (preseden DEV-25/42/45/46): saring hasil lewat kondisi izin daftar (PQC, User Permission, `if_owner`, share) seperti `frappe.get_list(doctype, filters=[["_user_tags","like",tag]], pluck="name")`, bentuk respons tetap list of list. Beda hanya terlihat untuk user terbatas. Masuk draf GHSA ORCH |
| K-2 | `get_documents_for_tag(tag)` memakai PQC Tag Link yang hanya menyaring DocType yang bisa dibaca: nama **dan judul** (`Tag Link.title`) dokumen yang tidak boleh dibaca bocor. `user_perm` mendapat `kt4-simple-tag-1/2` beserta judul "Tag satu"/"Tag dua". [O S2] | **DEV baru fail-safe**: buang baris yang dokumen rujukannya tidak lolos `has_permission(read)` untuk user sesi (urutan dan bentuk sisa baris tetap). Masuk draf GHSA |
| K-3 | `notify_mentions` tidak mengecek izin baca user yang di-mention: Notification Log berisi judul dan isi comment terkirim ke user tanpa akses | Tiru: tindakan sadar penulis yang berhak baca (setara share); tidak dijadikan DEV. Dicatat di risiko |
| K-4 | `get_tags`/`get_tags_list_for_awesomebar` memperlihatkan semua nama Tag ke semua user (perm Tag `All`) | Tiru (desain upstream) |
| K-5 | `share.get_users` memuat dokumen tanpa cek izin: dokumen tidak ada = 404, ada tetapi tak terbaca = `[]` (oracle keberadaan nama) | Tiru (pola umum Frappe, sama dengan `get_docinfo` M4) |
| K-6 | `assign_to.remove`/`set_status` hanya butuh `read`: pembaca dokumen bisa membatalkan assignment orang lain | Tiru (desain) |
| K-7 | `add_tag`/`remove_tag` menulis `_user_tags` dan Tag master sebelum cek `write` | Aman karena transaksi di-rollback saat 403; Karat wajib menjaga urutan dan rollback yang sama (uji `write/timeline/tag` langkah user_perm) |

### 6.3 Kasus tepi lain

- Comment pada DocType Single: `_comments` tidak ditulis (`issingle`), like memakai `set_single_value`, `_user_tags`
  Single lewat `frappe.db.set_value` ke `tabSingles`. Fixture punya `KT Single V4`; perilaku persis [GV] (tidak diuji di
  oracle hidup karena Single seed tidak boleh berubah).
- `update_comments_in_parent` memotong `_comments` ke 100 entri terakhir dan membuang key selain `name` (entri lama
  berisi teks komentar dari versi lama dibersihkan saat ditulis ulang). `DataTooLongException` bila kolom `_comments`
  terlalu kecil (kolom `Text`, praktis tidak terjadi).
- `extract_images_from_html` di `add_comment`/`update_comment`: data URL rusak menjadi `<img src="#broken-image" alt=…`
  dan File privat baru melewati controller File (`max_attachments` dokumen rujukan berlaku: `kt4-attach-1` penuh 3).
- `notify_mentions` di `on_update` hanya untuk mention baru; `previous_content` dari `get_doc_before_save` (`update_comment`
  memuat ulang dokumen sehingga ada).
- `make_notification_logs` di job: kegagalan job tidak memengaruhi respons request (DEV-29 sudah begitu).
- `getdoc` ToDo/Notification Log: `add_seen` menulis `_seen` **sesudah** respons (dokumen di respons belum memuat user ini);
  dua pembaca bersamaan bisa saling menimpa (read-modify-write upstream, tiru).
- `toggle_like`, `assign_to`, `share` memanggil `_follow_document` yang bisa mengeluarkan toast (`msgprint alert`) di
  respons bila user ber-flag `follow_*` tetapi `document_follow_notify` 0.
- `share.add` dengan `everyone=1` dan `user` diisi: `user` dibuang `validate_user`, pencarian share memakai `everyone`.
- `set_permission` dengan `user` kosong dan `everyone` 0: `get_share_name` memfilter `user = ''` sehingga share
  `everyone` (`user` NULL) maupun share user lain tidak ditemukan [O C3N: None]; `value` truthy lalu `add_docshare`
  dengan user kosong -> share untuk user sesi.
- `get_next` dengan `filters` dict/str JSON dan `sort_field` tidak dikenal (500 SQL). `value` dokumen tidak ada:
  `current_sort_value` None, fallback/IFNULL menentukan hasil [S].
- Tag `" x "`: `validate_name` men-strip nama Tag menjadi `x`, `_user_tags` menyimpan `" x "`, Tag Link `x` [S].
- Comment ber-`reference_doctype` Comment (rantai) dan tanpa rujukan: izin lewat `has_permission` M4; `_comments` tidak
  ditulis bila rujukan kosong.
- `frappe.client.delete` Comment oleh Website Manager juga diizinkan (role perm), tanpa cek owner.

## 7. Usulan desain Rust, difftest, E2E, unit test

### 7.1 Penempatan kode

`karat-doc` (controller, dipakai jalur REST dan method):

- `comment.rs` -> `Ported`: `validate`, `after_insert`, `on_update`, `on_trash`; `notify_change` umum (`key_map` penuh,
  menggantikan `is_attachment_notify`), `update_comment_in_doc`, `remove_comment_from_cache`, `update_comments_in_parent`
  (format `json.dumps` Python `[{"name": "x"}]` lewat `karat_core::html::json_py`), `add_comment` umum (pengganti
  `add_attachment_comment`, tipe bebas). Feed `Deleted` tetap lewat jalur internal.
- `collab/mentions.rs`: `extract_mentions` di atas port BeautifulSoup `html.parser` yang sudah ada
  (`karat-desk/src/www/env.rs` `soup`, M4; usul dipindah ke `karat_core::html::soup` supaya `karat-doc` bisa memakai),
  `notify_mentions`.
- `collab/notification.rs`: `enqueue_create_notification` (menaruh `AfterCommit::Job` bernama
  `frappe.desk.doctype.notification_log.notification_log.make_notification_logs`, atau API antrean FR-JOB-1),
  `make_notification_logs`, `get_title`/`get_title_html`, controller Notification Log (`before_insert`, `after_insert`:
  realtime `notification`, `set_notifications_as_unseen`, pagar D-4 bila ada Email Account outgoing).
- `collab/follow.rs`: `_follow_document`, `_unfollow_document`, `is_document_followed` (pindah dari docinfo), dipakai
  `lifecycle::insert` (hapus S-DOC-19).
- `todo.rs` (`Ported`): `validate`, `on_update`, `on_trash`, `update_in_reference` (`SELECT … FOR UPDATE`), dan helper
  `assign_to` yang dipakai controller lain di M6 (`close_all_assignments`, `clear`).
- `docshare.rs` (`Ported`) dan `share.rs`: `add_docshare`, `set_docshare_permission`, `check_share_permission`,
  `validate_user_access`, `notify_assignment` share (dipakai juga `assign_to`). `karat_perm::share` tetap untuk baca.
- `tags.rs`: `DocTags` (`get_tags`, `add`, `remove`, `remove_all`, `update`, `update_tags`); `delete_tags_for_document`
  sudah ada di `delete.rs`.
- `like.rs`: `toggle_like` inti (dipakai method).
- Registri status: `reg.port("Comment" | "ToDo" | "DocShare" | "Notification Log", …)`, `reg.plain("Tag" | "Tag Link" |
  "Document Follow" | "View Log")`; Version `internal_with(… Load …)` sempit untuk `onload` no-op (opsional).

`karat-desk` (method whitelisted, satu modul per file upstream, registri satu baris per modul seperti M4):

- `timeline/form_utils.rs` (`add_comment`, `update_comment`, `update_comment_publicity`, `get_next`),
  `timeline/assign_to.rs`, `timeline/tag.rs`, `timeline/like.rs`, `timeline/share.rs`, `timeline/follow.rs`,
  `misc/notification_log.rs` (tambah `mark_as_read`, `mark_all_as_read`, `trigger_indicator_hide`),
  `form/docinfo.rs` (markdown, communications, `get_communications`), `form/load.rs` (`add_seen`, `add_viewed` lewat
  `spawn_after_response`), `rest/mod.rs:doc_attr` (`Document.add_comment` whitelisted).
- Typing parameter lewat `MethodSpec`/`Param` yang ada (pesan `FrappeTypeError` pydantic, mis. `publish: bool` =
  `int | bool | float`, `following: bool | str`, `add: str | bool`, `name: str | int`).

`karat-core`: `markdown/` port subset `markdown2` 2.5.5 dengan extras Frappe dan `frappe.utils.markdown` (cabang
`is_html`/penanda, lalu `sanitize_html`). Subset awal: paragraf, `<br>` dua spasi, emphasis/strong `*`/`_` (termasuk quirk
intra-kata), code span, escaping entitas, header ATX dengan `header-ids` (slug markdown2), list `-`/`*`/`1.`, indented code,
fenced code (`highlightjs-lang`), tautan inline (+ `rel` dari nh3), tab ke kolom 4, normalisasi `\r\n`. Detektor sintaks di
luar subset (tabel, blockquote multi-baris, HTML blok campuran, footnote, link referensi, setext header, hr, nested list)
-> D-4 dengan baris stub baru. Korpus golden dari oracle (fungsi murni, dijalankan di bench console tanpa DB) disimpan di
`crates/karat-core/tests/data/markdown2_corpus.jsonl` (pola `format_oracle`), notice markdown2 (MIT) di
`THIRD_PARTY_NOTICES.md` menurut ADR 0006 opsi B.

`karat-perm`: submodul `hooks::collab` (Tag Link PQC, Document Follow `has_permission` + PQC), satu baris `SUBMODULES`.

### 7.2 Skenario difftest

Semua `milestone: M5`. Isolasi `shared` kecuali disebut; dokumen `e2e-${uniq}` hash, Tag `e2e-${uniq}-tag` dihapus di akhir.

| File | Isi singkat | Isolasi |
| --- | --- | --- |
| `read/timeline/tags.yaml` | `get_tags` (txt kosong, beda huruf), awesomebar, `get_documents_for_tag`, `get_tagged_docs` untuk Administrator, user_limited, user_perm (langkah user_perm ber-`deviation` K-1/K-2), 403 DocType tak terbaca | shared |
| `read/timeline/share_get_users.yaml` | `share.get_users` Admin/limited/user_perm, dokumen tidak ada (404) | shared |
| `read/timeline/get_next.yaml` | `prev` 0/1, `sort_order`, `sort_field` name/creation/field Data, filter list/dict/JSON, ujung "No further records", user_perm, `sort_field` tak dikenal (500 tiruan) | shared |
| `read/timeline/docinfo_comments.yaml` | `getdoc`/`get_docinfo` dokumen fixture v5 ber-Comment HTML/markdown/published, Like, ToDo Closed/Cancelled, share everyone; Admin, limited, user_perm 403 | shared |
| `read/timeline/communications.yaml` | docinfo `communications`/`automated_messages` dan `get_communications` (`start`, `limit`) dokumen fixture v5 | shared |
| `write/timeline/comment.yaml` | `add_comment` HTML/teks/markdown/`<script>`, argumen klien diabaikan, `update_comment` pemilik/bukan, publicity (bool, `abc`), GET 403, argumen kurang 500, tanpa read 403; `db_check` `tabComment`, `tabVersion`, `_comments` | shared |
| `write/timeline/comment_delete.yaml` | `frappe.client.delete` dan `DELETE /api/resource/Comment` Admin (202, `_comments`, Deleted Document `settle`) dan limited (403) | shared |
| `write/timeline/comment_mention.yaml` | mention user_limited (Notification Log Mention `settle`), mention ulang di `update_comment` (hanya baru), mention user_disabled (tanpa log), tanpa `data-id` (500) | shared |
| `write/timeline/comment_image.yaml` | `add_comment` dengan data URL (File privat + Comment Attachment), data URL rusak | shared |
| `write/timeline/like.yaml` | Yes, Yes lagi, No, No tanpa like (`"[]"`), `add=1`, user_perm 403; `_liked_by`, Comment Like, Deleted Document | shared |
| `write/timeline/tag.yaml` | tag ada, tag baru (Tag master), beda huruf add/remove, `add_tags` dua dokumen, user_perm 403 + rollback, `<` di nama (417), tag ber-koma (417, banding `exc_type`) | shared |
| `write/timeline/assign.yaml` | add self, duplikat, user lain (Notification Log `settle`), deskripsi kosong/`<p></p>`, `priority`/`date`, priority tidak sah (417), close bukan assignee (417), close assignee, remove, remove tanpa ToDo, remove ToDo Closed (T-6), `_assign` | shared |
| `write/timeline/assign_share.yaml` | assign ke user tanpa read (DocShare + pesan), assign oleh user tanpa hak share (403), assign ke Administrator oleh limited (tanpa notifikasi, T-12) | shared |
| `write/timeline/assign_bulk.yaml` | `add_multiple`, `remove_multiple` | shared |
| `write/timeline/share.yaml` | add notify, set_permission write 0, read 0 (hapus), read 0 tanpa share, everyone add/hapus (T-1), tanpa user, submit oleh limited (403) dan Admin (417 not submittable), tanpa hak share (403), Version DocShare | shared |
| `write/timeline/follow.yaml` | Admin can't follow, follow not enabled, DocType tanpa `track_changes`, unfollow tanpa follow; dengan fixture v5 `user_follow`: follow/unfollow, `follow_commented/liked/assigned/shared/created_documents` | shared (v5) |
| `write/timeline/todo_rest.yaml` | POST/PUT/DELETE ToDo lewat REST, Comment Assigned/Assignment Completed, `_assign`, Version, feed Deleted; `getdoc` ToDo limited dan Admin dengan `_seen` (`db_check` `settle`) | shared |
| `write/timeline/notification_read.yaml` | `mark_as_read`, `mark_all_as_read`, `trigger_indicator_hide` (realtime `indicator_hide`) | reset |
| `write/timeline/delete_cascade.yaml` | hapus dokumen ber-timeline: ToDo, DocShare, Comment, Notification Log, Document Follow, Tag Link hilang (`settle`) | shared |
| `desk/realtime/timeline_events.yaml` | dari `timeline_rt`: comment add/update/delete, like add/delete, assign/unassign (`docinfo_update`), notification ke assignee, tag dan share tanpa event | shared |
| `desk/timeline_form.yaml` | urutan request Desk 2.1 untuk dokumen ber-timeline (getdoc lengkap, `get_docinfo` QUERY sesudah share) Admin dan limited | shared |
| `desk/todo_form.yaml` | `getdoc` ToDo milik limited (docinfo, `_seen`) | shared |

Total 22 skenario (5 `read/`, 14 `write/`, 3 `desk/`).

### 7.3 E2E Playwright

- `e2e/tests/desk-timeline.spec.ts` (`@M5`, acceptance 4): Administrator membuka dokumen `e2e-` di KT Simple, menulis
  komentar lewat kotak komentar (muncul di timeline tanpa reload), mengedit komentar, like, assign ke user_limited lewat
  dialog (avatar sidebar + baris timeline), menambah tag (pill di sidebar, kolom tag di list view), share ke user_perm
  (sidebar Share), lalu memeriksa teks timeline. Juga jalan di `TARGET=oracle`.
- `e2e/tests/desk-timeline-two.spec.ts` (`@M5`, H9 dua proses): browser B user_limited di proses lain melihat komentar
  dan assignment Administrator muncul lewat realtime, bel notifikasi bertambah, membuka notifikasi ke dokumen,
  menandai selesai (`assign_to.close`), mark all as read.
- `e2e/tests/desk-user-limited.spec.ts` (tambahan): user terbatas berkomentar dan mention, tidak bisa menghapus komentar
  (tombol Delete tersembunyi/403).

### 7.4 Unit test

- markdown: korpus golden (>= 150 kasus dari oracle, termasuk kasus 2.5), detektor D-4, cabang `is_html`/penanda.
- `extract_mentions`: kelas berganda, tag non-span, `data-is-group`, tanpa `data-id` (galat setara `KeyError`), HTML rusak.
- `_comments`: tambah tanpa duplikat, potong 100, buang key lama, Single dilewati.
- `DocTags`: split/strip/unique, remove tak peka huruf, string kosong, koma.
- ToDo `validate`: empat teks pesan, perubahan status; `update_in_reference` urutan dibalik dan `""`.
- `notify_assignment`/share/mention: teks subjek, `<div>` deskripsi, kondisi keluar (self, nonaktif, everyone, notify 0).
- `_get_user_ids` (pencocokan email), `make_notification_logs` (self, Alert).
- `get_next`: arah kondisi untuk empat kombinasi `prev`/`sort_order`, fallback per fieldtype.
- DocShare `cascade_permissions_downwards`, `set_docshare_permission` (read 0 mengenolkan semua, hapus bila nol).
- Uji integrasi DB (`KARAT_TEST_SITES`): alur assign -> ToDo -> Comment -> `_assign` -> notifikasi job dalam satu
  transaksi Karat, dan rollback `add_tag` saat 403.

## 8. Perkiraan ukuran dan urutan kerja

| Bagian | Produksi (baris) | Uji (baris) |
| --- | --- | --- |
| Controller Comment penuh + mentions + `_comments` | 450 | 300 |
| ToDo + assign_to (method dan helper) | 650 | 350 |
| DocShare + share (method) | 450 | 250 |
| Notification Log + enqueue + mark read | 300 | 200 |
| Tag/Tag Link/DocTags + method tag | 400 | 250 |
| Like | 120 | 80 |
| Document Follow + `follow_created_documents` | 220 | 120 |
| `get_next` | 160 | 120 |
| docinfo (markdown, communications, `get_communications`) + `add_seen`/`add_viewed` | 250 | 150 |
| markdown2 subset (`karat-core`) | 800 | 400 + korpus |
| Hook izin `collab` | 150 | 100 |
| Version `onload` no-op (opsional) | 40 | 30 |
| **Total** | **~4.000** | **~2.350** (+ skenario YAML ~2.200, E2E ~450) |

Jumlah skenario: 22 difftest, 2 spec E2E baru + 1 tambahan. Fixture v5: 2 dokumen timeline, 1 user, 1 DocType ber-
`assigned_to`. Perkiraan waktu dari laju M4 (`docs/m4/report.md` 3.1: produksi naik ±37.000 baris dalam 6,34 H, jadi
±5.800 baris produksi per H termasuk uji, review, dan CI): ±0,7 H untuk kode, ±1,0-1,5 H termasuk skenario, E2E,
fixture v5, dan perbaikan review. Bisa dibagi dua jalur paralel (A: Comment, markdown, mentions, docinfo; B: ToDo,
assign, share, notifikasi, tag, like, follow) dengan file bersama hanya registri status controller dan registri
method.

Urutan kerja yang diusulkan:

1. Fondasi (blokir yang lain): pindah `soup` ke `karat_core::html`, `collab/notification.rs` (bentuk job sesuai
   keputusan FR-JOB-1), `collab/follow.rs`, hook izin `collab`, status registri controller.
2. Comment penuh + `add_comment`/`update_comment`/publicity + hapus Comment + `desk/realtime/timeline_events` bagian
   comment; markdown2 subset dan docinfo comments berjalan paralel (korpus diambil sekali dari oracle).
3. ToDo + assign_to + DocShare + share (saling bergantung: assign membuat share) + notifikasi.
4. Tag + like + `get_next` + `get_communications` + `add_seen`/`add_viewed` + mark read.
5. Fixture v5 (dokumen timeline, Communication, user follow) lalu skenario `read/timeline/*` dan follow.
6. E2E acceptance 4 (oracle dulu, lalu Karat dua proses), errata acceptance 4, pembaruan `docs/stubs.md`
   (S-DOC-10/12/19, S-HTTP-02/21, S-PERM-01), `docs/deviations.md` (DEV K-1, K-2), `docs/upstream-map.md`, CHANGELOG.

## 9. Pertanyaan terbuka dan catatan pembersihan

Pertanyaan untuk rencana/user:

1. K-1 dan K-2 (kebocoran tag): DEV fail-safe (usul) atau tiru? Preseden Gate 2 memilih fail-safe untuk bug keamanan.
2. Errata acceptance 4 (tag di sidebar, bukan timeline): diterima?
3. Notifikasi lewat job: tetap DEV-29 (sinkron sesudah commit) atau worker nyata FR-JOB-1? Topik ini tidak menentukan
   desain antrean; cukup satu titik `enqueue_create_notification`.
4. Cakupan markdown2: subset + D-4 (usul) atau port penuh? Desk tidak pernah memicu markdown2.
5. Fixture v5 butuh user baru `user_follow@example.com` (dibuat orchestrator di jendela gerbang/rebuild fixture, bukan
   di oracle hidup).
6. Q2 (pilot) tetap default: semua uji memakai DocType fixture generik (`SPEC.md:705`).

Pembersihan riset (13 Des 2026):

- Oracle: semua dokumen `research-m5-*` (KT Simple, KT Restricted, ToDo) dan jejaknya (Comment feed `Deleted`, Deleted
  Document, Version, Tag `research-m5-tl-yipmf`, Notification Log) dihapus; pengecekan akhir tidak menemukan sisa.
  Percobaan pertama juga sudah dibersihkan (dicek ulang: tidak ada Comment/ToDo/DocShare/Tag Link/Tag/KT Simple
  `research-m5-*`). Catatan: ada dua Comment feed `Deleted` untuk Error Log (`mog00vjom7` 16:17, `2sggd5co8s` 22:06)
  yang tidak bisa dipastikan berasal dari riset ini; yang pertama mungkin dari Error Log yang dibuat oracle saat probe
  B9b (500) lalu dihapus pihak lain. Tidak disentuh.
- Bench console hanya dipakai baca atau dalam transaksi yang di-rollback (`C1END None None None`); tidak ada DDL, User,
  Role, System Settings, scheduler, atau backup yang disentuh.
- Karat pribadi: proses `karat serve` port 18791 dimatikan (termasuk satu proses sisa percobaan pertama yang masih
  memegang port itu), `DROP DATABASE karat_m5r1`, `DROP USER karat_m5r1`, `var/sites-karat_m5r1` dihapus,
  `flush_karat_redis karat_m5r1` (11 kunci), binary salinan di scratch dihapus. Sesi oracle ber-cookie di-logout;
  permintaan ber-token tidak membuat sesi.
