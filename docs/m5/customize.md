# M5 riset: Customize Form, Custom Field, Property Setter, sinkronisasi skema

Topik: FR-DESK-8 (Customize Form dan Custom Field lewat Desk dengan DDL langsung, `SPEC.md:356`), FR-DB-8 (schema
sync, `type_map` MariaDB persis termasuk index dan unique, `SPEC.md:290`), FR-META-3 (invalidasi cache lintas proses,
`SPEC.md:276`), controller inti M5 Custom Field, Property Setter, Customize Form (`SPEC.md:411`), acceptance M5
nomor 1 (`SPEC.md:558`). Riset 13 Desember 2026 (percobaan kedua; percobaan pertama terputus batas pemakaian dan
meninggalkan keluaran probe yang dipakai ulang di sini).

Penanda bukti di seluruh dokumen:

- **[O]** diverifikasi ke oracle hidup (`http://127.0.0.1:8020`, Host `oracle.localhost`, v16.63.1 + fixture v4),
  hanya jalur baca, jalur yang ditolak sebelum menulis, atau request tulis yang **dicegat di browser** sebelum sampai
  server (Playwright `page.route(...).abort()`).
- **[P]** diverifikasi dengan **kode Python Frappe asli** (image oracle `karat-oracle:v16.63.1`, container sekali pakai
  `--network host`, `frappe.init` ke direktori sites sementara) terhadap **DB pribadi `karat_m5r2`** (dipulihkan dari
  snapshot v4). DDL sungguhan dijalankan, tetapi bukan di DB oracle. Request disimulasikan dengan
  `frappe.handler.run_doc_method` / `frappe.desk.form.save.savedocs` / `frappe.desk.form.load.*`, commit bila sukses
  dan rollback bila error (seperti `app.py`). Ini bukan oracle hidup: status HTTP diturunkan dari
  `http_status_code` exception, `_server_messages` dari `message_log`.
- **[K]** diverifikasi ke Karat pribadi (`target/debug/karat` build 13 Des 13:24, port 18792, DB `karat_m5r2`).
- **[S]** hanya dari membaca source `reference/frappe` (v16.63.1, `042b589`).
- **[GERBANG]** perlu verifikasi di jendela gerbang (oracle dengan pemulihan, `DIFFTEST_RESTORE=all`), karena
  menjalankan DDL atau menulis di oracle.

Tidak ada DDL, Custom Field, Property Setter, maupun simpan Customize Form yang dijalankan di oracle hidup.

## 1. Sumber upstream

Semua path relatif ke `reference/frappe/frappe/` (tag v16.63.1).

| Berkas | Fungsi (baris) | Isi yang relevan |
| --- | --- | --- |
| `custom/doctype/customize_form/customize_form.py` | `CustomizeForm.on_update` (101-103), `fetch_to_customize` (105-124), `validate_doctype` (126-137), `load_properties` (139-160), `create_auto_repeat_custom_field_if_required` (162-185), `get_name_translation`/`set_name_translation` (187-218), `clear_existing_doc` (220-230), `save_customization` (232-276), `set_property_setters` (278-296), `set_property_setter_for_field_order` (298-329), `set_property_setters_for_doctype` (331-336), `set_property_setters_for_docfield` (338-345), `allow_property_change` (347-427), `set_property_setters_for_actions_and_links` (429-460), `update_order_property_setter` (462-474), `clear_removed_items` (476-483), `update_custom_fields` (485-496), `add_custom_field` (498-517), `update_in_custom_field` (519-550), `delete_custom_fields` (552-560), `make_property_setter` (562-585), `get_existing_property_value` (587-599), `validate_fieldtype_change` (601-623), `validate_fieldtype_length` (625-650), `reset_to_defaults` (652-658), `reset_layout` (660-676), `trim_table` (678-689), `allow_fieldtype_change` (691-700), `get_orphaned_columns` (703-707), `reset_customization` (710-732), `is_standard_or_system_generated_field` (735-736), `get_link_filters_from_doc_without_customisations` (739-747), tabel `doctype_properties` (750-789, 38 properti), `docfield_properties` (791-846, 55 properti), `doctype_link_properties`, `doctype_action_properties`, `doctype_state_properties` (848-863), `ALLOWED_FIELDTYPE_CHANGE` (866-876), `ALLOWED_OPTIONS_CHANGE` (878) | Seluruh alur Customize Form |
| `custom/doctype/customize_form/customize_form.js` | `doc_type` (54-80), `refresh` (100-176), `reset_layout`, `trim_table` (217-251), `save_customization` (408-424), `set_primary_action` (440-445), `confirm` (447-480), `clear_locals_and_refresh` (482-488), `render_form_builder` (490-516) | Urutan request Desk |
| `public/js/form_builder/store.js` | `get_df` (79-90), `fetch` (271-317), `validate_fields` (360-440), `update_fields` (500-520), `get_updated_fields` (522-...) | Payload `fields` yang dikirim Desk |
| `public/js/form_builder/utils.js` | pembentukan `fieldname` dari label (279-309) | Fieldname klien (diabaikan server untuk field baru, lihat 2.3) |
| `public/js/frappe/doctype/index.js` | `DocTypeController.show_db_utilization` (31-48) | `get_row_size_utilization` dipanggil saat refresh |
| `custom/doctype/custom_field/custom_field.py` | `autoname` (131-133), `set_fieldname` (135-166), `before_insert` (168-169), `validate` (171-214), `on_update` (216-226), `on_trash` (228-251), `validate_insert_after` (253-263), `get_permission_log_options` (265-278), `get_fields_label` (281-294), `create_custom_field_if_values_exist` (297-302), `create_custom_field` (305-323), `create_custom_fields` (326-392), `get_existing_custom_fields` (395-405), `rename_fieldname` (408-437), `_update_fieldname_references` (440-454), `delete_custom_fields` (457-504) | Controller Custom Field |
| `custom/doctype/custom_field/custom_field.js` | `setup` (8-22), `dt` (48-70), rename (120-140) | Form Custom Field Desk |
| `custom/doctype/property_setter/property_setter.py` | `autoname` (28-31), `validate` (33-47), `on_trash` (49-50), `validate_fieldtype_change` (52-54), `validate_decimal_length` (56-66), `on_update` (68-75), `get_permission_log_options` (77-85), `make_property_setter` (88-114), `delete_property_setter` (117-130), `bulk_delete_property_setters` (133-178), `_delete_property_setters` (181-187) | Controller Property Setter |
| `__init__.py` | `make_property_setter` (1207-1260), `only_for` (sekitar 570-576), `clear_cache` | Pembuat Property Setter yang dipakai Customize Form |
| `core/doctype/doctype/doctype.py` | `validate_series` (1172-1222), `validate_empty_name` (1225-1235), `validate_autoincrement_autoname` (1237-...), `validate_fields_for_doctype` (1349-1352), `validate_decimal_length` (1355-1372), `validate_fields` (1375-1938, 30 pemeriksaan), `get_fields_not_allowed_in_list_view` (1941-1946), `check_fieldname_conflicts` (2140-2150), `check_email_append_to` (2156-2186), `get_row_size_utilization` (2196-2204) | Validasi bersama DocType/Customize Form/Custom Field |
| `model/meta.py` | `get_meta` (68-89), `clear_meta_cache` (92-97), `Meta.process` (162-178), `add_custom_fields` (408-424), `apply_property_setters` (426-466), `add_custom_links_and_actions` (468-493), `sort_fields` (547-626), `get_fieldnames_with_value` (653-662), `trim_tables` (984-1012), `trim_table` (1015-1038), `_update_field_order_based_on_insert_after` (1041-1066) | Penggabungan meta |
| `cache_manager.py` | `clear_doctype_cache` (132-144), `_clear_doctype_cache_from_redis` (147-...) | Invalidasi, termasuk ulangan `after_commit`/`after_rollback` |
| `database/schema.py` | `DBTable.__init__` (24-44), `sync` (46-54), `get_column_definitions` (59-69), `get_index_definitions` (71-81), `get_columns_from_docfields` (83-117), `validate` (119-174), `is_new` (176-177), `setup_table_columns` (179-182), `NOT_NULL_TYPES` (188), `DbColumn.get_definition` (217-269), `build_for_alter_table` (271-331), `default_changed` (333-357), `default_changed_for_decimal` (359-388), `default_changed_for_time` (390-407), `validate_column_name` (410-418), `validate_column_length` (421-423), `get_definition` (426-475), `add_column` (478-498); konstanta `CONFIGURABLE_DECIMAL_TYPES`, `DEFAULT_DECIMAL_LENGTH = 21`, `DEFAULT_DECIMAL_PRECISION = 9`, `MAX_DECIMAL_LENGTH = 65` | Inti FR-DB-8 |
| `database/mariadb/schema.py` | `MariaDBTable.create` (11-76), `alter` (78-203), `run_alter` (205-238), `has_duplicate_values` (240-251), `set_blank_values_to_default` (253-279), `alter_primary_key` (281-294) | DDL MariaDB |
| `database/mariadb/database.py` | `type_map` (kelas), `is_db_table_size_limit` (89-90), `change_column_type` (285-290), `rename_column` (292-...), `get_table_columns_description` (349-374), `get_column_type` (376-390), `has_index` (392-396), `get_column_index` (398-426), `add_index` (428-453), `add_unique` (455-470), `updatedb` (472-488), `get_tables` (493-510), `get_row_size` (514-567), `MAX_ROW_SIZE_LIMIT = 65_535` (179) | Helper skema |
| `database/database.py` | `sql_ddl` (471-478), `drop_columns` (1523-1526), `DEFAULT_COLUMNS`, `OPTIONAL_COLUMNS`, `STANDARD_VARCHAR_COLUMNS`, `CHILD_TABLE_COLUMNS`, `DEFAULT_SHORTCUTS`, `VARCHAR_LEN` | Commit sebelum DDL |
| `handler.py` | `run_doc_method` (296-356) | Pintu masuk semua aksi Customize Form |
| `model/sync.py` | `sync_for`, `sync_all` | Hanya saat migrate (tidak dipanggil Desk; lihat 5.2) |

## 2. Perilaku presisi

### 2.1 Siapa boleh apa

| Aksi | Administrator | System Manager | User terbatas (`user_limited`, KT User) |
| --- | --- | --- | --- |
| `getdoctype`/`getdoc` Customize Form | ya | ya | 403 `PermissionError` "User <strong>…</strong> does not have access to this document: Customize Form", `_error_message` "No permission for Customize Form" **[O]** (Karat sama untuk `run_doc_method` **[K]**) |
| `run_doc_method` method apa pun (`fetch_to_customize`, `save_customization`, `reset_to_defaults`, `reset_layout`, `trim_table`) | ya | ya | 403 sama **[O]** (`fetch_to_customize`) |
| `get_row_size_utilization` (POST) | ya | ya | 403 "does not have doctype access via role permission for document <strong>DocType</strong>", `_error_message` "No permission for DocType" **[O]** (`frappe.has_permission("DocType", throw=True)`) |
| `get_orphaned_columns` (GET) | ya | ya | 403 `PermissionError` dari `frappe.only_for("System Manager")` dengan traceback di `exc` **[O]** |
| `get_fields_label` (GET/QUERY) | ya | ya | **200 dengan daftar field**, juga untuk DocType yang tidak bisa dibaca user itu (KT Restricted: `[{"value":"title","label":"Title"}]`) **[O]**; DocType tidak ada: 403 "…for document <strong>DocType</strong>" **[O]**; DocType inti (User): 200 tanpa `message`, `_server_messages` "Custom Fields cannot be added to core DocTypes." **[O]** |
| `rename_fieldname` (POST) | ya | ya | 403 (`only_for("System Manager")`) **[S]** |
| REST/`savedocs` Custom Field dan Property Setter | ya | ya (DocPerm Administrator + System Manager, keduanya CRUD) | 403 **[S]** |
| hapus Custom Field milik Administrator | ya | **tidak**: `on_trash` melempar "Custom Field {label} is created by the Administrator and can only be deleted through the Administrator account." **[S]** | 403 |

Izin `run_doc_method` hanya `read` atas Customize Form (`handler.py:316`: Single selalu lewat
`frappe.has_permission(doc.doctype, "read", throw=True)`). Customize Form punya satu DocPerm: System Manager (read,
write, create, email, print, share). Tidak ada pemeriksaan `write` Customize Form di mana pun **[S]**. Izin yang
benar-benar diperiksa per langkah: `add_custom_field` -> `Custom Field.insert()` (cek `create` Custom Field untuk user
sesi); `delete_custom_fields`/`reset_customization` -> `frappe.delete_doc` (cek `delete` Custom Field/Property
Setter); `frappe.make_property_setter` (`__init__.py`) -> `ps.insert()` (cek `create` Property Setter; berbeda dari
`property_setter.make_property_setter` yang memakai `ignore_permissions`), tetapi penghapusan setter lama lewat
`_delete_property_setters` memakai `delete(ignore_permissions=True, force=True)` (tanpa cek); baris custom DocType
Link/Action/State -> `d.save(ignore_permissions=True)` (tanpa cek); `reset_layout` -> `frappe.db.delete` (tanpa cek);
`trim_table` -> `drop_columns` (tanpa cek); `updatedb` (DDL) tanpa cek. Port wajib mempertahankan pembagian ini.
Akibat keamanannya di 6.1 butir 1.

`get_fields_label` adalah kebocoran metadata kecil (label field DocType apa pun bagi user yang login), dan bukan
data dokumen; usul: tiru (bukan DEV), karena `getdoctype` DocType yang tidak boleh dibaca juga sudah menolak dan meta
bukan rahasia di model Frappe. Dicatat sebagai pertanyaan kecil di bagian 6.

### 2.2 Urutan request Desk (Administrator) [O]

Direkam dengan Playwright di oracle hidup (`/tmp/claude-1001/s/655688306844/scratchpad/m5-plan/customize/pw/rec2.js`),
simpan dan reset dicegat di browser:

1. `GET /desk/customize-form` (halaman Desk biasa).
2. `GET frappe.core.doctype.session_default_settings.session_default_settings.get_session_default_values`.
3. `GET frappe.desk.form.load.getdoctype?doctype=Customize Form&with_parent=1` (body 196.875 byte; bundel: Customize Form,
   DocType Action, DocType Link, DocType State, Customize Form Field). **Karat identik [K]** (lima dokumen, JSON hasil
   parse sama persis).
4. `GET frappe.desk.form.load.getdoc?doctype=Customize Form&name=Customize Form`: dokumen Single kosong dengan
   `__unsaved: 1`, `fields: []`, nilai bawaan (`quick_entry: 1`, `allow_bulk_edit: 1`, `link_display_mode: "Search"`,
   `sort_order: "ASC"`, `naming_rule: ""`), docinfo standar dengan `permissions` System Manager **[O]**.
   **Karat: 501 D-4 "getdoc Customize Form (onload controller Python)" [K]** (Customize Form `Unported`).
5. `POST frappe.core.doctype.doctype.doctype.get_row_size_utilization` `doctype=Customize Form` -> `{"message":0.0}`
   **[O]**; Karat 501 D-4 (method belum ada) **[K]**.
6. (Saat `doc_type` diisi) `GET frappe.client.validate_link_and_fetch?txt=KT Simple&doctype=DocType&...` -> `{"message":
   {"name":"KT Simple"}}` (sudah nyata di Karat M4).
7. `POST /api/method/run_doc_method` body `docs=<json Customize Form>&method=fetch_to_customize` -> 200, 9.728 byte,
   `{"docs":[<Customize Form terisi>]}` tanpa `message` dan tanpa `_server_messages` **[O]**. Karat: 501 D-4
   "execute_doc_method Customize Form.fetch_to_customize (controller)" **[K]**.
8. `GET getdoctype?doctype=KT Simple&with_parent=1` dua kali (`frappe.model.with_doctype` dari `refresh` dan form
   builder).
9. `POST get_row_size_utilization` `doctype=KT Simple` -> `{"message":6.16}` **[O]**.
10. Klik "Update": `POST /api/method/run_doc_method` `docs=<json>&method=save_customization` (17.762 byte, dicegat).
11. Respons sukses (dari [P]): `{"docs":[<Customize Form hasil fetch_to_customize ulang>], "_server_messages":
    "[\"{\\\"message\\\": \\\"KT Simple updated\\\", \\\"alert\\\": 1, ...}\"]"}`. Desk lalu
    `clear_locals_and_refresh` (buang meta lokal `KT Simple`) dan memicu `doc_type` lagi: langkah 7-9 berulang.
12. [S] (dialog konfirmasi tidak berhasil direkam) Reset ("Reset All Customizations"): `POST run_doc_method
    method=reset_to_defaults` (dialog konfirmasi); "Reset
    Layout": `method=reset_layout`; "Trim Table": `GET get_orphaned_columns?doctype=…` dulu, lalu bila ada kolom
    yatim `POST run_doc_method method=trim_table` setelah konfirmasi.

Fitur form builder yang memanggil server lain: `get_link_filters_from_doc_without_customisations` (dialog link
filter, hanya bila ada Property Setter `link_filters`), `frappe.client.get_list`/`frappe.db.exists("Property Setter",
…)` lewat API yang sudah nyata.

Form Custom Field (`/desk/custom-field/new`, direkam [O] dengan `savedocs` dicegat, `pw/rec3.js`):

1. `GET getdoctype?doctype=Custom Field&with_parent=1` (81.850 byte) dan `GET getdoc?doctype=Custom Field&name=new` ->
   `{"message":[]}` (keduanya sudah 200 di Karat [K]).
2. Mengisi `dt`: `GET frappe.client.validate_link_and_fetch` (filter `issingle=0`, `custom=0`, bukan
   `core_doctypes_list`; non-Administrator juga `module not in (Core, Custom)`), lalu **HTTP `QUERY`**
   `/api/method/frappe.custom.doctype.custom_field.custom_field.get_fields_label` body `doctype=KT+Simple` -> 200
   daftar `{value,label}` (Karat: 501 D-4 [K]; method `QUERY` sudah didukung registry Karat).
3. Simpan (Ctrl+S): `POST frappe.desk.form.save.savedocs` `doc={"docstatus":0,"doctype":"Custom Field","name":
   "new-custom-field-<acak>","__islocal":1,"__unsaved":1,"owner":"Administrator","is_system_generated":0,
   "fieldtype":"Int","dt":"KT Simple","label":"Research Form Field","insert_after":"qty",...bawaan...}&action=Save`
   (dicegat), lalu `get_fields_label` lagi dari `refresh`.

### 2.3 Payload `save_customization` dari Desk [O]

Dokumen induk berisi semua field `doctype_properties` (nilai dari `fetch_to_customize`), `doc_type`, `label: ""`,
`__unsaved: 1`, `actions/links/states: []`, **tanpa** `__islocal` dan tanpa `modified` (jadi `is_new()` salah dan
`check_if_latest` Single tidak menolak). Setiap baris `fields` (11 untuk KT Simple + 1 field baru) dibangun ulang oleh
form builder:

- **Semua baris** (termasuk field standar) bernama baru `new-customize-form-field-<acak>` dengan `__islocal: 1` dan
  `__unsaved: 1`; `idx` 1..n berurutan. Server mengenali field standar lewat `is_custom_field`/`fieldname`, bukan
  `name`.
- Field baru: `is_custom_field: 1`, `is_system_generated: 0`, `fieldname` hasil klien (`research_m5_note` dari label
  "Research M5 Note"), `fieldtype: "Data"`, `translatable: 1` (bawaan form builder untuk Data), `__run_link_triggers:
  1`, `owner: "Administrator"`.
- Kunci per baris: `__islocal, __run_link_triggers, __unsaved, alignment, allow_bulk_edit, allow_in_quick_entry,
  allow_on_submit, bold, button_color, collapsible, columns, default, docstatus, doctype, fetch_if_empty, fieldname,
  fieldtype, hidden, hide_border, hide_days, hide_seconds, idx, ignore_user_permissions, ignore_xss_filter, in_filter,
  in_global_search, in_import_template, in_list_view, in_preview, in_standard_filter, is_custom_field,
  is_system_generated, is_virtual, label, length, mask, name, no_copy, non_negative, options, owner, parent,
  parentfield, parenttype, permlevel, precision, print_hide, print_hide_if_no_value, read_only,
  remember_last_selected_value, report_hide, reqd, set_only_once, show_dashboard, sort_options, translatable,
  unique`.

Konsekuensi untuk Karat: `get_doc1` harus menerima 12 baris child `__islocal` dengan nama `new-…` di dokumen Single
yang tidak baru, dan Customize Form Field adalah child `istable` yang barisnya tidak pernah ditulis (lihat 2.8, baris
`tabCustomize Form Field`).

### 2.4 `fetch_to_customize` [P][O][S]

1. `clear_existing_doc`: semua `meta.get_valid_columns()` Customize Form diisi `None`, semua tabel dikosongkan,
   `doc_type` dipulihkan, `name = "Customize Form"`.
2. `doc_type` kosong: selesai (respons `docs` dengan dokumen kosong).
3. `meta = frappe.get_meta(doc_type, cached=False)` (memuat ulang dari DB dan **menyimpan ke cache**).
4. `validate_doctype`: `doc_type in core_doctypes_list` -> `ValidationError` "Core DocTypes cannot be customized.";
   `meta.issingle` -> "Single DocTypes cannot be customized."; `meta.custom` -> "Only standard DocTypes are allowed to be
   customized from Customize Form." (417, karena `frappe.throw`). `core_doctypes_list` ada di `model/__init__.py`.
5. `load_properties`: `doctype_properties` dari meta, lalu satu baris `fields` per `meta.fields` (urutan meta, sudah
   termasuk Custom Field dan `field_order`) berisi `fieldname, is_custom_field, is_system_generated, name` (nama DocField
   atau nama Custom Field `<dt>-<fieldname>`) + semua `docfield_properties`; lalu `links`, `actions`, `states` meta
   (termasuk baris custom).
6. `label` = `Translation.translated_text` untuk `source_text = doc_type` dan bahasa sesi, atau `""`.
7. `create_auto_repeat_custom_field_if_required`: bila `allow_auto_repeat` dan belum ada field `auto_repeat`, membuat
   Custom Field `auto_repeat` (Link ke Auto Repeat, `read_only`, `no_copy`, `print_hide`, `insert_after` field
   terakhir) lewat `create_custom_field` -> **DDL di dalam "fetch"**. Snapshot v4: 0 DocType ber-`allow_auto_repeat = 1`
   (SQL pada DB pribadi hasil snapshot).
8. Respons: `frappe.response.docs = [doc]` (`as_dict` via `apply_fieldlevel_read_permissions`), tanpa `message`.
   Bentuk baris standar: `{"name": "rd288apio2", "docstatus": 0, "idx": 1, "is_system_generated": 0, "label":
   "Title", "fieldtype": "Data", "fieldname": "title", ..., "is_custom_field": 0, "parent": "Customize Form",
   "parentfield": "fields", "parenttype": "Customize Form", "doctype": "Customize Form Field"}`; baris Custom Field
   bernama `KT Simple-custom_research_note` dengan `is_custom_field: 1` **[P]**.

Tidak ada tulisan DB pada fetch biasa (POST di-commit tetapi kosong) **[P]**: 119 query baca, `commit` di akhir.

### 2.5 `save_customization` [P][S]

Langkah dalam satu request (`run_doc_method`, POST, `frappe.db` autocommit di akhir request bila sukses):

1. `doc_type` kosong -> `None` (200 `{"docs":[doc]}`).
2. `validate_series(self, self.autoname, self.doc_type)`: `autoname` `naming_series:` butuh field `naming_series`;
   `field:<f>` butuh field `f` (dan menyetel `unique = 1` pada baris itu); prefix seri `X.` yang sudah dipakai DocType
   lain -> "Series {0} already used in {1}". `validate_empty_name` dilewati untuk Customize Form.
3. `validate_autoincrement_autoname(self)`: pindah ke/dari `autoincrement` (nilai lama dari Property Setter
   `autoname` atau DocType) ditolak.
4. `flags.field_order_unchanged` = urutan fieldname yang ada di kedua daftar sama.
5. `update_custom_fields()`: untuk setiap baris klien yang **bukan** standar/system-generated
   (`is_custom_field and not is_system_generated`):
   - belum ada Custom Field `(dt, fieldname)` -> `add_custom_field(df, i)` dan `flags.update_db = True`;
   - sudah ada -> `update_in_custom_field(df, i)`.
   Lalu `delete_custom_fields()`: field meta yang tidak ada di klien dan bukan standar -> `frappe.delete_doc("Custom
   Field", name)` (Deleted Document + Comment `Deleted`; **kolom tidak di-drop** [P]).
6. `set_property_setters()`: properti DocType (`doctype_properties`, beda dengan meta -> `make_property_setter`),
   properti DocField untuk field standar/system-generated (`set_property_setters_for_docfield`, disaring
   `allow_property_change`), links/actions/states (baris standar -> Property Setter per properti `apply_on="DocType
   Link"…`, baris custom -> `d.save(ignore_permissions=True)` dan Property Setter `<fieldname>_order`), lalu
   `field_order` dengan meta segar (`cached=False`).
7. `set_name_translation()` (Translation: buat/ubah/hapus bila `label`).
8. `validate_fields_for_doctype(doc_type)` (meta segar, 30 pemeriksaan `validate_fields`).
9. `check_email_append_to(self)`.
10. Bila `flags.update_db`: `frappe.db.updatedb(doc_type)`; error ukuran baris (`ER_TOO_BIG_ROWSIZE` 1118) ->
    `ValidationError` "You have hit the row size limit on database table: <a href=…>Maximum Number of Fields in a
    Form</a>" judul "Database Table Row Size Limit".
11. `frappe.msgprint(_("{0} updated").format(_(doc_type)), alert=True)` (kecuali atribut `hide_success`).
12. `frappe.clear_cache(doctype=doc_type)`, lalu `fetch_to_customize()` ulang (respons `docs` = dokumen segar).
13. `rebuild_doctype_for_global_search` -> `frappe.enqueue("frappe.utils.global_search.rebuild_for_doctype",
    doctype=…, enqueue_after_commit=True)`.

`add_custom_field(df, i)` **[P][S]**:

- `d = new_doc("Custom Field")`, `d.dt = doc_type`, semua `docfield_properties` disalin dari baris klien (**tanpa
  `fieldname`**: `fieldname` bukan anggota `docfield_properties`).
- Hanya bila `df.fieldname` diawali `custom_`, `d.fieldname` = fieldname klien tanpa karakter selain alnum/`_`
  (`"custom_research_code!"` -> `custom_research_code` [P]).
- Selain itu `fieldname` kosong dan `Custom Field.set_fieldname` (dari `autoname` dan `before_insert`) membentuknya dari
  label: `"custom_" + "".join(c for c in label.replace(" ", "_") if c.isdigit() or c.isalpha() or c == "_")`, lalu
  `lower()`, lalu `+ "1"` bila termasuk `restricted` (`name, parent, creation, modified, modified_by, parentfield,
  parenttype, file_list, flags, docstatus`). Contoh [P]: label "Research Note" fieldname klien `research_note` ->
  `custom_research_note`; label "Title Dup" fieldname klien `title` -> `custom_title_dup`; `isalpha`/`isdigit` Unicode
  (label "Catatan Ü" -> `custom_catatan_ü`, [S]). Label kosong untuk non-break -> "Label is mandatory"; Section/Column/Tab
  Break tanpa label -> `custom_<fieldtype>_<random_string(5)>` (nondeterministik, perlu `volatile` di difftest).
- `insert_after` = fieldname baris `i-1` (bila `i != 0`), `idx = i` (**0-based**, satu lebih kecil dari posisi
  tampilan; lihat jebakan 6.2 butir 10).
- `d.insert()` -> `Custom Field.validate` -> `on_update` (DDL, lihat 2.6) -> `make_perm_log` (Permission Log, lihat 2.8).
- `df.fieldname = d.fieldname`; `in_global_search` -> flag rebuild.

`update_in_custom_field(df, i)`: Custom Field yang ada dibandingkan per `docfield_properties`; `fieldtype` berubah ->
`validate_fieldtype_change`; `insert_after` diperbarui bila beda (dan `idx = i`); bila ada perubahan
`custom_field.db_update()` (**tanpa** `validate`, `on_update`, Version, atau perubahan `modified`) dan
`flags.update_db = True` **[P]**.

`allow_property_change` (field standar) **[S]**, setiap cabang yang menolak memakai `frappe.msgprint` (bukan throw)
lalu properti itu dilewati:

| Properti | Aturan |
| --- | --- |
| `fieldtype` | `validate_fieldtype_change`: harus satu grup `ALLOWED_FIELDTYPE_CHANGE`, kalau tidak `throw` "Fieldtype cannot be changed from {old} to {new} in row {idx}" (417) [P]; panjang `type_map` baru < lama -> cek data `LENGTH(col) > max` ("Value for field {label} is too long in {links}. Length should be lesser than {max} characters", judul "Data Too Long"); selain itu `update_db` |
| `length` | turun -> cek data seperti di atas; naik/baru -> `update_db` |
| `allow_on_submit` | dinyalakan pada field standar yang DocField-nya 0 -> msgprint "Row {idx}: Not allowed to enable Allow on Submit for standard fields" |
| `reqd` | dimatikan pada field yang DocField-nya `reqd=1` -> msgprint "Row {idx}: Not allowed to disable Mandatory for standard fields" |
| `in_list_view` | fieldtype di `get_fields_not_allowed_in_list_view` -> msgprint "'In List View' not allowed for type {ft} in row {idx}" |
| `precision` | > 6 dan > lama -> `update_db` (selain itu Property Setter saja, tanpa DDL; lihat jebakan 6.2 butir 9) |
| `unique` | selalu `update_db` |
| `read_only` | dimatikan pada field yang DocField-nya `read_only=1` -> msgprint "You cannot unset 'Read Only' for field {label}" |
| `options` | fieldtype di luar `("Read Only", "HTML", "Data")` -> msgprint "You can't set 'Options' for field {label}" |
| `translatable` | fieldtype tidak mendukung terjemahan -> msgprint "You can't set 'Translatable' for field {label}" |
| `in_global_search` | berubah -> flag rebuild global search |
| `is_virtual` | 0 -> 1 pada field standar -> msgprint "You can't set standard field {label} as virtual" |

`make_property_setter(prop, value, type, fieldname, apply_on, row_name)` **[P][S]**: hapus Property Setter yang ada
untuk `(doc_type, prop, fieldname, row_name, apply_on)` lewat `delete_doc` (Deleted Document + Comment `Deleted` per
baris), lalu bandingkan dengan nilai mentah `tabDocField` (atau kolom `tabDocType`, `None` bila kolom tidak ada); sama ->
tidak dibuat (kembali ke standar); beda -> `frappe.make_property_setter({...}, is_system_generated=False)`. Nama
Property Setter `"{doc_type}-{field_name or row_name or 'main'}-{property}"`; `value` disimpan sebagai teks (`"1"`,
`"200"`, JSON untuk `field_order`) [P].

`set_property_setter_for_field_order(meta)`: urutan klien = urutan bawaan (field non-custom di `meta._fields`) ->
hapus Property Setter `field_order` bila ada; sama dengan `field_order` yang ada -> tidak berubah; belum ada,
`field_order_unchanged`, dan sama dengan urutan meta -> tidak dibuat; selain itu Property Setter `field_order` (Data,
JSON `json.dumps(list)` dengan spasi setelah koma: `["title", "qty", "amount", ...]`) **[P]**. Field order memuat
custom field juga.

### 2.6 Custom Field: validasi, DDL, hapus [P][S]

`Custom Field.validate`: field baru atau `insert_after == "append"` -> `get_meta(dt, cached=False)`; fieldname sudah ada
-> "A field with the name {0} already exists in {1}" (`frappe.bold`); `insert_after == "append"` -> field terakhir;
`idx = index(insert_after) + 1`. Perubahan `fieldtype` yang tidak diizinkan (pada `save` biasa, bukan `db_update`) ->
"Fieldtype of {0} in {1} cannot be changed from {2} to {3}". Fieldname kosong -> "Fieldname not set for Custom
Field". `translatable` dimatikan bila fieldtype tidak mendukung. `check_fieldname_conflicts` (fieldname sama dengan
method/properti kelas controller DocType target, mis. `save`, `insert`, `meta`, `get` -> msgprint raise "Fieldname {0}
conflicting with meta object" kecuali `is_virtual`). `validate_decimal_length` (Currency/Float/Percent ber-`length`:
21..65, "Length of {0} must be between {1} and {2}", judul "Invalid Length").

`Custom Field.on_update` (insert maupun save):

1. `validate_fields_for_doctype(dt)` kecuali `flags.ignore_validate`.
2. Kecuali `frappe.flags.in_create_custom_fields`: `frappe.clear_cache(doctype=dt)` lalu `frappe.db.updatedb(dt)`.

`frappe.db.updatedb(dt)` (`mariadb/database.py:472-488`): `select issingle from tabDocType where name=%s` (tidak ada ->
`Exception("Wrong doctype {dt} in updatedb")`); Single tidak disentuh; selain itu `MariaDBTable(dt, meta)`,
`validate()`, `sync()`, **`commit()`**.

Urutan statement nyata `save_customization` menambah satu field Data ke KT Simple **[P]** (x2 `S2_add_data`):

```
INSERT INTO `tabCustom Field` (... 70 kolom ...) VALUES ('KT Simple-custom_research_note', ...)
commit; START TRANSACTION                 -- sql_ddl: commit sebelum DDL
ALTER TABLE `tabKT Simple` ADD COLUMN `custom_research_note` varchar(140)
commit; START TRANSACTION                 -- updatedb: commit sesudah sync
INSERT INTO `tabPermission Log` (...) VALUES (..., 'Added', 'DocType', 'KT Simple', 'Custom Field', 'KT Simple-custom_research_note', '{\n"from": {...}')
DELETE FROM `tabDocType Link` WHERE `parent`='KT Simple' AND `custom`=1
DELETE FROM `tabDocType Action` WHERE `parent`='KT Simple' AND `custom`=1
DELETE FROM `tabDocType State` WHERE `parent`='KT Simple' AND `custom`=1
commit; START TRANSACTION                 -- updatedb kedua dari save_customization (tanpa DDL)
commit                                     -- akhir request
```

Setiap Custom Field baru = satu `commit` + satu `ALTER TABLE` sendiri; sembilan field sekaligus = sembilan ALTER
berurutan (x2 `S4_add_many`). Field unique memberi dua statement: `ADD COLUMN ... UNIQUE` lalu `ADD UNIQUE INDEX IF
NOT EXISTS` (no-op). Field Section Break/Table tanpa kolom: tanpa ALTER.

**Commit di tengah request adalah perilaku teramati**: bila ALTER gagal, baris Custom Field sudah ter-commit dan tidak
ikut rollback. [P] `S4b_add_int_unique`: Int unique pada tabel yang sudah berisi 46 baris -> `ADD COLUMN
custom_research_intu int(11) NOT NULL DEFAULT 0 UNIQUE` gagal 1062 -> `ValidationError` 417
"custom_research_intu field cannot be set as unique in tabKT Simple, as there are non-unique existing values", tetapi
`tabCustom Field` +1 (field yatim tanpa kolom; muncul di fetch berikutnya, dihapus `S4d` dengan Deleted Document). Juga
`Customize Form` dengan beberapa field baru: field sebelum field yang gagal tetap ada beserta kolomnya.

`Custom Field.on_trash`: hapus milik Administrator oleh non-Administrator ditolak; `delete_property_setter(dt,
field_name=fieldname)`; perbarui DocType Layout yang memuat field itu (`layout_doc.remove(field)` + `save()`;
snapshot: 0 DocType Layout); `clear_cache`. **Kolom tidak di-drop** (x2 `S7`, `S11`: kolom tetap, data tetap); kolom
yatim hanya hilang lewat `trim_table` (`ALTER TABLE … DROP a, DROP b, …`, urutan dari `set`, x2 `S12`) atau
`trim_tables` CLI.

`reset_to_defaults` -> `reset_customization(dt)`: hapus Property Setter `doc_type = dt`, `field_name != "naming_series"`,
`property != "options"`, `is_system_generated = 0` (filter `!=` query builder v16 memakai `ifnull`: setter level DocType
ber-`field_name` NULL **ikut** terhapus; [P] `S11` menghapus `KT Simple-main-field_order`), lalu hapus Custom Field
`is_system_generated = 0`, `clear_cache`, `fetch_to_customize`. Property Setter `options` dan `naming_series` tidak
disentuh (jebakan 6.2 butir 11). Tanpa DDL [P] (`S11`: Custom Field -11, Property
Setter -4, Deleted Document +15, kolom tetap).

### 2.7 Tipe kolom: `get_definition` dan `DbColumn.get_definition` [P][S]

`type_map` MariaDB v16.63.1 **[P]** (`frappe.db.type_map`):

| Fieldtype | Tipe dasar |
| --- | --- |
| Currency, Float, Percent, Duration | `decimal(21,9)` |
| Int | `int(11)` |
| Long Int | `bigint(20)` |
| Check | `tinyint(4)` |
| Small Text, Text, Password, Attach, Attach Image | `text` |
| Long Text, Code, Text Editor, Markdown Editor, HTML Editor, Signature, Barcode, Geolocation | `longtext` |
| Date | `date` |
| Datetime | `datetime(6)` |
| Time | `time(6)` |
| Data, Link, Dynamic Link, Select, Read Only, Color, Icon, Phone, Autocomplete | `varchar(140)` |
| Rating | `decimal(3,2)` |
| JSON | `json` (MariaDB: `information_schema` melaporkan `longtext`, dan `build_for_alter_table` menganggap sama) |
| Section Break, Column Break, Tab Break, Table, Table MultiSelect, Button, HTML, Image, Fold, Heading, tak dikenal | tanpa kolom |

Aturan `get_definition(fieldtype, precision, length, options)` (matriks 37 fieldtype x 10 length x 4 precision
diverifikasi [P], 1.480 kasus, keluaran di scratch `x1_out.json`):

1. **Link ke DocType ber-`autoname == "UUID"`** (`frappe.db.exists("DocType", options)` dan `get_meta(options).autoname`)
   -> `uuid` (tanpa ukuran) [P]: Link ke KT UUID -> `uuid`; Link ke KT Simple -> `varchar(140)`.
2. Int dengan `length > 11` -> `bigint(20)` (length 63/64/100/… -> `bigint(20)`); Int dengan `0 < length < 11` ->
   `int(<length>)` (length 10 -> `int(10)`).
3. Currency/Float/Percent (`CONFIGURABLE_DECIMAL_TYPES`, **bukan** Duration/Rating): `decimal(<length or 21>,<precision
   or 9>)`, precision dibatasi `<= width`; precision `""`/`None` = 9. Contoh [P]: precision "2" -> `decimal(21,2)`;
   precision "3" -> `decimal(21,3)`; length 10 -> `decimal(10,9)`; length 10 precision 10 -> `decimal(10,10)`; length 1001 ->
   `decimal(1001,9)` (get_definition tidak membatasi; `validate_decimal_length` yang membatasi 21..65 saat simpan).
4. varchar ber-`length`: `length < 64` dinaikkan ke 64 (length 10 -> `varchar(64)`), selain itu `varchar(<length>)`
   (100, 141, 255, 1000, 1001 apa adanya; `DBTable.validate` menolak di luar 1..1000 "Length of {0} should be between 1
   and 1000"). Length 0/None -> 140.
5. `DbColumn.get_definition`: `NOT NULL` untuk `Check, Int, Currency, Float, Percent` (bukan Long Int, Duration, Rating);
   default Check/Int `cint(default)`, Currency/Float/Percent `flt(default)` (selalu ada: `DEFAULT 0` / `DEFAULT 0.0`),
   tipe lain `DEFAULT <escape(default)>` bila default tidak kosong, bukan `DEFAULT_SHORTCUTS` (`Today`, `__user`, `now`,
   …) dan tidak diawali `:`; `not_nullable` (properti DocField v16) menambah `NOT NULL` dengan
   `get_not_null_defaults`; `UNIQUE` bila `unique` dan tipe bukan text/longtext dan bukan `for_modification`.

Contoh DDL nyata [P] (x2 `S4_add_many`, `S5_propsetter`, `S6_fieldtype_change`):

```
ALTER TABLE `tabKT Simple` ADD COLUMN `custom_research_qty` int(11) NOT NULL DEFAULT 0
ALTER TABLE `tabKT Simple` ADD COLUMN `custom_research_flag` tinyint(4) NOT NULL DEFAULT 1      -- default "1"
ALTER TABLE `tabKT Simple` ADD COLUMN `custom_research_kind` varchar(140) DEFAULT 'A'
ALTER TABLE `tabKT Simple` ADD COLUMN `custom_research_amt` decimal(21,2) NOT NULL DEFAULT 0.0 -- precision "2"
ALTER TABLE `tabKT Simple` ADD COLUMN `custom_research_link` uuid                               -- Link KT UUID
ALTER TABLE `tabKT Simple` ADD COLUMN `custom_research_text` text
ALTER TABLE `tabKT Simple` ADD COLUMN `custom_research_code` varchar(64)                        -- length 30
ALTER TABLE `tabKT Simple` ADD COLUMN `custom_research_uniq` varchar(140) UNIQUE
ALTER TABLE `tabKT Simple` ADD UNIQUE INDEX IF NOT EXISTS `custom_research_uniq` (`custom_research_uniq`)
ALTER TABLE `tabKT Simple` MODIFY `title` varchar(200)                                          -- Property Setter length 200
ALTER TABLE `tabKT Simple` MODIFY `custom_research_note` text                                   -- Data -> Small Text
```

`information_schema` sesudahnya [P]: `custom_research_amt decimal(21,2) NOT NULL DEFAULT 0.00`, `custom_research_qty
int(11) NOT NULL DEFAULT 0`, `custom_research_kind varchar(140) DEFAULT 'A'`, `custom_research_uniq varchar(140) UNI`
(index `custom_research_uniq`, `non_unique = 0`).

### 2.8 `MariaDBTable.alter` dan efek sampingnya [S][P]

Urutan: `build_for_alter_table` per kolom meta (field ber-nilai + `_user_tags, _comments, _assign, _liked_by` untuk
non-child, `_seen` bila `track_seen`; virtual dilewati) terhadap `get_table_columns_description` (kolom `index` = kolom
pertama dari index non-unique **mana pun**, termasuk index gabungan). Daftar `add_column`, `change_type`,
`set_default`, `change_nullability`, `add_unique`, `add_index`, `drop_unique`, `drop_index`. Lalu empat ALTER terpisah
(masing-masing `sql_ddl` = commit + DDL): `ADD COLUMN …` (semua kolom baru dalam satu ALTER saat `updatedb` dipanggil
sekali; Customize Form memanggilnya sekali per Custom Field), `DROP INDEX …`, `MODIFY …` + `ADD UNIQUE INDEX …` (+
`modify name uuid` bila autoname berubah ke/dari UUID), `ADD INDEX <f>_index`. Unique untuk kolom yang hilang dari meta
ikut di-drop. `DROP INDEX` non-unique hanya bila `get_column_index` menemukan index satu kolom (index gabungan seperti
`reference_doctype_reference_name_index` dilewati): baseline semua DocType snapshot [P] menunjukkan `drop_index`
"kandidat" di 13 DocType (Activity Log, Comment, Communication, ToDo, Version, File, …) tetapi tidak satu pun
menghasilkan `DROP INDEX` karena index-nya gabungan. Port wajib meniru `get_column_index` (termasuk `Column_name =
BINARY`, `Seq_in_index = 1`, `Index_type != 'FULLTEXT'`, cek index gabungan `Seq_in_index = 2`).

Error `run_alter`: 1062 -> "{fieldname} field cannot be set as unique in {table}, as there are non-unique existing
values" (fieldname = `str(e).split("'")[-2]`, yaitu nama key); data truncated (`ER.TRUNCATED_WRONG_VALUE` 1292) -> "Cannot change field type
in {doctype}: some existing values cannot be converted to the new type" judul "Incompatible Values" (di luar migrate);
lainnya diteruskan (500).

`DBTable.validate` (sebelum sync): fieldname >= 64 karakter -> "Fieldname is limited to 64 characters ({0})"; varchar
di luar 1..1000; varchar mengecil -> `SELECT MAX(CHAR_LENGTH(col))`, bila data lebih panjang length dikembalikan ke nilai
lama dan msgprint "Reverting length to {cur} for '{f}' in '{dt}'. Setting the length as {new} will cause truncation of
data." (tanpa error).

Efek samping lain satu field baru [P]:

| Tabel | Perubahan |
| --- | --- |
| `tabCustom Field` | +1 (nama `<dt>-<fieldname>`, `module` NULL, `owner` user sesi) |
| `tab<dt>` | kolom baru (DDL) |
| `tabPermission Log` | +1 (`status` "Added", `for_doctype` "DocType", `for_document` dt, `reference_type` "Custom Field", `changes` JSON indent 0 `{"from": {"ignore_user_permissions": "", "permlevel": ""}, "to": {"ignore_user_permissions": 0, "permlevel": 0}}`); tidak untuk Section/Column/Tab Break/Fold dan tidak untuk hapus |
| `tabProperty Setter` | `field_order` bila urutan berubah |
| `tabVersion` | 0 (insert tidak membuat Version; `db_update` juga tidak) |
| `tabDeleted Document` + `tabComment` | per Custom Field/Property Setter yang dihapus |
| `tabSingles`, `tabCustomize Form Field` | tidak ditulis (Customize Form tidak pernah di-`save`; `on_update`-nya menghapus keduanya bila di-save lewat jalur lain) |
| Redis | `clear_cache(doctype)`: `delete_keys("*<dt>*")`, `doctype_meta::<dt>`, `metadata_version` baru, dan ulang `after_commit`/`after_rollback` |
| Realtime | `list_update`/`doc_update` untuk Custom Field dan Property Setter (`notify_update` biasa, after commit) [S] |

### 2.9 Penggabungan meta dan cache [S][K]

`Meta.process` (bukan special doctype): `add_custom_fields` (`SELECT * FROM tabCustom Field WHERE dt=%s ORDER BY idx
DESC` v16), `apply_property_setters` (`ORDER BY creation DESC`), `sort_fields` (`field_order` Property Setter, lalu
`insert_after` per Custom Field lewat `_update_field_order_based_on_insert_after`; `insert_after` tak dikenal -> ke
akhir), `set_custom_permissions`, `add_custom_links_and_actions` (`links_order`/`actions_order`/`states_order`),
`check_if_large_table`. **Karat sudah memporting semua ini** (`crates/karat-meta/src/loader.rs`, `sort.rs`) dan
`getdoctype KT Simple` dengan 9 Custom Field + Property Setter `field_order` + `label` cocok dengan keluaran Python
(himpunan kunci dokumen DocType sama, urutan 19 field sama, nilai baris Custom Field pertama sama; percobaan pertama)
**[K][P]**; `savedocs` dokumen KT Simple dengan nilai Custom
Field (termasuk Link `uuid`) dan error unique 417 "Research Uniq must be unique" `UniqueValidationError` juga sudah
nyata **[K]**.

Cache: `frappe.clear_cache(doctype=dt)` = `clear_doctype_cache` (controller cache, `erase_persistent_caches`,
`valid_columns`, `_clear_doctype_cache_from_redis` sekarang **dan lagi setelah commit dan setelah rollback**) +
`reset_metadata_version`. `get_meta(cached=False)` menyimpan hasilnya ke cache (`client_cache`, L2 Redis + L1 per
proses dengan `CLIENT TRACKING`). Karena `updatedb` commit di tengah, proses lain bisa memuat meta "setengah jadi"
antara `clear_cache` dan commit; ulangan `after_commit` membersihkannya lagi.

Boot/Desk: `metadata_version` baru membuat Desk membuang cache meta `localStorage` pada boot berikutnya; tab yang
sedang terbuka tetap memakai meta lama sampai `frappe.model.with_doctype` dipanggil ulang (Desk yang menyimpan
customization memanggil `clear_locals_and_refresh`). `getdoctype` selalu dari server (tanpa `cached_timestamp`
khusus) [S].

### 2.10 `get_row_size_utilization` [O][S]

`frappe.has_permission("DocType", throw=True)` lalu `flt(get_row_size(doctype) / 65535 * 100, 2)`, exception apa pun
-> `0.0`. `get_row_size` menjumlahkan perkiraan byte per kolom dari `INFORMATION_SCHEMA.COLUMNS WHERE TABLE_NAME =
'tab<dt>'` **tanpa filter `TABLE_SCHEMA`**: hasilnya bergantung pada hak user DB. Diverifikasi [O]: sebagai root di
server MariaDB bersama `tabKT Simple` = 40.340 byte (10 skema), dibatasi skema oracle = 4.034 byte = 6,155 % -> `6.16`
(sama dengan jawaban oracle). User DB site oracle dan Karat (`GRANT ALL ON <db>.*`) hanya melihat skemanya sendiri.
Customize Form (Single, tanpa tabel) -> `SUM` NULL -> `int(None)` TypeError -> `0.0`.

### 2.11 `get_orphaned_columns`, `trim_table`, `reset_layout`, `get_link_filters_from_doc_without_customisations` [O][S]

- `get_orphaned_columns(doctype)`: `only_for("System Manager")`, `frappe.db.begin(read_only=True)`, `trim_table(dt,
  dry_run=True)`. KT Simple oracle: `{"message":[]}` [O].
- `trim_table`: kolom tabel dikurangi `get_fieldnames_with_value()` meta segar, dikurangi kolom generated, kecuali
  `default_fields + optional_fields + child_table_fields` dan nama diawali `_`; urutan dari `set` (nondeterministik);
  tidak dry-run -> `drop_columns` (satu ALTER `DROP` banyak kolom).
- `reset_layout`: hapus Property Setter `field_order` dan `insert_after` lewat `frappe.db.delete` (tanpa Deleted
  Document), `clear_cache`, fetch; tanpa setter -> `None` dan **tanpa fetch** (respons `docs` = dokumen klien apa adanya).
- `get_link_filters_from_doc_without_customisations(doctype, fieldname)`: `frappe.get_doc("DocType", doctype)` (tanpa
  cek izin: `get_doc` tanpa `check_permission`) lalu `link_filters` field itu; `IndexError` bila field tidak
  ada [S].

## 3. Contoh request/response nyata

Cookie, CSRF token, `__frappe_exc_id`, dan traceback disamarkan/dipotong. Berkas mentah ada di scratch
`/tmp/claude-1001/s/655688306844/scratchpad/m5-plan/customize/` (`o_*.txt` oracle, `k_*.txt` Karat, `x2.json`,
`x3.json`, `x4.json` Python-pada-DB-pribadi, `pw/oracle/captured.json` payload Desk yang dicegat).

### 3.1 `fetch_to_customize` Administrator [O]

```
POST /api/method/run_doc_method            Host: oracle.localhost, X-Frappe-CSRF-Token: <csrf>, Cookie: sid=<sid>
Content-Type: application/x-www-form-urlencoded
method=fetch_to_customize&docs={"name":"Customize Form","doctype":"Customize Form","__unsaved":1,
  "fields":[],"actions":[],"links":[],"states":[], ...nilai getdoc..., "doc_type":"KT Simple"}

200 {"docs":[{"name":"Customize Form","doc_type":"KT Simple","label":"","search_fields":"title,status",
  "grid_page_length":0,"rows_threshold_for_grid_search":0,"istable":0,"is_calendar_and_gantt":0,"editable_grid":0,
  "quick_entry":0,"track_changes":1,"track_views":0,"allow_auto_repeat":0,"allow_import":0,"allow_bulk_edit":0,
  "queue_in_background":0,"naming_rule":"Random","autoname":"hash","max_attachments":0,"hide_toolbar":0,
  "allow_copy":0,"make_attachments_public":0,"protect_attached_files":0,"enable_upload_first_workflow":0,
  "title_field":"title","show_title_field_in_link":0,"translated_doctype":0,"link_display_mode":"Search",
  "show_image_in_link":0,"force_re_route_to_default_view":0,"show_preview_popup":0,"show_name_in_global_search":0,
  "email_append_to":0,"sort_field":"creation","sort_order":"DESC","doctype":"Customize Form",
  "actions":[],"links":[],"states":[],"__unsaved":1,
  "fields":[{"name":"rd288apio2","docstatus":0,"idx":1,"is_system_generated":0,"label":"Title","fieldtype":"Data",
     "fieldname":"title","non_negative":0,"reqd":1,"unique":0,"is_virtual":0,"in_list_view":1,"in_standard_filter":1,
     ...,"length":0,...,"is_custom_field":0,"parent":"Customize Form","parentfield":"fields",
     "parenttype":"Customize Form","doctype":"Customize Form Field"}, ... 10 baris]}]}
```

Tanpa `message`, tanpa `_server_messages`. Urutan kunci dokumen induk: `name`, `doc_type`, `label`, lalu properti
sesuai urutan kolom tabel, `doctype`, tabel, `__unsaved` (cocokkan dengan `expect_same: raw`).

### 3.2 Penolakan [O]

```
user_limited  POST run_doc_method method=fetch_to_customize ...      -> 403
  {"exc_type":"PermissionError","_server_messages":"[\"{\\\"message\\\":\\\"User <strong>user_limited@example.com</strong>
   does not have access to this document: Customize Form\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\"}\"]",
   "_error_message":"No permission for Customize Form"}                (Karat identik, tanpa `exc` [K])
user_limited  GET getdoc doctype=Customize Form name=Customize Form  -> 403 (bentuk sama)
user_limited  POST get_row_size_utilization doctype=KT Simple        -> 403 "...does not have doctype access via role
   permission for document <strong>DocType</strong>", "_error_message":"No permission for DocType", ada "exception"
user_limited  GET get_orphaned_columns doctype=KT Simple             -> 403 "exception":"frappe.exceptions.PermissionError"
Administrator fetch doc_type=User       -> 417 ValidationError "Core DocTypes cannot be customized." (indicator red,
   raise_exception 1)
Administrator fetch doc_type=KT Single  -> 417 ValidationError "Single DocTypes cannot be customized."
Administrator fetch doc_type=KT Nope    -> 404 DoesNotExistError "DocType KT Nope not found" (tanpa "exception")
Administrator fetch doc_type=""         -> 200 {"docs":[{"name":"Customize Form","doc_type":"","fields":[],...}]}
Administrator reset_layout doc_type=""  -> 200 dokumen yang sama
```

### 3.3 Endpoint bantu [O]

```
POST frappe.core.doctype.doctype.doctype.get_row_size_utilization doctype=KT Simple      -> 200 {"message":6.16}
POST ...get_row_size_utilization doctype=Customize Form                                    -> 200 {"message":0.0}
GET  frappe.custom.doctype.customize_form.customize_form.get_orphaned_columns doctype=KT Simple -> 200 {"message":[]}
GET  frappe.custom.doctype.custom_field.custom_field.get_fields_label doctype=KT Simple (user_limited)
  -> 200 {"message":[{"value":"title","label":"Title"},{"value":"qty","label":"Qty"},{"value":"rate","label":"Rate"},
     {"value":"amount","label":"Amount"},{"value":"status","label":"Status"},{"value":"posting_date","label":"Posting
     Date"},{"value":"user","label":"User"},{"value":"column_break_1","label":"Column Break 1"},{"value":"notes",
     "label":"Notes"},{"value":"secret_note","label":"Secret Note"}]}
GET  ...get_fields_label doctype=ToDo (user_limited) -> 200, label kosong untuk break tanpa label
     ({"value":"description_and_status","label":""})
GET  ...get_fields_label doctype=User (Administrator) -> 200 {"_server_messages":"[\"{\\\"message\\\":\\\"Custom Fields
     cannot be added to core DocTypes.\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\"}\"]"} (tanpa message)
```

### 3.4 Payload simpan dari Desk (dicegat, tidak sampai server) [O]

```
POST /api/method/run_doc_method   method=save_customization&docs=<17.762 byte>
docs = {"name":"Customize Form", ...properti..., "doc_type":"KT Simple","label":"","__unsaved":1,
  "actions":[],"links":[],"states":[],
  "fields":[
    {"docstatus":0,"doctype":"Customize Form Field","name":"new-customize-form-field-nozynulpcy","__islocal":1,
     "__unsaved":1,"owner":"Administrator","is_system_generated":0,"fieldtype":"Data",...,"is_custom_field":0,
     "parent":"Customize Form","parentfield":"fields","parenttype":"Customize Form","idx":1,"label":"Title",
     "fieldname":"title","length":0,"columns":0},
    ... 9 baris standar lagi (semua __islocal, nama new-customize-form-field-<acak>) ...,
    {"docstatus":0,"doctype":"Customize Form Field","name":"new-customize-form-field-fguvhtpahh","__islocal":1,
     "__unsaved":1,"owner":"Administrator","is_system_generated":0,"fieldtype":"Data","translatable":1,
     ...,"is_custom_field":1,"parent":"Customize Form","parentfield":"fields","parenttype":"Customize Form",
     "idx":11,"__run_link_triggers":1,"fieldname":"research_m5_note","label":"Research M5 Note"}]}
```

### 3.5 Hasil `save_customization` dan Custom Field (Python Frappe asli di DB pribadi) [P]

Dari skenario Desk yang sama (field Data "Research M5 Note", `translatable: 1`, x5):

```
response.docs = [<Customize Form hasil fetch ulang, 11 baris; baris baru bernama "KT Simple-custom_research_m5_note">]
message_log   = [{"message":"KT Simple updated","as_table":false,"title":"Message","alert":1}]
tabCustom Field: {"name":"KT Simple-custom_research_m5_note","fieldname":"custom_research_m5_note","translatable":1,
                  "idx":10,"insert_after":"secret_note"}
DDL: ALTER TABLE `tabKT Simple` ADD COLUMN `custom_research_m5_note` varchar(140)
```

Variasi lain (x2, x4):

| Skenario | Status | Pesan / efek |
| --- | --- | --- |
| Tambah Int unique pada tabel berisi | 417 ValidationError | "custom_research_intu field cannot be set as unique in tabKT Simple, as there are non-unique existing values"; **Custom Field +1 ter-commit tanpa kolom** |
| Ubah fieldtype Custom Field Text -> Int | 417 | "Fieldtype cannot be changed from Text to Int in row 16"; tanpa tulisan |
| `unique` pada Select standar | 417 NonUniqueError | "KT Simple: Fieldtype Select for Status cannot be unique" (Property Setter sempat disisip lalu di-rollback) |
| `unique` pada `title` yang punya nilai ganda | 417 NonUniqueError | "KT Simple: Field 'Title' cannot be set as Unique as it has non-unique values" |
| `unique` pada `secret_note` (semua NULL) | 200 | Property Setter `KT Simple-secret_note-unique` = "1"; `` ALTER TABLE ... ADD UNIQUE INDEX IF NOT EXISTS `secret_note` (`secret_note`) `` |
| fieldtype Data -> Text + `unique` 1 -> 0 dalam satu simpan | 417 NonUniqueError | "KT Simple: Fieldtype Text for Secret Note cannot be unique" (Property Setter `fieldtype` divalidasi `on_update` sebelum setter `unique` diproses; jebakan 6.2 butir 8) |
| Custom Field Check default "2" | 417 | "The default value for the Check field <strong>Research Chk</strong> must be either '0' or '1'"; INSERT di-rollback (validasi sebelum DDL) |
| `options` pada Int standar | 200 | msgprint "You can't set 'Options' for field Qty" lalu "KT Simple updated"; tanpa Property Setter |
| `precision` "2" pada Currency standar `rate` | 200 | Property Setter saja, **tanpa DDL**; tambah Custom Field berikutnya -> `` ALTER TABLE ... MODIFY `rate` decimal(21,2) NOT NULL DEFAULT 0.0 `` (jebakan 6.2 butir 9) |
| `length` 200 pada `title` | 200 | Property Setter `length` "200" + `` MODIFY `title` varchar(200) `` |
| Data -> Small Text pada Custom Field | 200 | `db_update` Custom Field + `` MODIFY `custom_research_note` text `` |
| Hapus Custom Field dari daftar | 200 | Custom Field dihapus (Deleted Document, Comment), Property Setter `field_order` diganti, **kolom tetap** |
| `reset_to_defaults` | 200 `{"docs":[...]}` tanpa pesan | Custom Field -11, Property Setter -4, Deleted Document +15, kolom tetap |
| `reset_layout` | 200 | `` DELETE FROM `tabProperty Setter` WHERE `name` IN ('KT Simple-main-field_order') `` (tanpa Deleted Document) |
| `trim_table` | 200 | `` ALTER TABLE `tabKT Simple` DROP `custom_research_qty`, DROP ... `` (11 kolom yatim) |
| Custom Field ke child KT Child | 200 "KT Child updated" | `` ALTER TABLE `tabKT Child` ADD COLUMN `custom_research_child_qty` int(11) NOT NULL DEFAULT 0 `` |
| `savedocs` Custom Field (form Custom Field) | 200 "Saved" | DDL + Permission Log seperti Customize Form; `fieldname` "Research_Given" -> `research_given` (tanpa awalan `custom_`), `insert_after: "append"` -> field terakhir |
| `savedocs` Custom Field ubah Int -> Data / Int -> Float | 417 | "Fieldtype of <strong>custom_research_form</strong> in KT Simple cannot be changed from Int to Data" |
| `savedocs` Custom Field fieldname `save` | 417 | "Fieldname save conflicting with meta object" |
| `frappe.delete_doc("Custom Field", …)` | 200 | Deleted Document +1, Comment +1, tanpa DDL |
| `create_custom_field("KT Simple", {"label": "Research Ren", "fieldtype": "Int"})` | – | fieldname `frappe.scrub(label)` = `research_ren` (tanpa awalan `custom_`), nama `KT Simple-research_ren` |
| `rename_fieldname(cf, "custom_research_ren2")` | 200 | `` ALTER TABLE … CHANGE COLUMN `research_ren` `custom_research_ren2` int(11) `` (NOT NULL dan DEFAULT 0 hilang), `fieldname` diubah lewat `db_set`, nama dokumen tetap `KT Simple-research_ren`, msgprint "Custom field renamed to custom_research_ren2 successfully." |
| `` rename_fieldname(cf, "custom_x` varchar(10), ADD COLUMN `custom_injected") `` | 200 | injeksi DDL berhasil (6.1 butir 5) |

Waktu Python (indikatif, DB pribadi, termasuk DDL): tambah satu field 0,3-0,7 detik; fetch 15-35 ms (cache hangat).

### 3.6 Keadaan Karat sekarang [K]

```
GET  getdoctype doctype=Customize Form with_parent=1  -> 200, identik dengan oracle (5 dokumen)
GET  getdoc doctype=Customize Form ...                -> 501 NotImplementedError "Karat M1: getdoc Customize Form (onload
                                                        controller Python)"
POST run_doc_method method=fetch_to_customize ...     -> 501 "Karat M1: execute_doc_method Customize Form.fetch_to_customize
                                                        (controller)"
POST get_row_size_utilization                         -> 501 "Karat M1: method frappe.core.doctype.doctype.doctype.
                                                        get_row_size_utilization"
GET  get_fields_label                                 -> 501 "Karat M1: method frappe.custom.doctype.custom_field.
                                                        custom_field.get_fields_label"
user_limited run_doc_method                           -> 403 identik dengan oracle
```

DDL eksternal ke DB Karat yang sedang jalan (Custom Field dibuat Python Frappe asli pada DB pribadi): sebelum
invalidasi, meta L1 basi dan kolom baru tidak muncul (tanpa error); sesudah `PUBLISH karat_m5r2|karat:invalidate
{"kind":"all"}`, `getdoctype` memuat field baru, `GET /api/resource` mengembalikan nilai kolom baru di 8 dari 8
request (keempat koneksi pool yang statement `SELECT *`-nya sudah ter-prepare sebelum DDL), dan
`frappe.client.set_value` menulisnya. Cache prepared statement sqlx aman terhadap `ALTER TABLE ADD COLUMN` (MariaDB
me-reprepare dan mengirim definisi kolom baru) [K].

## 4. Keadaan Karat sekarang (HEAD `9f123c9`, binary 13 Des 13:24)

### 4.1 Yang sudah nyata

| Bagian | Lokasi | Bukti |
| --- | --- | --- |
| Penggabungan Custom Field, Property Setter, `field_order`/`insert_after`, Custom DocPerm, link/action/state custom, `is_large_table` ke meta | `crates/karat-meta/src/loader.rs` (`add_custom_fields`, `apply_property_setters`, `set_table_property`, `set_custom_permissions`, `add_custom_links_and_actions`), `crates/karat-meta/src/sort.rs` | `getdoctype KT Simple` dengan 9 Custom Field Frappe identik [K][P] (percobaan pertama) dan field baru muncul setelah invalidasi [K] |
| `getdoctype Customize Form` (bundel 5 meta, body 196.875 byte) | `crates/karat-meta/src/form.rs`, `crates/karat-desk` | identik dengan oracle [K] |
| Simpan/baca dokumen dengan kolom Custom Field, termasuk Link `uuid`, Currency ber-precision, error unique 417 `UniqueValidationError` "Research Uniq must be unique" | `crates/karat-doc` (generik dari meta) | [K] percobaan pertama (`k_save.txt`, `k_save_dup.txt`) |
| `frappe.clear_cache(doctype=…)`: hapus kunci Redis `*<dt>*`, hash `last_modified`/`linked_doctypes`/`workflow`, `notification_count`, `is_table`, `doctype_modules`, `metadata_version` baru, bump epoch L1 `Meta` (`All` untuk DocType) dan publish `Meta`+`Singles` ke `<db>|karat:invalidate` | `crates/karat-meta/src/cache.rs:clear_doctype_cache` | belum dipanggil jalur tulis mana pun ("milik M3", tidak pernah dipakai); diuji `tests/cache_redis.rs` |
| Bus invalidasi lintas proses (FR-META-3) | `crates/karat-db/src/cache/bus.rs` | [K]: `PUBLISH … {"kind":"all"}` membuat proses memuat ulang meta |
| Cache skema per epoch `Meta` (`table_exists`, `table_columns`, `estimate_count`) | `crates/karat-meta/src/schema.rs` | ikut bump `Meta` |
| Antrean after-commit/after-rollback (`AfterCommit::Invalidate(Bus)`), flush per commit tengah handler (`Ctx::flush_after_commit`, M4-D10) | `crates/karat-core/src/after_commit.rs`, `crates/karat-core/src/tx.rs`, `crates/karat-http/src/after_commit.rs` | dipakai Single, File, delete_bulk |
| `run_doc_method` v1/v2 dengan `DocController::methods()` untuk controller `Ported` | `crates/karat-desk/src/handler.rs`, `crates/karat-doc/src/ops.rs:run_method_on` | File `optimize_file` (M4) |
| `make_perm_log` (`doc_events["*"]`) dengan `insert_perm_log` Report | `crates/karat-doc/src/doc_events.rs`, `crates/karat-doc/src/report.rs` | M4 |
| `delete_doc` generik (Deleted Document, Comment `Deleted`, `__Auth`, `__global_search`, Tag Link) | `crates/karat-doc/src/delete.rs` | M3 |
| `core_doctypes_list` | `crates/karat-core/src/model.rs:CORE_DOCTYPES` | M1 |
| Statement ter-prepare sqlx tetap benar setelah `ALTER TABLE ADD COLUMN` | sqlx 0.8 + MariaDB | [K] 8/8 |

### 4.2 Yang stub / D-4 (ID `docs/stubs.md`)

| Perilaku | Jawaban sekarang | Baris |
| --- | --- | --- |
| `getdoc Customize Form`, semua `run_doc_method` Customize Form, simpan/hapus Custom Field dan Property Setter lewat REST/`savedocs` | 501 D-4 (controller `Unported`) | S-DOC-12 (M5, `SPEC.md:411`) |
| Permission Log Custom Field/Property Setter (`get_permission_log_options`) | D-4 "make_perm_log …" | S-DOC-12 |
| `get_row_size_utilization`, `get_fields_label`, `get_orphaned_columns`, `rename_fieldname`, `get_link_filters_from_doc_without_customisations` | 501 D-4 "method … " | S-HTTP-02 |
| Method whitelisted controller selain File | D-4 | S-HTTP-21 bagian (a) |
| Simpan dokumen DocType ber-`in_global_search`/`show_name_in_global_search` (bisa muncul setelah admin menyalakannya lewat Customize Form) | D-4 | S-DOC-08 (global search FR-JOB-1 `SPEC.md:367`, M5) |
| Property Setter Date/Datetime/Time non-ISO | D-4 | S-META-09 (pengecualian biaya bernama; Customize Form menulis `default` ber-`property_type` Text, bukan tanggal) |
| Hapus DocType `DocType` (Custom Field, `delete_controllers`, DDL) | D-4 | S-DOC-12 (M6) |

### 4.3 Yang belum ada sama sekali

- DDL dan schema sync: tidak ada `type_map`, `get_definition`, `DbTable`, `updatedb`, `sql_ddl` di crate mana pun
  (`karat-db/src/lib.rs` hanya menyebut "DDL dan schema sync" di doc comment). Harness juga menganggap DDL sebagai error
  (`dbdiff::reset_db`: "himpunan tabel harus sama (DDL = error)"; `scripts/roundtrip.sh` langkah 1: skema harus sama
  dengan pristine).
- Validasi meta `validate_fields`/`validate_fields_for_doctype`, `validate_series`, `validate_autoincrement_autoname`,
  `check_email_append_to`, `check_fieldname_conflicts` (butuh daftar atribut `dir(Document)` per kelas controller).
- Ulangan `clear_cache` setelah commit/rollback (`cache_manager.py:142-144`).
- Predikat string Python `str.isalpha`/`isdigit`/`isalnum` dan regex `\W` Unicode (dipakai `set_fieldname`,
  `add_custom_field`, `validate_column_name`).

### 4.4 Yang salah atau rapuh

- Tidak ada yang salah secara teramati di jalur baca yang diuji. Kerapuhan: L1 meta tidak punya TTL, jadi DDL dari luar
  Karat (bench console, oracle Python, migrate) tidak terlihat sampai invalidasi; percobaan pertama meninggalkan
  proses Karat yang memegang meta KT Simple ber-9 Custom Field walau DB-nya sudah dipulihkan ulang (proses lama itu
  sudah dihentikan dalam riset ini). Ini sesuai DEV-22/M2-D4 (tanpa L2), tetapi harness yang memulihkan DB di bawah
  Karat yang hidup **wajib** publish `{"kind":"all"}` (sudah dilakukan `reset_db` sisi Karat).

## 5. Kebutuhan M5

### 5.1 Wajib nyata

| # | Kebutuhan | Acuan |
| --- | --- | --- |
| W1 | FR-DB-8 inti: `type_map` MariaDB, `get_definition` (UUID, Int->bigint, decimal configurable, varchar min 64), `DbColumn.get_definition`/`build_for_alter_table`/`default_changed*`, `DBTable.validate` (64 karakter, varchar 1..1000, revert length), `MariaDBTable.alter` (empat ALTER berurutan, unique/index, `get_column_index`), `run_alter` (pemetaan 1062/1292), `sql_ddl` (commit + flush after-commit + DDL), `updatedb` (commit di akhir), `get_table_columns_description`, `drop_columns` | FR-DB-8 `SPEC.md:290`, acceptance 1 |
| W2 | Controller Custom Field `Ported` (`autoname`, `before_insert`, `validate`, `on_update`, `on_trash`; `set_fieldname`; `get_permission_log_options` -> Permission Log) | `SPEC.md:411`, FR-DESK-8 |
| W3 | Controller Property Setter `Ported` (`autoname`, `validate`, `on_update` -> `validate_fields_for_doctype`, `on_trash`; `get_permission_log_options`); `frappe.make_property_setter`, `delete_property_setter` | `SPEC.md:411` |
| W4 | Controller Customize Form `Ported` (`on_update`; method `fetch_to_customize`, `save_customization`, `reset_to_defaults`, `reset_layout`, `trim_table`) termasuk `allow_property_change`, field order, links/actions/states custom, auto-repeat field, `validate_series`, `validate_autoincrement_autoname`, `check_email_append_to`, pesan "{dt} updated" | `SPEC.md:356`, `SPEC.md:411`, acceptance 1 |
| W5 | `validate_fields_for_doctype`/`validate_fields` (30 pemeriksaan, pesan persis) dan `validate_decimal_length`, `check_fieldname_conflicts` (manifest atribut kelas) | dipakai W2-W4; dipakai ulang DocType M6 |
| W6 | Endpoint `get_row_size_utilization` (Desk memanggilnya di setiap refresh Customize Form; tanpa itu 501 di konsol E2E), `get_fields_label` (form Custom Field), `get_orphaned_columns` (tombol Trim Table), `get_link_filters_from_doc_without_customisations` (dialog link filter form builder) | FR-DESK-8 |
| W7 | `frappe.clear_cache(doctype)` lengkap: panggilan dari W2-W4 dan ulangan `after_commit`/`after_rollback` (`AfterCommit::Invalidate(Bus)`), invalidasi segera setelah setiap `sql_ddl` (flush) supaya proses lain tidak menyimpan meta setengah jadi | FR-META-3 `SPEC.md:276` |
| W8 | Form Custom Field Desk (`savedocs` Custom Field insert/update/delete) | FR-DESK-8 ("Custom Field lewat Desk") |
| W9 | `rename_fieldname` (POST, System Manager, `rename_column` DDL `` ALTER TABLE … CHANGE COLUMN `old` `new` <tipe saja> ``, `db_set(notify=True)`, referensi `insert_after`/`__Auth`, `frappe.db.commit()`, `frappe.clear_cache()` penuh; nama dokumen Custom Field **tidak** berubah) dengan DEV-48 bila disetujui (6.1 butir 5) | FR-DESK-8 (tombol di form Custom Field). Alternatif tunda di 5.2 |

### 5.2 Boleh ditunda

| Perilaku | Ke | Jangkar | Alasan |
| --- | --- | --- | --- |
| Customize Form `label` (terjemahan nama DocType: `set_name_translation` membuat/mengubah/menghapus Translation; `fetch_to_customize` membaca Translation) | M7 | `SPEC.md:80` (terjemahan) | Translation `Unported` (hook `on_update`/`on_trash`/`validate`), Desk M5 berbahasa Inggris. Baca Translation di fetch tetap nyata (tabel kosong). Usul baris stub baru D-4 bila `label` tidak kosong atau Translation untuk `doc_type` ada |
| `DbTable.create` (tabel belum ada untuk DocType non-Single) | M6 | `SPEC.md:412` (controller DocType M6) | Hanya terjadi saat DocType baru dibuat; M5 tidak membuat DocType. D-4 bila `is_new()` |
| `rename_fieldname` (bila tidak masuk W9) | M7 | `SPEC.md:82` (rename) | Menyentuh rename kolom dan `db_set(notify)`; Desk hanya memunculkan tombolnya di form Custom Field. Rekomendasi tetap port (W9) karena kecil |
| Update DocType Layout saat Custom Field dihapus | M6 | `SPEC.md:412` (lewat S-DOC-12, DocType Layout `Unported` hook `validate`) | Snapshot 0 DocType Layout; jalurnya otomatis D-4 sebelum menulis apa pun (hapus belum terjadi, tanpa DDL) |
| Fieldtype `Vue Component` di Custom Field (`check_vue_component_options` -> `get_ui_islands`) | Saat app | `docs/m1/decisions.md:23` (D-12) | Island berasal dari app; frappe sendiri tanpa island berarti selalu error "Island … is not on this site." yang bisa langsung di-port; hanya bila daftar island dibaca dari hook app lain jadi D-4 |
| `create_custom_fields` massal (`in_create_custom_fields`, `ignore_validate`, `in_setup_wizard`) dan `model/sync.py` | M6 | `SPEC.md:385`/`SPEC.md:389-390` (SDK, install/migrate) | Hanya dipakai install app/patch/migrate |
| Rebuild global search (`frappe.enqueue("frappe.utils.global_search.rebuild_for_doctype")`) saat `show_name_in_global_search`/`in_global_search` berubah | **M5 bersama FR-JOB-1** | `SPEC.md:367` | Bergantung pada riset jobs/global search; bila global search tidak di-port di M5, butuh keputusan (jangkar M5 tidak sah untuk menunda). Sementara: D-4 sebelum menulis apa pun bila flag rebuild akan menyala |

### 5.3 Baris stub yang terhapus atau terpecah

- **S-DOC-12**: Custom Field, Property Setter, Customize Form (dan Customize Form Field sebagai child tanpa hook)
  keluar dari daftar `Unported`; `make_perm_log` untuk Custom Field dan Property Setter nyata. Sisa baris tetap
  (DocType Layout, Translation, hapus DocType, kelompok M6).
- **S-HTTP-02**: lima method di W6/W9 keluar dari jalur D-4 umum.
- **S-HTTP-21** bagian (a): kalimat "method whitelisted controller" kini dikecualikan untuk Customize Form (lewat
  `DocController::methods`).
- **Baru** (usul): S-DESK-08 Customize Form `label`/Translation (M7 `SPEC.md:80`), S-META-10 `DbTable.create` (M6
  `SPEC.md:412`); rebuild global search hanya bila diputuskan tidak di M5.
- S-DOC-08 dan S-META-09 tidak berubah.

### 5.4 Fixture v5 (opsional, dikoordinasikan dengan topik lain)

Semua skenario di bagian 7 bisa memakai DocType v4 (KT Simple, KT Child, KT Parent, KT Types, KT UUID) dalam
`isolation: reset`. Fixture v5 hanya mempermudah:

1. DocType standar khusus kustomisasi, mis. `KT Customize` + child `KT Customize Row` (modul `Karat Fixtures V5`,
   autoname hash, field Data/Int/Currency ber-precision/Select/Link/Text Editor/Table) dengan dokumen seed bernilai ganda
   (uji unique gagal) dan teks > 140 karakter (uji "Data Too Long"), supaya spec E2E DDL tidak mengubah KT Simple yang
   dipakai spec lain.
2. Satu DocType `custom = 1` (uji "Only standard DocTypes are allowed to be customized from Customize Form.").
3. Satu DocType ber-`allow_auto_repeat = 1` tanpa field `auto_repeat` (uji pembuatan Custom Field + DDL **di dalam
   fetch**).
4. User System Manager bukan Administrator (bersama topik users): uji "Custom Field … is created by the Administrator and
   can only be deleted through the Administrator account." dan Customize Form oleh System Manager biasa.
5. (Hanya bila DEV-47 di 6.1 disetujui) role dengan `read` Customize Form tanpa `write`.

### 5.5 Kebutuhan harness

| # | Kebutuhan | Bukti biaya |
| --- | --- | --- |
| H-C1 | `dbdiff::reset_db` mendukung tabel yang skemanya berubah: deteksi beda `information_schema` COLUMNS/STATISTICS per tabel terhadap pristine, lalu `DROP TABLE` + `CREATE TABLE … LIKE <pristine>` + `INSERT … SELECT *` (bukan `DELETE` + `INSERT` yang gagal karena jumlah kolom berbeda). Tabel baru di luar pristine tetap error (DocType baru = M6) | [diukur] 0,18 detik untuk `tabKT Simple` + `tabKT Child` (skema, engine, row format, collation, checksum identik dengan pristine) vs pemulihan snapshot penuh 27,6-50,6 detik |
| H-C2 | `db_check` jenis baru `schema: tab<X>` (atau kunci `schema_check`) yang membandingkan COLUMNS (nama, tipe, nullable, default, key, extra, urutan) dan STATISTICS (index, non_unique, seq, kolom) kedua sisi | kecil |
| H-C3 | Skenario DDL hanya jalan dengan `DIFFTEST_RESET=all` (jendela gerbang); terhadap oracle hidup dilaporkan `TIDAK-DIJALANKAN` (mekanisme `isolation: reset` yang ada). Pemeriksa skenario (`--check`) menolak skenario yang memanggil `save_customization`/`reset_to_defaults`/`trim_table`/insert Custom Field tanpa `isolation: reset` | kecil |
| H-C4 | `scripts/schema-noop.sh <db>`: container sekali pakai dari image oracle (pola `scripts/roundtrip.sh`, `--network host`) menjalankan `MariaDBTable(dt).validate(); alter()` untuk semua DocType dengan `run_alter` direkam tanpa dieksekusi; lulus bila tidak ada DDL. Dijalankan atas DB Karat setelah urutan DDL Karat (tanpa reset), mis. DB E2E sebelum dipulihkan | [P] baseline snapshot + Custom Field buatan Frappe: 328 DocType, 0 DDL; satu container, belasan detik |
| H-C5 | `scripts/roundtrip.sh` langkah 1 tetap (skenario DDL di-reset); tambahkan varian yang menerima beda skema terhadap pristine asalkan H-C4 lulus | kecil |
| H-C6 | E2E Karat dua proses (`KARAT_URL_B`): proses B melihat field baru tanpa restart; H9 atas log B (`getdoctype` B memuat field) | spec baru |
| H-C7 | DB E2E Karat: spec DDL berjalan terakhir atau memakai DocType fixture v5, lalu tabel dipulihkan (H-C1) supaya spec lain tidak melihat kolom baru | kecil |
| H-C8 | Penjaga oracle hidup: tambah ke `karat-difftest counters`/`seed-docs` jumlah Custom Field, Property Setter, dan hash skema tabel KT (`information_schema`), supaya DDL tak sengaja di oracle hidup terdeteksi | kecil |

## 6. Jebakan, kasus tepi, bug upstream

### 6.1 Keamanan

1. **Izin `read` cukup untuk DDL** [S]: `run_doc_method` hanya memeriksa `read` atas Customize Form dan tidak ada method
   Customize Form yang memeriksa `write`. Role yang diberi `read` Customize Form lewat Custom DocPerm (tanpa hak Custom
   Field/Property Setter) tetap bisa: menghapus Property Setter yang ada dengan mengembalikan properti ke nilai standar
   (penghapusan tanpa cek izin; bila properti itu `length`/`unique`/`fieldtype` maka `updatedb` ikut menjalankan
   `MODIFY`/`DROP INDEX`), membuat, mengubah, dan menghapus baris custom DocType Link/Action/State, menghapus Property
   Setter `field_order`/`insert_after` (`reset_layout`), dan men-drop kolom yatim (`trim_table`, kehilangan data). Yang
   tetap tertolak: membuat Property Setter baru (`create` Property Setter), menambah/menghapus Custom Field
   (`create`/`delete` Custom Field), dan `reset_to_defaults` (`delete` Property Setter); `fetch_to_customize` yang
   membuat Custom Field `auto_repeat` juga tertolak tanpa `create` Custom Field. Bawaan hanya
   System Manager yang punya akses, jadi tidak terlihat di fixture. **Usul DEV-47 fail-safe** (preseden
   DEV-25/42/45/46): method yang menulis (`save_customization`, `reset_to_defaults`, `reset_layout`, `trim_table`)
   menuntut `write` Customize Form (`frappe.has_permission("Customize Form", "write", throw=True)`, PermissionError
   standar) sebelum langkah pertama; tidak mengubah skenario mana pun dengan fixture v4; masuk draf GHSA
   orchestrator. Butuh keputusan (bagian "Pertanyaan").
2. `get_fields_label` dan `get_link_filters_from_doc_without_customisations` membuka metadata DocType apa pun ke user
   yang login [O]/[S]. Usul **tiru** (metadata, bukan data; tidak ada preseden DEV untuk meta).
3. Nama kolom dan nilai di DDL: fieldname selalu lewat `validate_column_name` (regex `[\W]` Unicode Python) di
   `validate_fields` (dipanggil `on_update` sebelum DDL) dan di `build_for_alter_table` (kolom baru); `length` dan
   `precision` di-`cint` (Custom Field `length` DF.Int; Property Setter di-cast dari `property_type`); default di-escape
   `frappe.db.escape` (pymysql `escape_string`: `\0 \n \r \\ ' " \x1a`, dibungkus `'…'`; **dikoreksi** K1). Port wajib
   memakai escape yang sama persis (bukan binding; DDL tidak menerima parameter) dan menolak fieldname di luar `\w`
   sebelum menyusun SQL. `validate_fieldtype_length`, `validate_fields.check_unique_and_text`, `DBTable.validate`, dan
   `get_column_index` menyusun SQL dengan f-string fieldname dari meta (sudah tervalidasi).
4. Pesan msgprint memuat label mentah dari admin (HTML tidak di-escape upstream); tiru.
5. **Injeksi SQL di DDL `rename_fieldname`** [P]: fieldname baru hanya di-`lower()` oleh `set_fieldname` (tanpa
   `validate_column_name`) lalu disisipkan ke `` ALTER TABLE … CHANGE COLUMN `old` `{new}` {type} ``. Diverifikasi di DB
   pribadi: fieldname ``custom_x` varchar(10), ADD COLUMN `custom_injected`` menghasilkan ``ALTER TABLE `tabKT Simple`
   CHANGE COLUMN `custom_research_ren2` `custom_x` varchar(10), add column `custom_injected` int(11)`` (dua kolom,
   tipe berubah), msgprint "Custom field renamed to … successfully.", lalu meta DocType itu rusak (`updatedb` berikutnya
   `InvalidColumnName`). Hanya System Manager (`only_for`), satu statement `ALTER` tabel yang sama. **Usul DEV-48
   fail-safe**: jalankan `validate_column_name` pada fieldname baru sebelum DDL (`InvalidColumnName` "Fieldname {0}
   cannot have special characters like {1}"), seperti jalur Custom Field biasa; masuk draf GHSA. Butuh keputusan.
6. `rename_column` mengirim ulang **hanya tipe kolom** (`get_column_type`), jadi `NOT NULL` dan `DEFAULT` hilang [P]:
   Int `int(11) NOT NULL DEFAULT 0` menjadi `int(11)` NULL tanpa default, dan `updatedb` sesudahnya tidak
   memperbaikinya (Int termasuk `NOT_NULL_TYPES` yang dikecualikan dari `change_nullability`; tipe dan default
   ter-`cint` sama). Tiru. Akibat untuk harness: H-C4 buta terhadap hilangnya `NOT NULL`; H-C2 (bandingkan dengan oracle)
   yang menangkapnya.

### 6.2 Transaksi dan DDL

7. **Commit di tengah request** [P]: setiap Custom Field baru = `commit` + `ALTER`; kegagalan sesudahnya tidak
   membatalkan yang sudah ter-commit. Kasus nyata: Int/Check unique pada tabel berisi -> Custom Field yatim tanpa kolom
   (417); simpan dokumen DocType itu sesudahnya akan gagal `Unknown column` (1054, diturunkan [S]: `db_insert` menyebut
   semua kolom valid meta). Bug upstream teramati,
   bukan keamanan: **tiru** (alami bila urutan statement sama; MariaDB meng-commit implisit sebelum DDL). Harness
   `isolation: reset` wajib karena alasan ini juga.
8. **Validasi antara Property Setter** [P]: `Property Setter.on_update` menjalankan `validate_fields_for_doctype` setelah
   **setiap** setter, sehingga perubahan gabungan bergantung urutan `docfield_properties` (`fieldtype` sebelum `unique`):
   Data -> Text sekaligus `unique` 1 -> 0 gagal "Fieldtype Text for Secret Note cannot be unique". Tiru (iterasi urutan
   tabel yang sama).
9. **Precision tanpa DDL lalu MODIFY belakangan** [P]: precision <= 6 pada Currency/Float/Percent standar hanya membuat
   Property Setter (`update_db` tetap salah), padahal `get_definition` v16 memakai precision sebagai skala decimal.
   `updatedb` berikutnya (Custom Field apa pun pada DocType itu) menjalankan `MODIFY rate decimal(21,2)`, membulatkan
   data lama. Tiru (alami dari `get_definition`); catat di laporan sebagai risiko data.
10. **`idx` 0-based** [P]: `add_custom_field` menyimpan `idx = i` (posisi 0-based) sementara meta memberi `idx` 1-based;
   simpan berikutnya (walau tanpa perubahan) memicu `db_update` semua Custom Field yang `idx`-nya beda dan
   `update_db = True` (x3 `S_noop`: 8 UPDATE tanpa DDL). Tiru supaya dbdiff `tabCustom Field.idx` sama.
11. `reset_to_defaults` tidak menghapus Property Setter `options` dan `naming_series` serta Custom Field
   system-generated; filter `!=` memakai `ifnull` (setter DocType ber-`field_name` NULL ikut terhapus) [P].
12. `trim_table` menyusun `DROP` dari `set` Python (urutan acak per proses); kolom generated dilewati. Difftest: bandingkan
    skema sesudah, bukan teks SQL.
13. `DBTable.validate` membatasi fieldname `>= 64` (bukan `> 64` seperti `validate_column_length`): fieldname 64 karakter
    lolos `validate_fields` lalu gagal di `updatedb` "Fieldname is limited to 64 characters" (sebelum DDL, jadi bersih).
14. `validate_fieldtype_length` memakai panjang `type_map` (140 untuk Data), bukan length baru; menurunkan length 200 ->
    100 dengan data 120 karakter lolos, lalu `DBTable.validate` mengembalikan length kolom ke 200 dengan msgprint
    "Reverting length to 200 for 'title' in 'KT Simple'. Setting the length as 100 will cause truncation of data."
    sementara Property Setter tetap 100 [S]. Tiru.
15. Metadata lock: `ALTER TABLE` menunggu transaksi lain yang menyentuh tabel (MariaDB `lock_wait_timeout` bawaan 1 hari);
    request lain ke tabel itu antre di belakang ALTER. Pool Karat tidak menyimpan transaksi menganggur, jadi risiko hanya
    request panjang serentak. Upstream sama; jangan menambah timeout sendiri tanpa DEV.
16. `get_row_size` tanpa filter `TABLE_SCHEMA` [O]: benar hanya bila user DB site dibatasi skemanya sendiri. Karat wajib
    menjalankannya dengan user site (bukan root); catat di `docs/difftest.md` dan pemeriksaan `karat doctor` M6.

### 6.3 Fieldname dan teks

17. Field baru dari Desk: fieldname klien **diabaikan** kecuali diawali `custom_`; server membentuknya dari label
    (`custom_` + huruf/angka/`_` Unicode, lower). Fieldname via form Custom Field dipakai apa adanya (lower, tanpa awalan)
    [P]. `isalpha`/`isdigit`/`\w` Python berbeda dari `char::is_alphabetic`/`is_numeric` Rust (mis. `Nl`, `No`, tanda
    gabung): perlu tabel dari CPython 3.14 (Unicode 16.0) atau crate kategori umum yang versinya dipatok.
18. Section/Column/Tab Break tanpa label: `random_string(5)` -> fieldname nondeterministik (difftest: `volatile` atau
    selalu beri label).
19. `restricted` +"1" (`name` -> `name1`), dan `check_fieldname_conflicts` memakai `dir(controller class)`; kelas
    `Document` punya ratusan atribut (`save`, `insert`, `meta`, `get`, `flags`, `as_dict`, …). Butuh manifest yang
    dibangkitkan dari Python oracle (perluasan `oracle/scripts/gen_core_controllers.py`), bukan daftar tulisan tangan.
20. Payload Desk: semua baris `__islocal` dengan nama acak; jangan menganggap baris `__islocal` sebagai field baru.
21. `translatable: 1` bawaan form builder untuk Data ikut tersimpan di Custom Field (x5); `Custom Field.validate`
    mematikannya hanya bila fieldtype tidak mendukung terjemahan.
22. JSON `field_order` memakai `json.dumps` default (`", "` sebagai pemisah) [P]; nilai Property Setter selalu teks
    (`"1"`, `"200"`), dibaca balik lewat `cast(property_type)`.

### 6.4 Cache dan proses

23. Meta L1 Karat tanpa TTL: perubahan DDL/Custom Field dari luar Karat tidak terlihat tanpa publish invalidasi [K].
24. Upstream mengulang pembersihan cache setelah commit dan rollback; tanpa ulangan, proses lain yang memuat meta di
    antara `clear_cache` dan commit akhir (mis. setelah Property Setter `field_order` disisip tetapi sebelum commit)
    menyimpan meta basi tanpa batas waktu di Karat (upstream dibatasi TTL L1 600 detik). W7 wajib.
25. Desk tab lain memakai meta lama sampai `with_doctype` dipanggil ulang; `metadata_version` baru hanya berlaku saat boot
    berikutnya (tiru; bukan bug Karat).
26. `bootinfo` (mis. `link_display_mode`/`show_image_in_link` dari Property Setter, `crates/karat-desk/src/boot/keys.rs`)
    tidak dibersihkan `clear_cache(doctype)` upstream; tiru (tidak menambah pembersihan).

## 7. Usulan desain Rust dan daftar uji

### 7.1 Modul

- **`crates/karat-db/src/schema/`** (baru; tanpa ketergantungan ke `karat-meta`):
  - `type_map.rs`: `TYPE_MAP`, konstanta `VARCHAR_LEN`, `MAX_COLUMN_LENGTH`, `DEFAULT_COLUMNS`, `OPTIONAL_COLUMNS`,
    `STANDARD_VARCHAR_COLUMNS`, `CHILD_TABLE_COLUMNS`, `DEFAULT_SHORTCUTS`, `NOT_NULL_TYPES`, `CONFIGURABLE_DECIMAL_TYPES`,
    `DEFAULT_DECIMAL_LENGTH`/`PRECISION`, `MAX_DECIMAL_LENGTH`, `MAX_ROW_SIZE_LIMIT`.
  - `column.rs`: `ColumnSpec` (fieldname, fieldtype, length, default, search_index, options, unique, precision,
    not_nullable, `link_is_uuid: bool` yang diisi pemanggil), `get_definition`, `DbColumn::definition(for_modification)`,
    `default_changed`, `default_changed_for_decimal`, `default_changed_for_time`, `validate_column_name` (regex `\W` versi
    Python), `escape_default` (port `pymysql.escape_string`; **dikoreksi** K1).
  - `describe.rs`: `table_columns_description` (query persis upstream), `column_index(table, fieldname, unique)` (SHOW
    INDEX + cek index gabungan), `has_index`, `column_type`, `row_size` (query `get_row_size`, tanpa filter skema).
  - `table.rs`: `TableSpec` (doctype, istable, track_seen, sort_field, autoname, is_virtual, columns), `DbTable::validate`,
    `DbTable::alter` (empat daftar query), `run_alter` (pemetaan error), `drop_columns`, `rename_column` (W9).
  - `ddl.rs`: `sql_ddl(ctx, sql)` = `ctx.db.commit_and_chain()` + `ctx.flush_after_commit()` + eksekusi DDL di transaksi
    baru + commit (**dikoreksi** K2); semua DDL lewat satu fungsi ini (dicatat sebagai `TxEvent`, dihitung `queries`).
- **`crates/karat-meta/src/schema.rs`** (perluas): `table_spec(ctx, &DocMeta)` (`get_fieldnames_with_value(with_field_meta)`
  + optional columns + `_seen`, resolusi `link_is_uuid` lewat `get_meta(options).autoname == "UUID"` dan
  `frappe.db.exists("DocType")`), `updatedb(ctx, doctype)` (select `issingle`, `Exception("Wrong doctype …")`, meta
  `cached=False`, validate, sync, commit; `is_new()` -> D-4 stub M6), `trim_table(ctx, doctype, dry_run)`.
- **`crates/karat-meta/src/cache.rs`**: `clear_doctype_cache` menambah antrean `AfterCommit::Invalidate(Bus(Meta, dt))`
  dan `AfterRollback` yang sama (W7), serta pembersihan Redis ulang di runner.
- **`crates/karat-doc/src/doctype_validate.rs`** (baru, dipakai ulang M6): `validate_fields(ctx, &DocMeta)`,
  `validate_fields_for_doctype`, `validate_links_table_fieldnames`, `validate_series`, `validate_autoincrement_autoname`,
  `validate_decimal_length`, `check_email_append_to`, `get_fields_not_allowed_in_list_view`, `check_fieldname_conflicts`
  (membaca atribut kelas dari manifest `core_controllers` yang diperluas dengan `dir()` per kelas).
- **`crates/karat-doc/src/custom/`** (baru): `custom_field.rs` (`CustomFieldController`, `set_fieldname`,
  `create_custom_field`), `property_setter.rs` (`PropertySetterController`, `make_property_setter`,
  `delete_property_setter`), `customize_form.rs` (`CustomizeFormController` dengan `methods()` lima method,
  `doctype_properties`, `docfield_properties`, tabel link/action/state, `ALLOWED_FIELDTYPE_CHANGE`,
  `ALLOWED_OPTIONS_CHANGE`). Didaftarkan di `ControllerRegistry::builtin` seperti `report::register`. Permission Log
  lewat `report::insert_perm_log` (cabang baru di `doc_events.rs:make_perm_log`).
- **`crates/karat-core/src/pystr.rs`** (perluas): `py_isalpha`, `py_isdigit`, `py_isalnum`, `py_word_char` dari tabel
  CPython yang dibangkitkan (`oracle/scripts/gen_unicode_tables.py`, data di `crates/karat-core/data/`), tanpa dependency
  baru; alternatif `unicode-properties` (sudah transitif di lock) butuh entri `docs/deps.md` dan pemeriksaan versi
  Unicode.
- **`crates/karat-desk`**: endpoint `get_row_size_utilization`, `get_fields_label`, `get_orphaned_columns`,
  `get_link_filters_from_doc_without_customisations`, `rename_fieldname` (registry method biasa).

Urutan statement Karat harus sama dengan upstream (bagian 2.6) karena commit tengah request menentukan apa yang tersisa
setelah error, dan dbdiff membandingkan `tabCustom Field`, `tabPermission Log`, `tabDeleted Document`, `tabComment`,
`tabProperty Setter`.

### 7.2 Skenario difftest

`read/` dan `desk/` (shared, aman di oracle hidup karena tidak menulis atau ditolak sebelum menulis):

| Berkas | Isi |
| --- | --- |
| `read/customize/fetch_doctypes.yaml` | Admin `fetch_to_customize` KT Simple, KT Child (child), KT Parent (Table), KT Types (semua fieldtype, permlevel, mask), KT Validate (`fetch_from`, `allow_on_submit`), KT UUID, KT Series (Custom DocPerm), `expect_same: [status, body, raw]` |
| `read/customize/fetch_errors.yaml` | `doc_type` User/KT Single/KT Nope/""; `reset_layout` tanpa setter; `trim_table` tanpa kolom yatim (tidak menulis: `columns_to_remove` kosong; pastikan dulu `get_orphaned_columns` = `[]`) |
| `read/customize/perm_limited.yaml` | `user_limited`/`user_perm`: getdoc Customize Form, `run_doc_method` kelima method, `get_row_size_utilization`, `get_orphaned_columns`, `rename_fieldname` -> 403 (tanpa tulisan) |
| `read/customize/helpers.yaml` | `get_row_size_utilization` (KT Simple, KT Types, Customize Form, DocType tak ada), `get_fields_label` (admin, limited, KT Restricted, ToDo, User, tak ada), `get_orphaned_columns` (KT Simple, KT Single, tak ada), `get_link_filters_from_doc_without_customisations` |
| `desk/customize_form_open.yaml` | Urutan Desk 2.2 langkah 1-9 (getdoctype, getdoc, row size, validate_link_and_fetch, fetch, getdoctype target) |

`write/` (semua `isolation: reset`, hanya di jendela gerbang; `db_check` + `schema` H-C2):

| Berkas | Isi |
| --- | --- |
| `write/customize/add_field_desk.yaml` | Payload Desk persis (3.4) menambah Data; respons, `tabCustom Field`, `tabPermission Log`, skema `tabKT Simple`; lalu getdoctype, savedocs KT Simple dengan nilai custom, getdoc |
| `write/customize/add_field_types.yaml` | Int, Check default 1, Select default, Currency precision 2, Float length 25 precision 4, Int length 15 (bigint), Link KT UUID (`uuid`), Link KT Simple, Text, Text Editor, Section Break berlabel, Data length 30 (`varchar(64)`), Data unique, Table ke child; skema |
| `write/customize/unique_orphan.yaml` | Int unique pada tabel berisi (417, Custom Field yatim ter-commit), fetch ulang, simpan dokumen KT Simple (1054), hapus field yatim |
| `write/customize/property_setters.yaml` | label, hidden, `reqd` nyala, `length` 200 (MODIFY), swap urutan (`field_order`), msgprint `options`/`allow_on_submit`/`reqd` mati/`read_only` mati/`in_list_view` Text Editor/`translatable` |
| `write/customize/doctype_properties.yaml` | `title_field`, `search_fields`, `sort_field`/`sort_order`, `quick_entry`, `max_attachments`, `autoname` -> `autoincrement` (error), `email_append_to` tanpa sender (error) |
| `write/customize/fieldtype_change.yaml` | Data -> Small Text/Select (boleh), Currency -> Float, Text -> Int (417), length turun dengan data panjang ("Data Too Long"), Data -> Text + unique (jebakan 6.2 butir 8) |
| `write/customize/precision_quirk.yaml` | precision 2 pada `rate` lalu tambah Custom Field: MODIFY `rate` dan pembulatan data (dbdiff) |
| `write/customize/validation_errors.yaml` | Check default "2", Select default di luar options, Link tanpa options, hidden+reqd tanpa default, unique Select, unique dengan nilai ganda, label sangat panjang (fieldname >= 64), `in_global_search` pada break |
| `write/customize/remove_reset_trim.yaml` | hapus Custom Field (kolom tetap), `get_orphaned_columns`, `trim_table` (skema), `reset_to_defaults`, `reset_layout` |
| `write/customize/links_actions_states.yaml` | baris custom DocType Link/Action/State (tersimpan dengan `parenttype` "Customize Form"), urutan (`links_order`), hapus baris custom |
| `write/customize/child_table.yaml` | Custom Field di KT Child, savedocs KT Parent dengan nilai child |
| `write/custom_field/form.yaml` | savedocs Custom Field: fieldname diberikan, `insert_after: append`, konflik `save`, fieldname ganda ("A field with the name … already exists"), ToDo, ubah label (Version), ubah fieldtype ditolak, hapus (`frappe.client.delete`) |
| `write/custom_field/rename_fieldname.yaml` | (W9) rename sukses, nama sama ("Old and new fieldnames are same."), kolom sudah ada, system generated |
| `write/property_setter/rest.yaml` | `frappe.client.insert` Property Setter `length` (tanpa DDL), efek meta, hapus |

Jumlah: 5 baca/desk + 14 tulis = 19 skenario, ±130 langkah.

### 7.3 E2E Playwright

- `e2e/tests/desk-customize.spec.ts` (`@M5`, target Karat; oracle hanya di jendela gerbang dengan pemulihan): login
  Administrator, `/desk/customize-form`, pilih DocType, tambah field Data lewat form builder (tombol `.add-new-field-btn
  button.add-field-btn`, ketik "Data", Enter, isi label di panel properti), klik Update, alert "… updated"; buka form baru
  DocType itu di proses A, isi field baru, simpan, muat ulang (nilai tetap); buka dokumen yang sama di proses B
  (`KARAT_URL_B`): field dan nilainya tampil tanpa restart (FR-META-3); nol error konsol, nol pageerror, nol 5xx
  (termasuk `get_row_size_utilization`). Acceptance 1.
- `e2e/tests/desk-custom-field.spec.ts` (`@M5`): form Custom Field baru (`dt`, label, fieldtype, `insert_after` dari
  `get_fields_label`), simpan, field muncul di form DocType target.
- Spec DDL berjalan terakhir dalam run `e2e-karat` atau memakai DocType fixture v5, lalu H-C1 memulihkan tabel; sesudahnya
  H-C4 atas DB E2E (bukti skema Karat = skema Frappe).

### 7.4 Unit test

- `karat-db` schema: golden `get_definition` 1.480 kasus (dibangkitkan dari Python oracle seperti matriks scratch
  `x1_out.json`, disimpan `crates/karat-db/tests/data/get_definition.v16.63.1.json`), `DbColumn::definition`
  (NOT NULL/default/unique/`for_modification`), `default_changed*` (decimal NULL/""/0.0, Time HH:MM, varchar kutip dan
  backslash), klasifikasi `build_for_alter_table`, urutan dan bentuk query `alter`, pemetaan error `run_alter`, escape
  default (karakter kontrol, kutip, backslash, Unicode).
- Integrasi DB (`KARAT_TEST_SITES`): `updatedb` menambah kolom setiap fieldtype, idempoten (kedua kali tanpa DDL),
  `information_schema` sama dengan golden Frappe, `get_column_index` melewati index gabungan.
- `karat-doc`: `set_fieldname` (label ASCII, Unicode, karakter khusus, `restricted`, break tanpa label),
  aturan fieldname `add_custom_field`, `idx`/`insert_after`, `allow_fieldtype_change` (semua pasangan grup),
  `allow_property_change` per cabang, keputusan `field_order`, kesetaraan nilai `make_property_setter`
  (int vs teks), `is_standard_or_system_generated_field`, setiap pemeriksaan `validate_fields` (pesan persis).
- `karat-core` pystr: tabel `isalpha`/`isdigit`/`isalnum`/`\w` dibandingkan dengan dump CPython (semua code point).

## 8. Perkiraan ukuran dan urutan kerja

| Bagian | Produksi | Uji | Skenario |
| --- | --- | --- | --- |
| W1 schema/DDL (`karat-db/schema`, `karat-meta` spec/updatedb/trim) | 1.400-1.800 | 900-1.200 (+ golden JSON) | dalam tabel 7.2 |
| W5 `doctype_validate` (30 pemeriksaan + series/autoincrement/email/conflicts) | 900-1.200 | 600-800 | `validation_errors` |
| W2/W3 Custom Field + Property Setter + Permission Log | 600-800 | 400-500 | `custom_field/*`, `property_setter/*` |
| W4 Customize Form (5 method, link/action/state, auto repeat) | 1.000-1.300 | 500-700 | `customize/*` |
| W6/W9 endpoint bantu + rename | 300-400 | 150-250 | `helpers`, `rename_fieldname` |
| W7 cache after-commit + flush DDL | 100-200 | 100-150 | E2E dua proses |
| pystr Unicode + manifest atribut kelas (generator Python + data) | 200-300 + data | 150 | – |
| Harness H-C1..H-C8 (reset skema, `schema` db_check, `schema-noop.sh`, penjaga) | 500-700 | 200-300 | – |
| E2E 2 spec | – | 250-350 | 2 spec |
| **Jumlah** | **5.000-6.700** | **3.250-4.400** | **19 skenario (±130 langkah) + 2 spec** |

Dengan laju M4 (±5,8 ribu baris produksi per H, dengan gerbang), area ini ±0,9-1,2 H kerja agen murni ditambah
waktu jendela gerbang untuk menjalankan skenario `isolation: reset` terhadap oracle.

Urutan kerja (setiap langkah lulus difftest sebelum lanjut):

1. **Fondasi tanpa DDL** (bisa paralel): pystr Unicode + generator manifest atribut kelas; `doctype_validate.rs`;
   harness H-C1/H-C2/H-C3/H-C8. Skenario `read/customize/*` dan `desk/customize_form_open` (Customize Form `Ported`
   dengan `fetch_to_customize` saja, endpoint W6).
2. **Schema sync** W1 + `sql_ddl` + W7, uji golden dan integrasi DB, `scripts/schema-noop.sh` (H-C4) atas DB yang
   diubah Python Frappe dan atas DB yang diubah Karat.
3. **Custom Field** W2 + form Custom Field (W8) + `write/custom_field/form`.
4. **Property Setter** W3 + `write/property_setter/rest`.
5. **Customize Form simpan/reset/trim** W4 + skenario `write/customize/*`.
6. **E2E** 7.3 dua proses + H-C6/H-C7, lalu H-C4 atas DB E2E; `rename_fieldname` (W9) bila diputuskan.
7. Dokumen: `docs/stubs.md` (5.3), `docs/upstream-map.md`, `docs/deviations.md` (DEV-47 bila disetujui),
   `docs/difftest.md` (DDL, `schema` db_check, `schema-noop`), CHANGELOG FR-DESK-8/FR-DB-8.

Ketergantungan lintas topik: global search (jobs, FR-JOB-1) untuk flag rebuild; user System Manager non-Administrator
(users) untuk uji `on_trash`; fixture v5 (5.4) bila topik lain juga membutuhkannya; anggaran CI 45 menit (skenario
reset ±0,5-1 detik per skenario untuk pemulihan tabel + FLUSHALL oracle + login ulang, ±19 skenario).

## Pertanyaan untuk orchestrator/user

Nomor DEV-47/DEV-48 di dokumen ini adalah usulan; nomor final ditentukan orchestrator (topik riset lain mungkin juga
mengusulkan deviasi).


1. DEV-47 (6.1 butir 1): tuntut `write` Customize Form untuk method yang menulis (fail-safe), atau tiru upstream
   (`read` cukup)? Rekomendasi: fail-safe, masuk draf GHSA.
2. DEV-48 (6.1 butir 5): validasi fieldname baru `rename_fieldname` sebelum DDL (fail-safe terhadap injeksi DDL oleh
   System Manager), atau tiru? Rekomendasi: fail-safe, masuk draf GHSA.
3. `rename_fieldname`: port di M5 (W9, rekomendasi) atau tunda M7 (`SPEC.md:82`)?
4. Rebuild global search dari Customize Form: diputuskan bersama topik jobs (FR-JOB-1 M5).
5. Fixture v5 (5.4): perlu DocType khusus kustomisasi atau cukup DocType v4 + pemulihan tabel?
6. Q2 (pilot, `SPEC.md:705`): default SPEC (tanpa pilot, DocType fixture generik) dipakai di sini.

## Lampiran: pembersihan riset ini

- Selesai: proses Karat pribadi port 18792 dihentikan (termasuk proses sisa percobaan pertama, pid 95132, yang ternyata
  masih hidup dan memegang port itu); `DROP DATABASE karat_m5r2` dan `DROP USER karat_m5r2`; `var/sites-karat_m5r2`
  dihapus; `flush_karat_redis karat_m5r2` (DB 0) dan kunci `karat_m5r2|*` di DB 3 Redis Karat (cache Python Frappe
  probe) dihapus; binary salinan di scratch dihapus; sesi oracle `user_limited` dan sesi Administrator terakhir di-logout.
- Tersisa (penghapusan ditolak izin agen, perlu orchestrator): tiga kunci RQ milik probe Python di **DB 2** Redis Karat
  127.0.0.1:6320 (`rq:job:karat.localhost||dcd2cc20-407b-4a5b-b717-7bcaca93c315` berisi job
  `frappe.model.delete_doc.delete_dynamic_links` untuk Custom Field `KT Simple-custom_research_form`,
  `rq:queue:home-frappe-frappe-bench:default`, `rq:queues`); DB 2 kosong sebelum riset ini. Dua sesi Administrator oracle
  dari login yang cookie-nya tertimpa (satu dari `login.sh`, satu dari run Playwright pertama yang gagal sebelum logout)
  tidak bisa di-logout dan akan kedaluwarsa sendiri.
- Tidak ada dokumen `research-m5-` yang dibuat di oracle; semua probe tulis berjalan di DB pribadi. Berkas probe kecil
  (±3,7 MB) tetap di scratch sebagai bukti.

## Catatan koreksi (13 Des 2026, revisi 1 rencana M5)

Klaim di atas yang terbukti salah saat review independen rencana (`docs/m5/plan.md` bagian "Riwayat revisi", revisi 1).
Teks asli dibiarkan; penanda "dikoreksi" menunjuk ke butir di bawah.

- **K1 (bagian 6.1 butir 3 dan 7, escape default):** oracle v16 tidak memakai PyMySQL. Konektor bawaannya mysqlclient
  (`frappe/database/__init__.py:78-94`, `use_mysqlclient` bawaan 1; PyMySQL deprecated), dan `frappe.db.escape` di sana
  (`frappe/database/mariadb/mysqlclient.py:273-289`) tidak hanya `escape_string`. Fungsi itu juga mengubah backtick
  menjadi backtick ber-backslash, `%` menjadi `%%`, dan nilai falsy menjadi `''`. Karena DDL dijalankan tanpa parameter
  (`database.py:279-280`: `values` kosong menjadi `None`), MySQLdb tidak memformat ulang `%%`, sehingga DEFAULT kolom
  tersimpan literal `'10%%'`. Reviewer mengonfirmasi lewat bench console baca saja (`` frappe.db.escape("10%`x") `` =
  `` '10%%\\`x' ``). Rujukan `frappe/database/mariadb/database.py` untuk `type_map`, `rename_column`, `updatedb`,
  `get_column_index`, dan `get_table_columns_description` menunjuk modul PyMySQL; kode setaranya yang dipakai oracle ada
  di `mariadb/mysqlclient.py:209-246, 314-326, 371-448, 492-508`. Rencana: M5-D10 (b) dan S12.
- **K2 (bagian 7, `sql_ddl`):** upstream `sql_ddl` (`database.py:471-478`) = `commit()` lalu DDL, tanpa commit eksplisit
  sesudah DDL. `commit()` (`database.py:1224-1244`) menjalankan before_commit, COMMIT, `begin()`, mengosongkan
  `value_cache`, me-reset antrean after-rollback/before-rollback, lalu menjalankan after_commit. Rencana: M5-D10 (b).
