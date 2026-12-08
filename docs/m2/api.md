# M2: REST API jalur baca (FR-API-1/2 baca, FR-API-3..5) dan `frappe.client` baca

Catatan riset M2, 7 Desember 2026. Cakupan: routing `/api` (v1 dan v2), endpoint resource v1 (`/api/resource`),
semua rute v2 (`/api/v2/...`, fokus rute baca), dispatch method v2, method baca `frappe.client.*`, amplop respons dan
error (`utils/response.py`). Permission per user dibahas tuntas di [perm.md](perm.md); mesin query (operator, join,
agregat) di catatan DB. Dokumen ini memakai keduanya sebagai dependensi dan fokus pada transport, parameter, bentuk
respons, dan routing.

Penanda sumber:

- **[O]** diverifikasi ke oracle (curl ke `127.0.0.1:8020`, Host `oracle.localhost`, 7 Des 2026).
- **[O-c]** diverifikasi lewat `bench console` oracle (baca saja, transaksi di-rollback).
- **[S]** hanya dari membaca source `reference/frappe` (v16.63.1).
- **[K]** diamati pada Karat HEAD (`target/debug/karat`, DB pribadi `karat_m2api`).

Data oracle hidup berisi dokumen agen lain (27 KT Simple saat riset, 3 di antaranya seed). Contoh yang memakai hasil
list tanpa filter hanya menggambarkan bentuk; skenario difftest wajib memfilter ke seed atau ke data yang dibuat
skenario itu sendiri.

## 0. Ringkasan

- **Karat saat ini** [K]: `/api/resource/*` 501 (S-HTTP-10), `/api/v2/*` 501 untuk semua rute termasuk
  `/api/v2/method/ping` (S-HTTP-09), semua `frappe.client.*` 501 lewat jalur S-HTTP-02, `PATCH /api/resource/KT
  Simple` 501 (oracle 405 HTML). Yang sudah sama: dispatch `cmd` sebelum `/api`, `/api/method/*` v1, `/api/<lain>`
  404 `{"exc_type":"DoesNotExistError"}`, HEAD `/api/method/ping` 403.
- **Routing adalah port werkzeug 3.1.9**, bukan pencocokan prefix: rute statis menang atas dinamis, `<path:name>`
  menelan sisa path, metode yang tidak cocok pada rule berakhiran `/` menjadi **404** (bukan 405), dan header `Allow`
  pada 405 mengikuti urutan `set` Python (berubah tiap oracle restart).
- **Tiga perilaku default yang mengejutkan** [O]: (1) `/api/resource` dan `frappe.client.get_list` **tanpa
  `ORDER BY`** bila `order_by` tidak dikirim (urutan baris = rencana MariaDB, bukan `creation desc`); (2) v1 baca
  dokumen memakai `as_dict(no_nulls=True)` (null dibuang) sedangkan v2 dan `frappe.client.get` menyertakan null;
  (3) v2 list memakai mesin qb non-compat (order tanpa arah = DESC, tanpa `IFNULL`) dan menaruh `has_next_page`
  **sebelum** `data`.
- **Validasi pydantic terlihat dari luar**: semua jalur yang berakhir di `frappe.client.get_list` (termasuk
  `/api/resource` dan `frappe.client.get_value`) menghasilkan 417 `FrappeTypeError` dengan teks tipe union persis.
- **Yang perlu keputusan**: teks SQL di `debug` (pypika vs sea-query), seed fixture untuk child table dan docstatus,
  cakupan `discovery`/`mcp`, dan perluasan DEV-14 untuk ekspansi `*` di v2 dan `expand`.

## 1. Sumber upstream

| Path | Fungsi (baris) | Isi |
| --- | --- | --- |
| `frappe/app.py` | `application` (sekitar 100-160), `handle_exception` (363, dibungkus `handle_does_not_exist_error`) | Dispatch: `form_dict.cmd` dulu, lalu `path.startswith("/api/")` → `frappe.api.handle` |
| `frappe/api/__init__.py` | `handle` (23), `API_URL_MAP` (91), `get_api_version` (103) | Log API Request, `bind_to_environ().match()`, `NotFound` → `DoesNotExistError`, `data` → `frappe.response["data"]` |
| `frappe/api/v1.py` | `document_list` (10), `handle_rpc_call` (33), `create_doc` (42), `update_doc` (48), `delete_doc` (66), `read_doc` (73), `get_values_for_link_and_dynamic_link_fields` (90), `get_values_for_table_and_multiselect_fields` (105), `execute_doc_method` (114), `get_request_form_data` (134), `url_rules` (146) | REST v1 |
| `frappe/api/v2.py` | `handle_rpc_call` (31), `login` (57), `logout` (62), `read_doc` (67), `document_list` (81), `count` (166), `create_doc` (174), `copy_doc` (186), `update_doc` (197), `delete_doc` (214), `get_meta` (220), `execute_doc_method` (225), `run_doc_method` (246), `url_rules` (288) | REST v2 |
| `frappe/api/discovery.py` | `DiscoveryCacheUnavailable` (24, 503), `root` (29) dan lima endpoint lain (semua `only_for(SYSTEM_USER_ROLE)`), `_trigger_cache_build` (230, `frappe.enqueue`) | Discovery v2 |
| `frappe/mcp/__init__.py` | `handle` (10, `enable_mcp` atau `NotFound`) | MCP v2 |
| `frappe/handler.py` | `handle` (49), `execute_cmd` (68), `is_valid_http_method` (102), `logout` (116), `get_attr` (280), `run_doc_method` (296) | RPC v1 |
| `frappe/client.py` | `get_list` (27), `get_count` (79), `get` (95), `get_value` (121), `get_single_value` (176), `has_permission` (325), `get_doc_permissions` (336), `get_password` (356), `get_js` (369), `get_time_zone` (373), `is_document_amended` (425), `validate_link_and_fetch` (436) | Method baca (tulis: 184-322, 379) |
| `frappe/utils/response.py` | `report_error` (39), `is_traceback_allowed` (68), `_link_error_with_message_log` (81), `build_response` (91), `as_json` (146), `_make_logs_v1` (190), `_make_logs_v2` (212), `json_handler` (222) | Amplop |
| `frappe/__init__.py` | `whitelist` (438), `is_whitelisted` (485), `only_for` (561), `has_permission` (613), `get_attr` (1143), `call` (1154), `get_newargs` (1182), `get_list` (1374), `get_all` (1397) | Registry dan pemanggilan |
| `frappe/utils/typing_validations.py` | `validate_argument_types` (32), `raise_type_error` (65), `transform_parameter_types` (99) | Validasi pydantic |
| `frappe/desk/reportview.py` | `get_count` (80), `get_form_params` (128), `validate_args` (136), `validate_fields` (151), `validate_filters` (186), `update_wildcard_field_param` (304), `parse_json` (321), `get_parenttype_and_fieldname` (342) | Dipakai `frappe.client.get_list`/`get_count` dan v2 `count` |
| `frappe/model/qb_query.py` | `DatabaseQuery.execute` (26) | `frappe.get_list` |
| `frappe/database/query.py` | `Engine.get_query` (246), `check_select_permission` (1499), `_raise_permission_error` (1505), `_get_cached_permitted_fields` (1125), `apply_field_permissions` (1513, ekspansi `*` 1585) | Mesin query |
| `frappe/database/database.py` | `get_values_from_single` (730), `get_single_value` (896), `_log_query`/`log_query` (400-428) | Single dan debug |
| `frappe/model/document.py` | `check_permission` (636), `_handle_permission_failure` (655), `raise_no_permission_to` (662), `apply_fieldlevel_read_permissions` (1206), `copy_with_fieldlevel_read_permissions` (1238), `is_whitelisted` (1988), `__json__` (2338), `as_dict` (2753), `copy_doc` (3943) | Dokumen |
| `frappe/model/meta.py` | `Meta.as_dict` (180, `_serialize` 1077), `get_default_df` (970) | Meta v2 |
| `frappe/permissions.py` | `check_doctype_permission` (924), `handle_does_not_exist_error` (941) | 404 → 403 |
| `frappe/modules/utils.py` | `get_doctype_module` (sekitar 295), `load_doctype_module` (308), `get_module_name` (330) | v2 `/method/<doctype>/<m>`, `ImportError` |
| `frappe/utils/data.py` | `getdate` (119), `cast` (1062), `sbool` (1218), `parse_json` (2771), `attach_expanded_links` (3082) | |
| `frappe/utils/__init__.py` | `get_safe_filters` (981) | |
| `frappe/utils/caching.py` | `http_cache` (212) | `is_document_amended` |
| werkzeug 3.1.9 (container oracle) | `routing/matcher.py:StateMachineMatcher.match`, `routing/map.py:624`, `exceptions.py:MethodNotAllowed` (364) | Routing, 405, `Allow` |

Desk JS yang memanggil API ini (`public/js/frappe`): `db.js` (`frappe.client.get_value` GET, `get_single_value` GET,
`get` GET; `frappe.db.get_list` memakai `frappe.desk.reportview.get_list`, `count` memakai
`frappe.desk.reportview.get_count`), `form/form.js:1400` dan `form/toolbar.js:785` (`is_document_amended`),
`views/kanban*/` (`get_doc_permissions`), `form/controls/link.js:986` (`validate_link_and_fetch`), `list/bulk_operations.js`
dan `form/multi_select_dialog.js` (`frappe.client.get_list`). Tidak ada pemanggil `/api/resource` atau `/api/v2` di
Desk [S].

## 2. Perilaku presisi

### 2.1 Dispatch sampai `api.handle` [S, O]

1. `app.py:application`: bila `form_dict.cmd` truthy, **selalu** jalur `handler.handle` v1, apa pun path-nya.
   `GET /api/resource/KT Simple?cmd=frappe.ping` → `{"message":"pong"}`, juga
   `GET /api/v2/method/frappe.client.get_list?cmd=frappe.ping` → `{"message":"pong"}` (amplop v1, bukan `data`)
   [O]. Karat sudah sama [K].
2. Path diawali `/api/` → `frappe.api.handle(request)`. `/api` tanpa slash bukan API (renderer website).
3. `handle`: bila System Settings `log_api_requests`, `API Request Log.deferred_insert()` (oracle: 0, S-HTTP-08).
4. `API_URL_MAP.bind_to_environ(environ).match()`; `NotFound` → `raise frappe.DoesNotExistError` tanpa pesan.
   `MethodNotAllowed` dan `RequestRedirect` **tidak** ditangkap: lolos ke `app.py` sebagai `HTTPException` dan
   dijawab halaman HTML werkzeug.
5. `data = endpoint(**arguments)` (argumen hanya dari URL). `Response` → dikembalikan apa adanya. `data is not None`
   → `frappe.response["data"] = data`. Lalu `build_response("json")`.
6. Versi API (`get_api_version`) ditentukan dari path: diawali `/api/v2` → v2, selain itu v1. Ini menentukan bentuk
   log pesan (`_make_logs_v1`/`_v2`) dan body error (`report_error`), juga untuk jalur `cmd` di bawah `/api/v2`.

### 2.2 Peta URL werkzeug [S, O]

`Map([Submount("/api", v1), Submount("/api/v1", v1), Submount("/api/v2", v2)], strict_slashes=False,
merge_slashes=False)`. Rule yang `methods`-nya memuat `GET` otomatis mendapat `HEAD`.

| Versi | Rule | Methods | Endpoint |
| --- | --- | --- | --- |
| v1 | `/method/<path:method>` | semua | `handle_rpc_call` (`method.split("/")[0]`, set `cmd`, `handler.handle`) |
| v1 | `/resource/<doctype>` | GET, QUERY (+HEAD) | `document_list` |
| v1 | `/resource/<doctype>` | POST | `create_doc` (M3) |
| v1 | `/resource/<doctype>/<path:name>/` | GET (+HEAD) | `read_doc` |
| v1 | `/resource/<doctype>/<path:name>/` | PUT | `update_doc` (M3) |
| v1 | `/resource/<doctype>/<path:name>/` | DELETE | `delete_doc` (M3) |
| v1 | `/resource/<doctype>/<path:name>/` | POST, QUERY | `execute_doc_method` |
| v2 | `/mcp` | POST, GET, DELETE | `frappe.mcp.handle` |
| v2 | `/discovery`, `/discovery/search`, `/discovery/method`, `/discovery/method/<method>`, `/discovery/doctype/<doctype>`, `/discovery/doctype/<doctype>/method/<method>` | GET (+HEAD) | `discovery.*` |
| v2 | `/method/login` | semua | `login` (tidak melakukan apa pun) |
| v2 | `/method/logout` | POST | `logout` |
| v2 | `/method/ping` | semua | `frappe.ping` (tanpa cek whitelist/method) |
| v2 | `/method/upload_file` | POST | `handler.upload_file` (M4) |
| v2 | `/method/<method>` | semua | `handle_rpc_call(method)` |
| v2 | `/method/run_doc_method` | GET, POST, QUERY | `run_doc_method` |
| v2 | `/method/<doctype>/<method>` | semua | `handle_rpc_call(method, doctype)` |
| v2 | `/document/<doctype>` | GET, QUERY (+HEAD) | `document_list` |
| v2 | `/document/<doctype>` | POST | `create_doc` (M3) |
| v2 | `/document/<doctype>/<path:name>/` | GET (+HEAD) | `read_doc` |
| v2 | `/document/<doctype>/<path:name>/copy` | GET (+HEAD) | `copy_doc` |
| v2 | `/document/<doctype>/<path:name>/` | PATCH, PUT | `update_doc` (M3) |
| v2 | `/document/<doctype>/<path:name>/` | DELETE | `delete_doc` (M3) |
| v2 | `/document/<doctype>/<path:name>/method/<method>/` | GET, POST, QUERY | `execute_doc_method` |
| v2 | `/doctype/<doctype>/meta` | GET (+HEAD) | `get_meta` |
| v2 | `/doctype/<doctype>/count` | GET, QUERY (+HEAD) | `count` |

Semantik pencocokan (`StateMachineMatcher.match`, werkzeug 3.1.9 di container oracle):

- Path dipecah per `/` dan dicocokkan per segmen. **Transisi statis dicoba dulu**, baru dinamis (diurutkan menurut
  bobot). Jadi `/api/v2/method/run_doc_method` → rule statis `run_doc_method`, bukan `<method>`; `/api/v2/method/a`
  (satu segmen) → `<method>`, `/api/v2/method/KT Simple/x` (dua segmen) → `<doctype>/<method>` [O].
- `<path:name>` final: menelan sisa path termasuk `/`. `GET /api/resource/KT Simple/a/b` → `name = "a/b"` → 404 `KT
  Simple a/b not found` [O]. `GET /api/v2/document/KT Simple/a/copy/copy` → `copy_doc` dengan `name = "a/copy"`;
  `GET /api/v2/document/KT Simple/copy/x` → `read_doc` dengan `name = "copy/x"`;
  `GET /api/v2/document/KT Simple/seed/method/get_title` → `execute_doc_method` [O]. Konsekuensi: `PUT`/`DELETE`
  `/api/v2/document/<dt>/<n>/copy` cocok ke `update_doc`/`delete_doc` dengan `name = "<n>/copy"` [O].
- Rule berakhiran `/` dengan request tanpa slash akhir dicocokkan lewat cabang "slash akhir" yang **tidak mencatat
  `have_match_for`**. Akibatnya metode yang tidak cocok pada rule dokumen menjadi `NotFound` → 404
  `DoesNotExistError` tanpa pesan, bukan 405 [O]:
  - v1: `PATCH /api/resource/<dt>/<n>` → 404 `{"exc_type":"DoesNotExistError"}`.
  - v2: `POST` dan `QUERY` `/api/v2/document/<dt>/<n>` → 404 `{"errors":[{"type":"DoesNotExistError"}]}`.
- Rule tanpa slash akhir yang path-nya cocok tetapi metodenya tidak → 405 HTML werkzeug [O]:
  `PUT|PATCH|DELETE /api/resource/<dt>` dan `/api/v2/document/<dt>` (`Allow: GET, POST, HEAD, QUERY`),
  `POST|PUT|PATCH|DELETE|QUERY /api/v2/doctype/<dt>/meta` (`Allow: GET, HEAD`), `POST|PUT|PATCH|DELETE
  /api/v2/doctype/<dt>/count` (`Allow: GET, HEAD, QUERY`), `POST|QUERY /api/v2/document/<dt>/<n>/copy` (`Allow: GET,
  HEAD`). Body (`text/html; charset=utf-8`, 153 byte):
  `<!doctype html>\n<html lang=en>\n<title>405 Method Not Allowed</title>\n<h1>Method Not Allowed</h1>\n<p>The method
  is not allowed for the requested URL.</p>\n`. `Cache-Control` no-store dan cookie tetap ditambahkan
  `process_response` [O].
- **Urutan `Allow`**: `", ".join(list(have_match_for))`, `have_match_for` adalah `set` string → urutan bergantung
  `PYTHONHASHSEED` acak per start proses (gunicorn `--preload`, tidak ada `PYTHONHASHSEED` di environ PID 1 [O]).
  Stabil selama oracle tidak restart, tetapi bukan kontrak.
- Slash akhir: nginx oracle me-redirect 301 (`/api/resource/KT Simple/` → `Location: /api/resource/KT%20Simple`,
  query dipertahankan) sebelum Frappe [O]. Karat sudah punya lapisan nginx ini (M1).
- Path tak dikenal: `/api/resource` → 404 `{"exc_type":"DoesNotExistError"}`, `/api/v2`, `/api/v2/nope`,
  `/api/v2/document` → 404 `{"errors":[{"type":"DoesNotExistError"}]}` [O].

### 2.3 Amplop respons [S, O]

- `frappe.local.response` dimulai `{"docs": []}`; `build_response` membuang `docs` kosong. Urutan key = urutan
  sisip (orjson). Sukses v1 resource: `{"data": ...}`; v1 method: `{"message": ...}` (M1). v2: `{"data": ...}` untuk
  semua rute, termasuk method. Endpoint mengembalikan `None` → tanpa key `data` (mis. v2 `/method/login` → `{}`).
- Key yang diisi endpoint sebelum `data` muncul **sebelum** `data`: v2 `document_list` → `{"has_next_page": ...,
  "data": [...]}`; v2 `execute_doc_method` → `docs` dulu.
- `Content-Type: application/json` (tanpa charset), `Cache-Control: no-store,no-cache,must-revalidate,max-age=0`
  kecuali ditimpa `response_headers` (`get_count` dengan `limit`, `is_document_amended`, `validate_link_and_fetch`).
- Log v1 (`_make_logs_v1`): `exc` (traceback, bila diizinkan), `_server_messages` (bila ada pesan),
  `_debug_messages` (bila `debug_log` dan traceback diizinkan), `_error_message` (`flags.error_message`).
- Log v2 (`_make_logs_v2`): `messages` = `message_log` **mentah** (termasuk `raise_exception` dan
  `__frappe_exc_id`), `debug` = `[{"message": m}, ...]` bila diizinkan. Tidak ada `_error_message` di v2.
- `json_handler`: `Document` → `__json__()` = `as_dict(no_nulls=True)`; `Meta` → `Meta.as_dict(no_nulls=True)`
  (`_serialize`); date/datetime/time → `str()`; timedelta → `format_timedelta`; Decimal → float.

### 2.4 Body error [S, O]

`report_error(status)` (setelah `handle_exception` menentukan status dari `http_status_code`):

- `allow_traceback = is_traceback_allowed() and (status != 404 or conf.logging)`, dengan `is_traceback_allowed` =
  System Settings `allow_error_traceback` (oracle 1) dan bukan `flags.disable_traceback` dan user System User.
  Administrator, `user_limited`, `user_perm` adalah System User; Guest bukan.
- **v1**: bila diizinkan, `exception` = baris terakhir traceback (`str` kelas + pesan; pesan multi-baris → baris
  terakhirnya, mis. `Error: No module named 'frappe.core.doctype.nope_doc'` untuk `ImportError`) dan `exc`; selalu
  `exc_type`. Urutan key: `exception`, `exc_type`, `exc`, `_server_messages`, `_error_message`.
- **v2**: `errors = [error_log]`, `error_log = {"type": exc_type}`, lalu `exception` = **seluruh traceback** bila
  diizinkan, lalu `_link_error_with_message_log`: pesan pertama di `message_log` dengan
  `__frappe_exc_id == getattr(exc, "__frappe_exc_id", None)` dipindah ke `error_log` (`update`), lalu
  `raise_exception` dan `__frappe_exc_id` dibuang. Pesan lain tetap di `messages` (mentah).
- **Jebakan `None == None`** [O]: exception yang di-`raise` tanpa `frappe.throw` (tidak punya `__frappe_exc_id`)
  menautkan pesan **pertama yang juga tidak punya** `__frappe_exc_id` (pesan `msgprint` biasa). Contoh `user_limited`
  `GET /api/v2/document/Nope Doc`: `PermissionError` dari `check_doctype_permission` menautkan msgprint "does not
  have doctype access" → `{"errors":[{"type":"PermissionError","message":"User <strong>user_limited@example.com</strong>
  does not have doctype access via role permission for document <strong>DocType</strong>","as_table":false,
  "title":"Message"}]}`, tanpa `messages`. Karat `report_error` v2 saat ini hanya menautkan bila `err.exc_id` ada
  (`crates/karat-http/src/response.rs:130`) → akan menghasilkan `messages` + error tanpa pesan. Harus diperbaiki.
- `handle_does_not_exist_error` (dekorator `handle_exception`): `DoesNotExistError` yang punya atribut `doctype`
  memanggil `check_doctype_permission(doctype)`; bila user tidak punya `read` atas `doctype` itu, exception diganti
  `PermissionError` (pesan "does not have doctype access...", `message_log` lama dibuang, `disable_traceback` →
  tanpa `exception`/`exc`, `_error_message` "No permission for X"). Ini membuat Guest dan user tanpa hak baca DocType
  `DocType` mendapat 403 untuk DocType/dokumen yang tidak ada (S-MISC-03, perm.md 2.11).
- `PermissionError` 401/403 menambah `WWW-Authenticate: Bearer resource_metadata=".../.well-known/oauth-protected-resource"`
  (OAuth Settings, sudah di Karat M1).

### 2.5 Pemanggilan fungsi dan validasi argumen [S, O]

- `frappe.call(fn, *args, **kwargs)`: `get_newargs` membuang key yang tidak ada di signature (kecuali fungsi punya
  `**kwargs`), juga `ignore_permissions` dan `flags`. **Tidak** ada cek whitelist maupun metode HTTP.
- Fungsi `@frappe.whitelist` dibungkus `validate_argument_types` yang aktif bila ada request (juga untuk panggilan
  internal dari Python, mis. `get_value` → `get_list`). Untuk setiap argumen beranotasi yang dikirim: tipe efektif =
  anotasi ∪ tipe default; pydantic lax (smart union). Gagal → 417 `FrappeTypeError`
  `Argument '<arg>' in '<module>.<qualname>' should be of type '<tipe>' but got '<tipe nilai>' instead.` tanpa
  `_server_messages`. Nama tipe nilai: `str`, `int`, `float`, `list`, `dict`, `NoneType`, dan
  `frappe.types.frappedict._dict` untuk dict hasil `frappe.parse_json`.
- Argumen posisional + kwargs yang sama: tipe divalidasi dulu, lalu CPython melempar `TypeError: get_list() got
  multiple values for argument 'doctype'` (500). Terjadi di `/api/resource/<dt>?doctype=...` [O].
- Argumen wajib hilang: `TypeError: get_list() missing 1 required positional argument: 'doctype'` (500) [O].
- Tipe union yang dibutuhkan (teks persis, [O] untuk yang ditandai):

| Fungsi | Parameter → teks tipe di pesan |
| --- | --- |
| `frappe.client.get_list` | `doctype` `str` [O]; `fields` `str \| list[str \| dict[str, typing.Any]] \| None` [O]; `filters` `str \| list \| dict[str, typing.Any] \| None` [O]; `group_by`, `order_by` `str \| list[str] \| None`; `limit_start` `int \| str \| None`; `limit_page_length` `int \| str` [O] (default 20 → `None` ditolak, float ditolak, `true` diterima); `parent` `str \| None`; `debug`, `as_dict` `bool \| int` [O]; `or_filters` `str \| list[list] \| dict[str, typing.Any] \| None` [O]; `expand` `str \| list[str] \| None` |
| `frappe.client.get_count` | `filters` seperti di atas; `debug`, `cache` `int \| bool` |
| `frappe.client.get` | `name` `str \| int \| None`; `filters`; `parent` `str \| None` |
| `frappe.client.get_value` | `fieldname` `str \| list[str] \| dict[str, typing.Any]`; `filters`; `as_dict`, `debug` `int \| bool`; `parent` |
| `frappe.client.get_single_value` | `doctype`, `field` `str` |
| `frappe.client.has_permission` | `docname` `str \| int`; `perm_type` `str` |
| `frappe.client.get_doc_permissions`, `is_document_amended` | `docname` `str \| int` |

### 2.6 v1 `GET|QUERY /api/resource/<doctype>` (`v1.document_list`) [S, O]

Urutan persis:

1. `form_dict.fields` truthy → `frappe.parse_json` (orjson). `fields=*` atau `fields=name,title` → 500
   `orjson.JSONDecodeError` (`unexpected character` / `invalid literal: line 1 column 1 (char 0)`) [O].
   Nilai `"title"` (string JSON) lolos di sini tetapi gagal di langkah 6 (`json.loads("title")`, 500
   `json.decoder.JSONDecodeError: Expecting value`) [O].
2. `form_dict.expand` truthy → `parse_json` (gagal → 500 orjson) [O].
3. `form_dict.setdefault("limit_page_length", form_dict.limit or form_dict.limit_page_length or 20)`:
   - `limit_page_length` yang sudah ada **menang** atas `limit` (`limit=1&limit_page_length=3` → 3 baris) [O].
   - Query string `limit=0` → `"0"` truthy → `limit_page_length="0"` → `cint` 0 → **tanpa LIMIT** [O].
   - JSON `{"limit":0}` → 0 falsy → 20 baris [O]. JSON `{"limit_page_length":0,"limit":2}` → semua baris [O].
   - `limit=abc` → `"abc"` → `cint` 0 → semua baris [O].
4. `as_dict`, `debug` yang tidak `None` → `sbool` (`"true"/"1"` → True, `"false"/"0"` → False, lainnya tetap).
   `as_dict=abc` → 417 `Argument 'as_dict' in 'frappe.client.get_list' should be of type 'bool | int' but got
   'str' instead.` [O].
5. `frappe.call(frappe.client.get_list, doctype, **form_dict)`: `doctype` posisional; `cmd` tidak ada (bukan jalur
   handler); key asing (`limit`, `distinct`, `start`, `_`, ...) dibuang `get_newargs`. `distinct=1` diabaikan [O].
   `doctype` di form_dict → 500 `got multiple values` [O].
6. `frappe.client.get_list` (2.11).

Hasil: `{"data": [ {...}, ... ]}` atau list of list bila `as_dict` falsy. `HEAD` → 200 dengan header sama
(`Content-Length` body JSON) tanpa body [O].

### 2.7 v1 `GET /api/resource/<doctype>/<name>` (`v1.read_doc`) [S, O]

1. `"run_method" in form_dict` → `execute_doc_method(doctype, name)` (2.9).
2. `frappe.get_doc(doctype, name)`:
   - DocType tidak ada → `get_controller` → 500 `ImportError` (`Module import failed for Nope Doc, the DocType
     you're trying to open might be deleted.\nError: No module named 'frappe.core.doctype.nope_doc'`), untuk user
     mana pun termasuk Guest (Guest: `{"exc_type":"ImportError"}`) [O].
   - Dokumen tidak ada → 404 `DoesNotExistError` `KT Simple nope-x not found` (`doctype` terisi → bisa jadi 403 lewat
     2.4) [O].
   - Single: `name` diabaikan, selalu dokumen Single (`/api/resource/KT Single/abc` → `KT Single`) [O].
3. `doc.check_permission("read")` → `PermissionError` (perm.md). `user_perm` seed-2: 403 dengan `exception`
   `frappe.exceptions.PermissionError`, `_server_messages` `Not allowed for KT Simple: kt-simple-seed-2` (tanpa
   indicator), `_error_message` `You need the 'read' permission on <strong>KT Simple</strong> kt-simple-seed-2 to
   perform this action.` [O].
4. `doc.apply_fieldlevel_read_permissions()` (Administrator: tidak ada efek).
5. `sbool(form_dict.expand_links)` truthy → `doc.as_dict()` (**null ikut**), lalu setiap field Link/Dynamic Link
   bernilai diganti dokumen tertaut (`frappe.get_doc(..., check_permission="read")` +
   `apply_fieldlevel_read_permissions`, diserialisasi `__json__` → null dibuang di dalam dokumen tertaut), lalu
   `attach_expanded_links` untuk tiap child table [O]. `user_limited` + link ke `User` → 403 `No permission for User`
   [O].
6. Selain itu kembalikan `doc` → `__json__` → `as_dict(no_nulls=True)`: field `None` hilang, `""`/`0` tetap, child
   row juga tanpa null [O].

Single dari `tabSingles` [O]: `idx` bertipe **string** `"0"`, `docstatus` int, `creation` NULL → hilang (v1) atau
`null` (v2, `frappe.client.get`).

### 2.8 v1 jalur tulis dan rute lain [S, O]

`create_doc` (POST list), `update_doc` (PUT), `delete_doc` (DELETE) adalah M3. Respons routing-nya tetap harus benar
di M2 (2.2). Guest: `POST /api/resource/Nope Doc` → 500 `ImportError`, `DELETE /api/resource/Nope Doc/x` → 403
`DocType` (dari `frappe.delete_doc`) [O].

### 2.9 `execute_doc_method` v1 (`run_method`) dan v2 (`/method/<m>/`) [S, O]

v1: `method = method or form_dict.pop("run_method")` → tanpa `run_method` (POST/QUERY ke path dokumen) → 500
`KeyError: 'run_method'` [O]. `frappe.get_doc` (error 2.7), `doc.is_whitelisted(method)`: atribut tidak ada →
**`werkzeug.NotFound("Method x not found")`** → 404 HTML werkzeug (`text/html; charset=utf-8`, `<p>Method x not
found</p>`) walau `Accept: application/json`, bahkan untuk Guest (cek permission belum jalan) [O]. Atribut ada tetapi
tidak di-whitelist → 403 `Function <strong>frappe.model.document.<nama></strong> is not whitelisted` (modul =
`method.__module__`, untuk method kelas `Document` = `frappe.model.document`) [O v2]. Lalu `is_valid_http_method`,
`check_permission` (GET/QUERY `read`, POST `write`), `doc.run_method`. Method `Document` yang di-whitelist:
`submit`, `cancel`, `discard`, `rename`, `add_comment` (`document.py:1664-2065`), selebihnya dari controller Python.
v2 sama, ditambah `PERMISSION_MAP`, `apply_fieldlevel_read_permissions`, `frappe.response.docs.append(doc.as_dict())`.

### 2.10 v2 `GET|QUERY /api/v2/document/<doctype>` (`v2.document_list`) [S, O]

1. `fields = parse_json(fields)`, `filters = parse_json(filters)` (orjson; `fields=*` dan `filters=` (string kosong)
   → 500 `JSONDecodeError`) [O]. **Tidak ada** `validate_args`: tidak ada `DataError "Field not permitted"` versi
   reportview, tidak ada `["*"]` → `get_permitted_fields`.
2. `order_by`, `group_by` mentah; `start = cint(args.get("start", 0))`; `limit = cint(args.get("limit", 20))`
   (default hanya bila key **absen**: `limit=` kosong → 0 → `{"has_next_page": true, "data": []}` [O]); `debug`,
   `as_dict` mentah (string tidak di-`sbool`: `as_dict=0` dan `as_dict=false` tetap dict [O]; JSON `false` → list of
   list [O]).
3. `frappe.qb.get_query(table, fields, filters, order_by, offset=start, limit=limit + 1, group_by,
   ignore_permissions=False)` **tanpa `db_query_compat`**: order tanpa arah = `DESC` (`order_by=qty` → `ORDER BY qty
   DESC`, v1 → `ASC`) [O]; filter tanpa `IFNULL` (`status != Closed` → `` `status`<>'Closed' ``, v1 →
   `IFNULL(`status`,'')<>'Closed'`) [O-c]; `fields=["*"]` → `list(permitted_fields_set)` → **urutan `set`** bahkan
   untuk Administrator [O]. `cint` dan `limit + 1` adalah int Python tanpa batas: `limit + 1` atau `start` di atas
   2^64-1 ditulis pypika apa adanya lalu ditolak MariaDB (500 `ProgrammingError`) [O, temuan review RULE2-4].
4. `get_controller(doctype)`; bila kelas punya atribut `get_list` → `controller.get_list(query)` (dipakai DocType
   virtual dan app); hasil bukan QueryBuilder → throw `Error in X.get_list: ...`.
5. `data = query.run(as_dict, debug)`; `frappe.response["has_next_page"] = len(data) > limit`; return
   `data[:limit]`.
6. Kuirk [O]: `limit=0` → `LIMIT 1` → `{"has_next_page": true, "data": []}` (bila ada baris); `limit=abc` → sama;
   `limit=-1` → `limit+1 = 0` → tanpa LIMIT, lalu `data[:-1]` membuang baris terakhir, `has_next_page` true;
   `limit=-2` → 500 `TypeError` `Limit must be a non-negative integer`; `start=-1` → 500 `Offset must be a
   non-negative integer`; `start=abc` → 0. `debug` → key `debug` berisi SQL dengan `LIMIT <limit+1>` [O].
7. Permission: `check_select_permission` → Guest 403 `Insufficient Permission for <strong>KT Simple</strong>`
   (title `Permission Error`); child tanpa parent → 403 `Insufficient Permission for <strong>KT Child</strong>`; Single
   → 500 `ProgrammingError` (tanpa pesan) [O].

### 2.11 `frappe.client.get_list` (dipakai v1 list, `get_value`, method langsung) [S, O]

1. Validasi pydantic (2.5).
2. `args = _dict(doctype, parent_doctype=parent, fields, filters, or_filters, group_by, order_by, limit_start,
   limit_page_length, debug, as_list=not as_dict)`.
3. `reportview.validate_args(args)`: `parse_json` (`filters`/`or_filters`/`fields` string → `json.loads`, `"*"` →
   `["*"]`; `save_user_settings` tidak ada → **`True`**), `setup_group_by` (tidak aktif tanpa
   `aggregate_function`), `validate_fields` (`["*"]` → `get_permitted_fields(...)` dalam **urutan meta**, field tak
   dikenal → 417 `DataError: Field not permitted in query: nope`, field permlevel tinggi dibuang), `validate_filters`
   (list: panjang 3 = `[field, op, value]`, lainnya `[doctype, field, ...]`; selain list: **iterasi** → dict per key,
   string per karakter: `filters="kt-simple-seed-2"` (string JSON) → 417 `Field not permitted in query: k`) [O],
   `strict = None`.
4. `frappe.get_list(**args)` → `qb_query.DatabaseQuery.execute`: `limit_start` → `offset`, `limit_page_length` →
   `limit` (keduanya hanya bila truthy, lalu `cint`), `db_query_compat=True`. **`order_by` default `None` → tanpa
   `ORDER BY`** (berbeda dari `frappe.get_list` yang default `DefaultOrderBy`) [O]. `filters=""` (string kosong) →
   `WHERE name=''` → `[]` [O]. `order_by` list → 500 `TypeError: Order By must be a string` (`frappe.throw`, ada
   `_server_messages`) [O]. Operator tak dikenal → 500 `KeyError: '~~'` [O].
5. `_save_user_settings(None, None, False)` membaca `__UserSettings`/cache (efek samping cache saja, sama dengan
   reportview M1).
6. `expand` falsy → return. Selain itu: bila `fields` truthy dan `fields[0] != "*"`, `expand = [f for f in expand if
   f in fields]`. Lewat `/api/method`, `fields` dan `expand` masih **string** → iterasi karakter + substring → ekspansi
   tidak pernah terjadi [O]. Lewat `/api/resource` atau JSON list → `attach_expanded_links` (2.12).
7. Hasil list of dict (urutan key = SELECT) atau list of list.

Debug (`debug` truthy): `frappe.db.sql(debug=True)` → `debug_log` berisi SQL yang sudah di-mogrify (nilai inline,
format pypika) dan `Execution time: 0.234 ms` [O]. Hanya terlihat bila traceback diizinkan.

### 2.12 `attach_expanded_links` [S, O]

Untuk setiap fieldname di `expand` yang termasuk `meta.get_link_fields() + get_dynamic_link_fields()`: kumpulkan
nilai, `frappe.get_list(link_doctype, filters={"name": ["in", values]}, fields=["*"])` (**dengan** permission,
`fields=["*"]` lewat Engine langsung → urutan `set`) [O-c], lalu ganti nilai di setiap baris dengan dict itu. Nilai
kosong atau tidak terbaca tetap string. Dynamic Link memakai `e.options` (nama field, bukan DocType) sebagai DocType
→ bug upstream [S]. Hasil `user` ter-expand berisi 78 key User dalam urutan `set` (`username, login_before,
form_navigation_buttons, ...`), stabil antar request selama oracle tidak restart [O].

### 2.13 `frappe.client.get_count` dan v2 `count` [S, O]

- `frappe.client.get_count(doctype, filters, debug, cache)`: `form_dict.doctype = doctype`,
  `form_dict.filters = get_safe_filters(filters)` (string JSON non-angka → objek; angka dan teks bukan JSON tetap
  string), `form_dict.debug = debug`, lalu `reportview.get_count()` yang membaca **seluruh** `form_dict`. Akibatnya:
  - `cache=1` (atau `cache=0`) → 500 `TypeError: DatabaseQuery.execute() got an unexpected keyword argument 'cache'`
    (bug upstream, harus ditiru) [O].
  - `filters=kt-simple-seed-1` (bukan JSON) → 500 `json.decoder.JSONDecodeError` dari `reportview.parse_json` [O].
  - `limit=5` → hitungan dibatasi (`SET STATEMENT max_statement_time=1 FOR ...`), `count == limit` →
    `Cache-Control: private,max-age=600,stale-while-revalidate=10800` [O].
  - `debug=1` tidak menghasilkan `_debug_messages` (query dibangun `run=0`) [O].
- v2 `count(doctype)`: `form_dict.doctype = doctype; return get_count()`. Sama, dengan amplop `{"data": n}` [O].
- Single → 500 `ProgrammingError ('DocType', 'KT Single')` [O].

### 2.14 `frappe.client.get` [S, O]

1. `name` truthy → `frappe.get_doc(doctype, name)`; `filters` truthy atau `== {}` → `frappe.get_doc(doctype,
   parse_json(filters))` (SQL `SELECT * ... WHERE ... ORDER BY creation DESC LIMIT 1`, jadi `filters={}` → dokumen
   **terbaru**) [O, O-c]; selain itu `frappe.get_doc(doctype)` (Single; non-Single → 404 `KT Simple None not found`)
   [O].
2. Tidak ditemukan dengan filter → 404 `KT Simple {'title': 'zzz'} not found` (repr dict Python) [O].
3. `doc.check_permission()` (read), `apply_fieldlevel_read_permissions`, return `doc.as_dict()` (**null ikut**,
   child table ikut, properti privat truthy) [O].
4. `name` int lewat JSON (`123`) → `frappe.get_doc("KT Simple", 123)` → 404 `KT Simple 123 not found` [O].

### 2.15 `frappe.client.get_value` [S, O]

1. `frappe.has_permission(doctype, parent_doctype=parent)` gagal → 403 `frappe.throw("No permission for X",
   PermissionError)` (dengan `exception`, indicator red) [O]. Child tanpa `parent` → 403 `No permission for KT Child`;
   dengan `parent` → lanjut [O].
2. `filters = get_safe_filters(filters)`; string → `{"name": filters}` (`"123"` tetap string → `{"name": "123"}`).
3. `fields = parse_json(fieldname)`; gagal → `[fieldname]`. String JSON `"title"` → `"title"` (str). Dict →
   `_dict` → diteruskan ke `get_list` → 417 `... should be of type 'str | list[str | dict[str, typing.Any]] | None'
   but got 'frappe.types.frappedict._dict' instead.` (nama fungsi di pesan: `frappe.client.get_list`) [O].
4. `filters` falsy → `None`.
5. Single → `frappe.db.get_values_from_single(fields, filters, doctype, as_dict)`; selain itu `get_list(doctype,
   filters, fields, debug, limit_page_length=1, parent, as_dict)` (validasi pydantic `get_list`; tanpa `order_by` →
   tanpa ORDER BY; tanpa filter → baris pertama rencana MariaDB) [O].
6. `as_dict` truthy → `value[0]` atau `{}`. Falsy: kosong → `None` (body `{}` tanpa `message`) [O]; satu field →
   skalar, termasuk `None` bila kolomnya NULL (body `{}` juga, `handler.py:handle` `if data is not None`; temuan
   review QRY2-1) [O]; banyak field → list [O].

Single (`get_values_from_single`) [O, S]: tanpa filter dict dan `fields != "*"` → `SELECT field, value FROM
tabSingles WHERE field IN (...) AND doctype=...` **tanpa ORDER BY**, hasil `_dict(rows)` → urutan key = urutan baris
dari index `(doctype, field)` = **alfabetis**, bukan urutan permintaan (`["max_items","rate","enabled","company_name"]`
→ `{"company_name": "", "enabled": 0, "max_items": 0, "rate": 0.0}`). Nilai di-`cast` (`frappe.utils.cast`, sudah ada
di `karat-meta::cast`): Data NULL → `""`, Int → `cint`, Currency → `flt`. Field yang tidak ada di `tabSingles` hilang
dari dict. Filter dict → `get_singles_dict(cast=True)` lalu dibandingkan per key.

### 2.16 `frappe.client.get_single_value` [S, O]

`has_permission(doctype)` (403 seperti 2.15, mis. `user_limited` System Settings) [O]; `frappe.db.get_single_value`:
`SELECT value FROM tabSingles WHERE doctype=... AND field=...` [O-c]; df = field meta atau `get_default_df`
(`creation`/`modified` Datetime, `idx`/`docstatus` Int, `owner`/`modified_by` Link, lainnya Data); field tidak ada →
417 `Field <strong>nope</strong> does not exist on <strong>KT Single</strong>` (ValidationError) [O]; nilai di-`cast`:
Date NULL → **`"0001-01-01"`**, Datetime NULL → `"0001-01-01 00:00:00"` [S], Data NULL → `""`, Currency `0.0` [O].
DocType non-Single → tidak ada baris → `""` untuk field Data (`title`) [O].

### 2.17 Method baca kecil [S, O]

| Method | Perilaku |
| --- | --- |
| `has_permission(doctype, docname, perm_type="read")` | `{"has_permission": frappe.has_permission(doctype, perm_type.lower(), docname)}`; `WRITE` → `write` [O] |
| `get_doc_permissions(doctype, docname)` | `get_lazy_doc` (`get_lazy_controller`: `get_meta` dulu, jadi DocType tak dikenal juga `DoesNotExistError`, bukan `ImportError`; review M2 PERM-3); tidak ada → `{"permissions": {}}` (perm.md: pesan "not found" bocor ke `_server_messages`); `read` 0 → `{"permissions": {}}`; selain itu dict `get_doc_permissions` (non-Administrator diawali `if_owner`, `has_if_owner_enabled`) [O] |
| `get_time_zone()` (allow_guest) | `{"time_zone": defaults["time_zone"]}` → `{"message":{"time_zone":"Asia/Jakarta"}}` [O] |
| `is_document_amended(doctype, docname)` | `@http_cache(max_age=600)`: `GET` dan `frappe.client.is_document_amended` ada di path → `Cache-Control: private,max-age=600`; `has_permission(doctype)` → `frappe.db.exists(doctype, {"amended_from": docname})` (DocType tanpa kolom `amended_from` tetap `None`) → `None` → body `{}` [O] |
| `validate_link_and_fetch` | GET/QUERY saja (POST 403 `Not permitted`); `docname` kosong 417; memakai `search_widget` (FR-DESK-5, M4); `Cache-Control: private,max-age=1800,stale-while-revalidate=7200` bila GET tanpa `fields_to_fetch` [O] |
| `validate_link` | **Tidak ada di v16** (SPEC lampiran B): 417 `module 'frappe.client' has no attribute 'validate_link'` [O]; Karat menjawabnya lewat S-HTTP-02 |
| `get_password` | `only_for("System Manager")` → bukan SM: 403 tanpa pesan; isi butuh Fernet (FR-AUTH-6, M5) [O] |
| `get_js` | `deprecation_dumpster.get_js`; path biasa → 417 `Invalid file path: ...` [O] |

### 2.18 v2 baca dokumen, copy, meta [S, O]

- `read_doc`: `get_doc`, `check_permission("read")`, `apply_fieldlevel_read_permissions`, `_doc = doc.as_dict()`
  (**null ikut**), lalu field Link bernilai `int` → `cstr` (relevan untuk Link ke DocType autoincrement). Single →
  `creation: null`, `idx: "0"` [O].
- `copy_doc`: argumen `ignore_no_copy` **tidak** bisa dikirim (endpoint hanya menerima argumen URL, selalu True) [O].
  `frappe.copy_doc` mengosongkan `name, owner, creation, modified, modified_by, docstatus` (bukan test),
  `amended_from`, `amendment_date`, child juga; `as_dict(no_private_properties=True, no_nulls=True)` → contoh seed-1:
  `{"idx":0,"title":"Alpha","qty":1,"rate":1000.5,"amount":0.0,"status":"Open","doctype":"KT Simple"}` (tanpa
  `docstatus`) [O].
- `get_meta`: `frappe.only_for("All")`: Administrator lolos; user login punya role `All` → lolos **untuk DocType
  apa pun** (`user_limited` membaca meta `User`, 147 KB) [O]; Guest → `PermissionError` tanpa pesan →
  `{"errors":[{"type":"PermissionError"}]}` [O]. DocType tidak ada → 404 `DocType Nope not found` (Guest kena 403
  dulu). Body = `Meta.as_dict(no_nulls=True)` (KT Simple 15,7 KB): `doctype: "DocType"`, `name`, ..., `fields`,
  `permissions`, dst. Karat punya `DocMeta::to_json(no_nulls)` (M1, diuji lewat bundle `getdoctype`).

### 2.19 v2 RPC (`/api/v2/method/...`) [S, O]

`handle_rpc_call(method, doctype=None)`:

1. `doctype` ada → `module = load_doctype_module(doctype)` → `method = module.__name__ + "." + method`. DocType tidak
   ada → `frappe.throw("DocType {} not found", DoesNotExistError)` **tanpa atribut `doctype`** → 404 untuk semua user
   (tidak diubah 403) [O]. `KT Simple/get_title` → `karat_fixtures.karat_fixtures.doctype.kt_simple.kt_simple.get_title`
   → 417 `has no attribute` [O].
2. `frappe.override_whitelisted_method(method)`; Server Script `_api` (D9: tidak dieksekusi).
3. `frappe.get_attr(method)` (bukan `handler.get_attr`: **tanpa** shorthand `globals()`): app = segmen pertama;
   tidak terpasang → `frappe.throw("App x is not installed", AppNotInstalledError)`. Gagal apa pun → `frappe.throw(
   "Failed to get method {method} with {e}")` (v1: `"Failed to get method for command {cmd} with {e}"`). Pesan
   dalam (`App x is not installed`) tetap di `messages` dengan `raise_exception` dan `__frappe_exc_id`; pesan luar
   ditautkan ke error [O]. Contoh: `logout` via GET → `Failed to get method logout with App logout is not installed`
   (karena rule statis `/method/logout` hanya POST) [O].
4. `is_whitelisted(method)` (Guest: 403 `Function <strong>frappe.client.get_list</strong> is not whitelisted`),
   `is_valid_http_method(method)` (403 `Not permitted`).
5. `frappe.call(method, **form_dict)`: form_dict **tanpa** `cmd`. Hasil → `{"data": ...}`; `None` → `{}`.
6. Rute statis: `/method/ping` metode apa pun → `{"data":"pong"}` (`PATCH` pun 200, karena `frappe.ping` dipanggil
   langsung) [O]; `/method/login` metode apa pun → `{}` dan **tidak login** (pemicu login `auth.py:135` hanya
   `cmd == "login"` atau path persis `/api/method/login`) [O]; `POST /method/logout` → body sama dengan logout v1
   (`{"message":"No App","home_page":"/login","full_name":"Guest"}` + cookie hapus) [O]; `/method/upload_file` GET
   → jatuh ke `<method>` → `App upload_file is not installed` [O].

### 2.20 Discovery dan MCP [S, O]

- `/api/v2/discovery*`: `only_for(SYSTEM_USER_ROLE)`; Guest → 403 tanpa pesan [O]. Administrator → 503
  `DiscoveryCacheUnavailable` "API discovery cache is being generated. Please try again in 10 seconds." sambil
  meng-enqueue `build_cache` (job RQ, scheduler/worker oracle tidak menjamin selesai) [O]. Isinya introspeksi signature
  dan docstring Python semua fungsi whitelisted.
- `/api/v2/mcp`: System Settings `enable_mcp` (oracle 1); GET → 405 JSON-RPC `{"jsonrpc":"2.0","error":{"code":-32600,
  "message":"Only POST is supported"},"id":null}` dengan `Allow: POST` [O]. Server MCP penuh (`frappe/mcp/`).

### 2.21 Ringkasan per user [O]

| Request | Administrator | `user_limited` | `user_perm` | Guest |
| --- | --- | --- | --- | --- |
| `GET /api/resource/KT Simple` | 20 baris, tanpa ORDER BY | sama | `[seed-1]` | 403 `Insufficient Permission` (tanpa `exception`) |
| `GET /api/resource/KT Simple/kt-simple-seed-1` | data tanpa null | sama | sama | 403 doctype access + `_error_message` |
| `GET /api/resource/KT Simple/kt-simple-seed-2` | 200 | 200 | 403 `Not allowed for ...` + `exception` | 403 |
| `GET /api/resource/KT Simple/nope-x` | 404 | 404 | 404 | 403 (2.4) |
| `GET /api/resource/Nope Doc` | 404 `DocType Nope Doc not found` | 403 `DocType` | 403 | 403 |
| `GET /api/resource/Nope Doc/x` | 500 `ImportError` | 500 | 500 | 500 tanpa `exception` |
| `GET /api/resource/KT Child` | `[]` | 403 Insufficient (tanpa `parent`) | sama | 403 |
| `GET /api/resource/KT Single` | 500 `ProgrammingError` | 500 | 500 | 500 `{"exc_type":"ProgrammingError"}` (cek tabel sebelum cek permission) |
| `GET /api/v2/document/KT Simple?limit=2` | `has_next_page` true | true | false, `[seed-1]` | 403 `errors` |
| `GET /api/v2/doctype/KT Simple/count` | 27 | 27 | 1 | 403 |
| `GET /api/v2/doctype/User/meta` | 200 | 200 | 200 | 403 tanpa pesan |
| `frappe.client.get_list` | 200 | 200 | `[seed-1]` | 403 not whitelisted |
| `frappe.client.get_value` seed-2 | `{"title":"Beta"}` | sama | `{}` | 403 not whitelisted |
| `frappe.client.get_time_zone` | 200 | 200 | 200 | 200 |

## 3. Contoh request/response nyata dari oracle

Semua [O], 7 Des 2026. `sid`, CSRF, dan `__frappe_exc_id` disamarkan; `exc`/traceback dipotong (`<EXC>`).
Login: `curl -s -c JAR -b JAR -H 'Host: oracle.localhost' -H 'Content-Type: application/json' -X POST
http://127.0.0.1:8020/api/method/login -d '{"usr":"Administrator","pwd":"admin"}'`.

### 3.1 v1 list dengan parameter lengkap (Administrator)

```text
GET /api/resource/KT%20Simple?fields=["name","qty","rate"]&filters=[["name","like","kt-simple-seed-%"]]&order_by=name%20asc&limit_page_length=2
Accept: application/json

HTTP/1.1 200 OK
Content-Type: application/json
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 14:11:45 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax

{"data":[{"name":"kt-simple-seed-1","qty":1,"rate":1000.5},{"name":"kt-simple-seed-2","qty":2,"rate":2000.5}]}
```

`as_dict=0` → `{"data": [["bdplt2nsob", 3, 2.675, null], ...]}`. `debug=1` (Administrator) menambah
`"_debug_messages":"[\"SELECT `name`,`rate` FROM `tabKT Simple` WHERE `qty`>2 AND `title` LIKE '%res%' AND
(`status`='Open' OR `user`='x') ORDER BY `creation` DESC LIMIT 1\",\"Execution time: 0.250 ms\"]"`.

### 3.2 v1 list Guest (403)

```text
GET /api/resource/KT%20Simple            (tanpa cookie)

HTTP/1.1 403 FORBIDDEN
Content-Type: application/json
WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"
Set-Cookie: sid=Guest; Expires=...; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=no; Path=/; SameSite=Lax
Set-Cookie: full_name=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=Guest; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax

{"exc_type":"PermissionError","_server_messages":"[\"{\\\"message\\\":\\\"Insufficient Permission for <strong>KT Simple</strong>\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Permission Error\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<EXC_ID>\\\"}\"]"}
```

### 3.3 v1 baca dokumen

```text
GET /api/resource/KT%20Simple/kt-simple-seed-1      (Administrator, user_limited, user_perm: sama)
200 {"data":{"name":"kt-simple-seed-1","owner":"Administrator","creation":"2026-12-07 07:49:49.081963","modified":"2026-12-07 07:49:49.081963","modified_by":"Administrator","docstatus":0,"idx":0,"title":"Alpha","qty":1,"rate":1000.5,"amount":0.0,"status":"Open","doctype":"KT Simple"}}

GET /api/resource/KT%20Simple/kt-simple-seed-1?expand_links=true       (null ikut)
200 {"data":{"name":"kt-simple-seed-1",...,"status":"Open","posting_date":null,"user":null,"notes":null,"secret_note":null,"doctype":"KT Simple"}}

GET /api/resource/KT%20Simple/kt-simple-seed-2       (user_perm)
403 {"exception":"frappe.exceptions.PermissionError","exc_type":"PermissionError","exc":"<EXC>","_server_messages":"[\"{\\\"message\\\":\\\"Not allowed for KT Simple: kt-simple-seed-2\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\"}\"]","_error_message":"You need the 'read' permission on <strong>KT Simple</strong> kt-simple-seed-2 to perform this action."}

GET /api/resource/KT%20Single/KT%20Single            (Guest)
403 {"exc_type":"PermissionError","_server_messages":"[\"{\\\"message\\\":\\\"User <strong>Guest</strong> does not have access to this document: KT Single\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\"}\"]","_error_message":"No permission for KT Single"}

GET /api/resource/KT%20Single/abc                    (Administrator)
200 {"data":{"name":"KT Single","owner":"Administrator","modified":"2026-12-07 07:49:48.112839","modified_by":"Administrator","docstatus":0,"idx":"0","max_items":0,"enabled":0,"rate":0.0,"doctype":"KT Single"}}

GET /api/resource/Nope%20Doc/x                       (Administrator)
500 {"exception":"Error: No module named 'frappe.core.doctype.nope_doc'","exc_type":"ImportError","exc":"<EXC>"}

GET /api/resource/KT%20Simple/kt-simple-seed-1?run_method=x     (Guest)
404 text/html; charset=utf-8
<!doctype html>\n<html lang=en>\n<title>404 Not Found</title>\n<h1>Not Found</h1>\n<p>Method x not found</p>\n
```

### 3.4 v1 error parameter

```text
GET /api/resource/KT%20Simple?limit=-1
500 {"exception":"TypeError: Limit must be a non-negative integer","exc_type":"TypeError","exc":"<EXC>","_server_messages":"[\"{\\\"message\\\":\\\"Limit must be a non-negative integer\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<EXC_ID>\\\"}\"]"}

GET /api/resource/KT%20Simple?fields=["nope"]
417 {"exception":"frappe.exceptions.DataError: Field not permitted in query: nope","exc_type":"DataError","exc":"<EXC>","_server_messages":"[...\"Field not permitted in query: nope\"...]"}

GET /api/resource/KT%20Simple?order_by=nope%20desc
403 {"exception":"frappe.exceptions.PermissionError: You do not have permission to access field: <strong>KT Simple.nope</strong>",...,"title":"Permission Error"...}

GET /api/resource/KT%20Simple?order_by=(select%201)
417 ValidationError "Invalid field format in Order By: (select 1). Use 'field', 'link_field.field', or 'child_table.field'."

GET /api/resource/KT%20Simple?fields=["status","count(name) as n"]&group_by=status
417 ValidationError "SQL functions are not allowed as strings in SELECT: count(name) as n. Use dict syntax like {'COUNT': '*'} instead."

GET /api/resource/KT%20Simple?group_by=status&fields=["status",{"COUNT":"*","as":"n"}]
200 {"data":[{"status":"","n":1},{"status":"Closed","n":1},{"status":"Open","n":25}]}

GET /api/resource/KT%20Simple?doctype=KT%20Simple&limit=1
500 {"exception":"TypeError: get_list() got multiple values for argument 'doctype'","exc_type":"TypeError","exc":"<EXC>"}
```

### 3.5 Routing

```text
PUT /api/resource/Nope%20Doc          (Guest)
405 text/html; charset=utf-8, Allow: GET, POST, HEAD, QUERY   (urutan = set Python)

PATCH /api/resource/KT%20Simple/nope-does-not-exist     (Guest)
404 {"exc_type":"DoesNotExistError"}

POST /api/v2/doctype/Nope%20Doc/meta   → 405 Allow: GET, HEAD
POST /api/v2/doctype/Nope%20Doc/count  → 405 Allow: GET, HEAD, QUERY
POST /api/v2/document/Nope%20Doc/x     → 404 {"errors":[{"type":"DoesNotExistError"}]}
GET  /api/v2                           → 404 {"errors":[{"type":"DoesNotExistError"}]}
GET  /api/resource/KT%20Simple/?limit=1 → 301 Location: /api/resource/KT%20Simple?limit=1 (nginx)
```

### 3.6 v2 list dan dokumen

```text
GET /api/v2/document/KT%20Simple?fields=["name","title"]&filters={"name":["like","kt-simple-seed-%"]}&order_by=name%20asc&limit=2
200 {"has_next_page":true,"data":[{"name":"kt-simple-seed-1","title":"Alpha"},{"name":"kt-simple-seed-2","title":"Beta"}]}

GET /api/v2/document/KT%20Simple?limit=1&debug=1&filters={"status":"Open"}        (user_perm)
200 {"has_next_page":false,"data":[{"name":"kt-simple-seed-1"}],"debug":[{"message":"SELECT `name` FROM `tabKT Simple` WHERE `status`='Open' AND (coalesce(`name`,'')='' OR `name` IN ('kt-simple-seed-1')) LIMIT 2"},{"message":"Execution time: 0.232 ms"}]}

GET /api/v2/document/KT%20Simple?fields=["*"]&filters={"name":"kt-simple-seed-1"}&limit=1
200 {"has_next_page":false,"data":[{"name":"kt-simple-seed-1","modified":"...","title":"Alpha","status":"Open","docstatus":0,"qty":1,"posting_date":null,"owner":"Administrator","user":null,"amount":0.0,"idx":0,"rate":1000.5,"notes":null,"creation":"...","modified_by":"Administrator","secret_note":null}]}
     (urutan key = set Python)

GET /api/v2/document/KT%20Simple/kt-simple-seed-1
200 {"data":{"name":"kt-simple-seed-1",...,"status":"Open","posting_date":null,"user":null,"notes":null,"secret_note":null,"doctype":"KT Simple"}}

GET /api/v2/document/KT%20Simple/nope-x        (user_limited)
404 {"errors":[{"type":"DoesNotExistError","message":"KT Simple nope-x not found","as_table":false,"title":"Message","indicator":"red"}]}

GET /api/v2/document/KT%20Simple/kt-simple-seed-2       (user_perm)
403 {"errors":[{"type":"PermissionError","exception":"Traceback ...","message":"Not allowed for KT Simple: kt-simple-seed-2","as_table":false,"title":"Message"}]}

GET /api/v2/document/KT%20Simple?limit=1&start=-1
500 {"errors":[{"type":"TypeError","exception":"Traceback ...\nTypeError: Offset must be a non-negative integer\n","message":"Offset must be a non-negative integer","as_table":false,"title":"Message","indicator":"red"}]}

GET /api/v2/document/KT%20Single
500 {"errors":[{"type":"ProgrammingError","exception":"Traceback ..."}]}
```

### 3.7 v2 meta, count, method

```text
GET /api/v2/doctype/KT%20Simple/meta     (Administrator, potongan)
200 {"data":{"doctype":"DocType","name":"KT Simple","creation":"2026-12-07 00:00:00","modified":"2026-12-07 00:00:00","modified_by":"Administrator","owner":"Administrator","docstatus":0,"idx":0,"search_fields":"title,status","issingle":0,"is_virtual":0,...,"fields":[{"doctype":"DocField","name":"rd288apio2",...}],...}}
GET /api/v2/doctype/KT%20Simple/meta     (Guest)   403 {"errors":[{"type":"PermissionError"}]}

GET /api/v2/doctype/KT%20Simple/count?limit=5
200 Cache-Control: private,max-age=600,stale-while-revalidate=10800   {"data":5}

GET /api/v2/method/frappe.nope.x
417 {"errors":[{"type":"ValidationError","exception":"Traceback ...","message":"Failed to get method frappe.nope.x with No module named 'frappe.nope'","as_table":false,"title":"Message","indicator":"red"}]}

GET /api/v2/method/nope
417 {"errors":[{"type":"ValidationError","exception":"...","message":"Failed to get method nope with App nope is not installed","as_table":false,"title":"Message","indicator":"red"}],"messages":[{"message":"App nope is not installed","as_table":false,"title":"Message","indicator":"red","raise_exception":1,"__frappe_exc_id":"<EXC_ID>"}]}

GET /api/v2/method/frappe.client.insert        → 403 errors[...message "Not permitted"]
GET /api/v2/method/frappe.client.insert_doc    → 403 "Function <strong>frappe.client.insert_doc</strong> is not whitelisted."
PATCH /api/v2/method/ping (Guest)             → 200 {"data":"pong"}
DELETE /api/v2/method/login (Guest)           → 200 {}
GET /api/v2/method/User/get_timezones         → 200 {"data":{"timezones":["Africa/Abidjan",...]}}
GET /api/v2/method/Nope%20DT/x (user_limited) → 404 {"errors":[{"type":"DoesNotExistError","message":"DocType Nope DT not found",...}]}
```

### 3.8 `frappe.client`

```text
GET /api/method/frappe.client.get_value?doctype=KT%20Single&fieldname=["max_items","rate","enabled","company_name"]
200 {"message":{"company_name":"","enabled":0,"max_items":0,"rate":0.0}}

GET /api/method/frappe.client.get_value?doctype=KT%20Simple&fieldname=name&filters=nope&as_dict=0
200 {}

GET /api/method/frappe.client.get_single_value?doctype=KT%20Single&field=start_date
200 {"message":"0001-01-01"}

GET /api/method/frappe.client.get_count?doctype=KT%20Simple&cache=1
500 {"exception":"TypeError: DatabaseQuery.execute() got an unexpected keyword argument 'cache'","exc_type":"TypeError","exc":"<EXC>"}

GET /api/method/frappe.client.get_doc_permissions?doctype=KT%20Simple&docname=kt-simple-seed-1   (user_perm)
200 {"message":{"permissions":{"if_owner":{},"has_if_owner_enabled":false,"select":0,"read":1,"write":1,"create":1,"delete":1,"submit":0,"cancel":0,"amend":0,"print":1,"email":1,"report":1,"import":0,"export":1,"share":1}}}

GET /api/method/frappe.client.is_document_amended?doctype=KT%20Submittable&docname=x
200 Cache-Control: private,max-age=600   {}

QUERY /api/method/frappe.client.get_list  {"doctype":"KT Simple","limit_page_length":1.5}
417 {"exception":"frappe.exceptions.FrappeTypeError: Argument 'limit_page_length' in 'frappe.client.get_list' should be of type 'int | str' but got 'float' instead.","exc_type":"FrappeTypeError","exc":"<EXC>"}

POST /api/method/frappe.client.get_list (cookie, CSRF salah) → 400 CSRFTokenError "Invalid Request"
```

## 4. Query SQL yang dihasilkan upstream

Ditangkap dengan membungkus `frappe.db.sql` di `bench console` (proses console sendiri, `rollback` di akhir, tanpa
mengubah konfigurasi) [O-c], ditambah `debug=1` lewat HTTP [O]. Teks di bawah adalah hasil `mogrify`; query cache meta
(`tabDocType module`, `tabPermission Type`) muncul hanya saat cache dingin.

| Request | SQL |
| --- | --- |
| v1 list default, Administrator | ``SELECT `name` FROM `tabKT Simple` LIMIT 20`` (tanpa ORDER BY) |
| v1 list, `user_perm` | ``SELECT `share_name` FROM `tabDocShare` WHERE `read`=1 AND `share_doctype`='KT Simple' AND (`user`='user_perm@example.com' OR `everyone`=1)`` lalu ``SELECT `name` FROM `tabKT Simple` WHERE IFNULL(`name`,'')='' OR `name` IN ('kt-simple-seed-1') LIMIT 20`` (teks `debug` HTTP: `coalesce(...)`) |
| v1 list `fields=["*"]`, `user_limited` | ``SELECT `name`,`owner`,`creation`,`modified`,`modified_by`,`docstatus`,`idx`,`title`,`qty`,`rate`,`amount`,`status`,`posting_date`,`user`,`notes`,`secret_note` FROM `tabKT Simple` LIMIT 1`` (urutan meta, lewat `update_wildcard_field_param`) |
| v1 list compat, `order_by=qty`, filter `!=` | ``SELECT `name`,`qty` FROM `tabKT Simple` WHERE `qty`>2 AND IFNULL(`status`,'')<>'Closed' ORDER BY `qty` ASC LIMIT 2 OFFSET 1`` |
| v2 list qb, sama | ``SELECT `name`,`qty` FROM `tabKT Simple` WHERE `qty`>2 AND `status`<>'Closed' ORDER BY `qty` DESC LIMIT 3 OFFSET 1`` |
| v2 list `user_perm` | ``SELECT `name` FROM `tabKT Simple` WHERE `status`='Open' AND (IFNULL(`name`,'')='' OR `name` IN ('kt-simple-seed-1')) LIMIT 3`` |
| v1 list child field | ``SELECT `tabKT Parent`.`name`,`tabKT Child`.`item` FROM `tabKT Parent` LEFT JOIN `tabKT Child` ON `tabKT Child`.`parent`=`tabKT Parent`.`name` AND `tabKT Child`.`parenttype`='KT Parent' AND `tabKT Child`.`parentfield`='items' WHERE `tabKT Child`.`item`='x' LIMIT 20`` |
| `expand=["user"]` | list biasa, lalu ``SELECT `last_name`,`creation`,`code_editor_type`,... FROM `tabUser` WHERE `name` IN ('Administrator') ...`` (kolom urutan `set`) |
| `get_count` / v2 `count` | ``SELECT COUNT(*) FROM (SELECT `name` FROM `tabKT Simple`) `sq0``; dengan `limit` dan filter: ``SET STATEMENT max_statement_time=1 FOR SELECT COUNT(*) FROM (SELECT ... LIMIT 5) `sq0`` (reportview.md §4) |
| `get_count` `user_perm` + filter | ``SELECT COUNT(*) FROM (SELECT `name` FROM `tabKT Simple` WHERE `status`='Open' AND (IFNULL(`name`,'')='' OR `name` IN ('kt-simple-seed-1'))) `sq0`` |
| read_doc v1/v2, `frappe.client.get` nama | ``SELECT * FROM `tabKT Simple` WHERE `name` = %s`` (param, tanpa FOR UPDATE) |
| `frappe.client.get` filters | ``SELECT * FROM `tabKT Simple` WHERE `title`='Alpha' ORDER BY `creation` DESC LIMIT 1`` |
| read Single | ``SELECT `field`,`value` FROM `tabSingles` WHERE `doctype`='KT Single'`` |
| `get_value` `user_perm` | ``SELECT `title` FROM `tabKT Simple` WHERE `name`='kt-simple-seed-1' AND (IFNULL(`name`,'')='' OR `name` IN ('kt-simple-seed-1')) LIMIT 1`` |
| `get_value` filter dict, `as_dict=0` | ``SELECT `title`,`qty` FROM `tabKT Simple` WHERE `title`='Beta' LIMIT 1`` |
| `get_value` Single | ``SELECT `field`,`value` FROM `tabSingles` WHERE `field` IN ('max_items','rate') AND `doctype`='KT Single'`` |
| `get_single_value` | ``SELECT `value` FROM `tabSingles` WHERE `doctype`='KT Single' AND `field`='rate'`` |
| `has_permission` doc (`user_perm`) | ``SELECT * FROM `tabKT Simple` WHERE `name` = %s`` lalu ``SELECT `share_name` FROM `tabDocShare` WHERE `read`=1 AND `share_doctype`='KT Simple' AND `share_name`='kt-simple-seed-2' AND (`user`='user_perm@example.com' OR `everyone`=1) LIMIT 1`` |
| `is_document_amended` | ``SELECT `name` FROM `tabKT Submittable` WHERE `amended_from`='x' LIMIT 1`` (juga untuk KT Simple tanpa kolom; hasil `None`) |

Catatan: tanpa `ORDER BY`, urutan baris adalah pilihan index MariaDB. `SELECT name ... LIMIT 20` memakai index
`creation` (covering) → urutan creation ASC; begitu ada kolom lain (`qty`, `title`) → scan PK → urutan `name` [O].
Karat memakai server MariaDB yang sama (127.0.0.1:3320) dengan DB hasil restore snapshot yang sama, jadi rencana
seharusnya sama selama SQL-nya berbentuk sama (lihat risiko 6.1).

## 5. Kebutuhan M2

### 5.1 Daftar endpoint baca dan prioritas

P0 = wajib M2 dan dipakai Desk atau acceptance; P1 = wajib M2 (FR-API-1/2 baca); P2 = boleh ditunda dengan stub.

| Endpoint | Prio | Status M2 | Catatan |
| --- | --- | --- | --- |
| Routing werkzeug v1/v2 (404/405/HEAD, `cmd` override) | P0 | Nyata | Prasyarat semua rute |
| `GET/QUERY/HEAD /api/resource/<dt>` | P0 | Nyata | Transport utama property test |
| `GET/HEAD /api/resource/<dt>/<name>` (+`expand_links`) | P0 | Nyata | |
| `frappe.client.get_list` | P0 | Nyata | Dipakai Desk (bulk ops, multi select) |
| `frappe.client.get_count` | P0 | Nyata | |
| `frappe.client.get` | P0 | Nyata | `frappe.db.get_doc` Desk |
| `frappe.client.get_value` | P0 | Nyata | `frappe.db.get_value` Desk (GET) |
| `frappe.client.get_single_value` | P0 | Nyata | `frappe.db.get_single_value` Desk |
| `GET/QUERY /api/v2/document/<dt>` | P0 | Nyata | |
| `GET /api/v2/document/<dt>/<name>` | P0 | Nyata | |
| `GET/QUERY /api/v2/doctype/<dt>/count` | P0 | Nyata | |
| `/api/v2/method/<m>` | P0 | Nyata | Dispatch v2 di registry yang sama |
| `/api/v2/method/{ping,login}`, `POST /api/v2/method/logout` | P1 | Nyata | Logout memakai `LoginManager` M1 |
| `GET /api/v2/doctype/<dt>/meta` | P1 | Nyata | `DocMeta::to_json(true)` |
| `GET /api/v2/document/<dt>/<name>/copy` | P1 | Nyata | Butuh `copy_doc` |
| `/api/v2/method/<doctype>/<m>` | P1 | Nyata untuk resolusi path dan error; method controller Python tetap S-HTTP-02 | `User/get_timezones` dst. D-4 |
| `frappe.client.has_permission`, `get_doc_permissions` | P1 | Nyata | Dari `karat-perm` |
| `frappe.client.get_time_zone`, `is_document_amended` | P1 | Nyata | Kecil |
| `expand` di list v1/`get_list` | P1 | Nyata | Urutan key DEV-14 |
| `debug` | P1 | Ada keputusan (6.6) | |
| v1 `run_method` (GET/QUERY), v2 `/document/<dt>/<n>/method/<m>/` | P2 | Stub (usulan S-HTTP-17): atribut tidak ada → 404 HTML nyata, method `Document` tak ter-whitelist → 403 nyata, sisanya D-4 | M3 (whitelisted `Document`), M6 (controller) |
| v1 POST/PUT/DELETE resource, v2 POST/PATCH/PUT/DELETE document, `run_doc_method` (v1 handler, v2 rute) | P2 | Stub (usulan S-HTTP-16), routing nyata | M3 |
| `POST /api/v2/method/upload_file` | P2 | Stub | M4 (FR-API-7) |
| `/api/v2/discovery*` | P2 | Stub (usulan S-HTTP-18); cek `only_for` nyata | M6 (introspeksi registry Rust) |
| `/api/v2/mcp` | P2 | Stub (usulan S-HTTP-19) | Perlu keputusan scope (non-goal?) |
| `frappe.client.validate_link_and_fetch` | P2 | Tetap S-HTTP-02 | M4 (FR-DESK-5, `search_widget`) |
| `frappe.client.get_password` | P2 | Tetap S-HTTP-02 | M5 (FR-AUTH-6) |
| `frappe.client.get_js` | P2 | Tetap S-HTTP-02 | M7 (deprecated) |
| Method tulis `frappe.client.*` | - | Tetap S-HTTP-02 | M3 |

### 5.2 Wajib nyata

1. **Router** (2.2) dengan semantik werkzeug persis: statis dulu, `<path>` final, 404 untuk metode salah pada rule
   ber-slash, 405 HTML + `Allow` untuk rule tanpa slash, HEAD otomatis untuk rule GET, `DoesNotExistError` tanpa pesan.
2. **Amplop** v1/v2 (2.3): `data`, `has_next_page` sebelum `data`, `docs` v2, v2 `messages` mentah, `debug` v2.
3. **Error** (2.4): v2 `_link_error_with_message_log` dengan `None == None`; `handle_does_not_exist_error` umum di
   `handle_exception` (S-MISC-03 bagian `karat-http`, bersama perm.md 7.1 `PermBridge`); `ExcType` baru:
   `ImportError` (`builtins`), `ProgrammingError` (`MySQLdb`, qualified `MySQLdb.ProgrammingError`, pesan
   `('DocType', 'KT Single')`), `DiscoveryCacheUnavailable` (`frappe.api.discovery`, 503) bila discovery di-port;
   `werkzeug.NotFound` dari dalam endpoint (halaman HTML 404 dengan deskripsi).
4. **Binding** (2.5): argumen posisional + kwargs dengan `got multiple values`, union pydantic baru (tabel 2.5),
   nama tipe `frappe.types.frappedict._dict` untuk hasil `parse_json`, validasi juga untuk panggilan internal
   (`get_value` → `get_list`, v1 list → `get_list`).
5. **Endpoint P0/P1** (5.1), termasuk kuirk parameter 2.6, 2.10, 2.11, 2.13, 2.15, 2.16.
6. **Mesin query** (dependensi, catatan DB): `as_list`, `pluck` tidak perlu, tabel tidak ada → `ProgrammingError`,
   mode Qb dengan permission (`Access::Perm`), `*` di Engine (urutan set, DEV-14), `exists` untuk
   `is_document_amended`, `get_doc` dengan filter dict (`karat-doc`).
7. **Permission** (dependensi, perm.md): `check_select_permission`, `check_permission(read)`,
   `apply_fieldlevel_read_permissions`, `has_permission(doctype)`, `get_doc_permissions`, `only_for`.

### 5.3 Boleh ditunda (milestone dan alasan)

| Item | Milestone | Alasan |
| --- | --- | --- |
| Endpoint tulis v1/v2, `run_doc_method`, `execute_doc_method` POST | M3 | FR-API jalur tulis, lifecycle dokumen |
| `run_method`/`execute_doc_method` GET untuk method whitelisted | M3/M6 | Menjalankan `submit`/controller Python (S-DOC-01) |
| `upload_file` v2 | M4 | FR-API-7 |
| `validate_link_and_fetch` | M4 | FR-DESK-5, `search_widget` |
| `get_password` | M5 | FR-AUTH-6 Fernet |
| Discovery | M6 | Butuh introspeksi signature/docstring; di Karat sumbernya registry Rust (FR-SDK-3) |
| MCP | M7 atau non-goal | Server MCP penuh, setara Flow/AI; usul ditanyakan |
| `get_js` | M7 | Deprecated |
| `log_api_requests` (S-HTTP-08) | M5 | Butuh `deferred_insert` ke DB (job) |
| CORS `allow_cors` (S-HTTP-13) | M5 | Key tidak ada di config oracle, tidak bisa di-difftest tanpa mengubah oracle |
| Controller `get_list` statis (v2 list) dan DocType virtual | M7 | Virtual DocType ditunda SPEC; tidak ada di fixture |

### 5.4 Stub M1 yang terhapus atau menyempit

| Stub | Nasib di M2 |
| --- | --- |
| S-HTTP-09 (`/api/v2/*` D-4) | **Dihapus.** Diganti routing nyata; sisa yang belum di-port memakai stub baru sempit S-HTTP-16..19 (usulan, nomor final mengikuti D-5) |
| S-HTTP-10 (`/api/resource/*` D-4) | **Dihapus** untuk baca. Tulis pindah ke S-HTTP-16 (M3) |
| S-HTTP-02 | **Menyempit**: `frappe.client.get_list/get_count/get/get_value/get_single_value/has_permission/get_doc_permissions/get_time_zone/is_document_amended` keluar dari jalur stub. Jalur yang sama dipakai v2 (`handle_rpc_call`) dengan teks `Failed to get method X with Y` |
| S-MISC-03 | Bagian `handle_does_not_exist_error` di `karat-http` **dihapus** (berlaku untuk semua endpoint API). Cabang Jinja/page tetap M4 |
| S-QUERY-01/02 | Terhapus oleh pekerjaan perm/DB; API hanya pemakai (as_list, TableMissing, `*`) |
| S-HTTP-13 | Tidak berubah di M2 (lihat 5.3) |
| S-HTTP-08 | Tidak berubah (M5) |

## 6. Jebakan dan kasus tepi

### 6.1 Urutan dan determinisme

1. **Tanpa `ORDER BY` di default v1 dan `frappe.client.get_list`**, juga `get_value` tanpa filter. Urutan baris =
   rencana MariaDB (index `creation` untuk `SELECT name`, PK untuk kolom lain). Karat harus menghasilkan SQL yang
   setara (tanpa ORDER BY tambahan, tanpa prefix tabel yang mengubah rencana). Risiko: statistik InnoDB dua DB hasil
   restore berbeda → rencana berbeda. Skenario yang menguji "tanpa order" memakai himpunan baris kecil dan
   membandingkan urutan; bila flaky, catat sebagai deviasi, jangan longgarkan diam-diam.
2. `Allow` di 405 dan ekspansi `*` di Engine (v2 list `fields=["*"]`, `expand`) memakai urutan `set` Python →
   berubah setiap oracle restart. Karat memakai urutan tetap; difftest membandingkan `headers.allow` sebagai himpunan
   dan key objek tanpa urutan (fitur baru, 7.4). Usul perluasan DEV-14 dan DEV baru untuk `Allow`.
3. `get_values_from_single` mengembalikan key alfabetis (urutan index `tabSingles`), bukan urutan `fieldname`.
4. Data oracle hidup berubah (agen lain menambah KT Simple): `has_next_page`, hitungan, dan list tanpa filter berbeda
   antara self-check (oracle hidup) dan run gerbang (snapshot). Skenario memfilter `name like kt-simple-seed-%` atau
   memakai dokumen yang dibuat skenario sendiri.

### 6.2 Parameter

5. `limit` vs `limit_page_length` (2.6 langkah 3): string `"0"` truthy (tanpa limit), JSON `0` falsy (20).
6. `as_dict` v1 di-`sbool`, v2 tidak (`"0"` tetap dict); `debug` v2 string apa pun yang tidak kosong aktif.
7. `fields` v1 di-`parse_json` dua kali (orjson di `document_list`, `json.loads` di `reportview.parse_json`) → dua
   kelas error berbeda (`orjson.JSONDecodeError` vs `json.decoder.JSONDecodeError`, DEV-11/16).
8. `filters` string: v1 `""` → `name=''`; v1 `"\"x\""` → iterasi karakter → `DataError ... k`; v2 `"\"x\""` → filter
   nama; v2 `""` → 500 orjson. `frappe.client.get_count` memakai `get_safe_filters` (angka tetap string).
9. `expand` lewat `/api/method` berupa string → tidak pernah expand (iterasi karakter).
10. `doctype` di query string `/api/resource/<dt>` → `got multiple values` 500.
11. `cache` di `frappe.client.get_count` → 500 `TypeError` (bug upstream).
12. v2 `limit=-1` → semua baris minus satu, `has_next_page` true; `limit=0` → `[]` + true.
13. `copy_doc` `ignore_no_copy` tidak bisa diatur; `copy_doc` membuang `docstatus`.

### 6.3 Error

14. `ImportError` untuk DocType tak dikenal pada jalur `get_doc` (v1/v2 read, `frappe.client.get`), tetapi 404 `DocType
    X not found` pada jalur meta/list; Guest tetap 500 (tidak dikonversi karena bukan `DoesNotExistError`).
15. `ProgrammingError ('DocType', 'KT Single')` untuk list/count Single; v1 `exception` `MySQLdb.ProgrammingError:
    ('DocType', 'KT Single')`. Di jalur v1/`frappe.client` cek tabel (`get_table_columns` di `execute`) terjadi
    **sebelum** cek permission, jadi Guest pun mendapat 500 [O]; di v2 list `check_select_permission` lebih dulu (Guest
    403 `Insufficient Permission for <strong>KT Single</strong>`) [O].
16. `werkzeug.NotFound` di `Document.is_whitelisted` → HTML walau `Accept: application/json`.
17. v2 `messages` berisi `raise_exception` dan `__frappe_exc_id` mentah (difftest sudah menyamarkan exc id).
18. v2 `exception` = traceback penuh (bukan baris terakhir seperti v1) → difftest harus menyamarkannya (DEV-1).
19. `_error_message` hanya di v1.
20. `get_password` non-SM: 403 tanpa pesan apa pun (bare `PermissionError`), juga v2 meta/discovery untuk Guest.

### 6.4 Bentuk data

21. v1 `read_doc` tanpa null; `expand_links` mengembalikan `as_dict()` dengan null; dokumen tertaut di dalamnya tanpa
    null (`__json__`).
22. Single: `idx` string `"0"` (dari `tabSingles` teks; `_fix_numeric_types` tidak menyentuh `idx`), `creation` NULL.
23. `get_single_value` Date NULL → `"0001-01-01"` (`frappe.utils.cast`, bukan `cast_fieldtype` yang memberi hari ini).
24. v2 `read_doc` mengubah Link bernilai int menjadi string; v1 tidak.
25. `get_value` dict → nama tipe `frappe.types.frappedict._dict` di pesan pydantic.

### 6.5 Routing dan metode

26. HEAD pada rule GET → 200 tanpa body; HEAD `/api/method/*` → 403 (rule `<path:method>` tanpa batas metode, lalu
    `is_valid_http_method` menolak HEAD) [O, lifecycle §3.15].
27. `/api/v2/method/ping` dan `/method/login` menerima metode apa pun tanpa cek; `DELETE /api/v2/method/login` 200
    (Guest, method tak-aman tanpa CSRF karena Guest).
28. `/api/v2/method/login` tidak login (path bukan `/api/method/login`).
29. `cmd` di form_dict menang atas semua rute `/api`, termasuk v2 (amplop v1 `message`).
30. Rute `/api/v2/method/<doctype>/<m>` membedakan berdasarkan jumlah segmen; nama method bertitik satu segmen.

### 6.6 Debug

31. Teks SQL di `_debug_messages`/`debug` adalah keluaran pypika + mogrify mysqlclient (`` `qty`>2 ``, `,` tanpa
    spasi, `coalesce(` huruf kecil, nilai inline) dan berbeda dari SQL yang sebenarnya dieksekusi
    (`IFNULL` di jalur sama [O-c]). sea-query menulis `` `qty` > 2 `` dan `, `. Opsi: (a) printer SQL gaya pypika
    khusus debug (besar, rapuh); (b) DEV baru: Karat mengisi `_debug_messages`/`debug` dengan SQL Karat sendiri dan
    `Execution time`, difftest hanya membandingkan keberadaan dan jumlah entri; (c) D-4 bila `debug` truthy. Usul
    (b): data identik, hanya teks diagnostik yang berbeda, dan klien tidak bergantung padanya.

## 7. Usulan desain Rust

### 7.1 Pembagian crate

`karat-http` tidak boleh bergantung pada `karat-meta`/`karat-doc`/`karat-perm` (siklus; graf di perm.md 7.1). Jadi:

| Crate | Isi baru |
| --- | --- |
| `karat-http` | `api/route.rs` (port matcher werkzeug + tabel rule v1/v2 sebagai data), `api/mod.rs` (`api_handle` baru: match → endpoint → amplop), `api/v2_rpc.rs` (`handle_rpc_call` v2 di atas registry yang sama dengan v1), registri endpoint REST (`Registry::api_endpoint`), `werkzeug.rs` (405 dengan `Allow`, 404 dengan deskripsi), `response.rs` (perbaikan link `None == None`), `registry.rs` (`ParamType` union baru, `MethodSpec::call` dengan argumen posisional), hook `handle_does_not_exist_error` lewat `PermBridge` (perm.md 7.1) |
| `karat-core` | `ExcType::{ImportError, ProgrammingError, DiscoveryCacheUnavailable}`, `FrappeError.doctype: Option<String>` (perm.md), varian error "HTTP exception" untuk `werkzeug.NotFound` dari endpoint |
| `karat-desk` | `client.rs` (method baca `frappe.client.*`), `rest/v1.rs` (`document_list`, `read_doc`, `expand_links`), `rest/v2.rs` (`document_list`, `read_doc`, `copy_doc`, `get_meta`, `count`, `/method/<doctype>/<m>` resolver), `rest/expand.rs` (`attach_expanded_links`); refactor `reportview.rs` menjadi `clean_params` + `validate_args(ctx, data)` + `get_count_from_form(ctx)` publik |
| `karat-doc` | `get_doc_by_filters` (`SELECT * ... ORDER BY <sort> LIMIT 1`), `copy_doc`, `as_dict` sudah ada |
| `karat-db` | `as_list`, `ProgrammingError` untuk tabel hilang, `exists` (bersama agen DB) |
| `karat-difftest` | normalisasi baru (7.4) |

### 7.2 Router (`karat-http/src/api/route.rs`)

```rust
pub enum Seg { Static(&'static str), Any(&'static str) /* [^/]+ */, Path(&'static str) /* final */ }
pub struct Rule {
    pub segs: &'static [Seg],
    pub trailing_slash: bool,           // rule ditulis dengan "/" akhir (strict_slashes=False)
    pub methods: Option<MethodSet>,     // None = semua; GET menambah HEAD
    pub endpoint: Endpoint,
}
pub enum Endpoint {
    V1Rpc, V1List, V1Create, V1Read, V1Update, V1Delete, V1DocMethod,
    V2Mcp, V2Discovery(DiscoveryKind), V2Login, V2Logout, V2Ping, V2UploadFile, V2Rpc, V2RunDocMethod,
    V2DoctypeRpc, V2List, V2Create, V2Read, V2Copy, V2Update, V2Delete, V2DocMethod, V2Meta, V2Count,
}
pub enum Matched {
    Hit { endpoint: Endpoint, args: IndexMap<&'static str, String> },
    MethodNotAllowed(Vec<&'static str>),   // urutan tetap (DEV usulan), mis. urutan rule
    NotFound,
}
pub fn match_api(path: &str, method: &str) -> Matched;   // path sudah terdekode, prefix /api, /api/v1, /api/v2
```

Algoritma mengikuti `StateMachineMatcher.match` langkah demi langkah (statis dulu, dinamis berikutnya, `Path` menelan
sisa, cabang `parts == []` mencatat `have_match_for`, cabang slash akhir **tidak** mencatat). Pohon dibangun sekali
dari tabel (`LazyLock`, tanpa `unwrap` di luar test: konstruksi infallible). Tidak perlu regex.

`api_handle` baru:

1. `match_api`. `NotFound` → `FrappeError::new(DoesNotExistError, "")` (v1/v2 sesuai path). `MethodNotAllowed` →
   `Failure::Http(werkzeug::method_not_allowed(&allow))`.
2. `V1Rpc` → jalur M1 yang ada. `V2Rpc`/`V2DoctypeRpc` → `v2_rpc::handle(state, ctx, method, doctype)`.
3. Endpoint REST → `state.registry.api_endpoint(endpoint)` → handler dari `karat-desk`; tidak terdaftar → D-4 (stub
   sempit).
4. Hasil `Ok(Some(json))` → `ctx.response.insert("data", json)`; `Ok(None)` → tanpa `data`.

```rust
pub type ApiHandler = for<'a> fn(&'a mut Ctx, ApiArgs) -> BoxFuture<'a, MethodResult>;
impl Registry { pub fn api_endpoint(&mut self, ep: Endpoint, h: ApiHandler) -> &mut Self; }
```

Handler REST butuh registry untuk memanggil `frappe.client.get_list` dengan validasi pydantic: pipeline menaruh
`Arc<Registry>` (atau `MethodCaller`) di `ctx.ext` seperti `ServerPaths`, lalu
`karat_http::call_method(ctx, "frappe.client.get_list", &[("doctype", json!(dt))], kwargs)` =
`frappe.call(fn, *args, **kwargs)`: `get_newargs`, validasi tipe, `got multiple values`, argumen wajib, tanpa cek
whitelist dan metode HTTP.

### 7.3 `frappe.client` dan REST di `karat-desk`

| Fungsi Rust | Upstream | Bergantung pada |
| --- | --- | --- |
| `client::get_list(ctx, args)` | `client.py:get_list` | `reportview::validate_args` (dipublikkan), `karat_db::query::DatabaseQuery` (`order_by` default `None`, `as_list`), `rest::expand` |
| `client::get_count` | `client.py:get_count` | `get_safe_filters` (port `utils/__init__.py:981`), `reportview::get_count_from_form` (membaca `ctx.form_dict` yang sudah dimodifikasi) |
| `client::get` | `client.py:get` | `karat_doc::get_doc`/`get_doc_by_filters`, `karat_perm::check_permission`, `apply_fieldlevel_read_permissions`, `as_dict(no_nulls=false)` |
| `client::get_value` | `client.py:get_value` | `karat_perm::has_permission_or_throw`, `call_method("frappe.client.get_list", ...)`, `singles::get_values_from_single` (baru, urutan baris DB) |
| `client::get_single_value` | `client.py:get_single_value` | `singles::get_single_value` + `karat_meta::cast` + `get_default_df` |
| `client::{has_permission, get_doc_permissions, get_time_zone, is_document_amended}` | `client.py` | `karat-perm`, `boot::defaults`, `karat_db::exists` |
| `rest::v1::document_list` | `v1.py:document_list` | `parse_json` orjson, `setdefault` limit, `sbool`, `call_method` |
| `rest::v1::read_doc` | `v1.py:read_doc` | `run_method` → stub sempit; `as_dict(no_nulls=true)` atau `expand_links` |
| `rest::v2::document_list` | `v2.py:document_list` | `karat_db::query::get_query` mode `Qb` + `Access::Perm`, `limit + 1`, `has_next_page` via `ctx.set_response` sebelum `data` |
| `rest::v2::{read_doc, copy_doc, get_meta, count}` | `v2.py` | `karat_doc::copy_doc`, `karat_perm::only_for`, `DocMeta::to_json(true)`, `reportview::get_count_from_form` |
| `rest::v2::doctype_method_path` | `modules/utils.py:load_doctype_module` | `karat_meta::modules::{scrub, module_app}` (sudah ada) |

`MethodSpec` untuk `frappe.client.*` memakai `py_module("frappe.client")` dan `ParamType` union baru. Usul enum
generik daripada satu varian per union:

```rust
pub enum ParamType { ..., Union(&'static [Atom]) }   // Atom: Str, Int, Bool, Float, List, ListOf(&Atom), Dict, DictStrAny, None
// type_display(Union) menghasilkan teks persis "str | list[str | dict[str, typing.Any]] | None"
```

Coercion mengikuti pydantic smart union lax (urutan anggota; `int | str` menerima `true` sebagai 1, menolak float
dan `None`). Uji per union terhadap tabel [O] di 2.5.

### 7.4 Harness difftest

1. Masker `errors[*].exception` → `<EXC>` (v2, DEV-1), seperti `exc` v1.
2. Normalisasi `Execution time: <angka> ms` → `Execution time: <MS>` di `_debug_messages` dan `debug[*].message`; bila
   keputusan 6.6 (b), skenario memakai `deviation:` untuk teks SQL.
3. `headers.allow` dibandingkan sebagai himpunan (`, ` split), seperti `set-cookie`.
4. Opsi skenario `unordered_keys: [body.data[*]]` untuk objek yang key-nya berasal dari `set` (v2 `*`, `expand`).
   Tanpa ini, skenario terpaksa menghindari `*`.
5. Langkah HEAD: body kosong di kedua sisi, bandingkan status dan header.

### 7.5 Skenario difftest yang diusulkan

Semua `milestone: M2`, direktori `scenarios/read/api/`. Skenario permission per user ada di perm.md 7.8
(`read/perm/up_resource_v1`, `up_resource_v2`, `up_client`, `guest_rest`, `limited_v2`, ...); di sini fokus transport,
parameter, amplop, dan routing. Filter seed `kt-simple-seed-%` atau `order_by` eksplisit kecuali skenario yang memang
menguji urutan default.

| File | Isi singkat | Langkah |
| --- | --- | --- |
| `read/api/v1_list_default` | Tanpa parameter (20 baris, tanpa ORDER BY), `fields=["name"]` seed, HEAD | 4 |
| `read/api/v1_list_limits` | `limit`, `limit_page_length`, keduanya, `limit=0`, `limit=abc`, JSON `limit:0`, JSON `limit_page_length:0`, `limit_start`, negatif (500) | 10 |
| `read/api/v1_list_fields` | list, `["*"]` (urutan meta), `null`, `[]`, `*` mentah (500 orjson), `name,title` (500), `"title"` (500 json), field tak dikenal (417), string fungsi (417), dict agregat + `group_by` | 10 |
| `read/api/v1_list_filters` | dict, list 3/4 elemen, `or_filters` list/dict, `filters=` kosong (`[]`), string JSON (DataError `k`), JSON rusak (500), operator tak dikenal (500), filter child (KT Parent) | 10 |
| `read/api/v1_list_order` | `asc`, `desc`, tanpa arah (ASC), field tak diizinkan (403), format salah (417), `order_by` list via JSON (500) | 6 |
| `read/api/v1_list_as_dict` | `as_dict=0/false/1/abc`, JSON `false`, `debug=1` (DEV atau teks) untuk Administrator dan `user_limited`, `distinct` diabaikan | 7 |
| `read/api/v1_list_expand` | `expand` + fields JSON, tanpa fields, `fields=["*"]`, non-JSON (500), link null | 5 |
| `read/api/v1_list_special` | KT Child tanpa/dengan `parent` (Administrator), KT Single (500 ProgrammingError), DocType tak dikenal (404) | 4 |
| `read/api/v1_list_transport` | QUERY form body, QUERY JSON body, `doctype` di query (500), `cmd` override, `/api/v1/resource` | 5 |
| `read/api/v1_read` | seed (tanpa null), `expand_links` (null ikut, link User ter-expand, null link), Single nama apa pun, nama dengan `/` (404), tidak ada (404), DocType tak dikenal (500 ImportError) | 7 |
| `read/api/v1_read_users` | `user_limited` dan `user_perm` baca seed-1, Guest 403, `user_limited` `expand_links` ke User (403) | 4 (sebagian tumpang tindih perm.md; ambil yang tidak ada di sana) |
| `read/api/v1_routing` | PUT/PATCH/DELETE list (405, `Allow` himpunan), PATCH dokumen (404 bare), POST/QUERY dokumen tanpa `run_method` (500 KeyError), `run_method` tidak ada (404 HTML), `run_method=as_dict` (403 not whitelisted), `/api/resource` (404), slash akhir (301) | 8 |
| `read/api/v2_list` | default (`has_next_page` sebelum `data`), fields/filters/order/start/limit, order tanpa arah (DESC), `IFNULL` tidak ada (filter `!=` pada kolom null), `limit=0`, `limit=-1`, `limit=-2` (500), `start=-1` (500), `start=abc` | 10 |
| `read/api/v2_list_params` | `as_dict=0` (tetap dict), JSON `as_dict:false`, `debug=1`, `group_by` + agregat, `fields=["*"]` (`unordered_keys`), `fields=*` (500), `filters=` (500), `filters="seed-2"` | 8 |
| `read/api/v2_list_special` | KT Child tanpa parent (Administrator `[]`), Single (500), DocType tak dikenal (404), QUERY JSON body | 4 |
| `read/api/v2_read` | seed (null ikut), Single (`creation` null, `idx` "0"), tidak ada (404), nama dengan `/`, DocType tak dikenal (500) | 5 |
| `read/api/v2_copy` | copy seed-1, copy tidak ada (404), `/copy` bersarang, POST copy (405) | 4 |
| `read/api/v2_meta` | KT Simple (body penuh), KT Parent (child), Single, tidak ada (404), Guest (403 bare), POST (405) | 6 |
| `read/api/v2_count` | tanpa filter, filter dict/list, `limit` (Cache-Control), QUERY JSON, Single (500), Guest (403), POST (405) | 8 |
| `read/api/v2_method` | `frappe.client.get_list` (data), `ping` dengan PATCH, `frappe.ping`, `login` GET/DELETE, `logout` GET (App not installed + `messages`), atribut tidak ada, modul tidak ada, tanpa titik, app tidak terpasang, tidak di-whitelist, metode HTTP salah, Guest not whitelisted, `get_time_zone` Guest, `cmd` override | 15 |
| `read/api/v2_doctype_method` | `KT Simple/get_title` (417 path modul), `Nope DT/x` (404 untuk Administrator dan user), `run_doc_method` tanpa argumen (500 TypeError atau stub; lihat 5.3) | 3 |
| `read/api/v2_routing` | `/api/v2`, `/api/v2/nope`, `/api/v2/document` (404), POST/QUERY dokumen (404 bare), PUT/DELETE `.../copy` (cocok update/delete; tandai M3), `/api/v2/` (301) | 6 |
| `read/api/v2_errors_link` | `user_limited` DocType tak dikenal (link `None == None`, tanpa `messages`), Administrator `nope` (dua pesan), Guest list (link exc id) | 3 |
| `read/api/client_get_list` | parameter dasar, `parent`, `limit_start=abc`, `limit_page_length` true/null/float, `fields` dict, `filters` int, `or_filters` list str, `doctype` int, `as_dict` JSON false/'x', tanpa doctype (500), `expand` string (tidak expand) dan JSON list | 14 |
| `read/api/client_get_count` | dasar, filter string/dict, bukan JSON (500), `cache=1` (500), `limit` (Cache-Control), `debug` (tanpa debug), Single (500) | 8 |
| `read/api/client_get` | nama, filter, `filters={}` (terbaru), Single tanpa nama, non-Single tanpa nama (404 None), tidak ada (nama dan filter repr), nama int JSON | 8 |
| `read/api/client_get_value` | str/list/JSON string fieldname, `as_dict=0` satu/banyak, filter dict/nama/tanpa filter, tidak ada (`{}` dan tanpa message), Single (urutan alfabetis, `""`), Single `as_dict=0`, filter angka, fieldname dict (417 `_dict`), field tak dikenal (417), child tanpa/dengan parent (`user_limited`) | 15 |
| `read/api/client_get_single_value` | Data null `""`, Date null `0001-01-01`, `modified`, Int, Currency, field tak ada (417), DocType non-Single (`""`), `user_limited` System Settings (403) | 8 |
| `read/api/client_small` | `has_permission` (perm_type huruf besar), `get_doc_permissions` Administrator, `get_time_zone` Guest, `is_document_amended` (Cache-Control) KT Submittable dan KT Simple, `validate_link` (417, sudah nyata M1), `get_password` non-SM (403; bila tetap S-HTTP-02, tandai M5) | 8 |
| `read/api/client_transport` | POST tanpa CSRF (400), POST dengan CSRF (sukses), QUERY JSON, `get_value` GET seperti Desk (`type: "GET"`, query string JSON) | 4 |

Total sekitar 30 skenario, sekitar 230 langkah. Ditambah skenario perm.md (19) dan catatan DB/meta/auth, target 150
skenario `read/` realistis. Skenario yang butuh data child table atau dokumen submitted (filter child terisi,
`expand_links` child, `get` KT Parent, `is_document_amended` true) menunggu perluasan seed fixture (pertanyaan 1).

### 7.6 Property test (acceptance "1.000 kombinasi filter")

Transport usulan: `QUERY /api/resource/KT Simple` body JSON `{"fields":["name"],"filters":<acak>,
"order_by":"name asc","limit_page_length":0}` (JSON menghindari batas panjang URL dan kuirk `limit` string; `order_by`
eksplisit menghilangkan ketergantungan rencana MariaDB; `limit_page_length: 0` = tanpa LIMIT). Varian kedua untuk v2
(`/api/v2/document/KT Simple`, mode qb tanpa `IFNULL`) dengan `limit` besar. Jalankan sebagai Administrator dan
`user_perm` (perm.md 7.8). Generator filter dari catatan DB.

### 7.7 Unit test

- `api::route`: tabel kasus (path, metode) → endpoint/args/405 (himpunan `Allow`)/404 untuk semua baris 2.2 dan kasus
  [O] (path dengan `/`, `/copy`, `/method/run_doc_method`, PATCH dokumen, HEAD).
- `registry::ParamType::Union`: coercion dan teks `type_display` untuk setiap union 2.5, nama tipe `_dict`.
- `MethodSpec::call`: posisional + kwargs (`got multiple values`), urutan cek (tipe dulu).
- `response::report_error` v2: tautan exc id, `None == None`, `messages` sisa, `exception` v2.
- `rest::v1::limit_page_length` (string/JSON/0/abc), `sbool`, `rest::v2` `limit + 1`/`has_next_page`/`data[:limit]`
  termasuk limit negatif (slice Python).
- `client::get_value` cabang hasil (`as_dict`, satu/banyak field, kosong), `get_safe_filters` (angka, `3E002`),
  `get_values_from_single` (urutan dari baris DB, cast).
- `get_default_df` dan `cast` Date/Datetime NULL.
- Uji DB (`KARAT_TEST_SITES`): v1 list default tanpa ORDER BY menghasilkan urutan sama dengan SQL oracle pada DB
  snapshot; Single list `ProgrammingError`.

## 8. Perkiraan ukuran dan urutan kerja

| Bagian | Baris kode (tanpa uji) | Uji |
| --- | --- | --- |
| Router werkzeug + tabel rule + `api_handle` v1/v2 + 405/404 | 450 | 300 |
| v2 RPC + `call_method` + binding posisional + `ParamType::Union` | 450 | 350 |
| Error: ExcType baru, `None == None`, `handle_does_not_exist_error` (bersama perm), NotFound HTML | 150 | 150 |
| `frappe.client` baca (9 method) | 650 | 300 (DB) |
| REST v1 (list, read, `expand_links`, `expand`) | 350 | 200 |
| REST v2 (list, read, copy, meta, count, doctype rpc) | 400 | 200 |
| Refactor reportview, `get_doc_by_filters`, `copy_doc`, Single helpers | 250 | 150 |
| Harness difftest (4 normalisasi/opsi) | 150 | 100 |
| **Total** | **~2.850** | **~1.750** |

Skenario: ~30 file, ~230 langkah (7.5). Dependensi: mesin permission (perm.md) dan perluasan mesin query (as_list,
mode Qb + permission, TableMissing). Tanpa keduanya, API bisa dikembangkan untuk Administrator dulu.

Urutan kerja:

1. Fondasi error dan amplop: `ExcType` baru, `None == None` v2, masker difftest `errors[].exception`. Skenario
   `read/api/v2_errors_link` (sebagian).
2. Router werkzeug + tabel v1/v2 + stub sempit (S-HTTP-16..19) menggantikan S-HTTP-09/10; v2 RPC (`ping`, `login`,
   `logout`, `<method>`, `<doctype>/<method>`). Skenario `v1_routing`, `v2_routing`, `v2_method`,
   `v2_doctype_method` (bagian error).
3. `ParamType::Union`, `call_method`, `frappe.client.get_list`/`get_count` di atas reportview yang direfactor
   (Administrator). Skenario `client_get_list`, `client_get_count`, `v1_list_*` Administrator.
4. `frappe.client.get`/`get_value`/`get_single_value`/kecil; v1/v2 `read_doc`, `copy`, `meta`, `count`, v2 list.
5. Integrasi `karat-perm` (bersama agen perm): permission di semua endpoint, `handle_does_not_exist_error`; skenario
   multi-user.
6. `expand`/`expand_links`, keputusan `debug`, harness `unordered_keys`/`allow`.
7. Property test transport (7.6), self-check semua skenario, lalu oracle vs Karat dengan pemulihan.
8. Perbarui `docs/stubs.md` (hapus S-HTTP-09/10, sempitkan S-HTTP-02, S-MISC-03), `docs/deviations.md` (DEV `Allow`,
   perluasan DEV-14, DEV `debug` bila dipilih), `docs/upstream-map.md`, `CHANGELOG.md`.

## Pertanyaan terbuka

1. **Seed fixture**: snapshot hanya punya 3 KT Simple. Skenario child table (`items.item` terisi, `get` KT Parent,
   `expand_links` child), dokumen submitted/cancelled (`is_document_amended` true), dan KT Series butuh seed tambahan
   di `karat_fixtures/setup.py` + snapshot baru (sejalan dengan perm.md 7.7). Perlu keputusan orchestrator karena
   menyentuh oracle.
2. **`debug`**: printer SQL gaya pypika, DEV teks diagnostik (usulan), atau D-4?
3. **DEV untuk urutan `set`**: `Allow` 405 dan ekspansi `*` v2/`expand` (perluasan DEV-14) plus fitur difftest
   `unordered_keys`; setuju?
4. **MCP** (`/api/v2/mcp`, `enable_mcp=1` di oracle): non-goal (seperti Flow) atau M7? **Discovery**: M6 dari registry
   Rust?
5. **`run_method`/`execute_doc_method` GET**: cukup stub sempit di M2 (404 HTML dan 403 nyata, sisanya D-4) atau port
   daftar atribut kelas `Document` untuk pesan 403/500 yang persis?
6. Hook permission DocType inti (mis. `User` untuk `expand` dan list User oleh `user_limited`) mengikuti daftar M2 di
   perm.md pertanyaan 4.

## Data yang ditulis ke oracle selama riset

Tidak ada dokumen yang dibuat atau diubah. Efek samping: sesi login baru untuk ketiga user uji (satu sesi
`user_limited` sekali pakai di-logout lewat `POST /api/v2/method/logout`), pengisian cache Redis biasa dari request
baca, dan satu job `discovery.build_cache` yang di-enqueue oleh `GET /api/v2/discovery` (Administrator). Skrip
penangkap SQL disalin ke `/tmp` container backend lalu dihapus.
