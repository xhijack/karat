# M2: META lengkap (FR-META-1..4) dan endpoint meta untuk semua DocType

Catatan riset M2 untuk FR-META-1 sampai 4 (SPEC "META: metadata (M1 dasar, M2 lengkap)"), endpoint meta
(`frappe.desk.form.load.getdoctype` untuk user mana pun dan `GET /api/v2/doctype/<dt>/meta`), cache meta lintas proses
(FR-META-3, berakhirnya D-1), dan stub M1 `S-META-*`. Ditulis 7 Des 2026 terhadap oracle v16.63.1 yang sedang berjalan,
`reference/frappe` (tag v16.63.1), dan kode Karat HEAD `2de37a8`. Catatan M1 [docs/m1/meta.md](../m1/meta.md) tetap
berlaku (loader, `sort_fields`, `_serialize`, `FormMeta`, user settings); dokumen ini tidak mengulanginya kecuali
ada koreksi atau perilaku baru. Path source relatif ke `reference/frappe/frappe/` kecuali disebut lain.

Penanda:

- **[O]**: diverifikasi dengan request HTTP nyata ke oracle (Administrator, `user_limited`, `user_perm`, Guest), atau
  dengan membaca DB/Redis oracle (hanya `SELECT`, `SCAN`, `TYPE`, `TTL`, `CLIENT LIST`, `PUBSUB CHANNELS`).
- **[K]**: diverifikasi di `bench --site oracle.localhost console` tanpa menulis DB maupun Redis:
  `frappe.client_cache.set_value`, `frappe.cache.set_value`, `frappe.cache.hset` di-monkeypatch menjadi no-op, dan
  baris kustomisasi (Custom Field, Property Setter, Custom DocPerm, DocType Link/Action custom, Client Script, Print
  Format, Kanban Board, `mask`) disuntikkan dengan membungkus `frappe.db.get_values`, `frappe.get_all`,
  `frappe.get_list`, `frappe.db.sql` di memori proses console. Kode yang berjalan adalah kode oracle asli.
- **[KR]**: diverifikasi dengan menjalankan binary Karat `target/debug/karat` (build HEAD) di `127.0.0.1:18186` dengan
  DB pribadi `karat_m2meta` (sudah di-drop setelah riset).
- **[S]**: hanya dari membaca source.

Data yang saya tulis selama riset: tidak ada di DB oracle; di Redis oracle hanya efek samping normal request baca
(`getdoctype` menambah entri `"{}"` di hash `_user_settings` untuk user yang belum punya, seperti di M1). Sesi login
riset sudah di-logout, skrip sementara di container sudah dihapus, proses Karat sudah dimatikan.

## 0. Ringkasan

1. **Loader meta Karat M1 sudah setara oracle, termasuk cabang kustomisasi.** Lima skenario kustomisasi yang dibangkitkan
   di console oracle [K] (Custom Field dengan Section/Column/Tab Break dan `insert_after` berantai/tak dikenal/kosong,
   Property Setter 20 jenis, `field_order` lengkap/parsial/terburuk, Custom DocPerm, DocType Link/Action custom +
   `links_order` + dashboard) saya muat ke DB pribadi Karat dan hasil `getdoctype` Karat **identik byte demi byte**
   (urutan key ikut) dengan keluaran `FormMeta.as_dict(no_nulls=True)` oracle [KR]. Bersama verifikasi M1 untuk 339
   DocType, FR-META-1 dan FR-META-4 untuk Administrator praktis selesai.
2. **Yang tersisa untuk M2 ada di sekitar loader, bukan di dalamnya:** jalur non-Administrator (`masked_fields`,
   `__kanban_column_fields` ber-permission, S-META-03/04), cache Redis milik Karat dengan invalidasi lintas proses
   (FR-META-3, S-META-01, S-BOOT-24), API helper meta untuk konsumen M2 (perm, mesin query, REST), endpoint REST v2
   `doctype/<dt>/meta`, dan lima celah kecil yang saya temukan (bagian 5.1 butir 7).
3. **`getdoctype` tidak punya cek permission** dan hasilnya sama untuk semua user login kecuali `user_settings`,
   `masked_fields`, dan (lewat cache) `__kanban_column_fields` [O]. Guest 403. DocType tidak ada: Administrator 404,
   user tanpa hak baca DocType `DocType` 403 `PermissionError` (lewat `handle_does_not_exist_error`, perm.md 2.11) [O].
4. **REST v2 meta** = `{"data": _serialize(frappe.get_meta(dt), no_nulls=True)}`, `only_for("All")` [O]. Bedanya dengan
   `docs[0]` `getdoctype`: tanpa 17 key FormMeta dan **baris `links` tanpa `added`** (salinan meta di Redis dibuat
   sebelum `load_dashboard` memutasi `links`) [O][K]. Karat M1 justru menyimpan meta hasil `FormMeta` (dengan `added`)
   ke cache meta, jadi harus diubah.
5. **Cache upstream bukan pub/sub buatan sendiri**, melainkan *Redis client-side caching*: L1 per proses (TTL 600 detik,
   1024 key, FIFO) di atas L2 Redis (pickle), invalidasi lewat `CLIENT TRACKING ON REDIRECT <id> NOLOOP` dan channel
   `__redis__:invalidate`, plus channel `clear_persistent_cache` [S][O]. `clear_cache(doctype)` menghapus key dengan
   pola glob `*<doctype>*` (substring, peka huruf) dan juga parent DocType child table itu [S]. Rekomendasi: tiru
   mekanisme ini di Redis milik Karat (bagian 7.3).
6. **Fixture oracle tidak memuat** field `mask`, Kanban Board, Workflow, Client Script, Print Format ber-`doc_type`,
   Property Setter, Custom DocPerm, DocType tree, dan fieldtype Rating, Signature, Barcode, Geolocation, Phone,
   Attachment Gallery, Fold, Heading, Vue Component, Long Int [O]. Cabang ini hanya bisa dibuktikan lewat golden [K]
   (bagian 7.6) kecuali fixture diperluas (pertanyaan terbuka 1).

## 1. Sumber upstream yang dibaca

### 1.1 `model/__init__.py` (konstanta fieldtype, FR-META-2)

| Nama | Baris | Isi |
| --- | --- | --- |
| `data_fieldtypes` | 8–43 | 34 fieldtype yang punya kolom DB |
| `float_like_fields`, `datetime_fields` | 45–46 | `{Float, Currency, Percent}`, `{Datetime, Date, Time}` |
| `attachment_fieldtypes` | 48–51 | `Attach`, `Attach Image` |
| `no_value_fields` / `NO_VALUE_FIELDS` | 53–67 | 12 fieldtype tanpa nilai (termasuk `Table`, `Table MultiSelect`) |
| `display_fieldtypes` | 69–80 | `no_value_fields` tanpa dua tipe Table (10) |
| `numeric_fieldtypes` | 82 | `Currency, Int, Long Int, Float, Percent, Check` |
| `data_field_options` | 84 | opsi field Data: `Email, Name, Phone, URL, Barcode, IBAN` |
| `default_fields` / `DEFAULT_FIELDS` | 86–96 | `doctype, name, owner, creation, modified, modified_by, docstatus, idx` |
| `child_table_fields` | 98 | `parent, parentfield, parenttype` |
| `optional_fields` | 100–101 | `_user_tags, _assign, _liked_by, _seen` |
| `table_fields` | 103 | `Table, Table MultiSelect` |
| `core_doctypes_list` / `CORE_DOCTYPES` | 105–125 | 18 DocType inti (dipakai `get_permitted_fields`) |
| `log_types` | 127–142 | 14 DocType log |
| `std_fields` | 144–160 | 10 field standar dengan label untuk UI |
| `get_permitted_fields` | 219–265 | Lihat perm.md 2.9 |

Pembanding: opsi `fieldtype` di `core/doctype/docfield/docfield.json`, `custom/doctype/custom_field/custom_field.json`,
`customize_form_field.json` (45 tipe, semua kecuali `Long Int`). `database/query.py:37-48` punya `CORE_DOCTYPES`
**lain** (`DOCTYPES_FOR_DOCTYPE` + Custom Field, Property Setter, Module Def, `__Auth`, `__global_search`, Singles,
Sessions, Series) untuk urutan default dan izin filter; jangan dicampur dengan `model.CORE_DOCTYPES`.

### 1.2 `model/meta.py`

| Fungsi | Baris | Peran M2 |
| --- | --- | --- |
| `DEFAULT_FIELD_LABELS` | 48–59 | Label `_lt` untuk 10 kolom standar (`get_label`) |
| `get_meta`, `clear_meta_cache` | 68–97 | `client_cache` `doctype_meta::{meta.name}` |
| `Meta.__init__`, `load_from_db`, `process`, `as_dict` | 145–181 | Lihat m1/meta.md §2.1 |
| `get_link_fields`, `get_data_fields`, `get_phone_fields`, `get_dynamic_link_fields` | 183–193, 216–218 | Helper filter field |
| `get_masked_fields` | 195–214 | Per user, cache Redis `masked_fields::{dt}::{parenttype}::{user}` |
| `get_select_fields`, `get_image_fields`, `get_code_fields` | 220–227 | Helper filter field |
| `get_set_only_once_fields`, `_set_only_once_fields` | 229–242 | + `creation`, `owner` |
| `get_table_fields` | 244–245 | `include_computed` |
| `get_global_search_fields` | 247–253 | + `name` bila `show_name_in_global_search` |
| `get_valid_columns`, `_valid_columns` | 255–273 | **Special doctype: kolom tabel tanpa `_comments`** |
| `get_valid_fields`, `_valid_fields` | 275–289 | Kolom tabel hanya saat install/migrate |
| `get_field`, `has_field`, `get_label`, `get_translated_label`, `get_options`, `get_link_doctype` | 291–328 | |
| `get_search_fields` | 330–336 | `search_fields or "name"`, + `name` |
| `get_fields_to_fetch`, `_fields_to_fetch_by_link`, `_link_fields_to_validate` | 338–362 | M3 |
| `get_list_fields`, `get_custom_fields`, `get_title_field` | 364–384 | |
| `get_translatable_fields`, `is_translatable`, `get_workflow`, `get_naming_series_options` | 386–406 | |
| `add_custom_fields`, `apply_property_setters`, `add_custom_links_and_actions`, `check_if_large_table` | 408–512 | Lihat m1/meta.md |
| `_fields`, `_table_fields`, `_non_computed_table_fields`, `_table_doctypes`, `init_field_caches` | 514–545 | |
| `sort_fields`, `_update_fields_based_on_order`, `set_custom_permissions` | 547–651 | |
| `get_fieldnames_with_value`, `get_fields_to_check_permissions` | 653–678 | |
| `get_high_permlevel_fields`, `get_permitted_fieldnames`, `get_select_fieldnames`, `get_permlevel_access`, `get_permissions` | 680–763 | perm.md 2.9 |
| `get_dashboard_data`, `add_doctype_links` | 765–844 | Mutasi `link.added` |
| `get_row_template`, `get_list_template`, `get_web_template`, `is_nested_set` | 846–864 | |
| `get_parent_dt` | 870–881 | |
| `get_field_currency`, `get_field_precision`, `get_precision_from_currency_format` | 888–967 | Sudah di `karat-doc::format` |
| `get_default_df` | 970–981 | |
| `trim_tables`, `trim_table` | 984–1038 | M5 |
| `_update_field_order_based_on_insert_after` | 1041–1063 | |
| `CACHE_PROPERTIES`, `_get_fetch_from_link_fieldname`, `_serialize` | 1066–1099 | |

### 1.3 Form meta, endpoint, cache

| File: fungsi | Baris | Isi |
| --- | --- | --- |
| `desk/form/meta.py`: `ASSET_KEYS`, `get_meta` | 13–47 | `doctype_form_meta::{doctype}` (nama yang diminta), mati di developer_mode |
| `desk/form/meta.py`: `FormMeta.__init__`, `load_assets`, `as_dict` | 50–80 | `__dict__.update(get_meta(...).__dict__)` (dangkal), `masked_fields(parenttype)` |
| `desk/form/meta.py`: `add_code`, `_add_code`, `add_html_templates`, `add_code_via_hook` | 82–142 | M1 |
| `desk/form/meta.py`: `add_custom_script` | 144–182 | `__custom_js`, `__custom_list_js` |
| `desk/form/meta.py`: `load_print_formats`, `load_workflows`, `load_templates`, `load_dashboard` | 202–244 | |
| `desk/form/meta.py`: `load_kanban_meta`, `load_kanban_column_fields` | 246–260 | `frappe.get_list` ber-permission, `PermissionError` ditelan |
| `desk/form/meta.py`: `get_code_files_via_hooks`, `get_js` | 263–284 | M1 |
| `desk/form/load.py`: `getdoctype`, `get_meta_bundle` | 62–90 | Child bundle memakai `parenttype=doctype` |
| `api/v2.py`: `get_meta` | 220–222 | `frappe.only_for("All")`, `return frappe.get_meta(doctype)` |
| `api/v2.py`: `url_rules` | 330 | `Rule("/doctype/<doctype>/meta", methods=["GET"], endpoint=get_meta)` |
| `api/__init__.py`: `handle`, `API_URL_MAP` | 23–100 | `data` bukan None → `frappe.response["data"]`; `strict_slashes=False` |
| `cache_manager.py`: `clear_doctype_cache`, `_clear_doctype_cache_from_redis` | 132–199 | Hapus `*{dt}*`, parent, after_commit/after_rollback |
| `cache_manager.py`: `clear_cache`, `reset_metadata_version` | 297–346 | |
| `utils/redis_wrapper.py`: `RedisWrapper.make_key`, `set_value`, `_get_value_with_size`, `get_keys`, `delete_value` | 60–194 | Prefix `{db_name}\|`, pickle, cache lokal per request |
| `utils/redis_wrapper.py`: `_ClientTrackingMixin` | 442–473 | `CLIENT TRACKING ON redirect <id> NOLOOP` pada setiap koneksi |
| `utils/redis_wrapper.py`: `ClientCache` | 483–754 | L1 + L2 + invalidator thread |
| `__init__.py`: `setup_redis_cache_connection` | 340–352 | `cache = setup_cache()`, `client_cache = ClientCache()` |
| `__init__.py`: `only_for`, `is_table` | 561–584, 701–708 | |
| `sessions.py`: `get` | 193–195 | `metadata_version` di boot |
| `model/workflow.py`: `get_workflow_name` | 35–41 | Hash Redis `workflow` |
| `database/database.py`: `table_exists`, `estimate_count`, `get_table_columns` | 1300–1302, 1370–1382, 1432–1437 | |
| `database/mariadb/database.py`: `CONVERSION_MAP`, `get_tables` | 173–176, 493–511 | `NEWDECIMAL → float`; `db_tables` di `client_cache` |
| `utils/data.py`: `cast`, `get_timedelta` | 1062–1108, 188–218 | Property Setter |
| `utils/response.py`: `json_handler` | 222–261 | `Decimal → float`, `timedelta → format_timedelta` |
| `model/document.py`: `DOCTYPE_TABLE_FIELDS`, `set`, `extend`, `_init_child`, `RESERVED_KEYWORDS` | 81–94, 2441–2560, 3713–3734 | |
| `permissions.py`: `handle_does_not_exist_error` | 941–957 | 404 → 403 untuk user tanpa read |
| `desk/doctype/kanban_board/kanban_board.py`: `get_permission_query_conditions`, `has_permission` | 255–272 | Hook `hooks.py` 151, 181 |
| `public/js/frappe/desk.js`: `check_metadata_cache_status`; `assets.js` | 377–382; 60–92 | `metadata_version` vs localStorage |

## 2. Perilaku presisi

### 2.1 Fieldtype (FR-META-2)

46 fieldtype: 34 `data_fieldtypes` + 12 `no_value_fields`. Kolom MariaDB dari `frappe.db.type_map` [O, console];
tipe Python dari `CONVERSION_MAP` (`NEWDECIMAL → float`, `DATETIME → get_datetime`) dan JSON dari `json_handler`.
"DocField oracle" = jumlah baris `tabDocField` bertipe itu [O DB].

| Fieldtype | Kelompok | Kolom | JSON respons dokumen/list | DocField oracle |
| --- | --- | --- | --- | --- |
| Check | data, numeric | `tinyint(4)` | int | 713 |
| Int | data, numeric | `int(11)` | int | 165 |
| Long Int | data, numeric (tidak bisa dipilih di DocField) | `bigint(20)` | int | 0 |
| Currency, Float, Percent | data, numeric, float_like | `decimal(21,9)` | float | 8, 24, 3 |
| Rating | data | `decimal(3,2)` | float | 0 |
| Duration | data | `decimal(21,9)` | float | 4 |
| Date | data, datetime | `date` | `"YYYY-MM-DD"` | 15 |
| Datetime | data, datetime | `datetime(6)` | `str(datetime)` | 48 |
| Time | data, datetime | `time(6)` | `format_timedelta` | 1 |
| Data, Link, Dynamic Link, Select, Read Only, Color, Icon, Phone, Autocomplete | data | `varchar(140)` | string | 622, 364, 40, 292, 9, 13, 12, 0, 19 |
| Small Text, Text, Password, Attach, Attach Image | data (Attach*: attachment) | `text` | string | 95, 33, 23, 8, 18 |
| Long Text, Code, Text Editor, Markdown Editor, HTML Editor, Signature, Barcode, Geolocation | data | `longtext` | string | 25, 170, 22, 5, 11, 0, 0, 0 |
| JSON | data | `json` (alias `longtext` + CHECK) | string | 27 |
| Section Break, Column Break, Tab Break | no_value, display | tidak ada | tidak ada | 443, 287, 74 |
| HTML, Button, Image, Heading, Fold, Attachment Gallery, Vue Component | no_value, display | tidak ada | tidak ada | 66, 24, 1, 0, 0, 0, 0 |
| Table, Table MultiSelect | no_value, table | tidak ada (child) | list dokumen child | 129, 21 |

Fieldtype hanya memengaruhi meta lewat keanggotaan daftar: `_valid_columns`/`_valid_fields` (`data_fieldtypes`),
`get_fieldnames_with_value` (`NO_VALUE_FIELDS`), `_table_fields` (`table_fields`), `get_link_fields` (`Link`),
`get_dynamic_link_fields`, `get_select_fields`, `get_image_fields` (`Attach Image`), `get_code_fields` (`Code`),
`get_global_search_fields` (bukan no-value), `_get_fetch_from_link_fieldname` (bukan no-value). Fieldtype yang tidak
dikenal (mis. dari app lain) diperlakukan sebagai bukan data dan bukan no-value: tidak punya kolom valid, tetapi
ikut `get_fieldnames_with_value` [S]. Karat tidak boleh menolak fieldtype tak dikenal saat memuat meta.

Fieldtype di `cast(property_type, value)` (Property Setter) [K, 54 kasus]: `Currency/Float/Percent` → `flt`
(`""`/teks rusak → `0.0`); `Int/Check` → `cint(sbool(v))` (`"true"` → 1, `"abc"` → 0, `None` → 0, `"5.7"` → 5);
`Data/Text/Small Text/Long Text/Text Editor/Select/Link/Dynamic Link` → `cstr` (`None` → `""`); `Date` kosong →
`date(1,1,1)`, isi → `getdate`; `Datetime` kosong → `datetime(1,1,1)`; `Time` → `get_timedelta(v or "0:0:0")` (`""`
dan `None` → `timedelta(0)`); **tipe lain apa pun** (`Code`, `JSON`, `Rating`, `Duration`, `Long Int`, `Password`,
`Read Only`, `Table`, `""`, `None`, ...) → nilai string apa adanya.

### 2.2 Meta efektif dengan kustomisasi (FR-META-1) [K][KR]

Algoritma ada di m1/meta.md §2.1–2.2. Golden [K] berikut menetapkan detail yang belum diamati di M1 (DocType KT Simple,
field standar `title qty rate amount status posting_date user column_break_1 notes secret_note`):

**A. Custom Field + Property Setter tanpa `field_order`.** Baris Custom Field (`idx`, `insert_after`):
`cf_a`(10, qty), `cf_a2`(11, qty), `cf_chain`(12, cf_a), `cf_sb` Section Break(13, status), `cf_cb` Column
Break(14, title), `cf_cb2` Column Break(15, column_break_1), `cf_tab` Tab Break(16, title), `cf_top`(17, NULL),
`cf_bad`(18, nonexistent), `cf_int` Int(19, notes). Hasil urutan dan `idx`:

```text
cf_top 1, title 2, qty 3, cf_a2 4, cf_a 5, cf_chain 6, rate 7, amount 8, status 9, posting_date 10, user 11,
column_break_1 12, notes 13, cf_int 14, cf_cb 15, secret_note 16, cf_tab 17, cf_cb2 18, cf_sb 19, cf_bad 20
```

- Query `ORDER BY idx DESC` membuat `cf_a2` (idx 11) diproses sebelum `cf_a`, jadi tampil lebih dulu setelah `qty`.
- Section/Column Break **membandingkan fieldtype field berikutnya dengan fieldtype target asli**, bukan dengan tipe
  field custom itu: `cf_cb` (target `title`, Data) berhenti tepat sebelum field Data berikutnya (`secret_note`), jadi
  jatuh setelah `notes`; `cf_cb2` (target Column Break) dan `cf_sb` (target Select) tidak menemukan pemberhenti dan
  jatuh setelah field terakhir.
- `cf_chain` (setelah field custom) tersisip pada putaran ulang; `cf_bad` (target tak dikenal) di akhir; `cf_top`
  (tanpa `insert_after`) di depan.
- Property Setter (urut `creation DESC`, yang lama diterapkan terakhir): DocField `label` Data, `reqd` Check → int 1,
  `precision` Select → `"2"` (string), `options` Text, `hidden` Check, `columns` Int → 3, `width` Data; target field
  tak dikenal diabaikan; target field custom berlaku (custom field dimuat sebelum setter); properti DocField baru
  (`my_df_prop`) ditambahkan di **akhir** baris; properti pada kolom DocField yang dipadding `None` di baris custom
  (`in_filter` → 1) tetap di posisi paddingnya, yaitu setelah `parenttype`.
- Level DocType: kolom yang ada diganti di tempat (`search_fields`, `sort_order`, `quick_entry` → 1,
  `max_attachments` → 5); atribut baru (`my_prop`) muncul setelah list child dan sebelum `is_large_table`; atribut
  bertipe Date (`foo_date` → `date(1,1,1)`) **tidak** diserialisasi; `description` Text dengan `value` NULL menjadi
  `""` dan **muncul** di JSON; dua setter `title_field` → yang `creation`-nya lebih lama menang (`"qty"`).

**B. `field_order` lengkap** (permutasi 10 field): urutan persis, `idx` 1..10, key `field_order` (string JSON) muncul
setelah list child.

**C. `field_order` parsial** `["rate","qty","zzz","cf_a"]` dengan `cf_a` (qty): `zzz` dibuang, `title` di-prepend
karena `qty` (field standar) ada di daftar; field standar lain disisipkan setelah field sebelumnya. Hasil:
`title, rate, amount, status, posting_date, user, column_break_1, notes, secret_note, qty, cf_a`.

**D. `field_order` hanya field custom** `["cf_a"]` dengan `cf_b` (tanpa `insert_after`): tidak ada field standar di
daftar → `field_order` diganti 10 field standar; hasil `cf_b, title, qty, cf_a, rate, ...`.

**E. Custom DocPerm, link/action custom, `links_order`.**

- Dua Custom DocPerm (`ORDER BY creation ASC`) mengganti seluruh `permissions`; tiap baris: `doctype: "Custom
  DocPerm"`, kolom dalam urutan tabel `tabCustom DocPerm` (`name … idx, parent, role, if_owner, permlevel, select,
  read, write, create, delete, submit, cancel, amend, mask, report, export, import, share, print, email,
  impersonate`), **tanpa** `parentfield`/`parenttype`, `idx: 0`.
- Link custom (di DB `parenttype = "Customize Form"`) di-append dengan `parent`/`parenttype: "DocType"`/`parentfield`
  ditimpa, `idx` dari DB **tidak** dinomori ulang; urutan query `creation DESC`, lalu `links_order`
  `["lnk-3","zzz","lnk-1"]` → `lnk-3, lnk-1`, sisanya dalam urutan semula (`lnk-4, lnk-2`).
- **Property Setter `doctype_or_field = "DocType Link"` untuk baris link custom tidak berpengaruh**: setter dijalankan
  sebelum `add_custom_links_and_actions`, dan baris custom tidak termuat di `load_children_from_db` karena
  `parenttype`-nya bukan `DocType`. Setter hanya mengenai link standar.
- `__dashboard` (FormMeta) dari link itu [K]:

```json
{"transactions":[{"label":"Other","items":["KT Parent"]},{"label":"Grp","items":["KT Parent","ToDo"],
"fieldnames":{"KT Parent":"simple","ToDo":"reference_name"}}],"non_standard_fieldnames":{"KT Parent":"simple",
"ToDo":"reference_name"},"internal_links":{"KT Parent":["items","item"]},"fieldname":"item"}
```

  dengan `added`: `lnk-3 false, lnk-1 false, lnk-4 false (hidden), lnk-2 true`.

Kelima golden ini saya muat ke DB Karat pribadi dan `getdoctype` Karat identik byte demi byte dengan oracle [KR].

### 2.3 API helper meta untuk konsumen M2

Nilai acuan untuk 22 DocType (User, Role, Has Role, DocType, DocField, Custom Field, Property Setter, File, Version,
KT Simple/Parent/Child/Single/Submittable/Series, System Settings, RQ Job (virtual), Recorder Query (virtual child),
Module Def, Error Log, ToDo, Note) diambil dari console [K]; cuplikan:

| Helper | Aturan | Contoh oracle |
| --- | --- | --- |
| `get_valid_columns()` | Special doctype (dan tabelnya ada): **kolom tabel urutan ordinal tanpa `_comments`**; lainnya `Meta.default_fields` + fieldname `data_fieldtypes` non-virtual (+ `parent*` untuk child) | DocType: 89 kolom (`name, creation, modified, modified_by, owner, docstatus, idx, search_fields, issingle, …`), termasuk `app, colour, menu_index, parent_node, smallicon, print_outline, tag_fields, subject, _last_update, _user_tags, _assign, _liked_by` yang tidak ada di `get_valid_fields()` (77); DocField 76 vs 74 (`show_preview_popup`, `trigger`); Module Def 15 vs 12 |
| `get_valid_fields()` | Seperti `_valid_columns` non-special tetapi field virtual ikut; kolom tabel hanya saat install/migrate | KT Child: 14 termasuk `parent, parentfield, parenttype` |
| `get_table_fields(include_computed)` | Field Table/Table MultiSelect; default tanpa `is_virtual`; DocType → lima `DOCTYPE_TABLE_FIELDS` | User: 6, dengan computed 7 (`active_sessions` → User Session Display) |
| `get_link_fields()` | `fieldtype == "Link"` dan `options != "[Select]"` (None lolos) | ToDo: `allocated_to, reference_type, role, assigned_by, assignment_rule` |
| `get_dynamic_link_fields()` | `Dynamic Link` | ToDo: `reference_name` |
| `get_select_fields()` | `Select` dan `options not in ("[Select]", "Loading...")` | KT Simple: `status` |
| `get_search_fields()` | `(search_fields or "name").split(",")`, `strip()`, tambah `name` bila belum ada; duplikat tidak dibuang | KT Simple `title,status` → `[title, status, name]`; Custom Field `[dt, label, fieldtype, options, name]` |
| `get_select_fieldnames()` | search fields + title field bila `show_title_field_in_link` dan permlevel 0 | perm.md 2.9 |
| `get_title_field()` | `title_field` truthy, lalu `"title"` bila field ada, lalu `"name"` | KT Child `name`, Version `docname`, File `file_name` |
| `get_list_fields()` | `["name"]` + `in_list_view` bertipe data, + `title_field` di akhir bila belum ada | ToDo: `name, status, priority, date, reference_type, description` (tidak dipakai Python v16, tetapi murah) |
| `get_global_search_fields()` | `in_global_search` dan bukan no-value; + `{fieldname: name, fieldtype: Data, label: Name}` bila `show_name_in_global_search` | User: `full_name, username, name` |
| `get_high_permlevel_fields()` | `(df.permlevel or 0) > 0`, termasuk break dan Table | Note: 6 field termasuk `seen_by_section`, `seen_by` |
| `get_fieldnames_with_value(with_field_meta, with_virtual_fields)` | bukan `NO_VALUE_FIELDS`; virtual dibuang kecuali diminta | KT Simple: 9 |
| `get_set_only_once_fields()` | `set_only_once=1` lalu `creation`, `owner` (bila belum ada) | DocType: `issingle, creation, owner` |
| `get_fields_to_fetch(link)` | `fetch_from` `"<link>.<x>"`, bukan no-value | ToDo: `assigned_by_full_name` |
| `get_label(f)` | `df.get("label")` (bisa `None`/`""` bila label kosong), lalu `DEFAULT_FIELD_LABELS`, lalu `"No Label"` | `name` → `ID`, `_user_tags` → `Tags`, `zzz` → `No Label` |
| `get_default_df(f)` | `creation/modified` Datetime; `idx/docstatus` Int; `owner/modified_by` Link User; `name, parent, parentfield, parenttype, doctype` Data; selain itu `None` | `_user_tags` → None |
| `is_nested_set()` | punya field `lft` dan `rgt` | semua DocType oracle `False` (tidak ada `lft`) |
| `get_naming_series_options()` | `options` field `naming_series` dipecah `\n` | KT Series: `["KT-SER-.YYYY.-", "KT-.####"]` |
| `get_permissions(parenttype)` | child + parenttype → `get_meta(parenttype).permissions`; selain itu `permissions` sendiri | |
| `get_permlevel_access(ptype, parenttype, user)` | permlevel unik dari `get_permissions(parenttype)` dengan `role in get_roles(user)` dan `perm.get(ptype)` truthy, urutan kemunculan | KT Simple `user_limited`: read `[0, 1]`, mask `[]`; KT Child tanpa parenttype `[]`, dengan `KT Parent` `[0]` |
| `get_masked_fields(parenttype)` | Administrator `[]`; selain itu field `mask` dengan `permlevel not in get_permlevel_access("mask", parenttype)` milik **session user** | 2.4 |
| `get_parent_dt(dt)` | 2.3 m1; DocField Table `creation DESC` | Has Role → `Sidebar`, DocField → `DocType`, Recorder Query → `Recorder` |

### 2.4 `getdoctype` per user (FR-META-4) [O][K]

Untuk KT Simple, KT Parent, KT Child, User, DocType, Error Log, Kanban Board: respons `user_limited` dan `user_perm`
identik dengan Administrator kecuali `user_settings` (`"{}"` untuk user yang belum menyimpan setelan) [O]. User
Permission `user_perm` tidak memengaruhi meta. Yang bergantung user:

1. **`masked_fields`** (`FormMeta.as_dict` → `get_masked_fields(parenttype)`): daftar fieldname dalam urutan `fields`.
   Child dalam bundle memakai `parenttype = doctype induk` (izin parent). Golden [K] dengan `mask=1` pada `title`
   (pl 0), `notes` (pl 0), `secret_note` (pl 1) KT Simple: `user_limited` → `["title", "notes", "secret_note"]`
   (KT User punya baris read pl 0/1 tetapi tidak ada baris `mask`), Administrator → `[]`. Upstream meng-cache daftar
   DocField salinan (`mask_readonly = 1`) di `frappe.cache` key `masked_fields::{dt}::{parenttype or ''}::{user}`
   tanpa TTL [S][O: 51 key di Redis oracle].
2. **`__kanban_column_fields`**: `frappe.get_list("Kanban Board", fields=["field_name"], filters={"reference_doctype":
   dt})` sebagai **user yang membangun form meta** (cache `doctype_form_meta::` site-wide), `list(set(...))`.
   `user_limited` (Desk User punya read Kanban Board) → query dengan hook `permission_query_conditions` [K]; Guest →
   `PermissionError` ditelan → key tidak di-set → `null` [K]. Isi `[]` di fixture (0 Kanban Board) [O].
3. **`user_settings`**: `get_user_settings(parent_dt or doctype)` untuk session user.
4. DocType tidak ada: Administrator 404 `DoesNotExistError` (`DocType X not found`); `user_limited` 403
   `PermissionError` dengan `_server_messages` `User <strong>…</strong> does not have doctype access via role
   permission for document <strong>DocType</strong>` (`title: "Message"`, tanpa `indicator`), `_error_message: "No
   permission for DocType"`, tanpa `exception`/`exc` [O]. Mekanisme di perm.md 2.11.

Karat sekarang [KR]: `user_perm`/`user_limited` mendapat 200 identik bila form meta sudah ter-cache oleh
Administrator, tetapi 501 (`Karat M1: permission Kanban Board (__kanban_column_fields) untuk user selain
Administrator`) bila mereka yang pertama membangunnya (S-META-04); `masked_fields` D-4 hanya bila ada field `mask`
(S-META-03); child bundle belum meneruskan `parenttype`.

Aset dengan data [K] (tidak ada di fixture, golden dari console):

- `__custom_js` dengan Client Script `cs-1` (Form), `cs-2` (Form, script kosong → dilewati), `cs-3` (List), `cs-4`
  (Form), query `ORDER BY creation ASC`:
  `"\n// cs-1\nfrappe.ui.form.on('KT Simple', {})\n\n\n// cs-4\nx()\n\n\n\n//# sourceURL=kt_simple__custom_js"`;
  `__custom_list_js`: `"\n// cs-3\nconsole.log('list')\n\n\n\n//# sourceURL=kt_simple__custom_list_js"`.
- `__print_formats`: dict mentah `select *` (urutan kolom tabel, `null` tetap ada, kolom desimal `margin_*` float),
  lalu `"doctype": ":Print Format"` dan `"__roles": [...]` di akhir; Print Format tanpa Has Role → `[]`.
- `__kanban_column_fields` dari dua baris `status` → `["status"]` (set).

### 2.5 REST v2 `GET /api/v2/doctype/<doctype>/meta` (FR-API-2 baca) [O]

1. Routing werkzeug: hanya `GET` (+`HEAD` otomatis). `POST`/`QUERY` → 405 `text/html; charset=utf-8` halaman
   werkzeug, header `Allow: GET, HEAD`, cookie sesi tetap dikirim. Slash akhir → 301 dari lapisan nginx.
2. `frappe.only_for("All")`: Administrator lolos tanpa cek; user lain harus punya role `All` (semua user login);
   Guest → 403 body `{"errors":[{"type":"PermissionError"}]}` (tanpa `message`, `PermissionError` mentah tanpa
   msgprint) plus `WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"`
   dan lima cookie Guest.
3. `frappe.get_meta(doctype)` (cache). Tidak ada → Administrator 404 `{"errors":[{"type":"DoesNotExistError",
   "message":"DocType KT Nope not found","as_table":false,"title":"Message","indicator":"red"}]}`; `user_limited` 403
   `{"errors":[{"type":"PermissionError","message":"User <strong>user_limited@example.com</strong> does not have
   doctype access via role permission for document <strong>DocType</strong>","as_table":false,"title":"Message"}]}`.
   Nama dicari dengan kolasi DB (`kt simple` → meta `KT Simple`, body identik); spasi depan → 404 `DocType  KT
   Simple not found` (dua spasi).
4. Return Meta → `frappe.response["data"]` → `json_handler` → `Meta.__json__` = `as_dict(no_nulls=True)` =
   `_serialize`. Body = `{"data": {...}}`; isi sama persis dengan `docs[0]` `getdoctype` tanpa 15 `ASSET_KEYS`,
   `__assets_loaded`, dan `masked_fields`, **kecuali `links`**: di v2 tanpa `added` [O: User, DocType]. Special
   doctype tanpa `is_large_table` (urutan akhir `fields, permissions, links, actions, states` untuk DocType). Tanpa
   `user_settings`. Sama untuk Administrator, `user_limited`, `user_perm`.

Kenapa tanpa `added` [O][K]: `get_meta(cached=False)` di dalam `FormMeta` me-*pickle* Meta ke Redis sebelum
`load_dashboard` memutasi baris `links`; L1 proses pembangun memegang objek yang sama (jadi punya `added`) selama
paling lama 600 detik, lalu dibaca ulang dari Redis tanpa `added`. Di console baru: `'added' in
get_meta('User').links[0].__dict__` → `False`, di form meta → `True`. 12 request v2 berturut-turut ke oracle (2 worker
gunicorn × 4 thread) semuanya tanpa `added`. Jadi perilaku tunak = tanpa `added`; varian dengan `added` hanya
sementara dan tidak deterministik.

### 2.6 Cache meta dan invalidasi (FR-META-3)

**Dua lapis cache upstream** [S]:

- `frappe.cache` (`RedisWrapper`): key `{db_name}|{key}` (bytes), nilai pickle, cache lokal **per request**
  (`frappe.local.cache`), koneksi gagal = miss diam-diam.
- `frappe.client_cache` (`ClientCache`): L1 per proses (`dict`, TTL lokal 600 detik, maksimum 1024 key, opsi
  `client_cache_max_bytes`, eviksi FIFO) di atas L2 `frappe.cache` (shared). Saat miss: L1 diisi *placeholder* dulu,
  baca L2, simpan ke L1 hanya bila placeholder masih ada (balapan dengan invalidasi). `set_value` menulis L2, L1,
  lalu **membaca ulang key itu dari Redis** supaya ter-track. Miss L2 tidak di-cache di L1.
- Invalidasi: setiap koneksi data ClientCache menjalankan `CLIENT TRACKING ON redirect <client_id invalidator> NOLOOP`
  (protokol RESP2). Koneksi invalidator (`frappe.cache.pubsub()`, thread daemon) subscribe `__redis__:invalidate`
  (key yang pernah dibaca proses ini lalu diubah klien lain → pop dari L1; pesan `None` = FLUSHALL/FLUSHDB → kosongkan
  L1) dan `clear_persistent_cache` (JSON `{"doctype", "site"}` → bersihkan cache controller dan `@site_cache`).
  Redis < 6 → error; koneksi putus > 10 kali atau error lain → `healthy = False` → ClientCache berperilaku seperti
  `frappe.cache` biasa.
- Oracle [O]: Redis 7.2.16; `CLIENT LIST` menunjukkan koneksi `flags=t redir=<id> resp=2`; `PUBSUB CHANNELS` =
  `clear_persistent_cache`, `__redis__:invalidate`.

**Key terkait meta** (prefix `{db_name}|`, semua tanpa TTL kecuali disebut) [O: keberadaan dan tipe]:

| Key | Lapis | Isi | Dihapus oleh |
| --- | --- | --- | --- |
| `doctype_meta::{meta.name}` | client_cache | Meta (339 key) | `clear_meta_cache`, `*{dt}*` |
| `doctype_form_meta::{doctype diminta}` | client_cache | FormMeta (341 key) | `*{dt}*` (peka huruf) |
| `is_table` | client_cache | list nama child (`order_by=None`) | `clear_doctype_cache` (selalu) |
| `db_tables` | client_cache | daftar tabel | `clear_global_cache` |
| `table_columns::tab{dt}` | client_cache | kolom | `*{dt}*`, `trim_table` |
| `estimate_count::tab{dt}` | cache, TTL 3600 | int | `*{dt}*` |
| `masked_fields::{dt}::{parenttype}::{user}` | cache | list DocField | `*{dt}*` (bukan `clear_cache(user)`) |
| `workflow` (hash, field `{dt}`) | cache | nama Workflow atau `""` | `hdel_names(doctype_cache_keys, dt)` |
| `_user_settings` (hash, field `{dt}::{user}`) | cache | string JSON | `rename_doc`/sync (M5) |
| `metadata_version` | client_cache | 56 hex | `reset_metadata_version` |

**`frappe.clear_cache(doctype=dt)`** [S] (`cache_manager.py`):

1. `clear_doctype_cache(dt)`: `clear_controller_cache(dt)`; `client_cache.erase_persistent_caches(doctype=dt)`
   (PUBLISH `clear_persistent_cache`); `frappe.local.valid_columns.pop(dt)`; `_clear_doctype_cache_from_redis(dt)`
   **sekarang dan lagi setelah commit maupun rollback** (`db.after_commit`, `db.after_rollback`).
2. `_clear_doctype_cache_from_redis(dt)`: untuk `dt`, lalu setiap `parent` DocField bertipe Table/Table MultiSelect
   dengan `options = dt` (`frappe.get_all`, urutan default), lalu (bukan saat install) setiap `dt` Custom Field
   Table dengan `options = dt`, jalankan `clear_single`: `clear_document_cache(dt)`,
   `client_cache.delete_keys(f"*{dt}*")` (Redis `KEYS {db}|*{dt}**` → semua key situs yang **memuat** nama itu,
   termasuk key `frappe.cache`; DEL juga mengirim invalidasi tracking ke proses lain), `hdel_names(["last_modified",
   "linked_doctypes", "workflow"], dt)`, `clear_meta_cache(dt)`. Lalu `delete_notification_count_for(dt)`,
   `clear_notification_cache()`, dan hapus `is_table`, `doctype_modules`.
3. `reset_metadata_version()` (hash acak baru).
4. Bila `dt == "DocType"`: kosongkan `_SITE_CACHE` dan L1 `client_cache` proses ini.

`frappe.clear_cache()` tanpa argumen: hapus **semua** key situs kecuali pola hook `persistent_cache_keys`
(`changelog-*`, `insert_queue_for_*`, `recorder-*`, `global_search_queue`, `monitor-transactions`,
`rate-limit-counter-*`, `rl:*`, `concurrency:*`), `assets_json` shared, `reset_metadata_version`, hook `clear_cache`,
L1 dikosongkan. `clear_cache(user=u)` hanya cache user (tidak menyentuh meta atau `masked_fields`).

Pemanggil `clear_cache(doctype=…)` semuanya jalur tulis (M3+): `DocType.on_update` (`doctype.py:600`),
Custom Field (`custom_field.py:225, 251, 388, 495`), Property Setter (`property_setter.py:48, 51, 180`), Client
Script (`client_script.py:24, 27`), Customize Form (`customize_form.py:268, 675, 732`), Custom DocPerm
(`custom_docperm.py:38`), Print Format (`print_format.py:357–511`), Kanban Board (`kanban_board.py:82`), Workflow
(`workflow.py:45, 48`), `delete_doc`, Permission Manager, Document Naming Settings, `bench clear-cache`. Jalur baca
M2 tidak pernah memanggilnya.

**`metadata_version`**: `sessions.get` mengambilnya dari `client_cache`, membuat baru bila kosong. Desk
(`desk.js:377`) membandingkan dengan `localStorage.metadata_version`; beda → hapus `_page:*`, `_doctype:*`,
`page_info`, `last_visited` dari localStorage. Tidak ada efek server.

### 2.7 Single, virtual, tree, child

- Single (KT Single, System Settings): meta biasa, `is_large_table: false` (tabel `tabKT Single` tidak ada →
  `table_exists` false). Helper tidak bercabang untuk Single [K].
- Virtual (14 DocType, termasuk child virtual seperti Recorder Query dan User Session Display) [O]: meta dari
  `tabDocType` seperti biasa; `is_large_table: false`; field virtual ikut `get_valid_fields` tetapi tidak
  `get_valid_columns`; Table virtual (`User.active_sessions`) tidak ikut `get_table_fields()` default tetapi **ikut**
  bundle `getdoctype` (bundle User berisi 8 doc termasuk User Session Display) [O].
- Tree: tidak ada DocType `is_tree=1` maupun field `lft/rgt` di oracle [O]; `is_nested_set()` selalu `False`.
- Child: `getdoctype(child, with_parent=1)` memuat bundle parent (`parent_dt` = DocField Table dengan `creation`
  terbaru: Has Role → Sidebar, DocField → DocType) [O]; semua aset FormMeta child `null` (m1 §2.5).

## 3. Contoh request/response nyata dari oracle

Header nginx (`Server`, `Date`, `Connection`, `X-Frame-Options`, `Strict-Transport-Security`,
`X-Content-Type-Options`, `X-XSS-Protection`, `Referrer-Policy`, `Vary`) tidak ditulis. `<SID>` disamarkan.

### 3.1 `getdoctype` KT Simple sebagai `user_limited` [O]

```http
GET /api/method/frappe.desk.form.load.getdoctype?doctype=KT%20Simple&with_parent=1 HTTP/1.1
Host: oracle.localhost
Accept: application/json
Cookie: sid=<SID user_limited>
```

```text
200, Content-Length 14713. Body = body Administrator m1 §3.1 kecuali key terakhir:
...,"__kanban_column_fields":[],"__templates":null,"masked_fields":[]}],"user_settings":"{}"}
```

Bundle DocType inti (Administrator, `with_parent=1`) [O]:

| DocType | Ukuran | `docs` | `parent_dt` | Catatan |
| --- | --- | --- | --- | --- |
| User | 194774 | User + 7 child (termasuk virtual User Session Display) | | `__js`, `__list_js`, links + `added` |
| Role | 50797 | 1 | | |
| Has Role | 69633 | Sidebar, Has Role, Sidebar Allowed Item Type, Sidebar Item | Sidebar | |
| DocType | 280745 | DocType, DocPerm, DocField, DocType Action, DocType Link, DocType State | | special: tanpa `is_large_table`, `__form_grid_templates` |
| DocField | 280767 | sama dengan DocType | DocType | |
| Custom Field / File / Version | 81850 / 34279 / 14312 | 1 | | Version punya `__templates` |
| KT Parent / KT Child | 13168 / 13192 | KT Parent, KT Child | — / KT Parent | |
| RQ Job (virtual) | 24507 | 1 | | |
| Recorder Query (virtual child) | 71593 | 4 | Recorder | |
| System Settings (Single) | 165264 | System Settings, MCP Access Role | | |

### 3.2 `getdoctype` DocType tidak ada sebagai `user_limited` [O]

```http
GET /api/method/frappe.desk.form.load.getdoctype?doctype=KT%20Nope HTTP/1.1
Cookie: sid=<SID user_limited>
```

```text
403
{"exc_type":"PermissionError","_server_messages":"[\"{\\\"message\\\":\\\"User <strong>user_limited@example.com</strong> does not have doctype access via role permission for document <strong>DocType</strong>\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\"}\"]","_error_message":"No permission for DocType"}
```

Administrator: 404 `{"exc_type":"DoesNotExistError","_server_messages":"[\"{\\\"message\\\":\\\"DocType KT Nope not
found\\\",…,\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<id>\\\"}\"]"}` (m1 §3.5).

### 3.3 REST v2 meta [O]

```http
GET /api/v2/doctype/KT%20Simple/meta HTTP/1.1
Host: oracle.localhost
Accept: application/json
Cookie: sid=<SID Administrator>
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 14201
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 14:17:53 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
```

```text
{"data":{"doctype":"DocType","name":"KT Simple","creation":"2026-12-07 00:00:00",…,"row_format":"Dynamic",
"fields":[…10 DocField…],"permissions":[…,{"doctype":"DocPerm","name":"rd2suas174",…,"impersonate":0}],
"is_large_table":false,"actions":[],"links":[],"states":[]}}
```

Ukuran sama untuk `user_limited` dan `user_perm` (14201). Baris `links` pertama User, v2 vs `getdoctype`:

```text
v2:         {"doctype":"DocType Link","name":"qnumso17h4",…,"link_fieldname":"user","hidden":0,"is_child_table":0,"custom":0}
getdoctype: {"doctype":"DocType Link","name":"qnumso17h4",…,"link_fieldname":"user","hidden":0,"is_child_table":0,"custom":0,"added":false}
```

Guest:

```http
HTTP/1.1 403 FORBIDDEN
Content-Type: application/json
Content-Length: 39
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"
Set-Cookie: sid=Guest; Expires=Mon, 14 Dec 2026 14:18:30 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=no; Path=/; SameSite=Lax
Set-Cookie: full_name=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=Guest; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax

{"errors":[{"type":"PermissionError"}]}
```

POST (dengan `Accept: application/json`):

```http
HTTP/1.1 405 METHOD NOT ALLOWED
Content-Type: text/html; charset=utf-8
Content-Length: 153
Allow: GET, HEAD
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; …

<!doctype html>
<html lang=en>
<title>405 Method Not Allowed</title>
<h1>Method Not Allowed</h1>
<p>The method is not allowed for the requested URL.</p>
```

Karat sekarang [KR]: `/api/v2/*` → 501 `{"errors":[{"type":"NotImplementedError",…"Karat M1: API v2"…}]}`
(S-HTTP-09).

## 4. Query yang dihasilkan upstream

`FormMeta("KT Simple", cached=False)` sebagai `user_limited`, cache meta/masked/estimate dibuat miss [K] (query 1–17
sama dengan Administrator, m1 §4):

| # | SQL |
| --- | --- |
| 1 | `` SELECT * FROM `tabDocType` WHERE `name`='KT Simple' ORDER BY `creation` DESC LIMIT 1 `` |
| 2–6 | `` SELECT * FROM `tab<X>` WHERE `parent`='KT Simple' AND `parenttype`='DocType' AND `parentfield`='<f>' ORDER BY `idx` ASC `` untuk X = DocField, DocPerm, DocType Action, DocType Link, DocType State |
| 7 | `` SELECT * FROM `tabCustom Field` WHERE `dt`='KT Simple' ORDER BY `idx` DESC `` |
| 8 | `` SELECT * FROM `tabProperty Setter` WHERE `doc_type`='KT Simple' ORDER BY `creation` DESC `` |
| 9 | `` SELECT * FROM `tabCustom DocPerm` WHERE `parent`='KT Simple' ORDER BY `creation` ASC `` |
| 10–12 | `` SELECT * FROM `tab<X>` WHERE `parent`='KT Simple' AND `custom`=1 ORDER BY `creation` DESC `` untuk X = DocType Link, DocType Action, DocType State |
| 13 | `select table_rows from information_schema.tables where table_name = 'tabKT Simple' and table_schema = '<db>'` |
| 14 | `` SELECT `name`,`script`,`view` FROM `tabClient Script` WHERE `dt`='KT Simple' AND `enabled`=1 ORDER BY `creation` ASC `` |
| 15 | `` select * FROM `tabPrint Format` WHERE doc_type='KT Simple' AND docstatus<2 and disabled=0 `` |
| 16 | `` SELECT `parent`,`role` FROM `tabHas Role` WHERE `parenttype`='Print Format' AND (IFNULL(`parent`,'') IN ('') OR IFNULL(`parent`,'') IS NULL) ORDER BY `creation` DESC `` |
| 17 | `` SELECT `perm_type`,`doc_type` FROM `tabPermission Type` ORDER BY `perm_type` ASC `` |
| 18 | `` SELECT `share_name` FROM `tabDocShare` WHERE `read`=1 AND `share_doctype`='Kanban Board' AND (`user`='user_limited@example.com' OR `everyone`=1) `` (hanya user non-Administrator) |
| 19 | `` SELECT `field_name` FROM `tabKanban Board` WHERE `reference_doctype`='KT Simple' AND ((`tabKanban Board`.private=0 or `tabKanban Board`.owner='user_limited@example.com')) ORDER BY `creation` DESC `` |

Administrator di query 19: `` SELECT `field_name` FROM `tabKanban Board` WHERE `reference_doctype`='KT Simple' ORDER BY
`creation` DESC `` (tanpa DocShare). Guest: tidak ada query Kanban (`PermissionError: Insufficient Permission for
<strong>Kanban Board</strong>` sebelum query) [K]. `get_roles` (Has Role) dan `get_workflow_name` dilayani cache.

`get_parent_dt("KT Child")` [K]: `` SELECT `parent` FROM `tabDocField` WHERE `fieldtype` IN ('Table','Table
MultiSelect') AND `options`='KT Child' ORDER BY `creation` DESC LIMIT 1 ``.

Saat miss [S]: `SELECT name FROM tabDocType WHERE istable=1` (`is_table`, tanpa ORDER BY), `SELECT table_name FROM
information_schema.tables WHERE table_schema=<db>` (`db_tables`), `get_workflow_name` → `SELECT name FROM tabWorkflow
WHERE document_type=? AND is_active=1 ORDER BY creation DESC LIMIT 1`. `clear_doctype_cache(dt)` membaca `` SELECT
`parent` FROM `tabDocField` WHERE `fieldtype` IN (…) AND `options`=? `` dan `` SELECT `dt` FROM `tabCustom Field` WHERE
`fieldtype` IN (…) AND `options`=? `` (urutan default), keduanya `ignore_ddl`. REST v2 meta tidak menambah query bila
meta ter-cache.

## 5. Kebutuhan M2

### 5.1 Wajib nyata

1. **Konstanta `frappe.model` lengkap di satu tempat** (FR-META-2): semua daftar 1.1 termasuk `display_fieldtypes`,
   `numeric_fieldtypes`, `float_like_fields`, `datetime_fields`, `attachment_fieldtypes`, `data_field_options`,
   `optional_fields`, `core_doctypes_list`, `log_types`, `std_fields`, `DEFAULT_FIELD_LABELS`. Sekarang tersebar:
   `karat-core/src/meta.rs` (5 daftar), `karat-db/src/query/mod.rs` (`OPTIONAL_FIELDS`, `MODEL_CORE_DOCTYPES`),
   `karat-desk/src/boot/query.rs` (`CORE_DOCTYPES` versi `database/query.py`). Fieldtype tak dikenal tidak boleh
   membuat meta gagal dimuat.
2. **API helper meta** 2.3 sebagai method murni `DocMeta` (tanpa DB), dipakai perm, mesin query, REST, dan nanti M3.
3. **`masked_fields` non-Administrator** (hapus S-META-03): dihitung `karat-perm` (`get_permlevel_access("mask",
   parenttype)` user sesi) dan diteruskan ke `FormMeta::to_json`; child bundle memakai `parenttype` induk.
4. **`__kanban_column_fields` ber-permission** (hapus S-META-04): `get_list` Kanban Board sebagai user pembangun lewat
   jembatan perm (perm.md 7.1 `PermBridge::list_values`), `PermissionError` → key tidak di-set (`null`), hook
   `permission_query_conditions` Kanban Board (SQL 19), dedup gaya `set`.
5. **Endpoint `GET /api/v2/doctype/<dt>/meta`** (bagian dari FR-API-2): 2.5 persis, termasuk 403 Guest tanpa pesan,
   404/403 DocType tidak ada, 405 HTML untuk method lain.
6. **Cache Redis milik Karat dengan invalidasi lintas proses** (FR-META-3, hapus S-META-01 dan S-BOOT-24): meta, form
   meta, `is_table`, `db_tables`, `table_columns`, `estimate_count` (TTL 3600), `metadata_version`; API
   `clear_doctype_cache(dt)` dengan semantik 2.6 (pola `*{dt}*` peka huruf, parent, ulang setelah commit/rollback,
   `reset_metadata_version`) walaupun pemanggil pertamanya baru muncul di M3; uji dua proses.
7. **Lima celah yang ditemukan** saat membandingkan dengan oracle:
   - `DocMeta::valid_columns()` untuk special doctype harus kolom tabel tanpa `_comments` (urutan ordinal). Sekarang
     memakai rumus field (DocType 77, seharusnya 89) [K]; berdampak pada `get_permitted_fields("DocType")`
     (`CORE_DOCTYPES` mengembalikan `valid_columns`), `fields=["*"]`, dan filter kolom seperti `_last_update` pada
     REST/list DocType, DocField, Module Def.
   - Cache meta harus menyimpan meta **sebelum** `load_dashboard` (tanpa `added`), bukan `form.meta`
     (`crates/karat-meta/src/lib.rs:get_form_meta` menyimpan `form.meta`). Tanpa ini v2 meta berbeda dari oracle.
   - `is_reserved` di `loader.rs` kurang `meta`, `permitted_fieldnames`, `_weakref`, `_table_fieldnames`,
     `_non_computed_table_fieldnames` (`RESERVED_KEYWORDS` = 6 nama + `CACHED_PROPERTIES` Document).
   - `cast("Time", "")`/`None` Karat → `Null`, upstream `timedelta(0)` (`get_timedelta(time or "0:0:0")`). Tidak
     terlihat di JSON (timedelta tidak diserialisasi) tetapi beda di `no_nulls=False`.
   - D-4 tak terdaftar di `loader.rs:apply_property_setters` (Property Setter level DocType dengan properti
     `fields`/`permissions`/`actions`/`links`/`states`). Upstream: `Document.set` → list dikosongkan lalu `extend`
     dengan nilai string → `TypeError` 500 (`'str' object does not support item assignment`), nilai falsy → tabel
     kosong, Check/Int 1 → `ValueError` 500 [S]. Daftarkan sebagai stub baru atau port.
8. **User settings di Redis** (`{db}|_user_settings` hash, field `{dt}::{user}`) menggantikan hash in-process; S-META-02
   tetap ada untuk job `sync_user_settings` (M5) dengan teks baru.

### 5.2 Stub M1 yang terhapus di M2

| Stub | Kondisi hapus |
| --- | --- |
| S-META-01 (cache in-process tanpa invalidasi) | Butir 5.1.6 |
| S-META-03 (`masked_fields` non-Administrator) | Butir 5.1.3 |
| S-META-04 (kanban bypass permission) | Butir 5.1.4 |
| S-BOOT-24 (`metadata_version` per proses) | `metadata_version` dari Redis milik Karat |
| S-META-02 | **Tidak** terhapus (milestone M5), tetapi teks diubah: penyimpanan di Redis, yang tertunda hanya sinkron ke `__UserSettings` |

Stub lain yang memakai infrastruktur cache yang sama (pemilik area lain): S-HTTP-14 (Single, `installed_apps`, config),
S-WWW-13 (aset dan template), S-AUTH-10 (sesi), S-BOOT-23/25, S-MISC-04.

### 5.3 Boleh ditunda

| Fitur | Milestone | Alasan |
| --- | --- | --- |
| `__workflow_docs` dengan Workflow aktif (S-META-05) | M6 (FR-DESK-11) | 0 Workflow di fixture |
| Modul `_dashboard.py`/hook `override_doctype_dashboards`, `form_grid_templates` di luar registry (S-META-06/07) | saat app baru di-port | frappe hanya `User Type`/`DocType` |
| `load_doctype_from_file` (S-META-08) | M5 | hanya install/migrate |
| Pemanggil `clear_doctype_cache` (DocType, Custom Field, Property Setter, Client Script, Print Format, Kanban, Workflow, Custom DocPerm) | M3/M6 | jalur tulis |
| `get_fields_to_fetch`, `get_set_only_once_fields`, `get_naming_series_options`, `get_data/phone/select_fields` untuk validasi | M3 | dipakai `Document` saat simpan; boleh ditulis sekarang karena murah |
| `get_global_search_fields`, `get_web_template`/`get_row_template`/`get_list_template` | M4 | search global dan halaman web |
| Terjemahan `get_label`/`DEFAULT_FIELD_LABELS` (`_lt`) | M7 | S-WWW-03 |
| Cache Redis `masked_fields::…` lintas request | M3 | perm.md 7.6: cache per request cukup tanpa jalur tulis; bedanya hanya basi |
| `trim_tables`, `Meta(doc)` dari dokumen DocType belum tersimpan | M5 | migrate dan controller DocType |

### 5.4 Data uji yang tidak ada di snapshot [O]

`tabDocField`/`tabCustom Field`/`tabDocPerm` dengan `mask=1`: 0; Kanban Board 0; Workflow 0; Client Script 0; Print
Format ber-`doc_type` 0; Property Setter 0; Custom DocPerm 0; Custom Field 3 (`impersonate`, semua Check); DocType
Link 52, Action 5, State 21 (semua standar); tree 0; fieldtype tanpa contoh: Long Int, Rating, Signature, Barcode,
Geolocation, Phone, Attachment Gallery, Fold, Heading, Vue Component.

## 6. Jebakan dan kasus tepi

1. **`added` hanya di form meta.** Meta biasa (v2, `get_meta` dari konsumen lain) tanpa `added`; form meta dengan.
   Jangan berbagi objek `links` yang termutasi antara keduanya.
2. **Kunci form meta memakai nama yang diminta**, kunci meta memakai `meta.name`. `getdoctype?doctype=kt simple`
   membuat `doctype_form_meta::kt simple` (Redis oracle berisi 341 key form meta untuk 339 DocType [O], sisa dua
   berasal dari varian nama seperti ini); `clear_cache(doctype="KT Simple")` dengan glob peka huruf **tidak**
   menghapusnya, dan karena L2 tanpa TTL, form meta varian itu basi sampai `clear_cache()` penuh [S]. Tiru pola
   substring peka huruf.
3. **`*{dt}*` menghapus berlebihan**: `clear_cache("User")` ikut menghapus `doctype_meta::User Permission`, `User Type`,
   dsb. Tidak terlihat dari luar; berlebihan aman, kurang tidak.
4. **Parent ikut dibersihkan**: perubahan child table membersihkan parent lewat DocField Table dan Custom Field
   Table, karena bundle parent memuat meta child.
5. **Pembersihan diulang setelah commit dan rollback**, supaya pembaca konkuren yang mengisi cache dari state lama
   selama transaksi tidak meninggalkan meta basi.
6. **`__kanban_column_fields` bergantung user pembangun cache** dan disimpan site-wide: Guest/website user yang
   membangun duluan → `null` untuk semua user sampai cache dibersihkan. Tiru (cache form meta site-wide), jangan
   hitung ulang per user.
7. **`masked_fields` dihitung untuk session user**, bukan argumen `user`; Administrator selalu `[]`; child memakai
   izin parent; upstream meng-cache per user tanpa invalidasi saat role user berubah (basi). M2 menghitung per
   request (perm.md 7.6).
8. **`get_permlevel_access` bisa berisi `None`** bila `tabDocPerm.permlevel` NULL (kolom nullable); field permlevel 0
   lalu dianggap tidak punya akses (`0 not in [None]`). Snapshot tidak punya baris seperti itu; jangan
   menormalkan `None` ke 0.
9. **Section/Column Break custom** dibandingkan dengan fieldtype target asli (2.2 A). Port harus memakai fieldtype
   `_fields[original_target]`, bukan fieldtype field custom.
10. **`idx` custom field ditulis ulang**; `idx` link/action custom **tidak**.
11. **Property Setter untuk link/action/state custom tidak berlaku** (2.2 E).
12. **Property Setter Text/Data dengan `value` NULL** menghasilkan `""` yang tampil di JSON; Date/Time/Datetime
    menghasilkan objek yang **tidak** diserialisasi (atribut hilang dari JSON tetapi tetap ada di meta untuk logika).
13. **Atribut baru dari Property Setter** muncul setelah lima list child dan sebelum `is_large_table`; list child
    yang kosong pindah ke paling akhir (`states` setelah `is_large_table` di skenario E).
14. **`get_search_fields` tidak membuang duplikat** dan tidak memvalidasi nama (`"title, qty"` → strip).
15. **`get_label` mengembalikan label field apa adanya** walau `None`/`""`; `DEFAULT_FIELD_LABELS` hanya untuk field
    yang tidak ada di meta.
16. **Special doctype**: `get_valid_columns` dari tabel (urutan ordinal, termasuk `_user_tags`, `_assign`, `_liked_by`,
    `_last_update`), `get_valid_fields` dari field. Tanpa `is_large_table`, tanpa property setter/sort/Custom DocPerm.
17. **`only_for("All")` membebaskan Administrator** sebelum membaca role; Guest ditolak tanpa pesan (body v2 hanya
    `type`).
18. **405 v2 berbentuk HTML** walau klien meminta JSON (werkzeug `MethodNotAllowed` dari `API_URL_MAP.match`).
19. **DocType tidak ada untuk non-Administrator → 403**, dengan pesan tentang DocType `DocType`, bukan nama yang
    diminta (perm.md 2.11). Berlaku untuk `getdoctype` dan v2 meta.
20. **TTL L1 600 detik** hanya relevan bila Redis dimodifikasi tanpa tracking (mis. tracking mati); L2 tanpa TTL, jadi
    perubahan DB langsung (SQL manual) tidak pernah terlihat sampai `clear_cache`.
21. **`is_large_table` dihitung saat meta dimuat** (estimate dari cache 1 jam) dan ikut ter-cache tanpa batas.
22. **FLUSHALL** (harness difftest) mengosongkan L1 semua proses lewat pesan tracking `None`; tanpa tracking, Karat
    harus di-restart (G7 sekarang).
23. **Fieldtype `Long Int`** ada di `data_fieldtypes`/`numeric_fieldtypes` dan `type_map` tetapi tidak bisa dipilih
    di DocField; meta dari app lain bisa memakainya.
24. **`__kanban_column_fields` memakai `set()`**: urutan tidak deterministik bila lebih dari satu nilai (m1 §6.14).
25. **Redis host bersama**: server ini menjalankan `redis-server` 6.0.16 di `0.0.0.0:6379` untuk layanan lain [O].
    Karat jangan memakai instance itu; FLUSHALL di sana merusak layanan produksi.

## 7. Usulan desain Rust

### 7.1 `karat-core`

- Modul baru `karat_core::model` (pindahkan dari `meta.rs`, `karat-db/src/query/mod.rs`): semua konstanta 1.1 dengan
  nama upstream, plus `fn is_numeric_fieldtype`, `is_float_like`, `is_datetime_fieldtype`, `is_display_fieldtype`,
  `is_attachment_fieldtype`. `karat-db` dan `karat-desk` mengimpor dari sini; `database/query.py:CORE_DOCTYPES` tetap
  di `karat-db` dengan nama `QUERY_CORE_DOCTYPES` agar tidak tertukar.
- `DocMeta` mendapat `table_columns: Option<Arc<Vec<String>>>` (diisi loader untuk special doctype) dan helper murni:

```rust
impl DocMeta {
    pub fn valid_columns(&self) -> Vec<String>;              // special: table_columns tanpa `_comments`
    pub fn valid_fields(&self) -> Vec<String>;
    pub fn link_fields(&self) -> Vec<&MetaRow>;              // options != "[Select]"
    pub fn dynamic_link_fields(&self) -> Vec<&MetaRow>;
    pub fn select_fields(&self) -> Vec<&MetaRow>;            // options not in ("[Select]", "Loading...")
    pub fn image_fields(&self) -> Vec<&MetaRow>;  pub fn code_fields(&self) -> Vec<&MetaRow>;
    pub fn search_fields(&self) -> Vec<String>;
    pub fn title_field(&self) -> String;
    pub fn list_fields(&self) -> Vec<String>;
    pub fn global_search_fields(&self) -> Vec<FieldRef>;     // FieldRef = Row(&MetaRow) | Synthetic{..}
    pub fn high_permlevel_fields(&self) -> Vec<&MetaRow>;
    pub fn fieldnames_with_value(&self, with_virtual: bool) -> Vec<&MetaRow>;
    pub fn set_only_once_fields(&self) -> Vec<FieldRef>;
    pub fn fields_to_fetch(&self, link: Option<&str>) -> Vec<&MetaRow>;
    pub fn label(&self, fieldname: &str) -> Option<String>;  // None = label field None; DEFAULT_FIELD_LABELS; "No Label"
    pub fn naming_series_options(&self) -> Vec<String>;
    pub fn is_nested_set(&self) -> bool;
    /// `get_permissions(parenttype)`: pemanggil memberi meta parent bila child + parenttype.
    pub fn permissions_for<'a>(&'a self, parent: Option<&'a DocMeta>) -> &'a [MetaRow];
    /// `get_permlevel_access`: murni, roles dari pemanggil (karat-perm). Nilai `Option<i64>` (NULL dipertahankan).
    pub fn permlevel_access(&self, ptype: &str, roles: &[String], parent: Option<&DocMeta>) -> Vec<Option<i64>>;
    pub fn masked_fields(&self, mask_access: &[Option<i64>]) -> Vec<&MetaRow>;
}
pub fn get_default_df(fieldname: &str) -> Option<DefaultDf>;
```

  Fungsi yang butuh user (`get_masked_fields` dengan Administrator `[]`, `get_permitted_fieldnames`) tinggal di
  `karat-perm` (perm.md 7.2 `fields`), memanggil helper murni ini.
- `serde::{Serialize, Deserialize}` untuk `Value`, `MetaRow`, `DocMeta` (enum bertag, datetime/date/time sebagai teks
  ISO yang lossless) supaya meta bisa disimpan di L2 Redis.

### 7.2 `karat-meta`

| Perubahan | Isi |
| --- | --- |
| `loader.rs` | Isi `table_columns` untuk special doctype; `is_reserved` = `RESERVED_KEYWORDS` lengkap; D-4 Property Setter child table didaftarkan sebagai stub baru (atau port: list kosong untuk nilai falsy, 500 `TypeError`/`ValueError` untuk lainnya) |
| `cast.rs` | `Time` kosong/None → `Value::Time(0)` |
| `lib.rs:get_form_meta` | `let meta = load_meta(..)?; cache.set_meta(Arc::new(meta.clone()));` lalu `form::build(ctx, meta)`; meta cache tanpa `added` |
| `lib.rs:get_meta_bundle` | `masked_fields` dari pemanggil (`karat-perm`) per entri, child dengan `parenttype = doctype` |
| `form.rs:load_kanban_column_fields` | `PermBridge::list_values(ctx, "Kanban Board", ["field_name"], {"reference_doctype": dt})`; `None` → aset tidak di-set; dedup urutan pertama |
| `cache.rs` | `MetaCache` di atas `ClientCache` 7.3: `doctype_meta::{name}`, `doctype_form_meta::{requested}`, `is_table`; `clear_doctype_cache(ctx, dt)`, `clear_all(site)`; `metadata_version(site)`, `reset_metadata_version(site)` |
| `schema.rs` | `db_tables`, `table_columns::tab{dt}` (ClientCache), `estimate_count::tab{dt}` (Redis biasa, `EX 3600`) |
| `user_settings.rs` | Hash Redis `_user_settings`; perilaku `get/update/save` tetap (m1 §2.6) |
| Method baru (bersama agen API) | `api/v2` `GET doctype/{dt}/meta`: `only_for("All")` (Administrator bebas; role `All`), `get_meta`, `{"data": meta.to_json(true)}`; error lewat format v2 dan `handle_does_not_exist_error` |

`clear_doctype_cache(ctx, dt)` (urutan 2.6): hapus lokal + Redis untuk `dt`, parent DocField/Custom Field Table,
`is_table`, `doctype_modules`; daftar ulang via `ctx.db.after_commit`/`after_rollback` (perlu hook di `Tx`, belum
ada); `reset_metadata_version`; bila `dt == "DocType"` kosongkan L1 penuh. Pola hapus: `SCAN MATCH {db}|*{dt}*`
(jangan `KEYS` di produksi; hasil sama), DEL per batch.

### 7.3 Cache Redis milik Karat (FR-META-3, berbagi dengan sesi dan Single)

Rekomendasi: tiru `ClientCache` upstream, karena memberi semantik lintas proses yang sama (form meta site-wide,
`metadata_version` bersama, FLUSHALL harness) tanpa kanal buatan sendiri.

```rust
// karat-db::cache (atau crate kecil `karat-cache`; dependency `redis` dicatat di docs/deps.md)
pub struct RedisCache { /* ConnectionManager, prefix "{db_name}|" per site */ }   // padanan frappe.cache
impl RedisCache {
    pub async fn get<T: DeserializeOwned>(&self, site: &Site, key: &str) -> Option<T>;
    pub async fn set<T: Serialize>(&self, site: &Site, key: &str, v: &T, ttl: Option<u64>);
    pub async fn delete(&self, site: &Site, keys: &[&str]);
    pub async fn delete_pattern(&self, site: &Site, glob: &str);             // SCAN + DEL
    pub async fn hget/hset/hdel(...);
}
pub struct ClientCache {                                                     // padanan frappe.client_cache
    l1: Mutex<IndexMap<Vec<u8>, Entry>>,  // FIFO, maks 1024, TTL 600 s, placeholder untuk balapan
    healthy: AtomicBool,
    tracked: /* koneksi data dengan CLIENT TRACKING ON REDIRECT <id> NOLOOP */,
}
impl ClientCache {
    pub async fn get_value<T>(&self, site: &Site, key: &str) -> Option<Arc<T>>;
    pub async fn set_value<T>(&self, site: &Site, key: &str, v: Arc<T>);      // SET lalu GET (agar ter-track)
    pub async fn delete_value(&self, site: &Site, key: &str);
    pub async fn delete_keys(&self, site: &Site, glob: &str);
    pub fn clear_local(&self);
}
// Tugas latar per proses: koneksi PubSub, `CLIENT ID`, SUBSCRIBE `__redis__:invalidate` dan
// `karat:clear_persistent_cache`; pesan key → pop L1; pesan null → clear L1; putus → healthy=false + clear L1,
// sambung ulang → TRACKING ulang lalu healthy=true.
```

- Nilai L2: JSON serde (bukan pickle; Redis Karat tidak dibaca Python), diawali penanda versi format (mis. `k1:`)
  supaya entri dari build lama dianggap miss.
- Redis mati: `healthy=false`, setiap `get_meta` memuat dari DB (memo per request di `ctx.ext`), log WARN. Sama dengan
  upstream yang jatuh ke `frappe.cache` tanpa koneksi.
- Alternatif bila tracking sulit di crate `redis` (perlu dicek di dokumentasi versi yang dipilih: perintah `CLIENT
  TRACKING` mentah lewat `redis::cmd`, sambung ulang ConnectionManager menghapus tracking): mode `BCAST PREFIX
  {db}|doctype_meta:: …` tanpa L2, setiap `clear` menulis key token. Lebih sederhana, tetapi form meta tidak berbagi
  antarproses (kanban per proses) dan butuh catatan deviasi.
- Konfigurasi: `redis_cache` di `common_site_config.json` (nama sama dengan Frappe) menunjuk Redis milik Karat.
  Harness (`scripts/karat-env.sh`, `scripts/difftest.sh`) menjalankan `redis-server` sendiri di port lokal (mis.
  `--port 6391 --save "" --appendonly no`), bukan host `:6379`. Setelah restore DB, harness cukup `DEL` prefix
  `{db}|*` (atau FLUSHALL pada instance pribadinya); restart Karat (G7) jadi opsional.

### 7.4 Deviasi yang perlu dicatat

- DEV baru: v2 meta dan `get_meta` Karat selalu tanpa `added` (perilaku tunak oracle); oracle bisa memberi `added`
  selama paling lama 600 detik di worker yang baru membangun form meta.
- Bila memakai alternatif BCAST 7.3: form meta per proses (kanban dan `added` bisa beda antarproses Karat).

### 7.5 Skenario difftest yang diusulkan (`scenarios/read/`, milestone M2)

| File | Isi |
| --- | --- |
| `meta_v2.yaml` (Administrator) | v2 meta KT Simple (`status, headers.content-type, headers.cache-control, body, raw`), KT Parent, KT Child, KT Single, User (`raw`, tanpa `added`), DocType (special, tanpa `is_large_table`), Has Role, RQ Job (virtual), `kt simple`, `%20KT%20Simple` (404 dua spasi), `KT Nope` 404, `HEAD` 200, `POST` dan `QUERY` 405 (`status, headers.allow, raw`) |
| `meta_v2_users.yaml` (`user_limited`) | KT Simple 200 `raw`; DocType 200; `KT Nope` 403 dengan pesan; salinan untuk `user_perm` di `meta_v2_user_perm.yaml` |
| `meta_v2_guest.yaml` (Guest) | 403 `{"errors":[{"type":"PermissionError"}]}`, `headers.www-authenticate`, cookie |
| `getdoctype_user_limited.yaml` | KT Simple, KT Parent, KT Child `with_parent=1`, User, DocType, Kanban Board, Error Log, Has Role (`parent_dt` Sidebar) `raw`; `KT Nope` 403 (`body`, `_error_message`); diletakkan sebelum skenario Administrator yang menyentuh DocType yang sama supaya form meta dibangun oleh user non-Administrator di kedua sisi |
| `getdoctype_user_perm.yaml` | Subset yang sama untuk `user_perm` (User Permission tidak memengaruhi meta) |
| `getdoctype_all_{1..4}.yaml` (dibangkitkan) | Semua 339 DocType snapshot sebagai Administrator, `with_parent=1`, `expect_same: [status, raw]`; pembangkit `scripts/gen-getdoctype-all.sh` dari `tabDocType` snapshot (urut nama), diuji ulang tiap snapshot berubah |
| `meta_v2_all.yaml` (dibangkitkan) | v2 meta 339 DocType (`status, raw`) |
| `user_settings_users.yaml` | `user_settings.get/save` untuk `user_limited` (key per user, string `"{}"` awal) |

FR-META-3 tidak bisa diuji difftest (satu proses per sisi). Uji lintas proses:
`crates/karat-meta/tests/cache_redis.rs` (butuh `KARAT_TEST_REDIS`): dua `ClientCache` independen pada Redis yang sama;
A dan B memuat meta; ubah baris DB dalam transaksi uji; A `clear_doctype_cache` → B memuat meta baru dalam ≤ 1 detik;
`FLUSHALL` instance uji → L1 keduanya kosong; Redis dimatikan → `healthy=false` dan meta tetap benar. Ditambah skrip
`scripts/test-meta-invalidation.sh`: dua `karat serve` (port 181xx) ke DB dan Redis pribadi, ubah `tabDocField.label`
lewat SQL, `redis-cli DEL {db}|doctype_meta::KT Simple {db}|doctype_form_meta::KT Simple`, kedua proses harus
memberi label baru.

### 7.6 Unit test dan uji golden

- `karat-core::model`: isi dan urutan setiap daftar 1.1 terhadap fixture yang dibangkitkan dari console
  (`crates/karat-core/tests/data/model_constants.oracle.json`).
- Helper `DocMeta` 2.3: golden 22 DocType (`crates/karat-meta/tests/data/meta_helpers.oracle.json`, pembangkit
  `gen_meta_helpers.py` = probe console riset ini), dibandingkan terhadap meta yang dimuat dari DB uji.
- `cast`: tabel 54 kasus 2.1 (termasuk `Time ""` → 0).
- Golden kustomisasi A–E dan aset (Client Script, Print Format, Kanban, `mask` untuk Administrator dan
  `user_limited`): pembangkit `crates/karat-meta/tests/data/gen_custom_fixtures.py` (monkeypatch 0-tulis seperti
  bagian penanda [K]) menulis baris DB dan JSON `FormMeta.as_dict(no_nulls=True)` oracle; uji
  `tests/custom_oracle.rs` memasukkan baris ke DB uji dalam transaksi, membangun form meta, membandingkan byte demi
  byte, lalu rollback. Ini menggantikan `kustomisasi_dalam_transaksi` yang sekarang hanya memeriksa aturan.
- Cache: pencocokan glob `*{dt}*` peka huruf, parent child table, FIFO 1024 dan TTL 600 dengan `Clock` uji,
  placeholder balapan (invalidasi datang di antara miss dan simpan), `added` tidak bocor ke meta cache, `is_reserved`.
- v2: serializer `{"data": …}` tanpa 17 key FormMeta; `only_for("All")` untuk Administrator/role `All`/Guest.

## 8. Perkiraan ukuran dan urutan kerja

| Bagian | Baris kode Rust (perkiraan) | Uji |
| --- | --- | --- |
| `karat_core::model` + helper `DocMeta` + serde | 450 | 300 + golden helper |
| Lima celah 5.1.7 | 120 | 120 |
| `masked_fields`/kanban/`parenttype` (setelah `karat-perm`) | 120 | 100 |
| Endpoint v2 meta (di atas kerangka v2 agen API) | 80 | 3–4 skenario |
| `ClientCache`/`RedisCache` + tugas invalidator (bersama sesi) | 650 | 350 + uji Redis |
| `MetaCache`, `schema.rs`, `metadata_version`, user settings ke Redis | 350 | 200 |
| Pembangkit golden (Python) dan skenario | 400 Python + 300 YAML | 9–12 file skenario, ~60 langkah tangan + ~680 langkah dibangkitkan |
| **Total** | **~1.800 Rust** | **~1.100 baris uji** |

Urutan:

1. Konstanta `model`, helper `DocMeta`, `valid_columns` special, `is_reserved`, `cast` Time, stub baru untuk Property
   Setter child table, golden helper dan kustomisasi (tanpa Redis; membuka jalan untuk perm dan mesin query).
2. Perbaikan `added` + endpoint v2 meta + skenario `meta_v2*` (bergantung kerangka v2 agen API).
3. Setelah `karat-perm` punya `permlevel_access` dan `PermBridge`: `masked_fields`, kanban, `parenttype`; skenario
   `getdoctype_user_*`; hapus S-META-03/04.
4. Infrastruktur Redis milik Karat (koordinasi dengan agen auth untuk FR-AUTH-2): `RedisCache`, `ClientCache`,
   harness Redis pribadi; lalu `MetaCache`, schema cache, `metadata_version`, user settings; uji lintas proses; hapus
   S-META-01, S-BOOT-24; perbarui S-META-02.
5. Skenario dibangkitkan `getdoctype_all_*` dan `meta_v2_all`, lalu perbarui `docs/stubs.md`, `docs/deviations.md`,
   `docs/m1/interfaces.md` (bagian meta).

## Pertanyaan terbuka

1. **Perluasan fixture oracle** (butuh rebuild image/snapshot, jadi keputusan user): DocType `KT All Types` dengan 46
   fieldtype, field `mask`, Client Script, Print Format, Kanban Board, Property Setter, Custom Field, link custom,
   Workflow, dan DocType tree. Selaras dengan perm.md 7.7. Tanpa ini, cabang itu hanya dibuktikan golden [K].
2. **Pemilik infrastruktur Redis** (crate dan modul) dan port Redis harness. Usulan: satu `RedisCache`/`ClientCache`
   untuk sesi (FR-AUTH-2), meta, Single, dan user settings; perlu draft ADR karena D-1 berakhir.
3. **Tracking penuh vs BCAST** (7.3) bergantung kemampuan crate `redis` yang dipilih untuk koneksi ber-tracking yang
   tahan sambung ulang. Bila tracking penuh ditolak, deviasi 7.4 kedua perlu disetujui.
4. **Cache `masked_fields` lintas request**: ikuti perm.md (per request di M2) atau tiru key Redis upstream sekarang
   (termasuk basinya saat role berubah)?
5. **Skenario dibangkitkan 339 DocType** menambah ~680 langkah dan beberapa MB per run; apakah masuk `read/` biasa atau
   suite terpisah yang dijalankan di `ci full` saja?
