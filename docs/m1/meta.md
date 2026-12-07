# M1: meta DocType, `getdoctype`, list settings, user settings

Catatan port untuk FR-META-1, FR-META-4 (dasar M1) dan sebagian FR-DESK-3/FR-DESK-4. Ditulis 7 Des 2026
terhadap oracle v16.63.1 yang sedang berjalan dan `reference/frappe` (tag v16.63.1).

Penanda di seluruh catatan:

- **[oracle]**: sudah diverifikasi dengan request nyata ke oracle atau `bench console`/MariaDB oracle.
- **[source]**: hanya dari membaca source upstream, belum diamati di oracle.

Path source relatif ke `reference/frappe/frappe/` kecuali disebut lain.

## 1. Sumber upstream yang dibaca

Meta inti (`model/meta.py`):

| Fungsi | Baris | Peran |
| --- | --- | --- |
| `get_meta` | 68–89 | Cache `client_cache` key `doctype_meta::{doctype}`, lalu `Meta(doctype)` |
| `clear_meta_cache` | 92–97 | Hapus key `doctype_meta::*` |
| `load_doctype_from_file` | 108–123 | Fallback JSON untuk special doctype yang belum ada di DB |
| `Meta` (atribut kelas) | 126–143 | `default_fields` (tanpa `doctype`), `special_doctypes`, `standard_set_once_fields` |
| `Meta.__init__` | 145–151 | `Document.__init__("DocType", name)` lalu `process()` |
| `Meta.load_from_db` | 153–160 | Fallback ke file JSON hanya untuk `special_doctypes` |
| `Meta.process` | 162–178 | Urutan langkah pasca-load |
| `Meta.as_dict` | 180–181 | Delegasi ke `_serialize` |
| `Meta.get_masked_fields` | 195–214 | `[]` untuk Administrator |
| `Meta._valid_columns` | 258–273 | Special doctype yang tabelnya ada: kolom tabel (ordinal) tanpa `_comments`; lainnya `default_fields` + fieldname bertipe data non-virtual (+ `parent*` untuk child). Koreksi M2 S1 (temuan review QRY-1) |
| `Meta.add_custom_fields` | 408–424 | Tambah baris `tabCustom Field` dengan `is_custom_field=1` |
| `Meta.apply_property_setters` | 426–466 | Terapkan `tabProperty Setter` dengan `cast(property_type, value)` |
| `Meta.add_custom_links_and_actions` | 468–493 | Tambah baris `custom=1` dan urutkan menurut `{links,actions,states}_order` |
| `Meta.check_if_large_table` | 495–512 | `is_large_table` |
| `Meta.init_field_caches` | 540–545 | `_fields`, `_table_fields`, dst. (cached_property, tidak diserialisasi) |
| `Meta.sort_fields` | 547–626 | Urutan field dari `field_order` dan `insert_after` |
| `Meta._update_fields_based_on_order` | 628–636 | Tulis ulang `idx` 1..n |
| `Meta.set_custom_permissions` | 638–651 | Ganti `permissions` dengan `Custom DocPerm` bila ada |
| `Meta.get_dashboard_data`, `add_doctype_links` | 765–844 | Isi `__dashboard` |
| `get_parent_dt` | 870–881 | Parent dari child table (untuk `with_parent`) |
| `get_default_df` | 970–981 | DocField sintetis untuk kolom standar |
| `_update_field_order_based_on_insert_after` | 1041–1063 | Bagian dari `sort_fields` |
| `CACHE_PROPERTIES`, `_serialize` | 1066, 1077–1099 | Aturan serialisasi meta |

Dokumen dan serialisasi (`model/document.py`):

| Fungsi | Baris | Peran |
| --- | --- | --- |
| `DOCTYPE_TABLE_FIELDS`, `TABLE_DOCTYPES_FOR_DOCTYPE` | 81–89 | Lima child table DocType: `fields`, `permissions`, `actions`, `links`, `states` |
| `Document.__init__` | 434–467 | Urutan key awal `__dict__`: `doctype`, `name`, `flags` |
| `Document.init_from_dict` | 469–478 | `update(d)` lalu `dont_update_if_missing = []` |
| `Document.load_from_db` | 491–548 | Untuk `DocType`: `frappe.db.get_value("DocType", name, "*")` |
| `Document.load_children_from_db` | 577–606 | Untuk `DocType`: `get_values(child, {parent, parenttype, parentfield}, "*", order_by="idx asc")` |
| `Document.update`, `set`, `append`, `extend` | 2373–2520 | Pengisian child |
| `Document._init_child` | 2533–2560 | Set `parent`, `parenttype`, `parentfield` pada child |
| `Document.init_valid_columns`, `get_valid_columns` | 2705–2731 | Child dari dict diisi `None` untuk kolom yang tidak ada |
| `Document.__json__` | 2338–2339 | `as_dict(no_nulls=True)` saat di-encode ke JSON |
| `Document.as_dict` | 2753–2805 | Serialisasi dokumen biasa (untuk List View Settings) |
| `get_cached_doc` | 4009–4023 | Dipakai `get_list_settings` |

Form meta dan endpoint:

| File: fungsi | Baris | Peran |
| --- | --- | --- |
| `desk/form/load.py: getdoctype` | 62–79 | Endpoint |
| `desk/form/load.py: get_meta_bundle` | 82–90 | Meta + meta child table |
| `desk/form/meta.py: ASSET_KEYS` | 13–29 | Lima belas key aset |
| `desk/form/meta.py: get_meta` | 32–47 | Cache `doctype_form_meta::{doctype}` (dimatikan di developer_mode) |
| `desk/form/meta.py: FormMeta.__init__`, `load_assets` | 50–68 | |
| `desk/form/meta.py: FormMeta.as_dict` | 70–80 | `_serialize` + ASSET_KEYS + `masked_fields` |
| `desk/form/meta.py: add_code`, `_add_code` | 82–124 | `__js`, `__css`, `__list_js`, `__kanban_js`, `__calendar_js`, `__tree_js`, `__listview_template` |
| `desk/form/meta.py: add_html_templates` | 126–138 | `__templates` |
| `desk/form/meta.py: add_code_via_hook`, `get_code_files_via_hooks` | 140–142, 263–278 | Hook `doctype_js` dst. |
| `desk/form/meta.py: add_custom_script` | 144–182 | `__custom_js`, `__custom_list_js` |
| `desk/form/meta.py: load_print_formats` | 202–218 | `__print_formats` |
| `desk/form/meta.py: load_workflows` | 220–230 | `__workflow_docs` |
| `desk/form/meta.py: load_templates` | 232–241 | `__form_grid_templates` |
| `desk/form/meta.py: load_dashboard` | 243–244 | `__dashboard` |
| `desk/form/meta.py: load_kanban_column_fields` | 249–260 | `__kanban_column_fields` |
| `desk/form/meta.py: get_js` | 281–284 | `read_file` + `render_include` |
| `desk/listview.py: get_list_settings` | 14–19 | Endpoint |
| `model/utils/user_settings.py: get_user_settings` | 13–27 | Cache Redis lalu `__UserSettings` |
| `model/utils/user_settings.py: update_user_settings` | 30–43 | Merge dangkal, `json.dumps` |
| `model/utils/user_settings.py: sync_user_settings` | 58–74 | Redis ke `__UserSettings` |
| `model/utils/user_settings.py: save`, `get` | 77–86 | Endpoint |

Pendukung:

- `handler.py: handle` 49–65 (`message` hanya di-set bila hasil bukan `None`).
- `__init__.py: whitelist` 438–461 (method default `GET, POST, PUT, DELETE, QUERY`), `is_table` 701–708,
  `scrub` 853–855, `get_module_path` 862–870, `setup_module_map` 1052–1095.
- `auth.py` 28–29 (`SAFE_HTTP_METHODS` berisi `QUERY`), `app.py` 259–267 (`Cache-Control`), `sync_database` 441–451 (commit hanya
  untuk method tak-aman).
- `utils/response.py: build_response` 91–106, `as_json` 146–156, `json_handler` 222–261;
  `utils/data.py: DEFAULT_ORJSON_OPTIONS` 94, `cast` 1062–1108, `orjson_dumps` 2782–2798.
- `utils/typing_validations.py: transform_parameter_types` 100–185 (validasi tipe argumen whitelisted).
- `database/database.py: get_values` 615–727 (order default `creation`), `estimate_count` 1370–1382;
  `database/mariadb/database.py: _estimate_count` 582; `database/query.py: apply_order_by` 1334–1367 dan parser
  arah 1470–1495 (arah default **DESC**).
- `model/workflow.py: get_workflow_name` 35–41; `modules/utils.py: get_module_app` 335–339;
  `model/utils/__init__.py: render_include` 57–90; `cache_manager.py: clear_doctype_cache` 132–199.
- `model/__init__.py`: `data_fieldtypes`, `no_value_fields`, `default_fields`, `child_table_fields`,
  `optional_fields`, `table_fields`.
- `hooks.py` 64–67 (`doctype_js` milik frappe), 325–326 (`sync_user_settings` di `hourly_maintenance`).
- Desk JS (`public/js/frappe/`): `model/model.js` 217–272 (`with_doctype`, `init_doctype`), `model/meta.js` 18–25,
  `model/sync.js` 6–45, `request.js` 271–279, `model/user_settings.js` 1–49, `list/base_list.js` 79–89,
  `list/list_view.js` 33–37, 205–209, `form/script_manager.js` 182–196, 257, `form/dashboard.js` 249,
  `form/form.js` 1479.

## 2. Perilaku

### 2.1 `frappe.get_meta(doctype)` (`Meta`)

Langkah load [source, urutan query diverifikasi oracle lewat trace `bench console`]:

1. `get_meta(doctype, cached=True)`: bila `doctype_meta::{doctype}` ada di `client_cache` (in-process + Redis),
   kembalikan itu. Kalau tidak, `Meta(doctype)` lalu simpan ke cache dengan key `doctype_meta::{meta.name}`.
2. `Document.__init__("DocType", name)` membuat `__dict__` dengan urutan awal `doctype="DocType"`, `name`, `flags`,
   lalu `load_from_db()`.
3. Baris DocType: `frappe.db.get_value("DocType", name, "*", as_dict=True)`. SQL nyata:
   `` SELECT * FROM `tabDocType` WHERE `name`=%(param1)s ORDER BY `creation` DESC LIMIT 1 ``.
   Tidak ditemukan: `frappe.throw("{0} {1} not found", DoesNotExistError)` → teks `DocType KT Nope not found`
   [oracle, lihat 3.5]. Untuk `special_doctypes` (DocField, DocPerm, DocType, Module Def, DocType Action/Link/State)
   yang belum ada di DB, fallback ke `core/doctype/<scrub>/<scrub>.json`.
4. `init_from_dict(row)`: kolom ditambahkan ke `__dict__` sesuai urutan ordinal kolom tabel (key `name` sudah ada,
   jadi posisinya tetap kedua). Lalu `dont_update_if_missing = []`.
5. `load_children_from_db()` untuk `fields`, `permissions`, `actions`, `links`, `states` (urutan
   `DOCTYPE_TABLE_FIELDS`). SQL nyata per tabel:
   `` SELECT * FROM `tab<Child>` WHERE `parent`=? AND `parenttype`='DocType' AND `parentfield`=? ORDER BY `idx` ASC ``.
   Tiap baris dibungkus dokumen child (`_init_child`): `__dict__` child = `doctype` (`"DocField"` dst.), `name`,
   `flags`, lalu kolom DB sesuai urutan ordinal, lalu `parent`, `parenttype`, `parentfield` ditimpa (posisinya
   tetap karena kolomnya sudah ada).
6. `process()`. Untuk `special_doctypes` hanya `add_custom_fields()` (khusus `DocPerm`) dan `init_field_caches()`,
   lalu selesai (tanpa property setter, sort, `is_large_table`). Untuk DocType lain berurutan:
   1. `add_custom_fields()`: `` SELECT * FROM `tabCustom Field` WHERE `dt`=? ORDER BY `idx` DESC `` [oracle].
      Upstream menulis `order_by="idx"`, tetapi query builder v16 memberi arah **DESC** bila arah tidak disebut
      (`database/query.py` 1484–1486). Tiap baris diberi `is_custom_field: 1` lalu di-`extend` ke `fields`.
   2. `apply_property_setters()`: `` SELECT * FROM `tabProperty Setter` WHERE `doc_type`=? ORDER BY `creation` DESC ``
      [oracle]. Untuk tiap baris, menurut `doctype_or_field`:
      - `DocType`: `self.set(property, cast(property_type, value))`.
      - `DocField`: field pertama dengan `fieldname == field_name`.
      - `DocType Link`/`DocType Action`/`DocType State`: baris dengan `name == row_name`.
      `cast`: `Currency/Float/Percent` → `flt`, `Int/Check` → `cint(sbool(v))`, tipe teks → `cstr`,
      `Date`/`Datetime` kosong → `0001-01-01`, `Time` → timedelta, tipe lain → nilai string apa adanya.
   3. `init_field_caches()`.
   4. `sort_fields()` (algoritme di 2.2).
   5. `get_valid_columns()` (cached_property, tidak tampil di JSON).
   6. `set_custom_permissions()`: kecuali `in_patch`/`in_install`, untuk DocType bukan child dan bukan
      DocType/DocField/DocPerm/Custom DocPerm: `` SELECT * FROM `tabCustom DocPerm` WHERE `parent`=? ORDER BY
      `creation` ASC `` [oracle]. Bila ada baris, `permissions` **diganti seluruhnya** dengan baris itu
      (doctype `Custom DocPerm`).
   7. `add_custom_links_and_actions()`: untuk `DocType Link`, `DocType Action`, `DocType State`:
      `` SELECT * FROM `tab<X>` WHERE `parent`=? AND `custom`=1 ORDER BY `creation` DESC `` [oracle], di-append. Lalu
      bila atribut `{links,actions,states}_order` (hasil property setter level DocType) ada, list diurutkan sesuai
      JSON nama itu, sisanya ditambahkan di belakang. Baris custom disimpan Customize Form dengan `parenttype`
      bukan `DocType`, jadi tidak ikut termuat di langkah 5 [source: `custom/doctype/customize_form/customize_form.py`
      430–457].
   8. `check_if_large_table()`: `is_large_table = False`. Bila bukan child dan tabel ada:
      `frappe.db.estimate_count` (cache Redis `estimate_count::tab<X>` 1 jam; SQL nyata
      `select table_rows from information_schema.tables where table_name = %s and table_schema = %s`). Bila
      lebih dari 100000 dan `creation` terbaru dalam 30 hari terakhir, `True`.

Akibat urutan `__dict__` (penting untuk urutan key JSON, lihat 2.4): kolom tabDocType, lalu `fields`, `permissions`,
`actions`, `links`, `states`, lalu atribut baru dari property setter level DocType (mis. `field_order`), lalu
`is_large_table`.

`Meta.default_fields` = `name, owner, creation, modified, modified_by, docstatus, idx` (tanpa `doctype`).
`get_default_df` memberi DocField sintetis: `creation`/`modified` → Datetime, `idx`/`docstatus` → Int,
`owner`/`modified_by` → Link `User`, lainnya (`name`, `parent`, ...) → Data. Field standar ini **tidak** muncul di
`fields` meta; Desk punya daftarnya sendiri (`frappe.model.std_fields`).

### 2.2 `sort_fields` (port wajib generik, M1 tidak memicu cabang custom)

[source] `meta.py` 547–626 dan 1041–1063:

1. Bila ada atribut `field_order` (hanya dari property setter; tabDocType tidak punya kolom `field_order`):
   `json.loads`, buang nama yang tidak ada di `_fields`.
   - Panjang sama dengan jumlah field: urutkan persis, selesai.
   - Field pertama tidak ada di `field_order`: kumpulkan field non-custom dari awal sampai ketemu field yang ada di
     `field_order` (berhenti juga di field custom pertama). Bila ketemu field standar, prepend; bila tidak,
     `field_order` diganti hanya dengan field yang dikumpulkan.
2. Iterasi `fields` (urutan load: standar dulu, lalu custom dari query `idx DESC`):
   - Ada di `field_order` → lewati.
   - Field standar: bila `field_order` dipakai, masukkan ke `insertion_map[nama field sebelumnya]`; kalau tidak,
     append ke `field_order`.
   - Field custom dengan `insert_after`: Section/Column Break yang targetnya ada → geser target ke field terakhir
     sebelum Section Break berikutnya (atau sebelum break bertipe sama dengan target). Tab Break → geser ke field
     terakhir sebelum Tab Break berikutnya. Masukkan ke `insertion_map[target]`.
   - Field custom tanpa `insert_after` → `field_order.insert(0, ...)`.
3. `_update_field_order_based_on_insert_after`: ulangi sampai stabil, sisipkan tepat setelah target (berurutan).
   Target yang tidak pernah ditemukan → field-nya di-append di akhir.
4. `_update_fields_based_on_order`: `fields` diganti list terurut dan **`idx` ditulis ulang 1..n**.
   Contoh [oracle]: Custom Field `DocShare-impersonate` punya `idx` 9 di `tabCustom Field`, tetapi `idx` 10 di meta.
5. Nama field ganda: `_fields` adalah dict, jadi entri terakhir yang menang.

### 2.3 `FormMeta` dan `getdoctype`

`GET /api/method/frappe.desk.form.load.getdoctype?doctype=<dt>&with_parent=1&_=<ts>` (Desk selalu kirim
`with_parent=1`, `model.js` 223–228). Langkah [source, hasil diverifikasi oracle]:

1. Validasi tipe argumen (pydantic): `with_parent: int | bool = False`. `"1"`/`"0"` diterima; `"abc"` → 417
   `FrappeTypeError` [oracle]. `doctype` hilang → 500 `TypeError` [oracle]. `_` (cache buster) diabaikan.
2. Tidak ada cek permission apa pun selain whitelist non-guest [source]. Guest → 403 `PermissionError` [oracle].
3. Bila `with_parent` truthy dan `get_parent_dt(doctype)` tidak kosong: `docs = get_meta_bundle(parent_dt)` dan
   `response["parent_dt"] = parent_dt`. `get_parent_dt`: `is_table(dt)` (cache `is_table` = semua nama DocType
   `istable=1`), lalu `frappe.db.get_value("DocField", {"fieldtype": ("in", ["Table","Table MultiSelect"]),
   "options": dt}, "parent")` dengan order default `creation` DESC [source]. Custom Field bertipe Table tidak
   dicari. [oracle via console: `get_parent_dt("KT Child") == "KT Parent"`.]
4. Bila `docs` kosong: `docs = get_meta_bundle(doctype)`.
5. `response["user_settings"] = get_user_settings(parent_dt or doctype)` (string JSON, lihat 2.6).
6. `response.docs.extend(docs)`.

Urutan key top-level respons: `docs`, (`parent_dt`), `user_settings` [oracle untuk tanpa `parent_dt`].

`get_meta_bundle(doctype)`: `[FormMeta(doctype).as_dict(no_nulls=True)]` lalu, untuk tiap field di `fields`
bertipe `Table`/`Table MultiSelect` (urutan field), `FormMeta(df.options).as_dict(no_nulls=True,
parenttype=doctype)`. **Doctype target Link tidak ikut.** [oracle via console untuk KT Parent: 2 doc,
`KT Parent` lalu `KT Child`; Link `simple → KT Simple` tidak dimuat.]

`desk.form.meta.get_meta(doctype)`: bila bukan developer_mode (oracle: `developer_mode=0` [oracle]), cache
`client_cache["doctype_form_meta::{doctype}"]`; saat miss dibangun dari `FormMeta(doctype, cached=False)` (meta
dibaca ulang dari DB, bukan dari cache meta).

`FormMeta.load_assets()` (sekali, ditandai `__assets_loaded = True`). Untuk child table (`istable`) seluruh blok
ini dilewati. Untuk DocType lain, berurutan:

1. `add_code()` (dilewati bila `custom=1`). Direktori: `get_module_path(module)/doctype/<scrub(name)>` =
   `apps/<app>/<app>/<scrub(module)>/doctype/<scrub(name)>/`. App dicari dari `modules.txt` app terpasang
   (`setup_module_map`), bukan dari tabel `Module Def`.
   - `_add_code(path, key)`: bila file ada dan isinya tidak kosong, `value = (value or "") + "\n\n/* Adding
     <path relatif bench> */\n\n" + render_include(js) + "\n\n//# sourceURL=<scrub(name)><key>"`.
   - Urutan: `<n>.js` → `__js`; bila System Settings `country` terisi, `regional/<scrub(country)>.js` → `__js`;
     `<n>.css` → `__css`; `<n>_list.js` → `__list_js`; `regional/<country>_list.js` → `__list_js`;
     `<n>_kanban.js` → `__kanban_js`; `<n>_calendar.js` → `__calendar_js`; `<n>_tree.js` → `__tree_js`;
     `<n>_list.html` → `__listview_template` (via `get_html_format`); lalu hook `doctype_js`, `doctype_list_js`,
     `doctype_kanban_js`, `doctype_tree_js`, `doctype_calendar_js` dari semua app terpasang; lalu
     `add_html_templates`: semua `*.html` di direktori itu → `__templates = {nama tanpa ekstensi:
     scrub_html_template(isi)}` atau `None` bila tidak ada.
   - [oracle] Page (boot): `__js` sama persis dengan `"\n\n/* Adding apps/frappe/frappe/core/doctype/page/page.js
     */\n\n" + isi page.js + "\n\n//# sourceURL=page__js"`. Country oracle = `Indonesia`, tidak ada file regional.
2. `add_custom_script()`: `` SELECT name, script, view FROM `tabClient Script` WHERE dt=? AND enabled=1 ORDER BY
   creation ASC `` [oracle]. Per script tak kosong: view `Form` → `__custom_js += "\n// <name>\n<script>\n\n"`,
   view `List` → `__custom_list_js` serupa. Selalu diakhiri `"\n\n//# sourceURL=<scrub(name)>__custom_js"` /
   `"...__custom_list_js"`. Jadi tanpa script nilainya string itu saja, **bukan null** [oracle].
3. `load_print_formats()`: `` select * FROM `tabPrint Format` WHERE doc_type=%s AND docstatus<2 and disabled=0 ``
   (tanpa ORDER BY) [oracle], setiap baris diberi `doctype: ":Print Format"` dan `__roles` dari `tabHas Role`
   (`parenttype='Print Format'`). Berupa dict mentah, **null tetap ikut** (tidak lewat `no_nulls`).
4. `load_workflows()`: `get_workflow_name` (cache Redis hash `workflow`; miss → `get_value("Workflow",
   {"document_type": dt, "is_active": 1}, "name")`) [source]. Ada → `[Workflow doc, Workflow State doc...]`,
   tidak ada → `[]`.
5. `load_templates()` (non-custom): `__form_grid_templates` hanya di-set bila modul Python doctype punya atribut
   `form_grid_templates`. Di frappe hanya `DocType` (`core/doctype/doctype/doctype.py` 91). Tidak di-set → `null`.
6. `load_dashboard()`: `get_dashboard_data()`: `data = {}`; untuk non-custom, modul `<n>_dashboard.py` dengan
   `get_data()` (di frappe hanya `user_type_dashboard.py`); `add_doctype_links(data)` selalu mengisi
   `transactions=[]`, `non_standard_fieldnames={}`, `internal_links={}` bila kosong, lalu memproses baris `links`
   (yang tidak `hidden`) jadi grup transaksi; lalu hook `override_doctype_dashboards`.
7. `load_kanban_column_fields()`: `frappe.get_list("Kanban Board", fields=["field_name"], filters=
   {"reference_doctype": dt})` → SQL nyata `` SELECT field_name FROM `tabKanban Board` WHERE reference_doctype=?
   ORDER BY creation DESC `` → `list(set(...))`. `PermissionError` ditelan → key tidak di-set (jadi `null`).
8. `__assets_loaded = True`.

`FormMeta.as_dict(no_nulls, parenttype)`: `_serialize(self, no_nulls)` lalu untuk tiap key di `ASSET_KEYS`
`d[k] = __dict__.get(k)` (jadi key aset **selalu ada**, `null` bila tidak di-set), lalu
`d["masked_fields"] = [df.fieldname for df in get_masked_fields(parenttype)]` (Administrator → `[]`).

### 2.4 Aturan `_serialize` (sumber bentuk JSON)

[source `meta.py` 1077–1099, hasil cocok dengan oracle]:

- Iterasi `__dict__` sesuai urutan sisip. Key di `CACHE_PROPERTIES` (`_fields`, `_table_fields`, `_valid_columns`,
  ...) dilewati.
- Nilai list/tuple: hanya diserialisasi bila **tidak kosong dan elemen pertama `Document`** (child di-serialize
  dengan aturan sama, `is_child=True`). List kosong atau list non-Document (`__print_formats`,
  `__kanban_column_fields`, `dont_update_if_missing`) dilewati di tahap ini.
- Nilai skalar dipertahankan bila bertipe `str | int | float | datetime` (bool termasuk int); `None` dipertahankan
  hanya bila `no_nulls=False`. `dict` (`flags`, `__dashboard`, `__templates`) dilewati.
- Setelah iterasi (bukan child): tiap `fields, permissions, actions, links, states` yang belum ada di output diisi
  `[]` (inilah sebabnya `actions/links/states` kosong muncul **setelah** `__assets_loaded`, dan `permissions`
  child table yang kosong muncul setelah `__assets_loaded` juga).
- Child: semua kolom non-null; list di child diabaikan.

Encoding JSON: `orjson` dengan `OPT_PASSTHROUGH_DATETIME | OPT_NON_STR_KEYS`, `default=json_handler`. Datetime →
`str(dt)`: `YYYY-MM-DD HH:MM:SS` bila mikrodetik 0, `YYYY-MM-DD HH:MM:SS.ffffff` bila tidak (contoh nyata:
`"creation":"2026-12-07 00:00:00"`, `"modified":"2026-12-07 07:49:47.423756"`). Output kompak tanpa spasi, UTF-8
mentah. `bool` → `true/false` (`is_large_table`, `__assets_loaded`). `DocStatus` (IntEnum) → int.

Pemetaan tipe kolom ke JSON untuk tabel meta [oracle, `information_schema` + respons]:

| Tipe kolom MariaDB | JSON | Catatan |
| --- | --- | --- |
| `tinyint(4)` (Check), `int(11)` | number int | Semua Check di tabel meta `NOT NULL`, jadi selalu muncul (0/1) |
| `varchar`, `text`, `longtext` | string | `NULL` → key **absen**; `""` → tetap `""` |
| `datetime(6)` | string | format `str(datetime)` di atas |

Tidak ada kolom desimal, date, atau time di `tabDocType`, `tabDocField`, `tabDocPerm`.

Kolom yang muncul untuk KT Simple [oracle]:

- `tabDocType` (90 kolom): muncul 58 (42 kolom int `NOT NULL`, plus `name, creation, modified, modified_by, owner,
  search_fields, module, autoname, naming_rule, title_field, sort_field, sort_order, engine, migration_hash,
  link_display_mode, row_format`). Absen karena NULL: `restrict_to_domain, app, image_field, timeline_field,
  description, colour, menu_index, parent_node, smallicon, print_outline, document_type, icon, color, tag_fields,
  subject, _last_update, default_print_format, _user_tags, route, is_published_field, website_search_field,
  subject_field, sender_field, nsm_parent_field, documentation, default_view, default_email_template,
  sender_name_field, recipient_account_field, _comments, _assign, _liked_by`. Catatan: `_comments`, `_assign`,
  `_liked_by`, `_user_tags`, `_last_update` **akan muncul** bila terisi (tidak difilter).
- `tabDocField` (76 kolom + `doctype`): absen karena NULL: `oldfieldname, oldfieldtype, trigger,
  collapsible_depends_on, mandatory_depends_on, read_only_depends_on, depends_on, width, print_width, description,
  precision, max_height, link_filters, fetch_from, button_color, alignment, documentation_url, placeholder`;
  `options` dan `default` hanya pada field yang mengisinya (`status`: `"Open\nClosed"`, `"Open"`; `user`:
  `"User"`).
- `tabDocPerm` (30 kolom + `doctype`): absen hanya `match`. `permlevel` nullable (bisa absen bila NULL).

Nilai default yang tampak **0 walau default kolom DB 1/50/20**: `editable_grid`, `allow_rename`,
`allow_bulk_edit`, `index_web_pages_for_search` = 0, `grid_page_length` = 0, `rows_threshold_for_grid_search` = 0
[oracle]. Sumbernya: JSON DocType tidak menyebut key itu dan sync menulis 0. Karat cukup membaca DB apa adanya.

Custom Field di `fields` [oracle, DocShare]: dict-nya berisi kolom `tabCustom Field` (termasuk `dt`,
`insert_after`, `is_system_generated`, tanpa `module` bila NULL), lalu `is_custom_field: 1`, lalu `parent`,
`parentfield`, `parenttype` di akhir. Kolom yang hanya ada di `tabDocField` (`in_filter`, `oldfieldname`,
`show_on_timeline`, `sticky`, `not_nullable`, `make_attachment_public`, `show_description_on_click`, ...) diisi
`None` oleh `init_valid_columns` lalu **absen** di JSON (bukan 0).

### 2.5 Asal setiap key `docs[0]` untuk KT Simple [oracle]

| Key | Nilai KT Simple | Asal |
| --- | --- | --- |
| `doctype` | `"DocType"` | `Document.__init__` |
| `name` … `row_format` | kolom non-null `tabDocType` | `load_from_db` |
| `fields` | 10 baris DocField | `load_children_from_db` + custom field + property setter + `sort_fields` |
| `permissions` | 4 baris DocPerm | `load_children_from_db` atau Custom DocPerm |
| `is_large_table` | `false` | `check_if_large_table` |
| `__custom_js` | `"\n\n//# sourceURL=kt_simple__custom_js"` | `add_custom_script` |
| `__custom_list_js` | `"\n\n//# sourceURL=kt_simple__custom_list_js"` | `add_custom_script` |
| `__assets_loaded` | `true` | `load_assets` |
| `actions`, `links`, `states` | `[]` | `_serialize` (list kosong) |
| `__js`, `__css`, `__list_js`, `__kanban_js`, `__calendar_js`, `__tree_js` | `null` | tidak ada file `kt_simple*.js/.css` |
| `__print_formats` | `[]` | `load_print_formats` |
| `__workflow_docs` | `[]` | `load_workflows` |
| `__form_grid_templates` | `null` | modul tanpa `form_grid_templates` |
| `__listview_template` | `null` | tidak ada `kt_simple_list.html` |
| `__dashboard` | `{"transactions":[],"non_standard_fieldnames":{},"internal_links":{}}` | `add_doctype_links` |
| `__kanban_column_fields` | `[]` | tidak ada Kanban Board |
| `__templates` | `null` | tidak ada `*.html` di folder doctype |
| `masked_fields` | `[]` | Administrator |

Child table (contoh KT Child [oracle via console], Has Role di boot [oracle HAR]): tidak ada `__custom_js` di
posisi awal; semua 15 ASSET_KEYS `null` (termasuk `__print_formats`, `__workflow_docs`, `__dashboard`,
`__kanban_column_fields`, `__custom_js`, `__custom_list_js`), `__assets_loaded: true`, `is_large_table: false`,
`permissions: []` (muncul setelah `__assets_loaded`), `masked_fields: []`.

Key yang disebut di brief tetapi **tidak ada di v16**: `__linked_with`, `__map_js`, `__messages` [source: grep
seluruh `frappe/`; `__messages` hanya dikirim `boot.py` 441 dan `setup_wizard.py` 572 lewat
`translate.send_translations`]. Desk tetap menangani `__messages` generik di `request.js` 277.

### 2.6 User settings

`get_user_settings(doctype, for_update=False)` [source, diverifikasi sebagian]:

1. `frappe.cache.hget("_user_settings", "<doctype>::<user>")`.
2. Miss (`None`): `` select data from `__UserSettings` where `user`=%s and `doctype`=%s ``; nilai = `data` atau `"{}"`
   bila tidak ada baris/kosong. Bila `for_update=False`: `update_user_settings(doctype, data, True)` →
   `hset(key, json.dumps(json.loads(data)))`. **Yang dikembalikan pada panggilan pertama ini adalah string mentah
   dari DB**, bukan hasil `json.dumps` ulang.
3. Return `user_settings or "{}"` (selalu string).

`save(doctype: str, user_settings: str)`:

1. `user_settings = json.loads(user_settings or "{}")`.
2. `update_user_settings(doctype, user_settings)`: `current = json.loads(get_user_settings(doctype,
   for_update=True))` (miss → baca DB, **tidak** menulis cache); bila `current` string → `{}`;
   `current.update(user_settings)` (merge **dangkal**: key top-level diganti utuh, key baru di akhir, key lama tetap
   di posisinya); `hset(key, json.dumps(current))`.
3. Return `user_settings` yang di-parse (input, bukan hasil merge) → `{"message": <input>}`.

`get(doctype)` → `{"message": get_user_settings(doctype)}` (string).

Format string tersimpan = Python `json.dumps` default: separator `", "` dan `": "`, `ensure_ascii=True` (non-ASCII
jadi `\uXXXX`) [format separator: oracle; ensure_ascii: source]. Contoh nyata:
`{"updated_on": "Mon Dec 07 2026 09:21:15 GMT+0700", "last_view": "List", "List": {"filters": [], "sort_by":
"creation", "sort_order": "desc"}}`.

Persistensi: hanya Redis. `sync_user_settings` (job `hourly_maintenance`, juga dipanggil `rename_doc`) menulis
semua entri ke `__UserSettings` dengan `INSERT ... ON DUPLICATE KEY UPDATE`. Saat ini `__UserSettings` di oracle
**kosong** sementara Redis berisi `KT Simple::Administrator`, `List Filter::Administrator`,
`KT Simple::user_perm@example.com` [oracle].

Desk [source JS]: `with_doctype` melakukan `JSON.parse(r.user_settings)` (string wajib, bukan objek) lalu menimpa
`updated_on` dengan `moment().toString()`. `user_settings.save(doctype, key, value)` hanya memanggil server bila
hasil deep-merge berbeda, dengan `type: "QUERY"` dan body form-urlencoded (`doctype`, `user_settings` = JSON
string); callback menyimpan `r.message`.

### 2.7 `get_list_settings`

`get_list_settings(doctype)` [source]: `frappe.get_cached_doc("List View Settings", doctype)` (cache Redis
`document_cache::List View Settings::<dt>` 1 jam). `DoesNotExistError` → `frappe.clear_messages()` → return `None`
→ `handle()` tidak men-set `message`, `build_response` menghapus `docs` kosong → body `{}` [oracle]. Bila ada,
dokumen di-encode via `__json__` = `as_dict(no_nulls=True)` (List View Settings: autoname Prompt, name = nama
doctype; field `disable_count, disable_sidebar_stats, disable_auto_refresh, fields (Code), disable_comment_count,
allow_edit, disable_automatic_recency_filters, disable_scrolling, show_tags`). Desk: `this.list_view_settings =
doc.message || {}`. `tabList View Settings` di oracle kosong [oracle].

## 3. Contoh request/response nyata dari oracle

Ditangkap 7 Des 2026 dengan `curl` ke `http://127.0.0.1:8020`, `Host: oracle.localhost`, cookie hasil login
Administrator. Header nginx yang tidak relevan (`Server`, `Date`, `Connection`, `X-Frame-Options`,
`Strict-Transport-Security`, `X-Content-Type-Options`, `X-XSS-Protection`, `Referrer-Policy`) tidak ditulis.
`Vary: Accept-Encoding` ditambahkan nginx untuk body yang bisa dikompres, bukan oleh Frappe.

### 3.1 `getdoctype` KT Simple

```http
GET /api/method/frappe.desk.form.load.getdoctype?doctype=KT%20Simple&with_parent=1&_=1 HTTP/1.1
Host: oracle.localhost
Accept: application/json
Cookie: sid=<SID>
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 14873
Vary: Accept-Encoding
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 05:49:18 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
```

Body dipotong (satu DocField dan satu DocPerm utuh; body lengkap di bagian `<details>` bawah):

```json
{"docs":[{"doctype":"DocType","name":"KT Simple","creation":"2026-12-07 00:00:00","modified":"2026-12-07 00:00:00",
"modified_by":"Administrator","owner":"Administrator","docstatus":0,"idx":0,"search_fields":"title,status",
"issingle":0,"is_virtual":0,"is_tree":0,"istable":0,"editable_grid":0,"track_changes":1,"module":"Karat Fixtures",
"autoname":"hash","naming_rule":"Random","title_field":"title","sort_field":"creation","sort_order":"DESC",
"read_only":0,"in_create":0,"allow_copy":0,"allow_rename":0,"allow_import":0,"hide_toolbar":0,"track_seen":0,
"max_attachments":0,"engine":"InnoDB","is_submittable":0,"show_name_in_global_search":0,"custom":0,"beta":0,
"has_web_view":0,"allow_guest_to_view":0,"email_append_to":0,"show_title_field_in_link":0,
"migration_hash":"b0fc339d3747749f23dfc495d7f092b4","translated_doctype":0,"protect_attached_files":0,
"is_calendar_and_gantt":0,"quick_entry":0,"grid_page_length":0,"rows_threshold_for_grid_search":0,
"allow_bulk_edit":0,"track_views":0,"deprecated":0,"queue_in_background":0,"allow_events_in_timeline":0,
"allow_auto_repeat":0,"make_attachments_public":0,"enable_upload_first_workflow":0,"link_display_mode":"Search",
"show_image_in_link":0,"force_re_route_to_default_view":0,"show_preview_popup":0,"index_web_pages_for_search":0,
"row_format":"Dynamic",
"fields":[{"doctype":"DocField","name":"rd2o8ibcef","creation":"2026-12-07 00:00:00",
"modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,
"parent":"KT Simple","parentfield":"fields","parenttype":"DocType","idx":5,"fieldname":"status","label":"Status",
"fieldtype":"Select","options":"Open\nClosed","search_index":0,"show_dashboard":0,"hidden":0,"set_only_once":0,
"allow_in_quick_entry":0,"print_hide":0,"report_hide":0,"reqd":0,"bold":0,"in_global_search":0,"collapsible":0,
"unique":0,"no_copy":0,"allow_on_submit":0,"show_preview_popup":0,"permlevel":0,"ignore_user_permissions":0,
"columns":0,"default":"Open","in_list_view":0,"fetch_if_empty":0,"in_filter":0,"remember_last_selected_value":0,
"ignore_xss_filter":0,"print_hide_if_no_value":0,"allow_bulk_edit":0,"in_standard_filter":1,"in_preview":0,
"read_only":0,"length":0,"translatable":0,"hide_border":0,"hide_days":0,"hide_seconds":0,"non_negative":0,
"is_virtual":0,"not_nullable":0,"mask":0,"sort_options":0,"show_on_timeline":0,"in_import_template":0,"sticky":0,
"make_attachment_public":0,"show_description_on_click":0}, "... 9 field lain ..."],
"permissions":[{"doctype":"DocPerm","name":"rd21aa72eu","creation":"2026-12-07 00:00:00",
"modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,
"parent":"KT Simple","parentfield":"permissions","parenttype":"DocType","idx":1,"permlevel":0,
"role":"System Manager","read":1,"write":1,"create":1,"submit":0,"cancel":0,"delete":1,"amend":0,"report":1,
"export":1,"import":0,"share":1,"print":1,"email":1,"if_owner":0,"select":0,"mask":0,"impersonate":0},
"... 3 perm lain ..."],
"is_large_table":false,"__custom_js":"\n\n//# sourceURL=kt_simple__custom_js",
"__custom_list_js":"\n\n//# sourceURL=kt_simple__custom_list_js","__assets_loaded":true,"actions":[],"links":[],
"states":[],"__js":null,"__css":null,"__list_js":null,"__kanban_js":null,"__calendar_js":null,"__print_formats":[],
"__workflow_docs":[],"__form_grid_templates":null,"__listview_template":null,"__tree_js":null,
"__dashboard":{"transactions":[],"non_standard_fieldnames":{},"internal_links":{}},"__kanban_column_fields":[],
"__templates":null,"masked_fields":[]}],
"user_settings":"{\"updated_on\": \"Mon Dec 07 2026 09:21:15 GMT+0700\", \"last_view\": \"List\", \"List\": {\"filters\": [], \"sort_by\": \"creation\", \"sort_order\": \"desc\"}}"}
```

Urutan `fields` (nama, fieldtype, `idx`): `title` Data 1, `qty` Int 2, `rate` Currency 3, `amount` Currency 4
(`read_only:1`), `status` Select 5, `posting_date` Date 6, `user` Link→User 7, `column_break_1` Column Break 8,
`notes` Text Editor 9, `secret_note` Data 10 (`permlevel:1`). `permissions`: System Manager pl0, System Manager pl1
(read, write), KT User pl0, KT User pl1 (read).

Pada sesi bersih (Redis kosong, HAR `e2e/har/desk-flow.har` request #115) `user_settings` bernilai `"{}"`.
Tanpa `with_parent` respons KT Simple identik [oracle].

<details>
<summary>Body lengkap respons 3.1 (14873 byte, apa adanya)</summary>

```json
{"docs":[{"doctype":"DocType","name":"KT Simple","creation":"2026-12-07 00:00:00","modified":"2026-12-07 00:00:00","modified_by":"Administrator","owner":"Administrator","docstatus":0,"idx":0,"search_fields":"title,status","issingle":0,"is_virtual":0,"is_tree":0,"istable":0,"editable_grid":0,"track_changes":1,"module":"Karat Fixtures","autoname":"hash","naming_rule":"Random","title_field":"title","sort_field":"creation","sort_order":"DESC","read_only":0,"in_create":0,"allow_copy":0,"allow_rename":0,"allow_import":0,"hide_toolbar":0,"track_seen":0,"max_attachments":0,"engine":"InnoDB","is_submittable":0,"show_name_in_global_search":0,"custom":0,"beta":0,"has_web_view":0,"allow_guest_to_view":0,"email_append_to":0,"show_title_field_in_link":0,"migration_hash":"b0fc339d3747749f23dfc495d7f092b4","translated_doctype":0,"protect_attached_files":0,"is_calendar_and_gantt":0,"quick_entry":0,"grid_page_length":0,"rows_threshold_for_grid_search":0,"allow_bulk_edit":0,"track_views":0,"deprecated":0,"queue_in_background":0,"allow_events_in_timeline":0,"allow_auto_repeat":0,"make_attachments_public":0,"enable_upload_first_workflow":0,"link_display_mode":"Search","show_image_in_link":0,"force_re_route_to_default_view":0,"show_preview_popup":0,"index_web_pages_for_search":0,"row_format":"Dynamic","fields":[{"doctype":"DocField","name":"rd288apio2","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"fields","parenttype":"DocType","idx":1,"fieldname":"title","label":"Title","fieldtype":"Data","search_index":0,"show_dashboard":0,"hidden":0,"set_only_once":0,"allow_in_quick_entry":0,"print_hide":0,"report_hide":0,"reqd":1,"bold":0,"in_global_search":0,"collapsible":0,"unique":0,"no_copy":0,"allow_on_submit":0,"show_preview_popup":0,"permlevel":0,"ignore_user_permissions":0,"columns":0,"in_list_view":1,"fetch_if_empty":0,"in_filter":0,"remember_last_selected_value":0,"ignore_xss_filter":0,"print_hide_if_no_value":0,"allow_bulk_edit":0,"in_standard_filter":1,"in_preview":0,"read_only":0,"length":0,"translatable":0,"hide_border":0,"hide_days":0,"hide_seconds":0,"non_negative":0,"is_virtual":0,"not_nullable":0,"mask":0,"sort_options":0,"show_on_timeline":0,"in_import_template":0,"sticky":0,"make_attachment_public":0,"show_description_on_click":0},{"doctype":"DocField","name":"rd2qjuijg3","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"fields","parenttype":"DocType","idx":2,"fieldname":"qty","label":"Qty","fieldtype":"Int","search_index":0,"show_dashboard":0,"hidden":0,"set_only_once":0,"allow_in_quick_entry":0,"print_hide":0,"report_hide":0,"reqd":0,"bold":0,"in_global_search":0,"collapsible":0,"unique":0,"no_copy":0,"allow_on_submit":0,"show_preview_popup":0,"permlevel":0,"ignore_user_permissions":0,"columns":0,"in_list_view":1,"fetch_if_empty":0,"in_filter":0,"remember_last_selected_value":0,"ignore_xss_filter":0,"print_hide_if_no_value":0,"allow_bulk_edit":0,"in_standard_filter":0,"in_preview":0,"read_only":0,"length":0,"translatable":0,"hide_border":0,"hide_days":0,"hide_seconds":0,"non_negative":0,"is_virtual":0,"not_nullable":0,"mask":0,"sort_options":0,"show_on_timeline":0,"in_import_template":0,"sticky":0,"make_attachment_public":0,"show_description_on_click":0},{"doctype":"DocField","name":"rd2cu4aoc2","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"fields","parenttype":"DocType","idx":3,"fieldname":"rate","label":"Rate","fieldtype":"Currency","search_index":0,"show_dashboard":0,"hidden":0,"set_only_once":0,"allow_in_quick_entry":0,"print_hide":0,"report_hide":0,"reqd":0,"bold":0,"in_global_search":0,"collapsible":0,"unique":0,"no_copy":0,"allow_on_submit":0,"show_preview_popup":0,"permlevel":0,"ignore_user_permissions":0,"columns":0,"in_list_view":1,"fetch_if_empty":0,"in_filter":0,"remember_last_selected_value":0,"ignore_xss_filter":0,"print_hide_if_no_value":0,"allow_bulk_edit":0,"in_standard_filter":0,"in_preview":0,"read_only":0,"length":0,"translatable":0,"hide_border":0,"hide_days":0,"hide_seconds":0,"non_negative":0,"is_virtual":0,"not_nullable":0,"mask":0,"sort_options":0,"show_on_timeline":0,"in_import_template":0,"sticky":0,"make_attachment_public":0,"show_description_on_click":0},{"doctype":"DocField","name":"rd2r3pgav8","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"fields","parenttype":"DocType","idx":4,"fieldname":"amount","label":"Amount","fieldtype":"Currency","search_index":0,"show_dashboard":0,"hidden":0,"set_only_once":0,"allow_in_quick_entry":0,"print_hide":0,"report_hide":0,"reqd":0,"bold":0,"in_global_search":0,"collapsible":0,"unique":0,"no_copy":0,"allow_on_submit":0,"show_preview_popup":0,"permlevel":0,"ignore_user_permissions":0,"columns":0,"in_list_view":0,"fetch_if_empty":0,"in_filter":0,"remember_last_selected_value":0,"ignore_xss_filter":0,"print_hide_if_no_value":0,"allow_bulk_edit":0,"in_standard_filter":0,"in_preview":0,"read_only":1,"length":0,"translatable":0,"hide_border":0,"hide_days":0,"hide_seconds":0,"non_negative":0,"is_virtual":0,"not_nullable":0,"mask":0,"sort_options":0,"show_on_timeline":0,"in_import_template":0,"sticky":0,"make_attachment_public":0,"show_description_on_click":0},{"doctype":"DocField","name":"rd2o8ibcef","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"fields","parenttype":"DocType","idx":5,"fieldname":"status","label":"Status","fieldtype":"Select","options":"Open\nClosed","search_index":0,"show_dashboard":0,"hidden":0,"set_only_once":0,"allow_in_quick_entry":0,"print_hide":0,"report_hide":0,"reqd":0,"bold":0,"in_global_search":0,"collapsible":0,"unique":0,"no_copy":0,"allow_on_submit":0,"show_preview_popup":0,"permlevel":0,"ignore_user_permissions":0,"columns":0,"default":"Open","in_list_view":0,"fetch_if_empty":0,"in_filter":0,"remember_last_selected_value":0,"ignore_xss_filter":0,"print_hide_if_no_value":0,"allow_bulk_edit":0,"in_standard_filter":1,"in_preview":0,"read_only":0,"length":0,"translatable":0,"hide_border":0,"hide_days":0,"hide_seconds":0,"non_negative":0,"is_virtual":0,"not_nullable":0,"mask":0,"sort_options":0,"show_on_timeline":0,"in_import_template":0,"sticky":0,"make_attachment_public":0,"show_description_on_click":0},{"doctype":"DocField","name":"rd2djgkih6","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"fields","parenttype":"DocType","idx":6,"fieldname":"posting_date","label":"Posting Date","fieldtype":"Date","search_index":0,"show_dashboard":0,"hidden":0,"set_only_once":0,"allow_in_quick_entry":0,"print_hide":0,"report_hide":0,"reqd":0,"bold":0,"in_global_search":0,"collapsible":0,"unique":0,"no_copy":0,"allow_on_submit":0,"show_preview_popup":0,"permlevel":0,"ignore_user_permissions":0,"columns":0,"in_list_view":0,"fetch_if_empty":0,"in_filter":0,"remember_last_selected_value":0,"ignore_xss_filter":0,"print_hide_if_no_value":0,"allow_bulk_edit":0,"in_standard_filter":0,"in_preview":0,"read_only":0,"length":0,"translatable":0,"hide_border":0,"hide_days":0,"hide_seconds":0,"non_negative":0,"is_virtual":0,"not_nullable":0,"mask":0,"sort_options":0,"show_on_timeline":0,"in_import_template":0,"sticky":0,"make_attachment_public":0,"show_description_on_click":0},{"doctype":"DocField","name":"rd2vpal9pn","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"fields","parenttype":"DocType","idx":7,"fieldname":"user","label":"User","fieldtype":"Link","options":"User","search_index":0,"show_dashboard":0,"hidden":0,"set_only_once":0,"allow_in_quick_entry":0,"print_hide":0,"report_hide":0,"reqd":0,"bold":0,"in_global_search":0,"collapsible":0,"unique":0,"no_copy":0,"allow_on_submit":0,"show_preview_popup":0,"permlevel":0,"ignore_user_permissions":0,"columns":0,"in_list_view":0,"fetch_if_empty":0,"in_filter":0,"remember_last_selected_value":0,"ignore_xss_filter":0,"print_hide_if_no_value":0,"allow_bulk_edit":0,"in_standard_filter":0,"in_preview":0,"read_only":0,"length":0,"translatable":0,"hide_border":0,"hide_days":0,"hide_seconds":0,"non_negative":0,"is_virtual":0,"not_nullable":0,"mask":0,"sort_options":0,"show_on_timeline":0,"in_import_template":0,"sticky":0,"make_attachment_public":0,"show_description_on_click":0},{"doctype":"DocField","name":"rd2g5khpla","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"fields","parenttype":"DocType","idx":8,"fieldname":"column_break_1","label":"Column Break 1","fieldtype":"Column Break","search_index":0,"show_dashboard":0,"hidden":0,"set_only_once":0,"allow_in_quick_entry":0,"print_hide":0,"report_hide":0,"reqd":0,"bold":0,"in_global_search":0,"collapsible":0,"unique":0,"no_copy":0,"allow_on_submit":0,"show_preview_popup":0,"permlevel":0,"ignore_user_permissions":0,"columns":0,"in_list_view":0,"fetch_if_empty":0,"in_filter":0,"remember_last_selected_value":0,"ignore_xss_filter":0,"print_hide_if_no_value":0,"allow_bulk_edit":0,"in_standard_filter":0,"in_preview":0,"read_only":0,"length":0,"translatable":0,"hide_border":0,"hide_days":0,"hide_seconds":0,"non_negative":0,"is_virtual":0,"not_nullable":0,"mask":0,"sort_options":0,"show_on_timeline":0,"in_import_template":0,"sticky":0,"make_attachment_public":0,"show_description_on_click":0},{"doctype":"DocField","name":"rd2qqfjm7v","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"fields","parenttype":"DocType","idx":9,"fieldname":"notes","label":"Notes","fieldtype":"Text Editor","search_index":0,"show_dashboard":0,"hidden":0,"set_only_once":0,"allow_in_quick_entry":0,"print_hide":0,"report_hide":0,"reqd":0,"bold":0,"in_global_search":0,"collapsible":0,"unique":0,"no_copy":0,"allow_on_submit":0,"show_preview_popup":0,"permlevel":0,"ignore_user_permissions":0,"columns":0,"in_list_view":0,"fetch_if_empty":0,"in_filter":0,"remember_last_selected_value":0,"ignore_xss_filter":0,"print_hide_if_no_value":0,"allow_bulk_edit":0,"in_standard_filter":0,"in_preview":0,"read_only":0,"length":0,"translatable":0,"hide_border":0,"hide_days":0,"hide_seconds":0,"non_negative":0,"is_virtual":0,"not_nullable":0,"mask":0,"sort_options":0,"show_on_timeline":0,"in_import_template":0,"sticky":0,"make_attachment_public":0,"show_description_on_click":0},{"doctype":"DocField","name":"rd28s624sn","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"fields","parenttype":"DocType","idx":10,"fieldname":"secret_note","label":"Secret Note","fieldtype":"Data","search_index":0,"show_dashboard":0,"hidden":0,"set_only_once":0,"allow_in_quick_entry":0,"print_hide":0,"report_hide":0,"reqd":0,"bold":0,"in_global_search":0,"collapsible":0,"unique":0,"no_copy":0,"allow_on_submit":0,"show_preview_popup":0,"permlevel":1,"ignore_user_permissions":0,"columns":0,"in_list_view":0,"fetch_if_empty":0,"in_filter":0,"remember_last_selected_value":0,"ignore_xss_filter":0,"print_hide_if_no_value":0,"allow_bulk_edit":0,"in_standard_filter":0,"in_preview":0,"read_only":0,"length":0,"translatable":0,"hide_border":0,"hide_days":0,"hide_seconds":0,"non_negative":0,"is_virtual":0,"not_nullable":0,"mask":0,"sort_options":0,"show_on_timeline":0,"in_import_template":0,"sticky":0,"make_attachment_public":0,"show_description_on_click":0}],"permissions":[{"doctype":"DocPerm","name":"rd21aa72eu","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"permissions","parenttype":"DocType","idx":1,"permlevel":0,"role":"System Manager","read":1,"write":1,"create":1,"submit":0,"cancel":0,"delete":1,"amend":0,"report":1,"export":1,"import":0,"share":1,"print":1,"email":1,"if_owner":0,"select":0,"mask":0,"impersonate":0},{"doctype":"DocPerm","name":"rd2e0fonkk","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"permissions","parenttype":"DocType","idx":2,"permlevel":1,"role":"System Manager","read":1,"write":1,"create":0,"submit":0,"cancel":0,"delete":0,"amend":0,"report":0,"export":0,"import":0,"share":0,"print":0,"email":0,"if_owner":0,"select":0,"mask":0,"impersonate":0},{"doctype":"DocPerm","name":"rd2a81m1t7","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"permissions","parenttype":"DocType","idx":3,"permlevel":0,"role":"KT User","read":1,"write":1,"create":1,"submit":0,"cancel":0,"delete":1,"amend":0,"report":1,"export":1,"import":0,"share":1,"print":1,"email":1,"if_owner":0,"select":0,"mask":0,"impersonate":0},{"doctype":"DocPerm","name":"rd2suas174","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756","modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple","parentfield":"permissions","parenttype":"DocType","idx":4,"permlevel":1,"role":"KT User","read":1,"write":0,"create":0,"submit":0,"cancel":0,"delete":0,"amend":0,"report":0,"export":0,"import":0,"share":0,"print":0,"email":0,"if_owner":0,"select":0,"mask":0,"impersonate":0}],"is_large_table":false,"__custom_js":"\n\n//# sourceURL=kt_simple__custom_js","__custom_list_js":"\n\n//# sourceURL=kt_simple__custom_list_js","__assets_loaded":true,"actions":[],"links":[],"states":[],"__js":null,"__css":null,"__list_js":null,"__kanban_js":null,"__calendar_js":null,"__print_formats":[],"__workflow_docs":[],"__form_grid_templates":null,"__listview_template":null,"__tree_js":null,"__dashboard":{"transactions":[],"non_standard_fieldnames":{},"internal_links":{}},"__kanban_column_fields":[],"__templates":null,"masked_fields":[]}],"user_settings":"{\"updated_on\": \"Mon Dec 07 2026 09:21:15 GMT+0700\", \"last_view\": \"List\", \"List\": {\"filters\": [], \"sort_by\": \"creation\", \"sort_order\": \"desc\"}}"}
```

</details>

### 3.2 `get_list_settings`

```http
GET /api/method/frappe.desk.listview.get_list_settings?doctype=KT%20Simple&_=1 HTTP/1.1
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 2
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 05:55:22 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax

{}
```

### 3.3 `user_settings.get`

```http
GET /api/method/frappe.model.utils.user_settings.get?doctype=KT%20Simple HTTP/1.1
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 176
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 05:55:22 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax

{"message":"{\"updated_on\": \"Mon Dec 07 2026 09:21:15 GMT+0700\", \"last_view\": \"List\", \"List\": {\"filters\": [], \"sort_by\": \"creation\", \"sort_order\": \"desc\"}}"}
```

### 3.4 `user_settings.save` (method QUERY)

Dikirim **tanpa** `X-Frappe-CSRF-Token` untuk membuktikan QUERY tidak dicek CSRF. Nilainya sama dengan yang sudah
tersimpan, jadi state tidak berubah (dicek ulang dengan `get`: string identik dengan 3.3).

```http
QUERY /api/method/frappe.model.utils.user_settings.save HTTP/1.1
Host: oracle.localhost
Accept: application/json
Content-Type: application/x-www-form-urlencoded; charset=UTF-8
Cookie: sid=<SID>

doctype=KT+Simple&user_settings=%7B%22last_view%22%3A%22List%22%7D
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 32
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 05:55:28 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax

{"message":{"last_view":"List"}}
```

Dari HAR (sesi Desk asli, request #127 dan #128), dua save berturut-turut di list view:

```text
doctype=KT+Simple&user_settings={"updated_on":"Mon Dec 07 2026 09:21:15 GMT+0700","last_view":"List"}
→ {"message":{"updated_on":"Mon Dec 07 2026 09:21:15 GMT+0700","last_view":"List"}}
doctype=KT+Simple&user_settings={"updated_on":"Mon Dec 07 2026 09:21:15 GMT+0700","List":{"filters":[],"sort_by":"creation","sort_order":"desc"}}
→ {"message":{"updated_on":"Mon Dec 07 2026 09:21:15 GMT+0700","List":{"filters":[],"sort_by":"creation","sort_order":"desc"}}}
```

Hasil merge di Redis = string pada 3.3 (key `last_view` tetap di posisi kedua, `List` ditambahkan di akhir).

### 3.5 Kasus error `getdoctype` [oracle]

| Request | Status | Body (inti) |
| --- | --- | --- |
| `doctype=KT%20Nope&with_parent=1` | 404 | `{"exc_type":"DoesNotExistError","_server_messages":"[\"{\\\"message\\\":\\\"DocType KT Nope not found\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<id>\\\"}\"]"}` (tanpa `exc`) |
| `doctype=KT%20Simple&with_parent=abc` | 417 | `exc_type: "FrappeTypeError"`, `exception: "frappe.exceptions.FrappeTypeError: Argument 'with_parent' in 'frappe.desk.form.load.getdoctype' should be of type 'int \| bool' but got 'str' instead."` |
| `with_parent=1` (tanpa doctype) | 500 | `exc_type: "TypeError"`, `exception: "TypeError: getdoctype() missing 1 required positional argument: 'doctype'"` |
| Tanpa cookie (Guest) | 403 | `exc_type: "PermissionError"`, title `Method Not Allowed`, plus `WWW-Authenticate: Bearer resource_metadata=...` dan cookie Guest (`system_user=no`, `full_name=Guest`, `user_id=Guest`, `user_lang=en`) |

### 3.6 `frappe.get_meta("KT Simple").as_dict()` via `bench console` [oracle]

- `as_dict()` (`no_nulls=False`): 97 key, termasuk 32 kolom tabDocType bernilai `null` (daftar di 2.4) dan tiap
  DocField berisi 77 key (field `title`: 20 di antaranya `null`, termasuk `options` dan `default`). Tidak ada key
  aset.
- `as_dict(no_nulls=True)`: identik dengan `docs[0]` respons 3.1 kecuali 17 key yang hanya ada di `FormMeta`
  (15 ASSET_KEYS + `__assets_loaded` + `masked_fields`). Array `fields` dan `permissions` sama persis.
- `Meta.__dict__` berisi juga `flags`, `dont_update_if_missing`, `_fields`, `_table_fields`,
  `_non_computed_table_fields`, `_table_doctypes`, `_non_computed_table_doctypes`, `_valid_columns`: semuanya tidak
  diserialisasi.

## 4. Query DB yang terlibat

Urutan nyata saat cache meta dan form meta kosong (trace `bench console` pada `FormMeta("KT Simple",
cached=False)`, diverifikasi [oracle]):

| # | SQL | Sumber |
| --- | --- | --- |
| 1 | `` SELECT * FROM `tabDocType` WHERE `name`=? ORDER BY `creation` DESC LIMIT 1 `` | `Document.load_from_db` |
| 2 | `` SELECT * FROM `tabDocField` WHERE `parent`=? AND `parenttype`='DocType' AND `parentfield`='fields' ORDER BY `idx` ASC `` | `load_children_from_db` |
| 3 | idem `tabDocPerm`, `parentfield`='permissions' | |
| 4 | idem `tabDocType Action`, 'actions' | |
| 5 | idem `tabDocType Link`, 'links' | |
| 6 | idem `tabDocType State`, 'states' | |
| 7 | `` SELECT * FROM `tabCustom Field` WHERE `dt`=? ORDER BY `idx` DESC `` | `add_custom_fields` |
| 8 | `` SELECT * FROM `tabProperty Setter` WHERE `doc_type`=? ORDER BY `creation` DESC `` | `apply_property_setters` |
| 9 | `` SELECT * FROM `tabCustom DocPerm` WHERE `parent`=? ORDER BY `creation` ASC `` | `set_custom_permissions` |
| 10 | `` SELECT * FROM `tabDocType Link` WHERE `parent`=? AND `custom`=1 ORDER BY `creation` DESC `` | `add_custom_links_and_actions` |
| 11 | idem `tabDocType Action` | |
| 12 | idem `tabDocType State` | |
| 13 | `select table_rows from information_schema.tables where table_name = 'tabKT Simple' and table_schema = <db>` | `estimate_count` (cache 1 jam) |
| 14 | `` SELECT `name`,`script`,`view` FROM `tabClient Script` WHERE `dt`=? AND `enabled`=1 ORDER BY `creation` ASC `` | `add_custom_script` |
| 15 | `` select * FROM `tabPrint Format` WHERE doc_type=? AND docstatus<2 and disabled=0 `` | `load_print_formats` |
| 16 | `` SELECT `parent`,`role` FROM `tabHas Role` WHERE `parenttype`='Print Format' AND (IFNULL(`parent`,'') IN ('') OR IFNULL(`parent`,'') IS NULL) ORDER BY `creation` DESC `` | `load_print_formats` (list kosong tetap di-query) |
| 17 | `` SELECT `perm_type`,`doc_type` FROM `tabPermission Type` ORDER BY `perm_type` ASC `` | mesin permission `get_list` |
| 18 | `` SELECT `field_name` FROM `tabKanban Board` WHERE `reference_doctype`=? ORDER BY `creation` DESC `` | `load_kanban_column_fields` |

Tidak muncul di trace karena tercache: `table_exists` (daftar tabel), `get_system_settings("country")`,
`get_workflow_name` (Redis hash `workflow`), `is_table`. Query saat miss [source]:
`SELECT name FROM tabDocType WHERE istable=1` (`is_table`), `SELECT name FROM tabWorkflow WHERE document_type=? AND
is_active=1 ORDER BY creation DESC LIMIT 1` (bentuk dari `get_value` default), `SELECT parent FROM tabDocField WHERE
fieldtype IN ('Table','Table MultiSelect') AND options=? ORDER BY creation DESC LIMIT 1` (`get_parent_dt`).

User settings: `` select data from `__UserSettings` where `user`=? and `doctype`=? `` (miss cache);
sync: `` INSERT INTO `__UserSettings`(`user`, `doctype`, `data`) VALUES (?,?,?) ON DUPLICATE key UPDATE `data`=? ``.
List settings: `` SELECT * FROM `tabList View Settings` WHERE `name`=? ... `` (jalur `Document.load_from_db` non-DocType:
raw SQL `` SELECT * FROM `tabList View Settings` WHERE `name` = %s ``) [source].

Skema tabel [oracle, `information_schema`, urutan kolom = urutan ordinal]:

- `tabDocType` (90 kolom): `name` PK varchar(255); `creation`, `modified` datetime(6); `modified_by`, `owner`;
  `docstatus` tinyint 0; `idx` int 0; `search_fields`; `issingle`, `is_virtual`, `is_tree`, `istable`,
  `editable_grid`(def 1), `track_changes`; `module`, `restrict_to_domain`, `app`, `autoname`, `naming_rule`
  varchar(64), `title_field`, `image_field`, `timeline_field`, `sort_field`(def 'creation'), `sort_order`(def
  'DESC'), `description` text, `colour`, `read_only`, `in_create`, `menu_index` int NULL, `parent_node`,
  `smallicon`, `allow_copy`, `allow_rename`(def 1), `allow_import`, `hide_toolbar`, `track_seen`,
  `max_attachments` int, `print_outline`, `document_type`, `icon`, `color`, `tag_fields`, `subject`,
  `_last_update` varchar(32), `engine`(def 'InnoDB'), `default_print_format`, `is_submittable`,
  `show_name_in_global_search`, `_user_tags` text, `custom`, `beta`, `has_web_view`, `allow_guest_to_view`, `route`,
  `is_published_field`, `website_search_field`, `email_append_to`, `subject_field`, `sender_field`,
  `show_title_field_in_link`, `migration_hash`, `translated_doctype`, `protect_attached_files`,
  `is_calendar_and_gantt`, `quick_entry`, `grid_page_length` int(def 50), `rows_threshold_for_grid_search` int(def
  20), `allow_bulk_edit`(def 1), `track_views`, `deprecated`, `queue_in_background`, `nsm_parent_field`,
  `documentation`, `allow_events_in_timeline`, `allow_auto_repeat`, `make_attachments_public`,
  `enable_upload_first_workflow`, `link_display_mode`(def 'Search'), `show_image_in_link`, `default_view`,
  `force_re_route_to_default_view`, `show_preview_popup`, `default_email_template`, `sender_name_field`,
  `recipient_account_field`, `index_web_pages_for_search`(def 1), `row_format`(def 'Dynamic'), `_comments`,
  `_assign`, `_liked_by` text. Tidak ada kolom `field_order`.
- `tabDocField` (76): `name, creation, modified, modified_by, owner, docstatus, parent, parentfield, parenttype, idx,
  fieldname, label, oldfieldname, fieldtype(def 'Data'), oldfieldtype, options text, search_index, show_dashboard,
  hidden, set_only_once, allow_in_quick_entry, print_hide, report_hide, reqd, bold, in_global_search, collapsible,
  unique, no_copy, allow_on_submit, show_preview_popup, trigger, collapsible_depends_on, mandatory_depends_on,
  read_only_depends_on, depends_on (longtext), permlevel int, ignore_user_permissions, width, print_width, columns
  int, default text, description text, in_list_view, fetch_if_empty, in_filter, remember_last_selected_value,
  ignore_xss_filter, print_hide_if_no_value, allow_bulk_edit, in_standard_filter, in_preview, read_only, precision,
  max_height, length int, translatable, hide_border, hide_days, hide_seconds, non_negative, is_virtual,
  not_nullable, mask, sort_options, link_filters longtext, fetch_from text, button_color, show_on_timeline,
  in_import_template, sticky, make_attachment_public, alignment, documentation_url, placeholder,
  show_description_on_click`. Semua Check `tinyint(4) NOT NULL DEFAULT 0`.
- `tabDocPerm` (30): `name … idx` (child), `permlevel int NULL def 0`, `role`, `match`, `read`(1), `write`(1),
  `create`(1), `submit`, `cancel`, `delete`(1), `amend`, `report`(1), `export`(1), `import`, `share`(1),
  `print`(1), `email`(1), `if_owner`, `select`, `mask`, `impersonate`. (`impersonate` juga Custom Field
  `DocPerm-impersonate`, is_system_generated.)
- `tabCustom DocPerm`: bukan child berformat lengkap (punya `parent` tapi tanpa `parentfield/parenttype`),
  urutan kolom beda dari DocPerm (`idx, parent, role, if_owner, permlevel, select, read(1), write(0), create(0),
  delete(0), ..., export(1), ..., _user_tags, _comments, _assign, _liked_by, impersonate`).
- `tabCustom Field`: `name, creation, modified, modified_by, owner, docstatus, idx, is_system_generated, dt, module,
  label, placeholder, fieldname, insert_after, length, link_filters, fieldtype, button_color, precision,
  hide_seconds, hide_days, options, sort_options, fetch_from, fetch_if_empty, collapsible, collapsible_depends_on,
  default, depends_on, mandatory_depends_on, read_only_depends_on, non_negative, reqd, unique, is_virtual,
  read_only, mask, ignore_user_permissions, hidden, print_hide, print_hide_if_no_value, print_width, alignment,
  no_copy, set_only_once, remember_last_selected_value, allow_on_submit, in_list_view, in_standard_filter,
  in_global_search, in_preview, bold, report_hide, in_import_template, search_index, allow_in_quick_entry,
  allow_bulk_edit, ignore_xss_filter, translatable, hide_border, show_dashboard, description, permlevel, width,
  columns, _user_tags, _comments, _assign, _liked_by`.
- `tabProperty Setter`: `name … idx, is_system_generated, doctype_or_field, doc_type, field_name, row_name, module,
  property, property_type, value text, default_value, _user_tags, _comments, _assign, _liked_by`.
- `tabDocType Action`: child + `label, group, action_type, action text, hidden, custom`.
- `tabDocType Link`: child + `group, link_doctype, link_fieldname, parent_doctype, table_fieldname, hidden,
  is_child_table, custom`.
- `tabDocType State`: `name … docstatus, idx, title, color(def 'Blue'), custom, parent, parentfield, parenttype`
  (kolom `parent*` di **akhir**, beda dari child lain).
- `__UserSettings`: `user varchar(180)`, `doctype varchar(180)` (PK gabungan), `data text NULL`.

Isi untuk KT Simple [oracle]: 10 DocField, 4 DocPerm, 0 Action/Link/State, 0 Custom Field, 0 Property Setter,
0 Custom DocPerm, 0 Client Script, 0 Print Format, 0 Kanban Board, 0 Workflow. Seluruh site: 3 Custom Field
(`DocPerm-impersonate`, `Custom DocPerm-impersonate`, `DocShare-impersonate`), 0 Property Setter, 0 List View
Settings, `__UserSettings` kosong.

## 5. Kebutuhan M1

Endpoint dan meta yang dipakai alur slice (dari HAR):

- `/desk` (boot): `get_meta_bundle("Page")` → meta **Page** (dengan `__js` isi `page.js`) dan child **Has Role**
  di `frappe.boot.docs` (`boot.py` 91). Jadi loader meta dan `FormMeta` dipakai juga oleh topik boot.
- `/desk/kt-simple`: `getdoctype(KT Simple)`, `get_list_settings(KT Simple)`, dua kali `user_settings.save` (QUERY).
- `/desk/kt-simple/new` dan `/desk/karat-fixtures/kt-simple/<name>`: `getdoctype(KT Simple)` (tiap navigasi penuh
  memuat ulang `locals`, jadi dipanggil lagi).

### 5.1 Wajib nyata

1. **Loader meta generik** (`karat-meta`), dengan query 1–13 di bagian 4: baris DocType, lima child table,
   Custom Field (`is_custom_field: 1`, padding kolom DocField `None` → absen), Property Setter beserta `cast`,
   `sort_fields` penuh, Custom DocPerm, link/action/state custom + `*_order`, `is_large_table`. Untuk data M1
   (KT Simple, Page, Has Role, List View Settings) cabang custom tidak terpicu, tetapi logikanya murni dan kecil;
   port penuh plus unit test lebih murah daripada guard. `special_doctypes` diperlakukan seperti upstream
   (hanya custom field DocPerm, tanpa langkah lain).
2. **Serializer `_serialize`** dengan aturan 2.4: kolom NULL absen, `""` tetap, int tetap int, datetime
   `str(datetime)`, list kosong pindah ke belakang, `is_large_table` dan `__assets_loaded` sebagai JSON bool.
3. **FormMeta**: semua 15 ASSET_KEYS + `__assets_loaded` + `masked_fields`, dihitung nyata:
   - `__js`/`__css`/`__list_js`/`__kanban_js`/`__calendar_js`/`__tree_js`/`__listview_template`/`__templates`
     dari file app (wajib untuk Page di boot: `__js` tidak null). Termasuk file regional menurut System Settings
     `country`, hook `doctype_js` dst. dari app terpasang (frappe: `Web Page`, `Website Settings`), dan
     `render_include` (`{% include "app/path" %}`, maksimal 5 tingkat, cek path tetap di dalam app).
   - `__custom_js`/`__custom_list_js` dari `tabClient Script` (selalu string untuk non-child).
   - `__print_formats` dari `tabPrint Format` + `tabHas Role` (`[]` untuk M1).
   - `__workflow_docs`: query Workflow aktif; `[]` bila tidak ada.
   - `__form_grid_templates`: registry statis (hanya `DocType` di frappe); `null` selain itu.
   - `__dashboard`: port `add_doctype_links` (mengolah `links`), registry modul dashboard (hanya `User Type`).
   - `__kanban_column_fields` dari `tabKanban Board`.
   - `masked_fields`: `[]` untuk Administrator (identik upstream, bukan stub).
   - Child table: semua aset `null`, tanpa query aset.
4. **`getdoctype`**: argumen `doctype` wajib, `with_parent` int/bool, `get_parent_dt`, urutan doc bundle,
   `parent_dt`, `user_settings` sebagai **string**. Error: doctype tidak ada → 404 `DoesNotExistError` dengan
   pesan `DocType <x> not found`.
5. **`get_list_settings`**: lookup nyata `tabList View Settings` by name; tidak ada → body `{}` tanpa `message`
   dan tanpa `_server_messages`; ada → `as_dict(no_nulls=True)` dokumen (pakai serializer dokumen yang sama dengan
   `getdoc`).
6. **`user_settings.get` dan `.save`**: method QUERY diterima (tanpa CSRF, tidak commit), body form-urlencoded,
   merge dangkal yang menjaga urutan key, string tersimpan berformat Python `json.dumps`, miss cache → baca
   `__UserSettings`, respons `save` = input yang di-parse.
7. Respons JSON dengan `Content-Type: application/json` dan `Cache-Control: no-store,no-cache,must-revalidate,
   max-age=0` (berlaku umum untuk `/api/method`, topik HTTP).

### 5.2 Boleh stub (daftarkan di `docs/stubs.md`)

Semua stub di bawah menghasilkan bentuk respons yang **sama persis** dengan oracle untuk Administrator dan
fixture ini; yang tertunda hanya efek samping atau cabang yang tidak dipicu.

| Endpoint / fitur | Perilaku stub | Alasan aman | Dihapus di |
| --- | --- | --- | --- |
| `user_settings` persistensi | Disimpan di cache Karat (in-process per site; Redis Karat bila sudah ada), dibaca dari `__UserSettings` saat miss. Belum ada job `sync_user_settings` ke `__UserSettings` | Oracle juga baru menulis DB tiap `hourly_maintenance`; respons `get/save/getdoctype` identik. Restart Karat menghapus setting yang belum tersinkron | M5 (FR-JOB) |
| `masked_fields` untuk user selain Administrator | Error eksplisit (belum didukung) bila user bukan Administrator | M1 hanya Administrator; untuk Administrator upstream selalu `[]` | M2 (FR-PERM) |
| `__kanban_column_fields` cek permission | Query langsung tanpa cek permission Kanban Board | Administrator selalu lolos; untuk user tanpa akses upstream memberi `null` | M2 |
| `__workflow_docs` dengan Workflow aktif | Error eksplisit bila ada Workflow aktif untuk doctype itu | Tidak ada Workflow di oracle; tanpa Workflow hasilnya `[]` nyata | M6 (FR-DESK-11) |
| `__dashboard` hook `override_doctype_dashboards` dan modul `_dashboard.py` di luar registry | Hanya `add_doctype_links` + registry Rust | Tidak ada hook/modul untuk doctype slice | M4 |
| Invalidasi cache meta lintas proses | Cache meta/form meta in-process tanpa pub/sub; dibersihkan saat restart | M1 tidak mengubah DocType/Custom Field/Property Setter | M2 (FR-META-3) |

Tidak boleh di-stub: `user_settings` sebagai objek (Desk `JSON.parse` akan gagal), `__custom_js` null untuk
non-child, `actions/links/states` absen, `get_list_settings` mengembalikan `{"message":{}}` (Desk memperlakukan
`{}` sebagai settings ada, sama aman, tetapi beda dari oracle).

## 6. Jebakan dan kasus tepi

1. **`user_settings` adalah string JSON**, bukan objek, di `getdoctype` dan `user_settings.get`. Formatnya Python
   `json.dumps` (`", "`, `": "`, `ensure_ascii`), sementara `message` hasil `save` adalah objek ber-encode orjson
   kompak.
2. **Urutan key user settings harus terjaga.** `serde_json::Map` default adalah `BTreeMap` (key terurut). Tanpa
   fitur `preserve_order`, string tersimpan berbeda dari oracle (`"List"` akan pindah ke depan). Aktifkan
   `serde_json/preserve_order` (atau parser sendiri ke `IndexMap`) dan catat di `docs/deps.md`.
3. **Merge user settings dangkal.** `{"List": {...}}` mengganti seluruh `List`; key lama tetap di posisinya.
4. **Panggilan pertama `get_user_settings` setelah cache kosong** mengembalikan string mentah dari
   `__UserSettings`; panggilan berikutnya mengembalikan hasil `json.dumps(json.loads(...))`. Biasanya sama karena
   sync menulis keluaran `json.dumps`.
5. **Method QUERY**: `axum::routing::MethodFilter` (0.8.9) tidak punya QUERY. Pakai `any()` (diimplementasi sebagai
   `fallback`, jadi metode ekstensi sampai ke handler) lalu cocokkan `req.method().as_str()`. QUERY termasuk
   `SAFE_HTTP_METHODS`: tanpa cek CSRF, transaksi di-rollback. Body tetap harus diparse (Desk mengirim
   form-urlencoded di body).
6. **Arah ORDER BY default DESC** di query builder v16: Custom Field `idx DESC`, Property Setter `creation DESC`
   (property setter lama diterapkan **terakhir**, jadi yang lama menang bila properti sama). Dua custom field
   dengan `insert_after` sama: yang `idx` lebih besar tampil lebih dulu.
7. **`idx` field ditulis ulang** oleh `sort_fields`; jangan pakai `idx` DB untuk custom field.
8. **Custom field dan kolom absen**: kolom khusus DocField absen (bukan 0) pada custom field; kolom khusus
   Custom Field (`dt`, `insert_after`, `is_system_generated`) ikut tampil.
9. **Fieldname ganda** (standar dan custom bernama sama): `_fields` memakai entri terakhir (custom);
   `sort_fields` memasukkan nama itu dua kali ke `field_order` lalu mengambil `_fields[fieldname]`, jadi custom
   field muncul dua kali dan field standar hilang [source, belum diamati di oracle]. Hindari mengandalkannya.
10. **Special doctypes** tidak mendapat property setter, sort, Custom DocPerm, maupun `is_large_table` (key-nya
    absen). Relevan bila Desk membuka meta `DocType`/`DocField` (M6).
11. **`_comments`, `_assign`, `_liked_by`, `_user_tags`, `_last_update` di tabDocType** ikut ke JSON bila terisi.
12. **Property setter level DocType bisa menambah key baru** (mis. `field_order`, `links_order`) ke meta JSON
    sebagai string; posisinya setelah list child, sebelum `is_large_table`.
13. **`__print_formats` berisi dict mentah dengan null**, `doctype: ":Print Format"`, `__roles`; tanpa ORDER BY
    (urutan tergantung engine).
14. **`__kanban_column_fields` memakai `set()`**: urutan tidak deterministik bila lebih dari satu (hash string
    Python acak per proses). Normalisasi difftest perlu mengurutkannya.
15. **`get_parent_dt`** memilih DocField Table dengan `creation` terbaru bila satu child dipakai beberapa parent;
    Custom Field bertipe Table tidak dipertimbangkan.
16. **`getdoctype` tanpa cek permission** selain login. Jangan menambah cek yang menolak user biasa.
17. **Tanpa client script, `__custom_js` tetap string** `"\n\n//# sourceURL=<scrub>__custom_js"`; untuk child
    table `null`.
18. **Asset path di komentar `__js`** relatif ke bench (`apps/<app>/<app>/...`), terlepas dari lokasi file yang
    dibaca Karat.
19. **App untuk module** diambil dari `modules.txt` app terpasang (urutan `installed_apps`), bukan `Module Def`.
    Kolom `tabDocType.app` NULL untuk KT Simple.
20. **Nilai DB ≠ default kolom** (contoh `editable_grid=0` walau default 1). Selalu baca DB, jangan isi default.
21. **Validasi argumen**: `with_parent=abc` → 417, `doctype` hilang → 500 `TypeError` (bukan 4xx).
22. **Cache Desk**: `locals.DocType[dt]` membuat `getdoctype` hanya dipanggil sekali per muat halaman; meta lama
    di browser tidak ikut berubah sampai reload.
23. **`Vary: Accept-Encoding`** di oracle berasal dari nginx (gzip), bukan Frappe.
24. **Snapshot difftest di-restore tiap suite**: cache meta Karat harus dibersihkan juga (restart atau endpoint
    flush), kalau tidak meta lama bertahan.

## 7. Usulan desain Rust

Prinsip: simpan baris DB mentah (`IndexMap<String, Value>`, urutan kolom ordinal) supaya serialisasi setia, dan
sediakan accessor bertipe untuk logika. Tanpa `unwrap/expect/unsafe`, error bertipe `thiserror`.

### `karat-core`

```rust
/// Satu baris meta (DocField, DocPerm, Custom DocPerm, DocType Link/Action/State) apa adanya.
pub struct MetaRow {
    pub doctype: String,          // "DocField", "DocPerm", "Custom DocPerm", ...
    pub values: Row,              // IndexMap<String, Value>, urutan = urutan __dict__ upstream
}

pub enum FieldType { Data, Int, Check, Currency, /* ... semua di model/__init__.py ... */ Table, TableMultiSelect, Other(String) }
impl FieldType {
    pub fn parse(s: &str) -> Self;
    pub fn is_table(&self) -> bool;       // table_fields
    pub fn has_value(&self) -> bool;      // bukan no_value_fields
    pub fn is_data(&self) -> bool;        // data_fieldtypes
}

pub struct DocMeta {
    pub name: String,
    pub attrs: Row,                       // kolom tabDocType (tanpa name), urutan ordinal
    pub extra_attrs: Row,                 // atribut baru dari Property Setter level DocType, urutan penerapan
    pub fields: Vec<MetaRow>,             // sudah diurutkan, idx ditulis ulang
    pub permissions: Vec<MetaRow>,
    pub actions: Vec<MetaRow>,
    pub links: Vec<MetaRow>,
    pub states: Vec<MetaRow>,
    pub is_large_table: Option<bool>,     // None untuk special doctypes (key absen)
    field_index: HashMap<String, usize>,  // fieldname -> posisi, entri terakhir menang
}
impl DocMeta {
    pub fn get_field(&self, fieldname: &str) -> Option<&MetaRow>;
    pub fn istable(&self) -> bool; pub fn issingle(&self) -> bool; pub fn is_custom(&self) -> bool;
    pub fn module(&self) -> Option<&str>;
    pub fn table_fields(&self) -> impl Iterator<Item = &MetaRow>;
    pub fn valid_columns(&self) -> Vec<&str>;   // dipakai getdoc/savedocs
    /// Port `_serialize`. Hasil `serde_json::Map` dengan `preserve_order`.
    pub fn to_json(&self, no_nulls: bool) -> serde_json::Map<String, serde_json::Value>;
}
```

`Value` tidak punya varian bool, jadi `is_large_table` dan `__assets_loaded` disisipkan langsung sebagai
`serde_json::Value::Bool` oleh serializer, bukan lewat `Value`.

### `karat-meta`

```rust
#[derive(Debug, thiserror::Error)]
pub enum MetaError {
    #[error("DocType {0} not found")]            NotFound(String),           // -> 404 DoesNotExistError
    #[error(transparent)]                        Db(#[from] karat_db::DbError),
    #[error("JSON {property} tidak valid pada {doctype}: {source}")]
    BadJson { doctype: String, property: String, source: serde_json::Error },
    #[error("gagal membaca {path}: {source}")]   Io { path: PathBuf, source: std::io::Error },
    #[error("{0} belum didukung")]                Unsupported(&'static str),   // workflow aktif, masked non-admin
}

/// Langkah 1–13 bagian 4, berurutan seperti `Meta.process`.
pub async fn load_meta(conn: &mut MySqlConnection, doctype: &str) -> Result<DocMeta, MetaError>;

mod sort;           // sort_fields + _update_field_order_based_on_insert_after, fungsi murni + unit test
mod property_setter; // cast(property_type, value) -> Value
mod serialize;      // _serialize

/// Sumber file app: root `apps/`, daftar app terpasang, peta scrub(module) -> app dari modules.txt.
pub struct AppSources { apps_root: PathBuf, installed: Vec<String>, module_app: HashMap<String, String>,
                        hooks: CodeHooks /* doctype_js dst. per app */ }

pub struct FormAssets {
    pub js: Option<String>, pub css: Option<String>, pub list_js: Option<String>, pub kanban_js: Option<String>,
    pub calendar_js: Option<String>, pub tree_js: Option<String>, pub listview_template: Option<String>,
    pub templates: Option<IndexMap<String, String>>, pub custom_js: Option<String>,
    pub custom_list_js: Option<String>, pub print_formats: Option<Vec<serde_json::Value>>,
    pub workflow_docs: Option<Vec<serde_json::Value>>, pub form_grid_templates: Option<IndexMap<String, String>>,
    pub dashboard: Option<serde_json::Value>, pub kanban_column_fields: Option<Vec<String>>,
    /// urutan key aset yang di-set sebagai string, untuk meniru urutan __dict__
    set_order: Vec<&'static str>,
}
pub struct FormMeta { pub meta: Arc<DocMeta>, pub assets: FormAssets }
impl FormMeta {
    /// Port `FormMeta.as_dict`: `_serialize` + 15 ASSET_KEYS + `masked_fields`.
    pub fn to_json(&self, no_nulls: bool, masked_fields: &[String]) -> serde_json::Map<String, serde_json::Value>;
}

/// Cache per site. M1: in-process. M2: invalidasi via Redis pub/sub (FR-META-3).
pub struct MetaCache { meta: RwLock<HashMap<String, Arc<DocMeta>>>, form: RwLock<HashMap<String, Arc<FormMeta>>> }
impl MetaCache {
    pub async fn get_meta(&self, ctx: &mut Ctx, doctype: &str) -> Result<Arc<DocMeta>, MetaError>;
    pub async fn get_form_meta(&self, ctx: &mut Ctx, doctype: &str) -> Result<Arc<FormMeta>, MetaError>;
    pub fn invalidate(&self, doctype: Option<&str>);
}
pub async fn get_meta_bundle(ctx: &mut Ctx, cache: &MetaCache, doctype: &str) -> Result<Vec<serde_json::Value>, MetaError>;
pub async fn get_parent_dt(ctx: &mut Ctx, doctype: &str) -> Result<Option<String>, MetaError>;
```

`MetaCache` disimpan di `Site` (lewat `karat_core::Extensions`), bukan global. Form meta selalu dibangun dari meta
yang baru dibaca (seperti `FormMeta(doctype, cached=False)`), lalu keduanya dicache.

### `karat-desk`

```rust
// frappe.desk.form.load.getdoctype — GET/POST/PUT/DELETE/QUERY
pub async fn getdoctype(ctx: &mut Ctx, doctype: String, with_parent: IntOrBool) -> Result<ApiResponse, DeskError>;
// frappe.desk.listview.get_list_settings
pub async fn get_list_settings(ctx: &mut Ctx, doctype: String) -> Result<ApiResponse, DeskError>; // None -> {}
// frappe.model.utils.user_settings.{get,save}
pub async fn user_settings_get(ctx: &mut Ctx, doctype: String) -> Result<ApiResponse, DeskError>;
pub async fn user_settings_save(ctx: &mut Ctx, doctype: String, user_settings: String) -> Result<ApiResponse, DeskError>;

#[async_trait]
pub trait UserSettingsStore: Send + Sync {      // key "<doctype>::<user>" seperti upstream
    async fn get(&self, site: &str, key: &str) -> Option<String>;
    async fn set(&self, site: &str, key: &str, value: String);
    async fn entries(&self, site: &str) -> Vec<(String, String)>; // untuk sync M5
}
```

`ApiResponse` membawa `docs`, key tambahan (`parent_dt`, `user_settings`), dan `message: Option<Json>` (None →
key tidak ditulis), sehingga aturan `handler.handle` dan `build_response` (hapus `docs` kosong) ditegakkan di satu
tempat di `karat-http`.

`karat-core::pyjson::dumps(&serde_json::Value) -> String`: port `json.dumps` default (separator `", "`/`": "`,
`ensure_ascii`, escape kontrol `\uXXXX`, surrogate pair di atas BMP, float gaya `repr` Python). Unit test dengan
string nyata dari 3.3.

`karat-http`: route `/api/method/{*path}` dengan `any()` agar QUERY masuk; parse argumen dari query string dan
body form/JSON untuk semua method kecuali GET/HEAD; validasi tipe argumen setara pydantic lax (`"1"` → 1,
`"abc"` untuk int|bool → 417 `FrappeTypeError`).

### Unit test yang disarankan

- `sort_fields`: tanpa custom, custom `insert_after` biasa, Section/Column/Tab Break, target tak dikenal, custom
  tanpa `insert_after`, `field_order` parsial.
- `cast` untuk Check/Int/Float/Date kosong/teks.
- `_serialize`: golden test terhadap body 3.1 dan meta Page/Has Role dari HAR (`e2e/har/desk-flow.har`, boot
  `docs`).
- `pyjson::dumps` dan merge user settings terhadap contoh 3.3/3.4.

## Pertanyaan terbuka

1. Dari mana Karat membaca source app (file `.js/.css/.html` doctype, `modules.txt`, hook `doctype_js`) di M1:
   `reference/frappe` + `oracle/apps/karat_fixtures`, atau salinan `apps/` dari image oracle? Perlu satu key config
   (mis. `apps_path`). Page di boot butuh `page.js`.
2. Penyimpanan user settings di M1: in-process (hilang saat restart) atau langsung Redis Karat? Keduanya butuh
   entri `docs/stubs.md` sampai job sync M5.
3. Apakah urutan key JSON meta ditiru persis (disarankan; murah dengan `preserve_order`) atau cukup DEV-3?
4. Perilaku saat bertemu Workflow aktif atau user non-Administrator di M1: error 501 eksplisit atau 5xx biasa?

## 8. Status implementasi (tahap S4) dan koreksi

Implementasi: `karat-core::meta` (tipe `DocMeta`/`MetaRow`, `_serialize`), `karat-meta` (loader, `sort_fields`,
`cast`, Property Setter, Custom Field, Custom DocPerm, link/action/state custom, `is_large_table`, `FormMeta`,
cache per site, user settings), method di `karat-desk`. Ringkasan antarmuka: [interfaces.md](interfaces.md).

Verifikasi [oracle]: `get_meta_bundle` untuk **semua 339 DocType** di DB (dump `bench console`, orjson) identik
byte demi byte dengan `docs` `getdoctype` Karat; respons penuh `getdoctype` (termasuk `parent_dt`, error 404/417/
500, Guest 403) identik kecuali `__frappe_exc_id` dan `exc` (DEV-1). Jawaban pertanyaan terbuka di atas: (1)
source app dari `KARAT_APPS` (D-3); (2) user settings in-process (D-1, S-META-02); (3) urutan key ditiru persis
(D-11); (4) D-4 501 (S-META-03..05).

Koreksi dan tambahan terhadap catatan di atas:

1. **`added` di baris `links`** [oracle]: `add_doctype_links` menulis `link.added = False/True` ke dokumen
   DocType Link, jadi setiap baris `links` di keluaran `getdoctype` diakhiri `"added": false|true` (bool). Meta
   ber-cache ikut termutasi karena objeknya dipakai bersama (`FormMeta(cached=False)` mengisi cache meta).
2. **`__dashboard.fieldname`** muncul di akhir dict bila ada link dengan `link_fieldname` (contoh User). Untuk
   grup transaksi yang sudah ada, `group["fieldnames"] = {}` ditulis ke salinan `frappe._dict` sehingga hilang;
   hanya dict `fieldnames` yang sudah ada yang bertambah.
3. **`__templates`** memakai urutan `os.listdir` (bergantung filesystem). Karat memakai urutan `read_dir`; untuk
   Audit Trail (satu-satunya DocType frappe dengan dua `.html`) urutannya sama dengan oracle.
4. **Pesan error `dict.update` Python 3.14** [oracle] untuk `user_settings.save`: elemen bukan urutan ->
   `TypeError: object is not iterable` dengan catatan `Cannot convert dictionary update sequence element #0 to a
   sequence` (baris `exception` = catatannya); key tidak hashable -> `cannot use 'list' as a dict key
   (unhashable type: 'list')`. JSON tidak valid -> `JSONDecodeError` (DEV-11).
5. **Validasi `with_parent: int | bool`** [oracle]: `"1"`, `"0"`, `"2"`, `"1.0"`, `" 1 "`, `1.0` -> int;
   `"true"`, `"yes"`, `"on"`, `True` -> bool; `""`, `"abc"`, `"1.5"`, `None`, `1.5` -> 417. Nama DocType dicari
   dengan kolasi DB: `kt simple` dan `KT Simple ` (spasi akhir) menemukan KT Simple; spasi depan -> 404.
6. **`get_user_settings` membaca dan menulis cache**, jadi setiap `getdoctype`/`user_settings.get` untuk DocType
   baru menambah entri `"{}"` di hash `_user_settings` oracle (lalu `__UserSettings` lewat job per jam).
7. Bypass permission M1 (S-META-04): `__kanban_column_fields` dibaca langsung untuk Administrator; `getdoctype`
   sendiri tidak punya cek permission selain login.

