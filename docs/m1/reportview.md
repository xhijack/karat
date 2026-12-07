# M1: list view — `frappe.desk.reportview.get`, `get_count`, `get_list`

Catatan port untuk FR-DESK-4 (bagian list di slice M1) dan dasar FR-DB-1, FR-DB-3, FR-DB-5. Ditulis 7 Des 2026
terhadap oracle v16.63.1 yang sedang berjalan dan `reference/frappe` (tag v16.63.1).

Penanda di seluruh catatan:

- **[oracle]**: sudah diverifikasi dengan request HTTP nyata ke oracle, atau dengan `bench console` oracle (SQL
  ditangkap dengan membungkus `frappe.db.sql` lalu memanggil fungsi `reportview` dengan `form_dict` yang sama
  dengan HAR).
- **[source]**: hanya dari membaca source upstream, belum diamati di oracle.

Path source relatif ke `reference/frappe/frappe/` kecuali disebut lain. Data KT Simple di oracle bertambah
selama riset (agen lain membuat dokumen `research-*`), jadi isi `values` di contoh berbeda dari HAR, tetapi
bentuknya sama.

## 1. Sumber upstream yang dibaca

### 1.1 Endpoint (`desk/reportview.py`)

| Fungsi | Baris | Catatan |
| --- | --- | --- |
| `DISALLOWED_PARAMS` | 24 | `("cmd","data","ignore_permissions","view","user","csrf_token","join")` |
| `get` | 30–46 | `@whitelist()` + `@read_only()`; `compress(execute(**args), args=args)` |
| `send_compressed_link_titles` | 49–60 | hanya bila `with_link_titles` truthy |
| `get_list` | 63–75 | sama dengan `get` tanpa `compress` |
| `get_count` | 78–121 | subquery `COUNT(*)`, `SET STATEMENT max_statement_time=1`, `Cache-Control` |
| `execute` | 124–125 | `frappe.model.qb_query.DatabaseQuery(doctype).execute(...)` (import baris 19) |
| `get_form_params` | 128–133 | `_dict(form_dict)` → `clean_params` → `validate_args` |
| `validate_args` | 136–148 | `parse_json`, `setup_group_by`, `validate_fields`, `validate_filters`, `strict=None` |
| `validate_fields` | 151–185 | buang `_comments`, cek field ada di meta, buang permlevel tinggi tanpa akses |
| `validate_filters` | 188–215 | cek fieldname filter ada di meta (list 3/4 elemen atau dict) |
| `setup_group_by` | 218–232 | kolom agregat `_aggregate_column` |
| `raise_invalid_field` | 235–236 | `DataError("Field not permitted in query: <f>")` |
| `is_standard` | 272–275 | `default_fields` + `optional_fields` + `child_table_fields` |
| `extract_fieldnames` | 278–294 | `sql_metadata.Parser` bila ada karakter non-`\w` |
| `get_meta_and_docfield`, `get_parenttype_and_fieldname` | 297–301, 342–358 | `tabX.field` → doctype X |
| `update_wildcard_field_param` | 304–312 | `fields="*"` → `get_permitted_fields` |
| `clean_params`, `parse_json` | 315–318, 321–339 | konversi tipe argumen |
| `compress` | 368–392 | `{keys, values, user_info}`; data kosong dikembalikan apa adanya |
| `get_sidebar_stats`, `get_stats` | 862–877, 880–935 | tidak dipanggil di alur slice |

### 1.2 Mesin query

| File: fungsi | Baris | Catatan |
| --- | --- | --- |
| `model/qb_query.py: DatabaseQuery.execute` | 26–247 | **mesin yang dipakai reportview di v16** |
| `model/qb_query.py: DatabaseQuery._add_comment_count` | 249–268 | `_comments` → `_comment_count` |
| `model/qb_query.py: DatabaseQuery._save_user_settings` | 270–306 | efektif no-op (lihat 2.5) |
| `query_builder/utils.py: get_query`, `mask_fields`, `execute_query`, `prepare_query` | 74–77, 94–142, 145–178, 229–254 | `frappe.qb.get_query` = `Engine().get_query` |
| `database/query.py: Engine.get_query` | 246–392 | urutan: perm, fields, filters, or_filters, limit, offset, distinct, group, order, kondisi perm |
| `database/query.py: Engine.apply_fields` | 394–443 | |
| `database/query.py: Engine.apply_filters` / `apply_or_filters` / `apply_list_filters` / `apply_dict_filters` | 445–552 / 554–579 / 581–592 / 594–600 | |
| `database/query.py: Engine._build_criterion_for_simple_filter` | 618–818 | operator, IFNULL compat, `_assign`, `is`, `between` |
| `database/query.py: Engine._parse_nested_filters`, `_condition_to_criterion` | 820–866, 868–914 | |
| `database/query.py: Engine._validate_and_prepare_filter_field` | 916–1057 | |
| `database/query.py: Engine._check_field_permission` | 1071–1123 | dilewati bila `ignore_permissions` |
| `database/query.py: Engine.parse_string_field`, `parse_fields`, `_parse_single_field_item` | 1187–1233, 1235–1282, 1284–1328 | |
| `database/query.py: Engine.apply_group_by`, `apply_order_by`, `_apply_default_order_by` | 1330–1332, 1334–1341, 1343–1367 | |
| `database/query.py: Engine._parse_backtick_field_notation`, `_validate_and_parse_field_for_clause`, `_validate_group_by`, `_validate_order_by` | 1369–1379, 1381–1444, 1446–1460, 1462–1497 | |
| `database/query.py: Engine.check_select_permission`, `apply_field_permissions`, `add_permission_conditions`, `get_permission_conditions` | 1499–1504, 1513–1597, 1657–1697, 1716–1752 | |
| `database/query.py: Engine._get_is_set_empty_value`, `_is_field_nullable`, `_get_ifnull_fallback`, `_should_apply_ifnull` | 1926–1933, 1935–1958, 1960–2017, 2019–2082 | kompatibilitas db_query |
| `database/query.py: DynamicTableField.parse` | 2107–2176 | `tabChild.field`, `link.field`, `table.field` |
| `database/query.py: _validate_select_field` | 2322–2348 | fungsi SQL dalam string ditolak |
| `database/query.py`: konstanta regex | 165–207 | `FIELD_PARSE_REGEX`, `BACKTICK_FIELD_PARSE_REGEX`, `CHILD_TABLE_FIELD_PATTERN`, `ALLOWED_FIELD_PATTERN`, `MAX_LIMIT` |
| `database/utils.py: FilterValue`, `DefaultOrderBy`, `convert_to_value`, `get_doctype_sort_info` | 16, 20, 67–74, 96–115 | |
| `database/operator_map.py: func_in`, `func_between`, `func_is`, `OPERATOR_MAP` | 38–55, 98–108, 111–120, 138–161 | |
| `database/database.py: get_db_table_columns`, `get_table_columns`, `has_column` | 1410–1441 | cache `table_columns::tab<DT>` |
| `database/mariadb/database.py: is_statement_timeout`, `CONVERSION_MAP` | 77–78, 173–176 | 1969; `NEWDECIMAL → float`, `DATETIME → get_datetime` |
| `model/__init__.py: default_fields`, `child_table_fields`, `optional_fields`, `get_permitted_fields` | 86–101, 219–265 | |
| `model/db_query.py` | — | **tidak dipakai** reportview. `query.py` hanya mengimpor helper `get_date_range`, `get_between_date_filter`, dan `get_additional_filter_field` |

### 1.3 HTTP dan serialisasi

| File: fungsi | Baris | Catatan |
| --- | --- | --- |
| `__init__.py: whitelist` | 438–485 | default methods `GET,POST,PUT,DELETE,QUERY`; GET menambah QUERY (453–461) |
| `__init__.py: read_only` | 506–531 | hanya replica switch; tidak memengaruhi respons |
| `__init__.py: get_list` | 1374–1394 | `frappe.get_list` juga lewat `qb_query` |
| `auth.py: SAFE_HTTP_METHODS`, `UNSAFE_HTTP_METHODS` | 28–29, 89 | `QUERY` aman: tanpa cek CSRF |
| `app.py: make_form_dict` | 341–360 | JSON body *atau* query+form; `_` dibuang |
| `app.py: NO_CACHE_HEADERS`, `process_response` | 259, 262–292 | `setdefault` Cache-Control, lalu `response_headers` menimpa |
| `api/v1.py: handle_rpc_call` | 33–38 | `form_dict.cmd = method` |
| `handler.py: handle`, `execute_cmd`, `is_valid_http_method` | 49–63, 68–89, 102–113 | `message` hanya diisi bila hasil `is not None` |
| `utils/response.py: as_json`, `json_handler` | 146–155, 222–261 | orjson + `OPT_PASSTHROUGH_DATETIME` → `str(datetime)` |
| `utils/data.py: DEFAULT_ORJSON_OPTIONS`, `cint`, `sbool`, `orjson_dumps` | 94, 1166–1192, 1218–1239, 2782–2798 | |
| `utils/__init__.py: add_user_info` | 1170–1194 | isi `user_info` |
| `model/utils/user_settings.py: get_user_settings`, `update_user_settings` | 13–27, 30–43 | |
| `core/doctype/user_permission/user_permission.py: get_user_permissions` | 95–101 | Administrator → `{}` |

### 1.4 Pemanggil di Desk (JS, `public/js/frappe/`)

| File: fungsi | Baris | Catatan |
| --- | --- | --- |
| `list/base_list.js: setup_defaults` | 43–62 | `page_length = is_large_screen() ? 100 : 20`, `method = reportview.get`, sort dari meta |
| `base_list.js: get_list_view_settings` | 79–89 | `this.list_view_settings = doc.message \|\| {}` |
| `base_list.js: get_fields`, `get_group_by`, `get_filters_for_args`, `get_args`, `get_call_args` | 480, 485, 505, 511, 531 | `type: "QUERY"` |
| `base_list.js: refresh`, `prepare_data` | 547, 586 | `frappe.utils.dict(keys, values)`; `user_info` digabung ke boot |
| `base_list.js: get_stats`, `get_group_by_count` | 1025, 1077 | hanya saat dropdown sidebar dibuka |
| `list/list_view.js: constructor` | 30–39 | `count_upper_bound = 1001`, `is_large_table` dari meta |
| `list_view.js: get_fields`, `set_fields`, `get_args`, `render_count`, `get_count_str` | 403, 413, 969, 1423, 2042 | `with_comment_count` |
| `list/list_filter/list_filter_api.js: get_list_filters` | 4–31 | pemanggil `reportview.get_list` di alur slice |
| `db.js: get_list`, `count` | 5–26, 110–130 | `get_list` selalu GET; `count` GET bila `cache` |
| `model/model.js: std_fields_list`, `get_full_column_name` | 68–79, 856–859 | |
| `request.js` | 243–258, 398–402 | array/objek di-`JSON.stringify`; header `X-Frappe-CSRF-Token` selalu dikirim |
| `utils/common.js: is_large_screen` | 289–291 | `window.innerHeight > 1180` |

## 2. Perilaku

### 2.1 Mesin mana yang dipakai [source + oracle]

`reportview.execute` memanggil `frappe.model.qb_query.DatabaseQuery`, bukan `frappe.model.db_query.DatabaseQuery`.
Nama kelasnya sama; import ada di `desk/reportview.py:19`. `qb_query.DatabaseQuery.execute` memetakan argumen
lama, lalu memanggil `frappe.qb.get_query(..., db_query_compat=True)`, yaitu `database/query.py: Engine.get_query`.

Mode `db_query_compat=True` mengubah tiga hal:

- `ORDER BY` tanpa arah menjadi `ASC`.
- Filter pada kolom nullable dibungkus `IFNULL`.
- Nilai `None` untuk `in`/`not in` dianggap `("",)`.

SQL yang ditangkap di oracle (bagian 4) cocok dengan jalur ini, termasuk `IFNULL(...)` dan
`` `x` IS NULL OR `x`='' `` [oracle].

### 2.2 Transport HTTP [oracle kecuali disebut]

- Path: `/api/method/frappe.desk.reportview.{get,get_count,get_list}`. Ketiganya `@frappe.whitelist()` tanpa
  `methods`, jadi menerima `GET`, `POST`, `PUT`, `DELETE`, dan `QUERY`. `PATCH` → 403 `PermissionError` [oracle].
- `QUERY` termasuk `SAFE_HTTP_METHODS` (`auth.py:28`), jadi tidak dicek CSRF. `QUERY` tanpa header CSRF → 200.
  `POST` tanpa CSRF → 400 `CSRFTokenError` [oracle]. Desk tetap mengirim `X-Frappe-CSRF-Token` di semua call.
- Bentuk argumen (`app.py: make_form_dict`):
  1. Bila `Content-Type` JSON, `form_dict` hanya berisi objek JSON body; query string diabaikan [source]. Nilai
     boleh bertipe asli (list, bool, int) [oracle: `fields` list dan `with_comment_count: true` diterima].
  2. Selain itu, `request.args` (query string) ditimpa `request.form` (body form-urlencoded). Semua nilai
     berupa string. `+` di body form berarti spasi (`doctype=KT+Simple`) [oracle].
  3. `_` (cache buster jQuery) selalu dibuang [source]. Di HAR, `get_list` membawa `_=…` dan tetap sukses.
- `reportview.get` dari Desk dikirim dengan `QUERY`, body `application/x-www-form-urlencoded; charset=UTF-8`, bukan
  query string (HAR, lihat 3.1).
- `get_list` dari `frappe.db.get_list` selalu `GET` dengan query string dan `_=<timestamp>`.
- `get_count` dari `frappe.db.count` dikirim sebagai `GET` tanpa `_` bila `cache=true` (`Boolean(count_upper_bound)`,
  saat nilainya 1001). Bila user mengklik hitungan akurat (`limit=0`), dikirim `POST` yang butuh CSRF.
- Header respons sukses: `Content-Type: application/json`,
  `Cache-Control: no-store,no-cache,must-revalidate,max-age=0` (default `process_response`), dan `Set-Cookie: sid=…`
  (topik auth). Pengecualian: `get_count` bisa menimpa `Cache-Control` (2.10).
- Body sukses: `{"message": <hasil>}`, tanpa key lain.

### 2.3 `get_form_params` [source; efek diverifikasi oracle]

Urutan persis:

1. `data = frappe._dict(form_dict)` (salinan; `cmd` sudah diisi `handle_rpc_call`).
2. `clean_params` menghapus `cmd`, `data`, `ignore_permissions`, `view`, `user`, `csrf_token`, dan `join` bila ada.
   Karena `view` ikut dihapus, cabang `report_hide` di `validate_fields` tidak pernah aktif.
3. `parse_json`:
   - `filters`, `applied_filters`, `or_filters`: string non-kosong di-`json.loads`. `"[]"` → `[]`,
     `"null"` → `None`.
   - `fields`: string non-kosong menjadi `["*"]` bila persis `"*"`, selain itu di-`json.loads`.
   - `docstatus`: string di-`json.loads` (lalu menyebabkan 500, lihat bagian 6).
   - `save_user_settings`: string di-`json.loads`, selain itu dipaksa `True`.
   - `start`, `page_length`: string di-`cint` (`"abc"` → 0).
   - Yang lain tetap string: `limit`, `order_by`, `group_by`, `with_comment_count`, `distinct`, `doctype`.
4. `setup_group_by` hanya jalan bila `group_by` dan `aggregate_function` truthy. Fungsinya harus `count`, `sum`, atau
   `avg` (case-insensitive), dan kolom `aggregate_on_field` harus ada di tabel `aggregate_on_doctype`. Lalu
   ``fields.append({"COUNT": "`tabX`.`f`", "as": "_aggregate_column"})``, dan ketiga key `aggregate_*` dibuang.
5. `validate_fields` memeriksa tiap field string; field dict dilewati:
   - `fieldname = extract_fieldnames(field)[0]`. Field tanpa karakter non-`\w` dipakai apa adanya. Yang lain
     diparse `sql_metadata`: `` `tabKT Simple`.`nope` `` menjadi `tabKT Simple.nope` tanpa backtick [oracle, dari
     pesan error].
   - Bila bagian setelah titik terakhir (tanpa backtick) adalah `_comments`, field dibuang dari list.
   - Field standar (`is_standard`: `name owner creation modified modified_by docstatus idx doctype _user_tags _assign
     _liked_by _seen parent parentfield parenttype`) langsung lolos.
   - Untuk field lain, doctype dicari dengan `get_parenttype_and_fieldname`. Bila ada titik, bagian kirinya dipakai.
     Bila bagian kiri bukan nama field di doctype utama dan diawali `tab`, awalan `tab` dibuang. Docfield yang tidak
     ada → `DataError` 417 `Field not permitted in query: <fieldname>` (kecuali sedang wildcard).
   - Field dengan permlevel > 0 dibuang diam-diam bila user tidak punya akses permlevel itu. Administrator punya
     semua akses [oracle: `secret_note` permlevel 1 ikut terbaca].
6. `validate_filters` jalan untuk `filters` dan `or_filters` yang truthy:
   - list: tiap kondisi diperiksa. Panjang 3 berarti `[field, op, value]`. Panjang lain dianggap
     `[doctype, field, op, value]`, lalu `get_meta(doctype)` dipanggil.
   - dict: tiap key diperiksa.
   - Field tidak dikenal → `DataError` 417. Filter bersarang (`[cond, "or", cond]`) tidak didukung di sini (bagian 6).
7. `data.strict = None`.

### 2.4 `reportview.get` [source + oracle]

1. `args = get_form_params()`; `with_link_titles = sbool(args.pop("with_link_titles", False))`.
2. Virtual doctype → `controller.get_list` (bukan M1).
3. `data = compress(execute(**args), args=args)`. Semua key `args` yang tersisa diteruskan sebagai kwarg ke
   `DatabaseQuery.execute`. Key yang tidak dikenal fungsi itu → `TypeError` → HTTP 500 [oracle: `docstatus`].
4. Bila `with_link_titles`, `send_compressed_link_titles` menambah `_link_titles` ke respons (bukan M1).

### 2.5 `qb_query.DatabaseQuery.execute` [source + oracle]

1. Tukar `fields` dan `filters` bila tertukar (dict atau list-of-list di posisi `fields`).
2. `fields` kosong → `[pluck or "name"]` [oracle: tanpa `fields`, hanya `name` yang keluar].
3. Argumen lama: `start` → `offset` bila `offset is None`; `page_length` → `limit` bila `limit is None`. Jadi
   `limit` eksplisit menang atas `page_length`. Nilai 0 dianggap tidak ada.
4. `get_table_columns(doctype)`: tabel yang tidak ada → `TableMissingError` (kecuali `ignore_ddl`).
5. `query = Engine.get_query(table, fields, filters, or_filters, group_by, order_by, limit=cint(limit),
   offset=cint(offset), distinct, ignore_permissions=False, user, parent_doctype, reference_doctype,
   db_query_compat=True)`.
6. `run=0` → kembalikan objek query (dipakai `get_count`).
7. `with_comment_count` efektif = `sbool(wcc) and not as_list and doctype and (not distinct or
   query._selects_own_name)`. Bila efektif, `group_by` kosong, dan tabel punya kolom `_comments`, kolom
   `_comments` ditambahkan di **akhir** SELECT (setelah cek permission).
8. Query dijalankan dan tiap baris menjadi dict (`frappe._dict`). Urutan key mengikuti kolom SELECT. Nama kolom
   duplikat menjadi satu key di posisi pertama [oracle].
9. Bila `with_comment_count` efektif, tiap baris di-`pop("_comments")`, lalu
   `_comment_count = len(json.loads(x or "[]"))` bila hasilnya list, dan 0 bila bukan list atau JSON rusak. Key
   `_comment_count` menjadi key terakhir. Ini juga berlaku saat `group_by`: kolom `_comments` tidak di-SELECT,
   jadi nilainya selalu 0 [oracle].
10. `parse_json` selalu membuat `save_user_settings` bernilai `True`, jadi `_save_user_settings(None, None, False)`
    jalan:
    - `get_user_settings(doctype)` mengembalikan **string** JSON.
    - `"{}"` truthy, jadi `update_user_settings(doctype, "{}")` dipanggil.
    - Di dalamnya `dict.update("{}")` melempar `ValueError` yang ditelan `except Exception: pass`.

    Efek nyata hanya pembacaan `__UserSettings` dan `hset` cache saat cache Redis kosong. Respons tidak terpengaruh
    [source; `ValueError` dicek dengan Python lokal].

### 2.6 `Engine.get_query` [source + oracle]

Urutan langkah (baris 282–392):

1. `user = frappe.session.user`; `apply_permissions = not ignore_permissions` (reportview: `True`).
2. Bila `apply_permissions`, `check_select_permission` memanggil `has_permission(doctype, "select")`; gagal →
   `PermissionError`.
3. `FROM tab<doctype>`, lalu `apply_fields` (2.7). Field yang tidak diizinkan dibuang diam-diam
   (`apply_field_permissions`). Untuk Administrator semua kolom bernilai diizinkan. Bila tidak ada field tersisa,
   query menjadi `SELECT name`.
4. `apply_filters(filters)` lalu `apply_or_filters(or_filters)` (2.8). Semua `or_filters` digabung dengan `OR`
   menjadi satu grup, lalu di-`AND` dengan filter lain.
5. `limit` truthy harus berupa `int >= 0` dan menghasilkan `LIMIT n`. Nilai negatif →
   `frappe.throw(..., TypeError)` → HTTP 500.
6. `offset` truthy juga harus `int >= 0`. Di MariaDB, bila `limit` kosong, query mendapat
   `LIMIT 18446744073709551615` sebelum `OFFSET n` [oracle].
7. `distinct` truthy → `SELECT DISTINCT`. Nilai ini **tidak** di-`sbool`, jadi string `"false"` pun truthy
   [oracle].
8. `group_by` truthy → `GROUP BY` (validasinya seperti `order_by`, dipisah koma).
9. `order_by` truthy → `apply_order_by` (2.9). `order_by` falsy (`""` atau `None`) → tanpa `ORDER BY` sama sekali
   [oracle]. Default `execute` adalah sentinel `"KEEP_DEFAULT_ORDERING"`, jadi argumen yang *absen* memicu urutan
   default meta.
10. `add_permission_conditions`. Untuk Administrator tidak ada kondisi tambahan [oracle: SQL tanpa WHERE tambahan]:
    - `get_role_permissions` memberi semua hak tanpa `if_owner`.
    - `get_user_permissions("Administrator")` = `{}`.
    - KT Simple dan List Filter tidak punya `permission_query_conditions` di `hooks.py:140–172`.
    - Server Script nonaktif.
11. Simpan `_doctype` dan `_fields_list` untuk masking (field `mask` v16). KT Simple tidak punya field ini, jadi
    tidak ada efek.

### 2.7 Parsing `fields` [source + oracle]

`parse_fields` memecah string berkoma (`COMMA_PATTERN`, koma di luar kurung). Lalu tiap item diproses:

1. `_validate_select_field`:
   - `*` dan digit lolos.
   - Pola `ident(` → `ValidationError` "SQL functions are not allowed as strings in SELECT…".
   - Item harus cocok `ALLOWED_FIELD_PATTERN`
     `` ^(?:(`[\w\s-]+`|\w+)\.)?(`\w+`|\w+)(?:\s+as\s+(?:`[\w\s-]+`|'[\w\s:-]+'|\w+))?$ `` (case-insensitive).
     Bila tidak cocok → `PermissionError` "Invalid field format for SELECT…".
2. `DynamicTableField.parse` untuk item yang mengandung titik:
   - Pertama dicoba `CHILD_TABLE_FIELD_PATTERN` `` ^[`"]?tab([\w\s]+)[`"]?\.([`"]?)(\w+)\2$ ``. Bila doctype
     hasilnya sama dengan doctype utama, parse mengembalikan `None` dan item lanjut ke parser standar. Doctype lain
     menjadi `ChildTableField` (LEFT JOIN lewat `parent`/`parenttype`).
   - Bentuk `link.field` atau `table.field` menjadi `LinkTableField` atau `ChildTableField`.
3. `parse_string_field`:
   - Alias dipisah di `\s+as\s+` dan dibersihkan dari `` ` " ' ``.
   - Sisanya dicocokkan ke `FIELD_PARSE_REGEX` `` ^(?:(`?)(tab[\w\s-]+)\1\.)?(`?)(\w+)\3$ ``.
   - Tabel `tabX` menjadi `DocType(X)[field]`; tanpa tabel, kolom diambil dari tabel utama.

Contoh hasil [oracle]:

- Field HAR `` `tabKT Simple`.`name` `` menjadi kolom `name` di tabel utama. Dengan satu tabel, pypika tidak menulis
  namespace: `` SELECT `name`,… FROM `tabKT Simple` ``.
- Alias `` `tabKT Simple`.`title` as t `` menjadi `` `title` `t` ``, dengan key hasil `t`.
- `fields="*"` di reportview diekspansi `get_permitted_fields` menjadi semua kolom bernilai, tanpa `_user_tags`,
  `_assign`, `_liked_by`, dan `_comments`.

### 2.8 Filter [source + oracle]

Format yang diterima `apply_filters`:

| Bentuk | Contoh | Hasil |
| --- | --- | --- |
| `None` atau `[]` | `"[]"` | tanpa WHERE [oracle] |
| scalar (str/int/bool) | `"kt-simple-seed-1"` | `name = v` |
| dict | `{"status":"Open"}`, `{"name":["in",[…]]}` | tiap key menjadi `field = v`, atau `(op, v)` bila value berupa list/tuple 2 elemen [oracle] |
| satu kondisi | `["status","=","Open"]` atau `["KT Simple","status","=","Open"]` | bila elemen ke-2 berupa string dan operatornya dikenal |
| list nama | `["a","b"]` | `name IN (…)` |
| list kondisi | `[[…],[…]]` | digabung AND; elemen boleh `[f,v]`, `[f,op,v]`, `[dt,f,op,v]`, atau `[dt,f,op,v,hidden]` |
| bersarang | `[[…],"or",[…]]` | didukung Engine, tetapi **ditolak** `validate_filters` reportview (bagian 6) |

Operator (`OPERATOR_MAP`, case-insensitive): `= != < > <= =< >= => in not in like not like regex between is
timespan`, ditambah `ilike` dan operator nested set (`descendants of`, …). `previous`, `next`, dan `timespan`
diubah menjadi `between` lewat `get_date_range`.

Langkah `_build_criterion_for_simple_filter` yang relevan untuk M1:

1. `_validate_and_prepare_filter_field`:
   - `` `tabX`.`f` `` menjadi kolom tabel X.
   - `a.b` menjadi join link atau child. Tab-notation tanpa backtick ditolak di filter.
   - Nama polos harus cocok `^\w+$`.
   - Bila doctype filter (elemen pertama) sama dengan doctype utama, kolom diambil dari tabel utama.
   - Nama polos yang bukan field utama tetapi ada di child table otomatis memicu LEFT JOIN ke child.
2. Nilai bool menjadi int; nilai dict menjadi JSON string.
3. Untuk `_assign` dan `_liked_by`:
   - `=` dan `!=` menjadi `like` dan `not like` dengan pola `%"<v>"%` plus `ESCAPE '!'`.
   - `in` dan `not in` menjadi OR atau AND dari kondisi per anggota.
4. `between` dengan nilai string diproses `get_between_date_filter`. Untuk Date/Datetime batasnya diubah; Datetime
   menjadi 00:00:00 s.d. 23:59:59.999999.
5. list/tuple/set kosong menjadi `("",)` [oracle: `not in []` → `NOT IN ('')`].
6. `is` memakai nilai "kosong" per fieldtype: `''` untuk Data/Link, `0` untuk numerik, `NULL` untuk Date/Datetime.
   - `set` → `col <> empty`. Untuk Date/Datetime menjadi `IS NOT NULL`.
   - `not set` → `col IS NULL OR col = empty`.
   - Nilai lain → `ValueError` (500).
7. Bila `value is None`: `!=` menjadi `col != fallback`; operator lain menjadi `col IS NULL`.
8. IFNULL compat (`_should_apply_ifnull`, hanya karena `db_query_compat`) **tidak** dipakai bila:
   - kolom tidak nullable: `name`, `creation`, `modified`, fieldtype `Check/Float/Int/Currency/Percent`, atau
     `not_nullable`;
   - operator `like` atau `is`;
   - operator `=` dengan nilai truthy;
   - operator `>`, `>=`, atau `between` pada Date/Datetime/`creation`/`modified`;
   - operator `in` tanpa `''` atau `None` di daftar.

   Selain kasus di atas, IFNULL dipakai dengan fallback per fieldtype: `Link/Data/Dynamic Link` → `''`,
   `Date/Datetime` → `'0001-01-01'`, `Time` → `'00:00:00'`, numerik → `0`, lainnya `''`. Bentuk akhirnya:
   - `fallback == value` dengan operator `=` → `col IS NULL OR col = value` [oracle: `title = ''`, `for_user = ''`];
   - `fallback == value` dengan operator `!=` → `col != value` tanpa IFNULL;
   - selain itu → `IFNULL(col, fallback) <op> value` [oracle: `title != 'x'`, `status not in`].

### 2.9 `order_by` [source + oracle]

- **Argumen absen** (sentinel) memanggil `_apply_default_order_by`:
  - `get_doctype_sort_info` memberi `meta.sort_field or "creation"` dan `meta.sort_order or "DESC"`. Core doctype
    selalu `creation DESC`.
  - Bila `sort_field` berisi koma, tiap bagian dibaca sebagai `field [arah]`.
  - Dalam mode compat, arah `desc` menjadi DESC dan selain itu ASC.
  - KT Simple: `` ORDER BY `creation` DESC `` [oracle].
- **Argumen string** dipisah koma. Di tiap bagian, kata terakhir `asc|desc` (case-insensitive) diambil sebagai arah
  dan sisanya nama field. Tanpa arah → **ASC** (compat) [oracle: `` `tabKT Simple`.`qty` `` → `ORDER BY qty ASC`].
- **Validasi nama field**:
  - digit dipakai apa adanya; alias field atau fungsi menjadi `Field(alias)`.
  - Nama yang mengandung backtick harus cocok `` ^`tab([\w\s-]+)`\.(`?)(\w+)\2$ ``. Gagal → `ValidationError`
    "Order By has invalid backtick notation".
  - `link.field` dan `table.field` memicu join.
  - Selain itu nama harus cocok `^\w+$`. Gagal → `ValidationError` "Invalid field format in Order By: … Use 'field',
    'link_field.field', or 'child_table.field'." [oracle untuk injeksi `(select 1)`].
- Field di order, group, dan filter dicek `check_filter_field_permission`; Administrator lolos.

### 2.10 `get_count` [source + oracle]

1. `args = get_form_params()`; virtual doctype → `controller.get_count`.
2. `args.distinct = sbool(args.distinct)`; `args.limit = cint(args.limit)`; `args.order_by = None`;
   ``args.fields = ["`tab<DT>`.name"]``.
3. `partial = execute(**args, run=0)`. Filter, permission, dan `distinct` sama dengan `get`, tetapi tanpa ORDER BY.
4. `count_query = SELECT COUNT(*) FROM (<partial>) sq0`.
5. `limit == 0` → query dijalankan langsung dan hasilnya int.
6. `limit > 0` → query diawali `SET STATEMENT max_statement_time=1 FOR`. Error MariaDB 1969 (timeout) membuat
   `count = None`; error lain diteruskan.
7. Bila `count == limit` atau `None`, header menjadi
   `Cache-Control: private,max-age=600,stale-while-revalidate=10800` [oracle untuk `count == limit`]. `Set-Cookie`
   tetap dikirim karena nilai itu tidak memuat `public` (`process_response`) [oracle].
8. Hasil `None` membuat `handler.handle` tidak mengisi `message`, jadi body menjadi `{}` [source]. Desk
   menampilkan `??`.

Desk membaca hasil yang sama dengan `count_upper_bound` (1001) sebagai `1000+`.

### 2.11 `get_list` [source + oracle]

Sama dengan `get` sampai `execute(**args)`, tetapi tanpa `compress` dan tanpa `pop("with_link_titles")`. Hasilnya
list objek `{kolom: nilai}` dengan urutan key mengikuti SELECT. Hasil kosong → `[]`. `with_comment_count` juga
berlaku [oracle: `_comment_count` muncul].

Di alur slice, pemanggilnya `ListFilterAPI.get_list_filters` (`list_filter_api.js:4–31`) saat list KT Simple dibuka.
Panggilan lewat `frappe.db.get_list` (GET; `limit` default 20 bila tidak diisi, di sini `limit=200`). Pemanggil lain
di luar slice: menu layout lintas view (`list_view_select.js:229`) dan `doctype_settings/registry.js:28`.

### 2.12 `compress` dan `user_info` [source + oracle]

1. Data falsy (`[]`) dikembalikan apa adanya, jadi respons `{"message":[]}` [oracle].
2. `keys = list(data[0])`; `values = [[row.get(k) for k in keys] for row in data]`.
3. Untuk tiap baris dengan `_assign` truthy (string JSON berisi list user), `add_user_info(user, user_info)`
   memanggil `get_all("User", {"name": ("in", missing)}, ["full_name","user_image","name","email","time_zone"])`.
   Hasilnya `user_info[name] = {fullname: full_name or name, image, name, email, time_zone}` [oracle lewat bench
   console].
4. `add_total_row` hanya bila `args.add_total_row` (bukan M1).
5. Hasil akhir: `{"keys": [...], "values": [[...]], "user_info": {...}}`.

Di Desk, `prepare_data` (`base_list.js:586`) menggabungkan `user_info` ke `frappe.boot.user_info`. Bila hasilnya
bukan array, Desk memanggil `frappe.utils.dict(keys, values)`. Bentuk lain (misalnya `keys` hilang) memecahkan list
view.

### 2.13 Tipe JSON per nilai [oracle]

Konversinya dua tahap. Pertama mysqlclient (`MySQLdb`, lihat gaps C3) dengan `CONVERSION_MAP` (`NEWDECIMAL → float`, `DATETIME → get_datetime`).
Lalu orjson dengan `OPT_PASSTHROUGH_DATETIME`, sehingga tanggal lewat `json_handler` (`str(obj)`).

| Kolom (MariaDB) | Contoh field | JSON | Catatan |
| --- | --- | --- | --- |
| `varchar`/`text`/`longtext` | `name`, `title`, `status`, `_assign` | string, atau `null` bila NULL | `_assign` tetap string JSON mentah `"[\"Administrator\"]"` |
| `datetime(6)` | `creation`, `modified` | `"2026-12-07 07:49:49.085406"` | mikrodetik 0 → `"2026-12-07 00:00:00"` tanpa pecahan [oracle, DocType] |
| `date` | `posting_date` | `"2026-12-31"` atau `null` | |
| `int`/`tinyint` | `qty`, `idx`, `docstatus` | integer | `docstatus` bukan bool |
| `decimal(21,9)` | `rate`, `amount` | float: `0.0`, `3000.5`, `12.345678901` | 0 → `0.0`, bukan `0` |
| hitungan | `_comment_count` | integer | |
| `get_count` | — | integer, atau `message` absen | |

`null` vs `""`: NULL selalu menjadi `null`, sedangkan string kosong yang tersimpan tetap `""`. Dokumen KT Simple
baru dari Desk punya `_user_tags`, `_assign`, dan `_liked_by` NULL, jadi nilainya `null`.

### 2.14 Yang dipanggil Desk di alur slice [oracle: HAR + source JS]

Saat membuka `/desk/kt-simple` (HAR #124–#128), sesudah `getdoctype` dan `get_list_settings`:

1. `GET reportview.get_list` untuk `List Filter` → `{"message":[]}`. Argumennya:
   - 9 field;
   - `filters={"reference_doctype":"KT Simple"}`;
   - `or_filters=[["for_user","=","Administrator"],["for_user","=",""]]`;
   - `order_by="is_standard desc, layout_order asc, filter_name asc"`;
   - `limit=200`.
2. `QUERY reportview.get` untuk KT Simple:
   - `fields`: `std_fields_list` (`name owner creation modified modified_by _user_tags _assign _liked_by docstatus
     idx`), lalu field `in_list_view` yang bertipe nilai dan terbaca (`title qty rate`), lalu field bernama `status`.
     Semuanya dalam bentuk `` `tabKT Simple`.`f` ``. `title_field` dan `sort_by` sudah termasuk.
     `enabled`/`disabled`/`color` tidak ada di meta, jadi dilewati.
   - `filters=[]`: user settings `List.filters` kosong, dan `is_large_table` false sehingga tidak ada filter
     otomatis `creation Timespan last 90 days`.
   - `order_by` = `` `tabKT Simple`.`creation` desc ``, dari `sort_field`/`sort_order` meta.
   - `start=0`, `page_length=20`. Viewport Playwright 1280×720; `innerHeight > 1180` akan memberi 100.
   - `view=List` (dibuang server).
   - `group_by=` kosong. Desk mengisinya `` `tabKT Simple`.`name` `` hanya bila ada filter child table.
   - `with_comment_count=1`, karena `list_view_settings` bernilai `{}` yang truthy.
3. Dua kali `QUERY user_settings.save` (topik meta).
4. `GET reportview.get_count?doctype=KT Simple&filters=[]&fields=[]&distinct=false&limit=1001` →
   `{"message":3}` di HAR.

Endpoint terkait yang tidak dipanggil di alur slice:

- `listview.get_group_by_count` (QUERY), hanya saat dropdown filter sidebar dibuka.
- `reportview.get_sidebar_stats` (GET), hanya dari dropdown tag.
- `reportview.get` dengan filter `name in [...]`, yang hanya muncul dari event realtime `list_update`. Socket.io M1
  tidak mengirim event.
- Filter standar (`title`, `status`), yang hanya terkirim bila user mengisi kotak filter.

## 3. Contoh request/response nyata dari oracle

Semua contoh ditangkap 7 Des 2026 dengan `curl` ke `http://127.0.0.1:8020` + `Host: oracle.localhost`, sesudah
login Administrator. `sid` dan CSRF disamarkan.

Header nginx (`Server`, `Date`, `Connection`, `X-Frame-Options`, `Strict-Transport-Security`,
`X-Content-Type-Options`, `X-XSS-Protection`, `Referrer-Policy`, `Vary`) dihilangkan dari kutipan. Tanpa
`Accept-Encoding`, nginx mengirim `Content-Length`. Di HAR (browser), JSON besar dikirim dengan
`Content-Encoding: gzip` + `Transfer-Encoding: chunked`.

### 3.1 `QUERY reportview.get` (body HAR, filter dipersempit ke seed agar stabil) [oracle]

```http
QUERY /api/method/frappe.desk.reportview.get HTTP/1.1
Host: oracle.localhost
Accept: application/json
Content-Type: application/x-www-form-urlencoded; charset=UTF-8

doctype=KT+Simple&fields=%5B%22%60tabKT+Simple%60.%60name%60%22%2C%22%60tabKT+Simple%60.%60owner%60%22%2C%22%60tabKT+Simple%60.%60creation%60%22%2C%22%60tabKT+Simple%60.%60modified%60%22%2C%22%60tabKT+Simple%60.%60modified_by%60%22%2C%22%60tabKT+Simple%60.%60_user_tags%60%22%2C%22%60tabKT+Simple%60.%60_assign%60%22%2C%22%60tabKT+Simple%60.%60_liked_by%60%22%2C%22%60tabKT+Simple%60.%60docstatus%60%22%2C%22%60tabKT+Simple%60.%60idx%60%22%2C%22%60tabKT+Simple%60.%60title%60%22%2C%22%60tabKT+Simple%60.%60qty%60%22%2C%22%60tabKT+Simple%60.%60rate%60%22%2C%22%60tabKT+Simple%60.%60status%60%22%5D&filters=%5B%5B%22KT+Simple%22%2C%22name%22%2C%22like%22%2C%22kt-simple-seed-%25%22%5D%5D&order_by=%60tabKT+Simple%60.%60creation%60+desc&start=0&page_length=20&view=List&group_by=&with_comment_count=1
```

Body HAR asli identik kecuali `filters=%5B%5D` (`[]`). Di sini `filters` terdekode menjadi
`[["KT Simple","name","like","kt-simple-seed-%"]]`.

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 666
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 06:16:47 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax

{"message":{"keys":["name","owner","creation","modified","modified_by","_user_tags","_assign","_liked_by","docstatus","idx","title","qty","rate","status","_comment_count"],"values":[["kt-simple-seed-3","Administrator","2026-12-07 07:49:49.085406","2026-12-07 07:49:49.085406","Administrator",null,null,null,0,0,"Gamma",3,3000.5,"Open",0],["kt-simple-seed-2","Administrator","2026-12-07 07:49:49.083719","2026-12-07 07:49:49.083719","Administrator",null,null,null,0,0,"Beta",2,2000.5,"Open",0],["kt-simple-seed-1","Administrator","2026-12-07 07:49:49.081963","2026-12-07 07:49:49.081963","Administrator",null,null,null,0,0,"Alpha",1,1000.5,"Open",0]],"user_info":{}}}
```

Replay body HAR persis (`filters=[]`) memberi bentuk yang sama dengan 15 baris, karena dokumen riset agen lain ikut
terbaca. Dua contoh barisnya:

- `["tk454vjvd4","Administrator","2026-12-07 11:12:48.479909","2026-12-07 11:12:48.479909","Administrator",null,null,null,0,0,"research-reportview-1",4,12.5,"Open",0]`
- `[…,"research-lifecycle-1",7,12.345678901,"Closed",0]`

Varian yang diverifikasi dengan body yang sama:

| Varian | Status | Hasil |
| --- | --- | --- |
| tanpa header CSRF (QUERY) | 200 | sama |
| `GET` dengan argumen di query string + `_=123` | 200 | sama |
| `POST` form tanpa CSRF | 400 | `{"exc_type":"CSRFTokenError","_server_messages":"[…\"Invalid Request\"…]"}` |
| `POST` JSON + CSRF, `fields` list asli | 200 | `{"message":{"keys":["name","_comment_count"],"values":[["kt-simple-seed-1",0]],"user_info":{}}}` |
| `QUERY` JSON, `filters` dict, `with_comment_count: true` | 200 | `{"message":{"keys":["name","_comment_count"],"values":[["kt-simple-seed-2",0]],"user_info":{}}}` |

### 3.2 Hasil kosong [oracle]

```http
QUERY /api/method/frappe.desk.reportview.get HTTP/1.1
Content-Type: application/x-www-form-urlencoded; charset=UTF-8

doctype=KT+Simple&fields=%5B%22%60tabKT+Simple%60.%60name%60%22%5D&filters=%5B%5B%22KT+Simple%22%2C%22title%22%2C%22%3D%22%2C%22zzz%22%5D%5D&order_by=%60tabKT+Simple%60.%60creation%60+desc&start=0&page_length=20&view=List&group_by=&with_comment_count=1
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 14
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 06:16:47 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax

{"message":[]}
```

### 3.3 `user_info` dan `_comment_count` terisi [oracle, bench console]

Dokumen riset `tk454vjvd4` (`research-reportview-1`) diberi sementara `_assign='["Administrator"]'` dan `_comments`
berisi dua entri lewat `db.set_value(..., update_modified=False)`, lalu dikembalikan ke NULL. Hasil `reportview.get`
(fields `name,_assign,posting_date`, `with_comment_count=1`):

```json
{"keys": ["name", "_assign", "posting_date", "_comment_count"],
 "values": [["tk454vjvd4", "[\"Administrator\"]", "2026-12-07", 2]],
 "user_info": {"Administrator": {"fullname": "Administrator", "image": null, "name": "Administrator",
                                 "email": "admin@example.com", "time_zone": "Asia/Jakarta"}}}
```

### 3.4 `get_count` [oracle]

```http
GET /api/method/frappe.desk.reportview.get_count?doctype=KT%20Simple&filters=%5B%5D&fields=%5B%5D&distinct=false&limit=1001 HTTP/1.1
Host: oracle.localhost
Accept: application/json
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 14
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 06:16:38 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax

{"message":15}
```

Dengan `limit=3` (hitungan terpotong tepat di batas):

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 13
Cache-Control: private,max-age=600,stale-while-revalidate=10800
Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 06:09:19 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax

{"message":3}
```

Varian lain:

- `POST` form + CSRF dengan `limit=0` → 200, `Cache-Control` default, `{"message":10}` (saat itu ada 10 baris).
- `PATCH` → 403 `PermissionError`.

### 3.5 `get_list` [oracle]

Request HAR (List Filter) diulang:

```http
GET /api/method/frappe.desk.reportview.get_list?fields=%5B%22name%22%2C%22filter_name%22%2C%22for_user%22%2C%22is_standard%22%2C%22filters%22%2C%22columns%22%2C%22sort_field%22%2C%22sort_order%22%2C%22route_signature%22%5D&filters=%7B%22reference_doctype%22%3A%22KT%20Simple%22%7D&or_filters=%5B%5B%22for_user%22%2C%22%3D%22%2C%22Administrator%22%5D%2C%5B%22for_user%22%2C%22%3D%22%2C%22%22%5D%5D&order_by=is_standard%20desc%2C%20layout_order%20asc%2C%20filter_name%20asc&limit=200&doctype=List%20Filter&_=1796610075660 HTTP/1.1
Host: oracle.localhost
Accept: application/json
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 14
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<REDACTED>; Expires=Mon, 14 Dec 2026 06:10:47 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax

{"message":[]}
```

Bentuk tak terkompresi untuk KT Simple
(`?doctype=KT%20Simple&fields=["name","title","qty","rate","creation","posting_date"]&limit=3`):

```json
{"message":[{"name":"mbjedinsj9","title":"research-lifecycle-2","qty":2,"rate":0.0,"creation":"2026-12-07 11:00:24.329129","posting_date":null},{"name":"li6peim4bc","title":"research-insert-2","qty":3,"rate":0.0,"creation":"2026-12-07 10:59:03.005858","posting_date":null},{"name":"jqm4puca6d","title":"research-lifecycle-1","qty":7,"rate":12.345678901,"creation":"2026-12-07 10:56:05.456868","posting_date":"2026-12-31"}]}
```

Dengan `with_comment_count=1`: `{"message":[{"name":"mbjedinsj9","_comment_count":0},{"name":"li6peim4bc","_comment_count":0}]}`.

### 3.6 Error [oracle]

| Request | Status | `exc_type` | Pesan |
| --- | --- | --- | --- |
| field `` `tabKT Simple`.`nope` `` | 417 | `DataError` | `Field not permitted in query: tabKT Simple.nope` (di `exception` dan `_server_messages`) |
| `page_length=-1` | 500 | `TypeError` | `Limit must be a non-negative integer` |
| `page_length=abc` atau `0` | 200 | — | tanpa LIMIT (semua baris) |
| `doctype=KT Nope` | 404 | `DoesNotExistError` | — |
| filter bersarang `[[…],"or",[…]]` | 404 | `DoesNotExistError` | `DocType o not found` (pesan dari bench console) |
| `docstatus=0` | 500 | `TypeError` | `DatabaseQuery.execute() got an unexpected keyword argument 'docstatus'` |
| `order_by` berisi `(select 1)` | 417 | `ValidationError` | `Invalid field format in Order By: (select 1). Use 'field', 'link_field.field', or 'child_table.field'.` (bench console; status diambil dari kelas exception) |

Bentuk body error 417 (traceback `exc` dipotong; DEV-1 berlaku untuk Karat):

```json
{"exception": "frappe.exceptions.DataError: Field not permitted in query: tabKT Simple.nope",
 "exc_type": "DataError",
 "exc": "[\"Traceback (most recent call last):\\n ...\"]",
 "_server_messages": "[\"{\\\"message\\\":\\\"Field not permitted in query: tabKT Simple.nope\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<hash>\\\"}\"]"}
```

## 4. Query DB yang terlibat

### 4.1 SQL nyata dari oracle [oracle]

SQL ditangkap dengan membungkus `frappe.db.sql` di bench console. Pypika menulis integer sebagai literal dan string
sebagai `%(paramN)s`. Karat cukup menghasilkan SQL yang setara secara semantik dan selalu memakai bind.

`reportview.get` HAR:

```sql
SELECT `name`,`owner`,`creation`,`modified`,`modified_by`,`_user_tags`,`_assign`,`_liked_by`,`docstatus`,`idx`,
       `title`,`qty`,`rate`,`status`,`_comments`
FROM `tabKT Simple` ORDER BY `creation` DESC LIMIT 20
```

`get_count` HAR (`limit=1001`) dan `limit=0`:

```sql
SET STATEMENT max_statement_time=1 FOR SELECT COUNT(*) FROM (SELECT `name` FROM `tabKT Simple` LIMIT 1001) `sq0`
SELECT COUNT(*) FROM (SELECT `name` FROM `tabKT Simple`) `sq0`
```

`get_list` List Filter HAR:

```sql
SELECT `name`,`filter_name`,`for_user`,`is_standard`,`filters`,`columns`,`sort_field`,`sort_order`,`route_signature`
FROM `tabList Filter`
WHERE `reference_doctype`=%(param1)s AND (`for_user`=%(param2)s OR `for_user` IS NULL OR `for_user`=%(param3)s)
ORDER BY `is_standard` DESC,`layout_order` ASC,`filter_name` ASC LIMIT 200
-- param1='KT Simple', param2='Administrator', param3=''
```

Varian `get` (fields `name,title,qty,rate,status`, `with_comment_count=1`):

| Input | WHERE / klausa |
| --- | --- |
| `[["KT Simple","status","=","Open"]]`, `[["status","=","Open"]]`, `{"status":"Open"}` | `` WHERE `status`=%s `` (ketiganya identik) |
| `like "%Alp%"` | `` WHERE `title` LIKE %s `` |
| `title = ""` | `` WHERE `title` IS NULL OR `title`=%s `` (`''`) |
| `title != "x"` | `` WHERE IFNULL(`title`,%s)<>%s `` (`''`,`'x'`) |
| `qty = 0` | `` WHERE `qty`=0 `` |
| `user is set` | `` WHERE `user`<>%s `` (`''`) |
| `name in [a,b]` | `` WHERE `name` IN (%s,%s) `` |
| `status not in []` | `` WHERE IFNULL(`status`,%s) NOT IN (%s) `` (`''`,`''`) |
| `creation > "2026-12-07"` | `` WHERE `creation`>%s `` (string apa adanya) |
| `posting_date between [d1,d2]` | `` WHERE `posting_date` BETWEEN %s AND %s `` |
| `start=2,page_length=2` | `LIMIT 2 OFFSET 2` |
| `start=3,page_length=0` | `LIMIT 18446744073709551615 OFFSET 3` |
| `order_by` absen | `` ORDER BY `creation` DESC `` |
| `order_by=""` | tanpa ORDER BY |
| `with_comment_count=0` | tanpa kolom `_comments` |
| `fields=[status]`, `distinct=1` | `` SELECT DISTINCT `status` … `` tanpa `_comments`; key tanpa `_comment_count` |
| `` group_by=`tabKT Simple`.`status` `` | `` SELECT `status` … GROUP BY `status` ORDER BY `creation` DESC `` |
| + `aggregate_function=count`, `aggregate_on_field=name` | `` SELECT `status`,COUNT(`name`) `_aggregate_column` … `` |

### 4.2 Urutan query per request [source + oracle]

`reportview.get` (Administrator, cache hangat):

1. Meta dan kolom tabel dibaca dari cache: `get_meta`, dan `table_columns::tabKT Simple` lewat
   `information_schema.columns` saat cache kosong [source].
2. SELECT utama (4.1) [oracle].
3. Hanya saat cache Redis `_user_settings` kosong:
   `` select data from `__UserSettings` where `user`=%s and `doctype`=%s `` [oracle]. Query ini datang dari
   `_save_user_settings` dan tidak memengaruhi respons.
4. Bila ada baris dengan `_assign`:
   `` SELECT `full_name`,`user_image`,`name`,`email`,`time_zone` FROM `tabUser` WHERE `name` IN (%s…) ORDER BY `creation` DESC ``
   [oracle].

`get_count` menjalankan satu query hitung. `get_list` hanya menjalankan SELECT utama, ditambah langkah 1 dan 3.

### 4.3 Tabel dan kolom [oracle, `SHOW COLUMNS`]

`tabKT Simple`:

- Kolom standar: `name varchar(140) PK`, `creation datetime(6) MUL`, `modified datetime(6)`, `modified_by`,
  `owner varchar(140)`, `docstatus tinyint(4) NOT NULL 0`, `idx int(11) NOT NULL 0`.
- Kolom DocType: `title varchar(140)`, `qty int(11) NOT NULL 0`, `rate decimal(21,9) NOT NULL 0`,
  `amount decimal(21,9) NOT NULL 0`, `status varchar(140) DEFAULT 'Open'`, `posting_date date`, `user varchar(140)`,
  `notes longtext`, `secret_note varchar(140)`.
- Kolom optional: `_user_tags text`, `_comments text`, `_assign text`, `_liked_by text`. Tidak ada `_seen`
  (`track_seen=0`).
- Index: PRIMARY (`name`) dan `creation`.

`tabList Filter`:

- Kolom: kolom standar ditambah `filter_name`, `reference_doctype`, `is_standard tinyint`, `module`,
  `layout_order int`, `sort_field`, `sort_order`, `for_user`, `route_signature text`, `filters longtext`,
  `columns longtext`, `_user_tags`, `_comments`, `_assign`, `_liked_by`.
- Isi: 0 baris.

`__UserSettings` tidak punya baris untuk KT Simple. Pengaturan list hanya ada di cache Redis sampai
`sync_user_settings` berjalan.

## 5. Kebutuhan M1

### 5.1 Wajib nyata

1. **Registry method**:
   - Daftarkan `frappe.desk.reportview.get`, `.get_count`, dan `.get_list` dengan method HTTP `GET POST PUT DELETE
     QUERY`. Method lain → 403 `PermissionError`.
   - `QUERY` diperlakukan aman: tanpa CSRF, transaksi di-rollback.
2. **Parsing argumen** (`form_dict`):
   - JSON body, *atau* query string + form body (form menimpa query string).
   - Dekode `+`, buang `_`, buang `DISALLOWED_PARAMS`.
   - Konversi `parse_json` (2.3), termasuk menerima nilai JSON asli dari body JSON.
3. **`get` untuk KT Simple dengan argumen HAR**:
   - **fields**: dukung field `` `tabKT Simple`.`f` `` dan field polos. Validasi terhadap meta: field standar,
     optional, `child_table_fields`, atau docfield bernilai. `_comments` dibuang. Field tak dikenal → `DataError` 417
     dengan pesan oracle.
   - **filters**: minimal `[]`, `null`, list kondisi 3/4 elemen, dan dict. Operator `= != < > <= >= like not like in
     not in is`, dengan aturan IFNULL compat 2.8. Desk tidak mengirim filter di alur slice. Namun `name in [...]`
     (realtime) dan filter standar `title like`/`status =` adalah langkah berikutnya, dan biayanya kecil karena
     mesinnya sama dengan `get_list`.
   - **order_by**: bentuk eksplisit (`` `tabX`.`f` dir ``, `f dir`, multi koma, tanpa arah = ASC). Absen = default
     meta; `""` = tanpa ORDER BY.
   - **paging**: `start`/`page_length`/`limit` dengan semantik 2.5–2.6. 0 berarti tanpa limit; offset tanpa limit
     memakai `MAX_LIMIT`.
   - **with_comment_count**: tambahkan kolom `_comments` bila ada di tabel dan tanpa `group_by`; `_comment_count`
     menjadi key terakhir.
   - **compress** persis:
     - hasil kosong → `[]`;
     - `keys` urut SELECT tanpa duplikat;
     - `user_info` dari `_assign` (query `tabUser` 4.2). Alur slice tidak pernah membuat assignment, tetapi
       implementasinya kecil dan menghindari stub.
   - **Tipe JSON** 2.13. Sudah tersedia di `karat_core::Value::to_json` dan `karat_db::decode_row`.
4. **`get_count`**:
   - Subquery `COUNT(*)`, dengan `LIMIT n` bila `limit > 0`. `distinct` lewat `sbool`.
   - Timeout 1 detik; error 1969 → body tanpa `message`.
   - `Cache-Control: private,max-age=600,stale-while-revalidate=10800` bila `count == limit` atau timeout.
5. **`get_list`**: mesin yang sama, tanpa `compress`. Harus melayani panggilan List Filter:
   - dict `filters`;
   - `or_filters` dengan `for_user = ''` → `IS NULL OR = ''`;
   - `order_by` multi kolom dan `limit=200`.

   Ini butuh meta `List Filter` dari DB (pemuat meta generik FR-META-1).
6. **Header**: `Cache-Control` default `no-store,no-cache,must-revalidate,max-age=0` yang bisa ditimpa handler, dan
   `Content-Type: application/json`.

### 5.2 Boleh stub atau ditunda (daftarkan di `docs/stubs.md`)

| Endpoint / fitur | Perilaku M1 | Alasan aman | Dihapus di |
| --- | --- | --- | --- |
| Permission di mesin query (`check_select_permission`, `apply_field_permissions`, `add_permission_conditions`, masking) | Dilewati, hanya untuk `Ctx.user == "Administrator"`. User lain → 403 `PermissionError` "Insufficient Permission for {doctype}" | Untuk Administrator, upstream memberi semua field tanpa kondisi (diverifikasi: `secret_note` terbaca, SQL tanpa WHERE tambahan). Menolak user lain mencegah kebocoran | M2 (FR-PERM-5) |
| `_save_user_settings` dari `reportview` | Tidak dijalankan | Upstream selalu gagal diam-diam (2.5 langkah 10). Satu-satunya efeknya mengisi cache Redis Python yang tidak dipakai Karat | Tidak perlu: ini bukan stub, cukup dicatat di `deviations.md` bila mau |
| `with_link_titles`, `group_by` + `aggregate_*`, field/filter child table dan `link.field`, filter bersarang di Engine, `timespan`/`previous`/`next`, operator nested set, `regex`, virtual doctype, `add_total_row`, field `*` | Ditolak eksplisit dengan `ValidationError` 417 "Karat M1 belum mendukung: …" | Tidak dipicu alur slice (HAR). Menolak lebih aman daripada mengirim data salah | M2 |
| `reportview.get_sidebar_stats`, `reportview.get_stats`, `listview.get_group_by_count` | Tidak didaftarkan; dijawab seperti method tak dikenal (FR-API-4) | Hanya dipanggil saat dropdown sidebar dibuka; tidak ada di HAR maupun `desk-slice.spec.ts` | M4 (FR-DESK-4) |

Satu alternatif **tidak** disarankan: stub `get_list` List Filter berupa `{"message":[]}`. Bentuknya memang sama
dengan oracle untuk fixture ini (`tabList Filter` 0 baris). Namun mesin yang sama sudah wajib untuk `get`, jadi stub
tidak menghemat pekerjaan, dan akan menyembunyikan data bila suatu saat ada List Filter.

## 6. Jebakan dan kasus tepi

1. **Nama kelas menyesatkan.** `DatabaseQuery` di reportview adalah `model/qb_query.py`, bukan
   `model/db_query.py`. Port dari `db_query.py` akan menghasilkan SQL dan urutan default yang berbeda.
2. **`order_by` absen vs kosong.** Absen → urutan meta; `""` → tanpa `ORDER BY`, sehingga urutan MariaDB tidak
   terjamin [oracle].
3. **Arah default ASC** untuk `order_by` tanpa arah (compat), padahal default meta biasanya DESC [oracle].
4. **`distinct` di `get` tidak di-`sbool`.** `distinct=false` (string) menghasilkan `SELECT DISTINCT`, dan
   `_comment_count` hilang bila `name` tidak di-SELECT [oracle]. `get_count` memakai `sbool`.
5. **Argumen liar → 500.** Semua key selain `DISALLOWED_PARAMS` diteruskan ke `execute`. Key asing (`docstatus`,
   `foo`) → `TypeError` 500 [oracle untuk `docstatus`]. Agar error-nya identik, Karat butuh allowlist kwarg
   `execute` yang sama persis (M2).
6. **`page_length` 0 atau non-angka → tanpa LIMIT**, jadi seluruh tabel terbaca. Nilai negatif → 500 `TypeError`
   [oracle]. `limit` eksplisit menang atas `page_length`.
7. **`view` dibuang sebelum dipakai**, jadi `report_hide` tidak pernah menyaring field.
8. **`_comment_count` selalu ada bila `with_comment_count` efektif**, termasuk saat `group_by` (selalu 0) atau tabel
   tanpa kolom `_comments` [oracle untuk `group_by`]. Key ini tidak ada bila `distinct` tanpa `name`.
9. **Hasil kosong bukan `{keys:[],values:[]}`**, melainkan `[]` [oracle]. Desk menangani keduanya, tetapi difftest
   membandingkan bentuk.
10. **Key duplikat**: `fields` dengan kolom yang sama dua kali menghasilkan SELECT dua kali, tetapi satu key di
    posisi pertama [oracle]. `IndexMap::insert` di `decode_row` sudah berperilaku sama.
11. **Datetime**: `str(datetime)` hanya menulis mikrodetik bila tidak nol [oracle]. Date berformat `YYYY-MM-DD`.
12. **Decimal** dikonversi dengan `float(Decimal)`; 0 menjadi `0.0`.
    - Parse teks DECIMAL dengan `str::parse::<f64>()`, yang correctly rounded seperti `float()`. Jangan lewat
      `rust_decimal::to_f64`.
    - orjson menulis `1e+16` sedangkan serde_json `1e16`. Namun `decimal(21,9)` tidak pernah mencapai 1e16, jadi aman
      untuk kolom Frappe [oracle untuk orjson].
13. **IFNULL compat bergantung pada `frappe.client_cache`**: `_is_field_nullable` menganggap kolom nullable bila
    meta belum ter-cache. Perbedaannya hanya di teks SQL; hasil baris sama karena kolom non-nullable tidak berisi
    NULL. Karat memakai meta langsung.
14. **`validate_filters` reportview tidak paham filter bersarang.** Pada `[c,"or",c]`, string `"or"` dianggap kondisi
    4 elemen, lalu `get_meta("o")` → 404 `DocType o not found` [oracle]. Engine sendiri mendukung filter bersarang
    (dipakai `frappe.get_list` server-side).
15. **`get_count` timeout** menghasilkan body `{}` tanpa `message` (bukan `{"message":null}`), karena
    `handler.handle` hanya mengisi `message` bila hasil `is not None` [source]. `Cache-Control` private juga
    dipasang.
16. **Cache-Control private tidak memblok cookie.** Cookie hanya ditahan bila nilainya memuat `public` [oracle:
    `Set-Cookie` tetap terkirim].
17. **JSON body mengabaikan query string** [source], dan body form menimpa query string untuk key yang sama
    [source]. Perilaku key berulang dalam satu sumber belum diverifikasi.
18. **`_assign`/`_liked_by` berisi JSON string**, dan `compress` mem-`json.loads` `_assign` untuk `user_info`.
    `_assign` yang bukan JSON valid → exception 500 [source]. Filter `=` pada kolom ini menjadi `LIKE '%"v"%'`.
19. **Urutan saat nilai sama**: hanya `ORDER BY creation DESC`, tanpa tie-breaker `name`. Dokumen dengan `creation`
    sama bisa berbeda urutan antar server. Seed fixture punya `creation` yang berbeda di mikrodetik.
20. **`is_large_table`** (meta, `LARGE_TABLE_SIZE_THRESHOLD`) membuat Desk otomatis menambah filter
    `[dt,"creation","Timespan","last 90 days"]`. KT Simple kecil sehingga tidak terjadi. Meta Karat harus mengirim
    `is_large_table: false` agar tetap begitu (topik meta).
21. **`page_length` tergantung viewport** (`innerHeight > 1180` → 100). Viewport Playwright default 720 → 20.
22. **Filter tanggal**: nilai string tidak dinormalisasi kecuali untuk `between` (Date/Datetime) dan field Date
    dengan nilai `datetime`. `creation > "2026-12-07"` dibandingkan MariaDB apa adanya [oracle].
23. **Pesan `DataError` memakai keluaran `sql_metadata`** (`tabKT Simple.nope`, tanpa backtick), bukan string asli
    field [oracle].
24. **Header `X-Frappe-Doctype` dan `X-Frappe-CMD`** dikirim Desk, tetapi tidak dibaca jalur ini [source].

## 7. Usulan desain Rust

**Status (tahap S7, 7 Des 2026):** terimplementasi di `karat_db::query` (mesin, sea-query sesuai D-6, bukan
renderer sendiri seperti usulan 7.2) dan `karat_desk::reportview`; antarmukanya di
[interfaces.md](interfaces.md) "Mesin query dan reportview". Bedanya dengan usulan di bawah: filter dibangun
langsung menjadi `sea_query::Condition` (tanpa AST `Condition` sendiri), bentuk yang belum di-port dijawab D-4
(S-QUERY-02/03, bukan `ValidationError` 417), permission Administrator menghitung field yang diizinkan dari meta
(S-QUERY-01), dan `_save_user_settings` di-port sebagai pemanggilan `get_user_settings` (efek cache). Rujukan
`CONVERSION_MAP` di §1.2 ada di `database/mariadb/mysqlclient.py` (gaps C3).

### 7.1 Pembagian crate

- `karat-db::list_query`: AST query list, render SQL berparameter, dan eksekusi. Modul ini tidak tahu HTTP. Di M1
  juga dipakai `frappe.get_list`/`get_all` server-side, misalnya untuk docinfo `getdoc` dan user_info.
- `karat-meta`: `DocMeta` dengan `has_field`, `get_field`, `sort_field/sort_order`, `valid_columns`,
  `is_nullable(fieldname)`, dan `ifnull_fallback(fieldname)`. Dua yang terakhir adalah port
  `_is_field_nullable`/`_get_ifnull_fallback` yang membaca meta langsung.
- `karat-desk::reportview`: `get`, `get_count`, `get_list`; parsing `form_dict` gaya `parse_json`, validasi gaya
  `validate_fields/validate_filters`, `compress`, dan `user_info`.
- `karat-http`: method registry (`frappe.desk.reportview.*` → handler), metode `QUERY`, `FormDict`, dan header
  respons per handler.
- `karat-perm`: di M1 hanya guard Administrator. Di M2 modul ini menyuntikkan kondisi ke `ListQuery`.

### 7.2 Tipe inti (sketsa)

```rust
// karat-db/src/list_query.rs
pub struct ColumnRef { pub doctype: String, pub column: String }      // sudah dicocokkan ke meta

pub struct SelectItem { pub col: ColumnRef, pub alias: Option<String> }

pub enum SortDir { Asc, Desc }

pub enum OrderBy {
    MetaDefault,                         // argumen absen (sentinel "KEEP_DEFAULT_ORDERING")
    Explicit(Vec<(ColumnRef, SortDir)>), // tanpa arah = Asc (db_query_compat)
    Unordered,                           // order_by = "" atau None (get_count)
}

pub enum Op { Eq, Ne, Lt, Gt, Le, Ge, Like, NotLike, In, NotIn, IsSet, IsNotSet }

pub enum Operand { Null, One(Value), Many(Vec<Value>) }

pub struct Condition { pub col: ColumnRef, pub op: Op, pub value: Operand }

pub struct ListQuery {
    pub doctype: String,
    pub fields: Vec<SelectItem>,
    pub filters: Vec<Condition>,    // AND
    pub or_filters: Vec<Condition>, // satu grup OR, di-AND dengan filters
    pub order_by: OrderBy,
    pub limit: u64,                 // 0 = tanpa LIMIT
    pub offset: u64,                // >0 tanpa limit => LIMIT 18446744073709551615
    pub distinct: bool,
    pub comment_count: bool,        // tambah `_comments` di akhir SELECT bila kolomnya ada
}

#[derive(Debug, thiserror::Error)]
pub enum QueryError {
    #[error("Field not permitted in query: {0}")]
    FieldNotPermitted(String),                       // DataError, 417
    #[error("Invalid field format in Order By: {0}. Use 'field', 'link_field.field', or 'child_table.field'.")]
    InvalidOrderBy(String),                          // ValidationError, 417
    #[error("Limit must be a non-negative integer")]
    NegativeLimit,                                   // TypeError, 500 (tiru upstream)
    #[error("Karat M1 belum mendukung: {0}")]
    Unsupported(&'static str),                       // ValidationError, 417, terdaftar di stubs.md
    #[error(transparent)]
    Db(#[from] DbError),
}

impl ListQuery {
    /// SQL dengan placeholder `?`; identifier lewat `quote_ident`, nilai selalu bind (FR-DB-4).
    pub fn to_sql(&self, meta: &DocMeta) -> Result<(String, Vec<Value>), QueryError>;
    /// `SELECT COUNT(*) FROM (<inner tanpa ORDER BY>) sq0`, dengan prefix
    /// `SET STATEMENT max_statement_time=1 FOR ` bila `limit > 0`.
    pub fn to_count_sql(&self, meta: &DocMeta) -> Result<(String, Vec<Value>), QueryError>;
}
```

Render kondisi mengikuti 2.8:

- `Eq` dengan nilai kosong yang sama dengan fallback → `(col IS NULL OR col = ?)`.
- `Ne` dengan nilai = fallback → `col <> ?`.
- Kolom nullable lainnya → `IFNULL(col, ?) <op> ?`.
- `In`/`NotIn` kosong → `IN ('')`.

Setiap kondisi dibungkus kurung agar `OR` di dalamnya aman saat di-`AND`. Helper yang sudah ada (`karat_db::sql`
dengan placeholder `?`, `quote_ident`, `table_name`, `decode_row`) cukup. Belum perlu `sea-query`.

### 7.3 Handler `karat-desk::reportview`

```rust
pub struct ReportviewArgs {
    pub doctype: String,
    pub fields: Vec<RawField>,          // string (atau dict agregat -> Unsupported di M1)
    pub filters: Option<serde_json::Value>,
    pub or_filters: Option<serde_json::Value>,
    pub order_by: Option<String>,       // None = absen, Some("") = Unordered
    pub start: i64, pub page_length: i64, pub limit: Option<i64>,
    pub distinct: bool,                 // get: truthiness Python; get_count: sbool
    pub with_comment_count: bool,       // sbool lalu truthiness
    pub group_by: Option<String>,
}

impl ReportviewArgs {
    /// Port `get_form_params`: buang DISALLOWED_PARAMS dan `_`, `parse_json`, tolak kwarg yang tidak
    /// diterima `qb_query.DatabaseQuery.execute` (bentuk error M2: TypeError 500).
    pub fn from_form(form: &FormDict, mode: Mode) -> Result<Self, DeskError>;
}

pub async fn get(ctx: &mut Ctx, form: &FormDict) -> Result<ApiResponse, DeskError>;
pub async fn get_count(ctx: &mut Ctx, form: &FormDict) -> Result<ApiResponse, DeskError>;
pub async fn get_list(ctx: &mut Ctx, form: &FormDict) -> Result<ApiResponse, DeskError>;

/// `compress`: `rows` kosong -> `Json::Array(vec![])`.
fn compress(rows: Vec<Row>, user_info: serde_json::Map<String, Json>) -> Json;
```

Catatan implementasi:

- `ApiResponse` membawa `message: Option<Json>` (None → body `{}`) dan header tambahan, misalnya `Cache-Control`
  untuk `get_count`. Lapisan HTTP memasang header default dengan semantik `setdefault`, lalu handler boleh
  menimpanya.
- `with_comment_count`: setelah fetch, panggil `row.shift_remove("_comments")`, lalu
  `row.insert("_comment_count", Value::Int(n))`. Nilai `n` dari `serde_json::from_str::<Json>` →
  `as_array().map_or(0, Vec::len)`; error parse → 0.
- `user_info`: kumpulkan user dari `_assign` (parse JSON; error → `DeskError` 500 seperti upstream), jalankan satu
  query `tabUser` dengan `IN`, lalu bentuk objek `{fullname, image, name, email, time_zone}`.
- Validasi field: regex dari 2.7 di-port sebagai parser kecil, tanpa crate regex baru bila memungkinkan. Bentuk yang
  didukung: `` `tab<doctype>`.`<\w+>` ``, `tab<doctype>.<\w+>`, `<\w+>`, plus alias `as`. Di M1 doctype di dalam
  backtick harus sama dengan doctype utama; selain itu `Unsupported("field child table")`.
- Pesan `DataError` memakai bentuk `tab<Doctype>.<field>` untuk field ber-backtick, dan string asli untuk field
  polos.
- `Ctx` dioper eksplisit, tanpa `unwrap`/`expect`. Semua error lewat `thiserror` lalu dipetakan ke
  `exc_type`/status oleh `karat-core`.

### 7.4 HTTP

- axum `MethodFilter` tidak punya `QUERY`. Daftarkan `/api/method/{*cmd}` dengan `any(handler)`, lalu periksa
  `req.method().as_str()` terhadap daftar method per entri registry (`GET POST PUT DELETE QUERY`; seperti
  `whitelist`, GET menyiratkan QUERY).
- `FormDict`:
  - `Content-Type` JSON → hanya objek body.
  - Selain itu → query string lalu body `application/x-www-form-urlencoded`. Ini berlaku juga untuk `QUERY`, jadi
    parser body harus dipanggil eksplisit untuk method itu.
  - Buang `_`.
- `QUERY` masuk kelompok aman: tanpa CSRF, transaksi di-rollback.

### 7.5 Skenario difftest yang diusulkan (`scenarios/desk/`)

1. `reportview_get_har`: body HAR persis (`filters=[]`) → bandingkan seluruh `message` (dataset snapshot).
2. `reportview_get_empty`: filter tanpa hasil → `{"message":[]}`.
3. `reportview_get_filters`: list 4 elemen, 3 elemen, dan dict untuk `status=Open`; `title like`; `name in`.
4. `reportview_get_paging`: `start=2,page_length=2`; `page_length=0`; `order_by` absen vs `""`.
5. `reportview_get_invalid_field`: 417 `DataError` + `_server_messages`.
6. `reportview_get_count`: `limit=1001` dan `limit=<jumlah persis>` (cek `Cache-Control`), serta `limit=0` via POST.
7. `reportview_get_list_list_filter`: request HAR List Filter → `[]`.
8. `reportview_methods`: `QUERY` tanpa CSRF → 200, `POST` tanpa CSRF → 400, `PATCH` → 403.
