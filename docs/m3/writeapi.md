# M3 riset: API tulis dan permission tulis (FR-API tulis, FR-PERM tulis, `frappe.client.*` tulis)

Riset 8 Des 2026 terhadap oracle Frappe v16.63.1 (`042b589`, fixture v2) dan source `reference/frappe` pada tag
yang sama. Cakupan: REST v1 (`POST/PUT/DELETE /api/resource`, `run_method`), REST v2 (`POST/PATCH/PUT/DELETE
/api/v2/document`, `execute_doc_method`, `run_doc_method`), `frappe.client` tulis (`insert`, `insert_many`, `save`,
`set_value`, `delete`, `submit`, `cancel`, `bulk_update`, `rename_doc`, `attach_file`), `/api/method/run_doc_method`
(handler v1), aspek permission `frappe.desk.form.save.{savedocs,cancel,discard}`, permission tulis
(`create/write/submit/cancel/delete/amend`, `if_owner`, User Permission, DocShare, permlevel, mask), CSRF, dan
commit/rollback per request. Isi lifecycle di dalam `insert`/`save`/`submit`/`cancel`/`delete` (urutan hook,
Version, delete) ada di [lifecycle.md](lifecycle.md); validasi field dan reset permlevel FR-DOC-4 di
[validation.md](validation.md) bagian 2.13; naming di [naming.md](naming.md). Dokumen ini merujuknya dan tidak
mengulang.

Penanda verifikasi:

- **[O]**: diverifikasi lewat HTTP ke oracle (curl, dokumen `research-wa-*`/autoname, lalu dihapus) dan dicek ke DB
  oracle dengan `mariadb`.
- **[K]**: diamati pada Karat lokal (`target/debug/karat` build 08:09, DB pribadi `karat_m3wa`, port 18197).
- **[S]**: hanya dari membaca source.

## 0. Ringkasan temuan

1. **Bentuk respons sukses berbeda per pintu masuk** [O]:
   - v1 `POST`/`PUT` `{"data": as_dict(no_nulls=True)}`;
   - v2 `POST`/`PATCH`/`PUT` dan semua `frappe.client.*` yang mengembalikan dokumen memakai `as_dict()` dengan
     `null`;
   - `DELETE` v1/v2 202 `{"data":"ok"}`, sedangkan `frappe.client.delete` 200 `{}`;
   - `insert_many` mengembalikan list nama;
   - method dokumen v2 `{"docs":[as_dict()], "data": <hasil no_nulls>}`, `run_doc_method` v1
     `{"docs":[no_nulls], "message": <hasil>}`.
2. **Hanya v2 `create_doc` yang menghormati `name` dari klien** untuk autoname `hash` (`flags.name_set`). v1 dan
   `frappe.client.insert` membuang `name` dan membuat hash baru [O].
3. **Waktu cek permission berbeda per endpoint** [O]. v1/v2 update memanggil `check_permission("write")` pada
   dokumen DB **sebelum** `update(data)`, lalu sekali lagi pada nilai baru di `_save`. `frappe.client.save`,
   `set_value`, dan `submit` hanya mengecek nilai dari klien. Akibatnya `owner` palsu ke dokumen `if_owner` milik
   orang lain: v1 PUT 403 `PermissionError`, `frappe.client.save` 417 `CannotChangeConstantError` ("Value cannot be
   changed for <strong>Created By</strong>").
4. **Field permlevel tinggi dan field ber-mask** dipulihkan diam-diam [O]:
   - insert: ke default `new_doc`;
   - update: ke nilai DB, dan tidak masuk Version;
   - field ber-mask (`_restore_masked_fields_from_db`): nilai **apa pun** dari klien diganti nilai DB, bukan hanya
     placeholder `XXXXXXXX`. Diverifikasi lewat DocShare write di KT Types, sehingga tidak perlu fixture baru untuk
     oracle.
5. **User Permission pada create**:
   - `user_perm` insert KT Simple ditolak 403 dengan pesan `Not allowed for KT Simple: None` dan `_error_message`
     `You need the 'create' permission on <strong>KT Simple</strong>  to perform this action.` (dua spasi, nama
     `None` menjadi `""`), lengkap dengan traceback;
   - cek link field memakai nilai **baru**: `simple=kt-simple-seed-2` ditolak, `kt-simple-seed-3`
     (`applicable_for` KT Parent) lolos [O].
6. **Delete**: keberadaan dokumen dicek sebelum permission. Akibatnya [O]:
   - Guest/user tanpa `read` mendapat 403 dari `handle_does_not_exist_error`;
   - user dengan `read` mendapat 404 `{"exc_type":"DoesNotExistError"}` tanpa pesan;
   - child table yang tidak ada lewat `frappe.client.delete`/v1/v2 menghasilkan 403 `Please specify a valid parent
     DocType for <strong>KT Child</strong>` untuk user selain Administrator, walau user itu boleh membaca parent.
7. **`Document.submit/cancel/discard` di-whitelist tanpa batas metode HTTP.** `GET .../?run_method=submit` dan v2
   `GET .../method/cancel` menjalankan submit/cancel dan menjawab 200 dengan `docstatus` baru, tetapi transaksi
   di-rollback karena GET (`sync_database`), jadi DB tidak berubah [O].
8. **CSRF hanya berlaku setelah `/desk` membuat token.** [O] untuk `user_perm`:
   - sesi cookie dari `/api/method/login` tidak pernah dicek sampai `/desk` dibuka;
   - setelah itu POST/PUT tanpa token 400 `CSRFTokenError`, sedangkan token di header atau `csrf_token` di form
     lolos;
   - auth token/Basic tidak pernah dicek.

   Jadi skenario tulis user terbatas lewat `as:` (login cookie) aman tanpa token. Gap G9 (CSRF non-Administrator
   dengan token) baru bisa di-difftest setelah `/desk` non-Administrator nyata di M4 (bagian 4.3).
9. **Divergensi Karat yang belum terdaftar**: `POST /api/method/run_doc_method` di Karat dijawab 403 "Function
   <strong>frappe.handler.run_doc_method</strong> is not whitelisted". Oracle tidak mengecek whitelist untuk fungsi
   ini (`handler.py:execute_cmd` baris 85, `if method != run_doc_method`) dan menjawab 500 `TypeError:
   run_doc_method() missing 1 required positional argument: 'method'` tanpa argumen [O][K]. Desk memakai jalur ini
   (`request.js:56`). Ini bug M2, bukan stub, dan wajib diperbaiki M3.
10. **Bug upstream yang harus ditiru** [O]:
    - Administrator bisa `frappe.client.submit` DocType yang tidak submittable (KT Simple tersimpan `docstatus=1`);
    - `frappe.client.set_value` dengan `value` falsy (`0`, `""`, `false`, `null`) memperlakukan `fieldname` sebagai
      JSON lalu jatuh ke `{fieldname: ""}` (Version `["qty","9",""]`);
    - `frappe.client.save` berperilaku replace, jadi field yang tidak dikirim menjadi `NULL` (`status` KT Simple
      `NULL`, Version `["status","Open",null]`);
    - `set_value` child yang tidak ada menghasilkan 500 `AttributeError: 'NoneType' object has no attribute
      'parenttype'`;
    - v1 POST dengan body JSON list menghasilkan 500 `TypeError: pop expected at most 1 argument, got 2`;
    - key `as_dict` di body create menghasilkan 500 `TypeError: 'NoneType' object is not callable`.
11. **Respons setelah tulis memakai nilai di memori, bukan baca ulang DB** [O]:
    - `rating` `0` setelah save, `0.0` saat GET;
    - `_user_tags`/`_liked_by` dari body PUT ikut di respons walau tidak tersimpan (bukan valid column);
    - v2 PATCH child menjawab `modified` child sebelum parent disimpan ulang, padahal DB memakai `modified` parent
      yang lebih baru.
12. **Efek samping DB jalur API** (selain lifecycle) [O]:
    - CRUD tidak menulis `tabActivity Log`, `tabToDo`, `_assign`, maupun `_user_tags`;
    - `track_changes` menulis `tabVersion` hanya saat update/submit/cancel;
    - delete menulis `tabDeleted Document` dan `tabComment` `Deleted` (`reference_name` NULL), lalu job async
      menghapus Version/Comment/DocShare dokumen itu;
    - `frappe.share.add` (bukan topik M3) menulis DocShare dan Comment `Shared`.
13. **Prasyarat yang belum ada di Karat**:
    - body mentah request di `Ctx` (v1 `get_request_form_data` mem-parse ulang `request.get_data()`);
    - flag registry "tanpa cek whitelist" untuk `run_doc_method`;
    - operasi `karat-doc` publik (new_doc dengan kwargs, update, delete, submit/cancel);
    - `copy_with_fieldlevel_read_permissions`, reset permlevel, dan restore mask (S-DOC-02).

## 1. Sumber upstream yang dibaca

| Path:fungsi | Baris | Isi yang dipakai |
| --- | --- | --- |
| `frappe/app.py:application` | 111-179 | Urutan `init_request` → `validate_auth` → `/api` → `sync_database`; exception → `handle_exception` + rollback |
| `app.py:make_form_dict`, `handle_exception`, `sync_database` | 341-361, 363-438, 441-455 | Body JSON list → `form_dict["data"]`; commit untuk `UNSAFE_HTTP_METHODS` atau `flags.commit` |
| `frappe/auth.py:SAFE_HTTP_METHODS`/`UNSAFE_HTTP_METHODS`, `HTTPRequest.validate_csrf_token`, `is_allowed_referrer` | 28-29, 86-123 | CSRF |
| `frappe/sessions.py:get_csrf_token`, `generate_csrf_token` | 235-245 | Token dibuat malas, `session_obj.update(force=True)` |
| `frappe/www/desk.py:get_context` | 50-98 | Token CSRF dibuat **setelah** boot berhasil |
| `frappe/api/__init__.py:handle` | 23-86 | `NotFound` → `DoesNotExistError`; `data` bukan None → `response["data"]` |
| `frappe/api/v1.py:create_doc`, `update_doc`, `delete_doc`, `execute_doc_method`, `get_request_form_data`, `url_rules` | 42-70, 114-154 | REST v1 tulis |
| `frappe/api/v2.py:PERMISSION_MAP`, `create_doc`, `update_doc`, `delete_doc`, `execute_doc_method`, `run_doc_method`, `url_rules` | 24-28, 174-217, 225-332 | REST v2 tulis |
| `frappe/handler.py:handle`, `execute_cmd`, `is_valid_http_method`, `get_attr`, `run_doc_method` | 49-113, 280-361 | `run_doc_method` tanpa cek whitelist, `globals()` handler |
| `frappe/client.py:set_value`, `insert`, `insert_many`, `save`, `rename_doc`, `submit`, `cancel`, `delete`, `bulk_update`, `attach_file`, `insert_doc`, `delete_doc` | 183-321, 378-420, 538-579 | `frappe.client` tulis |
| `frappe/desk/form/save.py:savedocs`, `cancel`, `discard`, `send_updated_docs` | 16-103 | Aspek permission dan respons |
| `frappe/__init__.py:whitelist`, `has_permission`, `delete_doc`, `call`, `get_newargs` | 438-470, 613-659, 748-782, 1154-1200 | Metode default whitelist (`GET POST PUT DELETE QUERY`, tanpa PATCH), `throw=True` |
| `frappe/permissions.py:print_has_permission_check_logs`, `has_permission`, `get_doc_permissions`, `get_role_permissions`, `has_user_permission`, `has_controller_permissions`, `push_perm_check_log`, `has_child_permission`, `check_doctype_permission`, `handle_does_not_exist_error` | 43-65, 81-226, 229-281, 284-344, 353-480, 483-500, 815-821, 823-917, 924-957 | Permission tulis |
| `frappe/model/document.py:get_doc_str`, `get_doc_from_dict`, `get_lazy_doc`, `get_doc_permission_check` | 357-406 | `check_permission` saat get_doc |
| `document.py:check_permission`, `has_permission`, `_handle_permission_failure`, `raise_no_permission_to` | 636-675 | Jalur gagal izin dokumen |
| `document.py:insert`, `_save` | 677-766, 798-857 | Posisi `check_permission("create"/"write")`, `_restore_masked_fields_from_db`, `validate_higher_perm_levels` |
| `document.py:set_user_and_timestamp` | 1037-1060 | `_original_modified = self.modified` (nilai klien) |
| `document.py:apply_fieldlevel_read_permissions`, `copy_with_fieldlevel_read_permissions`, `_has_fieldlevel_read_restrictions`, `_restore_masked_fields_from_db`, `validate_higher_perm_levels`, `get_permlevel_access`, `get_permissions` | 1206-1342 | Permlevel dan mask |
| `document.py:check_if_latest`, `check_docstatus_transition`, `_check_transition_permission` | 1361-1437 | Izin submit/cancel dicek dua kali |
| `document.py:run_method`, `submit`, `cancel`, `discard`, `rename`, `is_whitelisted`, `add_comment` | 1562-1585, 1664-1700, 1988-1993, 2065 | Method dokumen whitelisted |
| `document.py:__json__`, `update`, `reset_values_if_no_permlevel_access`, `new_doc` | 2338, 2373-2400, 3610-3653, 3985-4005 | Serialisasi `no_nulls`, `RESERVED_KEYWORDS`, kwargs `new_doc` |
| `frappe/model/meta.py:get_masked_fields`, `_valid_columns` | 195-215, 258-273 | Mask (cache Redis `masked_fields::`), kolom `_user_tags` dkk bukan valid column |
| `frappe/model/delete_doc.py:delete_doc`, `check_permission_and_not_submitted` | 24-120, 306-324 | Urutan `exists` → load → izin |
| `frappe/model/rename_doc.py:rename_doc`, `validate_rename` | 108-190, 334-390 | Ditunda |
| `frappe/utils/response.py:report_error`, `is_traceback_allowed`, `_link_error_with_message_log`, `build_response`, `as_json`, `json_handler` | 39-156, 222-240 | Bentuk error v1/v2, `docs` kosong dibuang |
| `frappe/utils/data.py:parse_json`, `safe_decode` | 2771-2779, 2935-2953 | `orjson.loads`, bytes rusak dikembalikan apa adanya |
| `frappe/share.py:add` | 20-46 | Dipakai riset untuk DocShare write |
| `frappe/public/js/frappe/request.js`, `form/quick_entry.js`, `frappe/db.js` | 50-60, 235-285, 60-105 | Pemakaian Desk: `run_doc_method`, `client.save/submit/insert/delete/set_value` |

Kode Karat yang dibaca:

- `crates/karat-http/src/pipeline.rs` (`cycle`, `api_handle`, `unported_endpoint`, `execute_cmd`, `get_attr`,
  `sync_database`), `form.rs`, `registry.rs`;
- `crates/karat-auth/src/csrf.rs`;
- `crates/karat-desk/src/{client.rs, form/save.rs, rest/mod.rs, rest/v1.rs, rest/v2.rs, www/desk.rs}`;
- `crates/karat-doc/src/{lib.rs, save.rs}`;
- `crates/karat-perm/src/{check.rs, errors.rs, fields.rs, user_perm.rs}`;
- `docs/m2/interfaces.md` bagian 6, 9, 15, dan 16;
- `docs/stubs.md`, `docs/difftest.md`, `docs/adr/0002`.

## 2. Perilaku presisi

### 2.1 Siklus request tulis (`app.py:application`)

1. `init_request`: site, `make_form_dict`.
   - Body JSON dict menjadi `form_dict`, dan query string **diabaikan**.
   - Body JSON list menjadi `form_dict = {"data": [...]}`.
   - Body JSON skalar menghasilkan `Invalid request arguments`; JSON rusak 417 `DataError` "Invalid request body".
   - Body non-JSON: `form_dict = args (query) + form (body)`, lalu `_` di-pop.
2. `validate_auth()`: sesi cookie, lalu `Authorization` (token/Basic) yang menimpa user sesi. Setelah itu
   `validate_csrf_token` (2.2). CSRF dicek **sebelum** routing, jadi path yang tidak ada pun bisa 400.
3. `/api/...` → `frappe.api.handle`: `match()` werkzeug (404 menjadi `DoesNotExistError` tanpa pesan, 405 HTML),
   lalu `data = endpoint(**args)`. Bila `data is not None`, `response["data"] = data`. `build_response("json")`
   dipanggil **di dalam** `handle`, sebelum commit.
4. Sukses: `sync_database` melakukan `db.commit(chain=True)` untuk `POST PUT DELETE PATCH` atau
   `flags.commit`, dan rollback untuk metode lain (`GET HEAD OPTIONS QUERY`). Callback `after_commit` (realtime
   `doc_update`/`list_update`, `clear_in_redis` cache dokumen, enqueue `delete_dynamic_links`) jalan di dalam
   `commit()`.
5. Exception: respons `handle_exception` (dibungkus `handle_does_not_exist_error`, lalu `report_error` untuk klien
   JSON), kemudian `db.rollback(chain=True)`. `HTTPException` werkzeug (mis. `NotFound("Method x not found")`)
   dijawab `e.get_response()` HTML.

Konsekuensi yang terlihat dari luar:

- Semua tulisan satu request berada dalam satu transaksi. `insert_many` dengan dokumen kedua gagal mandatory
  membatalkan dokumen pertama (`count(*) = 0` setelah 417) [O].
- Method dokumen yang di-whitelist tanpa batas metode (`submit`, `cancel`, `discard`, `rename`, `add_comment`) bisa
  dipanggil lewat GET/QUERY. Pekerjaannya dijalankan, responsnya sukses, lalu di-rollback [O] (bagian 3.6).
- `frappe.client.*` tulis dibatasi `methods=["POST","PUT"]` (`delete`: `["DELETE","POST"]`). GET menghasilkan 403
  `Not permitted` dengan `exception` dan `_server_messages` (`raise_exception: 1`, `__frappe_exc_id`) [O].
- Commit yang gagal: Karat sudah menjawab 500 gunicorn (`pipeline.rs:cycle`). Tidak ada endpoint tulis M3 yang
  commit sendiri di tengah request. Pengecualiannya `logout`, yang sudah ada.

Bentuk error (`utils/response.py:report_error`), sudah di-port M2:

- v1: `exception` = baris terakhir traceback, hanya bila `is_traceback_allowed()` (System User,
  `allow_error_traceback`, bukan `flags.disable_traceback`) dan status bukan 404. Lalu `exc_type`, `exc`
  (traceback, DEV-1), `_server_messages`, dan `_error_message` (dari `flags.error_message`).
- v2: `{"errors":[{"type", "exception"?, ...pesan yang `__frappe_exc_id`-nya sama}]}`.
- `check_doctype_permission` yang gagal menyetel `disable_traceback`, jadi 403 doctype-level tidak membawa
  `exception`/`exc`. Sebaliknya 403 doc-level setelah doctype-level lolos (mis. User Permission) membawa traceback
  [O].

### 2.2 CSRF (`auth.py:validate_csrf_token`, FR-AUTH-4)

Dilewati bila salah satu kondisi ini benar:

- tidak ada request;
- metode tidak di `UNSAFE_HTTP_METHODS`;
- `conf.ignore_csrf`;
- tidak ada sesi;
- `session.data.csrf_token` kosong;
- `(header X-Frappe-CSRF-Token or form_dict.pop("csrf_token", None)) == saved`;
- `is_allowed_referrer()`.

Selain itu `disable_traceback` dan `throw("Invalid Request", CSRFTokenError)` 400. Karat sudah mem-port semuanya
(`karat-auth/src/csrf.rs`, skenario `auth/csrf` untuk Administrator).

Token hanya dibuat `sessions.get_csrf_token()` dari halaman `/desk` (`www/desk.py:65`, setelah `sessions.get()`
berhasil), `/billing`, `/flow`, `/studio`, dan halaman Studio App. Login `/api/method/login` tidak membuatnya.

| Kondisi (user_perm, cookie) | Hasil [O] |
| --- | --- |
| Login API, belum `/desk`, POST `/api/resource/KT Owned` tanpa token | 200 (token kosong) |
| `GET /desk` | 200, token 56 hex dibuat dan disimpan |
| POST tanpa token | 400 `{"exc_type":"CSRFTokenError","_server_messages":"[{\"message\":\"Invalid Request\",...,\"indicator\":\"red\",\"raise_exception\":1,\"__frappe_exc_id\":...}]"}` tanpa `exception` |
| POST `X-Frappe-CSRF-Token: salah` | 400 sama |
| POST form `csrf_token=<token>` | 200 (key di-pop dari `form_dict`) |
| POST header token | 200 |
| PUT tanpa token | 400 |
| GET tanpa token | 200 |
| `Authorization: token` tanpa token CSRF | 200 (sesi token tidak punya `csrf_token`) |

Catatan:

- v1 `create_doc` mem-parse ulang body mentah, jadi `csrf_token` di body JSON tetap masuk `data` dan menjadi
  atribut dokumen. Atribut itu tidak tersimpan karena bukan valid column [S].
- Kenapa G9 belum bisa di-difftest: token non-Administrator hanya lahir dari `/desk`, sedangkan `/desk`
  non-Administrator di Karat masih D-4 karena guard S-BOOT-01 (milestone M4). Logika CSRF sendiri tidak bergantung
  user. Rencana penutupannya ada di bagian 4.3.

### 2.3 REST v1 tulis (`api/v1.py`)

`get_request_form_data()`:

- Bila `form_dict.data is None`, `data = safe_decode(request.get_data())` (body **mentah**). Selain itu
  `form_dict.data`. Key `data` bisa datang dari form `data=...`, dari body JSON `{"data": {...}}`, atau dari body
  JSON list.
- Hasilnya `parse_json(data)` (`orjson.loads` bila str; dict menjadi `_dict`). `ValueError` (termasuk body kosong
  dan body form `title=x&qty=8`) membuat fungsi mengembalikan `form_dict`, yang sudah tanpa `_`, `csrf_token`, dan
  `cmd`.
- Body yang bukan UTF-8 sah: `safe_decode` mengembalikan bytes, `parse_json(bytes)` mengembalikan bytes, lalu
  `.pop` gagal dengan 500 `AttributeError` [S].

**`POST /api/resource/<dt>` (`create_doc`)**:

1. `data.pop("doctype", None)`. Body JSON list menghasilkan 500 `TypeError: pop expected at most 1 argument, got 2`
   [O].
2. `frappe.new_doc(dt, **data)`:
   - `get_new_doc` (template default, [validation.md](validation.md) 2.14) lalu `update(kwargs)`;
   - key `parent_doc`, `parentfield`, dan `as_dict` ditangkap sebagai argumen `new_doc`, bukan field.
     `as_dict` truthy menghasilkan `_dict`, lalu `.insert` menjadi None yang dipanggil: 500 `TypeError: 'NoneType'
     object is not callable` [O];
   - `name` dari body ikut di-set, tetapi tanpa `flags.name_set`. Autoname `hash` menimpanya [O].
3. `.insert()` ([lifecycle.md](lifecycle.md) 2.3). `check_permission("create")` jalan setelah `_set_defaults`,
   `set_user_and_timestamp` (owner = session user), dan `set_docstatus`, serta sebelum `_validate_links` dan naming.
   Penolakan izin tidak memakan seri [O, `tabSeries` `''` tetap 13].
4. `.copy_with_fieldlevel_read_permissions()` (2.8.7). Hasilnya `Document`, lalu `json_handler` → `__json__` →
   `as_dict(no_nulls=True)`. Respons 200 `{"data": {...}}` tanpa key bernilai null, dengan `doctype` di akhir dan
   child list di belakangnya [O].

**`PUT /api/resource/<dt>/<name>` (`update_doc`)**:

1. `frappe.get_doc(dt, name, for_update=True)`. Tidak ada: 404 `DoesNotExistError` dengan `_server_messages` `KT
   Simple x not found` (`indicator red`, `raise_exception`), tanpa `exception` karena 404 [O].
2. `doc.check_permission("write")` pada nilai **DB**.
3. `del data["flags"]` bila ada. Lalu `doc.update(data)`: key di `RESERVED_KEYWORDS` (`doctype`, `flags`, `meta`,
   ...) dilewati, field Table diganti lewat `extend`.
   - `name` di body **mengganti** nama dokumen di memori. `check_if_latest` lalu memuat `get_doc(dt, <nama baru>)`,
     sehingga 404 `KT Simple zzz not found` [O].
   - `modified` di body menjadi `_original_modified`. Nilai basi menghasilkan 417 `TimestampMismatchError` [O].
     Tanpa `modified` lolos, karena nilainya diambil dari DB.
4. `doc.save()`: `_restore_masked_fields_from_db`, lalu `check_permission("write")` pada nilai **baru**, dst.
5. Bila dokumen child (`doc.get("parenttype")`): `frappe.get_doc(parenttype, parent).save()`. Respons tetap
   dokumen child sebelum parent disimpan ulang.
6. Respons `copy_with_fieldlevel_read_permissions()` dengan `no_nulls`.

**`DELETE /api/resource/<dt>/<name>` (`delete_doc`)**:

1. `frappe.delete_doc(dt, name, ignore_missing=False)` dengan urutan berikut:
   - DocType virtual;
   - `frappe.db.exists`; tidak ada → `DoesNotExistError(doctype=dt)` **tanpa pesan**;
   - load `FOR UPDATE NOWAIT`;
   - `check_permission_and_not_submitted`: Administrator dan `ignore_permissions` di-bypass, DocType standar hanya
     Administrator, selain itu `check_permission("delete")`, lalu dokumen submitted 417;
   - urutan selanjutnya di [lifecycle.md](lifecycle.md) 2.10.
2. `response.http_status_code = 202`, mengembalikan `"ok"`. Hasilnya 202 `{"data":"ok"}` [O].
3. "TODO: child doc handling": DELETE langsung ke child table menghapus barisnya tanpa menyimpan parent dan tanpa
   Version. Izin `delete` diperiksa lewat `has_child_permission`, yaitu izin delete parent [S].

`404` dari `DoesNotExistError(doctype=dt)` diubah `handle_does_not_exist_error`:

- `check_doctype_permission(dt, "read")` lolos → 404 `{"exc_type":"DoesNotExistError"}` [O];
- gagal (Guest, atau child table tanpa `parent_doctype`) → 403 dengan pesan izin [O].

**`POST|QUERY /api/resource/<dt>/<name>` dan `GET ...?run_method=` (`execute_doc_method`)**:

1. `method = method or form_dict.pop("run_method")`. Pada `POST`/`QUERY` tanpa `run_method` terjadi `KeyError`.
2. `frappe.get_doc(dt, name)`, lalu `doc.is_whitelisted(method)` (S-HTTP-17 M2 sudah nyata untuk atribut tidak ada
   atau method tidak di-whitelist), lalu `is_valid_http_method(fn)`.
3. GET → `check_permission("read")`, POST → `"write"`, QUERY → `"read"`.
4. `doc.run_method(method, **form_dict)`. `form_dict` masih memuat semua key lain (body/query). Untuk
   `submit/cancel/discard`, key tambahan menghasilkan `TypeError` unexpected keyword [S].
5. Nilai kembalian method menjadi `data`. `submit`/`cancel` mengembalikan `self`, jadi `{"data": <no_nulls>}`
   tanpa `docs` [O]. `discard` mengembalikan None, sehingga respons `{}` [S].

### 2.4 REST v2 tulis (`api/v2.py`)

| Rute | Fungsi | Langkah | Respons [O] |
| --- | --- | --- | --- |
| `POST /api/v2/document/<dt>` | `create_doc` | `data = form_dict` (tanpa parse ulang body); `pop("doctype")`; `new_doc(dt, **data)`; `name` str/int → `flags.name_set = True`; `insert()`; `copy_with_fieldlevel_read_permissions().as_dict()` | 200 `{"data": as_dict dengan null}` |
| `PATCH`/`PUT /api/v2/document/<dt>/<name>` | `update_doc` | `get_doc(for_update)`; `check_permission("write")`; `pop("flags")`; `update`; `save`; `apply_fieldlevel_read_permissions()` (dokumen asli); child → `get_doc(parent).save()`; `as_dict()` | 200 `{"data": ...}` |
| `DELETE /api/v2/document/<dt>/<name>` | `delete_doc` | `frappe.client.delete_doc(dt, name)` (2.5) | 202 `{"data":"ok"}` |
| `GET POST QUERY .../<name>/method/<m>/` | `execute_doc_method` | Seperti v1, tetapi `check_permission(PERMISSION_MAP[method])` (GET/QUERY read, POST write). Sesudahnya `apply_fieldlevel_read_permissions()` dan `response.docs.append(doc.as_dict())`, lalu `return result` | 200 `{"docs":[as_dict dengan null], "data": <hasil no_nulls>}` |
| `GET POST QUERY /api/v2/method/run_doc_method` | `run_doc_method(method, document, kwargs=None)` lewat `frappe.call` (tanpa cek whitelist fungsi ini) | 2.6 | 200 `{"docs":[<no_nulls>], "data": <hasil>}` |

Rincian:

- Body JSON list di v2 menjadi `form_dict = {"data": [...]}`. Key `data` bukan field, jadi dokumen kosong dan
  hasilnya 417 `MandatoryError` [O]. Ini berbeda dengan v1 yang 500.
- Body form: `form_dict` memuat query string **dan** body.
- Error v2: `{"errors":[{"type":..., "exception"?: traceback, "message", "as_table", "title", "indicator"?}]}`
  [O]. 403 doctype-level dan 404 tanpa `exception`.
- `PATCH` nama yang tidak ada: 404 `{"errors":[{"type":"DoesNotExistError","message":"KT Simple x not
  found","as_table":false,"title":"Message","indicator":"red"}]}` [O].
- DocType tak dikenal: v1 500 `ImportError` dengan `exception` `Error: No module named
  'frappe.core.doctype.kt_nope'`; v2 500 `{"errors":[{"type":"ImportError","exception":...}]}` tanpa pesan [O].
- Path `.../method/cancel/` dengan slash akhir dijawab 301 oleh nginx oracle [O]. Itu perilaku lapisan nginx
  (`karat_http::nginx`), bukan Frappe.

### 2.5 `frappe.client` tulis (`client.py`)

Semua membutuhkan login (bukan `allow_guest`). Guest mendapat 403 `Function <strong>frappe.client.insert</strong>
is not whitelisted.` (judul `Method Not Allowed`) [O]. Tipe argumen divalidasi pydantic dengan teks union persis
[O]:

- `doc: str | dict[str, typing.Any] | None`;
- `docs: str | list[dict[str, typing.Any]] | None` (`insert_many`); untuk `bulk_update` hanya `str`;
- `name: str | int`.

| Method (metode HTTP) | Alur | Respons sukses [O] |
| --- | --- | --- |
| `insert(doc)` (POST PUT) | str → `json.loads`; `insert_doc(doc)` | `{"message": as_dict dengan null}`. Child: dokumen **parent** (baris baru membawa `__unsaved: 1`) |
| `insert_doc(doc)` | `_dict(doc)`. Child table: wajib `parenttype`, `parent`, `parentfield`, kalau tidak 417 "Parenttype, Parent and Parentfield are required to insert a child record"; `get_doc(parenttype, parent)` **tanpa cek izin**, `append`, `parent.save()` (izin `write` parent). Selain itu `get_doc(doc).insert()` (`name` diabaikan untuk hash) | |
| `insert_many(docs)` (POST PUT) | str → `json.loads`; `len > 200` → 417 "Only 200 inserts allowed in one request" sebelum insert apa pun; `[insert_doc(d).name ...]` dalam satu transaksi | `{"message": ["<nama>", ...]}` |
| `save(doc)` (POST PUT) | `get_doc(dict)`; `save()`. `__islocal` atau tanpa `name` → insert. Dict menggantikan dokumen: field yang tidak dikirim menjadi None/NULL. Tanpa `modified` → 417 `TimestampMismatchError`, tanpa `creation`/`owner` → `CannotChangeConstantError` ([lifecycle.md](lifecycle.md) jebakan 22) | `{"message": as_dict dengan null}` |
| `set_value(doctype, name, fieldname, value=None)` (POST PUT) | `fieldname in default_fields + child_table_fields` (str saja) → 417 "Cannot edit standard fields". `not value` → `values = fieldname`; str → `json.loads`, gagal → `{fieldname: ""}`; selain itu `{fieldname: value}`. Non-child: `get_doc(dt, name)` (tidak ada → 404), `update`, `save`. Child: `db.get_value(dt, name, [parenttype, parent], as_dict)` (tidak ada → 500 `AttributeError`), `get_doc(parent)`, `getone`, `update`, `parent.save()` | `{"message": as_dict}`; untuk child **dokumen parent** |
| `submit(doc)` (POST PUT) | `get_doc(dict)` (wajib `modified`, `creation`, `owner` yang benar); `doc.submit()` | `{"message": as_dict}` |
| `cancel(doctype, name)` (POST PUT) | `get_doc(dt, name)`; `cancel()`. Sudah cancelled → 417 `ValidationError` "Cannot edit cancelled document" tanpa `_server_messages` | `{"message": as_dict}` |
| `delete(doctype, name)` (DELETE POST) | `delete_doc`: child → `db.get_value(dt, name, [parenttype, parent, parentfield])` (tidak ada → `DoesNotExistError(doctype=child)` tanpa pesan); `parent.has_permission("write")` gagal → `DoesNotExistError(doctype=child)`; `parent.remove(row)`, `parent.save()`. Non-child → `frappe.delete_doc(dt, name, ignore_missing=False)` | 200 `{}` (fungsi mengembalikan None) |
| `bulk_update(docs: str)` (POST PUT) | `json.loads`; per dokumen `pop("flags")`, `get_doc(doc["doctype"], doc["docname"])`, `update(doc)`, `save()`; exception ditangkap per dokumen **tanpa savepoint**, lalu `failed_docs.append({"doc": doc, "exc": get_traceback()})` | 200 `{"message":{"failed_docs":[...]}, "_server_messages": <pesan semua dokumen gagal>}` |
| `rename_doc(doctype, old_name, new_name, merge=False)` (POST PUT) | `frappe.rename_doc(...)` (`before_rename`, `validate_rename`, link field, dynamic link, ...) | KT `allow_rename=0` → 417 "KT Simple not allowed to be renamed" [O] |
| `attach_file(...)` (POST PUT) | `get_lazy_doc(dt, dn, check_permission=True)`, File `save()` (controller File), opsional `doc.set(docfield)` + `save` | M4 (controller File) |

### 2.6 `run_doc_method`

**v1 (`handler.py:run_doc_method`, lewat `/api/method/run_doc_method` atau `cmd=run_doc_method`).**
`get_attr` tanpa titik memakai `globals()` milik `handler.py`. `execute_cmd` **tidak** memanggil `is_whitelisted`
maupun `is_valid_http_method` karena `method == run_doc_method`, sehingga Guest pun bisa memanggilnya, dan izin
ditentukan dokumen. Path lengkap `frappe.handler.run_doc_method` sama. Sebaliknya `runserverobj` adalah pembungkus
`deprecated`, objek fungsi lain, yang tidak di-whitelist (403).

1. `args = args or arg`.
2. Bila `dt` ada:
   - `dn = dn or dt` (Single);
   - `dn` bukan str/int → throw "'dn' must be a string or an integer";
   - `get_doc(dt, dn, check_permission=True)` (izin `read`).
3. Bila `dt` tidak ada:
   - `docs = parse_json(docs)` lalu `get_doc(docs)`;
   - dokumen tersimpan (bukan baru, Single, atau `db.exists`) → `frappe.has_permission(dt, "read", name,
     throw=True)`; selain itu `check_permission("read")`;
   - `_original_modified = modified`, lalu `check_if_latest()`.
4. `args = parse_json(args)` (`ValueError` ditelan).
5. Method dokumen: `is_whitelisted(fn)` dan `is_valid_http_method(fn)`. Argumen dipilih dari `signature`: tanpa
   parameter berarti `run_method(method)`; ada `args` atau `args` bukan dict berarti `run_method(method, args)`;
   selain itu `**args`.
6. `apply_fieldlevel_read_permissions()` dan `response.docs.append(doc)` (Document, jadi `no_nulls`). Hasil None
   tidak mengisi `message`. `as_csv` membangun CSV. Selain itu `response["message"] = hasil`.

Hanya izin **read** yang dicek di depan. Izin tulis dicek di dalam `save()` milik submit/cancel. Hasil [O]:

- `dt/dn` submit KTS: `{"docs":[...docstatus 1...],"message":{...}}`;
- `docs` + `cancel`: `docstatus 2`;
- tanpa argumen: 500 `TypeError: run_doc_method() missing 1 required positional argument: 'method'`.

**v2 (`api/v2.py:run_doc_method(method, document, kwargs=None)`).**

1. `document` str → `parse_json`; `get_doc(document)`.
2. `ptype = PERMISSION_MAP[request.method]`. `write` untuk dokumen yang belum tersimpan menjadi `create`. Dokumen
   tersimpan memakai `frappe.has_permission(dt, ptype, name, throw=True)` (izin dihitung dari **DB**, bukan dict),
   selain itu `check_permission(ptype)`.
3. `check_if_latest()`. Dict tanpa `modified` → 417 `TimestampMismatchError` [O].
4. `is_whitelisted(fn)`, `is_valid_http_method(fn)`, `get_newargs(fn, kwargs)`, `run_method`,
   `apply_fieldlevel_read_permissions`, lalu `docs.append(doc)` dan `data = hasil`.

Desk memakai v1 (`frappe/request.js:56`: `cmd: "run_doc_method", docs, method, args`) untuk `frm.call()` dan tombol
field Button, serta `run_doc_method` di `render_preview.js`/`upload_first_review.js`.

### 2.7 `frappe.desk.form.save` (aspek API dan izin)

Lifecycle di [lifecycle.md](lifecycle.md) 2.1 dan 2.19. Aspek izin:

- `savedocs` Save/Submit/Update memakai dokumen dari dict klien (izin dari nilai klien, sama dengan
  `frappe.client.save`). `Cancel` memuat ulang dari DB.
- Respons `docs[0]` = `apply_fieldlevel_read_permissions()` lalu `as_dict()` dengan null, ditambah `localname`.
  `docinfo.permissions` = `get_doc_permissions(doc)` setelah simpan.
- [O] `user_limited` insert KT Simple dengan `secret_note:"bocor"` lewat `savedocs`: 200, `secret_note: null`,
  `localname: "new-kt-simple-1"`, `docinfo.permissions` `{"if_owner":{},"has_if_owner_enabled":false,"select":0,
  "read":1,"write":1,"create":1,"delete":1,"submit":0,...,"share":1}`, pesan `Saved`. Karat: 501 `Karat M1: simpan
  KT Simple oleh user selain Administrator (validate_higher_perm_levels)` (S-DOC-02) [K].

### 2.8 Permission tulis

#### 2.8.1 Titik cek per operasi

| Operasi | Titik cek | ptype | Dokumen yang dinilai |
| --- | --- | --- | --- |
| insert | `Document.insert` → `check_permission("create")` | create | Nilai klien setelah `_set_defaults`; `owner` = session user (owner dari klien ditimpa untuk dokumen baru kecuali `keep_user_and_timestamp`) |
| save (update) | `_save` → `check_permission("write")` | write | Nilai di memori (dari klien untuk `client.save`/`savedocs`, DB+data untuk REST) setelah `_restore_masked_fields_from_db` |
| REST update | `update_doc` → `check_permission("write")` sebelum `update` | write | Nilai DB |
| submit / update after submit | `check_docstatus_transition` → `_check_transition_permission("submit")` | submit | Dokumen baru, **lalu** `frappe.has_permission(dt, "submit", doc_before_save, throw=True)` |
| cancel | `_check_transition_permission("cancel")` | cancel | Sama, dua kali |
| delete | `check_permission_and_not_submitted` | delete | Dokumen DB. Administrator di-bypass langsung |
| amend | **tidak ada cek server**. Insert dokumen `amended_from` hanya cek `create` | (create) | `amend` hanya dipakai UI Desk (`grep "amend"` di `model/`, `desk/form/`, `client.py` hanya menemukan `std_rights`) [S] |
| method dokumen REST | `execute_doc_method` | read (GET/QUERY) / write (POST) | Dokumen DB |
| `run_doc_method` v1 | `get_doc(check_permission=True)` / `has_permission(... throw)` | read | DB / dict |
| `run_doc_method` v2 | `PERMISSION_MAP`, `write` → `create` untuk dokumen baru | read/write/create | DB bila tersimpan |
| child (`insert_doc`, `set_value`, `client.delete`) | `parent.save()` / `parent.has_permission("write")` | write | Parent |
| child (REST v1/v2 update, v1 delete) | `check_permission` pada child | write/delete | `has_child_permission` → parent |

`ignore_permissions` tidak bisa dikirim klien. `flags` dibuang REST update dan `bulk_update`, dan `RESERVED_KEYWORDS`
melindungi `flags` di `update`/`get_doc(dict)` [O: PUT `{"flags":{"ignore_permissions":1}}` diabaikan].

#### 2.8.2 `permissions.has_permission(doctype, ptype, doc, user, print_logs=True)` untuk dokumen

1. Administrator → True. `share` + `disable_document_sharing` → False.
2. Child table → `has_child_permission` (2.8.5).
3. Dokumen ada → `get_doc_permissions(doc, user, ptype)`:
   1. `has_controller_permissions` (hook `has_permission` DocType + `*`, urutan terbalik; hanya bisa menolak).
   2. `get_role_permissions(meta, user, is_owner=(doc.owner or "").lower() == user.lower())`:
      - baris DocPerm/Custom DocPerm permlevel 0 milik role user;
      - ptype yang hanya diberikan baris `if_owner` (dan bukan `create`) menjadi `if_owner[ptype] = is_owner`,
        dan `perms[ptype] = 1` hanya untuk `select`/`read`.
   3. Non-submittable → `submit = 0`. Non-`allow_import` → `import = 0`.
   4. `has_if_owner_enabled` → `permissions.update(if_owner)`.
   5. `has_user_permission(doc, user, ptype)` gagal:
      - owner → `permissions = if_owner` dengan `create = 0`;
      - bukan owner → `{}`.
4. `perm` palsu dan log kosong → push `User <b>u</b> does not have access to this document` (+ `: DT - name` bila
   user punya `read` doctype).
5. Tanpa dokumen → `get_role_permissions(meta)`. Gagal → push `User <strong>u</strong> does not have doctype access
   via role permission for document <strong>DT</strong>`. Lebih dulu: `submit` non-submittable → push `Document Type
   is not submittable`, dan `import` serupa.
6. `false_if_not_shared`:
   - hanya `read write share submit email print` + ptype kustom DocType;
   - `email`/`print` dicek sebagai `read`;
   - `create`, `delete`, `cancel`, `amend` **tidak pernah** lewat share.
7. `select` → ulangi sebagai `read`.
8. Dekorator `print_has_permission_check_logs`: hasil palsu, self check, dan `print_logs` → `msgprint("<br>".join(
   logs))` (tanpa `raise_exception`, tanpa `indicator`).

#### 2.8.3 Jalur gagal

Bentuk pesan yang dilihat klien:

- `Document.check_permission(ptype)` gagal → `_handle_permission_failure`:
  - `check_doctype_permission(parenttype or doctype, ptype)` menyimpan `message_log`, mengosongkannya, lalu
    `frappe.has_permission(dt, ptype, throw=True, ignore_share_permissions=True)`;
  - gagal: `disable_traceback`, `message_log` = log doctype-level saja (log doc-level hilang), `error_message = "No
    permission for <DT>"`, 403 tanpa `exception`;
  - lolos: `message_log` dipulihkan (log doc-level tetap), lalu `raise_no_permission_to` dengan `error_message =
    "You need the '<ptype>' permission on <strong><DT></strong> <name or ''> to perform this action."` (child memakai
    parent/parenttype), 403 dengan traceback.
- `frappe.has_permission(..., throw=True)` gagal → `check_doctype_permission` bila ada dokumen, lalu `error_message
  = "No permission for <DT> <name>"`.

Contoh yang diverifikasi [O]:

| Kasus | Status | `_server_messages[0].message` | `_error_message` | Traceback |
| --- | --- | --- | --- | --- |
| user_limited insert KT Series (Custom DocPerm read saja) | 403 | `User <strong>user_limited@example.com</strong> does not have doctype access via role permission for document <strong>KT Series</strong>` | `No permission for KT Series` | tidak |
| user_limited PUT/DELETE KT Owned milik Administrator (`if_owner`) | 403 | `... does not have doctype access via role permission for document <strong>KT Owned</strong>` | `No permission for KT Owned` | tidak |
| user_perm insert KT Simple (User Permission, `name` None) | 403 | `Not allowed for KT Simple: None` | `You need the 'create' permission on <strong>KT Simple</strong>  to perform this action.` | ya |
| user_perm insert KT Parent `simple=kt-simple-seed-2` | 403 | `You are not allowed to access this KT Parent record because it is linked to KT Simple 'kt-simple-seed-2' in field KT Simple` | `You need the 'create' permission on <strong>KT Parent</strong>  to perform this action.` | ya |
| user_perm PUT KTP `simple=kt-simple-seed-2` | 403 | sama | `You need the 'write' permission on <strong>KT Parent</strong> KTP-00014 to perform this action.` | ya |
| user_limited submit KT Simple (`frappe.client.submit`, v2 `/method/submit`) | 403 | `Document Type is not submittable` | `No permission for KT Simple` | tidak |
| Guest POST KT Public (Guest read) / KT Simple | 403 | `User <strong>Guest</strong> does not have doctype access via role permission for document <strong>KT Public</strong>` | `No permission for KT Public` | tidak (Guest bukan System User) |
| user_limited `client.delete`/DELETE KT Child yang tidak ada | 403 | `Please specify a valid parent DocType for <strong>KT Child</strong>` | `No permission for KT Child` | tidak |

Respons Guest 403 juga membawa `WWW-Authenticate: Bearer resource_metadata=...` dan cookie Guest (`sid=Guest`,
`system_user=no`, `full_name=Guest`, `user_id=Guest`, `user_lang=en`) [O]. Keduanya sudah ditangani M2.

#### 2.8.4 User Permission pada create/write (`has_user_permission`)

- `strict = apply_strict_user_permissions` (bukan Single). Strict dimatikan untuk `__islocal` + `read`/`write` bila
  nama kosong atau belum ada di DB. Fixture: 0, jadi cabang ini hanya bisa diuji unit.
- Step 1, dokumen sendiri (`doctype in user_permissions`, `allowed_docs` tidak kosong):
  - tree + `create` → parent (`nsm_parent_field`) atau ancestor yang diizinkan dan tidak `hide_descendants`.
    Fixture KT Tree: KT User hanya `read`, jadi cabang ini hanya bisa diuji unit;
  - selain itu `not docname or str(docname) not in allowed_docs` → tolak dengan push `Not allowed for {dt}:
    {docname}`. Insert tanpa nama selalu ditolak, karena nama belum diset saat `check_permission("create")`. v2
    `name` eksplisit yang diizinkan lolos ke tahap berikutnya [S].
- Step 2, setiap Link field (parent lalu semua child, `include_computed=True`):
  - dilewati bila `ignore_user_permissions`, bila nilai kosong dan tidak strict, atau bila `options` tidak di
    `user_permissions`;
  - `allowed_docs` dihitung untuk `doctype` **dokumen utama** (`applicable_for`);
  - pesan child: `... in row {idx}, field {label}`.
- Gagal dan user adalah owner → `if_owner` perms tanpa `create`, jadi create selalu gagal [S].

#### 2.8.5 Child (`has_child_permission`)

- `child_doc` str → `db.get_value(child, name, (parent, parenttype, parentfield))`.
- Tanpa `parent_doctype` → push `Please specify a valid parent DocType for <b>X</b>`, False. Itu pesan 403 untuk
  child tidak ada di atas.
- Parent tidak sah atau `parentfield` tidak sah → pesan masing-masing.
- Permlevel field Table > 0 di luar `parent_meta.get_permlevel_access(ptype)` → `Insufficient Permission Level
  for <b>P</b>`.
- Lalu `has_permission(parent_doctype, ptype, doc=parent_doc or parent)`.

#### 2.8.6 Permlevel dan mask di jalur tulis (FR-DOC-4, S-DOC-02)

Langkah persis ada di [validation.md](validation.md) 2.13. Bukti tambahan riset ini [O]:

- KT Simple `secret_note` (permlevel 1, KT User hanya read):
  - insert user_limited (v1, v2, `savedocs`) → `NULL` di DB;
  - PUT/PATCH dengan `secret_note` → tetap nilai DB (`asli`);
  - Version hanya mencatat `qty`.
- KT Types (KT User read saja; `frappe.share.add` write ke user_limited dipakai sebagai jalan masuk):
  - PUT `{"masked_note":"XXXXXXXX","hidden_amount":5,"count":2}` → DB `masked_note` tetap `rahasia-asli`,
    `hidden_amount` tetap 99 (permlevel 2), `count` 2;
  - PATCH `{"masked_note":"nilai-baru"}` → tetap `rahasia-asli`. Mask selalu dipulihkan dari DB, apa pun nilai
    klien;
  - `client.set_value hidden_amount=7` → tetap 99.
- Respons user_limited untuk KT Types: `masked_note: "XXXXXXXX"`, `hidden_amount: 0.0` (field yang di-`delattr`
  menjadi 0 karena koersi numerik `as_dict`).

`mask_readonly` di `reset_values_if_no_permlevel_access` hanya diisi `get_masked_fields()` (salinan df dengan
`mask_readonly = 1`). `validate_higher_perm_levels` tidak meneruskan `mask_fields`, jadi cabang itu tidak terjangkau
dari jalur ini [S].

#### 2.8.7 `copy_with_fieldlevel_read_permissions` (respons insert/update/set_value/save/submit/cancel)

- Administrator, atau `_has_fieldlevel_read_restrictions()` palsu → `self`.
- `_has_fieldlevel_read_restrictions()` benar bila salah satu:
  - `meta.get_masked_fields()` ada;
  - child punya field ber-mask untuk `parenttype`;
  - permlevel field parent/child di luar `get_permlevel_access("read")`.
- Restriksi ada → `get_doc(deepcopy(self.as_dict()))` lalu `apply_fieldlevel_read_permissions()`. Dokumen asli tetap
  utuh untuk callback after-commit.

Untuk fixture: user_limited/user_perm di KT Simple tidak terkena restriksi (permlevel 1 terbaca). KT Types terkena
(permlevel 2 dan mask).

### 2.9 Efek samping DB dan Redis per endpoint

| Endpoint | Tabel yang berubah [O] | Redis/after-commit [S] |
| --- | --- | --- |
| create (v1, v2, `client.insert`, `insert_many`, `savedocs` baru) | `tab<DT>` (+ child); `tabSeries` untuk naming seri; **tanpa** `tabVersion` (kecuali amend, [lifecycle.md](lifecycle.md)) | `doc_update`/`list_update` setelah commit (S-DOC-09, M4) |
| update (v1, v2, `client.save`, `set_value`, `bulk_update`) | `tab<DT>` (+ child, delete `NOT IN`); `tabVersion` bila `track_changes` dan ada perubahan (KT Simple, KT Parent, KT Submittable) | `document_cache::<dt>::<name>` dihapus (sekarang dan setelah commit/rollback); realtime |
| submit/cancel (`client`, `run_method`, `run_doc_method`, method v2) | `docstatus`, `modified`; `tabVersion` `["docstatus",0,1]` | realtime |
| delete (v1, v2, `client.delete`) | `tab<DT>`, `tabDeleted Document` (`data` `as_json` indent 1), `tabComment` `comment_type=Deleted` (`reference_name` NULL, `content` NULL); `tabSeries` revert bila nomor terakhir; job `delete_dynamic_links` setelah commit menghapus `tabVersion`, `tabComment`, `tabDocShare`, `tabToDo` dokumen itu (diverifikasi: 0 baris tersisa 5 detik setelah delete) | enqueue RQ |
| child via `client.delete`/`insert`/`set_value` | `tab<Child>`, `modified` parent; Version parent `removed`/`added`/`row_changed` | |
| CSRF `/desk` | `tabSessions.sessiondata` + hash Redis `session` (`csrf_token`), `tabUser.last_active` | |
| `frappe.share.add` (hanya alat riset) | `tabDocShare`, `tabComment` `Shared` (`Administrator shared this document with User Terbatas`) | `docinfo_update` |

Yang **tidak** berubah oleh CRUD lewat API [O]:

- `tabActivity Log`: hanya login/logout yang menulis di jendela riset;
- `tabToDo` (0 baris baru);
- `_assign`, `_user_tags`, `_comments`, `_liked_by`: body PUT berisi key ini tidak menulis kolomnya karena bukan
  `meta.get_valid_columns()`. Respons tetap memuat `_user_tags` dan `_liked_by` dari body karena `as_dict`
  menyertakan key privat yang truthy.

Redis milik oracle untuk `masked_fields::<dt>::<parenttype>::<user>` adalah cache; Karat sudah per request (M2).

### 2.10 Administrator dan user terbatas

| Aspek | Administrator | user_limited (KT User) | user_perm (KT User + User Permission) | Guest |
| --- | --- | --- | --- | --- |
| `has_permission` | Selalu True | DocPerm nyata | + User Permission | Role Guest |
| create KT Simple | 200 | 200, `secret_note` di-reset | 403 `Not allowed for KT Simple: None` | 403 |
| create KT Series | 200 | 403 (Custom DocPerm) | 403 | 403 |
| write KT Owned milik orang lain | 200 | 403, kecuali di-share write (200 [O]) | 403 | 403 |
| delete milik orang lain | 202 | KT Simple 202 (delete=1); KT Owned 403 | sama | 403 |
| submit non-submittable | **200, `docstatus=1` tersimpan** (bug) | 403 `Document Type is not submittable` | sama | 403 |
| `validate_higher_perm_levels`, restore mask | Dilewati | Aktif | Aktif | (tidak sampai) |
| Traceback di error | Ya (System User) | Ya | Ya | Tidak |
| CSRF | Hanya setelah `/desk` | Sama | Sama | Tidak ada token |

## 3. Contoh nyata dari oracle

Semua dari 8 Des 2026 09:22-09:35 WIB. Header bersama: `-H 'Host: oracle.localhost' -H 'Accept: application/json'`.
Administrator memakai cookie (`sid=<SID>`, sesi tanpa `/desk`, jadi tanpa token CSRF). User terbatas memakai
`Authorization: token <api_key>:<api_secret>` dari CLAUDE.md, disamarkan `<LIM>`/`<PRM>`. `exc` disingkat `<EXC>`,
traceback v2 `<TRACEBACK>`. Semua dokumen riset sudah dihapus; nama dicatat agar bisa dicocokkan dengan `tabDeleted
Document`.

### 3.1 v1 create, nama, dan body

```text
$ curl -X POST .../api/resource/KT%20Simple -b sid=<SID> -H 'Content-Type: application/json' \
    -d '{"title":"research-wa-v1-1","qty":3,"rate":2.5,"doctype":"ignored"}'
200 {"data":{"name":"90nbg0rlro","owner":"Administrator","creation":"2026-12-08 09:22:58.387605",
     "modified":"2026-12-08 09:22:58.387605","modified_by":"Administrator","docstatus":0,"idx":0,
     "title":"research-wa-v1-1","qty":3,"rate":2.5,"amount":0.0,"status":"Open","doctype":"KT Simple"}}
$ ... -d '{"title":"research-wa-v1-2","name":"research-wa-v1-named"}'      # v1: name dibuang
200 {"data":{"name":"92cdc8qt74",...}}
$ ... --data-urlencode 'data={"title":"research-wa-v1-3","qty":"7"}'         # form data=
200 {"data":{"name":"94knj331io",...,"qty":7,...}}
$ ... --data-urlencode 'title=research-wa-v1-4' --data-urlencode 'qty=8'     # form biasa
200 {"data":{"name":"94knntmhev",...,"qty":8,...}}
$ ... -H 'Content-Type: application/json' -d '[{"title":"research-wa-v1-5"}]'
500 {"exception":"TypeError: pop expected at most 1 argument, got 2","exc_type":"TypeError","exc":"<EXC>"}
$ ... -H 'Content-Type: application/json' -d ''
417 {"exception":"frappe.exceptions.MandatoryError: [KT Simple, 94l4m3dc75]: title","exc_type":"MandatoryError",
     "exc":"<EXC>","_server_messages":"[\"{\\\"message\\\":\\\"Error: Value missing for KT Simple: Title\\\",
     \\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\"}\"]"}
$ ... -H 'Content-Type: application/json' -d '{bad'
417 {"exc_type":"DataError","_server_messages":"[...\"Invalid request body\"...\"indicator\":\"red\",
     \"raise_exception\":1,\"__frappe_exc_id\":\"...\"]"}
$ ... -d '{"title":"research-wa-asdict","as_dict":1}'
500 {"exception":"TypeError: 'NoneType' object is not callable","exc_type":"TypeError","exc":"<EXC>"}
```

### 3.2 v2 create, update, dan error

```text
$ curl -X POST .../api/v2/document/KT%20Simple -b sid=<SID> -H 'Content-Type: application/json' \
    -d '{"title":"research-wa-v2-2","name":"research-wa-v2-named"}'
200 {"data":{"name":"research-wa-v2-named","owner":"Administrator",...,"title":"research-wa-v2-2","qty":0,
     "rate":0.0,"amount":0.0,"status":"Open","posting_date":null,"user":null,"notes":null,"secret_note":null,
     "doctype":"KT Simple"}}
$ ... -d '[{"title":"research-wa-v2-4"}]'
417 {"errors":[{"type":"MandatoryError","exception":"<TRACEBACK>","message":"Error: Value missing for KT Simple:
     Title","as_table":false,"title":"Message"}]}
$ ... -d '{"title":"research-wa-v2-5","user":"nobody@example.com"}'
417 {"errors":[{"type":"LinkValidationError","exception":"<TRACEBACK>","message":"Could not find User:
     nobody@example.com","as_table":false,"title":"Message","indicator":"red"}]}
$ curl -X PATCH .../api/v2/document/KT%20Simple/92b2ffnfc0 -d '{"qty":11,"status":"Closed"}'
200 {"data":{"name":"92b2ffnfc0",...,"modified":"2026-12-08 09:23:40.599776",...,"qty":11,...,"status":"Closed",...}}
$ curl -X PATCH .../api/v2/document/KT%20Simple/92b2ffnfc0 -d '{"status":"Bogus"}'
417 {"errors":[{"type":"ValidationError","exception":"<TRACEBACK>","message":" Status cannot be \"Bogus\". It should
     be one of \"Open\", \"Closed\"","as_table":false,"title":"Message","indicator":"red"}]}
$ curl -X PATCH .../api/v2/document/KT%20Simple/research-wa-none -H 'Authorization: token <LIM>' -d '{"qty":1}'
404 {"errors":[{"type":"DoesNotExistError","message":"KT Simple research-wa-none not found","as_table":false,
     "title":"Message","indicator":"red"}]}

mariadb> select docname,data from tabVersion where docname in ('90nbg0rlro','92b2ffnfc0');
90nbg0rlro  {"added":[],"changed":[["qty","3","5"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}
92b2ffnfc0  {"added":[],"changed":[["qty","4","11"],["status","Open","Closed"]],...}
```

### 3.3 v1 update dan delete

```text
$ curl -X PUT .../api/resource/KT%20Simple/90nbg0rlro -d '{"qty":5,"flags":{"ignore_permissions":1},"doctype":"KT Parent","name":"zzz"}'
404 {"exc_type":"DoesNotExistError","_server_messages":"[...\"KT Simple zzz not found\"...]"}
$ ... -d '{"qty":6,"modified":"2020-01-01 00:00:00"}'
417 {"exception":"frappe.exceptions.TimestampMismatchError: Error: 90nbg0rlro (KT Simple) has been modified after you
     have opened it. Please refresh to get the latest document.",...}
$ ... -d '{"qty":5,"flags":{"ignore_permissions":1},"doctype":"KT Parent"}'
200 {"data":{"name":"90nbg0rlro",...,"modified":"2026-12-08 09:23:40.571690",...,"qty":5,...,"doctype":"KT Simple"}}
$ ... -d '{"_user_tags":",research","_assign":"[\"user_limited@example.com\"]","_liked_by":"[\"x\"]","qty":6}'
200 {"data":{...,"qty":6,...,"doctype":"KT Simple","_user_tags":",research","_liked_by":"[\"x\"]"}}
mariadb> select _user_tags,_assign,_liked_by from `tabKT Simple` where name='90nbg0rlro';  -> NULL NULL NULL

$ curl -X DELETE .../api/resource/KT%20Simple/92cdc8qt74 -i
HTTP/1.1 202 ACCEPTED ... {"data":"ok"}
$ curl -X DELETE .../api/resource/KT%20Simple/research-wa-none -H 'Authorization: token <LIM>'
404 {"exc_type":"DoesNotExistError"}
$ curl -X DELETE .../api/v2/document/KT%20Simple/research-wa-none -H 'Authorization: token <LIM>'
404 {"errors":[{"type":"DoesNotExistError"}]}
$ curl -X DELETE .../api/resource/KT%20Simple/research-wa-none            # Guest
403 {"exc_type":"PermissionError","_server_messages":"[...User <strong>Guest</strong> does not have doctype access
     via role permission for document <strong>KT Simple</strong>...]","_error_message":"No permission for KT Simple"}
mariadb> select name,deleted_doctype,deleted_name,owner from `tabDeleted Document` where deleted_name='92cdc8qt74';
a9hqfflnue  KT Simple  92cdc8qt74  Administrator
mariadb> select comment_type,reference_doctype,reference_name,content from tabComment where name='a9hccbsb25';
Deleted  KT Simple  NULL  NULL
```

### 3.4 Permission tulis user terbatas

```text
$ curl -X POST .../api/resource/KT%20Simple -H 'Authorization: token <LIM>' -d '{"title":"research-wa-lim-1","secret_note":"bocor","qty":1}'
200 {"data":{"name":"9kcddafmie","owner":"user_limited@example.com",...,"modified_by":"user_limited@example.com",
     ...,"title":"research-wa-lim-1","qty":1,"rate":0.0,"amount":0.0,"status":"Open","doctype":"KT Simple"}}
mariadb> select secret_note from `tabKT Simple` where name='9kcddafmie';   -> NULL

# 94knj331io: secret_note 'asli' (diset Administrator)
$ curl -X PUT .../api/resource/KT%20Simple/94knj331io -H 'Authorization: token <LIM>' -d '{"secret_note":"diubah","qty":70}'
200 {"data":{...,"modified_by":"user_limited@example.com",...,"qty":70,...,"secret_note":"asli","doctype":"KT Simple"}}
mariadb> select data from tabVersion where docname='94knj331io' order by creation;
{"added":[],"changed":[["secret_note",null,"asli"]],...}        # oleh Administrator
{"added":[],"changed":[["qty","7","70"]],...}                   # user_limited: secret_note tidak tercatat

$ curl -X POST .../api/resource/KT%20Series -H 'Authorization: token <LIM>' -d '{"title":"research-wa-lim-ser"}'
403 {"exc_type":"PermissionError","_server_messages":"[\"{\\\"message\\\":\\\"User <strong>user_limited@example.com
     </strong> does not have doctype access via role permission for document <strong>KT Series</strong>\\\",
     \\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\"}\"]","_error_message":"No permission for KT Series"}
$ (v2 sama) 403 {"errors":[{"type":"PermissionError","message":"User <strong>user_limited@example.com</strong> does
     not have doctype access via role permission for document <strong>KT Series</strong>","as_table":false,
     "title":"Message"}]}

$ curl -X POST .../api/resource/KT%20Simple -H 'Authorization: token <PRM>' -d '{"title":"research-wa-perm-1"}'
403 {"exception":"frappe.exceptions.PermissionError","exc_type":"PermissionError","exc":"<EXC>",
     "_server_messages":"[\"{\\\"message\\\":\\\"Not allowed for KT Simple: None\\\",\\\"as_table\\\":false,
     \\\"title\\\":\\\"Message\\\"}\"]","_error_message":"You need the 'create' permission on <strong>KT Simple</strong>
       to perform this action."}
$ curl -X PUT .../api/resource/KT%20Parent/KTP-00014 -H 'Authorization: token <PRM>' -d '{"simple":"kt-simple-seed-3"}'
200 {"data":{"name":"KTP-00014",...,"modified_by":"user_perm@example.com",...,"simple":"kt-simple-seed-3",...}}

# KT Owned (if_owner): 9rnmu5ga89 milik Administrator
$ curl -X PUT .../api/resource/KT%20Owned/9rnmu5ga89 -H 'Authorization: token <LIM>' -d '{"qty":1}'
403 {"exc_type":"PermissionError",...document <strong>KT Owned</strong>...,"_error_message":"No permission for KT Owned"}
$ curl -X POST .../api/method/frappe.share.add -b sid=<SID> -d '{"doctype":"KT Owned","name":"9rnmu5ga89",
    "user":"user_limited@example.com","read":1,"write":1}'                  # DocShare a0skjck8mi
$ (PUT yang sama) 200 {"data":{...,"modified_by":"user_limited@example.com",...,"qty":5,...}}
$ curl -X DELETE .../api/resource/KT%20Owned/9rnmu5ga89 -H 'Authorization: token <LIM>'
403 (delete tidak bisa di-share)

# owner palsu ke eg90tk8ssl (milik Administrator)
$ curl -X PUT .../api/resource/KT%20Owned/eg90tk8ssl -H 'Authorization: token <LIM>' -d '{"qty":9,"owner":"user_limited@example.com"}'
403 PermissionError (cek write pada nilai DB sebelum update)
$ curl -X POST .../api/method/frappe.client.save -H 'Authorization: token <LIM>' \
    -d '{"doc":{"doctype":"KT Owned","name":"eg90tk8ssl",...,"owner":"user_limited@example.com",
         "creation":"2026-12-08 09:32:20.157726","modified":"2026-12-08 09:32:20.157726"}}'
417 {"exception":"frappe.exceptions.CannotChangeConstantError: Value cannot be changed for <strong>Created By</strong>",...}
```

### 3.5 Mask dan permlevel 2 (KT Types, di-share write ke user_limited)

```text
$ curl .../api/resource/KT%20Types/research-wa-types-1 -H 'Authorization: token <LIM>'
200 {"data":{...,"count":1,...,"rating":0.0,"hidden_amount":0.0,"masked_note":"XXXXXXXX","doctype":"KT Types","tags":[]}}
$ curl -X PUT ... -d '{"masked_note":"XXXXXXXX","hidden_amount":5,"count":2}'
200 {"data":{...,"count":2,...,"rating":0,"hidden_amount":0.0,"masked_note":"XXXXXXXX",...}}
$ curl -X PATCH .../api/v2/document/KT%20Types/research-wa-types-1 -d '{"masked_note":"nilai-baru","count":3}'
200 {"data":{...,"count":3,...,"password":null,"hidden_amount":0.0,"masked_note":"XXXXXXXX","doctype":"KT Types","tags":[]}}
mariadb> select count,hidden_amount,masked_note,modified_by from `tabKT Types` where name='research-wa-types-1';
3  99.000000000  rahasia-asli  user_limited@example.com
```

### 3.6 Method dokumen dan GET yang di-rollback

```text
$ curl -X POST .../api/resource/KT%20Submittable/KTS-00009 -d '{"run_method":"submit"}'
200 {"data":{"name":"KTS-00009",...,"modified":"2026-12-08 09:26:34.997600",...,"docstatus":1,...,"doctype":"KT Submittable"}}
$ curl '.../api/resource/KT%20Submittable/KTS-00011?run_method=submit'
200 {"data":{"name":"KTS-00011",...,"docstatus":1,...}}
mariadb> select name,docstatus from `tabKT Submittable` where name in ('KTS-00009','KTS-00011');
KTS-00009 1   KTS-00011 0          # GET di-rollback
$ curl -X POST .../api/v2/document/KT%20Submittable/KTS-00010/method/submit
200 {"docs":[{"name":"KTS-00010",...,"docstatus":1,...,"amended_from":null,"doctype":"KT Submittable"}],
     "data":{"name":"KTS-00010",...,"docstatus":1,...,"doctype":"KT Submittable"}}
$ curl .../api/v2/document/KT%20Submittable/KTS-00009/method/cancel            # GET
200 {"docs":[{...,"docstatus":2,...}],"data":{...,"docstatus":2,...}}         # DB tetap docstatus 1
$ curl -X POST .../api/v2/document/KT%20Simple/90nbg0rlro/method/submit -H 'Authorization: token <LIM>'
403 {"errors":[{"type":"PermissionError","message":"Document Type is not submittable","as_table":false,"title":"Message"}]}

$ curl -X POST .../api/method/run_doc_method -d '{"dt":"KT Submittable","dn":"KTS-00011","method":"submit"}'
200 {"docs":[{"name":"KTS-00011",...,"docstatus":1,...}],"message":{"name":"KTS-00011",...,"docstatus":1,...}}
$ curl -X POST .../api/method/run_doc_method -H 'Authorization: token <LIM>'
500 {"exception":"TypeError: run_doc_method() missing 1 required positional argument: 'method'",...}
# Karat [K]: 403 "<p>You are not permitted to access this resource. Login to access</p><div>Function
#   <strong>frappe.handler.run_doc_method</strong> is not whitelisted.</div>"
$ curl -X POST .../api/v2/method/run_doc_method -d '{"method":"submit","document":{"doctype":"KT Submittable","name":"KTS-00011"}}'
417 {"errors":[{"type":"TimestampMismatchError",...,"message":"Error: KTS-00011 (KT Submittable) has been modified
     after you have opened it. Please refresh to get the latest document.",...}]}
```

### 3.7 `frappe.client`

```text
$ POST /api/method/frappe.client.insert {"doc":{"doctype":"KT Simple","title":"research-wa-ci-1","qty":2}}
200 {"message":{"name":"afc66v8gqj",...,"qty":2,"rate":0.0,"amount":0.0,"status":"Open","posting_date":null,
     "user":null,"notes":null,"secret_note":null,"doctype":"KT Simple"}}
$ GET /api/method/frappe.client.insert?doc=%7B%7D
403 {"exception":"frappe.exceptions.PermissionError: Not permitted",...,"_server_messages":"[...\"Not permitted\"...]"}
$ POST frappe.client.insert {}                       -> 500 TypeError: 'NoneType' object is not iterable
$ POST frappe.client.insert {"doc":[1]}              -> 417 FrappeTypeError: Argument 'doc' in 'frappe.client.insert'
                                                        should be of type 'str | dict[str, typing.Any] | None' but got 'list' instead.
$ POST frappe.client.insert {"doc":{"title":"x"}}    -> 500 ValueError: "doctype" is a required key
$ POST frappe.client.insert {"doc":{"doctype":"KT Child","parenttype":"KT Parent","parent":"KTP-00014",
       "parentfield":"items","item":"b","qty":2}}
200 {"message":{"name":"KTP-00014",...,"doctype":"KT Parent","items":[{...,"idx":1,...},{"name":"aig4agno0h",...,
     "idx":2,"item":"b","qty":2.0,...,"doctype":"KT Child","__unsaved":1}]}}
$ POST frappe.client.insert_many {"docs":[{...research-wa-cim-1},{...research-wa-cim-2}]}
200 {"message":["afdkil7d7l","afdhjvssfe"]}
$ POST frappe.client.insert_many 201 dokumen        -> 417 "Only 200 inserts allowed in one request"
$ POST frappe.client.insert_many [valid, tanpa title] -> 417 MandatoryError; count(*) dokumen pertama = 0

$ POST frappe.client.set_value {"doctype":"KT Simple","name":"afc66v8gqj","fieldname":"qty","value":0}
200 {"message":{...,"qty":0,...}}      Version: ["qty","9",""]
$ POST frappe.client.set_value {..."fieldname":"owner","value":"x"}     -> 417 "Cannot edit standard fields"
$ POST frappe.client.set_value {"doctype":"KT Child","name":"research-wa-none",...}
500 {"exception":"AttributeError: 'NoneType' object has no attribute 'parenttype'",...}
$ POST frappe.client.save {"doc":{"doctype":"KT Simple","name":"afc4el99if","title":"research-wa-ci-2","qty":5,
       "modified":"<DB>","creation":"<DB>","owner":"Administrator"}}
200 {"message":{...,"qty":5,"rate":0.0,"amount":0.0,"status":null,...}}
mariadb> status NULL; Version {"changed":[["qty",0,"5"],["rate",0.0,null],["amount",0.0,null],["status","Open",null]],...}
$ POST frappe.client.submit {"doc":{"doctype":"KT Simple","name":"aojh0ctf3n",<modified/creation/owner benar>}}
200 (Administrator) {"message":{...,"docstatus":1,...}}  -> tabKT Simple.docstatus = 1
403 (user_limited)  "Document Type is not submittable", _error_message "No permission for KT Simple"
$ POST frappe.client.cancel {"doctype":"KT Submittable","name":"KTS-00008"}      -> 200 docstatus 2
$ (ulang)  417 {"exception":"frappe.exceptions.ValidationError: Cannot edit cancelled document","exc_type":
           "ValidationError","exc":"<EXC>"}
$ POST frappe.client.delete {"doctype":"KT Simple","name":"afd2hhopav"}          -> 200 {}
$ DELETE /api/method/frappe.client.delete?doctype=KT%20Simple&name=afdhjvssfe   -> 200 {}
$ POST frappe.client.delete {"doctype":"KT Child","name":"aig4agno0h"}           -> 200 {}
mariadb> Version KTP-00014 {"removed":[["items",{...,"name":"aig4agno0h",...}]],...}
$ POST frappe.client.bulk_update docs=[{"docname":"afc66v8gqj","qty":21,"flags":{"x":1}},
       {"docname":"research-wa-none","qty":1},{"docname":"afc4el99if","status":"Bogus"}]   (semua doctype KT Simple)
200 {"message":{"failed_docs":[{"doc":{"doctype":"KT Simple","docname":"research-wa-none","qty":1},
     "exc":"<traceback; baris akhir: frappe.exceptions.DoesNotExistError: KT Simple research-wa-none not found>"},
     {"doc":{...,"status":"Bogus"},"exc":"<traceback; ... ValidationError:  Status cannot be \"Bogus\"...>"}]},
     "_server_messages":"[<not found>, <Status cannot be>]"}
$ POST frappe.client.bulk_update {"docs":[...]} (JSON list)
417 FrappeTypeError: Argument 'docs' in 'frappe.client.bulk_update' should be of type 'str' but got 'list' instead.
$ POST frappe.client.rename_doc {"doctype":"KT Simple","old_name":"afc66v8gqj","new_name":"research-wa-renamed"}
417 "KT Simple not allowed to be renamed"
```

### 3.8 CSRF (`user_perm`, cookie)

Lihat tabel 2.2. Perintahnya:

```text
POST /api/method/login {"usr":"user_perm@example.com","pwd":"Karat#Test1"}    -> 200
POST /api/resource/KT Owned {"title":"research-wa-csrf-1"}                      -> 200 bi2rcvpib5
GET  /desk                                                                      -> 200, csrf_token 56 hex
POST /api/resource/KT Owned (tanpa token)                                       -> 400 CSRFTokenError
```

### 3.9 Karat saat ini [K]

| Request | Karat | Oracle |
| --- | --- | --- |
| v1 POST KT Simple (user_limited) | 501 `Karat M1: endpoint tulis V1Create` (S-HTTP-16) | 200 |
| v2 DELETE | 501 `Karat M1: endpoint tulis V2Delete` | 202 / 404 |
| `frappe.client.insert` | 501 `Karat M1: method frappe.client.insert` (S-HTTP-02) | 200 |
| `run_doc_method` tanpa argumen | **403 not whitelisted** (tidak terdaftar sebagai stub) | 500 `TypeError` |
| `savedocs` user_limited | 501 `validate_higher_perm_levels` (S-DOC-02) | 200 |
| v1 POST `run_method=submit` | 501 `execute_doc_method submit` (S-HTTP-17) | 200 |

## 4. Kebutuhan M3

### 4.1 Wajib nyata

1. **REST v1 tulis** (FR-API-1): `create_doc`, `update_doc`, `delete_doc` dengan `get_request_form_data` persis
   (butuh body mentah), `new_doc(**data)` dengan kwargs `parent_doc`/`parentfield`/`as_dict`, `RESERVED_KEYWORDS`,
   child `update_doc` yang menyimpan ulang parent, `copy_with_fieldlevel_read_permissions`, dan 202 `"ok"`.
   `execute_doc_method` untuk method `Document` yang di-whitelist: `submit`, `cancel`, `discard` (izin GET/POST/QUERY
   dan `run_method(**form_dict)`).
2. **REST v2 tulis** (FR-API-2): `create_doc` (`name_set`), `update_doc` (PATCH/PUT), `delete_doc` lewat
   `client.delete_doc`, `execute_doc_method` (`PERMISSION_MAP`, `docs` + `data`), dan `run_doc_method`.
3. **`frappe.client` tulis**: `insert`, `insert_many`, `save`, `set_value`, `submit`, `cancel`, `delete`,
   `bulk_update`, termasuk semua quirk di bagian 0 butir 10 dan validasi tipe pydantic. Registry M2 sudah punya
   `ParamType::Union`.
4. **`/api/method/run_doc_method` v1**: terdaftar di `globals()` handler, tanpa cek whitelist dan metode HTTP,
   dengan cabang `dt/dn` dan `docs`, binding argumen dari signature, dan `as_csv` (cukup D-4 sempit karena tidak
   dipakai method `Document`). Ini menutup divergensi butir 0.9.
5. **Permission tulis** (FR-PERM tulis): semua titik di 2.8.1, termasuk:
   - cek ganda REST update dan cek ganda transisi;
   - `has_user_permission` untuk `create` (tree/strict cukup diuji unit);
   - share hanya untuk `read/write/share/submit/email/print`;
   - pesan dan `disable_traceback` 2.8.3;
   - `validate_higher_perm_levels`, `reset_values_if_no_permlevel_access` (parent, child lama),
     `_restore_masked_fields_from_db`, dan `copy_with_fieldlevel_read_permissions`.

   Sebagian besar `karat-perm` sudah nyata sejak M2 (`check_permission`, `has_permission` dengan dokumen,
   `check_doctype_permission`, `has_child_permission`, `doc_permlevel_access`, `masked_fields`,
   `apply_fieldlevel_read_permissions`).
6. **Commit/rollback per request**: sudah benar di pipeline. M3 menambah antrean after-commit/after-rollback
   ([lifecycle.md](lifecycle.md) 4.1 butir 8) dan menjaga agar GET/QUERY yang menjalankan method tulis tidak punya
   efek di luar transaksi: realtime dan job hanya diantrekan untuk dikirim setelah commit, lalu dibuang saat
   rollback.
7. **Gerbang controller**: endpoint tulis memakai gerbang S-DOC-01 yang sama dengan `savedocs`. DocType dengan
   controller Python yang belum di-port dijawab D-4, sesuai ADR strategi controller.

Stub yang terhapus (seluruh baris, atau porsi topik ini):

| Stub | Porsi topik ini | Sisa |
| --- | --- | --- |
| S-HTTP-16 | Seluruh baris (v1 POST/PUT/DELETE, v2 POST/PATCH/PUT/DELETE) | Tidak ada |
| S-HTTP-17 | `execute_doc_method` dan `run_doc_method` v2 untuk `submit/cancel/discard`; atribut instance bukan teks (angka/tanggal truthy) menjadi `is_whitelisted` nyata | `rename` (M6/M7, butuh `rename_doc`), `add_comment` (M4, controller Comment), method controller (M6). Baris tetap dengan milestone M4/M6 |
| S-DOC-02 | Bagian simpan: `validate_higher_perm_levels`/`_restore_masked_fields_from_db` | Bagian template (`:doctype`, default list), lihat [validation.md](validation.md) W4 |
| S-DOC-11 | Bergantung pada endpoint ini untuk Submit/Update/Cancel ([lifecycle.md](lifecycle.md)) | |
| S-HTTP-02 | `frappe.client.{insert, insert_many, save, set_value, submit, cancel, delete, bulk_update}` keluar dari jalur D-4 | `rename_doc`, `attach_file` tetap D-4 lewat jalur ini, dengan cek Guest/metode nyata |

### 4.2 Boleh ditunda

| Butir | Milestone | Alasan |
| --- | --- | --- |
| `frappe.client.rename_doc` dan `Document.rename` | M6 (atau M7) | Bukan bagian FR-DOC-1. Fixture `allow_rename=0` di semua DocType KT, jadi difftest hanya bisa jalur error. Tetap D-4 lewat S-HTTP-02 (cek Guest/metode nyata); tidak perlu baris stub baru |
| `frappe.client.attach_file` | M4 (FR-API-7, controller File) | Butuh File dan penyimpanan berkas |
| `Document.add_comment` (method dokumen) | M4 (FR-DESK-7, controller Comment) | |
| `frappe.share.add`/`set_permission` (tulis DocShare) | M4/M5, kecuali dipilih untuk fixture (bagian 4.3) | SPEC FR-PERM-4 hanya menuntut evaluasi share; tulis DocShare adalah fitur Desk |
| `run_doc_method` `as_csv` | M6 | Hanya relevan untuk method controller |
| Notifikasi `doc_update`/`list_update` | M4 (S-DOC-09) | Diantrekan saja di M3 |
| `log_api_requests` (API Request Log, deferred insert) | M5 (S-HTTP-08) | Fixture 0 |
| CSRF non-Administrator **dengan token** di difftest | M4 | `/desk` non-Administrator D-4 (S-BOOT-01) |

### 4.3 Menutup G9 dan kebutuhan fixture

- **CSRF di M3**:
  1. `write/csrf_user_cookie` (milestone M3): user_limited login cookie lewat `as:`, lalu POST/PUT/DELETE tanpa
     token lolos di kedua sisi, karena sesi belum punya token. Skenario ini membuktikan cabang "token kosong" untuk
     non-Administrator.
  2. Uji integrasi DB `karat-auth` (`KARAT_TEST_SITES`): buat sesi user_limited, panggil `get_or_create_csrf_token`,
     lalu `validate_csrf_token` menolak tanpa header dan menerima dengan header. Ini menguji jalur yang sama tanpa
     `/desk`.
  3. `write/csrf_user_desk` milestone **M4**: `/desk` sebagai user_limited, lalu 400 tanpa token dan 200 dengan
     token. Skenario ditulis sekarang dan dilaporkan di luar gerbang sampai S-BOOT-01 hilang.
- **Share write dan mask**: Karat M3 belum punya `frappe.share.add`. Ada dua pilihan:
  - **(a) Rekomendasi: fixture v3 kecil.** Tambah `kto-admin-4` (milik Administrator), DocShare `write` untuk
    user_limited, dan satu KT Types seed (`ktt-shared-1`, `masked_note`, `hidden_amount`) dengan DocShare `write`
    untuk user_limited. Gabungkan dengan kebutuhan fixture topik lain dalam satu jendela fixture.
  - (b) Port `frappe.share.add` dengan controller DocShare (~100 baris Python) dan Comment `Shared` di M3.

  Tanpa salah satunya, skenario `write/perm_share_write` dan `write/perm_mask_restore` hanya lulus self-check dan
  harus ber-milestone M4/M5.

## 5. Jebakan dan kasus tepi

1. **`no_nulls` hanya di v1 dan di `docs` yang berisi objek `Document`.** v2 dan `frappe.client` memakai
   `as_dict()` dengan null. v2 `execute_doc_method` memakai `as_dict()` di `docs`, tetapi `data` tetap Document
   (`no_nulls`), sehingga `amended_from` hadir di satu tempat dan hilang di tempat lain.
2. **`name` hanya dihormati v2 create.** Untuk autoname selain hash, pengaruhnya diurus [naming.md](naming.md). v2
   juga menerima `name` int.
3. **v1 memakai body mentah, v2 memakai `form_dict`.** Body JSON list menghasilkan 500 di v1 dan 417 mandatory di
   v2. Form `data=` hanya berarti di v1 (di v2 menjadi key `data` yang diabaikan). Query string ikut masuk pada body
   non-JSON.
4. **Kwargs `new_doc` yang menelan key body**: `as_dict`, `parent_doc`, `parentfield`. `parentfield` di body
   create diabaikan diam-diam [O: v2 `{"parentfield":"x"}` 200].
5. **`name` di body PUT** menimpa nama di memori, lalu 404 untuk nama baru. `modified` di body PUT/save menentukan
   `TimestampMismatchError`. Tanpa `modified`, REST update aman, sedangkan `client.save` gagal.
6. **`client.save` dan `savedocs` adalah replace**, bukan patch.
7. **Cek izin atas nilai klien** di `client.save`, `set_value` (fieldname dict), `submit`, dan `savedocs`: owner
   palsu lolos cek izin dan baru gagal di `validate_set_only_once` (417), bukan 403. REST update cek dulu nilai DB
   (403). Tiru apa adanya.
8. **Administrator submit DocType non-submittable** berhasil, dan `docstatus=1` tersimpan di DocType yang tidak
   punya transisi. Jangan "memperbaiki" di Karat.
9. **`set_value` falsy**: `value` `0`/`""`/`false`/`null` → `{fieldname: ""}`. Nilai diubah ke tipe field oleh
   validasi, tetapi Version mencatat `""`. `fieldname` berupa str JSON (`'{"qty":4}'`) diterima. Cek "Cannot edit
   standard fields" hanya berlaku untuk `fieldname` str. Daftar yang dilarang: `default_fields` + `child_table_fields`
   (`name owner creation modified modified_by docstatus idx` + `doctype`, `parent parentfield parenttype`).
10. **Child**: `insert`/`set_value`/`client.delete` bekerja lewat parent dan mengembalikan parent, sedangkan
    REST update child mengembalikan child lalu menyimpan parent. v1 DELETE child menghapus baris langsung tanpa
    Version parent [S]. `set_value` child yang tidak ada menghasilkan 500 `AttributeError`, dan `client.delete` child
    yang tidak ada `DoesNotExistError(doctype=child)` (403 untuk non-Administrator).
11. **Urutan delete**: `exists` sebelum izin. Pesan `DoesNotExistError` dari `delete_doc` kosong
    (`{"exc_type":"DoesNotExistError"}`), berbeda dengan `get_doc` (`KT Simple x not found`).
12. **GET/QUERY bisa menjalankan method tulis** dan menjawab sukses tanpa tersimpan. Karat wajib menjalankannya
    juga (respons harus sama) dan tidak boleh punya efek di luar transaksi (Redis, realtime, job) sebelum commit.
13. **`bulk_update` tanpa savepoint**: dokumen yang gagal setelah sebagian tulisan (mis. exception di hook post
    save) meninggalkan tulisan parsial yang ikut di-commit. Validasi bawaan terjadi sebelum tulisan, jadi pada
    fixture tidak terlihat. `failed_docs[*].exc` adalah traceback Python penuh dan butuh masker (bagian 6.4).
    `_server_messages` mengumpulkan pesan semua dokumen gagal, berurutan.
14. **`insert_many` atomik per request**, tidak per dokumen. Batas 200 dicek sebelum insert pertama.
15. **Respons memuat nilai di memori**: numerik `0` vs `0.0`, key privat (`__unsaved` child baru, `_user_tags` dan
    `_liked_by` dari body) ikut, dan `modified` child v2 PATCH lebih tua dari DB. Jangan membaca ulang dari DB
    untuk membangun respons.
16. **Kolom `_assign/_user_tags/_comments/_liked_by` tidak bisa ditulis REST.** `get_valid_dict` hanya
    `get_valid_columns()`.
17. **Pesan izin yang hilang**: log doc-level dibuang bila `check_doctype_permission` juga gagal (jebakan perm.md
    18, sudah ditiru M2). Bila doctype-level lolos, log doc-level tetap (User Permission) dan `_error_message`
    berasal dari `raise_no_permission_to` dengan dua spasi untuk dokumen baru.
18. **`amend` tidak pernah dicek server.**
19. **`run_doc_method` v1 hanya cek `read`**, lalu izin tulis datang dari `save()` di dalam method. Guest boleh
    memanggil endpoint ini. `runserverobj` tetap 403.
20. **CSRF**: sesi API tanpa `/desk` tidak dilindungi CSRF (perilaku upstream). DEV-8 (penulisan ulang
    `sessiondata`) tetap berlaku. `csrf_token` di body JSON v1 create ikut menjadi atribut dokumen.
21. **Oracle dibagi agen lain.** Administrator `simultaneous_sessions = 2`, sehingga login Administrator agen lain
    bisa mengeluarkan sesi skenario `as: Administrator` di self-check. Skenario tulis sebaiknya memakai sesi
    pendek. Seri `''` (format KTP) tidak pernah di-revert, dan `KTS-` di-revert hanya bila nomor terakhir.
    Tangkap nama dari respons, jangan hardcode.
22. **nginx 301 untuk slash akhir** pada path method v2 di oracle adalah perilaku nginx. Cek `karat_http::nginx`
    sebelum menulis skenario dengan slash akhir.

## 6. Usulan desain Rust

### 6.1 `karat-http`

- **Body mentah**: `pipeline.rs:run` menyimpan `Bytes` body ke `ctx.ext` (`RequestBody(Bytes)`), diakses lewat
  `karat_http::request_body(ctx) -> &[u8]`. Dipakai `get_request_form_data` dan nanti upload M4.
- **Method tanpa cek whitelist**: `MethodSpec::unchecked()`, flag baru yang dihormati `call_whitelisted`/
  `execute_cmd`. Ini meniru `if method != run_doc_method`. Daftarkan `frappe.handler.run_doc_method` dengan
  `reg.alias("run_doc_method", "frappe.handler.run_doc_method")`, mekanisme yang sama dengan `ping` di
  `karat-http/src/builtin.rs`. `runserverobj` tetap jalur S-HTTP-02 (403).
- **Router**: hapus cabang S-HTTP-16 di `unported_endpoint`. `V1Create/V1Update/V1Delete/V2Create/V2Update/V2Delete/
  V2RunDocMethod` didaftarkan `karat-desk`. Semua endpoint wajib setelah M3, jadi tanpa handler hasilnya
  `RegistryError::MissingApiEndpoint` seperti endpoint baca.
- **Status 202**: handler menyetel `ctx.http_status_code = Some(202)`. Slot `frappe.response.http_status_code`
  sudah ada di `karat-core/src/ctx.rs` dan dibaca `response.rs:build_json`.

### 6.2 `karat-doc` (operasi publik, dibagi dengan lifecycle)

```rust
// karat_doc::ops (baru), di atas save.rs/lifecycle M3
pub async fn new_doc_with(ctx, doctype, data: Map<String, Json>) -> FrappeResult<NewDoc>;  // frappe.new_doc(dt, **data)
pub enum NewDoc { Doc(DocState), AsDict }   // AsDict: `as_dict` truthy -> pemanggil meniru TypeError 'NoneType' ... callable
pub async fn get_doc_for_update(ctx, doctype, name: &Json) -> FrappeResult<DocState>;      // get_doc(for_update=True)
impl DocState { pub async fn update(&mut self, ctx, data: &Map<String, Json>) -> FrappeResult<()>; } // Document.update
pub async fn insert(ctx, st: &mut DocState) -> FrappeResult<()>;      // sudah ada (save.rs), diperluas lifecycle
pub async fn save(ctx, st: &mut DocState) -> FrappeResult<()>;
pub async fn submit / cancel / discard(ctx, st) -> FrappeResult<()>;  // lifecycle
pub async fn delete_doc(ctx, doctype, name: &Json, opts: DeleteOpts) -> FrappeResult<()>; // frappe.delete_doc
pub async fn run_whitelisted(ctx, st: &mut DocState, method: &str, kwargs: Map) -> FrappeResult<Option<Json>>;
    // submit/cancel/discard nyata (Ok(Some(self as Document)) atau None); rename/add_comment: D-4 S-HTTP-17
// karat_doc::perm_write (baru; FR-DOC-4, S-DOC-02)
pub async fn validate_higher_perm_levels(ctx, st: &mut DocState) -> FrappeResult<()>;
pub async fn reset_values_if_no_permlevel_access(ctx, doc: &mut Document, meta, access: &[Option<i64>],
    fields: &[&MetaRow], reference: &Document) -> FrappeResult<()>;
pub async fn restore_masked_fields_from_db(ctx, st: &mut DocState) -> FrappeResult<()>;
pub async fn copy_with_fieldlevel_read_permissions(ctx, st: &DocState) -> FrappeResult<Document>; // salinan bila restriksi
pub async fn has_fieldlevel_read_restrictions(ctx, st: &DocState) -> FrappeResult<bool>;
pub async fn check_transition_permission(ctx, st: &DocState, ptype: &str) -> FrappeResult<()>; // lifecycle
```

- `save.rs:validate_higher_perm_levels` (STUB S-DOC-02) diganti `perm_write`. `check_permission` tetap memanggil
  `karat_perm::check_permission`.
- Respons dibangun dari `DocState` di memori (jebakan 15): `as_dict(.., AsDict { no_nulls })` sesuai pintu masuk.
- Gerbang S-DOC-01 (`controller::check_requested_name`, `guard::check_save`) dipanggil di `new_doc_with`,
  `get_doc_for_update`, dan `delete_doc`, sehingga semua pintu konsisten.

### 6.3 `karat-desk`

| Modul | Isi |
| --- | --- |
| `rest/write.rs` (baru) | `get_request_form_data(ctx) -> Result<FormData, FrappeError>` (`Map`, `List`, `Str`, `Bytes`, dan error Python `pop`/`update` untuk bentuk yang salah); `create_doc_v1`, `update_doc_v1`, `delete_doc_v1`, `create_doc_v2`, `update_doc_v2`, `delete_doc_v2` |
| `rest/v1.rs`, `rest/v2.rs` | Selesaikan `execute_doc_method` (hapus D-4 S-HTTP-17 untuk method `Document` yang di-port); v2 `run_doc_method(method, document, kwargs)` lewat `MethodSpec` (`frappe.call` + `get_newargs`) |
| `client/write.rs` (baru; `client.rs` sudah 658 baris) | `set_value`, `insert`, `insert_many`, `save`, `submit`, `cancel`, `delete`, `bulk_update`; `pub insert_doc`, `pub delete_doc` (dipakai v2) |
| `handler.rs` (baru) | `run_doc_method` v1 (`dt/dn`, `docs`, `args`/`arg`, signature method `Document`, `docs` + `message`) |
| `form/save.rs` | Memakai `perm_write` (S-DOC-02) dan, dari lifecycle, Submit/Update/Cancel |

`bulk_update`: `exc` diisi teks gaya traceback Karat (baris terakhir = `<kelas>: <pesan>`, seperti `exception` v1)
dan dicatat sebagai perluasan DEV-1.

### 6.4 Harness difftest

- **Masker baru** `body.message.failed_docs[*].exc` menjadi `<EXC>` (perluasan DEV-1; daftarkan di
  `normalize.rs`). Atau skenario membandingkan `error_shape` + path lain saja.
- **`settle` untuk delete** ([lifecycle.md](lifecycle.md) jebakan 16): `db_check` tabel Version/Comment/DocShare
  setelah delete diulang sampai stabil.
- **Ganti user per langkah** lewat header `Authorization: token ...` (sudah didukung karena header langkah menimpa;
  token menimpa sesi cookie di `validate_auth`). Ini cara memakai Administrator (cookie `as:`) dan user terbatas
  dalam satu skenario.

### 6.5 Skenario difftest `write/` yang diusulkan

Semua judul berawalan `e2e-` atau `research-`. Nama dokumen di-capture dari respons. `db_check` memakai `where` atas
judul atau nama tangkapan.

| File | `as` | Isi singkat | `db_check` |
| --- | --- | --- | --- |
| `write/rest_v1_create.yaml` | Administrator | JSON, form `data=`, form field, `name` dibuang, `doctype` dibuang, body kosong (417 mandatory), JSON rusak (417 DataError), JSON list (500 TypeError), `as_dict` (500), DocType tak dikenal (500 ImportError) | `tabKT Simple` (where title), `tabVersion` (0 baris) |
| `write/rest_v1_update.yaml` | Administrator | PUT sukses + `flags`/`doctype` diabaikan, `name` di body (404), `modified` basi (417), tidak ada (404), Select salah (417), `_user_tags` digaungkan tapi tidak tersimpan | `tabKT Simple` (kolom `qty,status,_user_tags,_assign,modified_by`), `tabVersion` |
| `write/rest_v1_delete.yaml` | Administrator + token LIM | DELETE 202, tidak ada (404 LIM, 403 Guest lewat langkah tanpa cookie), submitted (417) | `tabKT Simple`, `tabDeleted Document` (where deleted_name), `tabComment` (`comment_type='Deleted'` terbaru), `tabVersion` (settle) |
| `write/rest_v2_crud.yaml` | Administrator | POST nulls, POST `name` (name_set), POST form, POST list (417), PATCH, PUT form, DELETE 202, PATCH tidak ada (404) | `tabKT Simple`, `tabVersion` |
| `write/rest_child.yaml` | Administrator | KT Parent + child: v2 PATCH child (respons child, parent disimpan ulang), `client.insert` child, `client.set_value` child, `client.delete` child, `set_value` child tidak ada (500) | `tabKT Parent`, `tabKT Child`, `tabVersion`, `tabSeries` (`name=''`) |
| `write/doc_method.yaml` | Administrator + LIM | v1 POST `run_method=submit`, GET `run_method=submit` (rollback), v2 POST `/method/submit`, v2 GET `/method/cancel` (rollback), LIM submit KT Simple (403), method tidak ada (404 HTML, regresi M2) | `tabKT Submittable` (docstatus), `tabVersion`, `tabSeries` (`KTS-`) |
| `write/run_doc_method.yaml` | Administrator + LIM | v1 `dt/dn` submit, `docs` cancel, tanpa argumen (500 TypeError), LIM `docs` dokumen orang lain (izin read), v2 `run_doc_method` tanpa `modified` (417) dan dengan `modified` | `tabKT Submittable`, `tabVersion` |
| `write/client_insert.yaml` | Administrator | `insert` dict/str, GET (403), tanpa `doc` (500), `doc` list (417 FrappeTypeError), tanpa `doctype` (500 ValueError), child tanpa parent (417), `insert_many` sukses/201/parsial (rollback) | `tabKT Simple` (where title), `tabKT Child` |
| `write/client_set_value.yaml` | Administrator | str, falsy `0`, dict, JSON str, standard field (417), tidak ada (404) | `tabKT Simple`, `tabVersion` |
| `write/client_save_submit.yaml` | Administrator + LIM | `save` lengkap (replace → NULL), parsial (417), baru; `submit` KTS; `cancel` dua kali (417); Administrator submit KT Simple (`docstatus=1`); LIM submit KT Simple (403) | `tabKT Simple`, `tabKT Submittable`, `tabVersion` |
| `write/client_delete_bulk.yaml` | Administrator + LIM | `delete` POST/DELETE (`{}`), tidak ada (404), child, child tidak ada (Administrator 404, LIM 403); `bulk_update` (`failed_docs`, masker `exc`), JSON list (417) | `tabKT Simple`, `tabKT Child`, `tabDeleted Document` |
| `write/perm_create.yaml` | user_limited + token PRM | KT Series v1/v2/`client.insert` (403), KT Owned (200), KT Simple `secret_note` di-reset (v1/v2/`savedocs`), PRM KT Simple (403 User Permission), PRM KT Parent seed-2 (403), seed-3 (200) | `tabKT Simple` (kolom `secret_note,owner`), `tabKT Parent`, `tabSeries` |
| `write/perm_write.yaml` | Administrator + LIM + PRM | Administrator membuat KT Simple dengan `secret_note` dan KT Owned; LIM PUT `secret_note` (tetap); LIM PUT/DELETE KT Owned orang lain (403); `owner` palsu v1 (403) vs `client.save` (417); PRM PUT KTP link seed-2 (403) | `tabKT Simple`, `tabKT Owned`, `tabKT Parent`, `tabVersion` |
| `write/perm_delete.yaml` | LIM | KT Simple orang lain (202), KT Owned orang lain (403), KT Child tidak ada (403 "Please specify..."), Guest (403) | `tabKT Simple`, `tabKT Owned`, `tabDeleted Document` |
| `write/perm_share_write.yaml` | LIM | Share write (fixture v3 `kto-admin-4`): PUT 200, DELETE 403 | `tabKT Owned`; milestone M3 bila fixture v3, selain itu M5 |
| `write/perm_mask_restore.yaml` | LIM | KT Types shared write (fixture v3): PUT `XXXXXXXX`/nilai baru/`hidden_amount` tidak berubah; respons ber-mask | `tabKT Types` (kolom `count,hidden_amount,masked_note,modified_by`); milestone sama |
| `write/commit_rollback.yaml` | Administrator | GET yang menulis (run_method) di-rollback; POST dengan error setelah insert pertama (`insert_many`) di-rollback; POST sukses ter-commit | `tabKT Simple`, `tabKT Submittable` |
| `write/csrf_user_cookie.yaml` | user_limited (cookie) | POST/PUT/DELETE tanpa token lolos (belum `/desk`) | `tabKT Owned` |
| `write/csrf_user_desk.yaml` | user_limited | Milestone **M4**: `/desk`, lalu 400 tanpa token, 200 dengan header/form | `tabKT Owned` |
| `write/guest.yaml` | Guest | v1/v2 POST KT Public/KT Simple (403 + cookie Guest + `WWW-Authenticate`), `frappe.client.insert` (403 not whitelisted), `run_doc_method` Guest `dt=KT Public` seed `ktpub-*` + `method=submit` (lolos izin read Guest, lalu `is_whitelisted(Document.submit)` → 403 `Function <strong>frappe.model.document.submit</strong> is not whitelisted.` karena bukan `allow_guest` [O]) | `tabKT Public` |

Perkiraan 20 file dan ±150 langkah. Bersama skenario lifecycle, naming, dan validasi, suite ini memenuhi "suite
`write/` lulus 100%" dan jalur error acceptance M3: mandatory, Link, duplikat (topik naming/validasi), konflik
`modified`, transisi `docstatus`, permission ditolak.

### 6.6 Unit test (tanpa DB) dan uji DB

| Uji | Isi |
| --- | --- |
| `rest::write::tests::get_request_form_data` | Body JSON dict/list/string/kosong/rusak, bytes non-UTF-8, form `data=` sah/tidak sah, form biasa, `csrf_token` di JSON |
| `rest::write::tests::new_doc_kwargs` | `as_dict`, `parent_doc`, `parentfield`, `doctype` di-pop, `name` (v1 dibuang untuk hash, v2 `name_set` str/int, bukan bool) |
| `client::write::tests::set_value_values` | `value` falsy (`0`, `""`, `false`, `null`, `[]`), `fieldname` str/JSON str/dict, daftar standard field persis |
| `client::write::tests::bulk_update_failed_docs` | `flags` di-pop dari `doc` yang dilaporkan, urutan `_server_messages` |
| `perm_write::tests::reset_values` | `display_fieldtypes` dikecualikan, `ignore_permlevel_for_fields`, dokumen baru vs lama, child hanya bila tidak baru, child baru memakai template |
| `perm_write::tests::restore_masked` | Field mask parent, child per `name` (baris baru dilewati), Administrator/dokumen baru no-op |
| `perm_write::tests::fieldlevel_read_restrictions` | Mask parent/child, permlevel tanpa read |
| `karat-perm` `user_perm` (unit) | `create` tree dengan `hide_descendants` dan ancestor, strict + `__islocal`, link child dengan pesan `row {idx}`, fallback `if_owner` tanpa `create` |
| `rest::tests::permission_map` | GET/QUERY/POST/lainnya → read/write; v2 `write` → `create` untuk dokumen belum tersimpan |
| `handler::tests::run_doc_method_args` | Pilihan `run_method(method)` / `(method, args)` / `**args` dari signature method `Document` |
| DB: `crates/karat-perm/tests/perm_write_db.rs` | Pembanding golden oracle (bench console dalam transaksi yang di-rollback: `frappe.set_user(u)`, `doc.check_permission(ptype)`, `get_doc_permissions(doc, ptype=...)`, pesan `message_log` dan `flags.error_message`) untuk matriks user × DocType KT × ptype `create/write/submit/cancel/delete` × owner/share/User Permission |
| DB: `crates/karat-auth/tests/auth_db.rs` | CSRF user_limited dengan token buatan `get_or_create_csrf_token` (G9) |

## 7. Perkiraan ukuran dan urutan kerja

Perkiraan dalam hari kerja agen, dengan asumsi lifecycle (insert/save/submit/cancel/delete/after-commit) dikerjakan
paralel:

| # | Pekerjaan | Ukuran | Bergantung pada |
| --- | --- | --- | --- |
| W1 | Infrastruktur `karat-http`: body mentah, `MethodSpec::unchecked` + alias `run_doc_method`, status 202, penghapusan cabang S-HTTP-16 | 0,5 H, ±250 baris | — |
| W2 | `karat_doc::perm_write`: reset permlevel, restore mask, `copy_with_fieldlevel_read_permissions`, `check_transition_permission`; uji golden `perm_write_db` | 1–1,5 H, ±700 baris + golden | ADR controller (gerbang), validation W3 (bagian sama, satu pemilik) |
| W3 | REST v1/v2 create/update/delete + `get_request_form_data` | 1 H, ±600 baris | W1, lifecycle insert/save/delete |
| W4 | `frappe.client` tulis (8 method) + `insert_doc`/`delete_doc` | 1–1,5 H, ±700 baris | W3, lifecycle submit/cancel |
| W5 | `execute_doc_method` v1/v2, `run_doc_method` v1/v2 (submit/cancel/discard) | 0,5–1 H, ±400 baris | W1, lifecycle |
| W6 | Skenario `write/` (20 file, ±150 langkah), masker `failed_docs[*].exc`, fixture v3 (bila dipilih), dokumentasi (stubs, deviations DEV-1, upstream-map) | 1–1,5 H | Semua |

Total ±5–7 H dan ±2.700 baris Rust (di luar lifecycle/naming/validasi), ditambah skenario. Urutan: W1 → W2 (bisa
paralel dengan lifecycle) → W3 → W5 → W4 → W6, dengan skenario ditulis dulu per tahap (alur per fitur SPEC).
Risiko melebihi tiga kali perkiraan ada di W2 bila ADR controller memasukkan DocType inti ber-controller ke M3:
permission dan `has_permission` hook per DocType (S-PERM-01) ikut bertambah.

Lingkungan riset yang ditinggalkan: DB `karat_m3wa` dan `var/sites-karat_m3wa` (dari `scripts/karat-env.sh` tanpa
`FORCE`). Proses Karat sudah dimatikan. Sesi oracle sudah logout, dan dokumen riset di oracle sudah dihapus. Efek
samping yang tersisa di oracle: baris `tabDeleted Document` dan `tabComment Deleted`, serta `tabSeries ''` 13 → 14
karena `KTP-00014`.
