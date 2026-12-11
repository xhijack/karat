# Riset M4: form dan list untuk user terbatas, Link, aksi list (FR-DESK-3, FR-DESK-4, FR-DESK-5)

Catatan riset perencanaan M4, 11 Desember 2026, HEAD `2db826c`. Oracle v16.63.1 + `karat_fixtures` fixture v3
(`http://oracle.localhost:8020`), Karat pribadi DB `karat_m4r3` port 18393 (sudah dibongkar).

Penanda bukti dipakai di seluruh dokumen:

- **[O]** diverifikasi ke oracle hidup (curl dengan token API, rekaman Playwright Desk sebagai `user_limited`,
  socket.io lewat Playwright, MariaDB, atau `bench console` di dalam transaksi yang di-rollback).
- **[K]** diverifikasi ke Karat pribadi HEAD `2db826c`.
- **[S]** hanya dari membaca source `reference/frappe` (belum dicoba ke oracle).

## Ringkasan temuan

1. **Semua method Link baru belum ada di Karat** [K]: `frappe.desk.search.search_link`, `search_widget`,
   `get_link_title`, `frappe.client.validate_link_and_fetch`, `frappe.desk.listview.get_group_by_count`,
   `set_list_settings`, `frappe.desk.reportview.get_sidebar_stats`, `get_stats`, `save_report`, `delete_report`,
   `export_query`, `frappe.desk.doctype.bulk_update.bulk_update.submit_cancel_or_update_docs`, dan
   `frappe.desk.form.linked_with.get_submitted_linked_docs` dijawab 501 `Karat M1: method ...` (jalur S-HTTP-02).
2. **v16 tidak punya `frappe.client.validate_link`** [O][S]. Desk memakai `frappe.client.validate_link_and_fetch`
   (`client.py:435-535`, method GET atau QUERY). Lampiran B SPEC (`SPEC.md:750`) dan FR-DESK-5 (`SPEC.md:353`) menyebut
   nama lama; oracle menjawab nama lama 417 `Failed to get method for command frappe.client.validate_link ...`, dan
   Karat sudah sama [K]. Ini kandidat errata (E-16), bukan stub.
3. **Report Builder (`/desk/<dt>/view/report`) selalu mengirim `with_link_titles=1`** [O] (`report_view.js:134`).
   Respons oracle selalu memuat `_link_titles` (minimal `{}`) **sebelum** `message` bila ada baris. Karat menjawab D-4
   untuk setiap Report View yang berisi baris (STUB S-QUERY-03, `reportview.rs:1004`) [K]. Report View Karat
   sekarang gagal total, termasuk untuk Administrator.
4. **Tombol Cancel di form selalu memanggil `get_submitted_linked_docs` dulu** [O] (`form.js:1027-1056`). Karat 501
   [K], jadi alur Cancel Desk gagal walau `frappe.desk.form.save.cancel` sudah nyata sejak M3.
5. **Desk user terbatas di Karat terhalang boot**: `/desk` untuk `user_limited` 501 (`guard stub boot S-BOOT-01..16`,
   rekaman Administrator) [K]. Semua E2E list/form/link sebagai user terbatas bergantung pada port boot (topik lain,
   FR-DESK-1/2/6). Urutan kerja M4 harus menaruh boot user non-Administrator sebelum E2E bagian ini.
6. **Form dokumen ber-Comment tidak bisa dibuka di Karat**: `getdoc` D-4 (`docinfo.comments berisi baris`, STUB
   S-DOC-10) untuk dokumen yang punya baris `tabComment` apa pun, termasuk tipe `Shared` dan `Attachment` [K]. Oracle
   mengembalikan `comments: []` dan `share_logs: [...]` untuk `kto-admin-4` sebagai `user_limited` [O]. Upload
   lampiran (acceptance M4) membuat Comment `Attachment` (`file.py:1024-1038`) [S], jadi tanpa pecahan S-DOC-10 form
   tidak bisa dibuka ulang setelah upload.
7. **`DocType`, `Role`, `Country`, `Gender`, `Role Profile`, `Salutation`, `Workflow State` ber-`translated_doctype`**
   [O]. `search_link` untuk DocType ini menempuh jalur Python (ambil semua baris, saring regex, urutkan, potong
   halaman). Link ke `DocType` (mis. `KT Types.ref_doctype`, opsi Dynamic Link) memakai jalur ini dan selalu
   `ignore_permissions` (`search.py:324`), jadi user terbatas bisa mencari semua DocType [O].
8. **`search_widget` punya bug yang terlihat**: needle `LOCATE` untuk `_relevance` adalah teks yang sudah di-escape
   MySQLdb (`it\'s`, `a\\b`, `q\"t`), sehingga relevansi tidak pernah cocok untuk teks berkutip atau ber-backslash
   [O]. Relevansi juga hanya mengurutkan di SQL; hasil satu halaman diurutkan ulang di Python (`relevance_sorter`) [O].
9. **`get_group_by_count` tidak deterministik untuk hitungan seri** [O]: `order_by="count desc"` tanpa pemutus;
   urutan `KT Types.ref_simple` beda antara Administrator dan `user_limited`. Skenario wajib `unordered`.
10. **Aksi list memakai jalur yang belum ada di Karat**: bulk Submit/Cancel (`submit_cancel_or_update_docs`,
    `< 20` sinkron, `20..500` enqueue, `> 500` 417) [O], hapus massal `delete_items` > 10 (body `{}`, job RQ menghapus
    urut `sorted(reverse=True)`, event realtime `progress`, `list_update`, `msgprint`) [O].
11. **Save Report butuh controller Report (M6 menurut `SPEC.md:412`)**. `user_limited` melihat menu "Save As" di
    Report View tetapi jawabannya `PermissionError` 403 "You don't have permission to create Report records." [O].
    Administrator menyimpan Report Builder lewat `report.save(ignore_permissions=True)` (controller Report:
    `validate`, `before_insert`, `on_update`, `clear_cache` menghapus `bootinfo`) [S]. Perlu keputusan (bagian 5.6).
12. Aset `/assets/frappe/node_modules/ace-builds/src-min-noconflict/ace.js` 404 di Karat, 200 di oracle [O][K]:
    form KT Validate (field Markdown Editor) memuat ace. Ini temuan lintas topik (FR-API-6), dicatat di sini karena
    memunculkan error console di E2E form.

## 1. Sumber upstream

Semua path relatif ke `reference/frappe/frappe/`.

| Path | Fungsi (baris) | Dipakai untuk |
| --- | --- | --- |
| `desk/search.py` | `PAGE_LENGTH_FOR_LINK_VALIDATION` (20), `sanitize_searchfield` (23-28), `search_link` (38-73), `get_image_field` (76-90), `add_images` (93-110), `make_dict_from_filter_list` (113-122), `search_widget` (125-348), `page_translated` (351-356), `validate_ignore_user_permissions` (359-469), `can_fill_form` (472-479), `get_std_fields_list` (482-497), `build_for_autosuggest` (500-530), `relevance_sorter` (541-544), `filter_translated` (547-557), `get_link_title` (671-684) | FR-DESK-5 |
| `client.py` | `validate_link_and_fetch` (435-535), `get_value` (121-172, sudah di-port M2) | FR-DESK-5 |
| `__init__.py` | `validate_and_sanitize_search_inputs` (1575-1590), `override_whitelisted_method` (1593-1596) | query kustom |
| `core/doctype/user/user.py` | `user_query` (1454-1485) | `standard_queries` User |
| `hooks.py` | `standard_queries` (219), `permission_query_conditions` Contact/Address/Comment (152-154), `has_permission` (182-184) | hook |
| `utils/caching.py` | `http_cache` (212-252) | `Cache-Control` `search_link` |
| `desk/listview.py` | `get_list_settings` (14-19), `set_list_settings` (22-31), `get_group_by_count` (34-102) | FR-DESK-4 |
| `desk/doctype/list_view_settings/list_view_settings.py` | `save_listview_settings` (34-55), `set_listview_fields` (58-67) | List Settings (System Manager) |
| `desk/reportview.py` | `get` (30-46), `send_compressed_link_titles` (49-60), `get_count` (78-121), `save_report` (395-433), `delete_report` (436-455), `export_query` (458-492), `_export_query` (510-619), `get_field_info` (679-757), `parse_field` (780-800), `delete_items` (804-816), `delete_bulk` (819-859), `get_sidebar_stats` (862-877), `get_stats` (880-935), `scrub_user_tags` (993-1009) | FR-DESK-4 |
| `desk/link_title.py` | `get_link_title_field` (13-25), `get_link_titles` (28-42), `send_link_titles` (45-50), `get_report_link_titles` (53-65), `get_link_names_by_doctype` (68-90) | `_link_titles` |
| `desk/utils.py` | `pop_csv_params` (83-93), `get_csv_bytes` (96-113), `provide_binary_file` (127-133) | export |
| `utils/response.py` | `as_binary` (168-175) | respons biner |
| `core/doctype/access_log/access_log.py` | `make_access_log` (49-77) | efek samping export |
| `core/doctype/report/report.py` | `validate` (60-92), `before_insert` (94-95), `on_update` (97-98), `clear_cache` (118-124), `set_doctype_roles` (141-146) | Save Report |
| `desk/doctype/bulk_update/bulk_update.py` | `submit_cancel_or_update_docs` (51-77), `_bulk_action` (80-142) | aksi list |
| `utils/error.py` | `log_error` (37-95) | kegagalan bulk |
| `realtime/__init__.py` | `publish_progress` (19-28), `publish_realtime` (31-91) | event aksi list |
| `desk/form/linked_with.py` | `get_submitted_linked_docs` (20-54), `collect_cancellation_blockers` (57-76), `SubmittableDocumentTree` (78-201), `get_references_across_doctypes` (238-) | Cancel form |
| `desk/form/save.py` | `savedocs` (16-55), `cancel` (58-80) | FR-DESK-3 (port M3) |
| `desk/form/load.py` | `getdoc` (23-59), `get_docinfo` (93-138), `add_comments` (141-175) | docinfo minimal |
| `core/doctype/comment/comment.py` | `has_permission` (134-160), `get_permission_query_conditions` (163-178), `get_document_comments` (181-219) | S-PERM-01 Comment |
| `contacts/address_and_contact.py` | `has_permission` (71-89), `get_permission_query_conditions_for_contact/address` (92-97), `get_permission_query_conditions` (100-120), `get_permitted_and_not_permitted_links` (123-139) | S-PERM-01 Contact/Address |
| `core/doctype/file/file.py` | `after_insert` (148), `create_attachment_record` (1024-1032), `add_comment_in_reference_doc` (1034-) | Comment `Attachment` |
| `public/js/frappe/form/controls/link.js` | `get_search_args` (440-460), `on_input` (462-540), `validate` (913-920), `validate_link_and_fetch` (927-1010) | urutan request Link |
| `public/js/frappe/db.js` | `get_count` (120-135), `get_link_options` (154-170) | |
| `public/js/frappe/list/base_list.js` | `user_setting_fields` (727-728), `render_non_standard_fields_filter` (859-900), `setup_non_standard_items_dropdown` (904-935), `get_stats` (1025-1046), `get_group_by_count` (1077-1100) | sidebar group-by |
| `public/js/frappe/list/list_view.js` | `get_fields` (403-411), `make_group_by_fields_modal` (2958-2990), `get_actions_menu_items` (3107-3380) | aksi list |
| `public/js/frappe/list/bulk_operations.js` | `delete` (205-245), `submit_or_cancel` (298-337), `edit` (338-), `export` (515-527) | aksi list |
| `public/js/frappe/views/reports/report_view.js` | `with_link_titles` (134), `save_report` (1429-1485), export (1787) | Report Builder |
| `public/js/frappe/form/form.js` | `savecancel` (1027-1056) | Cancel form |

## 2. Perilaku presisi

### 2.1 Urutan request Desk sebagai `user_limited` [O]

Direkam dengan Playwright (Chromium headless, `oracle.localhost:8020`), 11 Desember 2026. Request notifikasi dan
`get_session_default_values` yang menyertai setiap navigasi dihilangkan. Semua request membawa `Accept:
application/json`, `X-Frappe-CSRF-Token`, `X-Frappe-CMD: ""`, `X-Requested-With: XMLHttpRequest`, dan untuk method
yang terkait DocType `X-Frappe-Doctype: <DocType url-encoded>`. Body QUERY/POST `application/x-www-form-urlencoded`.

| Langkah | Method | Path (`/api/method/...`) | Catatan |
| --- | --- | --- | --- |
| List KT Simple | GET | `frappe.desk.form.load.getdoctype?doctype=KT Simple&with_parent=1` | |
| | GET | `frappe.desk.listview.get_list_settings?doctype=KT Simple` | `{}` (tidak ada List View Settings) |
| | GET | `frappe.desk.reportview.get_list` (List Filter, `or_filters` `for_user`) | sama dengan HAR M1 |
| | QUERY | `frappe.desk.reportview.get` (`view=List`, `with_comment_count=1`, `page_length=20`) | 43 baris + dokumen riset lain |
| | QUERY | `frappe.model.utils.user_settings.save` ×0..2 | tergantung setelan yang sudah ada |
| | GET | `frappe.desk.reportview.get_count?...&distinct=false&limit=1001` | |
| Report View KT Validate | GET | `getdoctype`, lalu `get_list_settings` **dua kali** | |
| | QUERY | `frappe.desk.reportview.get` dengan `view=Report&with_comment_count=1&with_link_titles=1` | respons `_link_titles` |
| | QUERY | `user_settings.save` ×4 dan `get_count` ×2 | setelan `Report.fields`, `order_by`, `add_totals_row` |
| Route DocType tanpa izin (`/desk/user-permission`) | GET | `frappe.desk.desk_page.getpage?name=user-permission` | 403 `No permission for Page` (Desk memperlakukan route sebagai Page karena DocType tidak ada di `can_read` boot) |
| Form baru KT Validate | GET | `getdoctype`, `getdoc?name=new` | `getdoc` "new" → `{"message":[]}` |
| | QUERY | `frappe.client.validate_link_and_fetch` (`kt_simple` default `kt-simple-seed-2`, `fields_to_fetch=["title","status","notes","notes"]`) | fetch_from saat form dibuat |
| Fokus Link `titled` (kosong) | GET | `frappe.desk.search.search_link?txt=&doctype=KT Titled&ignore_user_permissions=0&reference_doctype=KT Validate&page_length=10&link_fieldname=titled` | `Cache-Control: private,max-age=60,stale-while-revalidate=300` |
| Ketik "Two" | QUERY | `search_link` body `txt=Two&...` | `no-store` |
| Pilih opsi | GET | `validate_link_and_fetch?...&docname=kt-titled-2&fields_to_fetch=[]` | GET karena tanpa fetch |
| Ganti `kt_simple` ke "seed-3" | QUERY | `search_link` | lalu QUERY `validate_link_and_fetch` dengan `fields_to_fetch` |
| Save | POST | `frappe.desk.form.save.savedocs` `action=Save` | `docs[0].localname` = nama lokal |
| Submit (Ctrl+S, dialog konfirmasi) | POST | `savedocs` `action=Submit` | |
| Update (ubah `remarks` allow_on_submit) | POST | `savedocs` `action=Update` | body membawa `__unsaved: 1` |
| Cancel (tombol, konfirmasi) | POST | `frappe.desk.form.linked_with.get_submitted_linked_docs` (`ignore_doctypes_on_cancel_all=[]`) | **wajib sebelum cancel** |
| | POST | `frappe.desk.form.save.cancel` (`doctype`, `name`) | |
| | GET | `frappe.client.is_document_amended` | `Cache-Control: private,max-age=600` |
| Amend | POST | `frappe.client.is_document_amended` (POST, tanpa cache) lalu `savedocs` `action=Save` dengan `amended_from` | nama `<asal>-1` |
| Bulk Submit dari list | POST | `frappe.desk.doctype.bulk_update.bulk_update.submit_cancel_or_update_docs` `doctype`, `action=submit`, `docnames=[...]`, `task_id=<5 char acak>` | lalu QUERY `reportview.get` refresh |
| Bulk Cancel | POST | sama, `action=cancel` | |
| Bulk Delete | POST | `frappe.desk.reportview.delete_items` `items=[...]`, `doctype` | lalu refresh |

Grup-by sidebar (`get_group_by_count`) dan tag (`get_sidebar_stats`) **tidak** dipanggil saat list dibuka
[O]: v16 hanya merender tombol group-by bila setelan user `group_by_fields` berisi (`base_list.js:727-728`, diisi
modal `list_view.js:2958-2990`). Setelah dikonfigurasi, membuka dropdown mengirim `QUERY get_group_by_count`
(`base_list.js:1092`) atau `GET get_sidebar_stats` untuk `tags` (`base_list.js:1029`) [S].

### 2.2 `search_link` dan `search_widget`

Langkah `search_link(doctype, txt, query=None, filters=None, page_length=10, searchfield=None,
reference_doctype=None, ignore_user_permissions=False, *, link_fieldname, start=0, include_image=False,
keep_order=False)` (`search.py:38-73`):

1. Validasi tipe pydantic (`typing_validations`): `page_length="abc"` atau `start="abc"` → 417 `FrappeTypeError`
   "Argument 'page_length' in 'frappe.desk.search.search_link' should be of type 'int' but got 'str' instead." [O].
2. `txt.strip()` [O: `"  Alpha "` sama dengan `"Alpha"`], `cint(start)`, `sbool(keep_order)`, lalu `search_widget`.
3. `search_widget` (`search.py:125-348`):
   1. `ignore_user_permissions` truthy:
      - tanpa `reference_doctype` atau `link_fieldname`: dicatat logger, flag dibuang (hasil tetap dibatasi User
        Permission) [O];
      - dengan keduanya: `validate_ignore_user_permissions(reference_doctype, link_fieldname, doctype)`
        (`search.py:359-469`). `can_fill_form` false (tidak punya create/write di form atau induknya) → False tanpa
        error [O: KT Tree `parent_kt_tree`, `user_perm` hanya read → hasil tetap `tree-a-1..3`]. Field tidak ada → 417
        `Field <code>nope</code> not found in <strong>KT Parent</strong>` [O]. Field tanpa `ignore_user_permissions` →
        417 "The field <strong>KT Simple</strong> in <strong>KT Parent</strong> does not allow ignoring user
        permissions" [O]. Bila lolos: `searchfield` dan `filter_fields` dikosongkan.
   2. `page_length <= 0` → 25.000 [O: `page_length=0` mengembalikan semua 9 `kt-m2-00*`]. `start` negatif → 500
      `TypeError: Offset must be a non-negative integer` (pypika) [O].
   3. `filters` str → `json.loads` (bukan `frappe.parse_json`): teks bukan JSON → 500 `JSONDecodeError` [O].
   4. `sanitize_searchfield`: `SPECIAL_CHAR_PATTERN` cocok → 417 `DataError` "Invalid Search Field ti tle" [O].
      Kosong → `"name"`.
   5. `query` kosong dan DocType ada di hook `standard_queries` → pakai entri terakhir (frappe: `User` →
      `frappe.core.doctype.user.user.user_query`) [O].
   6. Cabang `query`: `override_whitelisted_method`, `is_whitelisted(frappe.get_attr(query))`, lalu
      `frappe.call(query, doctype, txt, searchfield, start, page_length, filters, as_dict=..., reference_doctype=...,
      ignore_user_permissions=..., link_fieldname=...)`. `PermissionError`/`AppNotInstalledError`/`ImportError` di luar
      developer mode → `respond_as_web_page("Invalid Method", "Method not found", 404)` dan `return []`; respons akhir
      **HTML** 404 dengan `Cache-Control: private,max-age=60,stale-while-revalidate=300` karena `http_cache` tetap
      berjalan setelah `return []` [O: `query=frappe.nope.fn`]. Method whitelisted yang signature-nya tidak cocok →
      error method itu (`frappe.client.get_list` → 417 `FrappeTypeError` `group_by`; `frappe.desk.reportview.get_stats`
      → 500 `TypeError ... takes from 2 to 3 positional arguments but 6 were given`) [O]. Untuk DocType
      `translated_doctype`, query dipanggil dengan `txt=""`, `start=0`, `page_length=25000`, lalu `page_translated`.
   7. Tanpa query: `meta = get_meta(doctype)`. DocType tak dikenal: Administrator 404 `DocType KT Nope not found`,
      user lain 403 "... does not have doctype access via role permission for document <strong>DocType</strong>"
      (`handle_does_not_exist_error`, sudah ada di pipeline Karat) [O].
   8. `filters` dict: key `include_disabled` dibuang (nilai `== 1` → sertakan yang disabled), lalu `make_filter_tuple`
      per key menjadi list 4 elemen. Filter list bersarang dipakai apa adanya [O]; list datar `["status","=","Open"]`
      → 403 `PermissionError` "Invalid field format for SELECT: =. Field names must be simple, backticked,
      table-qualified, aliased, or '*'." [O].
   9. `txt` truthy: `or_filters` = `[doctype, f, "like", "%txt%"]` untuk `name`, `title_field`, lalu
      `meta.get_search_fields()` (yang memuat ulang `title_field` dan `name`), hanya field bertipe
      Autocomplete/Data/Text/Small Text/Long Text/Link/Select/Read Only/Text Editor (atau `name`), dan **tidak** untuk
      DocType `translated_doctype`. Duplikat dibiarkan: KT Simple menghasilkan `name, title, title, status, name` [O].
   10. Tanpa `include_disabled`: field `enabled` Check → `enabled = 1`; field `disabled` Check → `disabled != 1`
       (SQL `` `disabled`<>1 ``) [O: KT Disable hanya `kt-disable-1`].
   11. `fields = get_std_fields_list(meta, searchfield)` = `name`, `title_field`, `searchfield` (bila belum ada),
       `search_fields` (urutan, tanpa duplikat); `filter_fields` (JSON) digabung lewat `set` (urutan tidak stabil);
       `show_title_field_in_link` + `title_field` → sisipkan `"<title_field> as label"` di posisi 1.
   12. `order_by = f"idx desc, {get_order_by(doctype, meta)}, `tab{doctype}`.`name` asc"`.
   13. `add_relevance = bool(txt) and not for_link_validation and not translated_doctype`: tambah field
       `IFNULL(1/NULLIF(LOCATE(<needle>,`name`),0),-9999) _relevance` dan `_relevance desc` di depan `order_by`.
       `<needle>` = `frappe.db.escape(txt.replace("%","").replace("@",""))` dengan kutip luar dibuang parser fungsi
       qb, jadi escape MySQLdb tetap ada (bagian 6, jebakan 1) [O].
   14. `frappe.get_list(doctype, filters, fields, or_filters, limit_start, limit_page_length, order_by,
       ignore_permissions=(doctype == "DocType"), ignore_user_permissions, reference_doctype, as_list=not as_dict,
       strict=False)`. Untuk `translated_doctype`: `limit_start=0`, `limit_page_length=None`.
   15. Bukan `for_link_validation`: `translated_doctype` → `page_translated` (saring `re.search(re.escape(txt)+".*",
       text, re.I)` atas setiap nilai baris dan terjemahannya, urutkan `relevance_sorter`, potong `[start:
       start+page_length]`) [O: `Role` "user" halaman 1 `Accounts User, Desk User, Flow User`, `start=2` `Flow User,
       Inbox User, KT User`]; selain itu, bila `keep_order` palsu, `sorted(values, key=relevance_sorter)` = (bukan
       prefiks casefold pada `name`/`_(name)`, lalu `_(name)`). Lalu buang kolom terakhir `_relevance`.
4. `build_for_autosuggest(results, doctype)` (`search.py:500-530`):
   - `show_title_field_in_link`: baris `[name, label, ...]`; panjang 1 diduplikasi; `label = item[1]`; `item[1] =
     item[0]`; bila `item[2] == label` dihapus; `{"value": name, "description": to_string(item[1:]), "label": label}`
     (`label` hanya bila truthy). KT Titled: `{"value":"kt-titled-2","description":"kt-titled-2","label":"Titled
     Two"}` [O].
   - selain itu `{"value": item[0], "description": to_string(item[1:]), "label": item[0]}`.
   - `to_string` = `", ".join(unique(cstr(part) for part in parts if part))`: nilai falsy (None, `""`, `0`) dibuang,
     duplikat dibuang, angka lewat `cstr` (`-5` → `"-5"`) [O: `searchfield=qty` → `"Xi, -5, Closed"`].
5. `include_image` truthy: `add_images` menambah `image` dari `get_list` terpisah; `None` bila user hanya punya
   `select` [S]. Tidak ada DocType KT ber-`image_field`; inti: Contact, Print Format, Print Style, User [O].
6. `@http_cache(max_age=60, stale_while_revalidate=300)`: header `Cache-Control: private,max-age=60,
   stale-while-revalidate=300` hanya bila method request **GET**, path memuat `frappe.desk.search.search_link`, dan
   fungsi selesai tanpa exception [O: QUERY dan POST `no-store`; error `no-store`].

`user_query` (`user.py:1454-1485`, dekorator `validate_and_sanitize_search_inputs`): DocType tidak ada → `[]`;
`enabled=1`, `docstatus<2`; `or_filters` `searchfield like %txt%` plus `first_name/middle_name/last_name` bila
`"name" in searchfield`; `filters` truthy → `user_type != "Website User"` kecuali `ignore_user_type` dan session
System User; `order_by="name asc"`. Hook `permission_query_conditions` User menambah `` `tabUser`.name not in
('Guest', 'Administrator') `` OR dokumen sendiri [O]. Tanpa filter, **Website User ikut** (`user_website@example.com`
muncul di Link User `user_limited`) [O].

Varian user [O]:

| Permintaan | Administrator | `user_limited` | `user_perm` |
| --- | --- | --- | --- |
| KT Simple `txt=""` | semua (urut idx/creation, 10 teratas, diurut ulang nama) | semua | `kt-m2-002`, `kt-simple-seed-1` |
| KT Simple `txt=""` + `reference_doctype=KT Parent` | semua | semua | + `kt-simple-seed-3` (`applicable_for` KT Parent) |
| Role `txt=""` | - | 10 role (Desk User punya `select`) | sama |
| Currency `txt=usd` | - | `USD` (`select`) | sama |
| DocType `txt="KT Ti"` | - | `KT Titled` (selalu `ignore_permissions`) | sama |
| KT Child (child table) | - | 403 "Insufficient Permission for <strong>KT Child</strong>" | sama |
| KT Single | - | 500 `MySQLdb.ProgrammingError: ('DocType', 'KT Single')` (`get_table_columns`) | sama |

### 2.3 `validate_link_and_fetch`

`@frappe.whitelist(methods=["GET", "QUERY"])` (`client.py:435-535`); POST → 403 `PermissionError` "Not permitted"
[O]. Argumen tambahan masuk `**search_args` lalu `frappe.call(search_widget, ...)`, yang membuang key tak dikenal
(`foo=1` diabaikan) [O].

1. `docname` falsy → 417 `ValidationError` "Document Name must not be empty" [O].
2. `fields_to_fetch = parse_json(...)`; `can_cache = not fields_to_fetch and request.method == "GET"`.
3. `search_widget(..., as_dict=False, page_length=25000, txt=docname, for_link_validation=True)`: filter tambahan
   `[doctype, "name", "=", txt]`, filter `disabled`/`enabled`, User Permission, `reference_doctype`, dan `query`
   kustom (`User` → `user_query`) tetap berlaku. Kosong → `{}` [O: KT Disable `kt-disable-2` → `{}`, User
   `Administrator` → `{}`, `user_perm` `kt-simple-seed-2` → `{}`, filter `{"status":"Closed"}` → `{}`].
4. `frappe.db.get_value(doctype, docname, ["name"] (+ "parenttype" bila child), as_dict=True)` → nama dengan huruf
   sebenarnya [O: `KT-SIMPLE-SEED-1` → `{"name":"kt-simple-seed-1"}`].
5. Nama tidak ada di hasil search (dan hasil < 25000) → `{}`.
6. Tanpa `fields_to_fetch`: `Cache-Control: private,max-age=1800,stale-while-revalidate=7200` bila `can_cache`
   [O]; kembalikan `{"name": ...}`.
7. Dengan `fields_to_fetch`: `values.update(get_value(doctype, fields, docname, parent=parenttype))` (port M2).
   Field tak dikenal → 417 `DataError` "Field not permitted in query: nope" [O]. `PermissionError` (user hanya
   `select`) → `clear_last_message` lalu msgprint oranye "You need <strong>Read</strong> permission to fetch values
   from <strong>Currency</strong> <strong>USD</strong>" judul "Cannot Fetch Values", respons 200 `{"message":
   {"name":"USD"}, "_server_messages": ...}` [O]. Field ganda di `fields_to_fetch` (`notes` dua kali) menjadi satu
   key [O].

### 2.4 `get_link_title`

`search.py:671-684` [O]: `show_title_field_in_link` → `get_lazy_doc`, cek `title_field` di `get_permitted_fields`
dan `has_permission(..., "select", doc)` → kembalikan judul; dokumen tidak ada → `clear_last_message`, kembalikan
`docname`. `KT Titled kt-titled-1` → `"Titled One"` (`user_limited`); `KT Types ktt-001` → `"Types 001"`
(`user_perm`).

### 2.5 Report View: `reportview.get` dengan `with_link_titles` [O]

`get()` (`reportview.py:30-46`) memanggil `send_compressed_link_titles` bila `with_link_titles` truthy dan hasil
`compress` berupa dict (ada baris):

1. Kolom dipasangkan dengan `get_field_info(args.fields, doctype)` (`reportview.py:679-757`): label, `fieldtype`,
   `options`, `ignore_user_permissions` per field (termasuk field child `tabKT Validate Row.simple`).
2. `get_report_link_titles(columns, rows)`: nilai Link per `(options, ignore_user_permissions)` dalam urutan
   kemunculan; `get_link_title_field(dt)` hanya bila `show_title_field_in_link` dan `title_field`, user punya
   `select`, dan `title_field` termasuk `get_permitted_fields(..., ignore_virtual=True)`; judul diambil
   `frappe.get_list(dt, filters={"name": ("in", batch)}, fields=["name", title_field], limit=len(batch),
   ignore_user_permissions=...)` per 500 nama, jadi urutan key mengikuti urutan bawaan DocType target (KT Titled
   `creation desc`: `kt-titled-2` sebelum `kt-titled-1`).
3. `frappe.local.response["_link_titles"]` diisi sebelum handler menulis `message`, jadi key `_link_titles` muncul
   **sebelum** `message`. Tanpa kolom Link ber-judul tetap `"_link_titles": {}`. Hasil kosong: hanya
   `{"message": []}`.

`get_count` (`reportview.py:78-121`), `get_list_settings`, `user_settings.save/get`, dan `reportview.get_list` sudah
di-port M1/M2 dan cocok dengan rekaman.

### 2.6 `get_group_by_count` [O]

`listview.py:34-102`, `@frappe.whitelist()` (Desk memakai QUERY):

1. `current_filters = parse_json(...)`.
2. `field == "assigned_to"`: `ToDo` join `User` (`user_type = "System User"`, `status != "Cancelled"`),
   `reference_name IN (subquery get_query(doctype, filters, fields=["name"], ignore_permissions=False))`, group by
   `allocated_to`, `count desc`, limit 50. ToDo tidak dicek permission, hanya subquery dokumen. Snapshot: `[]`.
3. Field tidak ada di meta dan bukan default field → 500 `ValueError: Field does not belong to doctype`.
4. `frappe.get_list(doctype, filters, group_by=field, fields=[{"COUNT":"*","as":"count"}, f"{field} as name"],
   order_by="count desc", limit=1000)`; potong 50 (owner: session user dipindah ke depan bila indeksnya truthy).
5. Field Link ke DocType `show_title_field_in_link`: `item.title = frappe.get_value(options, name, title_field)`
   tanpa cek permission. Bentuk: `{"count":1,"name":"kt-titled-1","title":"Titled One"}`; `NULL` dan `""` menjadi
   grup terpisah (`{"count":7,"name":null}`, `{"count":8,"name":""}`).

### 2.7 `get_sidebar_stats` dan `get_stats` [O]

`reportview.py:862-935`: DocType virtual → `controller.get_stats`; selain itu `get_stats(stats, doctype, filters)`:
kolom yang tidak ada di tabel dilewati; `get_list(fields=[column, {"COUNT":"*"}], filters=[*filters, [column, "!=",
""]], group_by=column, as_list=True, distinct=1)`; `_user_tags` → `scrub_user_tags` + `["No Tags", n]`. Snapshot
tanpa tag: `{"message":{"stats":{"_user_tags":[["No Tags",45]]}}}` (`user_limited`), `[["No Tags",2]]`
(`user_perm`).

### 2.8 Report Builder: simpan, hapus, export

- `save_report(name, doctype, report_settings)` (POST/PUT): Report ada → harus `is_standard="No"`, tipe
  `Report Builder`, pemilik atau `write`; tidak ada → butuh `create` Report dan `read` DocType; `group_by` dict
  divalidasi `_validate_group_by_args` (`DataError` "Invalid aggregate function: None" [O]); `report.save(
  ignore_permissions=True)`; msgprint alert hijau "Report <strong>x</strong> saved"; kembalikan nama.
  `user_limited`: `PermissionError` "You don't have permission to create Report records." [O]. Administrator:
  berhasil (diuji di `bench console` lalu di-rollback) [O].
- `delete_report(name)` (POST/DELETE): `frappe.get_doc("Report", name)` dulu: tidak ada → `DoesNotExistError`
  "Report research-m4-nope not found" [O].
- `export_query()` (GET/QUERY/POST): form params seperti `get`, `limit_page_length=None`, `as_list=True`,
  `csv_delimiter/csv_quoting/csv_decimal_sep`, `with_link_titles` dibuang; `export_in_background` → enqueue job +
  email (M6); `owner` selalu ditambahkan sebagai kolom terakhir ("Created By"); **`make_access_log` (deferred insert
  Access Log) dijalankan sebelum cek `can_export`**; tanpa `export` → `PermissionError` "You are not allowed to export
  KT Owned doctype" [O]. CSV: header `"Sr","ID","Title",...` dengan `QUOTE_NONNUMERIC`, baris `\r\n`, `None` → `""`,
  totals row "Total" bila `add_totals_row == "1"`, desimal `,` dengan `csv_decimal_sep` (angka menjadi teks
  berkutip) [O]. Respons `as_binary`: `application/octet-stream`, `Content-Disposition: attachment;
  filename="KT Simple.csv"` [S]. Excel: `make_xlsx` openpyxl [S].

### 2.9 Aksi list

`delete_items()` (`reportview.py:804-816`) [O]:

- `items = sorted(json.loads(form_dict.items), reverse=True)` lalu `len > 10` → `frappe.enqueue(
  "frappe.desk.reportview.delete_bulk", doctype=doctype, items=items)` dan `return None`: body `{}` tanpa `message`.
  Worker menghapus satu per satu sebagai user yang meng-enqueue, urut `reverse`, commit per item; event realtime per
  item: `progress` `{"description": <nama>, "progress": [i, n], "title": "Deleting KT Simple"}` ke room user
  (karena `len >= 5`) lalu `list_update` `{"doctype","name","user"}` ke room DocType; akhirnya `msgprint`
  `{"as_table": false, "message": "Deleted 11 records from KT Simple doctype", "title": "Bulk Operation Successful"}`
  (`realtime=True`, room user). Bingkai socket.io: `42/oracle.localhost,["progress",{...}]`.
- `<= 10`: sinkron, respons `{"message": []}` (daftar gagal); msgprint sukses dikirim lewat realtime, tidak masuk
  `_server_messages` [O: 3 item KT Ref Doc]. Bagian ini sudah di-port M3.
- Desk (`bulk_operations.js:205-245`) menganggap `message` bukan array sebagai "di-enqueue".

`submit_cancel_or_update_docs(doctype, docnames, action="submit", data=None, task_id=None)` (POST saja; GET → 403
"Not permitted") [O]:

- `< 20` nama: `_bulk_action` sinkron, kembalikan daftar gagal (`{"message": []}` bila semua sukses).
- `20..500`: msgprint alert "Bulk operation is enqueued in background." lalu enqueue (queue `short`, timeout 1000);
  respons `{"_server_messages": "[...alert:1...]"}` tanpa `message` [O: 20× `ktv-seed-2`, tanpa perubahan data].
- `> 500`: 417 `ValidationError` "Bulk operations only support up to 500 documents." judul "Too Many Documents" [O].
- `_bulk_action`: `frappe.get_doc(doctype, docname)` **di luar** `try` → nama tidak ada membatalkan request dengan
  404 `DoesNotExistError` setelah dokumen sebelumnya sudah di-commit [O untuk 404, S untuk commit parsial]. Per
  dokumen: `submit` hanya draft (`queue_in_background` → `queue_submission`), `cancel` hanya submitted, `update`
  bukan cancelled (`child_table_updates` lalu `doc.update(data)`, `doc.save()`), aksi lain/status tidak cocok →
  masuk `failed` tanpa error [O: `submit_noop` dan submit dokumen submitted → nama kembali di daftar]. Exception →
  `frappe.log_error("Bulk action failed")` (insert Error Log), `failed`, `rollback`. Setiap dokumen: `commit` lalu
  `publish_progress(percent, title, description, task_id)` ke room `task_progress:<task_id>`.

### 2.10 Form untuk user terbatas

- `getdoc`/`getdoctype`/`savedocs`/`cancel`/`discard` sudah di-port M2/M3. `getdoctype` tidak memeriksa permission
  (`User Permission` 200 untuk `user_limited`) [O]. `getdoc` tanpa izin baca: 403 `PermissionError`,
  `_server_messages` "Not allowed for KT Simple: kt-simple-seed-2", `_error_message` "You need the 'read' permission
  on <strong>KT Simple</strong> kt-simple-seed-2 to perform this action." [O].
- `savedocs` Save/Submit/Update/Cancel oleh `user_limited` pada KT Validate dan KT Ref Doc lulus di oracle [O] dan di
  Karat (curl) [K]. `docinfo.permissions` KT Ref Doc untuk `user_limited`: `read/write/create/delete/submit/cancel/
  amend/print/email/report/export/share = 1`, `select/import = 0` [O].
- Respons cancel memuat Time apa adanya dari DB: `"start_time": "9:38:55"` (str `timedelta`), sedangkan Save/Submit
  `"09:38:55"`; amend menyalin `"9:38:55"` [O].
- `get_submitted_linked_docs(doctype, name, ignore_doctypes_on_cancel_all)`: `has_permission(doctype, doc=name,
  throw=True)`, telusuri dokumen submitted yang merujuk (link, child table, dynamic link) di antara DocType
  submittable, maksimal `MAX_LINKED_DOCUMENTS_LISTED`; respons `{"docs": [...], "count": n, "truncated": false}`
  [O: `{"docs":[],"count":0,"truncated":false}`]. Bila `docs` berisi, Desk menampilkan dialog "Cancel All" yang
  memanggil `cancel_all_linked_docs` [S].
- Docinfo minimal: `add_comments` membagi Comment per tipe (`comments` hanya tipe `Comment` dengan `markdown()`,
  `share_logs` Shared/Unshared, `attachment_logs` Attachment/Attachment Removed, `info_logs` Info/Edit/Label,
  `assignment_logs`, `like_logs`, `workflow_logs`); `get_document_comments` menyaring tipe lewat hook `has_permission`
  Comment (izin baca dokumen rujukan). `kto-admin-4` sebagai `user_limited`: `comments: []`, `share_logs:
  [{"name":"24i5nlp3il","creation":"2026-12-01 16:00:11.000011","content":"Administrator shared this document with
  User Terbatas","owner":"Administrator","comment_type":"Shared","published":0}]` [O].

### 2.11 Efek samping

| Aksi | DB | Redis | Disk / realtime |
| --- | --- | --- | --- |
| `search_link`, `validate_link_and_fetch`, `get_group_by_count`, `get_sidebar_stats`, `get_link_title` | tidak ada (`read_only` tidak dideklarasikan, tetapi tidak menulis) | cache meta/permission | - |
| `reportview.get` Report View | tidak ada | `_user_settings` lewat `user_settings.save` terpisah | - |
| `export_query` | Access Log lewat `deferred_insert` (Redis list `insert_queue_for_Access Log`, dibuang job scheduler) | ya | - |
| `save_report` | `tabReport` + `tabHas Role` (`set_doctype_roles`), `bootinfo` dihapus, sidebar terhitung di-invalidasi | ya | export file hanya standar + developer mode |
| `delete_items` | per item: hapus dokumen, Deleted Document, Comment feed bila ada, link dinamis (after-commit) | antrean RQ bila > 10 | `progress`, `list_update`, `msgprint` |
| `submit_cancel_or_update_docs` | per dokumen: commit; gagal: Error Log | antrean RQ bila 20..500 | `progress` ke `task_progress:<task_id>` |

## 3. Contoh nyata oracle

Cookie, CSRF, token, dan `__frappe_exc_id` disamarkan; `exc` (traceback) dipotong.

```http
GET /api/method/frappe.desk.search.search_link?txt=&doctype=KT%20Titled&ignore_user_permissions=0&reference_doctype=KT%20Validate&page_length=10&link_fieldname=titled
Host: oracle.localhost:8020
X-Frappe-CSRF-Token: <REDACTED>
X-Frappe-Doctype: KT%20Titled

200 Cache-Control: private,max-age=60,stale-while-revalidate=300
{"message":[{"value":"kt-titled-1","description":"kt-titled-1","label":"Titled One"},{"value":"kt-titled-2","description":"kt-titled-2","label":"Titled Two"},{"value":"kt-titled-3","description":"kt-titled-3","label":"Titled Three"}]}
```

```http
QUERY /api/method/frappe.desk.search.search_link
Content-Type: application/x-www-form-urlencoded; charset=UTF-8

txt=KTS-0000&doctype=KT+Submittable&ignore_user_permissions=0&reference_doctype=KT+Ref+Doc&page_length=10&link_fieldname=ref_sub

200 Cache-Control: no-store,no-cache,must-revalidate,max-age=0
{"message":[{"value":"KTS-00001","description":"KTS draft 1","label":"KTS-00001"}, ... ,{"value":"KTS-00007-1","description":"KTS amended","label":"KTS-00007-1"}]}
```

SQL yang dijalankan oracle (ditangkap `bench console`, `frappe.db.sql` dibungkus, sebagai `user_limited`) [O]:

```sql
SELECT `name`,`title`,`status`,IFNULL(1/NULLIF(LOCATE(%(param1)s,`name`),0),-9999) `_relevance` FROM `tabKT Simple`
WHERE `name` LIKE %(param2)s OR `title` LIKE %(param3)s OR `title` LIKE %(param4)s OR `status` LIKE %(param5)s
OR `name` LIKE %(param6)s ORDER BY `_relevance` DESC,`idx` DESC,`creation` DESC,`name` ASC LIMIT 2
-- param1 'Alpha'; param2..6 '%Alpha%'
-- txt "it's" -> param1 "it\\'s" (backslash literal); txt 'a\b' -> 'a\\\\b'; txt '50%@x' -> '50x'

SELECT `name`,`title` `label`,`title`,IFNULL(1/NULLIF(LOCATE(%(param1)s,`name`),0),-9999) `_relevance`
FROM `tabKT Titled` WHERE `name` LIKE %(param2)s OR `title` LIKE %(param3)s OR `title` LIKE %(param4)s
OR `name` LIKE %(param5)s ORDER BY `_relevance` DESC,`idx` DESC,`creation` DESC,`name` ASC LIMIT 10

-- user_perm, txt kosong (tanpa _relevance), didahului SELECT share_name FROM tabDocShare ...
SELECT `name`,`title`,`status` FROM `tabKT Simple` WHERE IFNULL(`name`,%(param1)s)=%(param2)s
OR `name` IN (%(param3)s,%(param4)s) ORDER BY `idx` DESC,`creation` DESC,`name` ASC LIMIT 10

SELECT `name`,`title` FROM `tabKT Disable` WHERE `disabled`<>1 ORDER BY `idx` DESC,`creation` DESC,`name` ASC LIMIT 10

-- user_query (standard_queries User), user_limited, txt "perm"
SELECT `name`,`full_name` FROM `tabUser` WHERE `enabled`=1 AND IFNULL(`docstatus`,0)<2 AND (`name` LIKE %(param1)s
OR `first_name` LIKE %(param2)s OR `middle_name` LIKE %(param3)s OR `last_name` LIKE %(param4)s)
AND ((((`tabUser`.name not in ('Guest', 'Administrator')))) OR (`name` IN (%(param5)s))) ORDER BY `name` ASC LIMIT 10
```

```http
QUERY /api/method/frappe.client.validate_link_and_fetch
txt=kt-simple-seed-2&doctype=KT+Simple&ignore_user_permissions=0&reference_doctype=KT+Validate&page_length=10&link_fieldname=kt_simple&docname=kt-simple-seed-2&fields_to_fetch=%5B%22title%22%2C%22status%22%2C%22notes%22%2C%22notes%22%5D

200 {"message":{"name":"kt-simple-seed-2","title":"Beta","status":"Open","notes":null}}

GET /api/method/frappe.client.validate_link_and_fetch?doctype=KT%20Simple&docname=KT-SIMPLE-SEED-1   (token user_limited)
200 Cache-Control: private,max-age=1800,stale-while-revalidate=7200
{"message":{"name":"kt-simple-seed-1"}}

GET ...validate_link_and_fetch?doctype=Currency&docname=USD&fields_to_fetch=%5B%22symbol%22%5D   (user_limited, Currency hanya select)
200 {"message":{"name":"USD"},"_server_messages":"[\"{\\\"message\\\":\\\"You need <strong>Read</strong> permission to fetch values from <strong>Currency</strong> <strong>USD</strong>\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Cannot Fetch Values\\\",\\\"indicator\\\":\\\"orange\\\"}\"]"}
```

```http
QUERY /api/method/frappe.desk.reportview.get     (Report View, user_limited)
doctype=KT Validate&fields=["`tabKT Validate`.`name`","`tabKT Validate`.`docstatus`","`tabKT Validate`.`title`"]&filters=[]&order_by=`tabKT Validate`.`creation` desc&start=0&page_length=20&view=Report&with_comment_count=1&with_link_titles=1

200 {"_link_titles":{},"message":{"keys":["name","docstatus","title","_comment_count"],"values":[["ktv-seed-2",1,"Validate submitted 1",0],["ktv-seed-1",0,"Validate draft 1",0]],"user_info":{}}}

POST /api/method/frappe.desk.reportview.get   (fields name, titled, kt_simple, `tabKT Validate Row`.`simple`; with_link_titles=1)
200 {"_link_titles":{"KT Titled::kt-titled-2":"Titled Two","KT Titled::kt-titled-1":"Titled One"},"message":{"keys":["name","titled","kt_simple","simple"],"values":[["ktv-seed-2","kt-titled-2","kt-simple-seed-2","kt-simple-seed-2"],["ktv-seed-1","kt-titled-1","kt-m2-003","kt-simple-seed-1"],["ktv-seed-1","kt-titled-1","kt-m2-003","kt-simple-seed-3"]],"user_info":{}}}
(user_perm: {"message":[]})
```

```http
GET /api/method/frappe.desk.listview.get_group_by_count?doctype=KT%20Validate&current_filters=%5B%5D&field=titled
200 {"message":[{"count":1,"name":"kt-titled-1","title":"Titled One"},{"count":1,"name":"kt-titled-2","title":"Titled Two"}]}
GET ...get_group_by_count?doctype=KT%20Simple&current_filters=%5B%5B%22KT%20Simple%22%2C%22qty%22%2C%22%3E%22%2C0%5D%5D&field=status
200 {"message":[{"count":12,"name":"Open"},{"count":8,"name":""},{"count":7,"name":null},{"count":7,"name":"Closed"}]}
GET ...field=nope   -> 500 {"exception":"ValueError: Field does not belong to doctype","exc_type":"ValueError",...}
GET /api/method/frappe.desk.reportview.get_sidebar_stats?stats=%5B%22_user_tags%22%5D&doctype=KT%20Simple&filters=%5B%5D
200 {"message":{"stats":{"_user_tags":[["No Tags",45]]}}}
```

```http
POST /api/method/frappe.desk.doctype.bulk_update.bulk_update.submit_cancel_or_update_docs
doctype=KT Ref Doc&action=submit&docnames=["o68gehi85v","o2vsendbqg"]&task_id=0anoa
200 {"message":[]}

POST ... doctype=KT Validate&docnames=["ktv-seed-2"]&action=submit       -> 200 {"message":["ktv-seed-2"]}
POST ... docnames=["research-m4-nope"]                                    -> 404 {"exc_type":"DoesNotExistError","_server_messages":"[... KT Validate research-m4-nope not found ...]"}
POST ... 20 nama                                                          -> 200 {"_server_messages":"[\"{\\\"message\\\":\\\"Bulk operation is enqueued in background.\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"alert\\\":1}\"]"}
POST ... 501 nama                                                         -> 417 ValidationError "Bulk operations only support up to 500 documents."

POST /api/method/frappe.desk.reportview.delete_items
items=["o68gehi85v","o2vsendbqg","mqtok5qusa"]&doctype=KT Ref Doc        -> 200 {"message":[]}
items=[11 nama KT Simple]&doctype=KT Simple                              -> 200 {}
socket.io (room user:user_limited@example.com dan doctype:KT Simple):
42/oracle.localhost,["progress",{"description":"qgoo13oc08","progress":[1,11],"title":"Deleting KT Simple"}]
42/oracle.localhost,["list_update",{"doctype":"KT Simple","name":"qgoo13oc08","user":"user_limited@example.com"}]
... (11 pasang, urut nama menurun)
42/oracle.localhost,["msgprint",{"as_table":false,"message":"Deleted 11 records from KT Simple doctype","title":"Bulk Operation Successful"}]
```

```text
bench console (user_limited, transaksi di-rollback; make_access_log ditambal pencatat):
save_report(name="research-m4-report", doctype="KT Simple", ...) -> PermissionError "You don't have permission to create Report records."
set_list_settings(doctype="KT Simple", values='{"disable_count":1}') -> PermissionError; msgprint "User <strong>user_limited@example.com</strong> does not have doctype access via role permission for document <strong>List View Settings</strong>"
export_query (CSV, KT Simple kt-simple-seed-%) -> type=binary, filename "KT Simple.csv",
  b'"Sr","ID","Title","Qty","Rate","Posting Date","Created By"\r\n1,"kt-simple-seed-1","Alpha",1,1000.5,"","Administrator"\r\n...'
export_query KT Owned -> PermissionError "You are not allowed to export KT Owned doctype" (access log tetap dicatat)
```

## 4. Keadaan Karat sekarang

Diuji ke Karat pribadi `karat_m4r3` (snapshot v3) dengan curl dan rekaman Playwright yang sama sebagai Administrator
(boot `user_limited` D-4) [K].

| Area | Status | Bukti / stub |
| --- | --- | --- |
| `getdoctype`, `getdoc`, `savedocs` (Save/Submit/Update/Cancel), `form.save.cancel`, `discard`, `is_document_amended` | nyata | M2/M3; alur curl `user_limited` KT Validate lulus [K] |
| `reportview.get`/`get_list`/`get_count`, `get_list_settings`, `user_settings.get/save` | nyata | M1/M2 (`reportview.rs`, `listview.rs`, `user_settings.rs`) |
| `reportview.get` dengan `with_link_titles` + baris | D-4 | S-QUERY-03 (`reportview.rs:1004`); Report View Administrator 501 [K] |
| `reportview` cabang lain (virtual, ekspresi SQL, doctype/field bukan str, `_assign`, Decimal, `parenttype`) | D-4 | S-QUERY-03; `update` key bukan str S-QUERY-09 |
| `delete_items` <= 10 | nyata | M3 (`delete_items.rs`) |
| `delete_items` > 10 dan input eksotis | D-4 | S-DESK-01 |
| `search_link`, `search_widget`, `get_link_title`, `validate_link_and_fetch` | D-4 (tak terdaftar) | S-HTTP-02; Desk form KT Validate 501 saat dibuka (fetch `kt_simple`) dan saat mengetik Link [K] |
| `get_group_by_count`, `set_list_settings`, `get_sidebar_stats`, `get_stats` | D-4 (tak terdaftar) | S-HTTP-02 |
| `save_report`, `delete_report`, `export_query` | D-4 (tak terdaftar) | S-HTTP-02 |
| `submit_cancel_or_update_docs` | D-4 (tak terdaftar) | S-HTTP-02 |
| `get_submitted_linked_docs`, `cancel_all_linked_docs` | D-4 (tak terdaftar) | S-HTTP-02; tombol Cancel form 501 [K] |
| `frappe.client.validate_link` (nama lama) | sama dengan oracle | 417 heuristik modul (S-HTTP-02) [K] |
| `getdoc` dokumen ber-Comment | D-4 | S-DOC-10 (`docinfo.rs:162-172`) [K: `kto-admin-4` 501] |
| Hook permission Comment, Contact, Address | D-4 | S-PERM-01 |
| Realtime `progress`/`list_update`/`msgprint` | dibuang | S-DOC-09, S-RT-01 |
| Respons biner (`frappe.response.type = "binary"`) | tidak ada | `karat-http/src/response.rs` tanpa jalur biner |
| `/desk` untuk user selain Administrator | D-4 | S-BOOT-01..16 guard (topik boot) |
| `/assets/frappe/node_modules/ace-builds/...` | 404 | `scripts/karat-env.sh` mengecualikan `frappe/node_modules` (topik aset, FR-API-6) |

Yang salah (bukan stub): tidak ada perilaku nyata yang berbeda dari oracle ditemukan di area ini; semua selisih jatuh
ke D-4. Mesin query (`karat_db::query`) sudah mendukung semua bentuk yang dipakai bagian ini: fungsi `LOCATE`,
`NULLIF`, `IFNULL`, operator `DIV` (`functions.rs:82,102,122`), `reference_doctype`, `ignore_user_permissions`,
`strict`, `pluck`, `group_by` dengan `COUNT`, dan join `link_field.title_field` (`dynamic.rs`).

## 5. Kebutuhan M4

### 5.1 Wajib nyata

| # | Kebutuhan | Acuan |
| --- | --- | --- |
| W1 | `search_link` + `search_widget` penuh untuk DocType non-virtual: jalur SQL, jalur `translated_doctype` (`page_translated`, terjemahan identitas untuk `en`), `include_disabled`, `enabled`/`disabled`, `show_title_field_in_link`, `reference_doctype`, `ignore_user_permissions` (+ `validate_ignore_user_permissions`, `can_fill_form` dengan `get_parent_doctypes`), `page_length <= 0`, `include_image`/`add_images`, `keep_order`, `http_cache`, error tipe 417 | FR-DESK-5 `SPEC.md:353`; acceptance 1 "Link autocomplete jalan" `SPEC.md:546` |
| W2 | Registri query kustom Rust + `user_query` (hook `standard_queries` dari manifest), `validate_and_sanitize_search_inputs`, `override_whitelisted_method`; query whitelisted lain yang tidak terdaftar → D-4 (stub baru, bagian 5.3) | FR-DESK-5 |
| W3 | `validate_link_and_fetch` (GET/QUERY, cache 1800/7200, msgprint "Cannot Fetch Values") dan `get_link_title` | FR-DESK-5 (nama v16, errata E-16 diusulkan) |
| W4 | `send_compressed_link_titles` + modul `link_title` (`get_link_title_field`, `get_link_titles` per 500, `get_report_link_titles`), urutan key `_link_titles` sebelum `message` | FR-DESK-4 Report Builder `SPEC.md:352`; S-QUERY-03 |
| W5 | `get_group_by_count` (termasuk `assigned_to` ToDo join User, owner reorder, judul Link) dan `get_sidebar_stats`/`get_stats` (+ `scrub_user_tags`) | FR-DESK-4 "hitungan group-by di sidebar" |
| W6 | `set_list_settings` (permission nyata; List View Settings controller `pass`) | FR-DESK-4 "list settings" |
| W7 | `export_query` CSV + jalur respons biner `karat-http` (`as_binary`, `Content-Disposition` dengan `unicode-escape`), `make_access_log` lewat `deferred_insert` (S-MISC-04 sudah ada), urutan access log sebelum `can_export` | FR-DESK-4 Report Builder (menu Export tampil untuk `user_limited`) |
| W8 | `save_report`/`delete_report` jalur permission (PermissionError, DoesNotExist, `is_standard`, `report_type`) nyata; jalur tulis lihat 5.6 K-1 | FR-DESK-4 |
| W9 | `submit_cancel_or_update_docs` (< 20 sinkron, 20..500 job, > 500 417, `get_doc` di luar `try`, commit per dokumen, `publish_progress` ke `task_progress:<task_id>`) | FR-DESK-3/4 aksi list Desk; acceptance 1 "submit dan cancel" bila lewat list |
| W10 | `delete_items` > 10 lewat job after-commit (perluasan DEV-29), event `progress`/`list_update`/`msgprint` (butuh FR-RT) | S-DESK-01 (M4), FR-RT `SPEC.md:372-379` |
| W11 | `get_submitted_linked_docs` (`SubmittableDocumentTree`, `get_references_across_doctypes`, batas `MAX_LINKED_DOCUMENTS_LISTED`, `truncated`), dan `cancel_all_linked_docs` untuk dialog "Cancel All" | FR-DESK-3 aksi Cancel `SPEC.md:351`; acceptance 1 "cancel KT Submittable" |
| W12 | Pecahan S-DOC-10: `add_comments` untuk tipe selain `Comment` (Shared/Unshared, Attachment/Attachment Removed, Info/Edit/Label, Assigned/Assignment Completed, Like, Workflow) + `get_document_comments` dengan hook `has_permission` Comment | FR-DESK-3 form user terbatas; acceptance 1 "upload lampiran" (Comment `Attachment`) |
| W13 | Hook Comment (`has_permission`, `get_permission_query_conditions` + `get_doctypes_with_read`), Contact/Address (`has_permission`, `get_permission_query_conditions`, `get_permitted_and_not_permitted_links`) | S-PERM-01 bagian M4 (ADR 0003) |
| W14 | Sisa S-QUERY-03 yang tidak berjangkar M7 dan S-QUERY-09 (skenario M4 sudah ada: `read/reportview/doctype_non_str`, `read/reportview/update_non_str_keys`, `read/fields/edge_keywords_irregular`) | E-15: bagian <= M4 hilang |
| W15 | E2E user terbatas dan difftest `desk/` nol 5xx dan nol log `Karat M1:` untuk alur bagian 2.1 | acceptance 1 dan 3 (E-15 syarat 4) |

### 5.2 Boleh ditunda

| Bagian | Milestone | Jangkar | Alasan |
| --- | --- | --- | --- |
| `search_link`/`reportview`/`get_sidebar_stats` untuk DocType virtual (`controller.get_list/get_count/get_stats`, `is_virtual` di `validate_link_and_fetch`) | M7 | `SPEC.md:83` | Virtual DocType ditunda SPEC |
| Query kustom milik form konfigurasi: `role_query`, `get_applicable_for_doctype_list`, `get_user_linked_doctypes` | M5 | `SPEC.md:357` (FR-DESK-9) | Form Role/User Permission/User Type |
| `query_doctypes` (permitted_documents_for_user) | M6 | `SPEC.md:360` (FR-DESK-12) | Query Report |
| `get_email_templates`, `get_append_to`, `get_communication_doctype` | M6 | `SPEC.md:370` (FR-JOB-4) | email |
| `get_log_doctypes`, `get_auto_repeat_doctypes`, `version_query`, `filter_dynamic_link_doctypes` | M5 | `SPEC.md:411` (controller kelompok M5) atau D-12 | form konfigurasi/kolaborasi; perlu dipilah saat rencana |
| `get_cards_for_user`, `get_charts_for_user`, `get_custom_blocks_for_user` | M4 bila topik workspace membutuhkannya, selain itu M5 | `SPEC.md:354` (FR-DESK-6) | ikut keputusan topik workspace |
| `export_query` Excel (`make_xlsx` openpyxl) dan `export_in_background` (email + File) | M6 | `SPEC.md:370` (FR-JOB-4) untuk email; Excel: **tanpa jangkar** | Excel butuh penulis XLSX; diusulkan pengecualian biaya bernama atau port di M4 (5.6 K-3) |
| `comments` bertipe `Comment` (`markdown()`), Communication di docinfo | M5 | `SPEC.md:355` (FR-DESK-7) | timeline penuh |
| List View Settings dialog (`save_listview_settings`, Property Setter `in_list_view`) | M5 | `SPEC.md:356` (FR-DESK-8) | kustomisasi DocType, hanya System Manager |
| Bulk `update` dengan Error Log berisi traceback Python | M5 | `SPEC.md:411` (Error Log) | lihat 5.6 K-2 |
| `queue_in_background` di bulk submit | M5 | `SPEC.md:367` (FR-JOB-1), S-DOC-18 | sudah stub |

### 5.3 Baris stub

| Baris | Tindakan M4 |
| --- | --- |
| S-QUERY-03 | Hapus bagian `with_link_titles` (W4), doctype/field filter bukan str, `_assign` bukan list/str, `list(Decimal|float)`, `parenttype` bukan str (W14). Bagian ekspresi SQL `sql_metadata` yang tersisa: port atau pengecualian bernama (5.6 K-4). Sisa baris hanya DocType virtual, "Dihapus di" `M7 (SPEC.md:83)` |
| S-QUERY-09 | Hapus (port semantik key Python int/None/bool/float di `dict.update`, termasuk penggabungan `1`/`True`/`1.0`) |
| S-DESK-01 | Hapus bagian > 10 (W10) dan `doctype` kosong/bukan teks (`frappe.delete_doc(None, d)` membaca `dt`/`dn` dari `form_dict`), item None/list/float/bool. Bagian "≥ 64 item bertipe campuran" (timsort CPython `merge_at`): port atau pengecualian bernama (5.6 K-4) |
| S-PERM-01 | Pecah: Comment, Contact, Address hilang (W13). File dan Dashboard/Number Card/Workspace/Dock milik topik lain. Sisa tetap berjangkar per DocType |
| S-DOC-10 | Pecah: tipe Comment selain `Comment` dan jalur `get_document_comments` nyata (W12); tipe `Comment` (`markdown`), Communication, `additional_timeline_content`, `track_views/track_seen` tetap `M5 (SPEC.md:355)` |
| S-HTTP-02 | Tidak dihapus, tetapi semua method bagian 2.1 terdaftar sehingga tidak ada lagi jalur Desk user biasa yang jatuh ke sini (ADR 0003 syarat 4) |
| S-DOC-09, S-RT-01 | Dihapus topik realtime; bagian ini hanya memakai API `publish_realtime` (segera dan after-commit) |
| **Baru S-DESK-02** | `search_widget` dengan `query` whitelisted yang tidak ada di registri Rust → D-4. "Dihapus di" per kelompok query bagian 5.2 (`SPEC.md:357`, `:360`, `:370`, `:411`) dan `Saat app` (D-12) untuk query app lain |
| **Baru S-DESK-03** (bila K-3 memilih tunda) | `export_query` `file_format_type=Excel` dan `export_in_background` → D-4 |
| **Baru S-DESK-04** (bila K-1 memilih tunda) | `save_report` yang menulis Report (Administrator, Report Manager) → D-4, `M6 (SPEC.md:412)` |

Butir K32 (`docs/m3/handoff-keputusan.md` Adendum 6) di area ini: L1d "`delete_items` `json_loads_arg` untuk nama
integer di luar u64" (kini D-4 lewat `json_loads_stdlib`, S-DOC-20). Usul: jalur hardening M7 (kelas masukan
eksotis yang sudah fail-closed, sesuai aturan pemilahan K32); Desk selalu mengirim nama teks. `frappe.client.bulk_update`
(L1a, D-4 fail-closed L3-01) bukan jalur Desk; tetap.

### 5.4 Kebutuhan fixture v4

1. DocType submittable bernama hash dengan DocPerm KT User `read/write/create/delete` **tanpa** `submit/cancel`
   (uji Submit ditolak di form dan bulk, Error Log bulk).
2. Field Link ber-`ignore_user_permissions=1` yang bisa ditulis KT User: di induk (mis. `KT Validate.any_simple`),
   di child table (`KT Validate Row.any_simple`), dan Table MultiSelect yang child Link-nya ber-flag; satu field
   ber-flag tetapi `read_only` atau `hidden` (cabang `can_search`).
3. Field Link dengan `link_filters` (mis. `KT Validate.titled` `[["KT Titled","name","!=","kt-titled-3"]]`): Desk
   mengirim `filters` dari `link_filters`.
4. DocType KT dengan `image_field` (Attach Image) yang `show_title_field_in_link` dan satu dengan field `enabled`
   (Check): `add_images`, filter `enabled = 1`.
5. Seed `_user_tags` pada beberapa KT Simple dan ToDo `allocated_to` (System User dan Website User) yang merujuk
   KT Simple: `get_sidebar_stats` berisi, `get_group_by_count` `assigned_to` berisi.
6. Report Builder tersimpan untuk KT Simple milik Administrator (bukan standar) dan satu milik `user_limited`: list
   report, `save_report` timpa milik sendiri vs milik orang lain, `delete_report`.
7. List View Settings untuk satu DocType KT (mis. KT Parent `disable_count=1`, `disable_comment_count=1`): Desk list
   tidak memanggil `get_count` / mengirim `with_comment_count=0`.
8. DocType dengan DocPerm `if_owner` + `export=1` (cabang `can_export(is_owner=True)` di export).
9. User Permission `user_perm` atas KT Submittable atau KT Titled (search dan `validate_link_and_fetch` terbatas
   pada Link ke DocType submittable), plus DocShare satu KT Validate ke `user_limited` (getdoc docinfo `share_logs`
   tanpa menyentuh seed lama).
10. Opsional: KT Submittable kedua bernama hash (atau `Prompt`) supaya E2E submit/cancel "KT Submittable"-like bisa
    jalan di oracle hidup tanpa menggeser counter `KTS-`; di Karat dan oracle berpemulihan KT Submittable asli tetap
    dipakai.

### 5.5 Keterkaitan dengan topik lain

- Boot non-Administrator (S-BOOT-01..16, FR-DESK-1/2/6) harus selesai sebelum E2E user terbatas bagian ini.
- FR-RT: API `publish_realtime` segera (bukan after-commit) dibutuhkan `delete_bulk` (`progress`, `msgprint`
  `realtime=True`) dan `publish_progress`; `list_update` dari `delete_doc` sudah diantrekan M3 (S-DOC-09).
- Controller File (topik file): Comment `Attachment` dibuat File; W12 harus selesai bersama.
- Aset ace (FR-API-6): `var/assets` dan bundel Karat harus menyertakan `frappe/node_modules/ace-builds`.

### 5.6 Keputusan yang perlu diambil

- **K-1 (Save Report)**: SPEC menaruh controller Report di M6 (`SPEC.md:412`), tetapi FR-DESK-4 menyebut Report
  Builder. Rekomendasi: controller sempit `Ported` untuk jalur Report Builder non-standar (ADR 0004 varian D+, seperti
  Comment): `validate` (cabang `is_standard="No"`, `report_type="Report Builder"`, `update_report_json`),
  `before_insert` (`set_doctype_roles`), `on_update` (`export_doc` no-op untuk non-standar), `clear_cache` (hapus
  `bootinfo`, invalidasi sidebar terhitung); event lain tetap D-4. Alternatif: tunda ke M6 dengan S-DESK-04.
- **K-2 (Error Log dari bulk)**: kegagalan per dokumen menulis Error Log berisi traceback Python. Rekomendasi:
  insert internal Error Log (`validate` 5 baris di-port) dengan isi `error` gaya Karat (perluasan DEV-1) dan
  `fingerprint`/`metadata`/`trace_id` dicatat sebagai DEV baru; alternatif: D-4 fail-closed untuk cabang exception
  dengan jangkar `SPEC.md:411` (Error Log M5).
- **K-3 (Excel)**: port penulis XLSX minimal (openpyxl `make_xlsx` + gaya default) atau usul pengecualian biaya
  bernama di Gate 2. Rekomendasi: CSV nyata di M4, Excel pengecualian bernama (dependency XLSX baru perlu entri
  `docs/deps.md`).
- **K-4 (masukan eksotis tanpa jangkar)**: sisa `sql_metadata` S-QUERY-03 dan "≥ 64 item campuran" S-DESK-01 tidak
  punya jangkar SPEC > M4. Pilihan: port, atau ajukan sebagai pengecualian biaya bernama tambahan di Gate 2.
  Rekomendasi: pengecualian bernama untuk timsort campuran (Desk selalu mengirim teks); port tabel kata kunci
  `sql_metadata` karena skenario `read/fields/edge_keywords_irregular` sudah ditulis.
- **K-5 (errata)**: E-16 untuk `frappe.client.validate_link` → `validate_link_and_fetch` (`SPEC.md:353`, `:750`).
- **K-6 (DEV job)**: `delete_items` > 10 dan bulk 20..500 dijalankan sinkron sebelum respons (perluasan DEV-29);
  akibatnya event realtime tiba sebelum respons HTTP (oracle: sesudahnya) dan respons tertunda selama penghapusan.

## 6. Jebakan, kasus tepi, bug upstream yang ditiru

1. Needle `LOCATE` relevansi = hasil `frappe.db.escape` tanpa kutip luar: `'` → `\'`, `\` → `\\`, `"` → `\"`
   (semua escape `MySQLdb.escape_string`: NUL, `\n`, `\r`, `\\`, `\'`, `\"`, `\x1a`), `%` dan `@` dibuang dulu [O].
   Akibatnya relevansi teks berkutip/ber-backslash selalu -9999.
2. Relevansi SQL hanya memilih **halaman**; isi halaman diurutkan ulang Python dengan `relevance_sorter` (bool
   "bukan prefiks" lalu `_(name)`), sort stabil [O: `txt=Alpha&page_length=2` → `kt-m2-004`, `kt-simple-seed-1`,
   bukan `kt-m2-001`].
3. `or_filters` berisi duplikat (`name`, `title` dua kali) dan tetap dirender (5 klausa LIKE untuk KT Simple) [O].
4. `filters` str memakai `json.loads` stdlib (NaN/Infinity diterima, angka besar Python) bukan `frappe.parse_json`.
5. `include_disabled` hanya dibuang bila `filters` dict; nilai `1` (int) saja yang mengaktifkan (`True` juga `== 1`).
6. Flag `ignore_user_permissions` tanpa `reference_doctype`/`link_fieldname` diam-diam dibuang [O].
7. DocType `DocType` selalu `ignore_permissions` [O]; DocType `translated_doctype` tidak memfilter `txt` di SQL,
   mengambil semua baris, menyaring dengan regex Python `IGNORECASE` (bukan kolasi MariaDB: `Àlpha` cocok di SQL
   tetapi tidak di regex) lalu memotong halaman di Python [O untuk jalur, S untuk beda kolasi].
8. `query` tidak ada: HTML 404 `respond_as_web_page` dengan `Cache-Control` http_cache [O]; perlu renderer halaman
   pesan (S-HTTP-04, topik www) atau D-4 S-DESK-02 sampai renderer siap.
9. `http_cache` mencocokkan `qualified_name in request.path`: lewat `/api/v2/method/frappe.desk.search.search_link`
   header juga dipasang [S]; QUERY tidak pernah [O].
10. `validate_link_and_fetch` mengembalikan `{}` untuk dokumen `disabled` dan untuk Link User ke Administrator [O]:
    Desk menandai Link tidak valid walau dokumen ada.
11. `_link_titles` sebelum `message`; `{}` bila tidak ada kolom berjudul; tidak ada sama sekali bila hasil kosong [O].
12. `get_group_by_count`: urutan hitungan seri tidak deterministik (skenario `unordered`) [O]; judul Link lewat
    `frappe.get_value` tanpa cek permission; owner reorder memakai `if owner_idx:` (indeks 0 tidak dipindah, hasil
    sama).
13. `export_query` mencatat Access Log sebelum cek izin; kolom `owner` selalu ditambahkan ("Created By") [O].
14. `submit_cancel_or_update_docs`: `get_doc` di luar `try` → 404 menghentikan loop setelah commit dokumen
    sebelumnya; tidak ada cek permission eksplisit sebelum `get_doc` (user bisa membedakan nama ada/tidak) [O untuk
    404].
15. `delete_items` mengurutkan `sorted(reverse=True)` **sebelum** cek jumlah (TypeError perbandingan untuk tipe
    campuran juga untuk > 10); `> 10` mengembalikan `None` → body `{}` [O].
16. Desk Cancel memanggil `get_submitted_linked_docs` (POST) lalu `cancel`; amend memanggil `is_document_amended`
    lewat GET (cache 600) dan POST [O].
17. Respons cancel memuat Time `"9:38:55"` (str `timedelta`) [O]; E2E jangan membandingkan nilai Time antar aksi.
18. `getdoctype` tidak memeriksa permission; route DocType tanpa izin di Desk menjadi `getpage` 403 [O].
19. Report View memanggil `get_list_settings` dua kali dan `user_settings.save` empat kali [O]; `user_settings.save`
    paralel harus aman (sudah M2).
20. Link User tanpa filter menampilkan Website User (`user_query` hanya menyaring `user_type` bila `filters`
    truthy) [O].

## 7. Usulan desain Rust

Di atas crate yang ada; tidak ada crate baru.

- `crates/karat-desk/src/search.rs` (baru): `search_link`, `search_widget` (struktur `SearchArgs` yang meniru
  signature dan validasi tipe `MethodSpec::params`), `validate_ignore_user_permissions`, `can_fill_form` (pakai
  `get_parent_doctypes` dari `karat-meta` atau port `linked_with.get_parent_doctypes`), `get_std_fields_list`,
  `build_for_autosuggest`, `relevance_sorter`, `page_translated`, `filter_translated`, `get_link_title`,
  `add_images`. Pemanggilan `frappe.get_list` lewat `client::frappe_get_list` (`karat_db::query::DatabaseQuery` +
  `PermEnv`). Needle relevansi: fungsi murni `mysqldb_escape_inner(&str) -> String`.
- `crates/karat-desk/src/search_query.rs` (baru): registri query kustom (`karat_sdk::search_queries`, pola sama
  dengan `karat_sdk::perm_hooks`), entri bawaan `frappe.core.doctype.user.user.user_query`; `standard_queries` dari
  manifest hook (`karat-sdk/src/hooks/frappe.rs:683`), `override_whitelisted_methods` (`:442`); query whitelisted
  tak terdaftar → D-4 S-DESK-02; nama tidak whitelisted/tidak ada → jalur 404 halaman (atau D-4 sampai renderer
  pesan ada).
- `crates/karat-desk/src/client.rs`: `validate_link_and_fetch` (memakai `search::search_widget` dan `get_value`
  yang sudah ada), header `Cache-Control` lewat `ctx.response_headers`.
- `crates/karat-desk/src/link_title.rs` (baru) + `reportview.rs::send_compressed_link_titles` + `get_field_info`/
  `parse_field`. `ctx` butuh slot respons `_link_titles` yang diserialisasi sebelum `message` (cek urutan key respons
  di `karat-http/src/response.rs`; `getdoc` sudah memakai `_link_titles` setelah `docinfo`, jadi mekanismenya ada).
- `crates/karat-desk/src/listview.rs`: `get_group_by_count`, `set_list_settings`; `reportview.rs`:
  `get_sidebar_stats`, `get_stats`, `scrub_user_tags`, `save_report`, `delete_report`, `export_query` + `csv.rs`
  (penulis CSV gaya Python `csv.writer` dengan `QUOTE_NONNUMERIC`, `escape_formula_injection`, `handle_html`,
  `apply_csv_decimal_sep`).
- `crates/karat-http/src/response.rs`: varian respons biner (`Ctx` menyimpan `ResponseType::Binary { filename,
  content }`), `Content-Disposition` dengan `filename.encode("utf-8").decode("unicode-escape", "ignore")`.
- `crates/karat-desk/src/bulk_update.rs` (baru): `submit_cancel_or_update_docs`, `_bulk_action` di atas
  `karat_doc::ops` (submit/cancel/save) dengan commit per dokumen (`ctx.db.commit_and_chain`), job 20..500 lewat
  `AfterCommit::Job` (DEV-29), `publish_progress`.
- `crates/karat-desk/src/delete_items.rs`: cabang > 10 → `AfterCommit::Job` yang memanggil `delete_bulk` yang sudah
  ada; event `progress`/`msgprint` lewat API realtime.
- `crates/karat-desk/src/form/linked_with.rs` (baru): `get_submitted_linked_docs`, `collect_cancellation_blockers`,
  `SubmittableDocumentTree`, `get_references_across_doctypes(_by_link_field|_by_dynamic_link_field)`,
  `get_referencing_documents`, `cancel_all_linked_docs`; pakai ulang `karat_doc::backlinks::get_link_fields` dan peta
  link dinamis.
- `crates/karat-desk/src/form/docinfo.rs`: `add_comments` dengan `get_document_comments`; D-4 dipersempit ke tipe
  `Comment` dan Communication.
- `crates/karat-perm/src/hooks.rs`: Comment, Contact, Address (+ `get_doctypes_with_read` di `karat-perm`).
- Controller sempit Report (bila K-1 port) di `crates/karat-doc/src/controller` lewat `internal_with`/`Ported`.

Skenario difftest (nama file → isi singkat):

| File | Isi |
| --- | --- |
| `desk/list_view_user_limited.yaml` | Urutan list KT Simple dan KT Validate sebagai `user_limited` (sesi cookie + CSRF), payload persis rekaman |
| `desk/list_view_user_perm.yaml` | Sama untuk `user_perm` (2 baris KT Simple, `get_count` 2) |
| `desk/report_view.yaml` | Report View KT Validate: `get_list_settings` ×2, `reportview.get` `with_link_titles=1`, `user_settings.save`, `get_count` |
| `desk/report_view_link_titles.yaml` | `_link_titles` berisi (titled, child field), kosong (tanpa kolom berjudul), tidak ada (hasil kosong), `user_perm` |
| `desk/search_link.yaml` | GET kosong (Cache-Control), QUERY ber-txt, KT Titled label, KT Disable + `include_disabled`, User `user_query`, Currency select, Role translated, DocType ignore_permissions, KT Types search_fields |
| `desk/search_link_user_perm.yaml` | Pembatasan UP, `reference_doctype` KT Parent, `ignore_user_permissions` tanpa referensi, field tanpa flag (417), field tak ada (417), KT Tree `can_fill_form` palsu |
| `desk/search_link_params.yaml` | `page_length` 0/abc, `start` -1/abc, `filters` dict/list/datar/bukan JSON, `searchfield` qty/tidak sah, txt strip, txt `%`, `'`, `\`, `"` (urutan relevansi), KT Child 403, KT Single 500, DocType tak dikenal 403/404 (Administrator) |
| `desk/search_link_query.yaml` | `query` = `user_query` pada DocType lain, method whitelisted bersignature salah (417/500), method tak ada (HTML 404, atau bertanda D-4 bila renderer belum ada) |
| `desk/search_link_translated.yaml` | Role/DocType/Gender: filter regex, `start`, `page_length` |
| `desk/search_widget.yaml` | `search_widget` langsung, `as_dict`, `filter_fields` (urutan set: bandingkan `unordered`) |
| `desk/get_link_title.yaml` | judul, tanpa izin select, dokumen tidak ada |
| `desk/validate_link_and_fetch.yaml` | GET/QUERY/POST, cache header, huruf besar, disabled `{}`, `docname` kosong 417, field tak dikenal 417, select-only msgprint oranye, `user_perm` `{}`, `reference_doctype` |
| `desk/validate_link_legacy.yaml` | `frappe.client.validate_link` 417 (regresi E-16) |
| `desk/group_by_count.yaml` | owner/assigned_to/status/ref_simple (`unordered`)/titled dengan judul/field tak ada 500; tiga user |
| `desk/sidebar_stats.yaml` | `_user_tags` (dan berisi setelah fixture v4), filter, kolom tak ada |
| `desk/list_settings.yaml` | `get_list_settings` berisi (fixture v4), `set_list_settings` `user_limited` 403 |
| `write/desk/form_submittable_user_limited.yaml` | KT Validate Save → Submit → Update → `get_submitted_linked_docs` → `cancel` → `is_document_amended` → amend, sesi `user_limited` |
| `write/desk/cancel_linked.yaml` | KT Ref Doc submitted merujuk KT Submittable: `get_submitted_linked_docs` berisi, cancel ditahan, `cancel_all_linked_docs` (isolation `reset` bila menyentuh `KTS-`) |
| `write/desk/bulk_submit_cancel.yaml` | Bulk submit/cancel/update KT Ref Doc, no-op, 404 di tengah (commit parsial), > 500, GET 403, 20 nama (job, `settle`) |
| `write/desk/delete_items_bulk.yaml` | 11 KT Simple: body `{}`, `settle`, `db_check` terhapus; 5 item (progress) |
| `write/desk/delete_items_partial.yaml` | Satu item tertahan link: daftar gagal dan pesan |
| `write/desk/export_query.yaml` | CSV `user_limited` (header biner), parameter CSV, totals, KT Owned 403 |
| `write/desk/save_report.yaml` | `user_limited` 403, `delete_report` 404; Administrator simpan/timpa/hapus (isolation `reset`) |
| `read/perm/comment_hooks.yaml` | `getdoc` `kto-admin-1`, `kto-admin-4` (share_logs), KT Types ber-Attach (attachment_logs) sebagai `user_limited`; `get_list` Comment |
| `read/perm/contact_address.yaml` | `get_list`/`search_link` Contact dan Address sebagai `user_limited` |
| skenario M4 yang sudah ada | `read/reportview/doctype_non_str`, `read/reportview/update_non_str_keys`, `read/fields/edge_keywords_irregular` harus lulus |

E2E Playwright (`e2e/tests/desk-user-limited.spec.ts`, oracle dan Karat, `watchErrors` nol):

1. `user_limited`: list KT Simple, buka KT Validate baru, Link `titled` ketik "Two" pilih "Titled Two", ganti
   `kt_simple` lewat autocomplete dan pastikan `simple_title` terisi (fetch), Save, Submit, Update `remarks`,
   Cancel, Amend, lalu hapus keduanya lewat Actions → Delete.
2. KT Submittable baru: Save, Submit, Cancel (Karat dan oracle berpemulihan; oracle hidup memakai DocType fixture v4
   butir 10).
3. KT Ref Doc: Link `ref_sub` "KTS-0000" pilih `KTS-00004`, dua dokumen, Actions → Submit lalu Cancel lalu Delete.
4. Report View KT Validate: tabel tampil, kolom KT Titled menampilkan judul, menu "Save As" → pesan izin.
5. `user_perm`: list KT Simple hanya 2 baris; KT Parent baru, Link `simple` hanya `kt-m2-002`, `kt-simple-seed-1`,
   `kt-simple-seed-3`.
6. Hapus > 10 dari list dengan event `progress` dan `msgprint` (bersama topik realtime).

Unit test:

- `mysqldb_escape_inner` (tabel karakter khusus), `relevance_sorter` (casefold Unicode, stabil), `page_translated`
  (regex escape, IGNORECASE), `build_for_autosuggest` (panjang 1, label duplikat, nilai falsy, angka),
  `get_std_fields_list`, `make_filter_tuple` dict, `validate_ignore_user_permissions` (child, Table MultiSelect,
  Dynamic Link, field "value" bulk edit, read_only/hidden), `scrub_user_tags`, owner reorder `get_group_by_count`,
  penulis CSV (kutip, desimal, formula, None), nama file `unicode-escape`, ambang bulk 19/20/500/501,
  `get_link_names_by_doctype` (urutan sisip, baris list vs dict), `SubmittableDocumentTree` (kedalaman, `truncated`,
  `amended_from` dilewati).
- Uji DB (`KARAT_TEST_SITES`): `search_widget` SQL sama dengan tangkapan bagian 3 (perekam statement `Tx`), docinfo
  `add_comments`, hook Comment/Contact/Address.

## 8. Perkiraan ukuran dan urutan kerja

| Paket | Produksi (baris) | Uji (baris) | Skenario |
| --- | --- | --- | --- |
| P1 search (W1-W3, registri query, user_query) | 900-1.100 | 450 | 9 |
| P2 link titles + Report View (W4) | 250 | 150 | 2 |
| P3 group-by, sidebar stats, list settings (W5, W6) | 300 | 150 | 3 |
| P4 export CSV + respons biner + access log (W7) | 400 | 200 | 1 |
| P5 save/delete report (W8, K-1 port sempit) | 250 | 120 | 1 |
| P6 bulk update + delete > 10 (W9, W10) | 350 | 200 | 3 |
| P7 linked_with (W11) | 450 | 250 | 2 |
| P8 docinfo comments + hook Comment/Contact/Address (W12, W13) | 300 | 200 | 2 |
| P9 sisa S-QUERY-03/09, S-DESK-01 (W14) | 300-500 | 250 | (3 sudah ada) |
| P10 E2E user terbatas | - | 300 (TypeScript) | 6 alur |
| **Total** | **3.500-3.950** | **2.270** | **±24 baru + 3 lama** |

Perkiraan ini di luar boot, realtime, File, dan aset (topik lain). Dengan kecepatan M3 (±6-8 jam kerja per 1.000
baris produksi termasuk skenario) kira-kira 4-6 hari kerja agen untuk bagian ini.

Urutan kerja:

1. Errata E-16 dan keputusan K-1..K-6 (orchestrator/user).
2. P1 (search) dan P3: tidak bergantung topik lain, langsung bisa diuji curl/difftest sebagai token user.
3. P2 dan P4: membuka Report View (berlaku juga untuk Administrator).
4. P7 lalu skenario `write/desk/form_submittable_user_limited` (alur Cancel form).
5. P8 bersama topik File (Comment `Attachment`).
6. P6 setelah API realtime topik FR-RT tersedia (event); bagian HTTP-nya bisa lebih dulu.
7. P5 sesuai K-1, P9.
8. P10 setelah boot non-Administrator (topik boot) dan fixture v4 dibangun.
9. Registri stub: hapus/pecah baris bagian 5.3, `KARAT_STUB_GATE=M4` hijau.

## Catatan pelaksanaan riset

Dokumen riset yang dibuat di oracle hidup, semuanya di DocType tanpa `tabSeries`/sequence dan sudah dihapus:
KT Validate `ma99h833ps` dan `ma99h833ps-1` (lewat aksi list Delete), KT Ref Doc `mqtok5qusa`, `o2vsendbqg`,
`o68gehi85v` (bulk submit, cancel, delete), dan 11 KT Simple `research-m4-bulk-*` (dihapus job `delete_items` > 10).
Efek sampingnya (Version, Deleted Document, Comment feed) adalah perilaku hapus normal. Tidak ada Report, List View
Settings, File, atau dokumen konfigurasi yang tersimpan; uji `save_report`, `set_list_settings`, dan `export_query`
dijalankan di `bench console` lalu di-rollback, dengan `make_access_log` ditambal supaya Redis oracle tidak ditulis.
Counter `tabSeries` setelah riset: `''` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7 (tidak berubah). Setelan user
(`_user_settings`) `user_limited` untuk KT Simple, KT Validate, dan KT Ref Doc ikut tersimpan oleh Desk seperti
pemakaian Desk biasa.
