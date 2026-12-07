# M1 — Dokumen: `getdoc` dan `savedocs` (insert dan update) untuk KT Simple

Catatan port untuk FR-DESK-3 (slice M1), menyentuh FR-DOC-1/3/7/9/10 sebatas yang dipakai slice.
Upstream: frappe `v16.63.1` (`reference/frappe`). Oracle: `oracle.localhost:8020`. Diriset 2026-12-07.

Penanda verifikasi dipakai di seluruh catatan:

- **[ORACLE]** dicek ke oracle yang berjalan (curl ke HTTP, query MariaDB, atau trace SQL lewat `bench console`
  dengan `frappe.db.sql` dibungkus lalu `frappe.db.rollback()`; rollback diverifikasi ke DB).
- **[HAR]** dari `e2e/har/desk-flow.har` / `docs/desk-contract.md`.
- **[SOURCE]** hanya dari membaca source upstream, belum diuji ke oracle.

Ringkasan cepat (detail dan buktinya di bawah):

1. `getdoc` menserialisasi dokumen dengan `as_dict(no_nulls=True)`: field bernilai null **tidak muncul**.
   `savedocs` memakai `as_dict()` biasa: field null **muncul sebagai `null`**. [ORACLE]
2. Int, Currency, Float tidak pernah null di keluaran: `None` jadi `0` / `0.0`. [ORACLE]
3. `getdoc` untuk dokumen yang tidak ada (termasuk `name=new`) menjawab **200 `{"message":[]}`**. [ORACLE]
4. Insert KT Simple **tidak** membuat `tabVersion`. Update membuat satu baris Version berisi diff yang nilainya
   **diformat** (`"3"`, `"Rp 1.000,50"`, `"07-12-2026"`), kecuali nilai falsy yang dibiarkan mentah (`0`, `0.0`, `null`). [ORACLE]
5. Tidak ada pembulatan Currency saat simpan. Respons memantulkan nilai dari klien; DB membulatkan ke `decimal(21,9)`. [ORACLE]
6. Update adalah **overwrite penuh** semua kolom. `creation` dan `owner` wajib dikirim sama persis dengan DB
   (standard set-once), kalau tidak `CannotChangeConstantError`. [ORACLE]
7. Desk butuh `docs[0].localname` (pindah route dari `/new`) dan `docinfo` lengkap dengan semua list (form.js memanggil `.map`). [SOURCE]

---

## 1. Sumber upstream yang dibaca

Path relatif ke `reference/frappe/frappe/`. Di v16.63.1 `model/base_document.py` hanya re-export (8 baris);
seluruh `BaseDocument` sudah digabung ke `model/document.py`.

| Path | Fungsi / simbol | Baris |
| --- | --- | --- |
| `desk/form/load.py` | `getdoc` | 23–59 |
| `desk/form/load.py` | `get_docinfo` | 93–138 |
| `desk/form/load.py` | `add_comments` | 141–175 |
| `desk/form/load.py` | `get_milestones` | 178–188 |
| `desk/form/load.py` | `get_attachments` | 191–205 |
| `desk/form/load.py` | `get_versions` | 243–252 |
| `desk/form/load.py` | `_get_communications`, `get_communication_data` | 295–397 |
| `desk/form/load.py` | `get_assignments` | 400–410 |
| `desk/form/load.py` | `run_onload` | 413–415 |
| `desk/form/load.py` | `get_view_logs` | 418–431 |
| `desk/form/load.py` | `get_tags` | 434–447 |
| `desk/form/load.py` | `get_document_email` | 450–458 |
| `desk/form/load.py` | `get_additional_timeline_content` | 461–470 |
| `desk/form/load.py` | `set_link_titles`, `get_title_values_for_link_and_dynamic_link_fields` | 473–501 |
| `desk/form/load.py` | `update_user_info` | 521–541 |
| `desk/form/save.py` | `savedocs` | 16–55 |
| `desk/form/save.py` | `send_updated_docs` | 94–103 |
| `desk/form/save.py` | `set_local_name` | 106–117 |
| `desk/link_title.py` | `send_link_titles` | 45–50 |
| `model/document.py` | `get_doc_from_dict` | 370–377 |
| `model/document.py` | `Document.__init__`, `init_from_dict` | 434–478 |
| `model/document.py` | `load_from_db` (`SELECT *`, `FOR UPDATE`) | 491–548 |
| `model/document.py` | `insert` | 677–766 |
| `model/document.py` | `save` / `_save` | 794–857 |
| `model/document.py` | `set_new_name` (method) | 970–994 |
| `model/document.py` | `set_title_field` | 1000–1018 |
| `model/document.py` | `set_user_and_timestamp` | 1037–1063 |
| `model/document.py` | `set_docstatus` | 1065–1070 |
| `model/document.py` | `_validate` | 1072–1102 |
| `model/document.py` | `validate_set_only_once` | 1147–1175 |
| `model/document.py` | `apply_fieldlevel_read_permissions` | 1206–1236 |
| `model/document.py` | `validate_higher_perm_levels` | 1294–1317 |
| `model/document.py` | `_set_defaults` | 1344–1359 |
| `model/document.py` | `check_if_latest` | 1361–1392 |
| `model/document.py` | `check_docstatus_transition` | 1394–1432 |
| `model/document.py` | `_validate_mandatory` | 1465–1486 |
| `model/document.py` | `_validate_links` | 1488–1507 |
| `model/document.py` | `run_method`, `run_notifications` | 1562–1643 |
| `model/document.py` | `run_before_save_methods` | 1712–1742 |
| `model/document.py` | `load_doc_before_save` | 1744–1764 |
| `model/document.py` | `run_post_save_methods` | 1766–1800 |
| `model/document.py` | `notify_update` | 1816–1836 |
| `model/document.py` | `save_version` | 1911–1934 |
| `model/document.py` | `add_seen`, `add_viewed` | 2089–2132 |
| `model/document.py` | `__json__` (`as_dict(no_nulls=True)`) | 2338–2339 |
| `model/document.py` | `update`, `update_if_missing` | 2373–2415 |
| `model/document.py` | `get_valid_dict` | 2603–2688 |
| `model/document.py` | `init_valid_columns` | 2705–2716 |
| `model/document.py` | `is_new`, `docstatus` property | 2733–2751 |
| `model/document.py` | `as_dict` | 2753–2804 |
| `model/document.py` | `_handle_hash_conflict`, `db_insert` | 2822–2918 |
| `model/document.py` | `db_update` | 2920–2963 |
| `model/document.py` | `_fix_numeric_types` | 3040–3053 |
| `model/document.py` | `_get_missing_mandatory_fields` | 3055–3099 |
| `model/document.py` | `get_invalid_links` | 3101–3150 |
| `model/document.py` | `_validate_selects` | 3224–3252 |
| `model/document.py` | `_validate_data_fields` | 3254–3298 |
| `model/document.py` | `_validate_length` | 3324–3357 |
| `model/document.py` | `_sanitize_content` | 3433–3473 |
| `model/document.py` | `precision` | 3508–3535 |
| `model/document.py` | `get_formatted` | 3537–3568 |
| `model/document.py` | `_extract_images_from_text_editor` | 3665–3670 |
| `model/naming.py` | `set_new_name` | 141–198 |
| `model/naming.py` | `set_name_from_naming_options` | 210–233 |
| `model/naming.py` | `make_autoname` (cabang `"hash"`) | 271–293 |
| `model/naming.py` | `_get_timestamp_prefix` | 296–307 |
| `model/naming.py` | `_generate_random_string` | 310–323 |
| `model/naming.py` | `validate_name` | 501–528 |
| `model/meta.py` | `Meta.default_fields`, `standard_set_once_fields` | 128, 140–143 |
| `model/meta.py` | `_set_only_once_fields` | 229–242 |
| `model/meta.py` | `_valid_columns`, `_valid_fields` | 255–289 |
| `model/meta.py` | `get_field_precision`, `get_precision_from_currency_format` | 940–967 |
| `model/__init__.py` | `data_fieldtypes`, `float_like_fields`, `datetime_fields`, `default_fields`, `optional_fields` | 8, 45–46, 86–100 |
| `model/create_new.py` | `get_new_doc`, `make_new_doc`, `set_user_and_static_default_values`, `get_static_default_value` | 18–117 |
| `model/docstatus.py` | `DocStatus(int)` | 5–30 |
| `core/doctype/version/version.py` | `update_version_info`, `set_diff`, `for_insert`, `get_diff` | 29–225 |
| `core/doctype/comment/comment.py` | `get_document_comments` | 181–218 |
| `desk/form/document_follow.py` | `is_document_followed` | 269–272 |
| `share.py` | `_get_users` | 170–180 |
| `desk/doctype/tag_link/tag_link.py` | `has_tags` | 48–54 |
| `email/doctype/email_account/email_account.py` | `get_automatic_email_link` | 1168–1174 |
| `permissions.py` | `std_rights` | 13–28 |
| `permissions.py` | `get_doc_permissions` | 229–281 |
| `permissions.py` | `get_role_permissions` (cabang Administrator) | 284–307 |
| `permissions.py` | `allow_everything`, `get_rights` | 784–793 |
| `core/doctype/permission_type/permission_type.py` | `get_doctype_ptype_map` | 154–163 |
| `utils/__init__.py` | `add_user_info` | 1170–1194 |
| `utils/data.py` | `DATE_FORMAT`, `TIME_FORMAT`, `DATETIME_FORMAT` | 67–69 |
| `utils/data.py` | `DEFAULT_ORJSON_OPTIONS` | 94 |
| `utils/data.py` | `now_datetime`, `get_system_timezone`, `now` | 372–426 |
| `utils/data.py` | `format_date` (`formatdate`) | 711–742 |
| `utils/data.py` | `flt`, `cint` | 1123–1188 |
| `utils/data.py` | `rounded`, `_bankers_rounding*`, `_round_away_from_zero` | 1242–1340 |
| `utils/data.py` | `get_currency_precision`, `fmt_money` | 1410–1500 |
| `utils/data.py` | `orjson_dumps` | 2782–2797 |
| `utils/number_format.py` | `NUMBER_FORMAT_MAP`, `NumberFormat.from_string` | 3–33 |
| `locale.py` | `get_number_format`, `get_locale_value` | 5–52 |
| `utils/formatters.py` | `format_value` | 26–152 |
| `utils/html_utils.py` | `sanitize_html` | 156–201 |
| `utils/messages.py` | `msgprint`, `clear_last_message` | 11–109, 134 |
| `utils/response.py` | `build_response`, `as_json`, `_make_logs_v1`, `json_handler` | 91–261 |
| `handler.py` | `handle` (`message` hanya bila hasil bukan `None`) | 49–65 |
| `__init__.py` | `init` (`local.response = _dict({"docs": []})`), `as_json` | 195, 1437–1462 |
| `__init__.py` | `whitelist` (default methods), `call`, `get_newargs` | 438–455, 1154–1204 |
| `database/mariadb/database.py` | `CONVERSION_MAP` (NEWDECIMAL→float, DATETIME→get_datetime), `setup_type_map` | 172–200 |
| `realtime/__init__.py` | `publish_realtime` | 30–90 |
| `monitor.py` | `get_trace_id` | 42–45 |
| `exceptions.py` | `ValidationError.http_status_code = 417`, `MandatoryError`, `CannotChangeConstantError`, `LinkValidationError`, `TimestampMismatchError` | 24–29, 128–168 |
| `hooks.py` | `doc_events["*"]` | 221–260 |
| `public/js/frappe/model/sync.js` | `sync`, `rename_after_save`, `sync_docinfo` | 6–118 |
| `public/js/frappe/form/save.js` | panggilan `savedocs` | 22–43 |
| `public/js/frappe/form/form.js` | pemakaian `docinfo.*.map` | 2562–2568 |

---

## 2. Perilaku

### 2.1 Fakta fixture yang menentukan perilaku [ORACLE]

`tabDocType` untuk `KT Simple`: `autoname=hash`, `naming_rule=Random`, `track_changes=1`, `track_seen=0`,
`track_views=0`, `is_submittable=0`, `allow_import=0`, `queue_in_background=0`, `title_field=title`,
`show_title_field_in_link=0`, `istable=0`, `issingle=0`, `is_virtual=0`. Tidak ada Custom Field, Property Setter,
Document Naming Rule, Notification, Server Script, Webhook untuk KT Simple. `User.show_title_field_in_link=0`.

Skema tabel (`SHOW CREATE TABLE`):

```sql
CREATE TABLE `tabKT Simple` (
  `name` varchar(140) NOT NULL,
  `creation` datetime(6) DEFAULT NULL,
  `modified` datetime(6) DEFAULT NULL,
  `modified_by` varchar(140) DEFAULT NULL,
  `owner` varchar(140) DEFAULT NULL,
  `docstatus` tinyint(4) NOT NULL DEFAULT 0,
  `idx` int(11) NOT NULL DEFAULT 0,
  `title` varchar(140) DEFAULT NULL,
  `qty` int(11) NOT NULL DEFAULT 0,
  `rate` decimal(21,9) NOT NULL DEFAULT 0.000000000,
  `amount` decimal(21,9) NOT NULL DEFAULT 0.000000000,
  `status` varchar(140) DEFAULT 'Open',
  `posting_date` date DEFAULT NULL,
  `user` varchar(140) DEFAULT NULL,
  `notes` longtext DEFAULT NULL,
  `secret_note` varchar(140) DEFAULT NULL,
  `_user_tags` text DEFAULT NULL,
  `_comments` text DEFAULT NULL,
  `_assign` text DEFAULT NULL,
  `_liked_by` text DEFAULT NULL,
  PRIMARY KEY (`name`),
  KEY `creation` (`creation`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci ROW_FORMAT=DYNAMIC
```

Tidak ada kolom `_seen` (karena `track_seen=0`).

System Settings / `tabDefaultValue` `__default`: `time_zone=Asia/Jakarta`, `currency=IDR`, `currency_precision=""`
(kosong), `float_precision=3`, `number_format=#.###,##`, `date_format=dd-mm-yyyy`, `time_format=HH:mm:ss`,
`rounding_method=Banker's Rounding`, `language=en`. `tabLanguage en`: `number_format`/`date_format` kosong
(jadi fallback ke System). `tabCurrency IDR`: `symbol=Rp`, `symbol_on_right=0`. Site config: tidak ada `monitor`,
`developer_mode=0`. `tabUser Administrator`: `full_name=Administrator`, `user_image=NULL`,
`email=admin@example.com`, `time_zone=Asia/Jakarta`, `follow_created_documents=0`.
`tabPermission Type` hanya berisi satu baris (`impersonate` untuk `User`), jadi KT Simple tidak punya hak custom.

### 2.2 Serialisasi dokumen: `get_valid_dict` dan `as_dict`

Dipakai oleh `getdoc` (lewat `__json__`), `savedocs` (lewat `send_updated_docs`), dan juga oleh `db_insert` / `db_update`.

**Urutan key** [ORACLE]: `Meta.default_fields` (= `default_fields[1:]`: `name, owner, creation, modified,
modified_by, docstatus, idx`), lalu field meta yang fieldtype-nya ada di `data_fieldtypes`, dalam urutan
`field_order` (`title, qty, rate, amount, status, posting_date, user, notes, secret_note`; `column_break_1` tidak
ikut), lalu `doctype`. `as_dict` lalu menambah key privat **hanya bila truthy**, dalam urutan:
`_user_tags, __islocal, __onload, _liked_by, __run_link_triggers, __unsaved` (`document.py:2792–2802`).
`savedocs` menambah `localname` paling akhir (hanya untuk dokumen yang tadinya `__islocal`).

**Koersi per fieldtype di `get_valid_dict`** (`document.py:2640–2686`), berlaku saat `sanitize=True` (default):

| Fieldtype | Aturan | Akibat di JSON |
| --- | --- | --- |
| Check | `1 if cint(v) else 0` | selalu `0`/`1` |
| Int | `cint(v)` bila bukan `int` Python | `None`→`0`, `"7"`→`7` [ORACLE], `3.0`→`3` |
| Float, Currency, Percent | `flt(v)` bila bukan `float` | `None`→`0.0`, `42`→`42.0` [ORACLE], tanpa pembulatan |
| Date, Datetime, Time | `""` → `None` | string dari klien dibiarkan apa adanya [ORACLE] |
| field `unique` | string kosong/spasi → `None` | tidak relevan KT Simple |
| `not_nullable` | `None` → default / not-null default | tidak relevan KT Simple |
| lainnya (Data, Select, Link, Text Editor) | tanpa perubahan | `None` tetap `null` |

`bool` Python adalah subclass `int`, jadi `qty: true` dari klien lolos tanpa `cint` dan keluar sebagai `true` di
respons [SOURCE]. Desk tidak pernah mengirim itu.

**`no_nulls`**: `as_dict(no_nulls=True)` meneruskan `ignore_nulls=True`, sehingga key bernilai `None` dibuang
**setelah** koersi. Hasilnya: Int/Currency selalu ada (`0`/`0.0`), sedangkan Data/Date/Link/Text Editor yang null hilang.

**Serializer HTTP** [SOURCE, diverifikasi bentuknya ORACLE]: `utils/response.py:as_json` memakai `orjson` dengan
`OPT_PASSTHROUGH_DATETIME | OPT_NON_STR_KEYS`; datetime/date jatuh ke `json_handler` → `str(obj)`.
Akibatnya:

- `datetime` dari DB → `"2026-12-07 07:49:49.081963"`. Bila mikrodetik = 0, `str()` Python **tanpa pecahan**:
  `"2026-12-07 07:49:49"` [SOURCE].
- `date` → `"2026-12-07"`.
- Float memakai repr terpendek: `0.0`, `1000.5`, `12.345678`, `1e+16`, `1e-7` (dicek dengan `orjson 3.11.9` di
  container oracle) [ORACLE].
- `Decimal` → `float` (tapi MariaDB sudah mengubah `NEWDECIMAL` ke `float` di `CONVERSION_MAP`).
- `DocStatus` adalah subclass `int` → `0`.

### 2.3 `GET /api/method/frappe.desk.form.load.getdoc`

Argumen: `doctype`, `name` (query string). Param lain (`_` cache-buster) dibuang oleh `frappe.call` karena tidak
ada di signature [SOURCE]. Tanpa `name` → `TypeError` → **500** [ORACLE] (Desk tidak pernah melakukannya).

Langkah (`load.py:23–59`):

1. Bila `doctype` atau `name` falsy → `raise Exception` (500).
2. `frappe.get_doc(doctype, name)` → `load_from_db`: `SELECT * FROM \`tabKT Simple\` WHERE \`name\` = %s`
   (tanpa `FOR UPDATE`), lalu child table (KT Simple tidak punya), lalu `init_from_dict`.
   - Bila tidak ada: `frappe.throw(... DoesNotExistError)` ditangkap; `check_doctype_permission(doctype)`;
     `frappe.clear_last_message()` (pesan "not found" dibuang); **return `[]`** → handler menulis
     `{"message": []}` dengan status 200. Berlaku juga untuk `name=new` (dipanggil Desk saat membuka
     `/desk/kt-simple/new`) [ORACLE, HAR].
3. `doc.check_permission("read")`. (M1: dilewati, Administrator.)
4. Refresh cache dokumen di Redis bila ada (`can_cache_doc`). Tidak relevan untuk Karat M1 (tanpa cache dokumen).
5. `run_onload(doc)`: `doc.set("__onload", _dict())` lalu `run_method("onload")` (KT Simple tanpa controller;
   `run_notifications` di-skip untuk `onload`). `__onload` kosong itu falsy → **tidak muncul** di JSON [ORACLE].
6. `apply_fieldlevel_read_permissions()`: return langsung untuk `Administrator`. (Untuk user lain field
   permlevel 1 seperti `secret_note` dihapus — bukan scope M1.)
7. `add_viewed()`: no-op karena `track_views=0`.
8. `get_docinfo(doc)` → `frappe.response["docinfo"]` (lihat 2.4).
9. `add_seen()`: no-op karena `track_seen=0`.
10. `set_link_titles(doc)`: untuk tiap field Link/Dynamic Link yang terisi, bila meta target punya `title_field`
    dan `show_title_field_in_link=1` → `"<Doctype>::<value>": title`. Field `user` → meta `User` punya
    `show_title_field_in_link=0` → dilewati. `send_link_titles` **selalu** membuat key `_link_titles`, jadi
    hasilnya `"_link_titles": {}` [ORACLE].
11. `frappe.response.docs.append(doc)` — objek `Document`; diserialisasi lewat `__json__` = `as_dict(no_nulls=True)`.
12. Fungsi return `None` → tidak ada key `message`.

Bentuk respons: key berurutan `docs`, `docinfo`, `_link_titles` [ORACLE]. `docs` berisi satu dokumen.

### 2.4 `docinfo` (dipakai `getdoc` dan `savedocs`)

`get_docinfo` (`load.py:93–138`) membangun `_dict(user_info={})`, lalu `add_comments` mengisi tujuh list,
lalu `update({...})`, lalu `update_user_info`. Urutan key akhir [ORACLE]:

| # | Key | Tipe JSON | Sumber | Nilai untuk KT Simple (Administrator) |
| --- | --- | --- | --- | --- |
| 1 | `user_info` | object `{user: {fullname, image, name, email, time_zone}}` | `update_user_info` → `add_user_info` → `tabUser` | `{"Administrator": {...}}` |
| 2 | `comments` | array | `tabComment` `comment_type="Comment"`, `content` lewat `markdown()` | `[]` |
| 3 | `share_logs` | array | `tabComment` `Shared`/`Unshared` | `[]` |
| 4 | `assignment_logs` | array | `tabComment` `Assignment Completed`/`Assigned` | `[]` |
| 5 | `attachment_logs` | array | `tabComment` `Attachment`/`Attachment Removed` | `[]` |
| 6 | `info_logs` | array | `tabComment` `Info`/`Edit`/`Label` | `[]` |
| 7 | `like_logs` | array | `tabComment` `Like` | `[]` |
| 8 | `workflow_logs` | array | `tabComment` `Workflow` | `[]` |
| 9 | `doctype` | string | `doc.doctype` | `"KT Simple"` |
| 10 | `name` | string | `doc.name` | nama dokumen |
| 11 | `attachments` | array of `{name, file_name, file_url, file_type, file_size, is_private, attached_to_field, folder}` | `tabFile` | `[]` |
| 12 | `communications` | array | CTE `tabCommunication` + `tabCommunication Link`, limit 21, tanpa `Automated Message` | `[]` |
| 13 | `automated_messages` | array | sama, hanya `Automated Message` | `[]` |
| 14 | `versions` | array of `{name, owner, creation, data}` | `tabVersion`, `creation desc`, limit 10, hanya bila `track_changes` | `[]` setelah insert, berisi setelah update |
| 15 | `assignments` | array of `{name, owner, description, status}` (`allocated_to as owner`) | `tabToDo` | `[]` |
| 16 | `permissions` | object 14 hak (urutan `std_rights`) + hak custom | `get_doc_permissions` | lihat bawah |
| 17 | `shared` | array (semua kolom `tabDocShare`) | `share._get_users` | `[]` |
| 18 | `views` | array | `tabView Log`, hanya bila `track_views` | `[]` (meta) |
| 19 | `additional_timeline_content` | array | hook `additional_timeline_content` | `[]` |
| 20 | `milestones` | array of `{name, creation, owner, track_field, value}` | `tabMilestone`, `limit=0` (semua) | `[]` |
| 21 | `is_document_followed` | **string atau null** (nama baris `Document Follow`, bukan bool) | `frappe.db.exists("Document Follow", ...)` | `null` |
| 22 | `tags` | string (dipisah koma) | `tabTag Link`, hanya bila `has_tags(doctype)` | `""` |
| 23 | `document_email` | string atau null | `Email Account` dengan `enable_incoming=1` dan `enable_automatic_linking=1` | `null` |

`permissions` untuk Administrator [ORACLE]: `get_role_permissions` langsung `allow_everything` (semua hak = 1,
urutan `std_rights` + hak custom dari `tabPermission Type`), lalu `get_doc_permissions` men-set
`submit=0` bila `!is_submittable` dan `import=0` bila `!allow_import`. Hasilnya:

```json
{"select":1,"read":1,"write":1,"create":1,"delete":1,"submit":0,"cancel":1,"amend":1,"print":1,"email":1,"report":1,"import":0,"export":1,"share":1}
```

Perhatikan `cancel=1` dan `amend=1` walau tidak submittable (tidak dinolkan oleh upstream).

`user_info` [ORACLE + SOURCE]: kumpulan user dari `owner`, `modified_by`, `communications[].sender`,
`shared[].user`, `assignments[].owner`, `views[].owner`, semua `*_logs[].owner`, `comments[].owner`,
`versions[].owner`. Diambil dengan `get_all("User", {"name": ("in", users)}, ["full_name","user_image","name","email","time_zone"])`
(order `creation desc`); entri: `fullname = full_name or name`, `image = user_image` (null), `name`, `email`, `time_zone`.

Desk JS [SOURCE]: `form.js:2565–2568` memanggil `docinfo.communications.map`, `.comments.map`, `.versions.map`,
`.assignments.map`; `perm.js:115–132` membaca `docinfo.permissions` dan `docinfo.shared`; `toolbar.js` membaca
`is_document_followed`; `form_sidebar.js` membaca `tags`. Semua key harus ada dengan tipe di atas.

### 2.5 `POST /api/method/frappe.desk.form.save.savedocs`: parsing dan alur luar

Whitelist `methods=["POST","PUT"]`. GET → **403** `PermissionError` `"Not permitted"` [ORACLE]. Tanpa header
CSRF → **400** `CSRFTokenError` [ORACLE] (topik auth).

Body dari Desk [HAR]: `application/x-www-form-urlencoded; charset=UTF-8`, dua field: `doc` (string JSON) dan
`action` (`"Save"`). Contoh `doc` insert dari Desk:

```json
{"docstatus":0,"doctype":"KT Simple","name":"new-kt-simple-gkrgakyqkt","__islocal":1,"__unsaved":1,"owner":"Administrator","status":"Open","title":"HAR"}
```

Untuk update, Desk mengirim `frm.doc` apa adanya: semua key yang ia terima dari `getdoc` (null sudah tidak ada),
nilai yang diubah, `__unsaved: 1`, dan `__last_sync_on` (string ISO dari `Date`) [SOURCE `sync.js:28`, `save.js:26`].

Langkah `savedocs` (`save.py:16–55`):

1. `doc = frappe.get_doc(json.loads(doc))` → `Document(**dict)`: `init_from_dict` (semua key masuk `__dict__`,
   kecuali `RESERVED_KEYWORDS` = `doctype, flags, _parent_doc, _doc_before_save, _action, dont_update_if_missing`
   + cached property, `document.py:3724–3733`; `doctype` di-set terpisah), `init_child_tables`, `init_valid_columns`: `docstatus` default `0`, `idx` default
   `0`, setiap valid column yang tidak ada di payload diisi `None` [SOURCE `document.py:2705–2716`].
2. `capture_doc(doc, action)` (telemetri; tanpa efek).
3. Bila `doc.__islocal` truthy **dan** `doc.name` diawali `"new-kt-simple"` (`"new-" + doctype.lower().replace(" ", "-")`)
   → `doc.__temporary_name = doc.name` (untuk `relink_mismatched_files`). `name` harus string; `__islocal` tanpa
   `name` → `AttributeError` (500) [SOURCE].
4. `set_local_name(doc)`: bila `__islocal` → `doc.localname = doc.name`, `doc.name = None`. Bila ada `__newname`
   → `doc.name = __newname` (lalu diabaikan oleh naming hash, lihat 2.7).
5. `doc.docstatus` dipaksa dari `action`: `Save`→0, `Submit`/`Update`→1, `Cancel`→2. Nilai `docstatus` dari klien diabaikan.
6. `Save` → `doc.save()`; `save()` → `_save()`; bila `__islocal` atau `name` kosong → `insert()` (2.6),
   selain itu jalur update (2.8).
7. `run_onload(doc)` → `__onload = {}` (tidak muncul).
8. `send_updated_docs(doc)`: `get_docinfo(doc)` (sesudah simpan, jadi `versions` sudah memuat Version baru),
   `apply_fieldlevel_read_permissions()`, `d = doc.as_dict()` (**dengan null**), `d["localname"] = doc.localname`
   bila atribut ada, `frappe.response.docs.append(d)`.
9. `add_data_to_monitor` (no-op, monitor mati).
10. `frappe.msgprint(_("Saved"), indicator="green", alert=True)` → `message_log`.
11. Return `None` → tidak ada key `message`. `make_logs` menulis `_server_messages`.

Bentuk respons: key berurutan `docs`, `docinfo`, `_server_messages` [ORACLE]. Tidak ada `_link_titles`.
`_server_messages` adalah **string** JSON berisi array **string** JSON (dua lapis encode, `orjson`, tanpa spasi):

```text
"[\"{\\\"message\\\":\\\"Saved\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"green\\\",\\\"alert\\\":1}\"]"
```

Urutan key pesan dari `msgprint` (`messages.py:11–109`): `message`, `as_table` (bool `false`, karena `str` adalah
`Sequence`), `title` (`"Message"`), `indicator` (bila ada), `alert` (int `1`), `raise_exception` (int `1`, hanya
bila throw), `__frappe_exc_id` (hash 56 hex, hanya bila throw).

### 2.6 Insert (`Document.insert`, `document.py:677–766`)

Urutan persis, dengan efek untuk KT Simple:

1. `flags.in_print` → return (tidak). `flags.notifications_executed = []`.
2. `set("__islocal", True)`.
3. `_set_defaults()`: dokumen baru → `frappe.new_doc("KT Simple", as_dict=True)` (template di-cache per request,
   `create_new.py:34–49`) lalu `update_if_missing`: set key yang **di dokumen bernilai `None`** dengan nilai template
   yang **bukan `None`**. Template KT Simple: `owner=<session user>`, `docstatus=0`, `idx=0`, `status="Open"`
   (default DocField), `__islocal=1`, `__unsaved=1`; field lain `None` (`title` sebagai `title_field` sengaja tidak
   diberi static default; `user` Link ke `User` tidak memakai user default). Jadi `status` absen → `"Open"`,
   tapi `status: ""` **tetap `""`** [ORACLE via console, rollback].
4. `set_user_and_timestamp()`: `_original_modified = modified` (None); `modified = now()`;
   `modified_by = session.user`; karena baru: `creation = modified` (string yang sama), `owner = modified_by`
   (menimpa `owner` dari klien). Child: ikut. `frappe.flags.currently_saving.append(...)`.
5. `set_docstatus()` (propagasi ke child).
6. `check_permission("create")` (M1: Administrator lolos).
7. `check_if_latest()`: `load_doc_before_save` → baru, `_doc_before_save=None`; `_action="save"`;
   `check_docstatus_transition(0)`: docstatus 0 → `_action="save"`; 1 → `"submit"`; 2 → `DocstatusTransitionError`.
8. `_validate_links()`: tiap Link berisi nilai → `get_value(<options>, value, ["name", ...fetch_from])`; tidak
   ada → `LinkValidationError "Could not find {Label}: {value}"` (417) [ORACLE]. Ada → nilai field **diganti** dengan
   `name` dari DB (kanonisasi huruf besar/kecil, MariaDB case-insensitive) [SOURCE `document.py:3131–3133`].
9. `run_method("before_insert")` (tanpa controller; hook `doc_events` tidak ada untuk event ini).
10. `set_new_name()` → `naming.set_new_name` (2.7). `flags.name_set=True`.
11. `set_parent_in_children()`; `validate_higher_perm_levels()` (return untuk Administrator).
12. `flags.in_insert=True`; `run_before_save_methods()`: `reset_seen` (no-op, `track_seen=0`),
    `before_validate`, `validate`, `before_save` (semua tanpa efek), `set_title_field()` (no-op: `title` tanpa
    `options`/`default`).
13. `_validate()` (`document.py:1072–1102`), berurutan: `_validate_mandatory` → `_validate_data_fields`
    (opsi Email/Name/Phone/URL/IBAN; KT Simple tidak punya) → `_validate_selects` (status) → `_validate_non_negative`
    → `_fix_rating_value` → `_validate_code_fields` → `_sync_autoname_field` → `_extract_images_from_text_editor`
    (`notes`) → `_sanitize_content` → `_save_passwords` → `validate_workflow` → `_validate_length`. Lalu karena baru:
    `_user_tags, _assign, _liked_by, _seen` di-set `None`.
14. `set_docstatus()`; `flags.in_insert=False`.
15. `db_insert()` (lihat 4). Duplikat PK + autoname hash → `_handle_hash_conflict`: `name=None`, ulang `db_insert`
    (yang memanggil `set_new_name` lagi), maksimal 5 kali. Lalu `__islocal=False`.
16. Child `db_insert` (tidak ada). `reset_computed_child_tables`.
17. `run_method("after_insert")` (hook `*`: `frappe.flow.triggers.dispatch`, tanpa trigger → no-op).
18. `flags.in_insert=True`; `amended_from` (tidak); `relink_mismatched_files` (tidak ada field Attach → no-op).
19. `run_post_save_methods()`: `on_update` (hook `*` bawaan frappe, semuanya no-op untuk KT Simple, lihat 6),
    `clear_cache()` (Redis), `notify_update()` (realtime, after commit), `update_global_search` (tidak ada field
    `in_global_search` → no-op), `save_version()` → `frappe.new_doc("Version")` lalu **return tanpa insert**
    karena tidak ada `_doc_before_save`, tidak ada `amended_from`, tidak ada `flags.updater_reference`
    (`document.py:1928–1931`) [ORACLE: tidak ada baris Version setelah insert], `on_change` (hook milestone tracker,
    no-op), hapus dari `currently_saving`.
20. `flags.in_insert=False`; hapus atribut `__islocal` dan `__unsaved`.
21. Bila `User.follow_created_documents` user sesi truthy → `Document Follow`. Administrator: `0` → tidak.

### 2.7 Naming `autoname: "hash"` [ORACLE + SOURCE]

`naming.set_new_name` (`naming.py:141–198`): `run_method("before_naming")`; karena autoname bukan
`prompt`/`uuid` → `doc.name = None` (apa pun yang dikirim, termasuk `__newname`); bukan autoincrement/UUID;
tidak ada `amended_from`; tidak single; Document Naming Rule (tidak ada); `run_method("autoname")` (tidak ada);
`set_name_from_naming_options("hash", doc)` tidak cocok cabang mana pun (`field:`, `naming_series:`, `prompt`,
`format:`, `#`); fallback `make_autoname("hash")`; lalu `validate_name` (strip, tolak awalan `"New KT Simple"`,
tolak sama dengan nama doctype, tolak `<` `>`).

`make_autoname("hash")` = `(_get_timestamp_prefix() + _generate_random_string(7))[:10]`:

- `_get_timestamp_prefix()` = `request_part + ts_part`.
  - `ts = int(time.time() * 10) % 32**4` (desidetik epoch UTC).
  - `ts_part` = 3 karakter terakhir `base32hexencode(ts.to_bytes(5, "big"))`, huruf kecil. Setara: tiga digit
    base32hex dari 15 bit terbawah `ts` (`(ts>>10)&31`, `(ts>>5)&31`, `ts&31`). Berulang tiap 32^3 desidetik (~54,6 menit).
  - `request_part` = karakter terakhir `get_trace_id()` (UUID4 dari `frappe.local.monitor`), **hanya bila
    `frappe.conf.monitor` aktif**. Di oracle mati → string kosong.
- `_generate_random_string(7)` = 7 karakter pertama `base32hexencode(token_bytes(7))`, huruf kecil.
- Alfabet: `0123456789abcdefghijklmnopqrstuv` (base32hex, 32 simbol). Panjang selalu 10.
  Dengan monitor aktif: 1 + 3 + 7 = 11 dipotong ke 10 (sisa 6 acak).

Bukti [ORACLE]: insert pada `Date: Mon, 07 Dec 2026 03:51:00 GMT` (≈ 03:51:00.85 UTC) menghasilkan `grg0st7bd1`;
perhitungan `ts_part` untuk 03:51:00.80–03:51:00.85 UTC = `grg`. Nama Version juga hash (`h4jpomseo8`, dsb.).

### 2.8 Update (`Document._save`, `document.py:798–857`)

1. `flags.ignore_version = frappe.in_test` (False di produksi).
2. `check_if_locked()`: lock file dokumen (queue) — tidak ada.
3. `_set_defaults()`: bukan baru → hanya child baru (tidak ada).
4. `_restore_masked_fields_from_db()`: return untuk Administrator.
5. `check_permission("write")`.
6. `set_user_and_timestamp()`: `_original_modified = modified` dari klien; `modified = now()`; `modified_by = user`.
   `creation`/`owner` **tidak** disentuh (tetap nilai dari klien).
7. `set_docstatus()`.
8. `check_if_latest()`: `load_doc_before_save(raise_exception=True)` →
   `SELECT * FROM \`tabKT Simple\` WHERE \`name\` = %s FOR UPDATE` [ORACLE trace]. Tidak ada → `DoesNotExistError`.
   Lalu `get_datetime(previous.modified) != get_datetime(_original_modified)` →
   `TimestampMismatchError` (417) dengan pesan
   `"Error: {name} ({doctype}) has been modified after you have opened it. Please refresh to get the latest document."` [ORACLE].
   Lalu `check_docstatus_transition(previous.docstatus)`: 0→0 = `_action="save"`.
9. `set_parent_in_children()`, `set_name_in_children()`, `validate_higher_perm_levels()`, `_validate_links()`,
   `run_before_save_methods()`.
10. `_validate()` (sama dengan insert) dan karena bukan baru: `validate_set_only_once()`. Field set-once selalu
    mencakup `standard_set_once_fields` = `creation` (Datetime) dan `owner` (Data) (`meta.py:140–143`).
    Datetime dibandingkan via `get_datetime` bila keduanya truthy; selain itu `str(value) != str(original)`.
    Payload tanpa `creation` → `CannotChangeConstantError "Value cannot be changed for <strong>Created On</strong>"`
    [ORACLE via console, rollback].
11. `set_docstatus()`; `db_update()` (lihat 4): **semua** valid column kecuali `name` ditulis dari isi dokumen.
    Field yang tidak dikirim klien bernilai `None` → kolom jadi `NULL` / `0` / `0.0` [ORACLE via console, rollback].
12. `update_children()` (tidak ada tabel), `reset_computed_child_tables()`.
13. `run_post_save_methods()`: sama dengan insert, tetapi `save_version()` kini punya `_doc_before_save` →
    `Version.set_diff` → bila ada diff, `version.insert(ignore_permissions=True)` (2.10).
14. Hapus `__unsaved`.

### 2.9 Timestamp, default, angka

**Timestamp** [ORACLE]: `now()` = `now_datetime().strftime("%Y-%m-%d %H:%M:%S.%f")`, dengan
`now_datetime() = datetime.now(ZoneInfo(System Settings.time_zone)).replace(tzinfo=None)`. Jadi naive, zona
Asia/Jakarta, **selalu 6 digit mikrodetik** (contoh `Date: ... 03:51:00 GMT` → `creation "2026-12-07 10:51:00.855930"`).
Saat insert, `creation == modified` (string yang sama). Baris Version punya `now()` sendiri, beberapa ms setelah
`modified` dokumen (`10:51:29.978348` vs Version `10:51:29.981169`). Kolom `datetime(6)`.

**Nilai default kolom**:

| Kolom | Insert tanpa nilai dari klien | Sumber |
| --- | --- | --- |
| `docstatus` | `0` (int) | `init_valid_columns` / dipaksa `action` |
| `idx` | `0` | `init_valid_columns` |
| `qty` (Int) | `0` | `cint(None)` di `get_valid_dict` |
| `rate`, `amount` (Currency) | `0.0` | `flt(None)` di `get_valid_dict` |
| `status` (Select, default `Open`) | `"Open"` bila absen/`null`; `""` bila dikirim `""` | `_set_defaults` |
| `posting_date`, `user`, `notes`, `secret_note`, `title` | `null` | — |
| `owner`, `modified_by` | user sesi | `set_user_and_timestamp` |

[ORACLE] insert `research-insert-2` tanpa `qty`/`rate`: respons `"qty":0,"rate":0.0,"amount":0.0`.

**Pembulatan Currency/Float** [ORACLE]: base `Document` **tidak membulatkan** saat simpan. `flt()` di
`get_valid_dict` dipanggil tanpa `precision`. Pembulatan hanya terjadi bila controller memanggil
`round_floats_in`/`flt(x, precision)` (KT Simple tidak punya controller). Kolom `decimal(21,9)` membulatkan di DB.
Bukti: kirim `rate=12.345678` → respons `12.345678`, DB `12.345678000`; kirim `rate=1.1234567891234` → respons
**`1.1234567891234`** (in-memory), DB `1.123456789`, `getdoc` berikutnya `1.123456789`.

Presisi per field (`meta.py:get_field_precision`) hanya dipakai untuk **format** (Version, print), bukan simpan:
`df.precision` bila diisi; Currency → `currency_precision` System Settings bila tidak kosong, selain itu presisi
`number_format` (`#.###,##` → 2; kecuali `use_number_format_from_currency`); Float/Percent →
`cint(float_precision) or 3` (= 3). `flt(s, precision)` memakai `rounded(num, precision, method)` dengan method
dari System Settings `rounding_method` (oracle: `Banker's Rounding` → `_bankers_rounding`). `flt` membuang koma
dari string (`"10,500.5"` → `10500.5`), dan mengembalikan `0.0` bila gagal parse. `cint` mencoba `int(s)` lalu
`int(float(s))`, gagal → `0`.

### 2.10 `track_changes` → `tabVersion`

`save_version` (`document.py:1911–1934`) dilewati bila `track_changes=0`, doctype `Version`,
`flags.ignore_version`, `in_install`, atau (`in_patch` dan dokumen baru). Insert tanpa `updater_reference` → tidak
ada Version [ORACLE]. Update → `Version.set_diff(old, new)` → `get_diff` (`version.py:102–225`):

1. `out = {changed: [], added: [], removed: [], row_changed: [], data_import: flags.via_data_import,
   updater_reference: flags.updater_reference}`.
2. Untuk tiap `df` di `new.meta.fields` (urutan meta), lewati fieldtype no-value non-tabel (Column Break dll.) dan
   field virtual:
   - `old_value, new_value = old.get(f), new.get(f)`. `old` dimuat dari DB (Int `int`, Currency `float`,
     Date `datetime.date`); `new` adalah isi dokumen in-memory (nilai dari klien, belum dikoersi).
   - Link/Dynamic Link: keduanya `cstr()` → `None` jadi `""`.
   - Datetime fields: `old is None and new == ""` → `new = None`.
   - Bila `old_value != new_value` (perbandingan Python: `0 == 0.0`, `date != "2026-12-07"`): untuk fieldtype yang
     **bukan** `Markdown Editor`/`Text Editor`/`Code`/`HTML Editor`, ganti nilai yang **truthy** dengan
     `get_formatted()` (nilai falsy dibiarkan mentah). Bila setelah format masih beda → append tuple
     `(fieldname, old, new)`. (Kasus Link ke doctype dengan `show_title_field_in_link` memakai title; tidak relevan.)
3. Lalu `name` dan `docstatus` (nilai mentah) bila berubah.
4. Bila semua list kosong → tidak ada Version.
5. `data = frappe.as_json(diff, indent=None, separators=(",", ":"))` = `json.dumps(sort_keys=True,
   ensure_ascii=True, default=json_handler)`. Key terurut alfabet: `added, changed, data_import, removed,
   row_changed, updater_reference`. Non-ASCII di-escape `\uXXXX`.
6. `ref_doctype`, `docname` di-set; `version.insert(ignore_permissions=True)` (insert penuh: naming hash sendiri,
   validasi Link `ref_doctype` → `SELECT name FROM tabDocType WHERE name='KT Simple' LIMIT 1`, timestamp sendiri).

Format nilai (`get_formatted` → `formatters.format_value`) untuk fieldtype KT Simple [ORACLE]:

| Fieldtype | Format | Contoh nyata |
| --- | --- | --- |
| Int | `cstr(cint(v))` | `["qty","3","5"]`, `["qty",0,"3"]` (old `0` falsy → mentah) |
| Currency | `fmt_money(v, precision=2, currency=IDR)` → `"Rp 1.000,50"` | `["rate","Rp 12,35","Rp 1.000,50"]`, `["amount",0.0,"Rp 42,00"]` |
| Data | apa adanya | `["title","research-insert-1","research-insert-1b"]` |
| Select | `_(value)` (terjemahan; `en` = sama) | `["status","Open","Closed"]` |
| Link | apa adanya (tanpa `__link_titles`) | `["user","","Administrator"]` |
| Date | `format_date` dengan `date_format` user/sistem `dd-mm-yyyy` (babel, locale `en`) | `["posting_date",null,"07-12-2026"]` |
| Text Editor | **tidak diformat** (blacklist) | `["notes",null,"<p>halo dunia</p>"]` |

`fmt_money` (`data.py:1416–1500`) untuk kasus oracle: `number_format=#.###,##` → `(decimal=",", thousands=".",
precision=2)`; `amount = "%.*f" % (2, round(flt(amount), 2))`; bagian bulat dikelompokkan per 3 dengan `"."`;
desimal disambung dengan `","`; minus di depan bila `< 0` (kecuali hasil `"0"`); simbol: `f"{symbol} {amount}"`
(`symbol_on_right=0`), kecuali global default `hide_currency_symbol` ∈ `("1","Yes")`. Cabang `precision > 2`
memakai `fraction_units` Currency (tidak terpakai di oracle).

### 2.11 Validasi saat gagal (referensi, bagian c)

Semua turunan `ValidationError` → HTTP **417 EXPECTATION FAILED** [ORACLE]. Transaksi di-rollback; nama hash yang
sudah dibuat terbuang. Bentuk body: `exception` (string `"<modul.Kelas>: <pesan>"`), `exc_type`, `exc`
(traceback Python, ada karena setelan traceback oracle; Karat: DEV-1), `_server_messages`. Tidak ada `docs`.

| Kasus | `exc_type` | `_server_messages[0]` |
| --- | --- | --- |
| `title` kosong (mandatory) | `MandatoryError` | `{"message":"Error: Value missing for KT Simple: Title","as_table":false,"title":"Message"}` (tanpa indicator, tanpa `raise_exception`) |
| `modified` basi | `TimestampMismatchError` | `{"message":"Error: grg0st7bd1 (KT Simple) has been modified after you have opened it. Please refresh to get the latest document.","as_table":false,"title":"Message","indicator":"red","raise_exception":1,"__frappe_exc_id":"<hash>"}` |
| `status: "Foo"` | `ValidationError` | `{"message":" Status cannot be \"Foo\". It should be one of \"Open\", \"Closed\"",...,"indicator":"red","raise_exception":1,"__frappe_exc_id":"<hash>"}` (perhatikan **spasi di depan**) |
| `user` tidak ada | `LinkValidationError` | `{"message":"Could not find User: nobody@example.com",...,"indicator":"red","raise_exception":1,...}` |

Mandatory (`document.py:1465–1486`, `3055–3099`): untuk tiap DocField `reqd=1`, hilang bila nilai `None`/`[]`
atau tidak punya konten (`strip_html(cstr(v)).strip()` kosong; Text Editor/Code-HTML dianggap berisi bila ada teks
atau `<img`; Check selalu berisi). Tiap yang hilang → `msgprint(msg)` (tanpa raise, tanpa indicator), lalu
`raise MandatoryError("[{doctype}, {name}]: {fieldnames dipisah ', '}")`. Karena naming terjadi **sebelum**
`_validate`, `name` di pesan exception adalah hash baru: `"[KT Simple, hq5ojahlv2]: title"` [ORACLE].

Select (`3224–3252`): dilewati bila nilai falsy atau opsi kosong; nilai di-`strip()` dan disimpan; tidak ada di opsi →
`frappe.throw(_('{0} {1} cannot be "{2}". It should be one of "{3}"').format(prefix, label, value, '", "'.join(options)))`
dengan `prefix=""` untuk parent (sumber spasi di depan).

Length (`3324–3357`): untuk kolom `varchar` → `len(cstr(value)) > (df.length or 140)` →
`CharacterLengthExceededError "{KT Simple} {name}: '<strong>{Label}</strong>' ({value}) will get truncated, as max characters allowed is {max}"`;
untuk `int` → `abs(cint(value)) > 2**31-1`. [SOURCE]

---

## 3. Contoh request/response nyata dari oracle

Semua ditangkap 2026-12-07 dengan curl ke `http://127.0.0.1:8020` + `Host: oracle.localhost`, login Administrator.
`sid` dan CSRF disamarkan. Header nginx (`Server`, `Connection`, `X-Frame-Options`, `Strict-Transport-Security`,
`X-Content-Type-Options`, `X-XSS-Protection`, `Referrer-Policy`) selalu ada dan tidak diulang. `Vary: Accept-Encoding`
datang dari `gzip on` nginx (`/etc/nginx/conf.d/frappe.conf`), bukan dari Frappe.

### 3.1 getdoc dokumen yang ada (`kt-simple-seed-1`)

```http
GET /api/method/frappe.desk.form.load.getdoc?doctype=KT%20Simple&name=kt-simple-seed-1&_=1
Host: oracle.localhost
Accept: application/json
X-Frappe-CSRF-Token: <CSRF>
Cookie: sid=<SID>
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 1019
Vary: Accept-Encoding
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 05:50:11 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
```

```json
{"docs":[{"name":"kt-simple-seed-1","owner":"Administrator","creation":"2026-12-07 07:49:49.081963","modified":"2026-12-07 07:49:49.081963","modified_by":"Administrator","docstatus":0,"idx":0,"title":"Alpha","qty":1,"rate":1000.5,"amount":0.0,"status":"Open","doctype":"KT Simple"}],"docinfo":{"user_info":{"Administrator":{"fullname":"Administrator","image":null,"name":"Administrator","email":"admin@example.com","time_zone":"Asia/Jakarta"}},"comments":[],"share_logs":[],"assignment_logs":[],"attachment_logs":[],"info_logs":[],"like_logs":[],"workflow_logs":[],"doctype":"KT Simple","name":"kt-simple-seed-1","attachments":[],"communications":[],"automated_messages":[],"versions":[],"assignments":[],"permissions":{"select":1,"read":1,"write":1,"create":1,"delete":1,"submit":0,"cancel":1,"amend":1,"print":1,"email":1,"report":1,"import":0,"export":1,"share":1},"shared":[],"views":[],"additional_timeline_content":[],"milestones":[],"is_document_followed":null,"tags":"","document_email":null},"_link_titles":{}}
```

Catatan: `posting_date`, `user`, `notes`, `secret_note` (semua NULL di DB) **tidak ada**. Baris DB:
`rate=1000.500000000`, `amount=0.000000000`.

getdoc setelah dokumen diubah (dokumen riset `grg0st7bd1`, 3 Version): `docs[0]` =
`{"name":"grg0st7bd1",...,"qty":7,"rate":1.123456789,"amount":42.0,"status":"Closed","posting_date":"2026-12-07","user":"Administrator","notes":"<p>halo dunia</p>","doctype":"KT Simple"}`,
`docinfo.versions` berisi 3 entri `{name, owner, creation, data}` terbaru dulu, `_link_titles: {}` walau `user` terisi.

### 3.2 getdoc dokumen yang tidak ada / `name=new`

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 14
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 05:52:54 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax

{"message":[]}
```

Sama untuk `name=does-not-exist`. Tidak ada `_server_messages`.

### 3.3 savedocs insert

```http
POST /api/method/frappe.desk.form.save.savedocs
Host: oracle.localhost
Accept: application/json
Content-Type: application/x-www-form-urlencoded; charset=UTF-8
X-Frappe-CSRF-Token: <CSRF>
Cookie: sid=<SID>

doc=<urlencoded {"docstatus":0,"doctype":"KT Simple","name":"new-kt-simple-mmmmmmmmmm","__islocal":1,"__unsaved":1,"owner":"Administrator","status":"Open","title":"research-insert-2"}>&action=Save
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Vary: Accept-Encoding
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=...; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
```

```json
{"docs":[{"name":"li6peim4bc","owner":"Administrator","creation":"2026-12-07 10:59:03.005858","modified":"2026-12-07 10:59:03.005858","modified_by":"Administrator","docstatus":0,"idx":0,"title":"research-insert-2","qty":0,"rate":0.0,"amount":0.0,"status":"Open","posting_date":null,"user":null,"notes":null,"secret_note":null,"doctype":"KT Simple","localname":"new-kt-simple-mmmmmmmmmm"}],"docinfo":{"user_info":{"Administrator":{"fullname":"Administrator","image":null,"name":"Administrator","email":"admin@example.com","time_zone":"Asia/Jakarta"}},"comments":[],"share_logs":[],"assignment_logs":[],"attachment_logs":[],"info_logs":[],"like_logs":[],"workflow_logs":[],"doctype":"KT Simple","name":"li6peim4bc","attachments":[],"communications":[],"automated_messages":[],"versions":[],"assignments":[],"permissions":{"select":1,"read":1,"write":1,"create":1,"delete":1,"submit":0,"cancel":1,"amend":1,"print":1,"email":1,"report":1,"import":0,"export":1,"share":1},"shared":[],"views":[],"additional_timeline_content":[],"milestones":[],"is_document_followed":null,"tags":"","document_email":null},"_server_messages":"[\"{\\\"message\\\":\\\"Saved\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"green\\\",\\\"alert\\\":1}\"]"}
```

Insert lain dengan `"qty":3,"rate":12.345678` (`research-insert-1` → `grg0st7bd1`): respons `"qty":3,"rate":12.345678,"amount":0.0`.

Baris DB setelah insert (`li6peim4bc`): `creation=modified=2026-12-07 10:59:03.005858`, `modified_by=owner=Administrator`,
`docstatus=0`, `idx=0`, `title=research-insert-2`, `qty=0`, `rate=0.000000000`, `amount=0.000000000`,
`status=Open`, sisanya NULL (termasuk `_user_tags`, `_comments`, `_assign`, `_liked_by`). `tabVersion`: **0 baris**.

### 3.4 savedocs update

Request: body sama, `doc` =

```json
{"name":"li6peim4bc","owner":"Administrator","creation":"2026-12-07 10:59:03.005858","modified":"2026-12-07 10:59:03.005858","modified_by":"Administrator","docstatus":0,"idx":0,"title":"research-insert-2","qty":3,"rate":0,"amount":0,"status":"Open","doctype":"KT Simple","__unsaved":1}
```

Respons 200 (header sama dengan 3.3):

```json
{"docs":[{"name":"li6peim4bc","owner":"Administrator","creation":"2026-12-07 10:59:03.005858","modified":"2026-12-07 10:59:03.138759","modified_by":"Administrator","docstatus":0,"idx":0,"title":"research-insert-2","qty":3,"rate":0.0,"amount":0.0,"status":"Open","posting_date":null,"user":null,"notes":null,"secret_note":null,"doctype":"KT Simple"}],"docinfo":{"user_info":{"Administrator":{"fullname":"Administrator","image":null,"name":"Administrator","email":"admin@example.com","time_zone":"Asia/Jakarta"}},"comments":[],"share_logs":[],"assignment_logs":[],"attachment_logs":[],"info_logs":[],"like_logs":[],"workflow_logs":[],"doctype":"KT Simple","name":"li6peim4bc","attachments":[],"communications":[],"automated_messages":[],"versions":[{"name":"li72664ehj","owner":"Administrator","creation":"2026-12-07 10:59:03.141507","data":"{\"added\":[],\"changed\":[[\"qty\",0,\"3\"]],\"data_import\":null,\"removed\":[],\"row_changed\":[],\"updater_reference\":null}"}],"assignments":[],"permissions":{"select":1,"read":1,"write":1,"create":1,"delete":1,"submit":0,"cancel":1,"amend":1,"print":1,"email":1,"report":1,"import":0,"export":1,"share":1},"shared":[],"views":[],"additional_timeline_content":[],"milestones":[],"is_document_followed":null,"tags":"","document_email":null},"_server_messages":"[\"{\\\"message\\\":\\\"Saved\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"green\\\",\\\"alert\\\":1}\"]"}
```

Tidak ada `localname`. Baris `tabVersion` yang tercipta:

```text
name=li72664ehj creation=modified=2026-12-07 10:59:03.141507 modified_by=owner=Administrator docstatus=0 idx=0
ref_doctype=KT Simple docname=li6peim4bc
data={"added":[],"changed":[["qty",0,"3"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}
_user_tags=_comments=_assign=_liked_by=NULL
```

Update lain pada `grg0st7bd1` (nilai Version `data` persis dari DB):

```text
qty 3→5:  {"added":[],"changed":[["qty","3","5"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}
multi:    {"added":[],"changed":[["title","research-insert-1","research-insert-1b"],["rate","Rp 12,35","Rp 1.000,50"],["status","Open","Closed"],["posting_date",null,"07-12-2026"],["user","","Administrator"],["notes",null,"<p>halo dunia</p>"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}
numeric:  {"added":[],"changed":[["qty","5","7"],["rate","Rp 1.000,50","Rp 1,12"],["amount",0.0,"Rp 42,00"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}
```

Pada update "multi", klien mengirim `notes="<p>halo <script>x</script>dunia</p>"`; respons dan DB berisi
`"<p>halo dunia</p>"` (tag dan isi `<script>` dibuang oleh `sanitize_html`/nh3). Pada update "numeric", klien
mengirim `"qty":"7"` (string) → respons `7`; `"amount":42` → `42.0` (field `read_only` tetap tersimpan, tidak ada
penegakan server); `"rate":1.1234567891234` → respons `1.1234567891234`, DB `1.123456789`.

### 3.5 savedocs gagal mandatory

Request `doc={"docstatus":0,"doctype":"KT Simple","name":"new-kt-simple-zzzzzzzzzz","__islocal":1,"__unsaved":1,"owner":"Administrator","status":"Open","qty":1}`.

```http
HTTP/1.1 417 EXPECTATION FAILED
Content-Type: application/json
Content-Length: 2054
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 05:52:38 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
```

```json
{"exception":"frappe.exceptions.MandatoryError: [KT Simple, hq5ojahlv2]: title","exc_type":"MandatoryError","exc":"[\"Traceback ... <dipotong>\"]","_server_messages":"[\"{\\\"message\\\":\\\"Error: Value missing for KT Simple: Title\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\"}\"]"}
```

Urutan key error: `exception`, `exc_type`, `exc`, `_server_messages`.

---

## 4. Query DB yang terlibat

Ditangkap [ORACLE] dengan membungkus `frappe.db.sql` di `bench console`, lalu `rollback` (DB dicek tidak berubah).
Sebagian query hilang pada panggilan berikutnya karena cache (`client_cache`/Redis/`frappe.local`): `Permission
Type`, `Tag Link`, `Email Account`, Notification, Webhook, Document Naming Rule. Karat M1 tanpa cache boleh menjalankan
query-nya setiap kali; hasil harus sama.

### 4.1 getdoc (`kt-simple-seed-1`), urutan nyata

1. `SELECT module, custom, is_tree FROM tabDocType WHERE name='KT Simple' ...` (pemuatan controller).
2. `SELECT * FROM \`tabKT Simple\` WHERE \`name\` = %s`.
3. CTE komunikasi: `WITH part1 AS (SELECT C.name, C.communication_type, C.communication_medium, C.communication_date,
   C.content, C.sender, C.sender_full_name, C.cc, C.bcc, C.creation AS creation, C.subject, C.delivery_status,
   C._liked_by, C.reference_doctype, C.reference_name, C.read_by_recipient, C.recipients FROM tabCommunication C
   WHERE C.communication_type IN ('Communication','Automated Message') AND C.reference_doctype=%(doctype)s AND
   C.reference_name=%(name)s ORDER BY C.communication_date DESC LIMIT %(cte_limit)s), part2 AS (... INNER JOIN
   \`tabCommunication Link\` ... link_doctype/link_name ...) SELECT * FROM (part1 UNION part2) combined ORDER BY
   communication_date DESC LIMIT 21 OFFSET 0`.
4. `SELECT DISTINCT comment_type FROM tabComment WHERE reference_doctype=? AND reference_name=? ORDER BY creation DESC`
   (bila ada tipe yang diizinkan, query kedua: `SELECT name, creation, content, owner, comment_type, published FROM
   tabComment WHERE ... AND comment_type IN (...)`; tidak terjadi karena kosong).
5. `SELECT name, file_name, file_url, file_type, file_size, is_private, attached_to_field, folder FROM tabFile WHERE
   attached_to_name=? AND attached_to_doctype=? ORDER BY creation DESC`.
6. `SELECT name, owner, creation, data FROM tabVersion WHERE ref_doctype=? AND docname=? ORDER BY creation DESC LIMIT 10`.
7. `SELECT name, allocated_to owner, description, status FROM tabToDo WHERE reference_type=? AND reference_name=?
   AND IFNULL(status,'') NOT IN ('Cancelled','Closed') AND allocated_to<>'' ORDER BY creation DESC`.
8. `SELECT perm_type, doc_type FROM \`tabPermission Type\` ORDER BY perm_type ASC`.
9. `SELECT * FROM tabDocShare WHERE share_doctype=? AND share_name=? ORDER BY creation DESC`.
10. `SELECT name, creation, owner, track_field, value FROM tabMilestone WHERE reference_type=? AND reference_name=? ORDER BY creation DESC`.
11. `SELECT name FROM \`tabDocument Follow\` WHERE ref_doctype=? AND ref_docname=? AND user=? LIMIT 1`.
12. `SELECT name FROM \`tabTag Link\` WHERE document_type=? LIMIT 1` (bila ada → query `tag` per dokumen).
13. `SELECT email_id FROM \`tabEmail Account\` WHERE enable_incoming=1 AND enable_automatic_linking=1 ORDER BY creation DESC LIMIT 1`.
14. `SELECT full_name, user_image, name, email, time_zone FROM tabUser WHERE name IN (?) ORDER BY creation DESC`.

`View Log` tidak di-query karena `track_views=0`. Link title tidak di-query karena `User.show_title_field_in_link=0`.

### 4.2 savedocs insert, urutan nyata

1. `SELECT module, custom, is_tree FROM tabDocType WHERE name='KT Simple' ...`.
2. `SELECT creation FROM tabUser WHERE name='Administrator' ...` (dari `get_cached_value` untuk
   `follow_created_documents`; tidak berpengaruh ke hasil).
3. **Insert dokumen**, kolom persis dan berurutan:

   ```sql
   INSERT INTO `tabKT Simple` (`name`, `owner`, `creation`, `modified`, `modified_by`, `docstatus`, `idx`, `title`, `qty`, `rate`, `amount`, `status`, `posting_date`, `user`, `notes`, `secret_note`)
   VALUES (%s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s)
   -- ['if6dqehotk', 'Administrator', '2026-12-07 10:53:46.165270', '2026-12-07 10:53:46.165270', 'Administrator', 0, 0, 'research-trace-insert', 3, 0.0, 0.0, 'Open', None, None, None, None]
   ```

   `_user_tags`, `_comments`, `_assign`, `_liked_by` tidak ikut (bukan valid field).
4. `SELECT module, custom, is_tree FROM tabDocType WHERE name='Version' ...` (`frappe.new_doc("Version")` di `save_version`; tanpa insert).
5. Query docinfo 3–14 di 4.1 (untuk nama baru).

Validasi Link (`user`) menambah `SELECT name FROM tabUser WHERE name=? ...` bila `user` terisi.

### 4.3 savedocs update, urutan nyata

1. `SELECT * FROM \`tabKT Simple\` WHERE \`name\` = %s FOR UPDATE` (`load_doc_before_save`).
2. `SELECT name FROM tabUser WHERE name='Administrator' LIMIT 1` (validasi Link `user`).
3. **Update dokumen**, semua valid column kecuali `name`:

   ```sql
   UPDATE `tabKT Simple` SET `owner`=%s, `creation`=%s, `modified`=%s, `modified_by`=%s, `docstatus`=%s, `idx`=%s, `title`=%s, `qty`=%s, `rate`=%s, `amount`=%s, `status`=%s, `posting_date`=%s, `user`=%s, `notes`=%s, `secret_note`=%s WHERE `name`=%s
   ```

4. `SELECT name FROM tabDocType WHERE name='KT Simple' LIMIT 1` (validasi Link `ref_doctype` milik Version).
5. **Insert Version**:

   ```sql
   INSERT INTO `tabVersion` (`name`, `owner`, `creation`, `modified`, `modified_by`, `docstatus`, `idx`, `ref_doctype`, `docname`, `data`)
   VALUES (%s, %s, %s, %s, %s, %s, %s, %s, %s, %s)
   ```

6. Query docinfo 3–14 di 4.1.

Semua dalam satu transaksi request; commit oleh `app.py` setelah handler sukses (POST); error → rollback.

---

## 5. Kebutuhan M1

### 5.1 WAJIB nyata

`getdoc`:

1. `SELECT *` by name; tidak ada → 200 `{"message":[]}` (termasuk `name=new`). Tanpa `_server_messages`.
2. Serialisasi `as_dict(no_nulls=True)` sesuai 2.2: urutan key, koersi Int/Currency, null dibuang, `doctype` terakhir.
3. `docinfo` lengkap 23 key dengan urutan dan tipe di 2.4.
4. `docinfo.versions` dari `tabVersion` (nyata, karena update di slice menghasilkan Version dan form menampilkannya).
5. `docinfo.user_info` dari `tabUser` (nyata).
6. `docinfo.permissions` dihitung dari meta (`is_submittable`, `allow_import`, hak custom `tabPermission Type`),
   bukan konstanta.
7. `docinfo.views` dan `add_viewed`/`add_seen` dikendalikan meta (`track_views`/`track_seen`); untuk KT Simple `[]`/no-op.
8. `_link_titles` selalu ada; isi dihitung dari Link field + `show_title_field_in_link` meta target (KT Simple → `{}`).

`savedocs` (action `Save` saja di M1):

1. Hanya POST/PUT (GET → 403 `PermissionError "Not permitted"`), body form-urlencoded (`doc` string JSON, `action`).
2. Parsing `doc` seperti 2.5 (valid column absen → `None`, `docstatus`/`idx` default 0, `localname`, `__temporary_name`).
3. Insert sesuai 2.6: defaults (`status` → `"Open"` hanya bila `None`), timestamp, owner = user sesi, hash naming
   (2.7), mandatory, Select, length, Link (cek ada + kanonisasi), `db_insert` dengan kolom persis 4.2,
   tanpa Version.
4. Update sesuai 2.8: `SELECT ... FOR UPDATE`, konflik `modified` (417), set-once `creation`/`owner`,
   overwrite penuh `db_update` 4.3, Version via `get_diff` + format 2.10 (Int, Currency/`fmt_money`, Data, Select,
   Link, Date, Text Editor mentah), JSON terurut + `ensure_ascii`.
5. Respons: `docs[0] = as_dict()` dengan null, `localname` untuk insert, `docinfo` sesudah simpan,
   `_server_messages` "Saved" persis.
6. Error: 417 + `exc_type` + `exception` + `_server_messages` untuk Mandatory, TimestampMismatch, Select,
   LinkValidation, CannotChangeConstant, CharacterLengthExceeded (DEV-1 untuk `exc`).
7. `_sanitize_content`: untuk string berisi `<` atau `>` (bukan JSON valid, punya tag HTML), jalankan sanitizer
   ammonia dengan allowlist yang sama dengan `sanitize_html` (nh3 = ammonia, jadi paritas realistis). Bila belum
   sempat di-port di M1, pilihan aman adalah **menolak** nilai seperti itu dengan ValidationError dan mencatatnya di
   `docs/deviations.md`, bukan menyimpannya mentah (XSS). Slice e2e tidak mengirim HTML.
8. `now()` di zona System Settings, format 6 digit mikrodetik; `creation == modified` saat insert.

### 5.2 Boleh stub (bentuk persis, alasan aman)

Semua stub di bawah wajib didaftarkan di `docs/stubs.md`. Bentuknya identik dengan oracle untuk KT Simple selama
tabel sumbernya kosong untuk KT Simple; saat riset ini semua count = 0 (`tabComment`, `tabCommunication`,
`tabCommunication Link`, `tabFile`, `tabToDo`, `tabDocShare`, `tabMilestone`, `tabDocument Follow`, `tabTag Link`
untuk KT Simple, dan `tabEmail Account` dengan automatic linking).

| Bagian | Stub | Alasan aman | Dihapus di |
| --- | --- | --- | --- |
| `docinfo.comments`, `share_logs`, `assignment_logs`, `attachment_logs`, `info_logs`, `like_logs`, `workflow_logs` | `[]` | slice tidak membuat Comment; oracle `[]` untuk dokumen tanpa Comment | M5 (FR-DESK-7) |
| `docinfo.communications`, `automated_messages` | `[]` | tidak ada Communication untuk KT Simple | M5 |
| `docinfo.attachments` | `[]` | slice tanpa upload; FR-API-7 di M4 | M4/M5 |
| `docinfo.assignments` | `[]` | tanpa ToDo | M5 |
| `docinfo.shared` | `[]` | tanpa DocShare | M5 |
| `docinfo.milestones` | `[]` | tanpa Milestone Tracker | M5 |
| `docinfo.additional_timeline_content` | `[]` | belum ada registry hook app Rust | M6 (SDK) |
| `docinfo.is_document_followed` | `null` | tanpa Document Follow | M5 |
| `docinfo.tags` | `""` | tanpa Tag Link | M5 |
| `docinfo.document_email` | `null` | tanpa Email Account automatic linking | M5 |
| `notify_update` (`doc_update`, `list_update`, after commit) | tidak dikirim | `/socket.io` stub di M1; Desk tidak menunggu event ini untuk alur slice | M4 (RT) |
| Hook `doc_events["*"]` bawaan frappe (`on_update`, `after_insert`, `on_change`: notifications cache, workflow action, attach files, assignment rule, user type, permission log, sqlite search, flow triggers, milestone tracker) | tidak dijalankan | semuanya no-op untuk KT Simple pada konfigurasi oracle (trace SQL tidak menunjukkan efek) | sesuai FR terkait (M5/M6) |
| Notification, Webhook, Server Script (DEV-4), Automation, Document Naming Rule, global search | tidak dievaluasi | tidak ada baris untuk KT Simple | M5/M6 |
| `_extract_images_from_text_editor` (data URL di `notes` → File) | tolak atau simpan apa adanya, didaftarkan | slice tidak mengisi `notes` | M4 (FR-API-7) |
| Cache dokumen Redis (`clear_cache`, refresh di getdoc) | tidak ada | Karat M1 tidak meng-cache dokumen, jadi tidak ada yang basi | — |

Lebih baik lagi: query nyata untuk `attachments`, `assignments`, `shared`, `milestones`, `is_document_followed`,
`tags`, `document_email` murah (satu SELECT sederhana masing-masing, 4.1) dan menghapus stub. Yang paling layak tetap
stub di M1 hanya keluarga `comments`/`*_logs` (butuh `markdown()` dan hook permission Comment) dan
`communications` (CTE + lampiran per komunikasi).

---

## 6. Jebakan dan kasus tepi

1. **null vs absen.** `getdoc` membuang null (`no_nulls`), `savedocs` menampilkan `null`. Satu fungsi `as_dict` dengan opsi. [ORACLE]
2. **Angka tidak pernah null di keluaran.** Int → `0`, Currency → `0.0` walau DB/klien null. Float selalu ber-titik (`0.0`, `42.0`). [ORACLE]
3. **Format float.** `orjson` menulis `1e+16` dan `1e-7`; `serde_json` (ryu) menulis `1e16`. Perlu formatter float
   sendiri bila nilai ekstrem mungkin muncul. Version memakai `json.dumps` Python (`1e-07`, `1e+16`). [ORACLE untuk orjson/json]
4. **Datetime tanpa pecahan.** Dari DB, `str(datetime)` tanpa `.ffffff` bila mikrodetik 0; dari `now()` selalu 6 digit. Simpan `modified` hasil `now()` sebagai string (seperti upstream) atau beri tanda asal. [SOURCE]
5. **Nilai klien dipantulkan apa adanya.** `posting_date:"2026-12-7"` dan `creation:"2026-12-07T10:51:00.85593"` muncul persis begitu di respons savedocs; DB menyimpan bentuk normal. Jangan normalisasi Date/Datetime di jalur respons. [ORACLE via console]
6. **Update = overwrite penuh.** Field yang tidak dikirim → `NULL`/`0`. `creation`/`owner` wajib sama (`CannotChangeConstantError`, label `Created On`). [ORACLE via console]
7. **`owner` dari klien diabaikan saat insert**, diganti user sesi. [SOURCE]
8. **Tidak ada pembulatan saat simpan**; respons bisa berbeda dari DB (`1.1234567891234` vs `1.123456789`). Getdoc sesudahnya mengikuti DB. [ORACLE]
9. **Version tidak dibuat saat insert** (v16), hanya update. Nilai diff bercampur tipe: string terformat untuk nilai truthy, mentah untuk falsy (`0`, `0.0`, `null`, `""`). Link `None` → `""`. Text Editor tidak diformat. Date diformat `dd-mm-yyyy`. Currency diformat dengan simbol `Rp` dan `#.###,##`. Key terurut, `ensure_ascii`. `0 == 0.0` di Python: `amount` dari `0.0` ke `0` bukan perubahan. [ORACLE]
10. **Perbandingan diff memakai nilai in-memory dari klien** (belum dikoersi): `"7"` vs `5` dianggap beda; `get_formatted` lalu menyamakan via `cint`. Port harus meniru semantik `!=` Python antar tipe (int vs float sama, str vs int beda, date vs str beda). [SOURCE + ORACLE]
11. **Pesan Mandatory memuat nama hash baru** karena naming sebelum validasi; msgprint mandatory tanpa `indicator`/`raise_exception`. [ORACLE]
12. **Pesan Select diawali spasi** (`prefix` kosong). `status:""` lolos dan disimpan `""`. [ORACLE]
13. **`_server_messages` dua lapis encode**, tanpa spasi, `as_table:false` bool, `alert:1` int. [ORACLE]
14. **getdoc tidak ada → 200**, bukan 404. GET savedocs → 403, bukan 405. Konflik `modified` → 417. [ORACLE]
15. **Hash name**: alfabet base32hex lowercase, 3 karakter waktu + 7 acak; karakter pertama dari trace id bila `monitor` aktif. Collision PK → ulang maksimal 5 kali. Nama Version juga hash. [ORACLE + SOURCE]
16. **`is_document_followed` bukan bool**: `null` atau nama baris `Document Follow`. [SOURCE]
17. **Urutan key respons**: getdoc `docs, docinfo, _link_titles`; savedocs `docs, docinfo, _server_messages`; error `exception, exc_type, exc, _server_messages`. DEV-3 mengizinkan beda urutan, tapi lebih murah disamakan. [ORACLE]
18. **Kanonisasi Link**: nilai Link diganti `name` dari DB (huruf besar/kecil). [SOURCE]
19. **`read_only` tidak ditegakkan server**: `amount` dari klien tersimpan. [ORACLE]
20. **Sanitasi berlaku untuk semua string** (Data juga), bukan hanya Text Editor; kecuali field `ignore_xss_filter`, Data/Text dengan opsi Email, Attach/Attach Image/Barcode/Code/JSON, atau dokumen cancelled. Nilai yang JSON valid tidak disanitasi. [SOURCE; Text Editor ORACLE]
21. **`__islocal` dideteksi truthy** (`1`, `true`). `name` absen pada dokumen lokal → 500 di upstream. [SOURCE]
22. **`docstatus` dari klien diabaikan** di savedocs; ditentukan `action`. [SOURCE]
23. **Desk butuh `localname`** (`sync.js:38–69`) untuk mengganti route `/new` → nama dokumen; tanpa itu acceptance e2e (`waitForURL`) gagal. [SOURCE]
24. **Desk butuh semua list docinfo** (`form.js:2565–2568` memanggil `.map`); key hilang = error console. [SOURCE]
25. **Version pada respons update sudah ada di `docinfo.versions`** karena `get_docinfo` dipanggil sesudah simpan, dalam transaksi yang sama. [ORACLE]
26. **Timestamp Version beda beberapa ms** dari `modified` dokumen (`now()` dipanggil lagi). [ORACLE]
27. **`bool` di field Int** (`true`) tidak dikoersi dan keluar sebagai `true`. Desk tidak mengirim ini. [SOURCE]
28. **Tanpa header `X-Frappe-CSRF-Token`** POST ditolak 400 sebelum handler. [ORACLE]

---

## 7. Usulan desain Rust

Selaras SPEC (Value dinamis, `Ctx` eksplisit, `thiserror` di library, tanpa `unwrap`/`expect`/`unsafe`).

### 7.1 `karat-core`

- `Value` sesuai SPEC. Nilai dari klien **tidak dinormalisasi**: JSON string tetap `Value::Str` (termasuk tanggal),
  integer JSON → `Int`, desimal JSON → `Float`, `true/false` → simpan sebagai `Json(Bool)` agar perilaku Int-`bool`
  bisa ditiru bila perlu. Nilai dari DB: `DATETIME` → `Datetime`, `DATE` → `Date`, `DECIMAL` → `Float` (paritas `CONVERSION_MAP`).
- `Document` sesuai SPEC; `fields: IndexMap<String, Value>` menampung semua key seperti `__dict__` Python
  (valid column + `__islocal`, `__unsaved`, `localname`, `__temporary_name`, `_user_tags` dll.). Serialisasi
  memilih key, bukan struct.
- `Ctx` membawa: `user`, `now: Box<dyn Clock>` (agar test hash dan timestamp deterministik), `system: SystemDefaults`
  (time_zone, currency, number_format, date_format, currency_precision, float_precision, rounding_method),
  `message_log: Vec<Msgprint>`, `after_commit: Vec<AfterCommit>`, `response: ResponseBag`.
- `Msgprint { message, as_table: bool, title, indicator: Option<Indicator>, alert: bool, raise_exception: bool, exc_id: Option<String> }`
  dengan `Serialize` manual yang mengikuti urutan dan tipe (`alert`/`raise_exception` sebagai `1`, absen bila false).
- `ResponseBag`: `IndexMap<String, serde_json::Value>` dengan `docs` lebih dulu; `finish()` membuang `docs` kosong,
  menambah `_server_messages` dari `message_log`.
- Error (`thiserror`):

  ```rust
  #[derive(Debug, thiserror::Error)]
  pub enum FrappeError {
      #[error("{doctype} {name} not found")]
      DoesNotExist { doctype: String, name: String },
      #[error("[{doctype}, {name}]: {fields}")]
      Mandatory { doctype: String, name: String, fields: String },
      #[error("{0}")]
      TimestampMismatch(String),
      #[error("{0}")]
      LinkValidation(String),
      #[error("{0}")]
      CannotChangeConstant(String),
      #[error("{0}")]
      CharacterLengthExceeded(String),
      #[error("{0}")]
      Validation(String),
      #[error("{0}")]
      Permission(String),
  }
  impl FrappeError {
      pub fn exc_type(&self) -> &'static str { /* "MandatoryError", ... */ }
      pub fn http_status(&self) -> u16 { /* 417 untuk keluarga Validation, 404, 403 */ }
  }
  ```

  `throw` menulis `Msgprint` dengan `raise_exception` + `exc_id` ke `ctx.message_log` lalu mengembalikan error;
  mandatory menulis msgprint polos lalu error.

- Modul `num`: `flt(&Value, Option<i32>) -> f64`, `cint(&Value) -> i64`, `rounded(f64, i32, RoundingMethod) -> f64`
  (port `_bankers_rounding`, `_bankers_rounding_legacy`, `_round_away_from_zero`). Unit test dengan kasus docstring upstream.
- Modul `format`: `format_value(&Value, &DocField, &FormatCtx) -> Value`, `fmt_money`, `format_date`
  (`dd-mm-yyyy` → chrono). Hasil bisa `Value::Str` atau nilai mentah (meniru `return value`).
  `fmt_money` butuh `round(x, n)` dan `"%.*f"` yang setara Python (round-half-even pada nilai biner tepat; `format!("{:.2}")`
  Rust juga mengikuti ekspansi biner, tetap uji `2.675`, `0.125`, `1000.5`, `12.345678`).
- Modul `pyjson`: serializer kompatibel Python `json.dumps(sort_keys=True, separators=(",",":"), ensure_ascii=True)`
  untuk `tabVersion.data`, termasuk escape `\uXXXX` dan float gaya `repr` Python.

### 7.2 `karat-db`

- `fetch_row(ctx, doctype, name, for_update: bool) -> Result<Option<IndexMap<String, Value>>>`:
  `SELECT * FROM \`tab{doctype}\` WHERE \`name\` = ?` (+ ` FOR UPDATE`). Nama tabel dari meta (allowlist).
- `insert_row(ctx, table, &[(&str, Value)])`, `update_row(ctx, table, &[(&str, Value)], name)` membangun SQL
  persis 4.2/4.3 (backtick, urutan kolom dari `valid_fields`).
- Klasifikasi error MySQL: duplikat PK (1062 pada `PRIMARY`), unique lain (1062), data too long (1406).
- `exists`, `get_value(doctype, name, fields)` untuk validasi Link.

### 7.3 `karat-meta`

`DocMeta` dengan: `autoname`, `track_changes`, `track_seen`, `track_views`, `is_submittable`, `allow_import`,
`title_field`, `show_title_field_in_link`, `issingle`, `istable`, `fields: Vec<DocField>`
(`fieldname, fieldtype, label, reqd, options, default, length, permlevel, read_only, set_only_once, non_negative,
precision, ignore_xss_filter, unique, not_nullable, is_virtual`). Turunan ter-cache: `valid_fields()` (default_fields
tanpa `doctype` + data fieldtypes urut meta), `link_fields()`, `select_fields()`, `reqd_fields()`,
`set_only_once_fields()` (termasuk `creation`, `owner`), `custom_rights` dari `tabPermission Type`.

### 7.4 `karat-doc`

- `serialize::as_dict(doc, meta, AsDict { no_nulls: bool }) -> serde_json::Map` (fitur `preserve_order`), memakai
  `valid_dict(doc, meta, ValidDict { sanitize: true, convert_dates_to_str, ignore_nulls })` yang juga dipakai DB.
- `naming::hash_name(now_unix: f64, rng: &mut impl rand::RngCore, trace_id: Option<&str>) -> String`. Test:
  waktu 2026-12-07 03:51:00.85 UTC → prefix `grg`; panjang 10; alfabet base32hex.
- `lifecycle::insert(ctx, &mut doc, &meta)` dan `lifecycle::save(ctx, &mut doc, &meta)` mengikuti urutan 2.6/2.8
  secara harfiah (tiap langkah satu fungsi, termasuk yang no-op untuk M1 dengan komentar rujukan baris upstream),
  supaya M3 tinggal mengisi.
- `validate::{mandatory, selects, length, links, set_only_once, sanitize}`; `sanitize` memakai `ammonia` dengan
  allowlist dari `utils/html_utils.py` (didaftar di `docs/deps.md`).
- `version::get_diff(old: &Document, new: &Document, meta, fmt) -> Option<VersionDiff>` dan
  `version::save_version(ctx, ...)` yang menyisipkan Version lewat `lifecycle::insert` (dengan validasi Link
  `ref_doctype`), bukan SQL langsung.
- Hook `DocController` (SPEC) dipanggil di titik yang sama dengan `run_method`; M1 tanpa controller.

### 7.5 `karat-desk`

- `form::load::getdoc(ctx, doctype, name) -> Result<Option<serde_json::Value>>`: `None` = tidak ada `message`;
  `Some(json!([]))` untuk tidak ditemukan.
- `form::load::get_docinfo(ctx, &doc, &meta) -> Docinfo`, dengan `Docinfo` struct `#[derive(Serialize)]` yang
  urutan field-nya persis tabel 2.4 dan `is_document_followed: Option<String>`, `document_email: Option<String>`,
  `tags: String`, `permissions: Permissions` (struct 14 field `u8` + `#[serde(flatten)] custom: IndexMap<String,u8>`).
- `form::save::savedocs(ctx, doc: &str, action: &str)`: parsing → `set_local_name` → docstatus dari action →
  `lifecycle::save` → `send_updated_docs` → msgprint "Saved".

### 7.6 `karat-http` dan `karat-realtime`

- Registry: `frappe.desk.form.load.getdoc` (default `whitelist`: GET, POST, PUT, DELETE, QUERY —
  `__init__.py:453–454`), `frappe.desk.form.save.savedocs` (POST/PUT; method lain → `Permission("Not permitted")` 403).
  Argumen dari query string, form-urlencoded, atau JSON; argumen yang tidak ada di signature (`_`, `cmd`) dibuang
  seperti `get_newargs` (`__init__.py:1182–1204`), dan `ignore_permissions`/`flags` selalu dibuang.
- Penanganan error membentuk body `exception`, `exc_type`, `exc` (DEV-1), `_server_messages`.
- Commit hanya untuk request tak-aman yang sukses; `ctx.after_commit` di-flush setelah commit.
- `karat-realtime::publish_after_commit(ctx, event, payload, room)` mengantre `doc_update`/`list_update`
  (payload `{"modified","doctype","name"}` dan `{"doctype","name","user"}`); di M1 flush = no-op terdaftar di stubs.

### 7.7 Skenario difftest dan test yang disarankan

- `desk/getdoc-seed-1`, `desk/getdoc-new`, `desk/getdoc-missing`, `desk/savedocs-insert-minimal` (seperti HAR),
  `desk/savedocs-insert-qty-rate`, `desk/savedocs-update-qty` (cek baris `tabVersion`), `desk/savedocs-update-multi`
  (Currency/Date/Link/Select di Version), `desk/savedocs-mandatory`, `desk/savedocs-timestamp-mismatch`,
  `desk/savedocs-get-403`. Normalisasi: `name`, `localname` gema, `creation`, `modified`, nama/creation Version,
  `__frappe_exc_id`, `exc`.
- Unit test: `hash_name`, `fmt_money` (`Rp 12,35`, `Rp 1.000,50`, `Rp 1,12`, `Rp 42,00`), `get_diff` dengan tipe
  campuran (`["qty",0,"3"]`, `["amount",0.0,"Rp 42,00"]`, `["user","","Administrator"]`, `["posting_date",null,"07-12-2026"]`),
  `as_dict` `no_nulls`, `pyjson` (urut key, ensure_ascii).

---

## Lampiran: data riset yang tertinggal di oracle

Dibuat lewat HTTP (commit) selama riset ini, semua KT Simple berjudul `research-`:

| name | title sekarang | Version |
| --- | --- | --- |
| `grg0st7bd1` | `research-insert-1b` | `h4jpomseo8`, `h7alh8hl7n`, `hm9kh7ifqi` |
| `li6peim4bc` | `research-insert-2` | `li72664ehj` |

Trace lewat `bench console` (`if6dqehotk`, dua update `grg0st7bd1`) di-rollback dan sudah dicek tidak ada di DB.
Upaya mandatory, Select, Link, konflik, GET, tanpa CSRF gagal dan tidak menulis apa pun. Dokumen `jqm4puca6d`
(`research-lifecycle-1`) bukan dari riset ini.

## Catatan implementasi tahap S8 (7 Desember 2026)

- Port di `karat-doc` (lifecycle, serializer, naming, validasi, Version, format, angka) dan `karat-desk::form`
  (`getdoc`, `get_docinfo`, `savedocs`); antarmuka di [interfaces.md](interfaces.md) bagian "Dokumen".
- **docinfo lebih nyata dari usulan §5.2.** Semua list dihitung dari query (File, Version, ToDo, DocShare, View
  Log, Milestone, Document Follow, Tag Link, Email Account, User, `tabPermission Type`). Hanya Comment
  (hook `has_permission` Comment + `markdown()`), Communication (lampiran per komunikasi), hook
  `additional_timeline_content`, dan hook `has_permission` DocType yang dijawab D-4, itu pun hanya bila ada
  barisnya (S-DOC-10).
- **Efek samping simpan dipagari, bukan diabaikan diam-diam.** Satu query UNION per simpan memeriksa
  Notification, Webhook, Server Script, Automation Flow, Assignment Rule, Milestone Tracker, Workflow, Flow
  Trigger, dan User Type non-standar untuk DocType itu; bila ada, simpan dijawab D-4 (S-DOC-08). Hook
  `doc_events["*"]` frappe dianggap no-op seperti yang terlihat di trace §4.
- **Controller.** Karat tidak menjalankan controller Python; hanya DocType dengan controller kosong (modul
  `Karat Fixtures`, DocType kustom) yang diterima `getdoc`/`savedocs`, plus insert internal Version (S-DOC-01).
- **Nilai klien.** `json.loads` dipetakan ke `Value` tanpa normalisasi (`Int`, `Float`, `Str`, bool sebagai
  `Value::Json(Bool)`), sehingga perbandingan diff Version dan koersi `get_valid_dict` mengikuti semantik Python
  (`"7" != 5`, `0 == 0.0`, `True` lolos `isinstance(int)`).
- Template `new_doc` (`create_new.py`) dibangun setiap insert; `_set_defaults` mengisi hanya key yang `None`,
  termasuk `__unsaved` (dihapus lagi di akhir insert).
- Skenario baru `desk/savedocs_values`, `desk/savedocs_errors`, `read/getdoc_variants` (lulus self-check dan
  terhadap Karat). Data riset tahap ini di oracle: KT Simple `e2e-difftest-values*` dari self-check difftest;
  percobaan curl error tidak menulis apa pun.
