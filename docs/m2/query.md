# M2: mesin query lengkap dan utilitas DB (FR-DB-1..7)

Catatan riset untuk FR-DB-1 sampai FR-DB-7, jalur baca FR-API yang memakai mesin query, dan property test acceptance
M2. Ditulis 7 Des 2026 terhadap oracle v16.63.1 yang sedang berjalan dan `reference/frappe` (tag v16.63.1). Catatan
ini melanjutkan [docs/m1/reportview.md](../m1/reportview.md) (reportview, mode compat, IFNULL, `get_count`,
`compress`, tipe JSON); isi yang sudah ada di sana tidak diulang kecuali perlu.

Penanda:

- **[O]**: diverifikasi ke oracle, lewat `curl` ke `127.0.0.1:8020` atau `bench console` (SQL ditangkap dengan
  `frappe.qb.get_query(...).walk()`, `frappe.get_list(..., run=0)`, atau dengan membungkus `Database.sql`).
- **[S]**: hanya dari membaca source, belum diamati.
- **[K]**: diamati pada binary Karat M1 (`target/debug/karat`, build 16:29, DB pribadi `karat_m2query`).

Path source relatif ke `reference/frappe/frappe/`. Data oracle berubah selama riset (agen lain menambah dokumen
`research-*`), jadi contoh hasil dibatasi ke seed (`name like kt-simple-seed-%`) atau DocType inti.

## 1. Sumber upstream yang dibaca

### 1.1 Mesin query (`database/query.py`)

| Fungsi / konstanta | Baris | Isi |
| --- | --- | --- |
| `CORE_DOCTYPES` | 37–48 | `DOCTYPES_FOR_DOCTYPE` + Custom Field, Property Setter, Module Def, `__Auth`, `__global_search`, Singles, Sessions, Series |
| `IS_SET_EMPTY_VALUES` | 53–58 | numerik/Rating/Duration → 0, Time → `00:00:00`, Date/Datetime → None |
| `EscapedLikeCriterion` | 61–71 | `... ESCAPE '!'` |
| `_apply_date_field_filter_conversion` | 74–121 | datetime → date untuk field Date |
| `_apply_datetime_field_filter_conversion` | 124–159 | `between` pada creation/modified/Datetime: batas jadi 00:00:00 dan 23:59:59.999999 |
| regex | 165–207 | `COMMA_PATTERN`, `SIMPLE_FIELD_PATTERN`, `FUNCTION_CALL_PATTERN`, `ALLOWED_FIELD_PATTERN`, `FIELD_PARSE_REGEX`, `BACKTICK_FIELD_PARSE_REGEX`, `CHILD_TABLE_FIELD_PATTERN`, `MAX_LIMIT` |
| `FUNCTION_MAPPING`, `STAR_ALLOWED_FUNCTIONS`, `OPERATOR_MAPPING` | 210–242 | 17 fungsi, `*` hanya untuk COUNT, ADD/SUB/MUL/DIV |
| `Engine.get_query` | 246–392 | urutan langkah (2.2) |
| `Engine.apply_fields` | 394–443 | `_selects_own_name`, `_child_queries`, `_name_field_injected` |
| `Engine.apply_filters` / `apply_or_filters` / `apply_list_filters` / `apply_dict_filters` / `_apply_filter` | 445–552 / 554–579 / 581–592 / 594–600 / 602–616 | bentuk filter (2.4) |
| `Engine._build_criterion_for_simple_filter` | 618–818 | operator, nilai, IFNULL compat |
| `Engine._parse_nested_filters`, `_condition_to_criterion` | 820–866, 868–914 | filter bersarang |
| `Engine._validate_and_prepare_filter_field` | 916–1057 | resolusi field filter (backtick, titik, child otomatis) |
| `Engine.check_*_field_permission`, `_check_field_permission`, `_get_cached_permitted_fields`, `_get_filterable_fields` | 1059–1185 | permission per field |
| `Engine.parse_string_field`, `parse_fields`, `_parse_single_field_item` | 1187–1233, 1235–1282, 1284–1328 | |
| `Engine.apply_group_by`, `apply_order_by`, `_apply_default_order_by` | 1330–1367 | |
| `Engine._parse_backtick_field_notation`, `_validate_and_parse_field_for_clause`, `_validate_group_by`, `_validate_order_by` | 1369–1497 | |
| `Engine.check_select_permission`, `apply_field_permissions`, `get_user_permission_conditions`, `add_permission_conditions`, `get_link_table_alias`, `get_permission_conditions`, `get_permission_query_conditions`, `get_permission_type`, `requires_owner_constraint` | 1499–1841 | titik sambung permission (topik perm) |
| `Engine._get_field_doctype`, `_get_is_set_empty_value`, `_is_field_nullable`, `_get_ifnull_fallback`, `_should_apply_ifnull` | 1916–2082 | |
| `DynamicTableField.parse`, `ChildTableField`, `LinkTableField`, `ChildQuery` | 2085–2282 | join child/link dan child query |
| `get_nested_set_hierarchy_result` | 2285–2314 | `lft`/`rgt` |
| `_validate_select_field` | 2322–2348 | penolakan fungsi SQL mentah |
| `RawCriterion`, `CombinedRawCriterion` | 2351–2386 | kondisi SQL mentah dari hook |
| `SQLFunctionParser` | 2389–2623 | field dict fungsi/operator, validasi argumen dan alias |

### 1.2 Pendukung

| File: fungsi | Baris | Isi |
| --- | --- | --- |
| `database/operator_map.py`: `func_in`, `func_not_in`, `func_regex`, `func_between`, `func_is`, `func_timespan`, `OPERATOR_MAP`, `NESTED_SET_OPERATORS` | 38–163 | 21 operator + 5 nested set |
| `database/utils.py`: `FilterValue`, `DefaultOrderBy`, `NestedSetHierarchy`, `convert_to_value`, `get_doctype_name`, `get_doctype_sort_info` | 14–115 | |
| `model/qb_query.py`: `DatabaseQuery.execute`, `_add_comment_count`, `_save_user_settings`, `_handle_virtual_doctype` | 26–374 | dipakai `frappe.get_list/get_all` dan reportview |
| `model/db_query.py`: `DatabaseQuery.__init__` (deprecated), `get_between_date_filter`, `get_additional_filter_field`, `get_date_range` | 75–85, 1417–1482 | v16: kelas ini tidak dipakai jalur HTTP mana pun (1.4) |
| `query_builder/utils.py`: `get_query`, `mask_fields`, `execute_query`, `execute_child_queries`, `prepare_query` | 74–254 | `query.run(...)` = `execute_query` → `frappe.db.sql` |
| `utils/data.py`: `get_timespan_date_range`, `convert_type_for_between_filters`, `cast`, `add_to_date`, `get_first_day_of_week`, `get_quarter_ending`, `attach_expanded_links` | 910–1003, 2264–2276, 1062–1106, 283–322, 518–574, 600–618, 3082–3170 | |
| `__init__.py`: `get_list`, `get_all`, `get_value` | 1374–1434 | |
| `model/meta.py:get_default_df` | 970–981 | fieldtype field standar |
| pypika `terms.py:ArithmeticExpression.left_needs_parens/right_needs_parens` | ±1171–1212 | di container oracle (`env/lib/python3.14/site-packages/pypika`); aturan kurung label ekspresi |

### 1.3 Utilitas DB (`database/database.py`)

| Fungsi | Baris |
| --- | --- |
| `IFNULL_PATTERN` (`ifnull(` → `coalesce(` di setiap teks SQL) | 64, 264 |
| `sql` (`as_dict`, `as_list`, `pluck`, `update`, `debug`, `ignore_ddl`, log syntax error) | 201–367 |
| `fetch_as_dict`, `convert_to_lists` | 511–531 |
| `get`, `get_value`, `get_values`, `get_values_from_single`, `get_singles_dict` | 533–837 |
| `get_all`, `get_list` (alias) | 840–845 |
| `set_single_value`, `get_single_value`, `set_value` | 861–1017 |
| `commit`, `rollback(save_point=..., chain=...)`, `savepoint`, `release_savepoint` | 1224–1294 |
| `a_row_exists`, `exists`, `count`, `get_db_table_columns`, `get_table_columns`, `has_column`, `delete` | 1310–1513 |

### 1.4 Endpoint

| File: fungsi | Baris |
| --- | --- |
| `client.py`: `get_list`, `get_count`, `get_value`, `get_single_value` | 26–75, 78–91, 120–172, 175–180 |
| `api/__init__.py:handle` (`data` di respons, `DoesNotExistError` untuk rute tak dikenal) | 23–82 |
| `api/v1.py`: `document_list`, `url_rules` | 10–30, 146–154 |
| `api/v2.py`: `document_list`, `count`, `url_rules` | 81–162, 166–171, 288–332 |
| `desk/reportview.py`: `get`, `get_list`, `get_count`, `execute`, `get_form_params`, `validate_args`, `validate_fields`, `validate_filters`, `setup_group_by`, `is_standard`, `extract_fieldnames`, `get_parenttype_and_fieldname` | 32–358 |
| `utils/__init__.py:get_safe_filters` | 981–992 |
| `hooks.py:permission_query_conditions` (9 DocType) | 140–150 |

Test upstream yang dibaca untuk sintaks v16: `tests/test_query.py` (68 test; khususnya `test_implicit_join_query`
730, `test_child_field_syntax` 923, `test_nested_filters` 590, `test_nestedset` 777,
`test_like_filter_escapes_wildcards_with_backslash` 96, `test_sql_functions_in_fields`,
`test_arithmetic_operators_in_fields`, `test_between_datetime_expansion`, `test_timespan_datetime_expansion`).

## 2. Perilaku

### 2.1 Endpoint mana memakai jalur mana [O kecuali disebut]

v16 punya **satu** mesin: `database/query.py:Engine`. `model/db_query.py:DatabaseQuery` deprecated (warning
`2026-11-20`, baris 75–85) dan tidak dipanggil jalur HTTP mana pun; `query.py` hanya meminjam helper tanggalnya.
`frappe.get_list/get_all` dan reportview memakai `model/qb_query.py:DatabaseQuery`, yang memanggil Engine dengan
`db_query_compat=True`. Perbedaan yang terlihat dari luar ada pada mode, permission, urutan default, dan limit
default:

| Endpoint | Jalur | Mode | Permission | ORDER BY bila `order_by` absen | Limit default | `validate_args` reportview |
| --- | --- | --- | --- | --- | --- | --- |
| `frappe.desk.reportview.get`, `.get_list` | `get_form_params` → `qb_query.execute` | compat | ya | urutan meta (sentinel `KEEP_DEFAULT_ORDERING`) | tanpa (`page_length` 0/kosong) | ya |
| `frappe.desk.reportview.get_count` | `execute(run=0)` + `COUNT(*)` subquery | compat | ya | tanpa (`order_by=None`) | `limit` form | ya |
| `frappe.client.get_list` | `validate_args` → `frappe.get_list` | compat | ya | **tanpa ORDER BY** (`order_by=None`) | **20** | ya |
| `GET/QUERY /api/resource/<dt>` (v1) | `v1.document_list` → `frappe.call(client.get_list)` | compat | ya | tanpa | `limit` → `limit_page_length` → 20 | ya |
| `frappe.client.get_count` | isi `form_dict` → `reportview.get_count` | compat | ya | tanpa | `limit` form | ya |
| `frappe.client.get_value` | `has_permission(dt)` + `client.get_list(limit_page_length=1)`; Single: `db.get_values_from_single` | compat | ya | tanpa | 1 | ya |
| `frappe.client.get_single_value` | `has_permission(dt)` + `db.get_single_value` | Singles | DocType saja | — | — | tidak |
| `GET/QUERY /api/v2/document/<dt>` | `v2.document_list` → `frappe.qb.get_query` | **qb** | ya | **tanpa** | `limit`+1 (20) | **tidak** |
| `GET/QUERY /api/v2/doctype/<dt>/count` | `v2.count` → `reportview.get_count` | compat | ya | tanpa | `limit` form | ya |
| `/api/v2/method/<m>` | sama dengan v1 method, format respons/error v2 | | | | | |
| `frappe.get_all` (internal) | `ignore_permissions=True`, `limit_page_length=0` bila absen | compat | tidak | meta | tanpa | tidak |
| `frappe.db.get_value/get_values/exists/count/delete` (internal) | `frappe.qb.get_query` langsung | qb | tidak | lihat 2.9 | lihat 2.9 | tidak |

Konsekuensi penting: `frappe.client.get_list`, `/api/resource`, `/api/v2/document`, dan `frappe.client.get_value`
tanpa `order_by` **tidak punya ORDER BY**, jadi urutan baris = rencana MariaDB (praktisnya urutan PK `name` untuk
scan penuh). Contoh: `/api/resource/KT Simple` memberi seed-1, seed-2, seed-3 (bukan `creation desc`) [O]. FR-DB-5
("`creation desc` kecuali `sort_field`") hanya berlaku untuk jalur bersentinel (reportview, `frappe.get_list/get_all`
yang dipanggil tanpa `order_by`, `db.get_value` dengan filter list).

### 2.2 `Engine.get_query` [S + O]

Urutan (baris 282–392):

1. `user = user or session.user`; `apply_permissions = not ignore_permissions`. **Default Engine
   `ignore_permissions=True`** (berlawanan dengan `qb_query.execute` yang default `False`).
2. `parent_doctype` hanya dipakai bila `frappe.is_table(doctype)`.
3. Bila `apply_permissions`: `check_select_permission` (`has_permission(dt, "select", parent_doctype=...)`, gagal →
   403 `PermissionError` "Insufficient Permission for <strong>X</strong>", judul "Permission Error"), lalu
   `permission_doctype = parent_doctype or doctype`.
4. Mode `update`/`into`/`delete` membangun UPDATE/INSERT/DELETE (tanpa `apply_fields`); selain itu SELECT dan
   `apply_fields`.
5. `apply_filters(filters)`, lalu `apply_or_filters(or_filters)` (semua kriteria or di-OR jadi satu grup, di-AND).
6. `limit` truthy: harus `int >= 0` (bool lolos karena `bool` subclass `int`: `LIMIT True` [O]) → `LIMIT n`; selain
   itu `TypeError` "Limit must be a non-negative integer" (lewat `frappe.throw`, jadi ada `_server_messages`, 500).
7. `offset` truthy: sama ("Offset must be a non-negative integer"); tanpa `limit` → `LIMIT 18446744073709551615`.
8. `distinct` truthy → `SELECT DISTINCT`. `for_update` → `FOR UPDATE` (+`SKIP LOCKED` bila `skip_locked`, `NOWAIT`
   bila `wait=False`) [O].
9. `group_by` truthy → `apply_group_by`; `order_by` truthy → `apply_order_by` (sentinel → urutan meta).
   `order_by` `None`/`""` → tanpa ORDER BY.
10. `add_permission_conditions()` (WHERE tambahan dan, untuk child dengan `parent_doctype`, `JOIN` ke tabel parent).
11. Simpan `_doctype`, `_parent_doctype`, `_fields_list` untuk masking (`mask_fields` saat `run`).
12. Bila `_name_field_injected` dan (`distinct` atau `group_by` atau ada field agregat) → 417 `ValidationError`
    "Child table fields need 'name' in `fields` when using distinct or aggregate queries." [O].

Mode compat (`db_query_compat=True`) mengubah tiga hal (M1 §2.1): arah ORDER BY tanpa arah = ASC (qb: DESC [O]),
IFNULL pada kolom nullable, `None` untuk `in`/`not in` = `("",)`.

### 2.3 `fields` [O]

**Bentuk masukan** (`parse_fields`): falsy → `[]` (lalu `SELECT name`); `str` dipecah `COMMA_PATTERN` (koma di luar
kurung); list/tuple/set: `None` dilewati, string berkoma dipecah, item lain apa adanya; tipe lain → 417
`ValidationError` "Fields must be a string, list, tuple, pypika Field, or pypika Function".

**Item string** → `_validate_select_field` (di-cache `lru_cache`):

| Item | Hasil | Contoh SQL / error |
| --- | --- | --- |
| `*` | `table.star` | `SELECT *` |
| digit (`"1"`) | identifier | `` SELECT `1` `` → saat run 500 `OperationalError` `(1054, "Unknown column '1' in 'SELECT'")` |
| `ident(` (`FUNCTION_CALL_PATTERN`, ASCII) | 417 `ValidationError` | "SQL functions are not allowed as strings in SELECT: count(name). Use dict syntax like {'COUNT': '*'} instead." (juga `COUNT (*) as c`) |
| tidak cocok `ALLOWED_FIELD_PATTERN` | 403 `PermissionError` | "Invalid field format for SELECT: (select 1). Field names must be simple, backticked, table-qualified, aliased, or '*'." (juga `tabKT Simple.qty`, `a.b.c`, `name; drop table x`) |
| `a.b` | `DynamicTableField.parse` | link/child (di bawah); bukan field link/table → `parse_string_field` → 417 "Could not parse field: title.x" |
| `` `tabX`.`f` ``, `tabX.f` | `X[f]`; `X` = doctype utama → kolom utama | `X` lain dan `allow_tab_notation` → `ChildTableField` (join tanpa `parentfield`) |
| `f as a`, `` `f` AS `a b` ``, `f as 'T:x'` | alias dibersihkan dari `` ` " ' `` | `` `title` `T:x` `` |

**Item dict** (`_parse_single_field_item` → `SQLFunctionParser`):

- *Fungsi*: tepat satu key selain `as` (case-insensitive untuk `as`) dan key itu ada di `FUNCTION_MAPPING`
  (huruf besar persis): COUNT SUM AVG MAX MIN ABS EXTRACT LOCATE TIMESTAMP IFNULL CONCAT NOW NULLIF MONTHNAME QUARTER
  MONTH YEAR. Argumen: str → `_validate_string_argument`; list → tiap elemen; int/float → literal; `None` → tanpa
  argumen (`NOW()`; fungsi lain → 417 "Function COUNT requires arguments but none were provided"); tipe lain → 417
  "Invalid function argument type: dict. Only strings, numbers, lists, and None are allowed." (`True` lolos sebagai
  int: `COUNT(true)`).
- *Operator*: key `ADD SUB MUL DIV`, argumen wajib list 2 elemen (selain itu 417 "Operator ADD requires exactly 2
  arguments (left and right operands)"), boleh bersarang dengan fungsi.
- *Argumen string*: kosong → 417 "Empty string arguments are not allowed"; `*` hanya untuk COUNT (lainnya 417 "'*'
  is only allowed in COUNT SQL function(s)"); `'lit'`/`"lit"` → literal (jadi parameter); backtick
  `` `tabX`.`f` `` → `Table(tabX)[f]` setelah `check_select_field_permission`; digit → int; `^\w+$` → kolom tabel
  utama (cek permission select); selain itu 417 "Invalid argument format: name as x. Only quoted string literals or
  simple field names are allowed." (juga `fields.fieldtype`: fungsi **tidak** bisa merujuk child/link).
- *Alias*: harus `^\w+$` (417 "Invalid alias format: a b. Alias must be a simple identifier."); alias masuk
  `function_aliases` sehingga bisa dipakai di ORDER BY/GROUP BY.
- Dict lain = *child query* `{fieldname: [fields]}`: key huruf besar semua → 417 "Unsupported function or operator:
  FOO" (juga dua fungsi dalam satu dict: "Unsupported function or operator: COUNT"); nilai bukan list/tuple/set →
  417 "Child query fields for 'count' must be a list or tuple." (jadi `{"count": "*"}` huruf kecil berakhir di sini);
  `fieldname` bukan Table → objek `ChildQuery` setengah jadi yang diabaikan diam-diam (hanya `SELECT name`).
- `EXTRACT` rusak di upstream: `{"EXTRACT": ["YEAR", "creation"]}` → 500 `TypeError` "sequence item 0: expected str
  instance, NoneType found".

**Child dan link** (`DynamicTableField.parse`, hanya bila ada titik; alias diambil dari kemunculan ` as ` terakhir):

| Bentuk | Kelas | JOIN |
| --- | --- | --- |
| `` `tabChild`.`f` ``, `tabChild.f` (doctype ≠ utama) | `ChildTableField(parent_fieldname=None)` | `LEFT JOIN tabChild ON parent=utama.name AND parenttype='<utama>'` (tanpa `parentfield`) |
| `<table_field>.<f>` | `ChildTableField(parent_fieldname=table_field)` | + `AND parentfield='<table_field>'` |
| `<link_field>.<f>` | `LinkTableField` | `` LEFT JOIN `tab<Target>` `tab_<Target>_<n>` ON `tab_<Target>_<n>`.name = utama.<link_field> `` (+ kondisi permission target bila `apply_permissions`) |

- Alias tabel link `tab_<doctype>_<n>`: `n` dihitung per doctype target, dikunci per `(doctype, link_fieldname)`
  (`get_link_table_alias`), sehingga field/filter/order pada link yang sama berbagi satu join.
- Join child memakai `query.is_joined(table)`: join pertama yang menang. Bila `` `tabKT Child`.`item` `` muncul
  sebelum `items.qty`, join tidak punya kondisi `parentfield` [O].
- Bila ada join, pypika menulis semua kolom dengan namespace (`` `tabDocType`.`name` ``); tanpa join, tanpa
  namespace.
- `{child_table_field: [fields]}` (`ChildQuery`): SELECT utama hanya kolom biasa; bila tidak ada `name`, `name`
  disisipkan di akhir lalu dibuang dari hasil (`_name_field_injected`). Setelah query utama, satu query per child:
  `get_query(child, fields=[*fields, "parent", "parentfield"], filters={parenttype, parentfield, parent in
  names}, order_by="idx asc")` (mode qb, `ignore_permissions=True`), lalu hasil ditempel sebagai list di key
  `<fieldname>`; `parent`/`parentfield` dibuang bila tidak diminta [O, `test_child_field_syntax`]. Contoh hasil:
  `{"name": "KT Child", "fields": [{"fieldname": "item", "idx": 1}, ...]}`.

**Permission field** (`apply_field_permissions`, hanya bila `apply_permissions`): Field tidak diizinkan dibuang
diam-diam (bukan error); `*` diekspansi dari `set` Python (urutan acak per proses, DEV-14); field fungsi/Term lolos
(argumennya dicek saat parse); child dibuang bila parent hanya `select` atau permlevel field table tidak diakses;
link dibuang bila field link tidak diizinkan atau target tidak bisa `select`/`read`. Bila semua dibuang → `SELECT
name`.

### 2.4 `filters` dan `or_filters`

**Bentuk** (`apply_filters`) [O]:

| Masukan | Hasil |
| --- | --- |
| `None` | tanpa WHERE |
| `str`/`int`/`bool` (`FilterValue`) | `{"name": convert_to_value(v)}` → `` `name`=v `` (`True` → `name=1`) |
| dict | tiap key: nilai list/tuple dibongkar `operator, value` (selain 2 elemen → 500 `ValueError` "too many values to unpack (expected 2, got 3)" / "not enough values ... got 1"); selain itu `=` |
| list 3/4 dengan `filters[1]` str operator dikenal | satu filter |
| list yang semua elemennya `FilterValue` | `name IN (...)`. Jebakan: `["KT Simple","qty",">",1]` (4 elemen, `filters[1]="qty"`) jadi `` `name` IN ('KT Simple','qty','>',1) `` |
| bersarang | `[[c],"or",[c]]`, `[[c,"and",c]]` (grup tunggal), atau diawali str → `_parse_nested_filters` |
| list kondisi | AND; elemen list → `apply_list_filters` (`[f,v]`, `[f,op,v]`, `[dt,f,op,v]`, `[dt,f,op,v,_]`, selain itu 500 `ValueError` "Unknown filter format: [...]"), dict/Criterion → rekursif, lainnya 500 `ValueError` "Invalid item type in filter list: int. Expected list, tuple, dict, or Criterion." |
| float/tipe lain | 500 `ValueError` "Unsupported filters type: float" |

**Bersarang** [O]: `[a,"or",b]` → `a OR b`; `[a,"and",b,"or",c]` → `(a AND b) OR c` (kiri ke kanan, tanpa
presedensi); kondisi di dalam boleh 2/3/4 elemen atau bersarang lagi. Error dibungkus `frappe.throw(_("Error parsing
nested filters: {0}. {1}"), exc=e)` sehingga `_server_messages` berisi **dua** pesan (asli lalu bungkus), status
417:

| Masukan | Pesan pertama |
| --- | --- |
| `["or", [...]]` | `Invalid start for filter condition: or. Expected a list or tuple.` |
| `[c,"xor",c]` | `Expected 'and' or 'or' operator, found: xor` |
| `[c,"or"]` | `Filter condition missing after operator: or` |
| `[c,"or","x"]` | `Invalid filter condition: x. Expected a list or tuple.` |
| `[[f,"=",1,2,3,4],"or",c]` | `Invalid simple filter format: ['qty', '=', 1, 2, 3, 4]` |

Pesan kedua: `Error parsing nested filters: <repr list Python>. <pesan pertama>` (repr Python: `['qty', '=', 1]`).

**`or_filters`**: diproses sama dengan `filters` tetapi dikumpulkan lalu di-OR. Bentuk bersarang di `or_filters`
menjadi satu kriteria, jadi `or_filters=[c1,"and",c2]` menghasilkan `c1 AND c2` [O].

**Resolusi field filter** (`_validate_and_prepare_filter_field`) [O]:

1. Ada backtick: harus `` `tabX`.`f` `` atau `` `tabX`.f ``; lainnya 417 "Filter fields have invalid backtick
   notation: `qty`" (judul "Invalid Filter"). `X` boleh doctype lain **tanpa join**: `` `tabUser`.`name` `` pada KT
   Simple → saat run 500 `OperationalError` `(1054, "Unknown column 'tabUser.name' in 'WHERE'")`.
2. Ada titik: `DynamicTableField.parse(allow_tab_notation=False)` → link/child dengan join; selain itu 417 "Invalid
   filter field format: a.b.c. Use 'fieldname' or 'link_fieldname.target_fieldname'." (juga `tabKT Simple.qty`).
3. Selain itu harus `^\w+$` (417 "Invalid characters in fieldname: q ty. Only letters, numbers, and underscores are
   allowed."). Lalu:
   - `doctype` diberikan dan ≠ utama: bila doctype itu child table utama → join child dengan `parentfield`; bila
     bukan child → `` `tabX`.`f` `` tanpa join (error 1054 saat run).
   - doctype tidak diberikan, utama bukan `CORE_DOCTYPES`, field bukan standar dan tidak ada di meta → cari di
     setiap child table (`get_table_fields(include_computed=True)`); pertama yang punya field itu → **join child
     otomatis** (`{"item": "x"}` pada KT Parent → `LEFT JOIN tabKT Child ... WHERE tabKT Child.item='x'`). Untuk
     `CORE_DOCTYPES` (DocType, DocField, ...) pencarian dilewati: `{"fieldname": "title"}` pada DocType →
     `` WHERE `fieldname`=... `` → 1054 saat run.

**Nilai** (`_build_criterion_for_simple_filter`):

- Hook `filters_config` (operator tambahan) dicek dulu; frappe dan karat_fixtures tidak mendefinisikannya [S].
- `convert_to_value`: bool → int, dict → `frappe.as_json` (indent 1: `'{\n "a": 1\n}'`) [O].
- `_assign`/`_liked_by`: `in`/`not in` dengan nilai truthy → OR (in) / AND (not in) dari kondisi `=`/`!=` per anggota
  truthy, ditambah satu kriteria `in`/`not in` untuk anggota kosong; `=`/`!=` → `like`/`not like` dengan pola
  `%<json.dumps(v) di-escape ! % _>%` dan `ESCAPE '!'` [O]. `= ""` → `LIKE ''` tanpa escape.
- `timespan`/`previous`/`next` → `between` lewat `get_date_range` (2.4.2).
- Nilai datetime pada field Date → date; `between` dengan list 2 → konversi Datetime (2.4.1); `between` dengan str
  → `get_between_date_filter` (2.4.1).
- list/tuple/set kosong → `("",)`; compat + `None` + `in`/`not in` → `("",)`.
- Nested set (2.4.3), `is` (2.4.4), lalu `OPERATOR_MAP[op.casefold()]` (operator tak dikenal → 500 `KeyError: '~'`;
  operator bukan str → 500 `AttributeError: 'int' object has no attribute 'lower'`).
- `value is None`: `!=` → `col != fallback` (fallback dari `_get_ifnull_fallback`, juga di mode qb: `title<>''`,
  `qty<>0`); operator lain → `col IS NULL` (termasuk `in None` di mode qb dan **timespan tak dikenal**, 2.4.2).
- Compat IFNULL: M1 §2.8 (aturan sama). Catatan baru: nama field untuk aturan IFNULL diambil dari string filter
  setelah titik terakhir **tanpa membuang backtick** (`` `tabKT Simple`.`qty` `` → `` `qty` ``), sehingga meta tidak
  ketemu dan kolom dianggap nullable dengan fallback `''` [O: `` IFNULL(`title`,'')<>'x' ``]. Untuk link/child,
  doctype yang dipakai tetap doctype utama: `user.full_name != x` → `` IFNULL(`tab_User_1`.`full_name`,'')<>'x' ``.

#### 2.4.1 Operator per nilai [O, mode qb kecuali disebut]

| Operator | Nilai | SQL |
| --- | --- | --- |
| `=` `!=` `<` `>` `<=` `>=` `=<` `=>` | skalar | `=`, `<>`, `<`, `>`, `<=`, `>=`, `<=`, `>=` |
| skalar | list/dict non-kosong | pypika menulis list apa adanya: `` `qty`=[1,2] `` → 500 `ProgrammingError` 1064 |
| `>` | `[]` | `("",)` → `` `qty`>('') `` (MariaDB: `''`=0, jadi baris `qty>0` ikut) |
| `in` | list | `IN (...)`; ada `""` atau `None` → `IN (..., '') OR col IS NULL` (`None` jadi `''`) |
| `in` | `"a,b"` | dipecah koma (tanpa trim) |
| `in` | `[]` | `IN ('') OR col IS NULL` |
| `in` | `None` | qb: `col IS NULL`; compat: `IFNULL(col,'') IN ('') OR IFNULL(col,'') IS NULL` |
| `in` | int | 500 `TypeError: 'int' object is not iterable` |
| `not in` | list | `NOT IN (...)`; `None` di dalam list tetap `null` (qb: `NOT IN ('x',null)` → tidak pernah benar); compat mengganti `None` dengan fallback |
| `not in` | `[]` / `None` | `NOT IN ('')` / qb `IS NULL` |
| `not in` | int | 500 `AttributeError: 'int' object has no attribute 'nodes_'` |
| `like` `not like` | str | `LIKE`/`NOT LIKE` (collation `utf8mb4_unicode_ci`: tidak peka huruf) |
| `regex` | str | `` `title` REGEX '...' `` → 500 `ProgrammingError` 1064 (MariaDB tidak kenal `REGEX`) |
| `ilike` | str | `ILIKE` → 500 `ProgrammingError` 1064 |
| `+` `-` `*` `/` | angka | `` WHERE `qty`+1 `` (ekspresi aritmetika sebagai kondisi: benar bila ≠ 0) |
| `between` | `[a,b]` | `BETWEEN a AND b` |
| `between` | `[a]` | `slice(a)` → `BETWEEN NULL AND a` |
| `between` | `[a,b,c]` | `slice(a,b,c)` → `BETWEEN a AND b` |
| `between` | `[a, None]` pada Datetime | `BETWEEN '<a 00:00>' AND null` |
| `between` | str (apa pun) | `get_between_date_filter(str)` mengabaikan isinya: dari dan sampai = **hari ini**. Field Datetime/`creation` (fieldtype default `Datetime` bila field tidak ada di meta) → `hari ini 00:00:00.000000` s.d. `23:59:59.999999`; field lain → `'YYYY-MM-DD'` ×2 [O: `qty between "1"` → `BETWEEN '2026-12-07' AND '2026-12-07'`] |
| `between` pada `creation`/`modified`/Datetime | `[d1,d2]` | `convert_type_for_between_filters`: str dengan spasi → `get_datetime` (dibiarkan), tanpa spasi → `getdate` + 00:00:00 / 23:59:59.999999; parse dateutil: `"01-12-2026"` → 2026-01-12, `"Dec 7 2026"` → `2026-12-07 00:00:00` (punya spasi, jadi tidak diperluas ke akhir hari) |
| `between` pada Date | `[d1,d2]` | nilai apa adanya (`'2026-12-01 10:00:00'` juga) |
| `is` | `set`/`not set` (cstr, case-insensitive) | 2.4.4 |
| `is` | lainnya (`x`, `None`) | 500 `ValueError` "`is` operator only supports `set` and `not set` as value" |
| `timespan` `Timespan` | str | 2.4.2 |
| `previous` `next` | `1 week`, `1 month`, `3 months`, `6 months`, `1 year` | 2.4.2; nilai lain → 500 `KeyError: '2 weeks'` |
| nested set | nama | 2.4.3 |
| `IN`, `Like`, `NOT IN` | | operator case-insensitive (`casefold`) |

#### 2.4.2 `timespan`, `previous`, `next` [O, hari ini 2026-12-07, minggu mulai Minggu]

`get_date_range(op, v)`: `previous`/`next` dipetakan `{"1 week":"week","1 month":"month","3 months":"quarter","6
months":"6 months","1 year":"year"}` lalu `last <x>`/`next <x>`; `get_timespan_date_range` berbasis `getdate()`
(tanggal sistem, zona System Settings). Hasil pada `creation` (diperluas ke datetime):

| Timespan | Rentang |
| --- | --- |
| last 7/14/30/90 days | hari ini − n s.d. hari ini |
| last week | minggu (mulai `first_day_of_week`) dari hari ini − 7 hari: 2026-11-29 s.d. 2026-12-05 |
| last month | 2026-11-01 s.d. 2026-11-30 |
| last quarter | awal kuartal (hari ini − 3 bulan) s.d. akhir kuartal (hari ini − 3 bulan): 2026-07-01 s.d. 2026-09-30 |
| last 6 months | awal kuartal (hari ini − 6 bulan) s.d. akhir kuartal (hari ini − 3 bulan): 2026-04-01 s.d. 2026-09-30 |
| last year | 2025-01-01 s.d. 2025-12-31 |
| yesterday / today / tomorrow | satu hari |
| this week/month/quarter/year | rentang berjalan (this week 2026-12-06 s.d. 12-12) |
| next 7/14/30 days | hari ini s.d. hari ini + n |
| next week/month/quarter | rentang berikutnya |
| next 6 months | awal kuartal (hari ini + 3 bulan) s.d. akhir kuartal (hari ini + 6 bulan): 2027-01-01 s.d. 2027-06-30 |
| next year | 2027-01-01 s.d. 2027-12-31 |
| nilai lain (`bogus`) | `get_timespan_date_range` → `None` → **`col IS NULL`** |

Pada field Date nilai tetap tanggal: `` `posting_date` BETWEEN '2026-12-07' AND '2026-12-07' ``. `add_to_date`
memakai `relativedelta` (bulan dijepit ke akhir bulan).

#### 2.4.3 Nested set [S + O]

`ancestors of`, `descendants of`, `not ancestors of`, `not descendants of`, `descendants of (inclusive)`.
Doctype referensi = `options` field bila field ada di meta doctype filter, selain itu doctype itu sendiri.
`get_nested_set_hierarchy_result` **dijalankan saat build** (juga untuk `run=0`): `SELECT lft, rgt FROM tab<ref>
WHERE name=?` (tidak ada → `None`), lalu nama-nama turunan (`lft > l AND rgt < r ORDER BY lft ASC`) atau leluhur
(`lft < l AND rgt > r ORDER BY lft DESC`); inclusive menambah nama itu sendiri di akhir. Hasil → `IN`/`NOT IN`
(`nodes or ("",)`). Snapshot **tidak punya DocType tree** (`is_tree=1` nol baris, frappe inti juga tidak), jadi di
oracle kelima operator selalu 500 `OperationalError` `(1054, "Unknown column 'lft' in 'SELECT'")` [O].

#### 2.4.4 `is set` / `is not set` [O]

`empty = IS_SET_EMPTY_VALUES.get(fieldtype dari get_default_df(f) or meta.get_field(f), "")` (doctype = tabel
field, termasuk tabel join). `set`: `None` → `IS NOT NULL`, lainnya `col <> empty`; `not set`: `None` → `IS NULL`,
lainnya `col IS NULL OR col = empty`. Hasil [O]: Data/Link/Select/Text Editor/`name`/`owner`/`_assign` → `''`;
Int/Currency/`idx`/`docstatus` → `0`; Date/Datetime/`creation` → `IS [NOT] NULL`. `is` tidak kena IFNULL compat.

### 2.5 `order_by` dan `group_by` [O]

- `_validate_order_by`: harus str (selain itu 500 `TypeError` "Order By must be a string" + `_server_messages`).
  Dipisah koma; kata terakhir `asc|desc` (tidak peka huruf) = arah; selain itu seluruh deklarasi adalah nama field
  (`qty sideways` → 417 "Invalid field format in Order By: qty sideways. Use 'field', 'link_field.field', or
  'child_table.field'."). Tanpa arah: compat ASC, qb DESC (`qty desc, name, title ASC` → `qty DESC, name DESC, title
  ASC` di qb).
- `_validate_and_parse_field_for_clause`: digit → identifier apa adanya (`ORDER BY `1` DESC` → 1054 `'ORDER BY'`);
  alias field atau fungsi → `Field(alias)` tanpa cek; backtick → `` `tabX`.`f` `` (cek permission; gagal 417
  "Order By has invalid backtick notation: `qty`"); `link.f`/`table.f` → join (cek permission field link dan target);
  selain itu `^\w+$` (lainnya 417 "Invalid field format in ...", termasuk `rand()` dan `qty desc; drop`).
- `_apply_default_order_by`: `get_doctype_sort_info` (`CORE_DOCTYPES` → `creation DESC`; meta `sort_field or
  "creation"`, `sort_order or "DESC"`); `sort_field` berkoma dipecah `split(maxsplit=1)`. Contoh: Country
  `country_name ASC`, Document Naming Rule `priority DESC`, Print Format Snippet `name ASC`.
- `_validate_group_by`: harus str ("Group By must be a string", 500 `TypeError`), dipisah koma, aturan field sama
  dengan ORDER BY (`status desc` → 417 "Invalid field format in Group By: status desc. ...").
- `ONLY_FULL_GROUP_BY` tidak aktif (`sql_mode` global oracle: `STRICT_TRANS_TABLES,ERROR_FOR_DIVISION_BY_ZERO,
  NO_AUTO_CREATE_USER,NO_ENGINE_SUBSTITUTION`), jadi `fields=[name] group_by=status` sah dan memberi satu `name`
  per grup [O].

### 2.6 `qb_query.DatabaseQuery.execute`: opsi hasil [O]

Tambahan dari M1 §2.5:

- `pluck`: `fields` kosong → `[pluck]`; `query.run(as_dict=True, pluck=pluck)` → `frappe.db.sql(pluck=...)` →
  **kolom pertama** tiap baris, bukan kolom bernama `pluck` (`fields=["title","name"], pluck="name"` memberi judul)
  [O]. Hasil list skalar; `reportview.get` dengan `pluck` → `compress` → 500 `AttributeError: 'str' object has no
  attribute 'get'`; `reportview.get_list` → `["kt-simple-seed-1", ...]`.
- `as_list` → list of list (tuple di Python → array JSON); `with_comment_count` dimatikan.
- `update` (dict) → di-merge ke setiap baris dict (`{"name": ..., "x": 1}`).
- `run=0` → objek query (dipakai `get_count`). Lewat HTTP (`reportview.get_list` dengan `run=0`) objek pypika
  dikembalikan ke serializer; belum diamati [S].
- `debug` → `frappe.db.sql(debug=1)`: `_debug_messages` berisi teks SQL termogrify (nilai disisipkan) dan
  `Execution time: 0.209 ms` (v2: key `debug` berisi `[{"message": ...}]`) [O].
- Argumen lama `limit_start/limit_page_length/start/page_length` (M1). `ignore_ifnull`, `join`, `with_childnames`,
  `strict`, `save_user_settings_fields`, `user_settings`, `ignore_ddl` diterima; hanya `ignore_ddl` berefek.
- `save_user_settings` dipaksa `True` oleh `parse_json` reportview, jadi **`frappe.client.get_list` juga**
  memanggil `_save_user_settings` (query `select data from __UserSettings ...` muncul di tangkapan) [O].

### 2.7 Hasil: tipe dan nama key [O]

- Baris = `_dict(zip(description, row))`: nama kolom duplikat → satu key di posisi pertama dengan **nilai
  terakhir** (`select name, title as name` → `{"name": "Alpha"}`) [O]. `IndexMap::insert` sama.
- Tipe JSON sama dengan M1 §2.13; tambahan agregat: `COUNT` → int, `SUM`/`AVG` → float (DECIMAL; `SUM(qty)` int →
  `6.0`), `MAX/MIN` mengikuti kolom (`MAX(qty)` int, `MIN(creation)` string datetime), `` `qty`+1 `` int,
  `` `rate`/NULLIF(`qty`,0) `` float, `NOW()` datetime tanpa pecahan (jam server DB, UTC), `MONTHNAME` str.
- **Nama key ekspresi tanpa alias = teks ekspresi di SQL yang dikirim**, setelah `IFNULL_PATTERN` mengganti
  `ifnull(` menjadi `coalesce(` dan setelah mysqlclient menyisipkan nilai [O]:

  | Field | Key hasil |
  | --- | --- |
  | `{"COUNT": "*"}` | `COUNT(*)` |
  | `{"SUM": "qty"}` | ``SUM(`qty`)`` |
  | `{"COUNT": "`tabKT Simple`.`name`"}` | ``COUNT(`name`)`` (tanpa join) |
  | `{"COUNT": "name"}` + join child | ``COUNT(`tabDocType`.`name`)`` |
  | `{"IFNULL": ["posting_date", "'x'"]}` | ``coalesce(`posting_date`,'x')`` |
  | `{"CONCAT": ["title", "' - '", "status"]}` | ``CONCAT(`title`,' - ',`status`)`` |
  | `{"ADD": ["qty", 1]}` | `` `qty`+1 `` |
  | `{"DIV": ["rate", {"NULLIF": ["qty", 0]}]}` | `` `rate`/NULLIF(`qty`,0) `` |
  | `{"NOW": null}`, `{"MONTHNAME": "creation"}` | `NOW()`, ``MONTHNAME(`creation`)`` |

  Kolom biasa memakai nama kolom (`` `tabX`.`f` `` → `f`), alias memakai alias.

### 2.8 Endpoint [O]

**`frappe.client.get_list`** (`client.py:26`): `@whitelist()` default (GET POST PUT DELETE QUERY). Parameter pydantic:
`doctype: str`, `fields: str | list[str | dict[str, Any]] | None`, `filters: str | list | dict[str, Any] | None`,
`group_by: str | list[str] | None`, `order_by: str | list[str] | None`, `limit_start: int | str | None`,
`limit_page_length: int | str = 20`, `parent: str | None`, `debug: bool | int = False`, `as_dict: bool | int = True`,
`or_filters: str | list[list] | dict[str, Any] | None`, `expand: str | list[str] | None`. Tipe salah → 417
`FrappeTypeError` "Argument 'fields' in 'frappe.client.get_list' should be of type 'str | list[str | dict[str,
typing.Any]] | None' but got 'int' instead." Lalu `validate_args` (reportview) dan `frappe.get_list(doctype,
parent_doctype=parent, ..., as_list=not as_dict)`. Akibat `validate_args`:

- `fields` divalidasi `validate_fields` (field tak dikenal → 417 `DataError` "Field not permitted in query: nope";
  `"1"` → `DataError ... : 1`; `nope.x` → 500 `AttributeError: 'NoneType' object has no attribute 'options'`;
  `user.nope` → `DataError ... user.nope`; dict dilewati).
- `filters` divalidasi `validate_filters`, yang tidak paham filter bersarang dan mengiterasi string seperti
  Python: `[c,"or",c]` → 404 `DoesNotExistError` "DocType o not found"; `["qty",">",1]` (filter tunggal, bukan list
  of list) → elemen `"qty"` panjang 3 → `condition[0]="q"` → 417 `DataError ... : q`; `["kt-simple-seed-1", ...]`
  → `get_meta("k")` → 404 "DocType k not found"; `"\"kt-simple-seed-1\""` → iterasi karakter → `DataError ... : k`;
  `"kt-simple-seed-1"` (bukan JSON) → 500 `JSONDecodeError` (modul `json`); field filter ber-backtick yang bukan
  field standar → 500 `AttributeError` (3 elemen) atau 417 `DataError` (4 elemen), lihat 6.15.
- Tanpa `order_by` → tanpa ORDER BY; tanpa `limit_page_length` → `LIMIT 20`; `limit_page_length` `0`/`"abc"` → tanpa
  LIMIT; `-1` → 500 `TypeError` "Limit must be a non-negative integer".
- `as_dict=0` (GET: `"0"` → `False` lewat pydantic) → list of list.
- `expand`: `attach_expanded_links` mengganti nilai Link dengan dokumen target dari `frappe.get_list(target,
  fields=["*"])` (urutan key dari `set`, lihat 6.14); `expand` disaring ke field yang diminta bila `fields[0] != "*"`.

**`/api/resource/<dt>`** (`v1.document_list`): `fields` dan `expand` di-`parse_json` (orjson; `fields=name` → 500
`orjson.JSONDecodeError`), `limit_page_length` di-`setdefault` dari `limit or limit_page_length or 20` (jadi
`limit_page_length` menang atas `limit`; `limit=0` string `"0"` truthy → tanpa LIMIT), `as_dict`/`debug` di-`sbool`,
lalu `frappe.call(client.get_list, doctype, **form_dict)` (key asing dibuang; `doctype` di query string → 500
`TypeError: get_list() got multiple values for argument 'doctype'`). Respons `{"data": [...]}`. Method GET dan
QUERY; POST adalah `create_doc` (M3).

**`frappe.client.get_count`**: `form_dict.doctype/filters/debug` diisi (`filters = get_safe_filters(filters)`),
lalu `reportview.get_count()` yang membaca **seluruh** `form_dict`: key yang bukan kwarg `execute` → 500
`TypeError` (`cache=1` → "DatabaseQuery.execute() got an unexpected keyword argument 'cache'", padahal `cache` ada di
signature `client.get_count`). `filters=3` → `get_safe_filters` mempertahankan string numerik → `json.loads` → 3 →
500 `TypeError: 'int' object is not iterable`. `limit`, `distinct`, `fields` ikut terbaca dari form.

**`frappe.client.get_value`**: `has_permission(doctype, parent_doctype=parent)` (403 "No permission for X");
`filters = get_safe_filters(filters)`, str → `{"name": filters}`, kosong → `None`; `fieldname` di-`parse_json`
(gagal → `[fieldname]`). Single → `db.get_values_from_single(fields, filters, dt, as_dict)`; lainnya
`client.get_list(limit_page_length=1, as_dict=as_dict)` (tanpa ORDER BY). `as_dict` truthy → `value[0]` atau `{}`;
falsy → `None` (body `{}` tanpa `message`), satu field → skalar, banyak → list. Untuk user_perm, dokumen di luar User
Permission → `{}` (filter permission, bukan 403).

**`frappe.client.get_single_value`**: `has_permission(doctype)` lalu `db.get_single_value` (2.9). Field tak dikenal →
417 `ValidationError` "Field <strong>nope</strong> does not exist on <strong>KT Single</strong>" (bug upstream:
`InvalidColumnName` dioper ke `format`, bukan ke `throw`).

**`/api/v2/document/<dt>`** (`v2.document_list`): `fields`/`filters` `parse_json` (orjson; filter string biasa →
500 `orjson.JSONDecodeError` format v2), `order_by` apa adanya, `start = cint(args.get("start", 0))`, `limit =
cint(args.get("limit", 20))` (jadi `limit=0` eksplisit tetap 0), `group_by`, `debug`, `as_dict` **tanpa konversi**
(string `"0"` truthy, tetap dict). `get_query(..., offset=start,
limit=limit+1, ignore_permissions=False)` mode qb, **tanpa `validate_args`** (filter bersarang jalan; field tak
dikenal dibuang diam-diam oleh `apply_field_permissions`; `fields=["*"]` → urutan `set`). Controller `get_list(query)`
statis bila ada. Respons `{"has_next_page": <len(data) > limit>, "data": data[:limit]}` dengan `has_next_page`
**sebelum** `data`. Tepi: `limit=0` → `LIMIT 1`, `data=[]`, `has_next_page=true`; `limit=-1` → tanpa LIMIT,
`data[:-1]` (semua kecuali terakhir), `has_next_page=true`; `limit=-2` → 500 `TypeError` "Limit must be a
non-negative integer"; `start=-1` → 500 `TypeError` "Offset ...". Error dalam format v2
`{"errors": [{"type", "exception"?, "message", "as_table", "title", "indicator"}]}`.

**`/api/v2/doctype/<dt>/count`**: `form_dict.doctype = dt` → `reportview.get_count()`; `{"data": 27}`. POST → 405
HTML Werkzeug.

**User** [O] (KT Simple, filter seed):

| User | `client.get_list` | `get_count` | `get_value` seed-2 |
| --- | --- | --- | --- |
| Administrator | 3 baris, `secret_note` ikut | 27 (semua) | `{"title": "Beta"}` |
| user_limited | 3 baris, `secret_note` ikut (KT User punya permlevel 1 read) | 27 | `{"title": "Beta"}` |
| user_perm | hanya seed-1 (`IFNULL(name,'')='' OR name IN ('kt-simple-seed-1')`) | 1 | `{}` |
| Guest | 403 `PermissionError` "...Function <strong>frappe.client.get_list</strong> is not whitelisted." | 403 sama | 403 sama |

Guest di `/api/resource/<dt>` → 403 `_server_messages` "Insufficient Permission for <strong>KT Simple</strong>"
(tanpa `exception`, bukan System User); di v2 → 403 format v2 dengan `title: "Permission Error"`. Guest tidak punya
DocPerm baca di snapshot (DocPerm role `All` bukan Guest), jadi semua list Guest 403.

### 2.9 Utilitas `frappe.db` [O]

| Fungsi | Perilaku | SQL |
| --- | --- | --- |
| `get_value(dt, "name", "title")` | `get_values(..., limit=1)`; filter str → `order_by` sentinel diganti `"creation"` → qb DESC; hasil skalar bila satu kolom dan bukan `as_dict` | `` SELECT `title` FROM `tabKT Simple` WHERE `name`=? ORDER BY `creation` DESC LIMIT 1 `` |
| `get_value(dt, [[f,op,v]], ...)` (filter list) | `None` di list dibuang; list kosong → `{}`; `order_by` sentinel apa adanya → urutan meta | `... ORDER BY creation DESC LIMIT 1` |
| `get_value(..., "*")` | paksa `as_dict` | `SELECT * ...` |
| `get_value(dt, filters, order_by=None)` | tanpa ORDER BY | |
| `get_value(single, None/same name, f)` | `get_values_from_single`: `SELECT field, value FROM tabSingles WHERE field IN (...) AND doctype=?`, nilai di-`cast` (meta atau `get_default_df`) | |
| `get_value(single, None, "*")` | **`None`** (bug: cabang `"*"` tidak mengembalikan apa pun bila bukan `as_dict`) | |
| `get_value(single, {dict})` | dict filter bukan `None`, jadi lewat query biasa ke `tabKT Single` → 500 `ProgrammingError` 1146 | |
| `get_value(non-single, None)` | `None` tanpa query | |
| `get_value(..., ignore=True)` | 1054/1146/"Invalid DocType" → `None` | |
| `get_values(..., distinct=True)` | `order_by=None` | `SELECT DISTINCT ...` |
| `get_values(..., pluck=True)` | list skalar kolom pertama | |
| `get_values(..., for_update=True)` | | `... FOR UPDATE` |
| `get_values(..., cache=True)` | `value_cache[dt][filters][fieldname]` per transaksi (dibersihkan commit/rollback) [S] | |
| `get_values_from_single(fields, dict filters)` | `get_singles_dict(cast=True)` lalu cocokkan `values.get(k) != v` (tipe ketat: `{"enabled": "0"}` tidak cocok `0`) → `[]`; `as_dict` → **seluruh** Single, bukan field yang diminta | `SELECT field, value FROM tabSingles WHERE doctype=?` |
| `get_singles_dict(dt, cast=False)` | `_dict` mentah string/None, urutan index `(doctype, field)` = alfabet field | |
| `get_singles_dict(dt, cast=True)` | `cast` hanya bila `meta.get_field` (tanpa `get_default_df`): `docstatus`, `idx` tetap string `"0"`, `creation` `None`, `modified` string | |
| `get_single_value(dt, f)` | `SELECT value FROM tabSingles WHERE doctype=? AND field=?`; `df = meta.get_field(f) or get_default_df(f)`, tidak ada → 417 (2.8); `cast`: Date `None` → `0001-01-01`, Datetime `None` → `0001-01-01 00:00:00`, Int/Check `cint(sbool)`, Currency/Float/Percent `flt`, teks `cstr` (`None` → `""`), Time `get_timedelta`, lainnya apa adanya; cache `value_cache[dt][f]` | |
| `exists(dt, dn)` | `dt != "DocType" and dt == dn` → `dn` (Single selalu ada); dict dengan key `doctype` didukung; `get_value(dt, dn, ignore=True, order_by=None)` | `` SELECT `name` FROM ... WHERE `name`=? LIMIT 1 `` (collation: `KT-SIMPLE-SEED-1` cocok) |
| `count(dt, filters, distinct=True)` | `fields=Count("*")`; **`SELECT DISTINCT COUNT(*)`** (tak berpengaruh) | |
| `a_row_exists(dt)` | `get_all(dt, limit=1, order_by=None, as_list=True)` | `SELECT name ... LIMIT 1` |
| `sql(q, v, as_dict=1)` | `%s`/`%(n)s`; `ifnull(` → `coalesce(`; syntax error → `frappe.log("Syntax error in query:\n{query} {values}")` | |
| `set_value(dt, dn, f, v)` | `dn is None or dt == dn` → Single (deprecated) → `set_single_value`; selain itu `UPDATE ... SET f=v, modified=now, modified_by=user WHERE <filters dn>` (`update_modified=True`), `clear_document_cache` | |
| `set_single_value(dt, f, v)` | `DELETE FROM tabSingles WHERE field IN (...) AND doctype=?` lalu `INSERT (doctype, field, sbool(v))` + `modified`/`modified_by` | |
| `delete(dt, filters)` | `DELETE FROM tab<dt> WHERE ...`; filters kosong → hapus semua baris | |
| `savepoint(sp)` / `rollback(save_point=sp)` / `release_savepoint(sp)` | teks `savepoint {sp}`, `rollback to savepoint {sp}` (+`value_cache.clear()`), `release savepoint {sp}`; nama tidak divalidasi. Rollback ke savepoint tidak menjalankan callback before/after rollback | |
| `get_table_columns(dt)` | `information_schema.columns` (cache `table_columns::tab<dt>`), kosong → `TableMissingError("DocType", dt)` | |

### 2.10 Error MariaDB di respons [O]

Error server MariaDB lolos sebagai exception mysqlclient, 500, tanpa `_server_messages`:

```json
{"exception": "MySQLdb.OperationalError: (1054, \"Unknown column 'lft' in 'SELECT'\")", "exc_type": "OperationalError", "exc": "..."}
{"exception": "MySQLdb.ProgrammingError: (1146, \"Table '_3e181f3821d6dfc2.tabKT Single' doesn't exist\")", ...}
{"exception": "MySQLdb.ProgrammingError: (1064, \"You have an error in your SQL syntax; ... near 'REGEX '^Al' LIMIT 20' at line 1\")", "exc_type": "ProgrammingError", "_debug_messages": "[\"Syntax error in query:\\nSELECT ... \"]"}
```

MariaDB 11.8.9 menyebut klausa sebagai `'SELECT'`, `'WHERE'`, `'ORDER BY'`, `'GROUP BY'`, `'HAVING'` (bukan `field
list`, `where clause`, `order clause`, `group statement` seperti MariaDB lama). Pemetaan kelas yang teramati: 1054 →
`OperationalError`, 1146 dan 1064 → `ProgrammingError`. Pesan memakai `repr` Python untuk string (kutip ganda bila
pesan memuat `'`).

### 2.11 Titik sambung permission (detail di topik perm)

Engine memanggil: `has_permission(dt, "select", parent_doctype)`, `only_has_select_perm`, `get_permitted_fields`
(read/select, `parenttype`), `meta.get_permlevel_access`, `get_role_permissions` (`read`, `select`, `if_owner`,
`has_if_owner_enabled`), `get_user_permissions(user)` (`applicable_for`, `apply_strict_user_permissions` System
Settings), `frappe.share.get_shared(dt, user)`, hook `permission_query_conditions` (9 DocType di `hooks.py:140`,
mengembalikan SQL mentah → `RawCriterion("(...)")`), Server Script `permission_query` (D9: tidak dijalankan). Kondisi
disusun: `owner = user` bila `if_owner` wajib, kalau tidak kondisi User Permission; ditambah kondisi hook; semuanya
di-AND, lalu `OR name IN (shared)` bila ada kondisi dan ada dokumen yang di-share. Tanpa hak role → hanya `name IN
(shared)`, atau 403 bila tidak ada share. Untuk join link dengan `apply_permissions`, kondisi target masuk klausa
`ON` (tabel alias → `name IN (SELECT name FROM tabX WHERE <hook>)`) [O: user_limited, link `user.full_name`]. Child
dengan `parent_doctype` → `JOIN tab<Parent> ON child.parent = parent.name` (inner) dan kondisi permission pada parent
[O].

## 3. Contoh request/response nyata dari oracle

Semua 7 Des 2026, `curl` ke `127.0.0.1:8020` dengan `Host: oracle.localhost`, sesi login JSON. Header nginx dan
`Set-Cookie` (sid disamarkan, sama dengan M1) dihilangkan; semua sukses ber-`Cache-Control:
no-store,no-cache,must-revalidate,max-age=0` kecuali disebut.

```http
GET /api/method/frappe.client.get_list?doctype=KT%20Simple&fields=["name","title","qty","rate"]&filters=[["name","like","kt-simple-seed-%"]]
200 {"message":[{"name":"kt-simple-seed-1","title":"Alpha","qty":1,"rate":1000.5},{"name":"kt-simple-seed-2","title":"Beta","qty":2,"rate":2000.5},{"name":"kt-simple-seed-3","title":"Gamma","qty":3,"rate":3000.5}]}

GET ...get_list?...&fields=["name","title"]&as_dict=0
200 {"message":[["kt-simple-seed-1","Alpha"],["kt-simple-seed-2","Beta"],["kt-simple-seed-3","Gamma"]]}

POST /api/method/frappe.client.get_list  (JSON)
{"doctype":"KT Simple","fields":[{"AVG":"rate","as":"a"},{"MAX":"qty","as":"m"},{"COUNT":"*","as":"c"},{"MIN":"creation","as":"mc"}],"filters":[["name","like","kt-simple-seed-%"]]}
200 {"message":[{"a":2000.5,"m":3,"c":3,"mc":"2026-12-07 07:49:49.081963"}]}

POST ...get_list  {"doctype":"KT Simple","fields":[{"SUM":"qty"},{"IFNULL":["posting_date","'x'"]},{"CONCAT":["title","' - '","status"]},{"ADD":["qty",1]},{"COUNT":"`tabKT Simple`.`name`"},{"NOW":null},{"MONTHNAME":"creation"},{"DIV":["rate",{"NULLIF":["qty",0]}]}],"filters":[["name","=","kt-simple-seed-1"]],"group_by":"name"}
200 {"message":[{"SUM(`qty`)":1.0,"coalesce(`posting_date`,'x')":"x","CONCAT(`title`,' - ',`status`)":"Alpha - Open","`qty`+1":2,"COUNT(`name`)":1,"NOW()":"2026-12-07 12:16:21","MONTHNAME(`creation`)":"December","`rate`/NULLIF(`qty`,0)":1000.5}]}

GET ...get_list?doctype=DocType&fields=["name",{"fields":["fieldname","idx"]}]&filters={"name":"KT Child"}
200 {"message":[{"name":"KT Child","fields":[{"fieldname":"item","idx":1},{"fieldname":"qty","idx":2},{"fieldname":"rate","idx":3},{"fieldname":"amount","idx":4}]}]}

POST ...get_list  {"doctype":"KT Simple","fields":["name"],"filters":[["qty","=",1],"or",["qty","=",2]]}
404 {"exc_type":"DoesNotExistError","_server_messages":"[...\"DocType o not found\"...]"}

POST ...get_list  {"doctype":"KT Simple","fields":5}
417 {"exception":"frappe.exceptions.FrappeTypeError: Argument 'fields' in 'frappe.client.get_list' should be of type 'str | list[str | dict[str, typing.Any]] | None' but got 'int' instead.","exc_type":"FrappeTypeError","exc":"..."}

POST ...get_list  {"doctype":"KT Simple","fields":["count(name)"]}
417 ValidationError "SQL functions are not allowed as strings in SELECT: count(name). Use dict syntax like {'COUNT': '*'} instead."

POST ...get_list  {"doctype":"KT Simple","fields":["name"],"order_by":"nope desc"}
403 PermissionError "You do not have permission to access field: <strong>KT Simple.nope</strong>"

GET /api/method/frappe.client.get_count?doctype=KT%20Simple&filters=[["name","like","kt-simple-seed-%"]]&limit=2
200 Cache-Control: private,max-age=600,stale-while-revalidate=10800   {"message":2}

GET ...get_count?doctype=KT%20Simple&filters={"name":["like","kt-simple-seed-%"]}&cache=1
500 {"exception":"TypeError: DatabaseQuery.execute() got an unexpected keyword argument 'cache'","exc_type":"TypeError","exc":"..."}

GET /api/method/frappe.client.get_value?doctype=KT%20Simple&fieldname=["title","qty"]&filters={"title":"zzz"}&as_dict=0
200 {}

GET ...get_value?doctype=KT%20Single&fieldname=["max_items","rate","enabled","start_date","company_name"]&as_dict=0
200 {"message":[0,0.0,0,"0001-01-01",""]}

GET ...get_value?doctype=KT%20Single&fieldname=["max_items","rate"]&filters={"enabled":0}
200 {"message":{"company_name":"","creation":null,"docstatus":"0","enabled":0,"idx":"0","max_items":0,"modified":"2026-12-07 07:49:48.112839","modified_by":"Administrator","name":"KT Single","owner":"Administrator","rate":0.0,"start_date":"0001-01-01"}}

GET /api/method/frappe.client.get_single_value?doctype=KT%20Single&field=start_date
200 {"message":"0001-01-01"}

GET /api/resource/KT%20Simple?fields=["name","title"]&filters={"name":["like","kt-simple-seed-%"]}&limit_page_length=2&limit_start=1&order_by=title%20desc
200 {"data":[{"name":"kt-simple-seed-2","title":"Beta"},{"name":"kt-simple-seed-1","title":"Alpha"}]}

GET /api/v2/document/KT%20Simple?fields=["name","title"]&filters={"name":["like","kt-simple-seed-%"]}&limit=2
200 {"has_next_page":true,"data":[{"name":"kt-simple-seed-1","title":"Alpha"},{"name":"kt-simple-seed-2","title":"Beta"}]}

GET /api/v2/document/KT%20Simple?fields=[{"COUNT":"*","as":"c"},"status"]&group_by=status&order_by=c%20desc
200 {"has_next_page":false,"data":[{"c":25,"status":"Open"},{"c":1,"status":"Closed"},{"c":1,"status":""}]}

GET /api/v2/doctype/KT%20Simple/count?filters={"name":["like","kt-simple-seed-%"]}
200 {"data":3}

GET /api/resource/KT%20Simple?filters=...   (Guest)
403 {"exc_type":"PermissionError","_server_messages":"[...\"Insufficient Permission for <strong>KT Simple</strong>\"...]"}

GET /api/v2/document/KT%20Simple?...   (Guest)
403 {"errors":[{"type":"PermissionError","message":"Insufficient Permission for <strong>KT Simple</strong>","as_table":false,"title":"Permission Error","indicator":"red"}]}
```

`_server_messages` di atas diringkas; bentuk lengkapnya string JSON berlapis dua seperti M1 §3.6.

## 4. SQL yang dihasilkan upstream [O]

Ditangkap dengan `frappe.qb.get_query(...).walk()` (qb, `ignore_permissions=True` kecuali disebut),
`frappe.get_list(..., run=0)` (compat), dan pembungkus `Database.sql` untuk fungsi tingkat HTTP. `%(paramN)s` ditulis
`?`; datetime pada `between`/`timespan` disisipkan pypika sebagai literal (Karat boleh bind). Riset menangkap ±600
kombinasi lewat tiga skrip `bench console` (tidak disimpan di repo; pola: `rec(label, lambda:
frappe.qb.get_query(...))` lalu `query.walk()`, dan `Database.sql` dibungkus untuk fungsi tingkat HTTP). Tabel ini
memuat yang menentukan desain.

| Masukan | SQL |
| --- | --- |
| ``fields="name, title as t, `qty` AS `q x`"`` | `` SELECT `name`,`title` `t`,`qty` `q x` FROM `tabKT Simple` `` |
| `fields=["1","name"]` | `` SELECT `1`,`name` `` |
| `[{"COUNT":"*","as":"total"}]` | `` SELECT COUNT(*) `total` `` |
| `["status",{"SUM":"qty","as":"s"}]`, `group_by=status` | `` SELECT `status`,SUM(`qty`) `s` ... GROUP BY `status` `` |
| `{"IFNULL":["title","'x'"],"as":"t"}` | `` SELECT IFNULL(`title`,?) `t` `` (`'x'` jadi parameter; dikirim sebagai `coalesce(`) |
| `{"DIV":["rate",{"NULLIF":["qty",0]}],"as":"r"}` | `` SELECT `rate`/NULLIF(`qty`,0) `r` `` |
| DocType `["name","fields.fieldname"]` | `` SELECT `tabDocType`.`name`,`tabDocField`.`fieldname` FROM `tabDocType` LEFT JOIN `tabDocField` ON `tabDocField`.`parent`=`tabDocType`.`name` AND `tabDocField`.`parenttype`=? AND `tabDocField`.`parentfield`=? `` (`DocType`, `fields`) |
| DocType `` ["name","`tabDocField`.`fieldname`"] `` | sama tanpa `parentfield` |
| DocType `["name",{"fields":["fieldname","fieldtype"]}]` | `` SELECT `name` FROM `tabDocType` `` lalu `` SELECT `fieldname`,`fieldtype`,`parent`,`parentfield` FROM `tabDocField` WHERE `parenttype`=? AND `parentfield`=? AND `parent` IN (?) ORDER BY `idx` ASC `` |
| DocType `["module",{"fields":["fieldname"]}]` | `` SELECT `module`,`name` FROM `tabDocType` `` (`name` disisipkan) |
| KT Simple `["name","user.full_name as fn","user.email"]` | `` SELECT `tabKT Simple`.`name`,`tab_User_1`.`full_name` `fn`,`tab_User_1`.`email` FROM `tabKT Simple` LEFT JOIN `tabUser` `tab_User_1` ON `tab_User_1`.`name`=`tabKT Simple`.`user` `` |
| KT Parent `["name","simple.title","items.item"]`, filter `simple.status = Open` | `` ... LEFT JOIN `tabKT Simple` `tab_KT Simple_1` ON `tab_KT Simple_1`.`name`=`tabKT Parent`.`simple` LEFT JOIN `tabKT Child` ON ... AND `tabKT Child`.`parentfield`=? WHERE `tab_KT Simple_1`.`status`=? `` |
| KT Parent `{"item": "x"}` (child otomatis) | `` SELECT `tabKT Parent`.`name` FROM `tabKT Parent` LEFT JOIN `tabKT Child` ON ... `parentfield`=? WHERE `tabKT Child`.`item`=? `` |
| DocType `{"fieldname": "title"}` (CORE_DOCTYPES) | `` SELECT `name` FROM `tabDocType` WHERE `fieldname`=? `` (1054 saat run) |
| `[["qty",">",1],"or",["status","=","Closed"]]` | `` WHERE `qty`>1 OR `status`=? `` |
| `[["qty","=",1],"and",["qty","=",2],"or",["qty","=",3]]` | `` WHERE (`qty`=1 AND `qty`=2) OR `qty`=3 `` |
| `[["title","=","x"],"or",[["qty","=",1],"and",["status","=","Open"]]]` | `` WHERE `title`=? OR (`qty`=1 AND `status`=?) `` |
| `filters={"status":"Open"}, or_filters=[["qty","=",1],["qty","=",2]]` | `` WHERE `status`=? AND (`qty`=1 OR `qty`=2) `` |
| `[S,"qty",">",1]` (filter tunggal 4 elemen) | `` WHERE `name` IN (?,?,?,1) `` |
| `{"title": {"a": 1}}` | `` WHERE `title`=? `` (`'{\n "a": 1\n}'`) |
| `{"title": None}` / `{"title": ["!=", None]}` / `{"qty": ["!=", None]}` | `` `title` IS NULL `` / `` `title`<>'' `` / `` `qty`<>0 `` |
| `["qty","in",[]]` | `` `qty` IN ('') OR `qty` IS NULL `` |
| `["title","not in",["x",None]]` (qb) | `` `title` NOT IN (?,null) `` |
| `["_assign","in",["Administrator","x@y.z",""]]` | `` `_assign` LIKE ? ESCAPE '!' OR `_assign` LIKE ? ESCAPE '!' OR `_assign` IN ('') OR `_assign` IS NULL `` |
| `["_assign","!=","a_b%c!"]` | `` `_assign` NOT LIKE '%"a!_b!%c!!"%' ESCAPE '!' `` |
| `["qty","+",1]` | `` WHERE `qty`+1 `` |
| `["qty","between",[1]]` / `[1,2,3]` | `` BETWEEN null AND 1 `` / `` BETWEEN 1 AND 2 `` |
| `["creation","between",["2026-12-01","2026-12-07"]]` | `` BETWEEN '2026-12-01 00:00:00.000000' AND '2026-12-07 23:59:59.999999' `` |
| `["creation","between",["01-12-2026","Dec 7 2026"]]` | `` BETWEEN '2026-01-12 00:00:00.000000' AND '2026-12-07 00:00:00.000000' `` |
| `["creation","timespan","bogus"]` | `` WHERE `creation` IS NULL `` |
| `order_by="qty desc, name, title ASC"` (qb) | `` ORDER BY `qty` DESC,`name` DESC,`title` ASC `` |
| `order_by="KEEP_DEFAULT_ORDERING"` Country | `` ORDER BY `country_name` ASC `` |
| `order_by="1 desc"` | `` ORDER BY `1` DESC `` |
| `group_by="user.full_name"` | `` LEFT JOIN `tabUser` `tab_User_1` ... GROUP BY `tab_User_1`.`full_name` `` |
| `offset=2` / `limit=5, offset=2` | `LIMIT 18446744073709551615 OFFSET 2` / `LIMIT 5 OFFSET 2` |
| `for_update, skip_locked` / `wait=False` | `FOR UPDATE SKIP LOCKED` / `FOR UPDATE NOWAIT` |
| `update=True` + `.set("qty",1)` / `delete=True` | `` UPDATE `tabKT Simple` SET `qty`=1 WHERE `name`=? `` / `` DELETE FROM `tabKT Simple` WHERE `name` IN (?,?) `` |
| `frappe.client.get_list(S, fields, filters)` | `` SELECT `name`,`title` FROM `tabKT Simple` WHERE `name` LIKE ? LIMIT 20 `` (tanpa ORDER BY) |
| `client.get_list("KT Child", parent="KT Parent")` | `` SELECT `tabKT Child`.`name` FROM `tabKT Child` JOIN `tabKT Parent` ON `tabKT Child`.`parent`=`tabKT Parent`.`name` LIMIT 20 `` |
| user_perm `client.get_list(S)` | `` ... WHERE `name` LIKE ? AND (IFNULL(`name`,'')='' OR `name` IN ('kt-simple-seed-1')) LIMIT 20 `` |
| user_limited `client.get_list(S, ["name","user.full_name"])` | `` ... LEFT JOIN `tabUser` `tab_User_1` ON `tab_User_1`.`name`=`tabKT Simple`.`user` AND (`tab_User_1`.`name` IN (SELECT `name` FROM `tabUser` WHERE ((`tabUser`.name not in ('Guest', 'Administrator')))) OR `tab_User_1`.`name` IN (?)) LIMIT 2 `` |
| user_limited ToDo | `` SELECT `name` FROM `tabToDo` WHERE ((`tabToDo`.allocated_to = 'user_limited@example.com' or `tabToDo`.assigned_by = ... or `tabToDo`.owner = ...)) LIMIT 20 `` |
| user_limited Contact (`if_owner`) | `` SELECT `name` FROM `tabContact` WHERE `owner`=? LIMIT 20 `` |
| user_limited `*` KT Simple | kolom dalam urutan `set` (`amount`,`user`,`creation`,...) |
| `db.get_value(S, "seed-1", "title")` | `` SELECT `title` FROM `tabKT Simple` WHERE `name`=? ORDER BY `creation` DESC LIMIT 1 `` |
| `db.exists(S, "seed-1")` | `` SELECT `name` FROM `tabKT Simple` WHERE `name`=? LIMIT 1 `` |
| `db.count(S, {"status":"Open"})` | `` SELECT DISTINCT COUNT(*) FROM `tabKT Simple` WHERE `status`=? `` |
| `db.get_single_value("KT Single","rate")` | `` SELECT `value` FROM `tabSingles` WHERE `doctype`=? AND `field`=? `` |
| `client.get_count` user_perm | `` SELECT COUNT(*) FROM (SELECT `name` FROM `tabKT Simple` WHERE IFNULL(`name`,?)=? OR `name` IN (?)) `sq0` `` |

Query pendamping per request permission (bukan bagian Engine, untuk topik perm): `SELECT share_name FROM tabDocShare
WHERE read=1 AND share_doctype=? AND (user=? OR everyone=1)`, `tabDocPerm`/`tabCustom DocPerm` per role, dan
`select data from __UserSettings ...` dari `_save_user_settings`.

## 5. Kebutuhan M2

### 5.1 Wajib nyata

1. **Mesin Engine lengkap** (FR-DB-1..4) untuk SELECT, mode qb dan compat:
   - field: semua bentuk 2.3 termasuk dict fungsi/operator (FUNCTION_MAPPING kecuali EXTRACT yang meniru
     `TypeError`), child query dict (`ChildQuery` + `_name_field_injected`), child/link dinamis dengan join dan alias
     `tab_<DT>_<n>`, `*`, digit, alias; nama key ekspresi tanpa alias persis 2.7.
   - filter: semua bentuk 2.4 (skalar, dict, list 2/3/4/5, list nama, bersarang, `or_filters`), semua operator
     `OPERATOR_MAP` + nested set + `timespan/previous/next`, nilai bool/dict/None/list kosong, `_assign`/`_liked_by`,
     IFNULL compat, join filter child (titik, 4 elemen, otomatis) dan link.
   - `order_by`/`group_by` termasuk link/child, alias fungsi, sentinel meta, arah default per mode; `limit`/`offset`
     dengan `MAX_LIMIT`, `distinct`, `for_update` (+`SKIP LOCKED`/`NOWAIT`).
   - mode `update`/`delete` Engine (dipakai `set_value`/`delete`).
   - pesan error persis untuk semua error 2.3–2.5 (417/403/500, `_server_messages` ganda untuk filter bersarang,
     pesan Python `KeyError`/`ValueError`/`TypeError`/`AttributeError`).
2. **Eksekusi `qb_query.DatabaseQuery.execute`**: `pluck` (kolom pertama), `as_list`, `update`, `run=0`,
   `with_comment_count`, `debug` (lihat 5.2), user settings seperti M1.
3. **Error MariaDB → kelas mysqlclient** (`OperationalError`, `ProgrammingError`, `IntegrityError`, ...) dengan
   `exception` `MySQLdb.<Kelas>: (<errno>, <repr pesan>)`, 500, tanpa `_server_messages`. Ini menggantikan
   `QueryError::UnknownColumn` (teks klausa M1 salah untuk MariaDB 11.8) dan `DbError → Exception` M1.
4. **Utilitas DB** (FR-DB-6/7): `get_value`, `get_values` (termasuk cabang Single dan bug 2.9), `get_values_from_single`,
   `get_singles_dict(cast)`, `get_single_value` (cast + pesan error), `exists`, `count`, `a_row_exists`, `set_value`,
   `set_single_value`, `delete`, `value_cache` per transaksi, `savepoint`/`rollback_to_savepoint`/`release_savepoint`.
5. **Endpoint** (bersama topik API): `frappe.client.get_list`, `get_count`, `get_value`, `get_single_value`;
   `GET/QUERY /api/resource/<dt>`; `GET/QUERY /api/v2/document/<dt>`; `GET/QUERY /api/v2/doctype/<dt>/count`. Tiga
   tipe pydantic baru di registry (`str | list[str | dict[str, Any]] | None`, `str | list | dict[str, Any] | None`,
   `int | str`) dengan teks `FrappeTypeError` persis.
6. **reportview**: `setup_group_by` (`aggregate_function` → dict agregat `_aggregate_column`), `validate_fields` untuk
   field bertitik dan child (`get_parenttype_and_fieldname` termasuk bug `AttributeError`), `validate_filters` dengan
   iterasi string gaya Python, `get_count` dengan `run`/`ignore_ddl`.
7. **Permission di mesin** (bersama topik perm): `check_select_permission`, `apply_field_permissions` untuk semua
   jenis field, `check_filter_field_permission` untuk filter/order/group, `add_permission_conditions` (user permission,
   `if_owner`, share, hook `permission_query_conditions` yang di-port), JOIN parent untuk child, kondisi ON untuk link.
8. Hasil yang sama untuk ketiga user dan Guest (2.8) di semua endpoint di atas.

### 5.2 Boleh ditunda (daftarkan di `docs/stubs.md` atau `docs/deviations.md`)

| Fitur | Usulan | Milestone | Alasan |
| --- | --- | --- | --- |
| DocType virtual (`controller.get_list/get_count`: RQ Job, Recorder, System Health Report, ...) | D-4 | M6 (SDK controller) | Butuh controller Python dan RQ/Redis oracle; tidak dipakai alur baca KT |
| `debug` truthy (`_debug_messages` berisi SQL termogrify + `Execution time`) | DEV baru: Karat mengirim SQL-nya sendiri (sea-query, nilai disisipkan) dengan bentuk pesan sama | M2 (sebagai DEV) | Waktu eksekusi tidak deterministik, jadi tidak bisa sama byte demi byte; teks SQL pypika butuh renderer penuh |
| Teks pesan 1064 untuk `regex`/`ilike`/nilai list pada operator skalar (`near '...'`) dan `_debug_messages` "Syntax error in query" | DEV baru: `exc_type` dan status sama, teks diturunkan dari SQL Karat | M2 (DEV) atau ADR renderer pypika | Pesan memuat teks SQL dari klien; Karat memakai prepared statement (`?`) |
| Format tanggal non-ISO di `between` (dateutil: `01-12-2026`, `Dec 7 2026`) | D-4 dipersempit (stub baru `S-QUERY-0n`) | M5 | Port parser dateutil besar; Desk dan klien API mengirim ISO |
| Hook `filters_config` (operator tambahan) | D-4 bila manifest hook (D-12) memuatnya | saat app baru di-port | frappe dan karat_fixtures tidak mendefinisikan |
| Server Script `permission_query` | DEV-4 | — | D9 |
| `with_link_titles` (reportview) dan `sql_metadata` umum di `validate_fields` | tetap D-4 (S-QUERY-03 dipersempit) | M4 (FR-DESK-4) | Hanya Desk report view |
| Nested set dengan DocType tree nyata | port penuh di M2, diff hanya jalur error (snapshot tanpa tree); positif via unit test + uji DB Karat | M2, difftest positif menunggu fixture | Lihat pertanyaan terbuka Q-2 |
| `expand` di `client.get_list`/`/api/resource` | nyata, urutan key `*` target = urutan meta | M2 + DEV-14 diperluas | Upstream memakai urutan `set` |
| Mode `into` Engine (INSERT) | belum perlu | M3 | Jalur tulis |

### 5.3 Stub M1 yang terhapus atau dipersempit

| Stub | Nasib di M2 |
| --- | --- |
| S-QUERY-01 (bypass permission Administrator) | Dihapus (bersama topik perm, FR-PERM-5) |
| S-QUERY-02 (bentuk query belum di-port) | Dihapus. Sisa sempit didaftar ulang dengan ID baru: DocType virtual (M6), tanggal non-ISO (M5), `filters_config` (saat app di-port) |
| S-QUERY-03 (cabang reportview) | Dipersempit ke `with_link_titles`, `sql_metadata` umum, DocType virtual (M4/M6). Item M2 dihapus: `setup_group_by`, `fields` bukan list, field/DocType filter bukan string, `_assign` bukan list/str, `fields *` child `parenttype`, `get_count` `run`/`ignore_ddl`, hook `permission_query_conditions` |
| S-HTTP-09 (`/api/v2/*` D-4) | Bagian `document/<dt>` GET/QUERY dan `doctype/<dt>/count` dihapus dari stub (rute v2 lain: topik API) |
| S-HTTP-10 (`/api/resource/*` D-4) | List GET/QUERY nyata; baca dokumen (topik dokumen) M2; tulis M3 |
| S-HTTP-14 (cache Single seumur proses) | Pembacaan `tabSingles` lewat utilitas 2.9 nyata; invalidasi lintas proses lewat Redis (topik infra/meta) |
| S-META-04 (Kanban Board dibaca langsung) | Bisa memakai `frappe.get_list` berpermission dari mesin M2 |

## 6. Jebakan dan kasus tepi

1. **Tanpa ORDER BY di jalur API** (2.1). Hasil bergantung rencana MariaDB. Karat dan oracle memakai server MariaDB
   yang sama (DB terpisah dari snapshot yang sama), jadi rencana sama selama bentuk query setara; tetapi `?` bind vs
   literal dan join bisa mengubah rencana. Skenario untuk jalur ini sebaiknya punya filter yang hasilnya satu urutan
   pasti (PK) atau cukup sedikit baris; property test selalu memakai `order_by` unik.
2. **Default `ignore_permissions` berbeda**: Engine `True`, `qb_query.execute` `False`. `frappe.db.*` tidak pernah
   menerapkan permission.
3. **Mode berbeda antar endpoint**: v2 document list memakai qb (tanpa IFNULL; `title != "x"` tidak memuat baris
   `NULL`; tanpa arah = DESC), `client.get_list`/v1/reportview memakai compat.
4. **`validate_filters` reportview** dipakai juga oleh `frappe.client.get_list`, `get_count`, `get_value`, v1, dan
   v2 count. Filter bersarang hanya jalan di v2 document list dan pemanggil internal.
5. **Iterasi string Python** di `validate_filters` (`"q"`, `"k"`) dan `validate_fields` (`list(data.fields)` pada
   string). Port harus mengikuti `len()`/indeks Python per karakter (code point), bukan byte.
6. **Nama key ekspresi tanpa alias** berasal dari teks SQL yang dikirim (2.7), termasuk `coalesce(` huruf kecil dan
   namespace bila ada join. Karat memakai prepared statement, jadi label harus dibuat eksplisit sebagai alias.
7. **`pluck` = kolom pertama**, bukan kolom bernama.
8. **`between` dengan string mengabaikan string itu** dan memakai hari ini; `between [a]` → `BETWEEN NULL AND a`.
9. **`timespan` tak dikenal → `IS NULL`**, `previous/next` tak dikenal → `KeyError`.
10. **`not in` dengan `None` di mode qb** → `NOT IN (..., null)` → tidak ada baris.
11. **`regex`/`ilike` selalu gagal di MariaDB** (1064). Tidak perlu `REGEXP` "yang benar"; tiru errornya.
12. **Operator aritmetika sebagai filter** (`qty + 1`) sah dan memfilter `qty+1 <> 0`.
13. **`_name_field_injected`** membuang `name` dari hasil dict (`row.pop("name")`), atau kolom terakhir untuk
    list; error 417 bila digabung `distinct`/`group_by`/agregat.
14. **`*` dengan permission** (v2, `expand`, `notification_log`) memakai urutan `set` Python: urutan key berganti
    setiap restart oracle (stabil per proses). Perlu DEV-14 diperluas dan normalisasi difftest "key order bebas" untuk
    path tertentu, atau skenario menghindari `*` di jalur itu. `client.get_list`/reportview dengan `["*"]` tidak
    terkena karena `update_wildcard_field_param` memakai `get_permitted_fields` (berurutan).
15. **IFNULL compat untuk field ber-backtick dan link/child** memakai nama ber-backtick atau doctype utama (2.4),
    sehingga fallback `''` untuk kolom numerik/tanggal; jangan "membetulkan". Lewat HTTP jalur compat, filter
    ber-backtick hanya lolos `validate_filters` untuk field standar (`name`, `modified`, ...): field lain dalam bentuk 3
    elemen → 500 `AttributeError: 'NoneType' object has no attribute 'options'` (`get_parenttype_and_fieldname` pada
    `` `tabKT Simple` ``), dalam bentuk 4 elemen → 417 `DataError` "Field not permitted in query: `tabKT
    Simple`.`posting_date`" [O]. Kombinasi backtick + IFNULL non-standar hanya terjangkau pemanggil internal
    (`frappe.get_list`) dan v2 (qb, tanpa IFNULL).
16. **`_is_field_nullable` bergantung `client_cache`**: hanya mengubah teks SQL (M1 §6.13).
17. **`client.get_count` meneruskan seluruh `form_dict`** ke `execute`: kwarg asing (`cache`) → 500.
18. **`get_value` Single**: tanpa filter → `tabSingles`; dengan filter dict lewat HTTP → seluruh Single sebagai dict
    (bukan field yang diminta) dengan `docstatus`/`idx` string; lewat `frappe.db.get_value` internal → error 1146.
19. **`cast` Single**: tanggal kosong → `0001-01-01`, teks `None` → `""`, tetapi `get_singles_dict(cast=True)` tidak
    meng-cast field standar.
20. **`db.count` memakai `SELECT DISTINCT COUNT(*)`**; `db.exists` tanpa ORDER BY; `db.get_value` dengan filter
    string memakai `ORDER BY creation DESC` walaupun mencari `name`.
21. **Limit v2**: `limit+1`, `0` → kosong dengan `has_next_page: true`, `-1` → semua kecuali baris terakhir.
22. **`limit` v1 vs `limit_page_length`**: `limit_page_length` menang; `limit=0` string → tanpa LIMIT.
23. **`as_dict` v2 tidak dikonversi**: `"0"`/`"false"` tetap dict.
24. **`LIMIT True`** bisa terjadi lewat pemanggil Python (`isinstance(True, int)`), tidak dari HTTP (semua lewat
    `cint`).
25. **Digit sebagai field/order/group** (`"1"`) menjadi identifier `` `1` `` dan error 1054 saat run; di reportview
    `validate_fields` lebih dulu menolak (`DataError ... : 1`).
26. **Kolom/tabel dari doctype lain tanpa join** (`` `tabUser`.`name` `` di filter, `[KT Simple, f, op, v]` pada
    KT Parent) lolos build dan gagal 1054 saat run.
27. **Pesan `Invalid field type: <class 'int'>`** di `_server_messages` dibersihkan `clean_html` menjadi `Invalid field
    type: ` (tag `<class 'int'>` dibuang nh3) sedangkan `exception` tetap utuh [O lewat `message_log`]. Karat M1
    meng-escape tag yang tidak dikenal (S-HTTP-15) sehingga berbeda sampai ammonia M3.
28. **`NOW()`** memakai zona sesi MariaDB (`SYSTEM` = UTC); Karat sudah tidak mengubah `time_zone` sesi
    (`sites.rs`), jadi sama. Jangan pakai `NOW()` di skenario (nilai berubah antar sisi).
29. **Hyper menolak karakter URI mentah** (`"`, `{`) dengan 400 tanpa body, sedangkan nginx oracle menerimanya [O/K].
    Harness difftest selalu meng-encode; klien `curl -g` mentah akan beda (topik API/transport).
30. **`ChildQuery` untuk field non-table** diam-diam diabaikan [O: `{"title": ["x"]}` → `SELECT name`]; untuk
    `{"items": ["*"]}` child query memilih `*` plus `parent`, `parentfield`, lalu kedua key itu dibuang dari setiap
    baris child karena tidak disebut di `fields` [S].
31. **Pesan nested filter memakai `repr` list Python** (`['qty', '=', 1]`, `True`, `None`, kutip tunggal/ganda).
32. **`SUM` integer menjadi float** (`6.0`), `COUNT` tetap int: sumber tipe adalah DECIMAL MariaDB, bukan Python.
33. **Join pertama yang menang** (`is_joined`): urutan field menentukan ada/tidaknya kondisi `parentfield`.
34. **Hasil `timespan` bergeser setiap hari**; skenario yang memakainya tetap stabil antar sisi karena keduanya
    menghitung "hari ini" yang sama, kecuali dijalankan melewati tengah malam (zona `Asia/Jakarta`).

## 7. Usulan desain Rust

### 7.1 Pembagian crate

- **`karat-db::query`** tetap pemilik pembangun SQL (sea-query, D-6) dan parser bentuk upstream. Tambahan:
  - `env.rs`: trait `QueryEnv` (async, objek trait) yang menyediakan apa yang upstream ambil dari global:
    ```rust
    pub trait QueryEnv: Send {
        fn meta<'a>(&'a mut self, dt: &'a str) -> BoxFuture<'a, QueryResult<Option<Arc<DocMeta>>>>; // None = tidak ada
        fn table_columns<'a>(&'a mut self, dt: &'a str) -> BoxFuture<'a, QueryResult<Arc<Vec<String>>>>;
        fn tx(&mut self) -> &mut Tx;                       // nested set, child query, eksekusi
        fn today(&self) -> FrappeResult<Date>;            // getdate(): ctx.now() zona System Settings
        fn first_day_of_week(&self) -> Weekday;           // System Settings
        fn perm(&mut self) -> Option<&mut dyn QueryPermission>; // None = ignore_permissions
    }
    pub trait QueryPermission: Send { /* has_select, permission_type, permitted_fields, filterable_fields,
        permlevel_access, conditions(doctype, table_alias) -> Option<Condition>, ... */ }
    ```
    `karat-meta` (atau `karat-perm`) mengimplementasikannya untuk `Ctx`; `karat-db` tetap tidak bergantung pada
    crate fitur. Bagian permission bisa diganti data murni `PermPlan`/`PermCond` dari [perm.md](perm.md) §7.3
    (pilihan bentuk antarmuka: pertanyaan Q-6). `get_query` menjadi `async fn get_query(q: &GetQuery, env: &mut dyn QueryEnv)` karena child
    otomatis, link, `ChildQuery`, dan nested set butuh meta/DB di tengah build.
  - `ast.rs`: representasi antara yang mendekati pypika: `Term::{Column{table, name}, Star{table}, Func{name,
    args}, Arith{op, l, r}, Literal(Value), Alias{inner, alias}}`, `Criterion::{Cmp, In, NotIn, Like{escape},
    Between, IsNull, NotNull, Raw(String), And(Vec), Or(Vec)}`, `Join{Left|Inner, table, alias, on}`. Dari AST
    dibangun (a) `sea_query::SelectStatement` untuk eksekusi dan (b) label teks pypika (7.3). Ini juga memudahkan
    `with_namespace` (kolom bertabel hanya bila ada join).
  - `functions.rs`: `SQLFunctionParser` (FUNCTION_MAPPING, OPERATOR_MAPPING, validasi argumen/alias).
  - `dynamic.rs`: `DynamicTableField::parse`, `ChildTableField`, `LinkTableField`, alias `tab_<DT>_<n>`,
    `ChildQuery` + `execute_child_queries`.
  - `dates.rs`: `get_timespan_date_range`, `get_date_range`, `get_between_date_filter`,
    `convert_type_for_between_filters` (ISO saja; selain itu D-4 dipersempit), memakai `time` dan `ctx.now()` (D-2).
  - `nested.rs`: nested set (query `lft/rgt` lewat `env.tx()`).
  - `exec.rs`: `run(query, RunOpts{as_dict, as_list, pluck, update})` + label + masking hook +
    `_name_field_injected`.
  - `dbutil.rs` (atau `karat_db::db`): utilitas 2.9.
  - `mysqldb.rs`: pemetaan `DbError` → `ExcType::{MySqlOperationalError, MySqlProgrammingError, ...}` dengan
    `qualified_name` `MySQLdb.OperationalError` dan pesan `(errno, repr(msg))`. `ExcType` di `karat-core` perlu
    varian baru (`exc_type` `OperationalError`, dst.; `DataError` MySQLdb bentrok nama dengan `frappe.DataError`,
    beri varian terpisah).
- **`karat-perm`** (kosong saat ini): implementasi `QueryPermission`, port hook `permission_query_conditions` sebagai
  fungsi Rust yang mengembalikan `Condition` (teks statis + bind, D-6).
- **`karat-desk::reportview`**: tambah `setup_group_by`, perluasan `extract_fieldname`, `get_parenttype_and_fieldname`.
- **`karat-http`/crate API**: handler `frappe.client.*`, v1 `document_list`, v2 `document_list`/`count`; registry
  mendapat `ParamType::{StrOrListOfStrOrDict, StrOrListOrDict, IntOrStr, StrOrListOfStr}`.

### 7.2 API utama (sketsa)

```rust
pub struct GetQuery<'a> {
    pub doctype: &'a str,
    pub fields: &'a Json,
    pub filters: Option<&'a Json>,
    pub or_filters: Option<&'a Json>,
    pub order_by: OrderArg<'a>,          // Absent(None) | Sentinel | Value(&Json)
    pub group_by: Option<&'a Json>,
    pub limit: Option<i64>,              // None/0 = tanpa LIMIT; Some(-1) -> TypeError
    pub offset: Option<i64>,
    pub distinct: bool,
    pub lock: Option<Lock>,              // ForUpdate{skip_locked, nowait}
    pub mode: QueryMode,                 // Compat | Qb
    pub user: &'a str,
    pub parent_doctype: Option<&'a str>,
    pub reference_doctype: Option<&'a str>,
    pub ignore_user_permissions: bool,
}

pub struct BuiltQuery {
    pub stmt: SelectStatement,
    pub labels: Vec<String>,             // nama key hasil per kolom SELECT (urutan)
    pub selects_own_name: bool,
    pub name_field_injected: bool,
    pub child_queries: Vec<ChildQuery>,
    pub masked: MaskInfo,
}

pub async fn get_query(q: &GetQuery<'_>, env: &mut dyn QueryEnv) -> QueryResult<BuiltQuery>;
pub async fn get_update(dt: &str, filters: &Json, set: &[(String, Value)], env: &mut dyn QueryEnv) -> QueryResult<UpdateStatement>;
pub async fn get_delete(dt: &str, filters: Option<&Json>, env: &mut dyn QueryEnv) -> QueryResult<DeleteStatement>;
pub async fn run(q: BuiltQuery, opts: RunOpts, env: &mut dyn QueryEnv) -> QueryResult<QueryOutput>;
pub enum QueryOutput { Dicts(Vec<Row>), Lists(Vec<Vec<Value>>), Pluck(Vec<Value>) }
```

Utilitas (`karat_db::db`, mengikuti nama upstream):

```rust
pub async fn get_value(env, dt, filters: Option<&Json>, fieldname: Fieldname, opts: GetValueOpts) -> QueryResult<Option<GetValueOut>>;
pub async fn get_values(env, dt, filters, fieldname, opts: GetValuesOpts) -> QueryResult<Option<QueryOutput>>;
pub async fn get_single_value(env, dt, field) -> QueryResult<Value>;           // cast + pesan 417
pub async fn get_singles_dict(env, dt, cast: bool, for_update: bool) -> QueryResult<IndexMap<String, Value>>;
pub async fn exists(env, dt: ExistsArg, dn: Option<&Json>) -> QueryResult<Option<Value>>;
pub async fn count(env, dt, filters, distinct: bool) -> QueryResult<i64>;
pub async fn set_value(env, dt, dn, values: &[(String, Value)], opts: SetValueOpts) -> QueryResult<()>;
pub async fn set_single_value(env, dt, values, opts) -> QueryResult<()>;        // + singles::invalidate
pub async fn delete(env, dt, filters: Option<&Json>) -> QueryResult<u64>;
impl Tx { pub async fn savepoint(&mut self, name: &str); pub async fn rollback_to(&mut self, name: &str);
          pub async fn release_savepoint(&mut self, name: &str); }   // nama divalidasi ^\w+$, dibuka transaksi dulu
```

`value_cache` per transaksi di `Tx` (dibersihkan di `commit_and_chain`/`rollback_and_chain`/`rollback_to`).

### 7.3 Label kolom ekspresi

Renderer teks kecil di atas AST, meniru `pypika.terms` untuk subset yang dipakai: `Func` → `NAME(arg,arg)` tanpa
spasi; `Star` → `*`; kolom → `` `f` `` atau `` `tabX`.`f` `` bila query punya join; literal str → kutip tunggal dengan
escape mysqlclient (`\\`, `\'`, `\n`, `\r`, `\0`, `\Z`, `"`); int/float → `repr`; `None` → `NULL`;
`ArithmeticExpression` dengan aturan kurung `left_needs_parens`/`right_needs_parens`; lalu `ifnull(` →
`coalesce(` (case-insensitive) seperti `IFNULL_PATTERN`. Setiap ekspresi non-kolom tanpa alias diberi alias = label
itu (`expr_as(e, Alias::new(label))`; sea-query menggandakan backtick di dalam identifier). Kolom biasa tidak perlu
alias. Uji: tabel 2.7 sebagai unit test, plus label dengan join.

### 7.4 Celah Karat M1 terhadap upstream [K + kode]

| # | Celah | Lokasi | Tindakan |
| --- | --- | --- | --- |
| C1 | User selain Administrator D-4 | `engine.rs:get_query` (S-QUERY-01) | `QueryPermission` |
| C2 | Field dict (fungsi/operator/child query) D-4 | `fields.rs:parse_fields` | `functions.rs`, `ChildQuery` |
| C3 | Field/filter/order/group child dan link D-4; kolom tabel lain D-4 | `fields.rs`, `filters.rs`, `engine.rs` | `dynamic.rs` + AST bertabel |
| C4 | Filter bersarang D-4 | `filters.rs:apply_filters` | `_parse_nested_filters` |
| C5 | `timespan`/`previous`/`next`, nested set, `regex`, `ilike`, aritmetika D-4 | `filters.rs:build_criterion` | `dates.rs`, `nested.rs`, kriteria Raw untuk `REGEX`/`ILIKE` (biar MariaDB menolak) |
| C6 | `between` str/non-pasangan/non-ISO, list/dict untuk operator skalar, `not in` skalar D-4 | `filters.rs` | tiru (slice, hari ini, `AttributeError ... 'nodes_'`, tuple/list → 1064) |
| C7 | ORDER/GROUP BY digit, `sort_field` bukan identifier D-4 | `fields.rs:parse_clause_field`, `engine.rs` | kirim identifier apa adanya, error dari MariaDB |
| C8 | `pluck`/`as_list`/`update`/`debug`/`run=0` D-4 | `list.rs:execute` | `exec.rs` |
| C9 | DocType virtual dan tabel tidak ada D-4 | `list.rs:prepare` | virtual tetap D-4 (5.2); tabel tidak ada → `ProgrammingError ('DocType', 'X')` |
| C10 | `QueryError::UnknownColumn` memakai klausa MariaDB lama (`field list`, `where clause`, `order clause`, `group statement`) dan menjadi `Exception` 500 | `mod.rs`, `engine.rs`, `filters.rs` | pakai `table_columns` sebagai allowlist (FR-DB-4) dan bangkitkan error setara MariaDB 11.8 (`'SELECT'`, `'WHERE'`, `'ORDER BY'`, `'GROUP BY'`) dengan kelas `OperationalError`, atau kirim ke MariaDB dan petakan errornya |
| C11 | `DbError` → `Exception` 500, bukan kelas MySQLdb | `lib.rs:From<DbError>` | `mysqldb.rs` |
| C12 | `IndexError` tidak ada di `ExcType` | `mod.rs:From<PyErr>` | tambah varian |
| C13 | `get_query` sinkron, meta dimuat pemanggil | `engine.rs`, `list.rs` | `QueryEnv` async |
| C14 | Label ekspresi tanpa alias belum ada | — | 7.3 |
| C15 | `limit` sudah `cint` oleh pemanggil; `LIMIT ?` bind | `engine.rs` | tetap (semantik sama); v2 butuh `limit+1` dan bug `-1` |
| C16 | `frappe.client.*`, `/api/resource`, `/api/v2/document` belum terdaftar | `karat-http` (S-HTTP-09/10, S-HTTP-02) | 2.8 |
| C17 | Utilitas DB (`get_value`, `exists`, `count`, Single, savepoint) belum ada sebagai API umum | `karat-db` | 7.2 |
| C18 | `validate_fields` reportview: field bertitik/child D-4 | `karat-desk/src/reportview.rs` | `get_parenttype_and_fieldname` |

Yang sudah sama dengan oracle [K]: pesan `DataError` filter tunggal (`q`), `DocType k not found`, iterasi string
JSON (`k`), `AttributeError` `nope.x`, `TypeError` `in 5`, filter bersarang di reportview 404, IFNULL compat dasar.

### 7.5 Skenario difftest yang diusulkan (`scenarios/read/`)

Semua dibatasi ke data snapshot yang stabil: seed KT Simple (`name like kt-simple-seed-%`), KT Single, DocType +
DocField (339/3834 baris), Currency (150), Country (250), Language (82), Module Def, User. `order_by` eksplisit
dengan kunci unik kecuali skenario yang memang menguji urutan default.

| File | Isi |
| --- | --- |
| `query_fields_basic` | `client.get_list`: list/str/alias/backtick/`*`/kosong; field tak dikenal `DataError`; `as_dict=0` |
| `query_fields_aggregate` | COUNT/SUM/AVG/MAX/MIN dengan dan tanpa alias (label), `group_by`, order by alias fungsi; tipe int/float |
| `query_fields_functions` | IFNULL (label `coalesce`), CONCAT, LOCATE, NULLIF, TIMESTAMP, MONTHNAME/QUARTER/MONTH/YEAR, ABS; EXTRACT 500 |
| `query_fields_arith` | ADD/SUB/MUL/DIV bersarang dengan NULLIF, label dan kurung |
| `query_fields_errors` | fungsi string 417, injeksi 403, alias tidak valid, `*` di SUM, fungsi tak dikenal, child query bukan list, `a.b.c`, `title.x`, field int (pydantic 417 di client, 417 `Invalid field type` di v2), digit |
| `query_fields_child` | DocType `fields.fieldname`, `` `tabDocField`.`fieldname` ``, alias, `{"fields": [...]}`, `{"fields": ["*"]}`, child query + `distinct` 417, `name` disisipkan |
| `query_fields_link` | KT Simple `user.full_name` (alias, `user.email`), DocType `module.app_name`, link di `order_by`/`group_by` |
| `query_filter_forms` | dict, list 2/3/4/5, list nama, filter tunggal 4 elemen (`name IN`), skalar str/int/bool (v2), list/dict kosong |
| `query_filter_nested` | v2: or/and kiri-ke-kanan, grup tunggal, bersarang 2 tingkat, kondisi 2/4 elemen, dict di list; lima error dengan `_server_messages` ganda |
| `query_filter_nested_client` | jalur `validate_filters`: bersarang 404 `DocType o`, filter tunggal `q`, list nama `k`, string JSON `k`, string bukan JSON 500 |
| `query_op_compare` | `= != < > <= >= =< =>` pada Int/Currency/Data/Date (Currency, seed), operator huruf besar |
| `query_op_in` | `in`/`not in`: list, string berkoma, `[]`, `None` (compat vs v2 qb), `""`/`None` di dalam list, int (500 dua bentuk) |
| `query_op_like` | `like`/`not like`, `%`/`_`, escape `\%`, tidak peka huruf |
| `query_op_is` | `is set/not set` pada Data, Int, Currency, Date, Datetime, Link, Select, Text Editor, `name`, `_assign`; `is x` 500; `Set` |
| `query_op_between` | angka, `[a]`, `[a,b,c]`, tanggal ISO pada `creation` (diperluas) dan Date, datetime, string (hari ini), `None` |
| `query_op_timespan` | setiap nilai timespan pada `creation` dan `posting_date`, `Timespan` kapital, `bogus` (`IS NULL`), `previous/next` sah dan `KeyError` |
| `query_op_nested_set` | lima operator nested set: 500 `OperationalError` `lft` (jalur error oracle) |
| `query_op_misc` | `regex`/`ilike` 500 `ProgrammingError` (langkah `deviation:` untuk teks pesan), `+ - * /` sebagai filter, nilai list pada operator skalar 1064, `>` dengan `[]` |
| `query_filter_values` | bool → 1, dict → JSON, `None` (`=`, `!=`), float, string angka; IFNULL compat (`title = ""`, `!= x`, `posting_date <`), field ber-backtick |
| `query_filter_assign` | `_assign`/`_liked_by` `=`, `!=`, `in`, `not in`, `like`, `is set` (hasil kosong di seed, jalur SQL tetap teruji) |
| `query_filter_child` | DocType `fields.fieldname`, `[DocField, fieldname, ...]`, filter otomatis pada CORE_DOCTYPES (v2: 1054; client: `DataError`), KT Parent otomatis (hasil kosong) |
| `query_filter_link` | `user.full_name like`, `user.enabled = 1`, `module.app_name` |
| `query_filter_errors` | karakter tidak sah, `a.b.c`, tab-notation, backtick salah, operator tak dikenal `KeyError`, operator bukan str `AttributeError`, dict tuple 3/1 `ValueError`, float `ValueError`, list campur `ValueError`, format tak dikenal, field tak dikenal (`DataError` client / `PermissionError` v2), kolom doctype lain 1054 |
| `query_or_filters` | dict, list, satu kondisi, bersarang (jadi AND), gabungan dengan `filters` |
| `query_order_default` | reportview/`reportview.get_list` tanpa `order_by` (meta: KT Simple, Country `country_name ASC`, Document Naming Rule), `client.get_list`/v1/v2 tanpa ORDER BY (hasil seed 3 baris urutan PK) |
| `query_order_explicit` | satu/multi kolom, tanpa arah (compat ASC vs v2 DESC), backtick, alias, alias fungsi, child/link, digit 1054 |
| `query_order_errors` | arah salah, injeksi, `rand()`, list (`TypeError` 500), backtick salah, kolom tak dikenal 403 |
| `query_group_by` | satu/multi/backtick/alias/link/child; list `TypeError`, `status desc` 417 |
| `query_paging` | `limit_start`/`limit_page_length` (str, int, 0, -1, `abc`), v1 `limit` vs `limit_page_length`, v2 `start`/`limit`/`has_next_page` (0, -1, -2, `start=-1`) |
| `query_distinct` | `distinct` di client (kebenaran Python), v2, `get_count` |
| `query_pluck_aslist` | `reportview.get_list` `pluck`/`as_list`/`update`; `reportview.get` `pluck` 500; `client.get_list` `as_dict=0` |
| `client_get_list` | jalur dasar, `parent` (JOIN parent), `expand` (DEV-14 bila `*`), `debug` (langkah `deviation:`) |
| `client_get_list_errors` | `FrappeTypeError` untuk `fields`/`filters`/`order_by`/`limit_page_length`; `order_by`/`group_by` list 500; DocType tidak ada 404 |
| `client_get_count` | filter JSON/str/angka/dict, `cache=1` 500, `limit` (Cache-Control private), `distinct`, user_perm |
| `client_get_value` | filter str/dict/list JSON, `fieldname` JSON list, `as_dict` 0/1, tanpa hasil (`{}` dengan dan tanpa `message`), Single (list, str, dict `enabled 0`/`"0"`), DocType tidak ada |
| `client_get_single_value` | Int/Currency/Date kosong/Datetime `modified`/teks kosong, field tak dikenal 417, System Settings `time_zone` |
| `resource_list` | `/api/resource/<dt>` default (20, tanpa ORDER BY), `fields`, `filters`, `limit`/`limit_page_length`, `as_dict`/`debug` sbool, QUERY, `fields=name` 500 orjson, `doctype` ganda 500 |
| `v2_document_list` | `/api/v2/document/<dt>`: `has_next_page`, tanpa ORDER BY, `as_dict="0"`, `group_by` agregat, child query, error format v2 (field fungsi string 417, filter bukan JSON 500, DocType tidak ada 404) |
| `v2_doctype_count` | `/api/v2/doctype/<dt>/count` dengan/tanpa filter, POST 405 |
| `query_user_limited` | KT Simple (permlevel 1 terbaca), Country, Module Def (select), ToDo (hook), Contact (`if_owner`), KT Child tanpa parent 403 dan dengan `parent`, link `user.full_name` dengan kondisi ON, `*` reportview |
| `query_user_perm` | User Permission di `client.get_list`/v1/v2/reportview/`get_count`/`get_value` (`{}`), link KT Parent `simple.title` |
| `query_guest` | semua endpoint di atas sebagai Guest: 403 method, 403 v1 `Insufficient Permission`, 403 v2 |

Perkiraan: 41 file, ±400 langkah. Ditambah skenario topik lain, ambang 150 skenario `read/` tercapai bila topik
meta/perm/auth/API menyumbang ±80.

### 7.6 Property test 1.000 kombinasi filter

**Tujuan**: untuk setiap kombinasi filter sah, status dan body oracle = Karat (baris, urutan key, tipe int/float,
`null` vs `""`).

**Tempat**: mode baru `karat-difftest --proptest scenarios/proptest/filters.yaml [--cases 1000] [--seed N]`, dijalankan
tahap CI difftest setelah pemulihan DB (kedua DB identik dari snapshot) dan Karat menyala di :8022. HTTP ke kedua
server lewat klien yang sudah ada (login per user, serial). Dependency: `proptest` (`default-features = false,
features = ["std"]`) untuk generator dan shrinking (baris baru di `docs/deps.md`); alternatif tanpa dependency:
generator SplitMix64 sendiri + shrinking "buang satu filter" sederhana.

**Spesifikasi dataset** (`filters.yaml`, dibaca saat start):

```yaml
doctypes:
  - doctype: Currency           # Administrator; user_limited punya select
    fields: [name, enabled, fraction_units, smallest_currency_fraction_value, symbol, symbol_on_right, number_format, creation]
  - doctype: Country            # ketiga user (role All)
    fields: [name, country_name, code, date_format, time_format, time_zones]
  - doctype: DocType            # child fields.* dan link module.*
    fields: [name, module, istable, issingle, is_submittable, track_changes, sort_field, sort_order, creation]
    child: {fields: [fieldname, fieldtype, reqd, permlevel, length, options]}
    link: {module: [app_name]}
  - doctype: KT Simple          # user_perm (User Permission); selalu di-AND `name like kt-simple-seed-%`
    fields: [name, title, qty, rate, amount, status, posting_date, user, secret_note]
users: {Administrator: 0.6, user_limited@example.com: 0.2, user_perm@example.com: 0.2}
endpoints: {client_get_list: 0.45, v2_document: 0.35, reportview_get: 0.1, client_get_count: 0.1}
```

Pool nilai per kolom diambil saat start dari DB oracle (`SELECT DISTINCT col ... LIMIT 30`, lewat URL `--oracle-db`
yang sudah dipakai `db_check`), ditambah nilai batas: `""`, `None`, `0`, min−1, max+1, prefiks `X%`, `%x%`, `_`.

**Generator**:

- Operator per kelas fieldtype: teks/Link/Select (`= != like "not like" in "not in" is < >`), angka/Check (`= != < >
  <= >= =< => in "not in" between is`), Date/Datetime (`= != < > >= <= between is timespan`, timespan hanya
  nilai yang dikenal).
- Bentuk filter acak: `[f,op,v]`, `[dt,f,op,v]`, `{f: [op,v]}`, `{f: v}`, `` `tabDT`.`f` ``, child `fields.x` dan
  `[DocField, x, op, v]`, link `module.app_name`.
- 0–4 filter AND, `or_filters` 0–3 (30%); bersarang (`[a,"or",[b,"and",c]]`, kedalaman ≤ 2) hanya untuk
  `v2_document` (jalur lain menolak dengan 404).
- `fields`: `name` + 1–4 kolom, kadang field child/link; 10% agregat `{"COUNT": "*"}` dengan `group_by`.
- `order_by` selalu deterministik: `<kolom acak> <arah>, name asc` (untuk join child: `name asc, fields.idx asc`);
  `limit` 0 (50%) atau 1–20, `offset` 0–5.
- Kasus yang di oracle bukan 200 dicatat sebagai "tidak sah", tidak dihitung; generator berjalan sampai 1.000 kasus
  sah (batas 1.300) dan gagal bila rasio tidak sah > 20% (tanda generator salah).

**Pembanding**: status, lalu body JSON ketat (urutan key, tipe) seperti difftest biasa; `client_get_count` juga
dicek silang dengan panjang hasil `client_get_list` tanpa limit untuk filter yang sama di sisi oracle.

**Determinisme**: tanpa `NOW()`; tanpa `*` di v2 (urutan `set`); timespan dilewati bila jam lokal 23:59–00:01;
data hanya dari snapshot (tanpa tulisan). Seed default tetap di CI (reproduksi), `--seed random` untuk eksplorasi.

**Laporan dan shrinking**: kasus gagal diperkecil (buang filter, buang field, sederhanakan nilai), lalu dicetak
sebagai langkah YAML siap tempel ke `scenarios/read/` (aturan "setiap bug jadi skenario").

**Runtime** [O sebagian]: `client.get_list` Currency di oracle ±10 ms per request (30 request 0,32 s); 1.000 kasus ×
2 server ≈ 20–40 detik, ditambah login dan pengambilan pool. Dalam anggaran tahap CI difftest.

**Uji pendamping tanpa server**: unit test generator (setiap kasus terbangun oleh mesin Karat tanpa error untuk meta
fixture), dan mode `--proptest-dry` yang hanya mencetak kasus.

### 7.7 Unit test yang perlu

- Parser: `split_commas`, `_validate_select_field` (semua cabang pesan), `DynamicTableField::parse` (alias terakhir,
  `allow_tab_notation`, bukan alnum), `parse_string_field`, `_validate_order_by` (arah, field berspasi).
- Fungsi/operator dict: setiap pesan `SQLFunctionParser`, label 2.7 (tanpa dan dengan join), kurung aritmetika.
- Filter: semua baris tabel 2.4.1 sebagai SQL+bind, bersarang (presedensi kiri-ke-kanan, error dan `repr`), `or_filters`
  bersarang, child otomatis vs CORE_DOCTYPES, IFNULL compat dengan backtick/link.
- Tanggal: `get_timespan_date_range` untuk 25 nilai pada tanggal tetap (termasuk akhir bulan, akhir tahun, kabisat,
  `first_day_of_week` Senin/Minggu), `get_date_range`, `convert_type_for_between_filters`.
- Nested set: SQL dua langkah dengan `QueryEnv` palsu.
- Eksekusi: `pluck` kolom pertama, `_name_field_injected` (dict dan list), duplikat key nilai terakhir, `update`.
- Utilitas DB (uji DB `KARAT_TEST_SITES`, dalam transaksi yang di-rollback): `get_value` semua cabang 2.9, `cast`
  Single, `exists` Single, `count` DISTINCT, `set_value` (`modified`), `set_single_value` + `singles::invalidate`,
  `delete`, savepoint (tulis, savepoint, tulis, rollback_to → tulisan pertama tetap).
- Pemetaan error MySQLdb: 1054 → `OperationalError`, 1146 dan 1064 → `ProgrammingError` [O]; 1062 (`IntegrityError`)
  dan 1052 (kolom ambigu) belum diamati di oracle, verifikasi saat implementasi; teks `repr` (kutip tunggal/ganda).
- Registry: tiga `ParamType` baru dengan teks `FrappeTypeError` persis.

## 8. Perkiraan ukuran dan urutan kerja

| Bagian | Baris produksi | Baris uji |
| --- | --- | --- |
| `QueryEnv` async + refactor M1 (tanpa perubahan perilaku) | 400 | 100 |
| AST + label renderer | 500 | 250 |
| Field dict (`SQLFunctionParser`) | 350 | 200 |
| Child/link/`ChildQuery` + join | 600 | 300 |
| Filter bersarang, operator baru, tanggal, nested set, paritas error Python | 700 | 450 |
| Eksekusi (`pluck`, `as_list`, `update`, `run=0`, masking hook) | 250 | 120 |
| Pemetaan error MySQLdb | 150 | 60 |
| Utilitas DB + savepoint + `value_cache` | 600 | 350 |
| reportview (`setup_group_by`, `validate_fields` bertitik) | 300 | 150 |
| Endpoint `frappe.client.*`, v1 list, v2 list/count, `ParamType` | 700 | 200 |
| Property test harness | 800 | 150 |
| **Total** | **±5.350** | **±2.330** |

Skenario: ±41 file, ±400 langkah; property test 1.000 kasus.

Urutan kerja (setiap langkah diakhiri skenario hijau di oracle, merah di Karat, lalu hijau):

1. Pemetaan error MySQLdb (C10–C12) dan `QueryEnv` async (C13). Skenario M1 tetap hijau.
2. Field dict + label (C2, C14) → `query_fields_aggregate/functions/arith/errors`, `setup_group_by`.
3. Filter: bersarang, operator, nilai, tanggal, nested set (C4–C7) → `query_filter_*`, `query_op_*`.
4. Join child/link/`ChildQuery` (C3) → `query_fields_child/link`, `query_filter_child/link`, `validate_fields`
   bertitik (C18).
5. Opsi eksekusi (C8) dan utilitas DB (C17, FR-DB-6/7) dengan uji DB.
6. Endpoint (C16) bersama topik API: `client_*`, `resource_list`, `v2_*`, `query_paging`, `query_order_default`.
7. Permission (C1) bersama topik perm: `query_user_*`, `query_guest`; hapus S-QUERY-01.
8. Property test harness, jalankan 1.000 kasus, ubah setiap kegagalan menjadi skenario.
9. Perbarui `docs/stubs.md` (5.3), `docs/deviations.md` (DEV baru 5.2, DEV-14 diperluas), `docs/upstream-map.md`.

## Pertanyaan terbuka

- **Q-1 Renderer pypika penuh?** Label kolom cukup dengan renderer ekspresi (7.3). Teks `debug`, pesan 1064, dan
  `_debug_messages` "Syntax error in query" baru bisa identik bila Karat juga merender seluruh query gaya pypika dan
  me-mogrify nilai seperti mysqlclient. Usulan: DEV di M2; bila user ingin identik, draft ADR (D-6 menyebut ADR bila
  sea-query tidak cukup).
- **Q-2 Fixture DocType tree** (`KT Tree`, `is_tree=1`) di `karat_fixtures` supaya jalur positif nested set bisa
  di-diff. Butuh rebuild oracle dan snapshot baru (bukan wewenang agen riset).
- **Q-3 Normalisasi difftest "urutan key bebas"** untuk path tertentu (hasil `*` berpermission di v2 dan `expand`),
  atau cukup DEV-14 dan hindari di skenario?
- **Q-4 FR-DB-4 vs paritas error**: allowlist kolom dari `table_columns` lalu meniru pesan 1054 MariaDB 11.8, atau
  meneruskan identifier yang lolos regex ke MariaDB dan memetakan errornya. Usulan: allowlist + tiru (lebih aman,
  sesuai SPEC), dengan uji yang membandingkan teks ke server saat CI.
- **Q-5 Dataset property test**: cukup data snapshot (Currency, Country, DocType/DocField, seed KT Simple), atau
  perlu dataset KT Simple tambahan (`e2e-pt-*`) yang disisipkan harness ke kedua DB setelah pemulihan?
- **Q-6 Bentuk antarmuka mesin ↔ meta/perm**: catatan ini mengusulkan `get_query` async dengan `QueryEnv`
  (7.1); [perm.md](perm.md) §7.3 mengusulkan mesin tetap sinkron dengan katalog `QueryCatalog` + `PermPlan` data
  murni dan `QueryError::Need(...)` yang memicu ulang build. Keduanya bisa memakai `PermPlan` sebagai masukan
  permission. Bila pola sinkron dipilih, kebutuhan DB di tengah build juga harus lewat `Need`: hasil nested set
  (`Need::NestedSet { doctype, name, hierarchy }`, query `lft/rgt` dijalankan saat build di upstream), `table_columns`
  (`TableMissingError`), dan meta child untuk join otomatis; `ChildQuery` cukup dijalankan setelah query utama.
  Perlu satu keputusan bersama sebelum implementasi.
