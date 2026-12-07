# M1: siklus request dan amplop respons

Catatan port untuk `karat-core` / `karat-db` / `karat-http`. Ditulis 2026-12-07 terhadap oracle v16.63.1
(`042b5897`). Driver DB aktif di oracle: `frappe.database.mariadb.mysqlclient.MariaDBDatabase` (mysqlclient,
bukan PyMySQL). Python 3.14.8, Werkzeug 3.1.9, orjson 3.11.9, gunicorn 23.0.0 (2 worker x 4 thread, `--chdir=sites`).

Tanda verifikasi dipakai di seluruh dokumen:

- **[O]** diverifikasi ke oracle yang berjalan (curl lewat nginx :8020, request mentah langsung ke gunicorn
  `backend:8000` dari dalam container, atau `bench console` baca saja).
- **[S]** hanya dari membaca source `reference/frappe`; belum diamati langsung.

Ringkasan paling penting untuk implementer:

1. Site = `X-Frappe-Site-Name` (bila tidak kosong) atau `Host` tanpa port. `default_site` **tidak** dipakai untuk HTTP.
   Site tak dikenal: 404 HTML Werkzeug `<p>{site} does not exist.</p>`, tanpa cookie. [O]
2. Argumen method: bila body JSON (Content-Type JSON dan body tidak kosong), **hanya** body JSON yang dipakai
   (query string diabaikan). Selain itu query string lalu form body (form menimpa query; key ganda ambil nilai
   pertama). Key `_` dibuang. Key `cmd` di form_dict membajak dispatch, apa pun path-nya. [O]
3. `QUERY` adalah method aman: diterima semua method whitelisted yang mengizinkan GET, form body tetap di-parse,
   tanpa cek CSRF, dan transaksi di-**rollback**. [O]
4. Sukses: `{"message": x}` hanya bila handler mengembalikan non-`None`. Key lain (`docs`, `docinfo`,
   `_link_titles`, `_server_messages`, `session_expired`, ...) adalah sibling di top-level. `docs` kosong dibuang. [O]
5. Commit hanya untuk POST/PUT/DELETE/PATCH yang sukses (atau `flags.commit`); selain itu rollback. Error selalu
   rollback. Commit terjadi **sebelum** respons dikirim; `Session.update` jalan **setelah** respons terkirim. [O]
6. Status error = atribut `http_status_code` kelas exception (warisan kelas berlaku), default 500. Body v1:
   `exception`, `exc_type`, `exc`, `_server_messages` (urutan ini). `exc`/`exception` hanya bila traceback diizinkan
   (Administrator: ya; Guest: tidak; status 404: tidak). [O]
7. Encoder: datetime `YYYY-MM-DD HH:MM:SS[.ffffff]` (pecahan hilang bila mikrodetik 0), DECIMAL selalu float
   (`1000.0`, bukan `1000`), float positif berpangkat memakai `e+` (`1e+16`), Time = `format_timedelta` dengan
   quirk (`9:05:07`, `1:02:3.5`). Dokumen yang dimasukkan sebagai objek (getdoc, `/api/resource` v1) membuang
   field `null`; `as_dict()` eksplisit (savedocs, v2) mempertahankannya. [O]
8. Untuk M1: respons 4xx/5xx apa pun di alur slice hampir pasti memicu error console Chrome ("Failed to load
   resource"), dan `exc` di respons apa pun memicu `console.error` di Desk (`request.js`). Jadi alur slice harus
   2xx semua dan tanpa `exc`.

---

## 1. Sumber upstream

Semua path relatif ke `reference/frappe/frappe/`.

| Path:fungsi | Baris | Isi yang relevan |
| --- | --- | --- |
| `app.py:application` | 109-179 | urutan try/except/else/finally satu request |
| `app.py:after_response_wrapper`, `run_after_response_callbacks`, `get_after_response_callbacks` | 53-106 | callback setelah respons terkirim, lalu `frappe.destroy` |
| `app.py:run_after_request_hooks` | 182-187 | hook `after_request` (hanya bila `local.initialised`) |
| `app.py:init_request` | 190-221 | resolusi site, `frappe.init`, `connect`, maintenance, `make_form_dict`, `HTTPRequest`, `before_request` |
| `app.py:setup_read_only_mode` | 224-239 | maintenance mode baca-saja |
| `app.py:NO_CACHE_HEADERS`, `process_response` | 259-292 | Cache-Control default, CORS, WWW-Authenticate, header kustom, flush cookie |
| `app.py:set_cors_headers` | 295-329 | CORS (hanya bila `allow_cors`) |
| `app.py:set_authenticate_headers` | 332-338 | `WWW-Authenticate` untuk 401/403 |
| `app.py:make_form_dict` | 341-360 | sumber argumen request |
| `app.py:handle_exception` | 363-438 | JSON vs HTML, status, clear cookie untuk AuthenticationError |
| `app.py:sync_database` | 441-455 | aturan commit/rollback, jadwalkan `session.update` |
| `app.py:serve`, `application_with_statics` | 506-561 | dev server (`_site`), bukan jalur gunicorn |
| `__init__.py:SITE_NAME_PATTERN` | 80 | `^[a-zA-Z0-9._-]+$` |
| `__init__.py:init` | 144-226 | reset `frappe.local`, default per request, baca config |
| `__init__.py:connect` | 229-280 | buat objek `Database` (koneksi lazy) |
| `__init__.py:destroy` | 329-335 | tutup koneksi DB, `release_local` |
| `__init__.py:whitelist` | 438-482 | default methods, GET menambah QUERY |
| `__init__.py:is_whitelisted` | 485-503 | cek whitelist/guest, SessionExpired, sanitasi guest |
| `__init__.py:generate_hash` | 720-733 | `secrets.token_hex`, default 56 karakter |
| `__init__.py:get_installed_apps` | 936-955 | `db.get_global("installed_apps")` |
| `__init__.py:get_attr`, `call`, `get_newargs` | 1143-1204 | resolusi path bertitik, filter kwargs, buang `ignore_permissions`/`flags` |
| `__init__.py:as_json` | 1437-1463 | encoder lain (json.dumps, sort_keys, indent=1) |
| `__init__.py:ping` | 1570-1572 | `@whitelist(allow_guest=True)` -> `"pong"` |
| `__init__.py:override_whitelisted_method` | 1593-1596 | hook `override_whitelisted_methods` |
| `config.py:get_site_config`, `_get_site_config` | 14-106 | gabungan config, override env, default DB |
| `config.py:get_common_site_config`, `_apply_common_env_overrides`, `_get_common_site_config` | 109-144 | common config, default Redis |
| `config.py:_cached_get_site_config` | 149-150 | `site_cache(ttl=60, maxsize=16)` |
| `utils/caching.py:site_cache` | 78-162 | cache in-memory per proses, TTL global per fungsi |
| `utils/caching.py:http_cache` | 212-255 | endpoint yang men-set Cache-Control sendiri |
| `utils/__init__.py:get_site_name` | 657-659 | `hostname.split(":", 1)[0]` |
| `utils/data.py:get_request_host` | 2030-2031 | `request.host or Host header` |
| `utils/data.py:DEFAULT_ORJSON_OPTIONS`, `orjson_dumps` | 94, 2782-2798 | `OPT_PASSTHROUGH_DATETIME \| OPT_NON_STR_KEYS`, fallback `json.dumps` |
| `utils/data.py:format_timedelta` | 2862-2879 | format Time |
| `utils/data.py:get_datetime`, `is_invalid_date_string` | 151-185, 111-116 | konversi DATETIME dari DB |
| `api/__init__.py:handle`, `API_URL_MAP` | 23-100 | routing `/api`, NotFound -> DoesNotExistError, `data` |
| `api/v1.py:handle_rpc_call`, `url_rules` | 33-39, 146-154 | `/api/method/<path>`, rule resource |
| `handler.py:handle`, `execute_cmd`, `is_valid_http_method`, `get_attr` | 49-113, 280-293 | dispatch method, `message` |
| `utils/response.py:report_error`, `is_traceback_allowed` | 39-78 | body error v1/v2 |
| `utils/response.py:build_response`, `as_json`, `_make_logs_v1`, `json_handler` | 91-261 | amplop dan encoder |
| `utils/messages.py:msgprint`, `throw`, `throw_permission_error` | 11-175 | bentuk `_server_messages` |
| `exceptions.py` | 1-328 | `http_status_code` per kelas |
| `auth.py:SAFE_HTTP_METHODS`, `UNSAFE_HTTP_METHODS` | 28-29 | `QUERY` termasuk aman |
| `auth.py:HTTPRequest`, `validate_csrf_token` | 33-102 | urutan session/lang/CSRF/cookie |
| `auth.py:CookieManager`, `clear_cookies` | 392-469 | `set_cookie` (dedupe), `flush_cookies`, hapus cookie |
| `auth.py:validate_auth` | 641-664 | header Authorization |
| `sessions.py:Session.get_session_record`, `Session.update` | 379-389, 448-489 | `session_expired`, update setelah respons |
| `database/__init__.py:get_db` | 63-97 | `use_mysqlclient` default 1 |
| `database/mariadb/mysqlclient.py:get_connection_settings`, `CONVERSION_MAP`, `setup_type_map` | 129-164, 198-243 | koneksi, konversi kolom, peta fieldtype |
| `database/mariadb/database.py:MariaDBDatabase` | 171-218 | varian PyMySQL (identik, tidak aktif) |
| `database/database.py:Database.__init__`, `sql`, `check_transaction_status`, `begin`, `commit`, `rollback` | 85-147, 201-266, 480-506, 1187-1281 | transaksi |
| `model/__init__.py` | 45-103 | `float_like_fields`, `default_fields`, `table_fields` |
| `model/document.py:Document.__json__`, `get_valid_dict`, `as_dict` | 2338-2339, 2603-2804 | serialisasi dokumen, `no_nulls` |
| `desk/form/load.py:getdoc` | 23-59 | `docs` berisi objek Document (no_nulls) |
| `desk/form/save.py:savedocs`, `send_updated_docs` | 16-55, 94-103 | `docs` berisi `as_dict()` (null tetap) |
| `integrations/oauth2.py:is_oauth_metadata_enabled`, `get_resource_url` | 510-530 | sumber `WWW-Authenticate` |
| `flow/launcher.py:add_to_page` | 19-40 | hook after_request yang menyuntik script ke HTML |
| `hooks.py` | 477, 537-547 | `override_whitelisted_methods`, `before_request`, `after_request` |
| `utils/typing_validations.py:transform_parameter_types`, `raise_type_error` | 66-184 | koersi tipe argumen (pydantic lax) |
| `utils/password.py:get_encryption_key` | 240-251 | `encryption_key` dibuat lazy dan ditulis ke site_config |
| `public/js/frappe/request.js` | 266-297, 455-520 | cara Desk mengonsumsi `docs`, `_server_messages`, `exc` |

---

## 2. Perilaku

### 2.1 Urutan satu request (`app.py:application`)

1. `init_request(request)` (di dalam `try`):
   1. Site = `_site` (hanya dev server `bench serve --site`) `or` header `X-Frappe-Site-Name` `or`
      `get_site_name(get_request_host(request))`.
   2. `frappe.init(site, sites_path, force=True, is_request=True)`. `finally`: `local.request = request`,
      `request.after_response = CallbackManager()`.
   3. `assert conf.db_name`.
   4. `local.is_ajax = (X-Requested-With == "XMLHttpRequest")`.
   5. `frappe.connect(set_admin_as_user=False)`: membuat objek `Database`; koneksi TCP baru dibuka saat query
      pertama (`database.py:266`). Tidak ada pooling di oracle: satu koneksi baru per request.
   6. `conf.maintenance_mode`: bila `allow_reads_during_maintenance` (default True) -> read-only mode, selain
      itu `SessionStopped` (503).
   7. `request.max_content_length` = `cint(conf.max_file_size) or 25 MiB` (khusus `/api/method/upload_file`
      memakai `get_max_file_size()`).
   8. `make_form_dict(request)` (2.4).
   9. Bila method bukan OPTIONS: `local.http_request = HTTPRequest()`: request_ip, `CookieManager`,
      `LoginManager` (resume session atau login), `set_lang`, `validate_csrf_token`, `init_cookies`.
   10. Hook `before_request` (frappe: `recorder.record`, `monitor.start`, `rate_limiter.apply`,
       `oauth2.set_cors_for_privileged_requests`).
2. `validate_auth()`: header `Authorization` dua bagian (token/basic/bearer) dan `auth_hooks`.
3. Dispatch (urutan `if/elif`, yang pertama cocok menang):
   1. `OPTIONS` -> `Response()` kosong (200, `text/plain; charset=utf-8`).
   2. `frappe.form_dict.cmd` truthy -> RPC lama `frappe.handler.handle()` + `build_response("json")`, apa pun path-nya.
   3. path diawali `/api/` -> `frappe.api.handle(request)`.
   4. `/backups`, `/private/files/`, `/.well-known/...` -> handler khusus.
   5. method `GET`/`HEAD`/`POST` -> `website.serve.get_response()` (halaman web dan shell Desk).
   6. selain itu -> `NotFound` (404 HTML Werkzeug).
4. `except Exception as e`: `HTTPException` -> `e.get_response(environ)` (HTML Werkzeug); selain itu
   `handle_exception(e)`. Lalu `db.rollback(chain=True)` bila `local.db` ada.
5. `else` (tanpa exception): `sync_database()` (commit atau rollback, lalu jadwalkan `session.update`).
6. `finally`: `run_after_request_hooks(request, response)` (frappe: `monitor.stop`, `flow.launcher.add_to_page`),
   exception di sini hanya di-log.
7. `log_request` (hanya bila `conf.enable_frappe_logger`), `process_response(response)` (2.9).
8. Respons dikembalikan ke WSGI. Setelah body selesai terkirim (`ClosingIterator`):
   `rate_limiter.update`, `recorder.dump`, callback `request.after_response` (termasuk `session.update`), lalu
   `frappe.destroy()` (tutup koneksi DB, reset `frappe.local`).

Catatan penting: exception yang muncul **di dalam** `sync_database()` (blok `else`) tidak ditangkap `except`, jadi
lolos ke gunicorn sebagai 500 polos [S].

### 2.2 Resolusi site [O kecuali ditandai]

- Prioritas: `X-Frappe-Site-Name` (nilai tidak kosong) > `Host`. Header site kosong (`X-Frappe-Site-Name: `)
  dianggap tidak ada dan jatuh ke Host. [O]
- Host: `request.host` Werkzeug (Host header apa adanya, termasuk port non-standar), lalu `split(":", 1)[0]`.
  `oracle.localhost:8000` -> `oracle.localhost`. [O]
- Tanpa normalisasi: case-sensitive (`ORACLE.LOCALHOST` -> 404), titik di akhir tidak dibuang
  (`oracle.localhost.` -> 404). [O]
- `default_site` di `common_site_config.json` **tidak dipakai** jalur HTTP. `Host: localhost` -> 404 walaupun
  `default_site` = `oracle.localhost`. `default_site` hanya dipakai bench CLI (`utils/bench_helper.py:119`) dan
  server realtime untuk host `localhost`/`127.0.0.1` (`realtime/util.py:33`). [O untuk HTTP, S untuk lainnya]
- Tanpa Host (HTTP/1.0): Werkzeug memakai alamat server (`0.0.0.0`) -> 404 `0.0.0.0 does not exist.` [O]
- Site yang lolos `SITE_NAME_PATTERN` tetapi direktori/`site_config.json`-nya tidak ada:
  `IncorrectSitePath` (subkelas `werkzeug.NotFound`) -> 404 HTML Werkzeug, `Cache-Control` no-store, **tanpa**
  Set-Cookie, apa pun header Accept dan path-nya. [O] Bila `common_site_config.developer_mode` truthy, pesan
  ditambah daftar site (`\n\nSites on this bench:\n* ...`). [S]
- Nama site yang melanggar `SITE_NAME_PATTERN` (mis. `bad/site` di `X-Frappe-Site-Name`) atau Host dengan karakter
  ilegal (`bad!host`): crash di jalur error (atribut `frappe.local` belum ada) -> 500 polos dari gunicorn:
  `Content-Type: text/html`, body `<html>...<h1><p>Internal Server Error</p></h1>...`. [O] Ini bug upstream.
- Di oracle, nginx selalu mengirim `X-Frappe-Site-Name: oracle.localhost` dan `Host: $host` (tanpa port), jadi
  lewat :8020 Host apa pun terlayani. Perilaku Host baru terlihat bila menembak gunicorn langsung. [O]

### 2.3 Config site

Isi `sites/` di container backend (`/home/frappe/frappe-bench/sites`, cwd gunicorn) [O]:

```text
sites/
├── apps.json                 # metadata app (bukan dibaca jalur request)
├── apps.txt                  # "frappe\nkarat_fixtures"
├── assets -> /home/frappe/frappe-bench/assets
├── common_site_config.json
├── flow-server/              # milik fitur Flow v16
└── oracle.localhost/
    ├── .karat-ready          # penanda oracle/up.sh
    ├── locks/  logs/
    ├── private/{backups,files,flow}/
    ├── public/files/
    └── site_config.json
```

`common_site_config.json` [O]:

```json
{
 "db_host": "db",
 "db_port": 3306,
 "default_site": "oracle.localhost",
 "redis_cache": "redis://redis-cache:6379",
 "redis_queue": "redis://redis-queue:6379",
 "redis_socketio": "redis://redis-queue:6379",
 "socketio_port": 9000,
 "webserver_host": "backend",
 "webserver_port": 8000
}
```

`oracle.localhost/site_config.json` (rahasia disamarkan) [O]:

| Key | Tipe | Nilai |
| --- | --- | --- |
| `db_name` | str | `_3e181f3821d6dfc2` |
| `db_user` | str | sama dengan `db_name` |
| `db_password` | str | `<REDACTED, 16 karakter>` |
| `db_type` | str | `mariadb` |
| `developer_mode` | int | `0` |
| `flow_server_secret` | str | `<REDACTED>` |
| `installed_apps` | list | `["frappe", "karat_fixtures"]` (cermin; sumber kebenaran `tabDefaultValue`) |

Belum ada `encryption_key`: kunci itu dibuat lazy oleh `utils/password.py:get_encryption_key` saat pertama
dibutuhkan, lalu **ditulis** ke `site_config.json`. [O untuk ketiadaannya, S untuk mekanismenya]

Hasil gabungan `frappe.get_site_config()` di oracle [O]: `db_host` str `db`, `db_name`, `db_password`, `db_port`
**int** `3306`, `db_socket` `None`, `db_type` `mariadb`, `db_user`, `default_site`, `developer_mode` int,
`flow_server_secret`, `installed_apps`, `redis_cache`, `redis_queue`, `redis_socketio`, `socketio_port` int,
`webserver_host`, `webserver_port` int.

Urutan penggabungan (`config.py:_get_site_config`, 33-106) [S, hasil akhirnya O]:

1. `config = {}`; `common = _get_common_site_config(sites_path)`: baca `common_site_config.json` bila ada (JSON
   rusak -> exception), lalu override Redis (langkah 4).
2. `config.update(common)` (shallow).
3. `config.update(site_config.json)` (shallow: key site menimpa key common, dict bersarang diganti utuh). Bila file
   tidak ada dan `local.site` diset dan bukan `new_site` -> `IncorrectSitePath`.
4. Redis: `redis_queue = env FRAPPE_REDIS_QUEUE or config or "redis://127.0.0.1:11311"`,
   `redis_cache = env FRAPPE_REDIS_CACHE or config or "redis://127.0.0.1:13311"`. Tidak ada default untuk
   `redis_socketio`.
5. `db_type = env FRAPPE_DB_TYPE or config or "mariadb"`.
6. Untuk mariadb/postgres: `db_socket = env FRAPPE_DB_SOCKET or config`;
   `db_host = env FRAPPE_DB_HOST or config or "127.0.0.1"`;
   `db_port = int(env FRAPPE_DB_PORT or config or 3306)`;
   `db_user = env FRAPPE_DB_USER or config.db_user or config.db_name`;
   `db_password = env FRAPPE_DB_PASSWORD or config`.
7. `db_name = env FRAPPE_DB_NAME or config.db_name or db_user`.
8. `extra_config`: string atau list path Python yang dipanggil dan hasilnya di-merge (`config |= ...`).

Jadi prioritas: **env > site_config.json > common_site_config.json > default**, dan env hanya berlaku untuk kunci
DB dan Redis di atas. Env lain yang dibaca proses: `SITES_PATH` (default `.`), `DEV_SERVER`.

Nilai `or` berarti nilai falsy (`""`, `0`, `null`) jatuh ke kandidat berikutnya.

Cache [S]: untuk request, `get_site_config(cached=True)` -> `site_cache(ttl=60, maxsize=16)` per proses. Kunci =
`(site, args)`. TTL bersifat global per fungsi: setiap 60 detik **semua** entri dikosongkan sekaligus; eviction
FIFO bila >16. `frappe.local.conf` adalah salinan dangkal (`.copy()`). Akibatnya perubahan file config terlihat
paling lambat ~60 detik per worker. `local.lang = conf.lang or "en"` (lalu ditimpa `HTTPRequest.set_lang`).

Key config yang dibaca di jalur request: `db_*`, `use_mysqlclient` (default 1), `maintenance_mode`,
`allow_reads_during_maintenance`, `read_from_replica`, `max_file_size`, `ignore_csrf`, `allowed_referrers`,
`allow_cors`, `developer_mode`, `deny_multiple_sessions`, `rate_limit`, `monitor`, `enable_frappe_logger`,
`logging`, `enable_db_statement_timeout`, `max_writes_per_transaction`, `db_ssl_*`, `lang`, `encryption_key`. [S]

### 2.4 `form_dict`: dari mana argumen dibaca (`app.py:make_form_dict`) [O]

```text
data = request.get_data(as_text=True)
if data and request.is_json:      # mimetype application/json atau application/*+json, charset diabaikan
    args = orjson.loads(data)     # gagal -> DataError "Invalid request body" (417)
else:
    args = {} ; args.update(request.args) ; args.update(request.form)
if dict  -> form_dict = args, lalu pop("_")
elif list -> form_dict["data"] = args
else     -> throw "Invalid request arguments" (ValidationError 417)
```

Fakta yang diverifikasi dengan `frappe.client.get_count` (KT Simple vs User):

- Body JSON + query string: query string **diabaikan total** (`?doctype=User` + body `{"doctype":"KT Simple"}`
  -> hitungan KT Simple; body JSON tanpa `doctype` -> TypeError missing argument walau `doctype` ada di query).
- Form body + query string: keduanya dipakai, form menimpa query.
- Key ganda di query (`?doctype=KT%20Simple&doctype=User`): nilai **pertama** yang dipakai.
- Form di-parse untuk **method apa pun** selama header Content-Type ada (Werkzeug 3.1.9
  `want_form_data_parsed = bool(CONTENT_TYPE)`), termasuk `QUERY`, `GET`, `DELETE`. Multipart juga diterima.
- `Content-Type: text/plain` dengan body JSON: body diabaikan, hanya query string.
- Body JSON array `[1,2]` -> `form_dict = {"data": [1,2]}`. Body JSON skalar `5` -> 417 ValidationError
  `Invalid request arguments`.
- Body JSON rusak -> 417 `{"exc_type":"DataError","_server_messages":"[...Invalid request body...]"}`; error ini
  terjadi sebelum `HTTPRequest()`, jadi user masih Guest: **tanpa** Set-Cookie dan tanpa traceback walau cookie
  Administrator dikirim.
- Nilai dari query/form selalu string; dari JSON mempertahankan tipe JSON.
- `_` (cache-buster jQuery, dikirim Desk di setiap GET) selalu dibuang.
- `csrf_token` di form_dict di-pop oleh `validate_csrf_token` hanya bila method tak-aman, session punya token, dan
  header `X-Frappe-CSRF-Token` tidak ada (evaluasi `or` berhenti lebih awal bila header cocok). Selain itu key itu
  tetap di form_dict. [S]

### 2.5 Dispatch `/api/method/<path>`

Routing `/api` (`api/__init__.py:API_URL_MAP`, `strict_slashes=False`, `merge_slashes=False`): prefix `/api`,
`/api/v1`, dan `/api/v2`. Rule v1 `"/method/<path:method>"` tanpa batasan method HTTP, jadi semua method HTTP
masuk ke `handle_rpc_call`. Path yang tidak cocok rule mana pun -> `raise frappe.DoesNotExistError` (tanpa pesan)
-> 404 `{"exc_type":"DoesNotExistError"}`. Method HTTP yang tidak diizinkan rule resource (mis. PATCH
`/api/resource/X`) -> `MethodNotAllowed` Werkzeug -> 405 HTML + `Allow: GET, POST, HEAD, QUERY`. [O]

`handle_rpc_call(method)` [O]:

1. `method = method.split("/")[0]` (`/api/method/ping/extra` -> `ping`).
2. `form_dict.cmd = method`; `handler.handle()`.
3. `handle()`: bila `cmd == "login"` tidak ada yang dieksekusi (login sudah dikerjakan `LoginManager` di
   `HTTPRequest`); selain itu `data = execute_cmd(cmd)`.
4. `execute_cmd(cmd)`:
   1. `override_whitelisted_method(cmd)` (hook; frappe hanya memetakan API file lama).
   2. Server Script tipe API (`get_server_script_map()["_api"]`) menang bila ada (DEV-4: Karat tidak menjalankan).
   3. `get_attr(cmd)`: tanpa titik -> `globals()` milik `handler.py` (contoh `ping`, `upload_file`,
      `download_file`, `logout`), dengan deprecation warning. Dengan titik -> `frappe.get_attr`: cek app prefix
      terpasang (`App {app} is not installed`, `AppNotInstalledError`), import modul, `getattr`.
      Exception apa pun dibungkus `throw("Failed to get method for command {cmd} with {str(e)}")` ->
      ValidationError 417.
   4. `is_whitelisted(fn)`: bukan whitelisted, atau Guest dan bukan `allow_guest` -> PermissionError 403 dengan
      pesan HTML `<p>You are not permitted to access this resource. Login to access</p><div>Function
      <strong>{fn.__module__}.{fn.__name__}</strong> is not whitelisted.</div>`, title `Method Not Allowed`.
      Pengecualian: whitelisted + Guest + `response.session_expired` -> `SessionExpired` 401.
      Guest pada method `allow_guest` non-`xss_safe`: semua nilai string form_dict disanitasi `sanitize_html`.
   5. `is_valid_http_method(fn)`: method HTTP tidak ada di daftar -> `throw_permission_error()` -> 403
      `Not permitted`.
   6. `frappe.call(fn, **form_dict)`: `get_newargs` membuang key yang bukan parameter (kecuali fungsi punya
      `**kwargs`), selalu membuang `ignore_permissions` dan `flags`. Lalu `validate_argument_types` (pydantic lax)
      mengoersi string ke tipe anotasi.
5. `handle()`: `if data is not None: frappe.response["message"] = data`. Bila `data` adalah `werkzeug.Response`,
   diteruskan apa adanya.
6. Kembali ke `api.handle`: `if data is not None: frappe.response["data"] = data` (tidak terjadi untuk RPC karena
   `handle()` mengembalikan None), lalu `build_response("json")`.

Jawaban untuk method yang tidak ada (semua 417, `exc_type` ValidationError) [O]:

| Path | Pesan `_server_messages` |
| --- | --- |
| `frappe.nope.x` | `Failed to get method for command frappe.nope.x with No module named 'frappe.nope'` |
| `frappe.client.nope` | `Failed to get method for command frappe.client.nope with module 'frappe.client' has no attribute 'nope'` |
| `foo.bar.baz` | dua pesan: `App foo is not installed`, lalu `Failed to get method for command foo.bar.baz with App foo is not installed` |
| `foo` (tanpa titik) | `Failed to get method for command foo with 'foo'` |

Kasus lain [O]: `execute_cmd` (ada, tidak whitelisted) -> 403; `karat_fixtures.setup.after_install` -> 403
not-whitelisted; `frappe.utils.now` -> 403 dan pesannya memakai modul asli `frappe.utils.data.now`;
`frappe`, `frappe.client`, `frappe.desk` (menunjuk modul) -> **500** `AttributeError` tanpa `_server_messages`
(bug upstream). Argumen wajib hilang -> **500** `TypeError` (`get_count() missing 1 required positional argument:
'doctype'`). Tipe argumen salah -> 417 `FrappeTypeError` (`Argument 'doctype' in 'frappe.client.get_count' should
be of type 'str' but got 'list' instead.`), tanpa `_server_messages`.

RPC lama lewat `cmd` [O]: `POST /api/method/frappe.client.get_count` dengan body `cmd=ping` -> `{"message":"pong"}`;
`GET /desk?cmd=frappe.client.get_count&doctype=User` -> JSON `{"message":4}`. Desk masih mengirim `cmd=login`
di body `POST /api/method/login` (HAR), dan cabang `cmd` itulah yang sebenarnya melayani login.

### 2.6 Method HTTP yang diizinkan, termasuk QUERY

- `auth.py`: `SAFE_HTTP_METHODS = {GET, HEAD, OPTIONS, QUERY}`, `UNSAFE_HTTP_METHODS = {POST, PUT, DELETE, PATCH}`. [S]
- `@whitelist()` tanpa `methods` -> `("GET","POST","PUT","DELETE","QUERY")`. Dengan `methods` string/list ->
  tuple; bila mengandung GET dan tidak mengandung QUERY, QUERY ditambahkan. PATCH, HEAD, OPTIONS tidak pernah
  otomatis. [S, efeknya O]
- Werkzeug/gunicorn tidak memvalidasi nama method; `QUERY` dan bahkan `FOO` diterima sampai ke Frappe. `FOO
  /api/method/ping` -> 403 `Not permitted`. `HEAD /api/method/ping` -> 403 (HEAD tidak ada di daftar). [O]
- `OPTIONS` apa pun -> 200, body kosong, `Content-Type: text/plain; charset=utf-8`, Cache-Control no-store, tanpa
  Set-Cookie (HTTPRequest tidak dibuat). [O]
- Path non-`/api` dengan method selain GET/HEAD/POST (mis. `PUT /desk`) -> 404 HTML Werkzeug "The requested URL was
  not found on the server...", **dengan** Set-Cookie Guest. [O]
- QUERY: aman, jadi tidak ada cek CSRF dan transaksi di-rollback. Desk v16 memakai QUERY + form body untuk
  `frappe.desk.reportview.get` dan `frappe.model.utils.user_settings.save` (HAR). `user_settings.save` menulis ke
  Redis (`_user_settings`), bukan DB, sehingga rollback tidak menghilangkannya. [O untuk HAR, S untuk Redis]
- CSRF (detail di catatan auth): hanya method tak-aman, hanya bila session punya `csrf_token` (Guest tidak), token
  dari header `X-Frappe-CSRF-Token` atau `form_dict.csrf_token`, atau Referer/Origin di `allowed_referrers`.
  Gagal -> 400 `CSRFTokenError` `Invalid Request`, traceback dimatikan (`flags.disable_traceback`). [O]

### 2.7 Amplop respons sukses (`build_response` + `as_json`)

- `frappe.local.response` dimulai sebagai `{"docs": []}` (`init`). Handler dan kode lain menambah key apa pun.
  `build_response` menghapus `docs` bila kosong. [O]
- Tipe respons dipilih `frappe.response.type or "json"` (`csv`, `txt`, `download`, `pdf`, `page`, `redirect`,
  `binary` untuk kasus khusus). [S]
- `as_json`: `make_logs()`; status = `response.http_status_code` bila ada (lalu key itu dihapus), default 200;
  `mimetype = "application/json"` (Content-Type persis `application/json`, tanpa charset); body
  `orjson_dumps(response, default=json_handler)`. [O]
- `_make_logs_v1` menambahkan, dalam urutan ini: `_exc_source` dan `exc` (hanya bila `error_log` dan traceback
  diizinkan), `_server_messages` (bila `message_log`), `_debug_messages` (bila `debug_log` dan traceback
  diizinkan), `_error_message` (bila `flags.error_message`). [S, `exc` dan `_server_messages` O]
- Semua key ada di **top-level**, sejajar dengan `message`/`data`. Contoh [O]:
  - `ping` -> `{"message":"pong"}`.
  - `get_list_settings` (mengembalikan None) -> `{}`.
  - `getdoc` dokumen tidak ada -> `{"message":[]}` (DoesNotExistError ditelan, pesan terakhir dibersihkan).
  - `getdoc` dokumen ada -> `{"docs":[...],"docinfo":{...},"_link_titles":{}}` tanpa `message`.
  - `savedocs` -> `{"docs":[...],"docinfo":{...},"_server_messages":"[...Saved...]"}` tanpa `message`.
  - `get_session_default_values` -> `{"message":"[]"}` (string berisi JSON, bukan array).
  - login -> `{"message":"Logged In","home_page":"desk","full_name":"Administrator"}`.
  - session kedaluwarsa -> `{"session_expired":1,"message":"pong"}` (key `session_expired` lebih dulu karena diset
    saat resume session).
  - `/api/resource/...` -> `{"data":...}`; `/api/v2/method/ping` -> `{"data":"pong"}`.
- Urutan key = urutan penyisipan dict Python (DEV-3 mengizinkan beda, tetapi meniru itu murah).
- `_server_messages` berlapis dua: `orjson.dumps([orjson.dumps(m).decode() for m in message_log])`, jadi string
  JSON berisi array string JSON. Tiap pesan dibuat `msgprint`; urutan key [O]:
  `message`, `as_table` (selalu ada untuk string karena `str` adalah `Sequence`; `as_list` menggantikannya bila
  diminta), `title` (default `"Message"`), `indicator` (bila diberikan, atau `"red"` bila `raise_exception`),
  `is_minimizable`, `alert` (`1`), `raise_exception` (`1`), `__frappe_exc_id` (56 hex acak), `primary_action`,
  `wide`. Contoh savedocs: `{"message":"Saved","as_table":false,"title":"Message","indicator":"green","alert":1}`.
  Contoh throw: `{"message":"...","as_table":false,"title":"Message","indicator":"red","raise_exception":1,"__frappe_exc_id":"<EXC_ID>"}`.
  `msgprint` biasa tanpa indicator (mandatory): `{"message":"Error: Value missing for KT Simple: Title","as_table":false,"title":"Message"}`.
  Pesan di-`clean_html` kecuali `allow_dangerous_html`. [S untuk clean_html]

### 2.8 Encoder JSON (`orjson_dumps` + `json_handler`) [O]

orjson dengan `OPT_PASSTHROUGH_DATETIME | OPT_NON_STR_KEYS`; tipe yang tidak dikenal orjson masuk `json_handler`:

| Nilai Python | JSON |
| --- | --- |
| `datetime.datetime` naive | `str()`: `"2026-12-07 10:00:00"` bila mikrodetik 0, `"2026-12-07 10:00:00.123400"` selain itu (selalu 6 digit) |
| `datetime.datetime` aware | `"2026-01-01 00:00:00+00:00"` |
| `datetime.date` | `"2026-12-07"` |
| `datetime.time` | `"09:05:00"`, `"09:05:00.000010"` |
| `datetime.timedelta` (kolom TIME) | `format_timedelta`: `"12:34:56"`, `"9:05:07"` (jam tanpa nol depan), `"1:02:3.5"` (detik pecahan tidak dipad), `"0:00:1e-06"`, `"-1:00:00"`, `"-2:30:00"` untuk -1j30m (floor divmod), `"26:00:5.00001"`, `"838:59:59"` |
| `Decimal` | `float()` |
| `int`, `bool`, `None`, `str` | native; `True` -> `true`; `None` -> `null`; UTF-8 mentah, tanpa escape `\uXXXX`, tanpa escape HTML |
| `float` | shortest round-trip; `100.0` tetap `100.0`, `-0.0`, `0.30000000000000004`; NaN dan Infinity -> `null` |
| `float` besar/kecil | `1e+16`, `1.5e+300`, `1.2345678901234568e+17`, `1000000000000000.0`, `9007199254740992.0`, `0.00001`, `0.0000123`, `1e-6`, `1e-7`, `5e-324`, `-1e+16` |
| key dict non-string | dijadikan string (`{1: x}` -> `{"1": x}`) |
| set, tuple, iterable | list |
| `Document` | `__json__()` = `as_dict(no_nulls=True)` |
| objek lain | `TypeError` -> 500 |

Aturan float yang cocok dengan semua sampel: format **ryu** (seperti `serde_json`) tetapi pangkat positif ditulis
dengan `+` (`1e+16`, bukan `1e16`). Ambang notasi ilmiah sama dengan ryu (desimal biasa untuk eksponen desimal
-5 < k <= 16). Ini berbeda dari `repr()` Python untuk angka kecil (`repr(0.00001) == "1e-05"`). Bila orjson gagal
(mis. int > 64 bit), fallback `json.dumps(obj, default=...)` dengan separator `", "`/`": "` [S].

Encoder lain yang perlu dibedakan (koreksi gaps C1/C2, keputusan D-11): boot payload **tidak** memakai
`frappe.as_json`, melainkan `orjson_dumps` yang sama dengan respons API (`www/desk.html:66`). `frappe.as_json`
dipakai dalam dua bentuk: kompak terurut `as_json(obj, indent=None, separators=(",", ":"))` untuk
`tabSessions.sessiondata` dan `Version.data`, serta default `json.dumps(sort_keys=True, indent=1,
separators=(",", ": "), ensure_ascii=True)`. `json.dumps` default (`", "`/`": "`, `ensure_ascii`, tanpa sort)
dipakai `user_settings` dan `last_known_versions`. Float di keduanya memakai `repr()` Python (`1e+16`,
`1e-05`), non-ASCII di-escape `\uXXXX` huruf kecil. Port: `karat-core::json` (lihat
[interfaces.md](interfaces.md)), diuji terhadap fixture Python oracle. [O]

### 2.9 Header standar dan cookie (`process_response`)

Urutan pemrosesan [S]:

1. `Cache-Control: no-store,no-cache,must-revalidate,max-age=0` via `setdefault` untuk **semua** respons
   (JSON, HTML, error, OPTIONS, 404 site tak dikenal), kecuali endpoint sudah men-set (contoh `@http_cache`:
   `private,max-age=600` pada `frappe.client.is_document_amended`, hanya untuk GET). [O untuk default]
2. Header rate limiter (hanya bila `conf.rate_limit`).
3. `X-Frappe-Request-Id` (hanya bila `conf.monitor`). Oracle: tidak ada. [O]
4. CORS: hanya bila `conf.allow_cors` (atau `local.allow_cors`) dan request punya `Origin` yang diizinkan:
   `Access-Control-Allow-Credentials: true`, `Access-Control-Allow-Origin: <origin>`, `Vary: Origin`; OPTIONS
   ditambah `Access-Control-Allow-Methods`, `Access-Control-Allow-Headers`, `Access-Control-Max-Age: 86400`
   (bila bukan developer_mode). Oracle: tidak dikonfigurasi.
5. Status 401/403 dan `OAuth Settings.show_protected_resource_metadata` = 1 (nilai oracle: 1) ->
   `WWW-Authenticate: Bearer resource_metadata="{scheme}://{netloc}/.well-known/oauth-protected-resource"`, dengan
   netloc dari `request.url` (lewat nginx: `oracle.localhost` tanpa port). [O]
6. `frappe.local.response_headers` (header kustom handler).
7. Cookie di-flush hanya bila tidak ada `public` di Cache-Control dan `local.cookie_manager` ada.
8. `DEV_SERVER` -> no-cache dipaksa.

Cookie [O]:

- `sid` di-set ulang di **setiap** respons yang melewati `HTTPRequest` (sliding expiry):
  `sid=<SID>; Expires=<now+Max-Age, RFC 1123 GMT>; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`.
  612000 = `session_expiry` "170:00" (System Settings). Guest: `sid=Guest`.
- `system_user`, `full_name`, `user_id`, `user_lang`, `user_image` di-set `Path=/; SameSite=Lax` tanpa
  Expires, **di-dedupe**: tidak dikirim bila cookie request sudah bernilai sama. `user_image` kosong tidak pernah
  dikirim (cookie absen dianggap `""`). Request pertama tanpa cookie (Guest): `sid=Guest`, `system_user=no`,
  `full_name=Guest`, `user_id=Guest`, `user_lang=en`.
- Nilai di-URL-quote (`quote(value.encode())`). `Secure` hanya bila `request.scheme == "https"` (gunicorn tanpa
  ProxyFix: selalu http di oracle). [S]
- Hapus cookie (`clear_cookies`): `<name>=; Expires=<sekarang-1 hari>; Path=/` tanpa HttpOnly/SameSite/Max-Age, untuk
  `full_name, user_id, sid, user_image, user_lang, system_user` (urutan dari `set()`, tidak stabil). Terjadi pada
  session kedaluwarsa dan `AuthenticationError`; pada session kedaluwarsa respons berisi **dua** Set-Cookie `sid`
  (`sid=Guest` lalu `sid=` kedaluwarsa).
- Tanpa Set-Cookie: OPTIONS, site tak dikenal, error sebelum `HTTPRequest` (body JSON rusak), login gagal 401
  (LoginManager gagal di konstruktor, sehingga `clear_cookies` di `handle_exception` tidak terpanggil karena
  `local.login_manager` belum ada).

Header dari nginx oracle, **bukan** Frappe (jangan ditiru di kontrak): `Server: nginx`, `X-Frame-Options`,
`Strict-Transport-Security`, `X-Content-Type-Options`, `X-XSS-Protection`, `Referrer-Policy`, `Vary:
Accept-Encoding` (gzip). Reason phrase gunicorn huruf besar (`417 EXPECTATION FAILED`) tidak bermakna.

Halaman HTML dari website renderer menambah `X-Page-Name`, `X-From-Cache`, dan `Link` preload. [O, detail di
catatan Desk]

### 2.10 Error: status dan bentuk body

`handle_exception(e)` [S, hasil O]:

1. `http_status_code = getattr(e, "http_status_code", 500)` (warisan kelas berlaku: `MandatoryError` ->
   `ValidationError` 417; `DoesNotExistError` 404 walau subkelas ValidationError; `DuplicateEntryError` ->
   `NameError` 409).
2. `respond_as_json = (Accept ada dan (is_ajax atau "application/json" in Accept)) or (path diawali "/api/" dan
   Accept tidak diawali "text")`. Curl default (`*/*`) di `/api` -> JSON. Navigasi browser ke `/api/...`
   (`Accept: text/html`) -> halaman HTML `ErrorPage` ("Server Error" / "Uncaught Exception" untuk 417, status
   tetap 417). [O]
3. JSON -> `report_error(status)`:
   - v1: bila traceback diizinkan: `errprint(traceback)` (masuk `error_log` -> `exc`) dan
     `response.exception = baris terakhir traceback`; selalu `response.exc_type = type(e).__name__`.
   - v2: `{"errors":[{"type":..., "exception"?:..., + field pesan terkait}]}`, pesan yang punya `__frappe_exc_id`
     sama dipindah dari `messages` ke error. [O satu contoh]
   - status respons = `http_status_code`.
4. Non-JSON: SessionStopped -> halaman 503; 401/403/404 -> `ErrorPage` dengan judul "Session Expired"/"Not
   Permitted"/"Not Found"; 429 -> rate limiter; lainnya -> "Server Error". Deadlock/timeout DB 500 -> 508 hanya di
   cabang non-JSON.
5. `AuthenticationError` (kelas persis) -> `clear_cookies()` bila `local.login_manager` ada.
6. Log Error Log snapshot bila status >= 500 atau developer_mode.

Traceback diizinkan (`is_traceback_allowed`) bila `frappe.db` ada dan (`DEV_SERVER` atau (System Settings
`allow_error_traceback` = 1 [oracle: 1] dan bukan `flags.disable_traceback` dan user adalah System User)), **dan**
status != 404 (kecuali `conf.logging`). Jadi: Administrator -> ada `exception` dan `exc`; Guest -> tidak; 404 ->
tidak; CSRF -> tidak. [O]

`exc` = string JSON berisi array string traceback (`"[\"Traceback (most recent call last):\\n ...\"]"`).
`exception` = baris terakhir traceback = `{modul}.{Kelas}: {str(e)}` untuk exception frappe
(`frappe.exceptions.MandatoryError: [KT Simple, <HASH>]: title`), `{Kelas}: {str(e)}` untuk builtin
(`TypeError: ...`). [O]

Peta status (dari `exceptions.py`) yang relevan:

| Kelas | Status | Baris |
| --- | --- | --- |
| `ValidationError` dan semua subkelas tanpa override (`MandatoryError`, `LinkValidationError`, `TimestampMismatchError`, `DataError`, `UniqueValidationError`, `CharacterLengthExceededError`, `DocstatusTransitionError`, `InvalidColumnName`, ...) | 417 | 24-25 |
| `FrappeTypeError` | 417 | 28-29 |
| `AuthenticationError` | 401 | 32-34 |
| `SessionExpired` | 401 | 37-38 |
| `PermissionError` | 403 | 41-42 |
| `DoesNotExistError`, `PageDoesNotExistError` | 404 | 45-54 |
| `NameError`, `DuplicateEntryError` | 409 | 57-58, 108 |
| `LinkExpired` | 410 | 318-321 |
| `UnsupportedMediaType` | 415 | 69-70 |
| `CSRFTokenError` dan `InvalidAuthorization*` | 400 | 82-84, 290-299 |
| `TooManyRequestsError`, `RateLimitExceededError` | 429 | 87-88, 140-141 |
| `SessionBootFailed` | 500 | 269-270 |
| `OutgoingEmailError` | 501 | 61-62 |
| `SessionStopped`, `ServiceUnavailableError`, `InReadOnlyMode`, `QueueOverloaded` | 503 | 65-66, 91-92, 264-266, 273-274 |
| `RequestToken` | 200 | 73-74 |
| `IncorrectSitePath` (subkelas Werkzeug `NotFound`) | 404 HTML Werkzeug | 204-205 |
| Exception lain (Python `TypeError`, `AttributeError`, error DB) | 500 | default |

Contoh body nyata ada di bagian 3.

### 2.11 Commit dan rollback

`sync_database()` (hanya jalur sukses) [O via penangkapan SQL]:

- `request.method in {POST, PUT, DELETE, PATCH}` atau `local.flags.commit` -> `db.commit(chain=True)`
  (`COMMIT AND CHAIN`).
- Selain itu (GET, HEAD, QUERY, OPTIONS) -> `db.rollback(chain=True)` (`ROLLBACK AND CHAIN`).
- Lalu, bila ada `local.session_obj`, `request.after_response.add(session.update)`.

Jalur error: `db.rollback(chain=True)` bila `local.db` ada; `session.update` tidak dijadwalkan.

Transaksi: mysqlclient `autocommit=False` (default driver) sehingga transaksi InnoDB dimulai implisit pada query
pertama; tidak ada `START TRANSACTION` eksplisit (kecuali read-only mode). Server oracle: `REPEATABLE-READ`,
`@@time_zone=SYSTEM` (UTC), `sql_mode=STRICT_TRANS_TABLES,ERROR_FOR_DIVISION_BY_ZERO,NO_AUTO_CREATE_USER,
NO_ENGINE_SUBSTITUTION`, `utf8mb4_unicode_ci`, MariaDB 11.8.9. Koneksi: `charset=utf8mb4`, `use_unicode`,
`local_infile=False`, `multi_statements=False`; Frappe tidak men-set `time_zone` atau `sql_mode` sesi. [O]

Pengecualian yang perlu diingat:

- Commit eksplisit di tengah request tetap berlaku walau request akhirnya error/GET: `LoginManager.fail`
  (log autentikasi gagal), `boot.get_notification_settings` set `flags.commit = True` saat membuat Notification
  Settings di GET `/desk`, `Session.update` (setelah respons, `commit(chain=True)` sendiri). [S]
- `commit()` menjalankan `before_commit` lalu `after_commit` callbacks (job `enqueue_after_commit`, realtime
  after-commit); `rollback()` me-reset `before_commit`/`after_commit` dan menjalankan `after_rollback`. [S]
- `sql_ddl` meng-commit dulu. Query implicit-commit (`ALTER`, `CREATE`, `DROP`, `TRUNCATE`, `START`, `BEGIN`)
  setelah ada tulis di transaksi -> `ImplicitCommitError`. Lebih dari 200.000 tulis per transaksi ->
  `TooManyWritesError`. [S]
- Bukti rollback [O]: POST insert KT Simple tanpa `title` mendapat nama hash (`[KT Simple, gttisd4aav]`) tetapi
  barisnya tidak ada di DB; SQL yang tercatat hanya `rollback and chain`.

### 2.12 after_request, after_response, teardown

- `after_request` hooks dipanggil dengan `(response, request)` di `finally`, hanya bila `local.initialised`
  (site berhasil di-init). Frappe: `monitor.stop` (no-op tanpa `conf.monitor`), `flow.launcher.add_to_page`
  (menyuntik `<script src=".../flow_launcher.bundle.js" defer data-island=... data-island-css=...>` sebelum
  `</body>` pada respons GET 200 `text/html` di root app yang diizinkan bila user boleh membaca `Flow Session`;
  HAR memuat `flow_launcher.bundle.*.js`, jadi shell `/desk` terkena). [S, efek di HAR O]
- `process_response` (2.9) berjalan setelah hook, jadi cookie juga ditulis pada respons error.
- Setelah body terkirim: `rate_limiter.update`, `recorder.dump`, antrean `request.after_response` (FIFO, callback
  baru yang ditambahkan callback lain ikut dijalankan), lalu `frappe.destroy()`. Exception di sini hanya di-log.
- `Session.update` (setelah respons): no-op untuk Guest; menulis hanya bila belum pernah, sudah >
  `min(expiry/2, 600)` = 600 detik sejak `last_updated`, atau data session diambil dari DB karena cache miss.
  Tulisan: `UPDATE tabSessions SET sessiondata, lastupdate WHERE sid = <sid_hash>`, `update_user_metadata`
  (`last_active`, `last_ip` di `tabUser`, dalam savepoint, error ditelan), `commit(chain=True)`, `hset session`.
  [S; `last_active` Administrator yang bergerak teramati O]
- `frappe.local` direset total di awal request berikutnya (`init(force=True)` -> `release_local`), jadi tidak ada
  state per request yang bocor antar request. `local.response`, `message_log`, `error_log`, `debug_log`, `flags`,
  `form_dict`, `session`, `cookie_manager`, `response_headers`, `request_cache` semuanya per request.

### 2.13 Tipe kolom per fieldtype dan konversi nilai DB -> JSON

`database/mariadb/mysqlclient.py:setup_type_map` (209-243; identik dengan varian PyMySQL `database.py:181-218`
kecuali `Check` ditulis `"4"` vs `4`) dan `Database.VARCHAR_LEN = 140`:

| Fieldtype | Kolom MariaDB | Nilai dari driver (O) | Setelah `get_valid_dict` | JSON (O kecuali ditandai) |
| --- | --- | --- | --- | --- |
| Int | `int(11)` NOT NULL DEFAULT 0 | int | int (cint bila bukan int) | `7` |
| Long Int | `bigint(20)` | int | int | `7` [S] |
| Check | `tinyint(4)` | int | `1 if cint(v) else 0` | `0`/`1` (bukan bool) |
| Currency, Float, Percent | `decimal(21,9)` NOT NULL DEFAULT 0 | **float** (konversi `float(teks)` langsung di driver, `FIELD_TYPE.NEWDECIMAL: float`) | float (flt bila bukan float) | `1000.5`, `0.0`, `51.0`, `12.345678901` |
| Duration | `decimal(21,9)` | float (detik) | tidak di-cast | float [S] |
| Rating | `decimal(3,2)` | float | tidak di-cast | `4.5` |
| Date | `date` | `datetime.date`; tanggal nol -> `None` | `""` -> None | `"2026-12-31"` |
| Datetime | `datetime(6)` | `get_datetime(teks)` -> `datetime`; `0000-00-00...`/`0001-01-01...` -> `None` | `""` -> None | `"2026-12-07 07:49:49.081963"` / `"2026-12-07 00:00:00"` |
| Time | `time(6)` | `datetime.timedelta` (bisa negatif atau > 24 jam) | `""` -> None | `format_timedelta` (2.8) [S untuk field, O untuk encoder] |
| Data, Link, Dynamic Link, Select, Read Only, Color, Icon, Phone, Autocomplete | `varchar(140)` | str / None | str; Read Only non-str -> cstr | `"Open"`, `""` tetap `""` |
| Text, Small Text, Password, Attach, Attach Image | `text` | str / None | str | string |
| Long Text, Code, Text Editor, Markdown Editor, HTML Editor, Signature, Barcode, Geolocation | `longtext` | str / None | str | string |
| JSON | `json` (alias longtext) | **str** (tidak di-parse) | dict -> `json.dumps(separators=(",",":"))` | string berisi JSON, bukan objek |
| kolom standar `name`, `owner`, `modified_by` | `varchar(140)` | str | | string |
| `creation`, `modified` | `datetime(6)` | datetime | | string datetime |
| `docstatus` | `tinyint(4)` NOT NULL | int | `DocStatus` (subkelas int) | `0` |
| `idx` | `int(11)` NOT NULL | int | | `0` |
| `name` autoincrement | `bigint` | int | | angka (bukan string) [S] |
| `_user_tags`, `_comments`, `_assign`, `_liked_by` | `text` | str / None | tidak di valid_fields | `_user_tags`/`_liked_by` hanya bila truthy di `as_dict` |

Aturan null [O]:

- Kolom NULL -> Python `None`. Dokumen yang dimasukkan ke respons **sebagai objek Document** di-serialisasi via
  `__json__` = `as_dict(no_nulls=True)` -> key bernilai `None` **dihapus** (anak tabel juga). Terjadi pada
  `getdoc` (`docs`) dan `/api/resource/<dt>/<name>` v1 (`data`).
- `as_dict()` eksplisit mempertahankan `null`: `savedocs` (`send_updated_docs`), `/api/v2/document/...`.
- String kosong `""` tidak pernah dibuang dan disimpan sebagai `''` (bukan NULL) untuk Data/Text Editor.
- Urutan key dokumen: `name, owner, creation, modified, modified_by, docstatus, idx`, lalu field data sesuai urutan
  meta, lalu (child) `parent, parentfield, parenttype`, lalu `doctype`, lalu tabel anak, lalu `_user_tags`/
  `_liked_by`/`__islocal`/`__onload`/`__run_link_triggers`/`__unsaved` bila truthy.

Bukti dari oracle, dokumen seed (`/api/resource/KT Simple/kt-simple-seed-1`, v1, null dibuang):

```json
{"data":{"name":"kt-simple-seed-1","owner":"Administrator","creation":"2026-12-07 07:49:49.081963","modified":"2026-12-07 07:49:49.081963","modified_by":"Administrator","docstatus":0,"idx":0,"title":"Alpha","qty":1,"rate":1000.5,"amount":0.0,"status":"Open","doctype":"KT Simple"}}
```

v2 (`/api/v2/document/KT Simple/kt-simple-seed-1`, null dipertahankan):

```json
{"data":{"name":"kt-simple-seed-1","owner":"Administrator","creation":"2026-12-07 07:49:49.081963","modified":"2026-12-07 07:49:49.081963","modified_by":"Administrator","docstatus":0,"idx":0,"title":"Alpha","qty":1,"rate":1000.5,"amount":0.0,"status":"Open","posting_date":null,"user":null,"notes":null,"secret_note":null,"doctype":"KT Simple"}}
```

`getdoc` (`frappe.desk.form.load.getdoc?doctype=KT Simple&name=kt-simple-seed-1`), 200:

```json
{"docs":[{"name":"kt-simple-seed-1","owner":"Administrator","creation":"2026-12-07 07:49:49.081963","modified":"2026-12-07 07:49:49.081963","modified_by":"Administrator","docstatus":0,"idx":0,"title":"Alpha","qty":1,"rate":1000.5,"amount":0.0,"status":"Open","doctype":"KT Simple"}],"docinfo":{"user_info":{"Administrator":{"fullname":"Administrator","image":null,"name":"Administrator","email":"admin@example.com","time_zone":"Asia/Jakarta"}},"comments":[],"share_logs":[],"assignment_logs":[],"attachment_logs":[],"info_logs":[],"like_logs":[],"workflow_logs":[],"doctype":"KT Simple","name":"kt-simple-seed-1","attachments":[],"communications":[],"automated_messages":[],"versions":[],"assignments":[],"permissions":{"select":1,"read":1,"write":1,"create":1,"delete":1,"submit":0,"cancel":1,"amend":1,"print":1,"email":1,"report":1,"import":0,"export":1,"share":1},"shared":[],"views":[],"additional_timeline_content":[],"milestones":[],"is_document_followed":null,"tags":"","document_email":null},"_link_titles":{}}
```

Catat: di dalam `docinfo` (dict biasa) `null` tetap ada (`"image":null`); hanya objek Document yang no_nulls.

Konversi driver yang diuji langsung di console oracle (`frappe.db.sql(..., as_dict=True)`) [O]:

```text
cast('12:34:56' as time(6))            -> timedelta(seconds=45296)          -> "12:34:56"
cast('01:02:03.500000' as time(6))     -> timedelta(seconds=3723, us=500000) -> "1:02:3.5"
cast('-01:00:00' as time(6))           -> timedelta(days=-1, seconds=82800)  -> "-1:00:00"
cast('838:59:59' as time)              -> timedelta(days=34, seconds=82799)  -> "838:59:59"
cast('2026-12-07' as date)             -> date(2026,12,7)                    -> "2026-12-07"
cast('0000-00-00' as date)             -> None
cast('0000-00-00 00:00:00' as datetime)-> None
cast('2026-12-07 10:00:00.000000' as datetime(6)) -> datetime(2026,12,7,10,0) -> "2026-12-07 10:00:00"
cast('2026-12-07 10:00:00.123400' as datetime(6)) -> "2026-12-07 10:00:00.123400"
cast('1000.500000000' as decimal(21,9))-> 1000.5 (float)
cast('0' as decimal(21,9))             -> 0.0
cast('123456789012.123456789' as decimal(21,9)) -> 123456789012.12346 (presisi hilang)
cast(5 as decimal(5,0))                -> 5.0 (tetap float)
cast(1 as unsigned), 1=1               -> 1 (int)
json_object('k', 1)                    -> '{"k": 1}' (str)
```

Single DocType (`tabSingles`, kolom `value` text) di-cast per fieldtype meta (`get_singles_dict(cast=True)`),
tetapi field standar yang bukan field meta tidak di-cast. Akibatnya `idx` keluar sebagai **string** [O]:

```json
{"data":{"name":"KT Single","owner":"Administrator","modified":"2026-12-07 07:49:48.112839","modified_by":"Administrator","docstatus":0,"idx":"0","max_items":0,"enabled":0,"rate":0.0,"doctype":"KT Single"}}
```

Nilai dari tulis (bukan baca ulang): respons POST insert memakai nilai in-memory, bukan nilai DB [O]. Contoh body
`{"rate":"12.3456789012","qty":"7","posting_date":"2026-12-31"}` -> respons `"qty":7` (cint),
`"rate":12.3456789012` (flt, belum dibulatkan ke 9 desimal), `"posting_date":"2026-12-31"` (string apa adanya);
baca ulang dari DB -> `"rate":12.345678901`. Ini relevan untuk respons `savedocs` di M1.

---

## 3. Contoh request/response nyata dari oracle

Semua diambil 2026-12-07 lewat `http://127.0.0.1:8020` (`Host: oracle.localhost`) kecuali disebut "langsung
gunicorn". Header nginx (`Server`, `Date`, `Connection`, `X-Frame-Options`, `Strict-Transport-Security`,
`X-Content-Type-Options`, `X-XSS-Protection`, `Referrer-Policy`, `Vary`) dihilangkan kecuali disebut. `sid`
disamarkan `<SID>`, `__frappe_exc_id` -> `<EXC_ID>`, traceback -> `<TRACEBACK-JSON>`.

### 3.1 GET `/api/method/ping` tanpa cookie (Guest)

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 18
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=Guest; Expires=Mon, 14 Dec 2026 05:50:24 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=no; Path=/; SameSite=Lax
Set-Cookie: full_name=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=Guest; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax

{"message":"pong"}
```

`POST` dan `QUERY` menghasilkan respons identik (Guest tidak punya csrf_token, jadi POST lolos).

### 3.2 POST `/api/method/login` (JSON)

```http
POST /api/method/login
Content-Type: application/json

{"usr":"Administrator","pwd":"<REDACTED>"}
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 70
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 05:50:48 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=yes; Path=/; SameSite=Lax
Set-Cookie: full_name=Administrator; Path=/; SameSite=Lax
Set-Cookie: user_id=Administrator; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax

{"message":"Logged In","home_page":"desk","full_name":"Administrator"}
```

Request berikutnya dengan cookie lengkap hanya menerima `Set-Cookie: sid=...` (cookie lain di-dedupe).

### 3.3 Login gagal (401)

```http
HTTP/1.1 401 UNAUTHORIZED
Content-Type: application/json
Content-Length: 72
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"

{"message":"Invalid login credentials","exc_type":"AuthenticationError"}
```

Tanpa Set-Cookie dan tanpa `_server_messages`.

### 3.4 Method tidak ada, Guest (417)

```http
GET /api/method/frappe.nope.x
Accept: application/json
```

```http
HTTP/1.1 417 EXPECTATION FAILED
Content-Type: application/json
Content-Length: 363
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=Guest; ... (lima cookie Guest seperti 3.1)

{"exc_type":"ValidationError","_server_messages":"[\"{\\\"message\\\":\\\"Failed to get method for command frappe.nope.x with No module named 'frappe.nope'\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<EXC_ID>\\\"}\"]"}
```

App tidak terpasang (`/api/method/foo.bar.baz`) menghasilkan dua pesan:

```json
{"exc_type":"ValidationError","_server_messages":"[\"{\\\"message\\\":\\\"App foo is not installed\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<EXC_ID>\\\"}\",\"{\\\"message\\\":\\\"Failed to get method for command foo.bar.baz with App foo is not installed\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<EXC_ID>\\\"}\"]"}
```

### 3.5 Method tidak ada, Administrator (417, dengan traceback)

```http
HTTP/1.1 417 EXPECTATION FAILED
Content-Type: application/json
Content-Length: 2470
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 06:04:03 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax

{"exception":"frappe.exceptions.ValidationError: Failed to get method for command frappe.client.nope with module 'frappe.client' has no attribute 'nope'","exc_type":"ValidationError","exc":"<TRACEBACK-JSON>","_server_messages":"[\"{\\\"message\\\":\\\"Failed to get method for command frappe.client.nope with module 'frappe.client' has no attribute 'nope'\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<EXC_ID>\\\"}\"]"}
```

Awal nilai `exc` yang disamarkan: `"[\"Traceback (most recent call last):\\n  File \\\"apps/frappe/frappe/handler.py\\\", line 78, in execute_cmd\\n ...`.

### 3.6 DoesNotExistError (404, tanpa traceback walau Administrator)

```http
GET /api/resource/KT%20Simple/does-not-exist
```

```http
HTTP/1.1 404 NOT FOUND
Content-Type: application/json
Content-Length: 318
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; ...

{"exc_type":"DoesNotExistError","_server_messages":"[\"{\\\"message\\\":\\\"KT Simple does-not-exist not found\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<EXC_ID>\\\"}\"]"}
```

DocType tidak ada (`/api/resource/No%20Such%20Doctype`): 404, pesan `DocType No Such Doctype not found`.
Route `/api` tidak dikenal (`/api/nonexistent`): 404 `{"exc_type":"DoesNotExistError"}` (Content-Length 32).

### 3.7 ValidationError mandatory (417)

```http
POST /api/resource/KT%20Simple
Content-Type: application/json
X-Frappe-CSRF-Token: <CSRF>

{"qty":1}
```

```http
HTTP/1.1 417 EXPECTATION FAILED
Content-Type: application/json
Content-Length: 1233
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; ...

{"exception":"frappe.exceptions.MandatoryError: [KT Simple, <HASH>]: title","exc_type":"MandatoryError","exc":"<TRACEBACK-JSON>","_server_messages":"[\"{\\\"message\\\":\\\"Error: Value missing for KT Simple: Title\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\"}\"]"}
```

### 3.8 CSRF (400)

POST tanpa header CSRF, atau dengan token salah, pada session Administrator:

```http
HTTP/1.1 400 BAD REQUEST
Content-Type: application/json
Content-Length: 296
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; ...

{"exc_type":"CSRFTokenError","_server_messages":"[\"{\\\"message\\\":\\\"Invalid Request\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<EXC_ID>\\\"}\"]"}
```

### 3.9 PermissionError (403)

`GET /api/method/frappe.handler.logout` (whitelist POST saja), Administrator:

```http
HTTP/1.1 403 FORBIDDEN
Content-Type: application/json
Content-Length: 1935
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"
Set-Cookie: sid=<SID>; ...

{"exception":"frappe.exceptions.PermissionError: Not permitted","exc_type":"PermissionError","exc":"<TRACEBACK-JSON>","_server_messages":"[\"{\\\"message\\\":\\\"Not permitted\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<EXC_ID>\\\"}\"]"}
```

`GET /api/method/frappe.utils.now` (tidak whitelisted): 403,
`"exception":"frappe.exceptions.PermissionError: <p>You are not permitted to access this resource. Login to access</p><div>Function <strong>frappe.utils.data.now</strong> is not whitelisted.</div>"`,
pesan sama dengan `"title":"Method Not Allowed"`.

### 3.10 TypeError dan FrappeTypeError

```http
GET /api/method/frappe.client.get_count          (tanpa doctype)
HTTP/1.1 500 INTERNAL SERVER ERROR
Content-Type: application/json
Content-Length: 1104

{"exception":"TypeError: get_count() missing 1 required positional argument: 'doctype'","exc_type":"TypeError","exc":"<TRACEBACK-JSON>"}
```

```http
QUERY /api/method/frappe.client.get_count
Content-Type: application/json

{"doctype":["a"]}

HTTP/1.1 417 EXPECTATION FAILED
Content-Type: application/json

{"exception":"frappe.exceptions.FrappeTypeError: Argument 'doctype' in 'frappe.client.get_count' should be of type 'str' but got 'list' instead.","exc_type":"FrappeTypeError","exc":"<TRACEBACK-JSON>"}
```

### 3.11 Body JSON rusak (417, sebelum session)

```http
QUERY /api/method/frappe.client.get_count?doctype=User
Content-Type: application/json
Cookie: sid=<SID Administrator>

{bad

HTTP/1.1 417 EXPECTATION FAILED
Content-Type: application/json
Content-Length: 296
Cache-Control: no-store,no-cache,must-revalidate,max-age=0

{"exc_type":"DataError","_server_messages":"[\"{\\\"message\\\":\\\"Invalid request body\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<EXC_ID>\\\"}\"]"}
```

### 3.12 Session kedaluwarsa

Cookie `sid` berformat valid tetapi tidak dikenal:

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 38
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=Guest; Expires=Mon, 14 Dec 2026 05:57:14 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=no; Path=/; SameSite=Lax
Set-Cookie: full_name=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=Guest; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax
Set-Cookie: user_image=; Expires=Sun, 06 Dec 2026 03:57:14 GMT; Path=/
Set-Cookie: user_lang=; Expires=Sun, 06 Dec 2026 03:57:14 GMT; Path=/
Set-Cookie: system_user=; Expires=Sun, 06 Dec 2026 03:57:14 GMT; Path=/
Set-Cookie: full_name=; Expires=Sun, 06 Dec 2026 03:57:14 GMT; Path=/
Set-Cookie: sid=; Expires=Sun, 06 Dec 2026 03:57:14 GMT; Path=/
Set-Cookie: user_id=; Expires=Sun, 06 Dec 2026 03:57:14 GMT; Path=/

{"session_expired":1,"message":"pong"}
```

Method non-guest dengan session kedaluwarsa (`getdoc`, XHR): 401 `{"session_expired":1,"exc_type":"SessionExpired"}`.

### 3.13 Header `Authorization` tidak valid

`Authorization: token abc:def` -> 401, `WWW-Authenticate`, lima cookie Guest + enam cookie hapus,
body `{"exc_type":"AuthenticationError"}`. Header satu bagian (`Authorization: garbage`) diabaikan -> 200 pong.

### 3.14 Site tidak dikenal (langsung gunicorn `backend:8000`)

```http
GET /api/method/ping HTTP/1.1
Host: unknown.localhost

HTTP/1.1 404 NOT FOUND
Server: gunicorn
Content-Type: text/html; charset=utf-8
Content-Length: 120
Cache-Control: no-store,no-cache,must-revalidate,max-age=0

<!doctype html>
<html lang=en>
<title>404 Not Found</title>
<h1>Not Found</h1>
<p>unknown.localhost does not exist.</p>
```

Body persis: lima baris di atas, masing-masing diakhiri `\n` (120 byte untuk `unknown.localhost`). Sama untuk
`Accept: application/json`, untuk path `/desk`, untuk `Host: localhost` (walau `default_site`), dan untuk
`X-Frappe-Site-Name: nope.localhost` (`<p>nope.localhost does not exist.</p>`). `Host: unknown.localhost` +
`X-Frappe-Site-Name: oracle.localhost` -> 200 pong.

### 3.15 Method HTTP dan routing

| Request | Respons [O] |
| --- | --- |
| `OPTIONS /api/method/ping` | 200, `Content-Type: text/plain; charset=utf-8`, `Content-Length: 0`, Cache-Control no-store, tanpa cookie |
| `HEAD /api/method/ping` | 403 PermissionError |
| `FOO /api/method/ping` (langsung gunicorn) | 403 `{"exc_type":"PermissionError","_server_messages":"[...Not permitted...]"}` |
| `PATCH /api/resource/KT%20Simple` | 405 `text/html; charset=utf-8`, `Allow: GET, POST, HEAD, QUERY`, body Werkzeug `<!doctype html>\n<html lang=en>\n<title>405 Method Not Allowed</title>\n<h1>Method Not Allowed</h1>\n<p>The method is not allowed for the requested URL.</p>\n`, Set-Cookie sid |
| `PUT /desk` (langsung gunicorn) | 404 HTML Werkzeug "The requested URL was not found on the server. ..." + cookie Guest |
| `GET /api/method/ping/extra` | 200 pong |
| `GET /api/v1/method/ping` | 200 `{"message":"pong"}` |
| `GET /api/v2/method/ping` | 200 `{"data":"pong"}` |
| `GET /api/v2/method/frappe.client.nope` | 417 `{"errors":[{"type":"ValidationError","exception":"<tb>","message":"Failed to get method frappe.client.nope with module 'frappe.client' has no attribute 'nope'","as_table":false,"title":"Message","indicator":"red"}]}` |
| `GET /api/method/frappe.client.nope`, `Accept: text/html` | 417 `text/html; charset=utf-8`, halaman `ErrorPage` (judul `Error`, isi "Server Error"/"Uncaught Exception"), header `X-Page-Name: error`, `X-From-Cache: False`, `Link: ...preload...` |

### 3.16 Insert sukses (commit) dan baca ulang

```http
POST /api/resource/KT%20Simple
Content-Type: application/json
X-Frappe-CSRF-Token: <CSRF>

{"title":"research-lifecycle-1","qty":"7","rate":"12.3456789012","posting_date":"2026-12-31","notes":"","secret_note":"","status":"Closed"}
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 355
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; ...

{"data":{"name":"jqm4puca6d","owner":"Administrator","creation":"2026-12-07 10:56:05.456868","modified":"2026-12-07 10:56:05.456868","modified_by":"Administrator","docstatus":0,"idx":0,"title":"research-lifecycle-1","qty":7,"rate":12.3456789012,"amount":0.0,"status":"Closed","posting_date":"2026-12-31","notes":"","secret_note":"","doctype":"KT Simple"}}
```

Status 200 (bukan 201). Baca ulang v1: `"rate":12.345678901` dan field lain sama. DB: `notes` dan `secret_note`
berisi `''` (bukan NULL).

---

## 4. Query DB yang terlibat

Ditangkap dengan menjalankan `frappe.app.application` asli lewat Werkzeug test client di dalam container backend
dan mencegat `MySQLdb.cursors.BaseCursor.execute` (cache Redis sudah hangat) [O]:

| Request | SQL berurutan |
| --- | --- |
| `GET /api/method/ping` (Guest atau Administrator) | `rollback and chain` (satu-satunya; session, user, installed_apps, System Settings dari Redis) |
| `GET getdoc KT Simple/kt-simple-seed-1` (pertama di proses) | `SELECT module, custom, is_tree FROM tabDocType WHERE name=...` (import controller, sekali per proses); `SELECT * FROM tabKT Simple WHERE name = ...`; 12 query docinfo (Communication, Comment, File, Version, ToDo, Permission Type, DocShare, Milestone, Document Follow, Tag Link, Email Account, User); `SELECT tabDocType.name, tabModule Def.app_name ...` (peta app untuk monitor, sekali per proses); `rollback and chain` |
| `GET getdoc` (kedua) | `SELECT * FROM tabKT Simple ...`; 9 query docinfo; `rollback and chain` |
| `POST /api/resource/KT Simple` sukses | `SELECT module, custom, is_tree FROM tabDocType ...`; `INSERT INTO tabKT Simple (name, owner, creation, modified, modified_by, docstatus, idx, title, qty, rate, amount, status, posting_date, user, notes, secret_note) VALUES (...)`; ...; `commit and chain` |
| `POST /api/resource/KT Simple` tanpa title | `rollback and chain` (validasi gagal sebelum INSERT) |
| `QUERY frappe.client.get_count` | `SELECT perm_type, doc_type FROM tabPermission Type ...`; `SELECT COUNT(*) FROM (SELECT name FROM tabKT Simple) sq0`; `rollback and chain` |

Query lifecycle dari source yang muncul saat cache Redis dingin [S]:

1. Session resume: Redis `session` hash; miss -> `tabSessions` (kolom `user`, `sid`, `sessiondata`, `ipaddress`,
   `lastupdate`, `status`; oracle punya 45 baris). Detail di catatan auth.
2. User info: `get_cached_value("User", user, ["user_type","first_name","last_name","user_image"])`.
3. `get_installed_apps`: `db.get_global("installed_apps")` -> `tabDefaultValue` (`parent='__global'`,
   `defkey='installed_apps'`, nilai oracle `["frappe", "karat_fixtures"]`, string JSON). Dipanggil oleh
   `frappe.get_attr` untuk setiap dispatch method bertitik.
4. System Settings (singles): `log_api_requests` (oracle 0) di setiap request `/api`, `allow_error_traceback`
   (oracle 1) di jalur error, `session_expiry` (oracle `170:00`), `deny_multiple_sessions` (0).
5. OAuth Settings (singles) `show_protected_resource_metadata` (oracle 1) untuk respons 401/403.
6. Setelah respons (bila ambang terlewati): `UPDATE tabSessions SET sessiondata=..., lastupdate=... WHERE sid=<sid_hash>`,
   `UPDATE tabUser SET last_active=..., last_ip=...` (dalam savepoint), `COMMIT AND CHAIN`.

---

## 5. Kebutuhan M1

### 5.1 Wajib nyata

Alur slice (HAR): `GET /login`, `POST /api/method/login` (form body `cmd=login&usr=..&pwd=..`), `GET /desk` dan
sub-path, sekitar 10 method GET dengan `_=<timestamp>`, dua method `QUERY` dengan form body, `POST savedocs` form
body + CSRF, aset, socket.io. Yang harus nyata di lapisan lifecycle:

1. **Resolusi site** (FR-SITE-2): `X-Frappe-Site-Name` non-kosong > Host tanpa port; validasi
   `^[a-zA-Z0-9._-]+$`; site = direktori `<sites>/<site>/site_config.json`. Playwright Karat memakai
   `http://karat.localhost:8021`, jadi Host `karat.localhost:8021` -> `karat.localhost` (ada di `var/sites`).
   Site tak dikenal -> 404 HTML Werkzeug persis (3.14). Jangan memakai `default_site`.
2. **Config** (FR-SITE-1): urutan 2.3 termasuk override env `FRAPPE_DB_*`/`FRAPPE_REDIS_*`, default
   `db_host=127.0.0.1`, `db_port=3306`, `db_user<-db_name`, `db_name<-db_user`, `db_port` sebagai integer.
   `extra_config` tidak didukung (gagal keras bila ada).
3. **Pool per site + satu transaksi per request** (FR-SITE-3): begin di awal, commit hanya untuk
   POST/PUT/DELETE/PATCH sukses atau `ctx.flags.commit`, rollback untuk lainnya dan semua error. `savedocs`
   harus commit; `reportview.get` (QUERY) harus rollback.
4. **form_dict** persis 2.4: JSON eksklusif, query+form (form menang, key ganda ambil pertama), buang `_`, form
   di-parse untuk QUERY. Desk mengirim `application/x-www-form-urlencoded; charset=UTF-8` untuk QUERY/POST.
5. **Cabang `cmd`**: form_dict `cmd` dipakai sebelum routing `/api`. Minimal `cmd=login` (login page) harus
   menghasilkan respons login yang sama; implementasi umum (dispatch `cmd` ke registry) murah dan sebaiknya
   langsung dibuat.
6. **Method HTTP QUERY** diterima stack HTTP (hyper menerima extension method; routing axum harus `any`, lihat 7).
   Daftar method per method registry dengan aturan default `GET,POST,PUT,DELETE,QUERY` dan GET menambah QUERY;
   `savedocs` = `POST,PUT`.
7. **Amplop**: `message` hanya bila hasil non-None; key samping top-level (`docs`, `docinfo`, `_link_titles`,
   `_server_messages`, `user_settings`, `parent_dt`, `home_page`, `full_name`, `session_expired`); `docs`
   kosong dibuang; `Content-Type: application/json`; `Cache-Control` default no-store pada semua respons.
   Desk menjalankan `frappe.model.sync(data)` bila `data.docs || data.docinfo`, dan menggabungkan
   `data._link_titles`.
8. **`_server_messages`** dengan bentuk dan urutan key 2.7. Wajib untuk `savedocs`
   (`{"message":"Saved","as_table":false,"title":"Message","indicator":"green","alert":1}`), yang dipakai Desk
   untuk alert "Saved".
9. **Encoder JSON** 2.8: format datetime/date, DECIMAL -> f64 (`1000.5`, `0.0`), Int/Check -> integer, float
   `e+`, NaN -> null, UTF-8 mentah. Serialisasi Document dengan dua mode: `no_nulls` untuk getdoc,
   null-dipertahankan untuk savedocs.
10. **Cookie** pada setiap respons ber-session: `sid` sliding + dedupe cookie lain (detail di catatan auth;
    lifecycle hanya perlu titik flush di `process_response`, juga untuk respons error).
11. **Pemetaan error -> status + body v1** (2.10) di satu tempat, walau slice tidak memicu error: setiap error
    yang lolos menjadi 4xx/5xx dan menggagalkan acceptance, jadi bentuknya perlu benar sejak awal untuk debugging
    dan difftest.

Catatan acceptance: `request.js` memanggil `console.error` untuk setiap elemen `r.exc`, dan Chrome melaporkan
respons 4xx/5xx sebagai error console ("Failed to load resource", perlu dikonfirmasi lewat Playwright bahwa
pesan ini memang tertangkap). Maka selama slice tidak boleh ada respons 4xx/5xx dan tidak boleh ada key `exc`.

### 5.2 Boleh stub (tidak tersentuh slice), dengan bentuk persis

| Fitur | Perilaku stub di Karat M1 | Bentuk oracle yang ditiru / alasan aman | Dihapus di |
| --- | --- | --- | --- |
| Header `Authorization` dua bagian (token, basic, bearer) | Selalu gagal: 401 `{"exc_type":"AuthenticationError"}`, `WWW-Authenticate` (bila OAuth Settings flag 1), cookie Guest + enam cookie hapus | Identik dengan oracle untuk kredensial tidak valid (3.13). Desk tidak mengirim header ini. Satu bagian: diabaikan seperti oracle | M2 (FR-AUTH-3) |
| Halaman HTML `ErrorPage` untuk error non-JSON (`Accept: text/*` di `/api`, error di jalur website) | Status sama, body HTML minimal, Content-Type `text/html; charset=utf-8` | Desk selalu mengirim `Accept: application/json` + XHR, jadi tidak tersentuh. Bentuk body **tidak** sama: wajib dicatat juga di `docs/deviations.md` sampai renderer website ada | M4 |
| `maintenance_mode` | Bila truthy: tolak semua request dengan 503 `SessionStopped` (JSON/HTML sesuai 2.10) dan log | Oracle default melayani baca-saja; fixture tidak memakai maintenance. Bentuk sama dengan oracle saat `allow_reads_during_maintenance: 0` | FR-CLI-10/12 (M5) |
| `allow_cors`, `rate_limit`, `monitor`, `enable_frappe_logger`, `extra_config`, `read_from_replica`, `enable_db_statement_timeout` | Diabaikan, warning saat start bila ada di config | Tidak ada di config oracle maupun `var/sites` | M2-M5 sesuai fitur |
| System Settings `log_api_requests` | Tidak menulis API Request Log | Nilai fixture 0, tidak teramati | M5 |
| `/api/v2/*` | Tidak terdaftar -> 404 `{"exc_type":"DoesNotExistError"}` | Bentuk oracle untuk route `/api` tak dikenal; v2 sendiri tidak dipakai Desk slice | M2 (FR-API-2) |
| Server Script tipe API | Tidak dicari | DEV-4 | tidak (deviasi permanen sampai Q1) |
| `override_whitelisted_methods` | Peta statis kosong | Hanya API file lama di hooks frappe | M4 (File) |
| Pesan "method tidak ada" untuk path yang ada di Python tetapi belum di-port | 417 dengan pesan yang ditiru sebisanya (lihat 6.3) | Desk slice tidak memanggil method yang tidak di-port | bertahap sampai M6 |

Usulan baris untuk `docs/stubs.md` mengikuti tabel di atas (kolom "Endpoint / fitur", "Perilaku stub", "Dibuat"
= M1, "Dihapus di").

---

## 6. Jebakan dan kasus tepi

### 6.1 Site dan config

1. `default_site` mengundang salah paham: Frappe HTTP tidak memakainya, hanya CLI dan server realtime (untuk
   `localhost`/`127.0.0.1`). `var/sites/common_site_config.json` Karat berisi `default_site`; jangan dijadikan
   fallback untuk `http://127.0.0.1:8021`. Difftest ke Karat harus mengirim Host site yang benar.
2. `X-Frappe-Site-Name` dari klien dipercaya penuh. Di deployment multi-site, proxy wajib menimpanya (oracle:
   nginx menimpa).
3. Host case-sensitive dan titik akhir tidak dibuang. Jangan menormalkan.
4. Nama site ilegal -> 500 gunicorn polos (bug upstream). Usulan: Karat menjawab 404 seperti site tak dikenal dan
   mencatat deviasi, karena meniru crash tidak berguna dan jalur ini tidak terjangkau lewat nginx. Perlu keputusan
   (lihat open questions).
5. Override env mengalahkan `site_config.json`. Lingkungan dev yang kebetulan mengekspor `FRAPPE_DB_HOST` akan
   mengarahkan semua site ke host itu.
6. `encryption_key` bisa belum ada dan Frappe **menulisnya** ke `site_config.json` saat pertama butuh. Karat M1
   sebaiknya tidak menulis config; bila butuh dan tidak ada, gagal dengan error jelas.
7. `common_site_config` Karat (`scripts/karat-env.sh`) tidak punya `redis_cache`/`redis_queue`, sehingga default
   Frappe `redis://127.0.0.1:13311`/`11311` berlaku. Karat tidak boleh memakai Redis oracle (SPEC: larangan
   berbagi state).

### 6.2 Argumen dan dispatch

1. Body JSON menyembunyikan query string sepenuhnya; implementasi "gabung semua sumber" akan salah.
2. Key ganda: nilai pertama (perilaku `dict.update(MultiDict)`), bukan terakhir seperti banyak parser.
3. `_` dari jQuery selalu ada di GET Desk; bila tidak dibuang dan handler menolak parameter asing, slice gagal.
4. `cmd` di query/body membajak path. Request apa pun ke path non-API dengan `?cmd=...` menjadi RPC JSON.
5. Argumen dari query/form selalu string; handler harus mengoersi seperti pydantic lax (`"1"` -> 1, `"yes"`/`"true"`
   -> True untuk `int | bool`). Argumen wajib hilang -> **500** TypeError (bukan 417) dengan pesan gaya Python
   `{fn}() missing 1 required positional argument: '{arg}'`; tipe salah -> 417 FrappeTypeError tanpa
   `_server_messages`.
6. `ignore_permissions` dan `flags` selalu dibuang dari argumen method.
7. HEAD tidak otomatis diizinkan untuk method whitelisted (403), berbeda dengan konvensi HTTP umum.

### 6.3 Pesan "method tidak ada"

Pesan oracle bergantung pada struktur modul Python (`No module named 'x'` vs `module 'x' has no attribute 'y'`
vs `App x is not installed` dua pesan vs `'foo'` untuk tanpa titik). Karat tidak punya modul Python. Usulan:
bangkitkan daftar modul dan fungsi whitelisted dari `reference/frappe` saat build (path `.py` -> nama bertitik)
untuk menghasilkan teks yang sama pada kasus umum; kasus aneh (path menunjuk modul -> 500 AttributeError,
method ada tapi tidak whitelisted -> 403 dengan nama modul asli fungsi) dicatat sebagai deviasi atau dinormalkan di
difftest. FR-API-4 perlu keputusan seberapa jauh ini ditiru.

### 6.4 Respons dan encoder

1. Dua mode serialisasi dokumen (no_nulls vs null-dipertahankan) bergantung pada apakah handler menaruh objek
   Document atau `as_dict()` ke respons. Ini harus eksplisit per handler di Karat.
2. DECIMAL dari DB adalah float Python hasil `float(teks)`. Rust `str::parse::<f64>` juga correctly rounded, jadi
   parse dari teks desimal memberi bit yang sama. sqlx-mysql 0.9.1 (registry lokal, `types/float.rs:10-13`,
   `types/str.rs:25-44`) **menolak** decode DECIMAL sebagai `f64`, `String`, atau `&[u8]` lewat `try_get`; pilihan:
   `try_get_unchecked::<&str>` lalu `parse::<f64>()`, atau feature `rust_decimal` lalu `to_string().parse::<f64>()`.
   Jangan memakai `Decimal::to_f64()` (tidak dijamin correctly rounded). Nilai bulat tetap float: `5.0`, `51.0`,
   `0.0` (serde_json menulis `f64` 5.0 sebagai `5.0`, cocok).
3. `serde_json`/ryu menulis `1e16`, oracle `1e+16`. Perlu `Formatter` kustom (lihat 7).
4. Datetime: pecahan hilang bila mikrodetik 0, selalu 6 digit bila tidak. Tanggal/datetime nol dari DB -> null.
   Decoder chrono sqlx kemungkinan menolak `0000-00-00` (belum diuji); periksa nilai nol sebelum decode dan
   jadikan null.
5. Time adalah timedelta (bisa negatif, bisa > 24 jam) dan format JSON-nya punya quirk (jam tanpa pad, detik
   pecahan tanpa pad, notasi ilmiah `1e-06`, floor divmod untuk negatif). `Value::Time(NaiveTime)` di SPEC tidak
   bisa menampung rentang TIME MariaDB.
6. Single DocType: `idx` keluar string `"0"` (bug upstream yang terlihat dari luar, harus ditiru bila Single masuk
   difftest).
7. Respons tulis memakai nilai in-memory (float belum dibulatkan ke skala kolom, tanggal string apa adanya).
   Membaca ulang dari DB untuk membangun respons `savedocs` akan menghasilkan beda.
8. `frappe.as_json` (`sessiondata`, `Version.data`) berbeda dari `orjson_dumps` (respons API **dan** boot):
   key diurutkan, `ensure_ascii`, float `repr()` (`1e-05`). Jangan pakai satu encoder untuk keduanya (D-11).
9. `_server_messages` berlapis dua dan pesan di dalamnya diserialisasi tanpa `json_handler`. `__frappe_exc_id`
   acak 56 hex harus dinormalkan difftest (normalisasi SPEC saat ini hanya menyebut `exc`, `sid`, CSRF).
10. `exception` memuat `str(e)` yang bisa berisi nama hash acak (`[KT Simple, gttisd4aav]`); difftest perlu
    menormalkannya juga.
11. `WWW-Authenticate` memuat netloc request: lewat nginx oracle `oracle.localhost` (tanpa port), Karat langsung
    `karat.localhost:8021`. Normalkan di difftest.
12. Header keamanan dan `Vary` di oracle berasal dari nginx, bukan Frappe.

### 6.5 Transaksi

1. GET/QUERY selalu rollback: tulisan apa pun di handler GET hilang kecuali handler meng-commit eksplisit atau set
   `flags.commit`. Saat mem-port handler, cari `frappe.db.commit()` dan `flags.commit` di jalurnya
   (contoh: boot membuat Notification Settings).
2. Commit terjadi sebelum respons dikirim; kegagalan commit menjadi 500 polos di oracle.
3. sqlx MySQL secara default men-set sesi `time_zone='+00:00'` dan menambah `PIPES_AS_CONCAT` (dan
   `NO_ENGINE_SUBSTITUTION`) ke `sql_mode` saat connect (sqlx-mysql 0.9.1 `options/mod.rs:126-129`,
   `options/connect.rs:77-93`). Frappe tidak men-set keduanya (sesi `SYSTEM` = UTC di oracle, `||` = OR). Pakai
   `.timezone(None)` dan `.pipes_as_concat(false)` di `MySqlConnectOptions` agar `NOW()`, `CURDATE()`, dan `||`
   berperilaku sama. `NO_ENGINE_SUBSTITUTION` sudah ada di `sql_mode` global oracle, jadi aman.
4. Oracle membuka koneksi DB baru per request bahkan untuk `ping` (satu-satunya SQL: `rollback and chain`).
   Karat dengan pool boleh tidak menyentuh DB untuk request yang tidak butuh, karena tidak teramati dari luar.
5. `Session.update` berjalan setelah respons dan bisa melihat data yang sudah di-commit; urutan ini tidak
   terlihat klien tetapi penting agar update session tidak ikut rollback request GET.

---

## 7. Usulan desain Rust

Selaras SPEC: `Ctx` eksplisit, `Value` dinamis, `thiserror` di library, tanpa `unwrap`/`expect`/`unsafe`.

### 7.1 `karat-core`

```rust
// config.rs: FR-SITE-1. Port config.py::_get_site_config.
pub struct SiteConfig {
    pub raw: serde_json::Map<String, serde_json::Value>, // hasil merge lengkap (untuk key lain)
    pub db: DbConfig,
    pub redis_cache: String,
    pub redis_queue: String,
}
pub struct DbConfig {
    pub db_type: String,            // "mariadb"
    pub socket: Option<String>,
    pub host: String,               // default "127.0.0.1"
    pub port: u16,                  // default 3306
    pub user: String,               // db_user || db_name
    pub password: Option<String>,
    pub name: String,               // db_name || db_user
}
pub trait Env { fn var(&self, key: &str) -> Option<String>; } // bisa di-mock di unit test
pub fn load_site_config(sites: &Path, site: &str, env: &dyn Env) -> Result<SiteConfig, ConfigError>;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("Invalid site name `{0}`")] InvalidSiteName(String),
    #[error("{0} does not exist.")] IncorrectSitePath(String),
    #[error("{file} is invalid: {source}")] InvalidJson { file: PathBuf, source: serde_json::Error },
    #[error("site must be fully initialized, {0} missing")] Missing(&'static str),
    #[error("unsupported config `{0}`")] Unsupported(&'static str), // extra_config
}

// site.rs: FR-SITE-2
pub fn resolve_site_name(x_site: Option<&str>, host: Option<&str>, server_addr: &str) -> String {
    // x_site non-kosong menang; selain itu host.split(':').next(); tanpa Host -> server_addr
}
pub fn is_valid_site_name(s: &str) -> bool; // ^[a-zA-Z0-9._-]+$
```

Cache config: `SiteRegistry { entries: RwLock<HashMap<String, Arc<Site>>>, expires_at: Instant }` dengan TTL 60 detik
yang mengosongkan semua entri sekaligus (meniru `site_cache`), maksimal 16 entri FIFO. `Site` memegang
`Arc<SiteConfig>` dan pool.

```rust
// exc.rs: FR-API-5. Port exceptions.py.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExcKind {
    ValidationError, MandatoryError, LinkValidationError, TimestampMismatchError, DataError,
    DoesNotExistError, PermissionError, AuthenticationError, SessionExpired, CSRFTokenError,
    DuplicateEntryError, FrappeTypeError, SessionStopped, InReadOnlyMode, TooManyRequestsError,
    /// exception Python builtin yang terlihat dari luar (TypeError, AttributeError) -> 500
    PyBuiltin(&'static str),
    // ditambah per milestone
}
impl ExcKind {
    pub fn http_status(self) -> u16;           // 417, 404, 403, 401, 400, 409, 503, 429, 500
    pub fn name(self) -> &'static str;          // "MandatoryError" (exc_type)
    pub fn qualified(self) -> String;           // "frappe.exceptions.MandatoryError" / "TypeError"
}

#[derive(Debug, thiserror::Error)]
#[error("{kind:?}: {message}")]
pub struct FrappeError {
    pub kind: ExcKind,
    pub message: String,          // str(e), untuk "exception"
    pub exc_id: Option<String>,   // __frappe_exc_id bila lewat throw()
    pub disable_traceback: bool,  // CSRF
}
```

```rust
// ctx.rs: pengganti frappe.local
pub struct Ctx {
    pub site: Arc<Site>,
    pub db: DbTx,                       // dari karat-db; lazy begin
    pub req: RequestInfo,               // method, path, headers, is_ajax, scheme, host, request_ip
    pub form: FormDict,                 // IndexMap<String, serde_json::Value>
    pub session: Session,               // user, sid, data (diisi karat-auth)
    pub response: ResponseDict,         // IndexMap<String, serde_json::Value>, mulai {"docs": []}
    pub message_log: Vec<Message>,
    pub error_log: Vec<String>,
    pub debug_log: Vec<String>,
    pub flags: RequestFlags,            // commit, read_only, mute_messages, disable_traceback, error_message
    pub cookies: CookieJarOps,          // set (dedupe) dan delete, di-flush saat process_response
    pub response_headers: http::HeaderMap,
    pub after_response: Vec<AfterResponse>, // dijalankan setelah respons
    pub lang: String,
}

impl Ctx {
    pub fn msgprint(&mut self, m: MsgPrint);                 // port messages.py::msgprint (tanpa raise)
    pub fn throw(&mut self, kind: ExcKind, msg: impl Into<String>) -> FrappeError; // push + exc_id, lalu `return Err(ctx.throw(...))`
}
```

`Message` adalah struct berurutan field tetap (`message`, `as_table`/`as_list`, `title`, `indicator`,
`is_minimizable`, `alert`, `raise_exception`, `__frappe_exc_id`, `primary_action`, `wide`) dengan
`#[serde(skip_serializing_if = "Option::is_none")]`, supaya urutan key sama dengan oracle.

```rust
// json.rs: encoder respons. Port utils/response.py::json_handler + orjson.
pub fn to_response_json(v: &serde_json::Value) -> Result<Vec<u8>, serde_json::Error>; // memakai OrjsonFormatter
struct OrjsonFormatter; // impl serde_json::ser::Formatter: write_f64 memakai ryu::Buffer::format_finite,
                        // lalu sisipkan '+' setelah 'e' bila eksponen tidak negatif; non-finite -> "null"
pub fn fmt_datetime(dt: NaiveDateTime) -> String;  // "%Y-%m-%d %H:%M:%S" + ".{:06}" bila mikrodetik != 0
pub fn fmt_date(d: NaiveDate) -> String;
pub fn fmt_timedelta(micros: i64) -> String;       // port utils/data.py::format_timedelta, termasuk float
                                                    // formatting gaya Python untuk detik pecahan
pub fn frappe_as_json(v: &serde_json::Value) -> String; // port frappe.as_json (sort_keys, indent=1, ensure_ascii, repr float)
```

`Value` (SPEC): usul `Time(chrono::TimeDelta)` alih-alih `NaiveTime` karena TIME MariaDB bisa negatif dan
>24 jam, dan `Value::Float(f64)` untuk semua DECIMAL. Konversi `Value -> serde_json::Value` di satu fungsi;
Document punya `to_json(no_nulls: bool)`.

Dependency baru yang perlu entri `docs/deps.md`: `ryu` (sudah transitif lewat serde_json), `indexmap`
(feature `serde`), `serde_json` feature `preserve_order` atau `IndexMap` eksplisit untuk urutan key.

### 7.2 `karat-db`

- `SitePools`: `MySqlPool` per site, dibuat lazy dari `DbConfig` dengan `MySqlConnectOptions`: host/port atau
  socket, user, password, database, `charset("utf8mb4")`, `collation("utf8mb4_unicode_ci")`,
  `timezone(None)`, `pipes_as_concat(false)`, tanpa ubah `sql_mode`.
- `DbTx`: membungkus `Transaction<'static, MySql>`; dibuka saat query pertama (atau di awal request), dengan
  `commit()`, `rollback()`, `commit_and_continue()` (untuk commit eksplisit di tengah request), serta antrean
  `after_commit`/`after_rollback` yang dijalankan sesuai `database.py:commit/rollback`.
- Decoder baris generik berdasarkan tipe kolom (bukan meta): `NEWDECIMAL` -> teks (`try_get_unchecked::<&str>`
  atau `rust_decimal` -> string) -> `f64`;
  `DATETIME`/`TIMESTAMP` -> `NaiveDateTime`, nilai nol -> `Null`; `DATE` -> `NaiveDate`, nol -> `Null`;
  `TIME` -> `TimeDelta`; `TINY/SHORT/LONG/LONGLONG/INT24` -> `Int`; `FLOAT/DOUBLE` -> `Float`; teks/JSON/BLOB
  bercharset -> `Str`. Uji dengan query `CAST` yang sama seperti 2.13 terhadap oracle MariaDB.

### 7.3 `karat-http`

- Router axum: `/api/method/{*path}` dengan `any(...)` (MethodFilter axum tidak mengenal QUERY), `/api/v1/...`
  alias, `/api/{*rest}` fallback -> 404 `{"exc_type":"DoesNotExistError"}`; fallback non-API: GET/HEAD/POST ke
  `karat-desk`/website, selain itu 404 HTML Werkzeug.
- Lapisan per request (satu fungsi `handle_request`, bukan middleware tersebar, agar urutan sama dengan
  `app.py:application`):
  1. resolusi site (404 HTML / 500 sesuai keputusan), buat `Ctx`;
  2. baca body sampai `max_content_length` (25 MiB default), bangun `FormDict` (2.4). Batas ini setelan
     eksplisit (gaps G15): `DefaultBodyLimit` axum (2 MB) tidak dipakai untuk jalur Frappe, dan pipeline
     menegakkan `cint(conf.max_file_size) or 25 MiB` sendiri (413 HTML Werkzeug). Upload (`upload_file`, M4)
     memakai `get_max_file_size()`;
  3. bila bukan OPTIONS: `karat_auth::start_request(&mut ctx)` (session, lang, CSRF, cookie awal);
  4. `validate_auth` (M1: stub 401 untuk Authorization dua bagian);
  5. dispatch: OPTIONS -> 200 kosong; `form.cmd` -> RPC; `/api/` -> API; dst.;
  6. `Ok` -> `sync_database` (commit bila method tak-aman atau `flags.commit`, selain itu rollback; jadwalkan
     update session); `Err(FrappeError)` -> rollback + `report_error`;
  7. `process_response`: `Cache-Control` default, `WWW-Authenticate` untuk 401/403, `response_headers`, flush
     cookie (kecuali Cache-Control public);
  8. `tokio::spawn` untuk `after_response` (session update dengan koneksi pool sendiri).
- Method registry (FR-API-3):

```rust
pub struct MethodSpec {
    pub path: &'static str,              // "frappe.desk.form.save.savedocs"
    pub py_name: &'static str,           // "savedocs", untuk pesan TypeError
    pub allow_guest: bool,
    pub xss_safe: bool,
    pub methods: MethodSet,              // bitset GET|POST|PUT|DELETE|QUERY|PATCH; konstruktor menambah QUERY bila GET
    pub handler: for<'a> fn(&'a mut Ctx) -> BoxFuture<'a, Result<Option<serde_json::Value>, FrappeError>>,
}
```

  Handler membaca argumen lewat helper bertipe yang meniru koersi pydantic lax dan menghasilkan error persis:
  `ctx.form.req_str("doctype", spec)?` (hilang -> `PyBuiltin("TypeError")` 500 dengan pesan
  `{py_name}() missing 1 required positional argument: 'doctype'`; tipe salah -> `FrappeTypeError` 417 dengan
  pesan `Argument 'doctype' in '{path}' should be of type 'str' but got 'list' instead.`).
- `report_error(ctx, err, status)`: v1 -> `exception` + `exc` (bila traceback diizinkan dan status != 404),
  `exc_type`, lalu `_server_messages`. Untuk DEV-1: `exc` = string JSON berisi array satu string
  `"{qualified}: {message}"` agar `JSON.parse` di Desk tetap berhasil.
- Keputusan JSON vs HTML memakai rumus `respond_as_json` persis (2.10).

---

## Data yang ditulis ke oracle selama riset

Dua dokumen KT Simple dibuat untuk mengamati commit dan serialisasi tulis: `jqm4puca6d` (`research-lifecycle-1`)
dan `mbjedinsj9` (`research-lifecycle-2`). Dua POST tanpa `title` gagal dan di-rollback (tidak meninggalkan baris).
Login Administrator lewat curl dan test client membuat beberapa baris `tabSessions` tambahan. Tidak ada perubahan
config, restart, atau penghapusan.
