# M1: login, sesi, dan CSRF untuk Administrator

Catatan port untuk `karat-auth` (dan bagian `karat-http` yang menyentuhnya). Cakupan: `POST /api/method/login`,
`check_password` (passlib), sesi (`Session`, `tabSessions`, Redis), cookie (`CookieManager`), CSRF, logout, serta
perlakuan request tanpa sesi ke `/desk`. Baseline: Frappe `v16.63.1` (`reference/frappe`), oracle
`http://oracle.localhost:8020`, ditangkap 2026-12-07.

Label verifikasi dipakai di seluruh dokumen:

- **[O]** diverifikasi ke oracle yang berjalan (curl, query DB, bench console) saat menulis catatan ini.
- **[H]** terlihat di rekaman `e2e/har/desk-flow.har`.
- **[R]** diverifikasi dengan program Rust sementara di scratchpad (bukan bagian repo).
- **[S]** hanya dari membaca source; belum diamati di oracle.

Semua `sid`, `csrf_token`, `__frappe_exc_id`, dan hash password disamarkan (`<SID56>`, `<HEX56>`, dst.).

## 1. Sumber upstream

Path relatif ke `reference/frappe/frappe/`.

| Path:fungsi | Baris | Isi yang relevan |
| --- | --- | --- |
| `app.py:application` | 109-179 | urutan `init_request` → `validate_auth` → routing → `sync_database` / `handle_exception` → `process_response` |
| `app.py:init_request` | 190-221 | `make_form_dict` lalu `HTTPRequest()` (dilewati untuk `OPTIONS`) |
| `app.py:process_response` | 259-292 | default `Cache-Control`, header `WWW-Authenticate` 401/403, `flush_cookies` |
| `app.py:make_form_dict` | 341-360 | `form_dict` dari JSON body, atau query+form; buang `_` |
| `app.py:handle_exception` | 363-438 | JSON vs HTML, `clear_cookies` hanya bila `frappe.local.login_manager` ada |
| `app.py:sync_database` | 441-455 | commit untuk `UNSAFE_HTTP_METHODS`, lalu `session.update` sebagai after-response |
| `auth.py` konstanta | 28-30 | `SAFE_HTTP_METHODS = GET, HEAD, OPTIONS, QUERY`; `UNSAFE_HTTP_METHODS = POST, PUT, DELETE, PATCH`; `MAX_PASSWORD_SIZE = 512` |
| `auth.py:HTTPRequest.__init__` | 34-51 | request_ip → CookieManager → LoginManager → lang → CSRF → `init_cookies` |
| `auth.py:HTTPRequest.set_request_ip` | 62-78 | `X-Forwarded-For` (entri pertama) → `REMOTE_ADDR` → `remote_addr` |
| `auth.py:HTTPRequest.validate_csrf_token` | 86-102 | aturan CSRF |
| `auth.py:HTTPRequest.is_allowed_referrer` | 107-123 | `allowed_referrers` dari site config |
| `auth.py:LoginManager.__init__` | 129-149 | login bila `cmd == "login"` atau path persis `/api/method/login`; selain itu resume |
| `auth.py:LoginManager.login` | 151-173 | `before_login`, `disable_user_pass_login`, authenticate, 2FA, reset password, `post_login` |
| `auth.py:LoginManager.post_login` | 175-182 | `on_login`, IP, jam, user info, `make_session`, boot cache, `set_user_info` |
| `auth.py:LoginManager.set_user_info` | 195-230 | cookie `system_user/full_name/user_id/user_image/user_lang`, body `message/home_page/full_name` |
| `auth.py:LoginManager.make_session` | 235-253 | `Session(...)`, `clear_active_sessions`, hook `on_session_creation` |
| `auth.py:LoginManager.authenticate` | 268-301 | `usr/pwd`, batas 512, `User.find_by_credentials`, tracker |
| `auth.py:LoginManager.fail` | 330-336 | set `response.message`, tulis Activity Log gagal, commit, raise `AuthenticationError` |
| `auth.py:LoginManager.logout` | 375-386 | `delete_session`, `clear_cookies`, `login_as_guest` |
| `auth.py:CookieManager` | 392-456 | `init_cookies`, `set_cookie` (deduplicate), `delete_cookie`, `flush_cookies` |
| `auth.py:clear_cookies` | 464-469 | hapus `full_name, user_id, sid, user_image, user_lang, system_user` |
| `auth.py:get_login_attempt_tracker`, `LoginAttemptTracker` | 516-638 | pembatasan percobaan (FR-AUTH-7, M5) |
| `auth.py:validate_auth` | 641-664 | header `Authorization` (FR-AUTH-3, M2) |
| `sessions.py:hash_sid` | 30-41 | `sha256_hash(sid)`; `"Guest"` tidak di-hash |
| `sessions.py:delete_session` | 98-130 | `logout_feed`, `DELETE FROM tabSessions`, commit, `hdel` cache |
| `sessions.py:get_csrf_token`, `generate_csrf_token` | 235-245 | token dibuat malas, lalu `update(force=True)` |
| `sessions.py:Session.__init__` | 251-281 | sid dari `form_dict.sid` atau cookie `sid` (default `"Guest"`) |
| `sessions.py:Session.start` | 295-341 | sid baru, isi `data`, insert `tabSessions`, update metadata User, commit |
| `sessions.py:Session.insert_session_record` | 343-360 | SQL insert dan `hset("session", sid_hash, data)` |
| `sessions.py:Session.resume`, `get_session_record`, `get_session_data*` | 362-438 | cache → DB → Guest + `session_expired` |
| `sessions.py:Session.update` | 448-489 | perpanjang sesi, ambang `min(expiry/2, 600)` |
| `sessions.py:update_user_metadata` | 497-533 | `last_login`, `last_ip`, `last_active` di `tabUser` |
| `sessions.py:get_expiry_in_seconds`, `get_expired_threshold`, `get_expiry_period` | 543-567 | `session_expiry` System Settings, default `"240:00:00"` |
| `utils/password.py:passlibctx` | 15-20 | `CryptContext(schemes=["pbkdf2_sha256", "argon2"])` |
| `utils/password.py:check_password` | 100-130 | query `__Auth`, `passlibctx.verify`, `needs_update` → `update_password` |
| `utils/password.py:update_password` | 137-171 | `INSERT ... ON DUPLICATE KEY UPDATE` ke `__Auth` |
| `core/doctype/user/user.py:User.find_by_credentials` | 1003-1047 | cari user lewat email / `administrator`, lalu `check_password` |
| `__init__.py:generate_hash` | 720-732 | `secrets.token_hex(28)[:56]` → 56 hex |
| `__init__.py:whitelist`, `is_whitelisted` | 438-504 | default methods, `SessionExpired` untuk Guest dengan `session_expired` |
| `__init__.py:redirect` | 1328-1333 | `Redirect` (301) |
| `__init__.py:as_json` | 1437-1460 | `sort_keys=True`, `ensure_ascii=True` |
| `utils/data.py:sha256_hash` | 2657-2661 | `hashlib.sha256(...).hexdigest()` |
| `exceptions.py` | 32-84 | `AuthenticationError` 401, `SessionExpired` 401, `Redirect` 301, `CSRFTokenError` 400 |
| `handler.py:handle`, `logout` | 49-63, 115-118 | `cmd == "login"` tidak dieksekusi; `logout` whitelisted POST |
| `api/v1.py:handle_rpc_call`, `url_rules` | 33-39, 146-154 | `/api/method/<path:method>` |
| `api/v2.py:login`, `url_rules` | 57-59, 306 | `login()` kosong ("Login happens implicitly") |
| `website/serve.py:handle_exception` | 26-29 | `Redirect` → `RedirectPage` |
| `www/desk.py:get_context` | 50-96 | Guest → 301 ke `/login?redirect-to=...`; `get_csrf_token()` |
| `www/desk.html` | 68 | `frappe.csrf_token = "{{ csrf_token }}";` |
| `www/login.py:get_context` | 25-41 | user non-Guest diarahkan ke `/desk` |
| `website/page_renderers/base_template_page.py:add_csrf_token` | 18-25 | `<!-- csrf_token -->` → `frappe.csrf_token = "<token>"` (`"None"` untuk Guest) |
| `website/page_renderers/redirect_page.py:RedirectPage.render` | 13-20 | body kosong + `Location` |
| `core/doctype/activity_log/feed.py:login_feed`, `logout_feed` | 11-20 | Activity Log Login/Logout |
| `hooks.py` | 90-93, 119-126 | `website_redirects` `/app` → `/desk`; `on_session_creation`, `on_login`, `on_logout` |
| `utils/redis_wrapper.py:make_key`, `hset` | 60-70, 220-240 | key `"<db_name>|<name>"`, nilai di-pickle |
| `templates/includes/login/login.js` | 15-33, 216-228, 323-385 | form login mengirim `cmd=login`; 200 + `"Logged In"` → `location.href = home_page` |
| `public/js/frappe/request.js` | 251, 416-441 | header `X-Frappe-CSRF-Token`; deteksi sesi kedaluwarsa dari cookie `user_id` |
| `public/js/frappe/desk.js` | 441-456, 626-647 | logout lewat `frappe.call("logout")`; broadcast `csrf_token` antar tab |
| `core/doctype/system_settings/system_settings.json` | 274-278 | default `session_expiry = "170:00"` |

Di luar `reference/`: werkzeug 3.1.9 `werkzeug.http.dump_cookie` (di container oracle) menentukan urutan atribut
cookie. Nginx frontend oracle (`/etc/nginx/conf.d/frappe.conf`, `/etc/nginx/snippets/security_headers.conf`)
menambah header keamanan dan `X-Forwarded-For`.

## 2. Perilaku

### 2.1 Urutan di setiap request

[S] `app.py:application` dan `auth.py:HTTPRequest.__init__`, dikonfirmasi sebagian [O]:

1. `init_request`: resolve site, `frappe.connect`, `make_form_dict` (JSON body bila `Content-Type` JSON, selain itu
   query string + form; key `_` dibuang).
2. Bila method bukan `OPTIONS`, buat `HTTPRequest`:
   1. `set_request_ip`: `X-Forwarded-For` entri pertama (trim), lalu header `REMOTE_ADDR`, lalu alamat peer,
      lalu `"127.0.0.1"`. Di oracle nilainya `10.0.2.1` (gateway Docker yang dilihat nginx) [O].
   2. `CookieManager()` kosong.
   3. `LoginManager()`: login atau resume (2.2 dan 2.4).
   4. `set_lang`.
   5. `validate_csrf_token` (2.7). Gagal → `CSRFTokenError`.
   6. `cookie_manager.init_cookies()`: set ulang cookie `sid` dengan `Max-Age` (sliding).
3. `OPTIONS` tidak membuat sesi sama sekali: respons 200 kosong tanpa `Set-Cookie` [O, T33].
4. Routing. Body form yang membawa `cmd` (seperti form login) lewat cabang lama `frappe.handler.handle()`;
   selain itu `/api/` lewat `frappe.api.handle`.
5. Sukses: `sync_database` commit bila method di `UNSAFE_HTTP_METHODS` (atau `flags.commit`), selain itu rollback.
   Lalu `session_obj.update` didaftarkan sebagai callback after-response.
6. Error: `handle_exception`, rollback.
7. `process_response`: `Cache-Control: no-store,no-cache,must-revalidate,max-age=0` bila belum ada; header
   `WWW-Authenticate` untuk 401/403 bila OAuth resource metadata aktif; `flush_cookies` bila `Cache-Control`
   tidak `public`.

Akibat penting urutan ini: login terjadi **sebelum** CSRF diperiksa, dan CSRF diperiksa terhadap sesi **baru**
hasil login (yang belum punya `csrf_token`). Karena itu request login tidak pernah gagal CSRF.

### 2.2 Login (`LoginManager`)

Pemicu [S, dikonfirmasi O]: `form_dict.cmd == "login"` **atau** `request.path == "/api/method/login"` (perbandingan
persis). Method HTTP tidak diperiksa: `GET /api/method/login?usr=..&pwd=..` juga login [O, T27].
`/api/v1/method/login` dan `/api/v2/method/login` tanpa `cmd=login` **tidak** login; jawabannya 200 `{}` sebagai
Guest [O, T35, T36].

Langkah `login()` → `post_login()` untuk Administrator di fixture ini:

1. `run_trigger("before_login")`: tidak ada hook di frappe maupun `karat_fixtures` [S].
2. `disable_user_pass_login` (System Settings, `0` di oracle [O]) → bila 1, `AuthenticationError`
   "Login with username and password is not allowed.".
3. `get_cached_user_pass()`: hanya dipakai bila ada `form_dict.tmp_id` (2FA). Selain itu `None, None`.
4. `authenticate()`:
   1. `usr`, `pwd` dari `form_dict`. Salah satu kosong → `fail("Incomplete login details")` [O, T7].
   2. `len(pwd) > 512` (jumlah code point Python) → `fail("Password size exceeded the maximum allowed size")`.
   3. `User.find_by_credentials(usr, pwd)`:
      - `usr.strip()`, `normalized = usr.lower()`.
      - Kondisi: `(email == normalized AND name NOT IN ('Administrator','Guest'))`, ditambah `name = 'Administrator'`
        bila `normalized == "administrator"`, ditambah `mobile_no`/`username` bila diaktifkan System Settings
        (keduanya `0` di oracle [O]).
      - `LIMIT 1`. Tidak ada baris → `None`.
      - Ada → `check_password(name, pwd, delete_tracker_cache=False)`; gagal → `is_authenticated = False`.
      - Akibatnya: Administrator **tidak bisa** login lewat email `admin@example.com` (401) [O, T28], dan
        `"administrator"` huruf kecil berhasil dengan cookie `user_id=Administrator` [O, T29].
   4. `get_login_attempt_tracker(request_ip)` dan `(user.name)`: tracker aktif karena
      `allow_consecutive_login_attempts = 10`, `allow_login_after_fail = 60` [O]. Terkunci bila
      `count > 10` dalam 60 detik sejak gagal pertama → `SecurityException` (FR-AUTH-7, M5).
   5. User tak ditemukan atau password salah → `fail("Invalid login credentials")` [O, T6]. Pesan ini **tidak**
      diterjemahkan (`fail` dipanggil dengan string literal).
   6. `user.name != "Administrator" and not enabled` → `fail("User disabled or missing")`.
      Administrator dikecualikan dari cek `enabled` di sini (tetapi `Session.validate_user` tetap memeriksa).
   7. Sukses → reset tracker; `self.user = user.name` (kapitalisasi dari DB).
5. `frappe.clear_cache(user=...)`: buang cache user (termasuk `bootinfo`) di Redis.
6. `should_run_2fa`: `enable_two_factor_auth = 0` [O] → lewati.
7. `force_user_to_reset_password`: `False` untuk `STANDARD_USERS` (Administrator, Guest).
8. `post_login()`:
   1. `run_trigger("on_login")` → `frappe.desk.doctype.note.note._get_unseen_notes` (hanya baca).
   2. `validate_ip_address`: `restrict_ip` Administrator `NULL` [O] → lewati.
   3. `validate_hour`: `login_before = login_after = 0` [O] → lewati.
   4. `get_user_info`: `user_type, first_name, last_name, user_image` dari `tabUser`.
   5. `make_session()` → `Session(user, resume=False, full_name=None, user_type="System User")` → `start()` (2.4).
      `full_name` masih `None` di titik ini, sehingga `sessiondata.full_name` tersimpan `null` [O].
   6. `clear_active_sessions`: hanya bila `deny_multiple_sessions` (`0` [O]).
   7. `run_trigger("on_session_creation")`: `login_feed` (insert Activity Log "Administrator logged in"),
      `notify_admin_access_to_system_manager` (hanya bila `conf.notify_admin_access_to_system_manager`),
      `complete_prefilled_setup` (hanya bila ada app yang meminta) [S]. Baris Activity Log terlihat di DB [O].
   8. `setup_boot_cache`: cache Redis jumlah baris tabel dan domain.
   9. `set_user_info(resume=False)`: cookie dan body (2.5, 2.6).
9. `handler.handle()` melihat `cmd == "login"` dan tidak mengeksekusi apa pun. `build_response("json")`.

### 2.3 `check_password` dan passlib

[S] `utils/password.py:check_password`:

```sql
SELECT `name`,`password` FROM `__Auth`
WHERE `doctype`=%(param1)s AND `name`=%(param2)s AND `fieldname`=%(param3)s AND `encrypted`=0 LIMIT 1
```

(SQL persis ditangkap lewat spy `frappe.db.sql` di bench console [O].) Tidak ada baris atau `verify` gagal →
`AuthenticationError("Incorrect User or Password")`; di jalur login pesan ini tidak keluar karena
`find_by_credentials` menangkapnya dan `authenticate` memanggil `fail("Invalid login credentials")`.

Sukses → `delete_login_failed_cache` (hanya bila `delete_tracker_cache`), lalu bila `passlibctx.needs_update(hash)`
password di-hash ulang dengan skema default dan ditulis ke `__Auth`.

Konfigurasi passlib di oracle [O, bench/python di container]:

| Hal | Nilai |
| --- | --- |
| Versi | passlib 1.7.4, Python 3.14 |
| Skema | `pbkdf2_sha256` (default), `argon2` |
| `pbkdf2_sha256` | `default_rounds = 29000`, salt 16 byte, checksum 32 byte |
| `argon2` (default bila backend ada) | type `id`, `v=19`, `memory_cost = 512` KiB, `time_cost = 2`, `parallelism = 2`, salt 16, checksum 16 |
| Backend argon2 | **tidak terpasang** (`argon2_cffi` tidak ada). `verify` hash argon2 → `MissingBackendError` |
| `needs_update(pbkdf2 29000)` | `False` |
| `needs_update(pbkdf2 1000)` | `False` (tidak ada `min_rounds`, jadi hash pbkdf2 apa pun tidak pernah di-hash ulang) |
| `verify` pada string yang bukan hash | `UnknownHashError` (subclass `ValueError`, tidak ditangkap → 500) |

Format `pbkdf2_sha256` passlib (modular crypt, **bukan** PHC):

```text
$pbkdf2-sha256$<rounds desimal>$<salt ab64, tanpa padding>$<checksum ab64, tanpa padding>
```

- "ab64" (passlib "adapted base64") = alfabet base64 standar dengan `.` menggantikan `+`; `/` tetap `/`; tanpa `=`.
  Decode: ganti `.` → `+`, decode base64 standar tanpa padding.
- Salt 16 byte → 22 karakter; checksum 32 byte → 43 karakter. Total panjang hash Administrator 87 karakter [O].
- Checksum = `PBKDF2-HMAC-SHA256(password_utf8, salt_bytes, rounds, dkLen=32)`. Salt dipakai sebagai **byte hasil
  decode**, bukan string ab64-nya.
- Hash Administrator di oracle: `$pbkdf2-sha256$29000$<salt 22>$<checksum 43>`, dan checksum-nya **mengandung `.`**
  [O]. Decoder base64 standar akan gagal pada hash nyata ini.

Verifikasi hash Administrator `__Auth` oracle:

- [O] Implementasi independen Python (`hashlib.pbkdf2_hmac` + decode ab64 manual): `admin` → cocok, `Admin` → tidak,
  `wrong` → tidak.
- [R] Rust `pbkdf2 0.13.0` + `sha2 0.11.3` + `base64 0.23.1` + `subtle 2.6.1` (versi terbaru yang di-resolve cargo
  hari ini, toolchain 1.100.1): `admin` → `true`, `Admin` → `false`.
- Hash yang sama ada di `fixtures/snapshot.sql.gz` [O], jadi uji integrasi bisa membacanya dari DB hasil restore
  snapshot tanpa menyalin hash ke source.

Vektor uji deterministik (dibuat passlib 1.7.4 di container oracle dengan salt tetap, lalu diverifikasi [R]):

| Password | Salt (byte) | Rounds | Hash passlib |
| --- | --- | --- | --- |
| `admin` | `00 01 .. 0f` | 29000 | `$pbkdf2-sha256$29000$AAECAwQFBgcICQoLDA0ODw$5EJZlrUPCwAmv8JIxB7YNaW2ZjsgVO/AslumxSB26h4` |
| `Karat#Test1` | `fb ff fe` ×5 + `fb` | 29000 | `$pbkdf2-sha256$29000$.//..//..//..//..//..w$N1mA7OnMLuNjl4an5vGoDcFNYGqm2h8XH604nrzKySI` |
| `pässwörd` (UTF-8) | 16 × `00` | 1000 | `$pbkdf2-sha256$1000$AAAAAAAAAAAAAAAAAAAAAA$6Uha06VCeUunY2NxfQyx91yAL72bYawHblFyIfgv6PY` |

Vektor kedua menguji `.` di salt; vektor ketiga menguji encoding UTF-8 dan rounds non-default. Ketiganya sintetis,
bukan rahasia.

Argon2: format PHC standar (`$argon2id$v=19$m=..,t=..,p=..$<salt b64>$<hash b64>`, base64 standar tanpa padding).
Crate `argon2 0.6.0` bisa membuat dan memverifikasi hash dengan parameter default passlib di atas [R], tetapi
**tidak bisa dibandingkan dengan oracle** karena oracle tidak punya backend argon2. Di oracle, user dengan hash
argon2 tidak bisa login (500). Tidak relevan untuk M1 (semua hash di `__Auth` oracle `pbkdf2-sha256` [O]).

### 2.4 Sesi

**Membuat sesi** (`Session.start`) [S, isi diverifikasi O]:

1. `sid = "Guest"` untuk Guest, selain itu `generate_hash()` = 56 karakter hex huruf kecil (`secrets.token_hex(28)`).
2. `data = {"user": user, "sid": sid, "data": {...}}` dengan `data.data`:
   - `user`, `session_ip` (request_ip), `user_agent` (header `User-Agent`, `null` bila tidak ada).
   - Non-Guest: `last_updated = now()`, `creation = now()` (dievaluasi dalam urutan itu, jadi `last_updated` lebih
     awal beberapa mikrodetik dari `creation` [O]), `session_expiry = get_expiry_period()`, `full_name` (`null` saat
     login, lihat 2.2), `user_type`.
   - Opsional: `session_end`, `audit_user` (impersonation).
3. Non-Guest: `insert_session_record()` lalu `update_user_metadata(last_login, last_ip, last_active)` lalu
   `frappe.db.commit()`. Guest tidak menulis apa pun.

**`tabSessions`** [O, `SHOW CREATE TABLE`]:

| Kolom | Tipe | Isi |
| --- | --- | --- |
| `user` | `varchar(255)` | nama user |
| `sid` | `varchar(255)` | `sha256_hex(sid_mentah)`, 64 hex. **Bukan** sid mentah [O: hash sid cookie cocok dengan baris] |
| `sessiondata` | `longtext` | JSON `data.data`, kunci terurut, tanpa spasi (`separators=(",", ":")`), `ensure_ascii=True` |
| `ipaddress` | `varchar(16)` | tidak pernah diisi (`NULL`) [O] |
| `lastupdate` | `datetime(6)` | `now()` zona System Settings (`Asia/Jakarta`), naive |
| `status` | `varchar(20)` | `"Active"` |

Tidak ada primary key; hanya `KEY sid`. Contoh `sessiondata` segera setelah login [O]:

```json
{"creation":"2026-12-07 10:52:20.345375","full_name":null,"last_updated":"2026-12-07 10:52:20.345360","session_expiry":"170:00:00","session_ip":"10.0.2.1","user":"Administrator","user_agent":"curl/7.81.0","user_type":"System User"}
```

Setelah `/desk` (CSRF dibuat → `update(force=True)`) [O]:

```json
{"creation":"2026-12-07 10:52:20.345375","csrf_token":"<HEX56>","full_name":null,"lang":"en","last_updated":"2026-12-07 10:53:27.341889","session_expiry":"170:00:00","session_ip":"10.0.2.1","user":"Administrator","user_agent":"curl/7.81.0","user_type":"System User"}
```

**Redis** [O, read-only `redis-cli`]: hash `"_3e181f3821d6dfc2|session"` (prefix `db_name` site), field =
`sha256_hex(sid)`, nilai = pickle protokol 5 dari `frappe._dict`, tanpa TTL. Key lain yang disentuh login:
`<db>|login_failed_count`, `<db>|login_failed_time` (hash per user/IP), `<db>|bootinfo`, `<db>|home_page`,
`<db>|redirect_after_login`.

**Masa berlaku** [S, nilai O]: `get_expiry_period()` membaca System Settings `session_expiry` (oracle: `"170:00"`,
default JSON DocType `"170:00"`, fallback kode `"240:00:00"` bila kosong). Bila hanya dua bagian, ditambah `":00"`.
Detik = `cint(h)*3600 + cint(m)*60 + cint(s)` → 612000. Nilai ini dipakai untuk cookie `Max-Age` dan ambang DB.

**Resume dari cookie** (`Session.__init__` → `resume`) [S, dikonfirmasi O]:

1. `sid = form_dict.pop("sid")` bila ada, selain itu `unquote(cookie sid)`, default `"Guest"`.
2. `get_session_data()`:
   - `sid == "Guest"` → `{"user": "Guest"}`.
   - Cache `hget("session", sha256(sid))`. Bila ada: `time_diff = now - last_updated`; bila
     `time_diff > get_expiry_in_seconds(data.session_expiry)` atau `session_end` lewat → `delete_session`, anggap
     tidak ada. Catatan: cabang cache memakai `session_expiry` **milik sesi**, cabang DB memakai nilai System Settings
     saat ini.
   - Cache kosong → `_update_in_cache = True`, lalu
     `SELECT user, sessiondata FROM tabSessions WHERE sid = sha256 AND lastupdate > now - expiry`.
     Tidak ada → `delete_session` lalu `None`.
3. Tidak ada data → `frappe.response["session_expired"] = 1`, `clear_cookies()` (antre hapus 6 cookie,
   `session.sid = ""`), `sid = "Guest"`, user Guest.
4. Ada data → `validate_ip_address(user)`; `frappe.local.lang = get_user_lang(user)`.
5. `LoginManager` lalu `get_user_info()` dan `set_user_info(resume=True)` (cookie saja, tanpa body).

Efek `session_expired` [O]: method allow_guest tetap jalan tetapi body mendapat `"session_expired":1`
(T19: `{"session_expired":1,"message":"pong"}`); method non-guest → `SessionExpired` 401
(`is_whitelisted` baris 489-491) [O, T18]; halaman `/desk` → 301 ke login [O, T20]. Bandingkan dengan cookie
`sid=Guest` biasa: method non-guest → 403 `PermissionError` [O, T21].

**Perpanjangan** (`Session.update`, after-response setiap request sukses) [S]: lewati Guest. `threshold =
min(expiry/2, 600) or 600` (= 600 detik di oracle). Tulis DB bila `force`, atau `last_updated` kosong, atau
`now - last_updated > threshold`, atau `_update_in_cache` (sesi dimuat dari DB). Tulis = set
`last_updated = now_datetime()`, `lang = str(frappe.lang)`, `session_ip`, `UPDATE tabSessions SET sessiondata, lastupdate`,
`update_user_metadata(last_active, last_ip)`, commit, `hset` cache.

**Guest**: semua Guest berbagi sid literal `"Guest"`; tidak ada baris `tabSessions` dan tidak ada entri cache. Data
sesi Guest tidak punya `csrf_token`.

### 2.5 Cookie

`CookieManager.set_cookie(key, value, expires=None, secure=False, httponly=False, samesite="Lax", max_age=None,
deduplicate=False)` [S]:

- `secure = (request.scheme == "https")` bila tidak diberikan. Oracle lewat http → tanpa `Secure` [O].
- `deduplicate=True` dan tanpa `expires/max_age`: **lewati** bila `unquote(request.cookies.get(key, "")) == value`.
  Akibatnya `user_image=""` untuk Administrator tidak pernah dikirim (cookie tidak ada di request → `""` == `""`), dan
  cookie yang nilainya sudah sama tidak dikirim ulang [O, H].
- `flush_cookies`: semua cookie yang di-set (urutan sisip dict), **lalu** semua yang dihapus (iterasi `set()` Python,
  urutannya tidak deterministik antar proses). Nilai di-`urllib.parse.quote(value.encode())` (safe `/`).
- Hapus: `response.set_cookie(key, "", expires=now()-1 hari)` tanpa `SameSite`, tanpa `HttpOnly`.

Format werkzeug 3.1.9 `dump_cookie`: atribut selalu urut `Domain, Expires, Max-Age, Secure, HttpOnly, Path, SameSite,
Partitioned`; `Expires` dihitung dari `now(UTC) + max_age` bila hanya `max_age` diberikan; format tanggal
IMF-fixdate (`Mon, 14 Dec 2026 05:51:46 GMT`); `Path=/` default.

| Cookie | Nilai | Atribut | Kapan |
| --- | --- | --- | --- |
| `sid` | 56 hex, atau `Guest` | `Expires=<now+expiry>; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax` | **setiap** respons yang membuat `HTTPRequest` (sliding) |
| `system_user` | `yes` (System User) / `no` | `Path=/; SameSite=Lax` | dedup |
| `full_name` | `first_name + " " + last_name` (yang tidak kosong) | `Path=/; SameSite=Lax` | dedup |
| `user_id` | nama user | `Path=/; SameSite=Lax` | dedup |
| `user_image` | `user_image` atau `""` | `Path=/; SameSite=Lax` | dedup (Administrator: tidak pernah terkirim) |
| `user_lang` | `frappe.local.lang` | `Path=/; SameSite=Lax` | dedup |

Hanya `sid` yang `HttpOnly`. Desk membaca `user_id` dari `document.cookie` untuk mendeteksi sesi kedaluwarsa
(`request.js:416-428`), dan `full_name`/`user_image` untuk avatar (`utils/common.js:18-20`).

Saat login, `user_lang` = `frappe.local.lang` yang masih bernilai `conf.lang or "en"` dari `frappe.init`
(`__init__.py:200`), karena `set_user_info` berjalan sebelum `HTTPRequest.set_lang` [S]. Di oracle `"en"` [O].

### 2.6 Body respons login

[O, T5 dan T8]:

```json
{"message":"Logged In","home_page":"desk","full_name":"Administrator"}
```

Semua string. `home_page` untuk System User dihitung di `set_user_info` (baris 209-217):
`get_default_app()` kosong (User.default_app dan System Settings `default_app` `NULL` [O]) → `get_home_page()`:
role home page (tidak ada [O]) → Portal Settings `default_portal_home` (`NULL`) → hooks → Website Settings
`home_page` (`NULL`) → `"me"` → karena `user_type == "System User"` menjadi `"desk"` (tanpa `/`). `default_workspace`
`NULL` [O]. JS login (`login.js:328`) mengarahkan ke `redirect-to` atau `data.home_page`, jadi `"desk"` relatif
terhadap `/login` → `/desk`. Bila cache `redirect_after_login` berisi user ini, body mendapat `redirect_to`.

Website User: `"message": "No App"`, `home_page = get_default_path() or "/" + get_home_page()`. Terlihat pada logout
(Guest adalah Website User): `{"message":"No App","home_page":"/login","full_name":"Guest"}` [O, T23].

Gagal [O]: status 401, `Content-Type: application/json`, **tanpa `Set-Cookie`**, dengan
`WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"`:

```json
{"message":"Invalid login credentials","exc_type":"AuthenticationError"}
{"message":"Incomplete login details","exc_type":"AuthenticationError"}
```

Tidak ada Set-Cookie karena `LoginManager.__init__` melempar sebelum `frappe.local.login_manager` terisi, jadi
`handle_exception` tidak memanggil `clear_cookies`, dan `set_user_info` belum pernah jalan [S, O]. Sesi lama klien
(bila ada) tetap hidup.

### 2.7 CSRF

**Pembuatan** [S, O]: `sessions.get_csrf_token()` membuat token hanya bila belum ada di `session.data.csrf_token`
(`generate_hash()` 56 hex), lalu `session_obj.update(force=True)` (tulis DB + cache, commit). Dipanggil oleh
`www/desk.py:get_context` setiap render `/desk`. Token stabil selama sesi: dua kali muat `/desk` memberi token sama
[O]. Login baru → sesi baru → token baru saat `/desk` berikutnya.

**Letak**: `sessiondata.csrf_token` (DB dan cache), dan di HTML `/desk` sebagai baris terpisah
`frappe.csrf_token = "<HEX56>";` setelah `frappe.boot = ...` (`www/desk.html:68`). **Tidak** ada di dalam
`frappe.boot` [O: boot punya 90 key, tanpa `csrf_token`/`sid`]. Halaman website (`/login`) mendapat
`<script>frappe.csrf_token = "None";</script>` untuk Guest karena f-string dari `None` [O, H].

**Validasi** (`validate_csrf_token`, dijalankan setelah login/resume) [S, setiap cabang O]. Request **lolos** bila
salah satu benar, dievaluasi berurutan:

1. Tidak ada request.
2. Method **tidak** di `{POST, PUT, DELETE, PATCH}`. `GET`, `HEAD`, `OPTIONS`, `QUERY` tidak diperiksa
   (`QUERY` lolos tanpa token [O, T30]; `PATCH` ditolak [O, T31]).
3. `frappe.conf.ignore_csrf` truthy.
4. Sesi kosong.
5. Sesi tidak punya `csrf_token`. Ini berlaku untuk **semua Guest** dan untuk sesi login yang belum pernah membuka
   `/desk`: POST tanpa token sukses [O, T9].
6. `X-Frappe-CSRF-Token` sama dengan token. Bila header kosong/absen, `form_dict.pop("csrf_token")` (dari query,
   form, atau JSON body) dibandingkan [O, T14]. Pop hanya terjadi bila header tidak ada.
7. `Referer` (netloc) atau `Origin` ada di `allowed_referrers` site config (kosong di oracle; `Origin` sama host
   **tidak** cukup [O, T32]).

Selain itu → `frappe.flags.disable_traceback = True` lalu `throw("Invalid Request", CSRFTokenError)` → 400 [O, T11,
T12, T16, T17]:

```json
{"exc_type":"CSRFTokenError","_server_messages":"[\"{\\\"message\\\":\\\"Invalid Request\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<HEX56>\\\"}\"]"}
```

Respons CSRF tetap membawa `Set-Cookie: sid=...` karena `set_user_info` (resume) sudah memanggil `init_cookies`.

Desk mengirim header `X-Frappe-CSRF-Token: frappe.csrf_token` di setiap `frappe.call` (`request.js:251`); form
login mengirim `None` [H]. Antar tab, `desk.js:626-647` menyiarkan `csrf_token` saat boot.

### 2.8 Logout

[S, O T23]: `POST /api/method/logout` (whitelisted `allow_guest=True, methods=["POST"]`; `GET` → 403
`PermissionError` "Not permitted" [O, T24]). Langkah: hook `on_logout` (`clear_session_defaults`) →
`delete_session(sid, user, "User Manually Logged Out")` (Activity Log "Logout", `DELETE FROM tabSessions`, commit,
`hdel` cache) → `clear_cookies()` → `login_as_guest()` (`post_login` untuk Guest, termasuk `on_login`,
`make_session` Guest, `set_user_info` → "No App") → commit. Baris `tabSessions` dan field Redis hilang [O].
Desk logout memanggil `frappe.call({method: "logout"})` lalu `location.href = "/login"` (`desk.js:441-456`).

Respons logout berisi Set-Cookie ganda: set (`sid=Guest`, `system_user=no`, `full_name=Guest`, `user_id=Guest`)
lalu hapus untuk enam cookie; browser memproses berurutan sehingga keenamnya terhapus [O].

### 2.9 `/desk` dan `/login` tanpa sesi

[O, T2, T3, T20]: `GET /desk` (dan `/desk/<apa pun>`) sebagai Guest → `www/desk.py:get_context` →
`frappe.redirect("/login?" + urlencode({"redirect-to": request.path}))` → 301, body kosong (`Content-Length: 0`),
`Location: /login?redirect-to=%2Fdesk` (path di-encode penuh, termasuk `/` → `%2F`), plus cookie Guest. Query string
asli tidak ikut. `/app` dan `/app/<x>` diarahkan 301 ke `/desk` oleh `website_redirects` [O, T4].

`GET /login` saat sudah login → 301 `Location: /desk` [O, T25]. Dengan `?redirect-to=/desk/kt-simple` hasilnya URL
absolut `http://oracle.localhost/desk/kt-simple` (tanpa port, dari `sanitize_redirect`) [O, T26]; tidak dipakai
alur M1.

### 2.10 Tipe JSON per field

| Field | Tipe | Catatan |
| --- | --- | --- |
| login `message` | string | `"Logged In"`, `"No App"`, `"Password Reset"`, atau pesan gagal |
| login `home_page` | string | `"desk"` tanpa slash untuk Administrator; `"/login"` untuk Guest |
| login `full_name` | string | gabungan `first_name`/`last_name` non-kosong dengan spasi |
| `exc_type` | string | nama kelas exception |
| `session_expired` | **int** `1` | bukan bool |
| `_server_messages` | string | JSON list berisi string JSON |
| di dalam pesan: `as_table` | bool `false` | |
| di dalam pesan: `raise_exception` | int `1` | |
| `sessiondata.creation`, `last_updated` | string `"YYYY-MM-DD HH:MM:SS.ffffff"` | zona System Settings, naive. `str(datetime)` menghapus `.ffffff` bila mikrodetik = 0 |
| `sessiondata.session_expiry` | string `"170:00:00"` | |
| `sessiondata.full_name` | `null` setelah login | |
| `sessiondata.user_agent` | string atau `null` | |
| `sessiondata.csrf_token` | string 56 hex | absen sampai `/desk` dibuka |
| `sessiondata.lang` | string | absen sampai `update()` pertama |
| `tabSessions.lastupdate` | `datetime(6)` | |

## 3. Transkrip oracle

Ditangkap 2026-12-07 sekitar 03:51-03:59 GMT dengan `curl` ke `http://127.0.0.1:8020` dan `Host: oracle.localhost`.
Header dari nginx (`Server`, `Date`, `Connection`, `Strict-Transport-Security`, `X-Frame-Options`,
`X-Content-Type-Options`, `X-XSS-Protection`, `Referrer-Policy`) dihilangkan; semuanya berasal dari
`security_headers.conf` nginx frontend, bukan dari Frappe [O].

**T1. GET /login tanpa cookie**

```http
HTTP/1.1 200 OK
Content-Type: text/html; charset=utf-8
X-Page-Name: login
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=Guest; Expires=Mon, 14 Dec 2026 05:51:30 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=no; Path=/; SameSite=Lax
Set-Cookie: full_name=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=Guest; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax
```

Body HTML berisi `<script>frappe.csrf_token = "None";</script>`.

**T2. GET /desk tanpa cookie**

```http
HTTP/1.1 301 MOVED PERMANENTLY
Content-Type: text/html; charset=utf-8
X-Page-Name: desk
Location: /login?redirect-to=%2Fdesk
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=Guest; Expires=Mon, 14 Dec 2026 05:51:30 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=no; Path=/; SameSite=Lax
Set-Cookie: full_name=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=Guest; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax
```

Body kosong. `GET /desk/kt-simple` → `Location: /login?redirect-to=%2Fdesk%2Fkt-simple`. `GET /app` → 301
`Location: /desk`.

**T5. POST /api/method/login, JSON, tanpa cookie**

```http
POST /api/method/login HTTP/1.1
Host: oracle.localhost
Content-Type: application/json

{"usr":"Administrator","pwd":"admin"}
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 70
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID56>; Expires=Mon, 14 Dec 2026 05:51:46 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=yes; Path=/; SameSite=Lax
Set-Cookie: full_name=Administrator; Path=/; SameSite=Lax
Set-Cookie: user_id=Administrator; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax

{"message":"Logged In","home_page":"desk","full_name":"Administrator"}
```

**T8. POST /api/method/login seperti browser** (form-urlencoded, `cmd=login`, cookie Guest dari T1, token `None`)

```http
POST /api/method/login HTTP/1.1
Host: oracle.localhost
Accept: application/json, text/javascript, */*; q=0.01
Content-Type: application/x-www-form-urlencoded
X-Frappe-CSRF-Token: None
X-Requested-With: XMLHttpRequest
Cookie: sid=Guest; system_user=no; full_name=Guest; user_id=Guest; user_lang=en

cmd=login&usr=Administrator&pwd=<PWD>
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 70
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID56>; Expires=Mon, 14 Dec 2026 05:52:20 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=yes; Path=/; SameSite=Lax
Set-Cookie: full_name=Administrator; Path=/; SameSite=Lax
Set-Cookie: user_id=Administrator; Path=/; SameSite=Lax

{"message":"Logged In","home_page":"desk","full_name":"Administrator"}
```

`user_lang` tidak dikirim karena request sudah membawa `user_lang=en` (dedup). Ini identik dengan entri #12 HAR [H].

**T6/T7. Login gagal**

```http
HTTP/1.1 401 UNAUTHORIZED
Content-Type: application/json
Content-Length: 72
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"

{"message":"Invalid login credentials","exc_type":"AuthenticationError"}
```

Tanpa `pwd` (form): body `{"message":"Incomplete login details","exc_type":"AuthenticationError"}`, header sama,
`Content-Length: 71`. Login via `admin@example.com` → 401 (T28). Login `administrator` → 200 (T29).

**T10. GET /desk dengan sesi (belum ada CSRF), cookie jar hanya berisi sid/system_user/full_name/user_id**

```http
HTTP/1.1 200 OK
Content-Type: text/html; charset=utf-8
Content-Length: 168461
X-Page-Name: desk
X-From-Cache: False
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID56>; Expires=Mon, 14 Dec 2026 05:53:27 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax
```

HTML memuat tepat satu `frappe.csrf_token = "<HEX56>";`; sid mentah tidak muncul di HTML.

**T9-T17. CSRF** pada `/api/method/frappe.auth.get_logged_user` (default methods `GET, POST, PUT, DELETE, QUERY`):

| # | Sesi | Method | Token | Status | Body |
| --- | --- | --- | --- | --- | --- |
| T9 | login JSON, belum buka `/desk` | POST | tidak ada | 200 | `{"message":"Administrator"}` |
| T11 | setelah `/desk` | POST | tidak ada | 400 | `CSRFTokenError` (lihat 2.7) |
| T12 | setelah `/desk` | POST | header salah `deadbeef` | 400 | `CSRFTokenError` |
| T13 | setelah `/desk` | POST | header benar | 200 | `{"message":"Administrator"}` |
| T14 | setelah `/desk` | POST | `csrf_token=` di form body | 200 | `{"message":"Administrator"}` |
| T15 | setelah `/desk` | GET | tidak ada | 200 | `{"message":"Administrator"}` |
| T16 | setelah `/desk` | PUT | tidak ada | 400 | `CSRFTokenError` |
| T17 | setelah `/desk` | DELETE | tidak ada | 400 | `CSRFTokenError` |
| T30 | setelah `/desk` | QUERY | tidak ada | 200 | `{"message":"Administrator"}` |
| T31 | setelah `/desk` | PATCH | tidak ada | 400 | `CSRFTokenError` |
| T32 | setelah `/desk` | POST, `Origin`/`Referer` host sama | tidak ada | 400 | `CSRFTokenError` |
| T22 | Guest tanpa cookie | POST `/api/method/ping` | tidak ada | 200 | `{"message":"pong"}` |

Semua respons di tabel membawa `Set-Cookie: sid=...; Max-Age=612000; ...` (diperpanjang). Header lengkap T11:

```http
HTTP/1.1 400 BAD REQUEST
Content-Type: application/json
Content-Length: 296
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID56>; Expires=Mon, 14 Dec 2026 05:53:27 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
```

**T18. GET method non-guest dengan sid tak dikenal** (cookie `sid=<56 hex acak>; system_user=yes; full_name=Administrator; user_id=Administrator; user_lang=en`)

```http
HTTP/1.1 401 UNAUTHORIZED
Content-Type: application/json
Content-Length: 49
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"
Set-Cookie: sid=Guest; Expires=Mon, 14 Dec 2026 05:53:55 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=no; Path=/; SameSite=Lax
Set-Cookie: full_name=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=Guest; Path=/; SameSite=Lax
Set-Cookie: user_image=; Expires=Sun, 06 Dec 2026 03:53:55 GMT; Path=/
Set-Cookie: user_lang=; Expires=Sun, 06 Dec 2026 03:53:55 GMT; Path=/
Set-Cookie: system_user=; Expires=Sun, 06 Dec 2026 03:53:55 GMT; Path=/
Set-Cookie: full_name=; Expires=Sun, 06 Dec 2026 03:53:55 GMT; Path=/
Set-Cookie: sid=; Expires=Sun, 06 Dec 2026 03:53:55 GMT; Path=/
Set-Cookie: user_id=; Expires=Sun, 06 Dec 2026 03:53:55 GMT; Path=/

{"session_expired":1,"exc_type":"SessionExpired"}
```

T19 (`GET /api/method/ping`, sid tak dikenal, tanpa cookie lain): 200 `{"session_expired":1,"message":"pong"}` dengan
pola Set-Cookie yang sama plus `user_lang=en`. T20 (`GET /desk`, sid tak dikenal): 301 ke
`/login?redirect-to=%2Fdesk`, pola Set-Cookie sama, `Content-Length: 0`.

**T21. GET method non-guest sebagai Guest (`sid=Guest`)**

```http
HTTP/1.1 403 FORBIDDEN
Content-Type: application/json
WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"
Set-Cookie: sid=Guest; Expires=...; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=no; Path=/; SameSite=Lax
Set-Cookie: full_name=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=Guest; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax

{"exc_type":"PermissionError","_server_messages":"[\"{\\\"message\\\":\\\"<p>You are not permitted to access this resource. Login to access</p><div>Function <strong>frappe.auth.get_logged_user</strong> is not whitelisted.</div>\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Method Not Allowed\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<HEX56>\\\"}\"]"}
```

**T23. POST /api/method/logout dengan CSRF benar**

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 61
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=Guest; Expires=Mon, 14 Dec 2026 05:54:11 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=no; Path=/; SameSite=Lax
Set-Cookie: full_name=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=Guest; Path=/; SameSite=Lax
Set-Cookie: user_image=; Expires=Sun, 06 Dec 2026 03:54:11 GMT; Path=/
Set-Cookie: user_lang=; Expires=Sun, 06 Dec 2026 03:54:11 GMT; Path=/
Set-Cookie: system_user=; Expires=Sun, 06 Dec 2026 03:54:11 GMT; Path=/
Set-Cookie: full_name=; Expires=Sun, 06 Dec 2026 03:54:11 GMT; Path=/
Set-Cookie: sid=; Expires=Sun, 06 Dec 2026 03:54:11 GMT; Path=/
Set-Cookie: user_id=; Expires=Sun, 06 Dec 2026 03:54:11 GMT; Path=/

{"message":"No App","home_page":"/login","full_name":"Guest"}
```

Sebelum: 1 baris `tabSessions` untuk `sha256(sid)`. Sesudah: 0 baris, `HEXISTS` Redis 0 [O].

**Varian lain** [O]: T25 `GET /login` dengan sesi → 301 `Location: /desk`, `Content-Length: 0`, hanya `Set-Cookie: sid`.
T27 `GET /api/method/login?usr=Administrator&pwd=admin` → 200 login sukses. T33 `OPTIONS` → 200,
`Content-Length: 0`, tanpa Set-Cookie. T35/T36 `POST /api/v1/method/login` dan `/api/v2/method/login` (JSON, tanpa
`cmd`) → 200 `{}`, `Set-Cookie: sid=Guest` (tidak login). T37 `POST /api/method/login/` → 301 dari nginx
(`rewrite ^(.+)/$ $1 permanent`), bukan dari Frappe.

## 4. Query DB yang terlibat

Urutan untuk alur M1. Pembacaan System Settings lewat cache dokumen Single (`tabSingles`, `doctype='System Settings'`).

**Login sukses (Administrator)** [S; SQL bertanda * ditangkap persis O]:

1. System Settings: `disable_user_pass_login`, `allow_login_using_mobile_number`, `allow_login_using_user_name`,
   `allow_consecutive_login_attempts`, `allow_login_after_fail`, `enable_two_factor_auth`, `force_user_to_reset_password`,
   `session_expiry`, `deny_multiple_sessions`.
2. \* `SELECT name, enabled FROM tabUser WHERE (email=%s AND name NOT IN (%s,%s)) OR name=%s LIMIT 1`
   (parameter: `usr` lowercase, `Administrator`, `Guest`, `Administrator`; klausa `OR name=` hanya bila `usr` =
   `administrator`).
3. \* `SELECT name, password FROM __Auth WHERE doctype='User' AND name=%s AND fieldname='password' AND encrypted=0 LIMIT 1`.
4. `tabUser`: `login_before`, `login_after`; `restrict_ip` (via `get_cached_doc`); `user_type, first_name, last_name,
   user_image`; `enabled` (`Session.validate_user`).
5. \* `INSERT INTO tabSessions (sessiondata, user, lastupdate, sid, status) VALUES (%s, %s, %s, <sha256 hex>, 'Active')`.
6. `UPDATE tabUser SET last_login=%s, last_ip=%s, last_active=%s WHERE name=%s` (dalam savepoint; gagal deadlock
   ditelan), lalu Notification `before_change`/`on_update` untuk User.
7. `COMMIT` (eksplisit di `Session.start`).
8. Hook `on_session_creation`: insert `tabActivity Log` (`subject = "Administrator logged in"`, `operation = "Login"`,
   `status = "Success"`, `user`, `full_name`, `ip_address`) [O: baris terlihat].
9. Hook `on_login`: `SELECT` Note yang `notify_on_login` (baca saja).
10. Akhir request: POST → `COMMIT`.

**Login gagal**: langkah 1-3, lalu insert Activity Log `status = "Failed"` dan `COMMIT` di `fail()`, lalu rollback
sisa transaksi.

**Resume cookie** [S]: cache hit → tanpa query sesi. Cache miss →
\* `SELECT user, sessiondata FROM tabSessions WHERE sid=<sha256> AND lastupdate > <now - expiry>`.
Lalu `tabUser` (`user_type, first_name, last_name, user_image`, `restrict_ip`, `language`).

**Sesi kedaluwarsa/tidak dikenal**: `SELECT user FROM tabSessions WHERE sid=%s` (bila user tidak diketahui),
Activity Log "logged out: Session Expired" (hanya bila user ditemukan), `DELETE FROM tabSessions WHERE sid=%s`,
`COMMIT`.

**`/desk` pertama per sesi** (CSRF): `UPDATE tabSessions SET sessiondata=%s, lastupdate=%s WHERE sid=%s`,
`UPDATE tabUser SET last_active, last_ip`, `COMMIT` (di dalam GET).

**Perpanjangan** (after-response, paling sering tiap 600 detik per sesi): sama dengan baris di atas.

**Logout**: Activity Log "Logout", `DELETE FROM tabSessions WHERE sid=%s`, `COMMIT`, clear user default Session
Default Settings, `COMMIT`.

## 5. Kebutuhan M1

### 5.1 Wajib nyata

| # | Perilaku | Alasan |
| --- | --- | --- |
| A1 | `POST /api/method/login` dengan form-urlencoded (`cmd=login`, `usr`, `pwd`) dan JSON; juga `cmd=login` di path lain | Form login Desk asli memakai form + `cmd` [H] |
| A2 | `find_by_credentials`: aturan `administrator`, email untuk non-standard, `strip`, lowercase; tolak bila `disable_user_pass_login` (401 "Login with username and password is not allowed.") | Murah, dan hasilnya terlihat di cookie `user_id` |
| A3 | Verifikasi `pbkdf2_sha256` passlib dari `__Auth` (ab64, rounds dari hash, UTF-8, constant-time) | Inti login |
| A4 | Body sukses `{"message":"Logged In","home_page":"desk","full_name":"Administrator"}` | JS login mengarahkan ke `home_page` |
| A5 | 401 `AuthenticationError` dengan `message` untuk kredensial salah/tidak lengkap, tanpa Set-Cookie | JS login membaca `_server_messages`/default; tanpa ini salah ketik password menghasilkan 5xx |
| A6 | Sesi baru: sid 56 hex, `tabSessions` dengan `sha256` hex dan `sessiondata` berformat Frappe, `UPDATE tabUser` last_login/last_ip/last_active | Kontrak DB; sesi bertahan saat Karat restart |
| A7 | Resume dari cookie `sid` (cache lalu DB dengan ambang expiry), Guest bila tidak ada | Semua request Desk |
| A8 | Sesi tidak dikenal/kedaluwarsa: `session_expired: 1`, cookie Guest + hapus, Guest | Desk menampilkan dialog "Session Expired" dari sini; tanpa ini Karat restart = 5xx atau error console |
| A9 | Cookie persis 2.5: urutan atribut werkzeug, `Max-Age` dari System Settings, dedup, sliding `sid` di setiap respons | Kontrak HTTP (FR-AUTH-1); `user_id` non-HttpOnly dibaca JS |
| A10 | Cookie Guest pada `GET /login` dan respons Guest lainnya | T1 |
| A11 | `/desk` dan `/desk/*` sebagai Guest → 301 `Location: /login?redirect-to=<path ter-encode>`, body kosong | FR-DESK-1, alur sesi habis |
| A12 | Pembuatan CSRF malas di `/desk`, disimpan sinkron (DB + cache) sebelum respons, dirender sebagai `frappe.csrf_token = "..."` | Request Desk berikutnya langsung memakai token |
| A13 | Validasi CSRF untuk POST/PUT/DELETE/PATCH, semua 7 cabang di 2.7, 400 `CSRFTokenError` | `savedocs` adalah POST |
| A14 | `Session.update` dengan ambang `min(expiry/2, 600)` dan `_update_in_cache` | Expiry DB tetap benar; tanpa ini sesi aktif kedaluwarsa setelah 170 jam sejak login, bukan sejak aktivitas terakhir |
| A15 | `Cache-Control: no-store,no-cache,must-revalidate,max-age=0` default di respons non-static | Semua respons oracle membawanya |
| A16 | `GET /login` saat sudah login → 301 `/desk` | Murah; Playwright `login()` bisa dipanggil ulang |

### 5.2 Boleh stub atau ditunda (didaftarkan di `docs/stubs.md`)

"Stub" di sini berarti fitur yang dilewati dengan respons yang **identik** dengan oracle untuk Administrator di
fixture ini. Untuk setelan yang mengubah keamanan, Karat menolak secara eksplisit (fail-closed) alih-alih diam-diam
mengabaikan.

| Fitur | Perilaku M1 | Kenapa aman | Dihapus di |
| --- | --- | --- | --- |
| `LoginAttemptTracker` (FR-AUTH-7) | Tidak dihitung, tidak pernah mengunci | Respons identik selama < 11 kegagalan per 60 detik; Playwright login sekali | M5 |
| 2FA, `force_user_to_reset_password`, `restrict_ip`, `login_before/after`, `deny_multiple_sessions` | Dibaca; bila **aktif** untuk user/site, login ditolak 401 `AuthenticationError` dengan pesan "Not supported by Karat (M1)". Bila nonaktif (keadaan oracle), dilewati | Semua nonaktif di oracle [O]; fail-closed mencegah bypass keamanan | M2 (FR-AUTH-1) |
| Activity Log Login/Logout/Failed (`login_feed`, `logout_feed`, `fail`) | Tidak ditulis | Tidak dibaca alur slice; dicatat juga di `docs/deviations.md` sebagai beda isi DB | M2 |
| Hook `before_login`, `on_login`, `on_session_creation`, `on_logout` | Tidak dijalankan | Untuk fixture ini semuanya tanpa efek terlihat (notes kosong, setup wizard tidak prefill, notify admin off) | M2 (registry hook di `karat-sdk`) |
| `home_page` | Rantai fallback dibaca dari DB: `default_app` → role `home_page` → Portal Settings → Website Settings → `"me"` → `"desk"` untuk System User. Cabang yang belum di-port (`default_app` terisi, hooks `get_website_user_home_page`/`role_home_page` dari app lain, `default_workspace` terisi, Website User) mengembalikan error terdaftar, bukan tebakan | Untuk Administrator semua input `NULL` dan hasilnya `"desk"` [O]; jangan hardcode tanpa membaca DB | M2 |
| `redirect_to` dari `redirect_after_login` | Tidak pernah dikirim | Hanya diisi alur OAuth | M5 |
| Header `WWW-Authenticate` pada 401/403 | Tidak dikirim | Hanya di jalur error; tidak dipakai Desk | M2 (bersama FR-API-5) |
| Logout | Implementasi nyata disarankan (murah: hapus sesi + cookie + body "No App"); bila ditunda, `POST /api/method/logout` harus tetap tidak 5xx | Tidak ada di skenario acceptance | M1 atau M2 |
| Header `Authorization` (`token`, `Basic`, `Bearer`) (FR-AUTH-3) | Diabaikan | Desk memakai cookie | M2 |
| Argon2 (FR-AUTH-5) | Hash `$argon2` → error terdaftar (bukan 5xx tanpa pesan) | Tidak ada hash argon2 di oracle [O]; oracle sendiri tak bisa memverifikasinya | M2 |
| Hash ulang `needs_update` | Tidak pernah (pbkdf2 tidak pernah `needs_update` di oracle [O]) | Identik untuk pbkdf2 | M2 bersama argon2 |
| Redis untuk sesi (FR-AUTH-2) | Cache in-process + `tabSessions` (5.3) | Satu proses `karat serve` di M1 | M2 |
| Scheduler `clear_expired_sessions` | Tidak ada; sesi kedaluwarsa dihapus saat diakses | Sama terlihat dari luar | M5 |

Baris yang diusulkan untuk `docs/stubs.md`:

```markdown
| `POST /api/method/login` | Tanpa LoginAttemptTracker, tanpa hook, tanpa Activity Log; 2FA/restrict_ip/jam login/deny_multiple_sessions aktif → 401 "Not supported by Karat (M1)" | M1 | M2 (tracker: M5) |
| Sesi | `tabSessions` + cache in-process, bukan Redis | M1 | M2 |
| `POST /api/method/logout` | (bila ditunda) ... | M1 | M2 |
```

### 5.3 Usulan penyimpanan sesi M1 tanpa Redis oracle

Rancangan: **`tabSessions` sebagai sumber kebenaran, cache in-process sebagai pengganti hash Redis `session`.**

- Insert, update, dan delete sesi ditulis ke `tabSessions` dengan format persis Frappe (2.4), di transaksi request.
- Cache: `HashMap<sid_hash, CachedSession>` di belakang `std::sync::RwLock` (tidak ditahan melewati `.await`).
  Semantik meniru cache Frappe: hit → cek expiry memakai `session_expiry` dan `last_updated` milik sesi;
  miss → baca DB dengan ambang System Settings dan tandai `update_in_cache`.
- CSRF baru dan logout memperbarui cache dan DB sebelum respons dikirim.

Dampak kompatibilitas:

- Karat tetap bisa me-resume sesi yang ditulis oracle di DB yang sama (jalur cache-miss Frappe), dan oracle bisa
  me-resume sesi Karat, selama `sessiondata` berformat sama. Uji bolak-balik DB (Kontrak 1) tidak terganggu.
- Oracle hanya menulis `tabSessions` paling sering tiap 600 detik; data terbaru (misalnya `lang`) ada di Redis
  oracle. Karena SPEC melarang keduanya jalan bersamaan pada DB yang sama, ini tidak menjadi masalah.
- Restart Karat tidak mengeluarkan user (cache kosong → DB), berbeda dengan menyimpan sesi hanya di memori.
- Lebih dari satu proses `karat serve` akan punya cache yang tidak sinkron (logout di satu proses tidak terlihat
  di proses lain sampai entri cache-nya kedaluwarsa). M1 hanya satu proses. Di M2 cache diganti Redis milik Karat
  sendiri (format nilai JSON, bukan pickle; key boleh meniru `<db_name>|session` tetapi isinya tidak kompatibel dengan
  Frappe, sehingga Redis tetap tidak boleh dibagi).
- `login_failed_count/time`, `bootinfo`, `home_page`, `redirect_after_login` di Redis oracle tidak dibaca Karat.
  Untuk M1 tidak ada yang bergantung padanya.

## 6. Jebakan dan kasus tepi

1. **sid di DB di-hash.** `tabSessions.sid` dan field Redis = `sha256_hex(sid)`; cookie dan `frappe.session.sid`
   memegang sid mentah. `"Guest"` tidak di-hash. Implementasi yang menyimpan sid mentah tidak bisa me-resume sesi
   oracle dan sebaliknya.
2. **Login sebelum CSRF.** Login dikerjakan di fase sesi, sebelum CSRF, dan CSRF memakai sesi baru. Bila Karat
   memeriksa CSRF terhadap sesi lama (dari cookie) sebelum handler login, browser yang sesi lamanya punya token akan
   ditolak 400 saat login ulang dengan `X-Frappe-CSRF-Token: None`, sedangkan oracle menerimanya.
3. **Sesi tanpa token lolos CSRF.** POST tanpa token sukses sampai `/desk` pertama kali dirender (T9). Jangan
   "memperbaiki" ini menjadi selalu menolak; Guest juga tidak pernah diperiksa.
4. **`QUERY` aman.** Hanya `POST, PUT, DELETE, PATCH` yang diperiksa; `QUERY` lolos dan di-rollback.
5. **Pemicu login sempit.** Hanya path persis `/api/method/login` atau `cmd=login`. `/api/v1/method/login` dan
   `/api/v2/method/login` tanpa `cmd` tidak login dan menjawab `{}` (T35, T36). GET juga bisa login (T27).
6. **ab64.** Hash Administrator oracle punya `.` di checksum. `base64::STANDARD` langsung akan gagal.
7. **Administrator tidak bisa login lewat email.** `find_by_credentials` mengecualikan `STANDARD_USERS` dari pencarian
   email.
8. **Gagal login tanpa Set-Cookie.** Jangan mengirim cookie Guest atau penghapusan di respons 401 login.
9. **Set-Cookie ganda dan urutan hapus.** Respons session-expired dan logout memuat set lalu hapus untuk nama yang
   sama; urutan set-sebelum-hapus wajib (browser mengambil yang terakhir). Urutan di antara cookie yang dihapus acak
   di oracle (iterasi `set` Python); difftest perlu membandingkan sebagai multiset per fase.
10. **Dedup cookie.** Hanya `sid` yang selalu dikirim; cookie lain hanya bila nilainya berbeda dari cookie request
    (setelah `unquote`). `user_image` kosong tidak pernah dikirim. Tanpa dedup, Karat mengirim header tambahan yang
    berbeda dari oracle.
11. **`Expires` dari `Max-Age`.** Dihitung `now(UTC) + max_age` saat respons, bukan dari umur sesi. Cookie hapus
    memakai `now - 1 hari`; oracle memakai `datetime.now()` naive (UTC di container). Pakai UTC.
12. **`full_name` null.** `sessiondata.full_name` selalu `null` untuk sesi hasil login karena urutan
    `make_session` sebelum `set_user_info`. Jangan isi nama.
13. **Format JSON `sessiondata`.** Kunci terurut, `separators=(",", ":")`, `ensure_ascii=True` (non-ASCII menjadi
    `\uXXXX`). `serde_json::Map` hanya terurut bila fitur `preserve_order` tidak aktif di graf dependency; fitur cargo
    bersifat terunifikasi, jadi pakai `BTreeMap` eksplisit. Untuk ASCII-escape perlu formatter khusus; Frappe sendiri
    membaca kedua bentuk, jadi ini hanya soal kesamaan byte.
14. **Datetime string.** `str(datetime)` menghapus bagian `.ffffff` bila mikrodetik 0. Parser Karat harus menerima
    `YYYY-MM-DD HH:MM:SS` dengan dan tanpa pecahan. Waktu dalam zona System Settings (`Asia/Jakarta`), bukan UTC.
15. **Dua sumber expiry.** Cabang cache memakai `session_expiry` sesi, cabang DB memakai System Settings saat ini.
16. **`session_expired` int.** `1`, bukan `true`; dan menempel ke body respons apa pun di request itu.
17. **`sid` dari parameter.** `form_dict.sid` (query/body) mengalahkan cookie dan dibuang dari `form_dict`.
18. **`user_lang` saat login** = `conf.lang or "en"`, bukan bahasa user.
19. **`home_page` tanpa slash** (`"desk"`) untuk System User, tetapi `"/login"` untuk Guest.
20. **`MAX_PASSWORD_SIZE`** dihitung dalam code point (`len` Python), bukan byte.
21. **Request IP.** Frappe mempercayai `X-Forwarded-For` entri pertama tanpa syarat. Karat yang berjalan tanpa
    nginx sebaiknya mengikuti aturan yang sama untuk kesamaan perilaku, dan dokumentasi deploy harus menyebut bahwa
    proxy di depan Karat wajib menimpa header itu.
22. **Header keamanan** (`Strict-Transport-Security`, `X-Frame-Options`, dst.) datang dari nginx oracle, bukan Frappe.
    Difftest tidak boleh menuntutnya dari Karat kecuali Karat sengaja menirunya.
23. **`encryption_key` tidak ada** di `site_config.json` oracle (key yang ada: `db_name, db_password, db_type, db_user,
    developer_mode, flow_server_secret, installed_apps`) [O]. Frappe membuatnya saat pertama kali butuh dan menulis
    ke site config. Tidak menyentuh login M1, tetapi FR-AUTH-6 harus memutuskan perilaku ini.
24. **Status text.** Werkzeug menulis `401 UNAUTHORIZED`, `301 MOVED PERMANENTLY` (huruf besar); 301 dari nginx
    tertulis `Moved Permanently`. Browser tidak peduli; jangan dijadikan asersi difftest.
25. **Argon2 di oracle rusak.** Oracle tidak punya backend argon2, jadi FR-AUTH-5 untuk argon2 tidak bisa di-difftest
    terhadap oracle. Perlu keputusan (ADR) sebelum M2: verifikasi di Karat sebagai deviasi, atau tiru kegagalan.

## 7. Usulan desain Rust

Selaras SPEC: logika di `karat-auth`, perakitan request di `karat-http`, tipe bersama di `karat-core`. Error dengan
`thiserror`, tanpa `unwrap/expect/unsafe` di luar test.

### 7.1 Modul `karat-auth`

```text
karat-auth/src/
  password.rs   // passlib pbkdf2_sha256 (+ argon2 di M2)
  session.rs    // SessionData, Session, SessionStore, expiry
  cookies.rs    // CookieManager + formatter werkzeug
  csrf.rs       // validate_csrf
  login.rs      // LoginManager: login, resume, logout, set_user_info
  error.rs      // AuthError
```

Dependency baru (wajib dicatat di `docs/deps.md`): `pbkdf2` (fitur `hmac`, tanpa default), `sha2`, `base64`,
`subtle` (bandingkan konstan-waktu), sumber acak (`getrandom` atau `rand`) untuk sid/token, `chrono` (sudah
direncanakan) untuk waktu zona System Settings dan tanggal cookie, `indexmap` (sudah direncanakan) untuk urutan
cookie. `argon2` ditunda ke M2. Format cookie ditulis tangan, bukan crate `cookie`, supaya urutan atribut sama
dengan werkzeug.

### 7.2 Password

```rust
pub enum StoredHash {
    Pbkdf2Sha256 { rounds: u32, salt: Vec<u8>, checksum: [u8; 32] },
    Argon2(String), // PHC apa adanya; M2
}

#[derive(Debug, thiserror::Error)]
pub enum HashError {
    #[error("hash could not be identified")]
    Unknown,            // padanan passlib UnknownHashError
    #[error("malformed pbkdf2_sha256 hash")]
    Malformed,
    #[error("argon2 not supported yet")]
    Argon2Unsupported,  // stub M1, terdaftar
}

pub fn parse(stored: &str) -> Result<StoredHash, HashError>;
pub fn verify(password: &str, stored: &str) -> Result<bool, HashError>;
pub fn hash_default(password: &str, salt16: [u8; 16]) -> String; // 29000 rounds; dipakai mulai M2
fn ab64_decode(s: &str) -> Result<Vec<u8>, HashError>;          // '.' -> '+', STANDARD_NO_PAD
fn ab64_encode(b: &[u8]) -> String;                               // '+' -> '.'
```

Inti verifikasi (sudah dikompilasi dan dijalankan [R]): `pbkdf2::pbkdf2_hmac::<sha2::Sha256>(pwd.as_bytes(), &salt,
rounds, &mut out)` lalu `subtle::ConstantTimeEq`. Rounds diambil dari hash, bukan konstanta.

Uji unit yang diusulkan:

```rust
#[test]
fn passlib_vectors() {
    let v = [
        ("admin", "$pbkdf2-sha256$29000$AAECAwQFBgcICQoLDA0ODw$5EJZlrUPCwAmv8JIxB7YNaW2ZjsgVO/AslumxSB26h4"),
        ("Karat#Test1", "$pbkdf2-sha256$29000$.//..//..//..//..//..w$N1mA7OnMLuNjl4an5vGoDcFNYGqm2h8XH604nrzKySI"),
        ("pässwörd", "$pbkdf2-sha256$1000$AAAAAAAAAAAAAAAAAAAAAA$6Uha06VCeUunY2NxfQyx91yAL72bYawHblFyIfgv6PY"),
    ];
    for (pwd, h) in v {
        assert_eq!(verify(pwd, h).unwrap(), true);
        assert_eq!(verify("wrong", h).unwrap(), false);
    }
    assert_eq!(hash_default("admin", core::array::from_fn(|i| i as u8)), v[0].1);
}
```

Ditambah uji integrasi (DB dari `fixtures/snapshot.sql.gz`): baca `__Auth` Administrator, `verify("admin", h)` →
`true`, `verify("Admin", h)` → `false`. Hash tidak disalin ke source.

### 7.3 Sesi

```rust
/// Isi `tabSessions.sessiondata`. BTreeMap: kunci terurut seperti frappe.as_json, dan kunci yang
/// tidak dikenal Karat (impersonated_by, audit_user, session_end) tetap terbawa.
pub struct SessionData(pub BTreeMap<String, serde_json::Value>);

pub struct Session {
    pub sid: String,          // mentah; "Guest" untuk tamu; "" setelah clear_cookies
    pub user: String,
    pub data: SessionData,
    pub update_in_cache: bool,
}

impl Session {
    pub fn sid_hash(&self) -> Option<String>; // None untuk Guest/kosong
}

#[async_trait]
pub trait SessionStore: Send + Sync {
    async fn load(&self, ctx: &mut Ctx, sid_hash: &str, expiry: Expiry) -> Result<Option<Loaded>, AuthError>;
    async fn insert(&self, ctx: &mut Ctx, s: &Session) -> Result<(), AuthError>;
    async fn update(&self, ctx: &mut Ctx, s: &Session, now: NaiveDateTime) -> Result<(), AuthError>;
    async fn delete(&self, ctx: &mut Ctx, sid_hash: &str) -> Result<(), AuthError>;
}

pub struct DbSessionStore { cache: std::sync::RwLock<HashMap<String, SessionData>> } // M1
// M2: RedisSessionStore (Redis milik Karat, nilai JSON)

pub struct Expiry { pub seconds: i64, pub period: String } // dari System Settings; "170:00" -> "170:00:00"
pub fn parse_expiry(raw: Option<&str>) -> Expiry;          // kosong -> "240:00:00"; cint semantics
```

`load` meniru `get_session_data`: cache dulu (cek expiry milik sesi dan `session_end`), lalu DB dengan
`lastupdate > now - expiry`, dan menghapus bila tidak ditemukan. `Loaded` membawa flag `from_db` untuk
`update_in_cache`.

### 7.4 Cookie

```rust
pub struct CookieSpec { value: String, max_age: Option<i64>, httponly: bool, secure: bool }
pub struct CookieManager { set: IndexMap<String, CookieSpec>, delete: Vec<String> }

impl CookieManager {
    pub fn set(&mut self, req: &RequestCookies, key: &str, value: &str, dedup: bool);
    pub fn init_sid(&mut self, session: &Session, expiry: &Expiry, scheme_https: bool);
    pub fn clear_session_cookies(&mut self); // full_name, user_id, sid, user_image, user_lang, system_user
    pub fn headers(&self, now_utc: DateTime<Utc>) -> Vec<HeaderValue>; // set dulu, lalu hapus
}
```

Formatter: `name=quote(value)` lalu atribut dalam urutan werkzeug `Expires, Max-Age, Secure, HttpOnly, Path,
SameSite`. `quote` meniru `urllib.parse.quote` dengan safe `/` (huruf, angka, `_.-~/` tidak di-encode). Tanggal
`%a, %d %b %Y %H:%M:%S GMT` dalam UTC. Hapus: `name=; Expires=<now-1d>; Path=/`.

### 7.5 CSRF

```rust
pub fn validate_csrf(
    method: &http::Method,
    session: &Session,
    header: Option<&str>,
    form: &mut FormDict,          // csrf_token di-pop hanya bila header kosong
    conf: &SiteConfig,            // ignore_csrf, allowed_referrers
    referer: Option<&str>,
    origin: Option<&str>,
) -> Result<(), AuthError>;      // AuthError::Csrf -> 400 CSRFTokenError "Invalid Request"

pub fn ensure_csrf_token(ctx: &mut Ctx, store: &dyn SessionStore) -> Result<String, AuthError>; // /desk
```

Metode tak-aman sebagai konstanta tunggal `UNSAFE = [POST, PUT, DELETE, PATCH]`, dipakai juga oleh aturan commit
(`sync_database`) supaya keduanya tidak menyimpang.

### 7.6 Login dan alur request

```rust
pub enum SessionOutcome { LoggedIn(LoginBody), Resumed, Guest { session_expired: bool } }

pub struct LoginBody { pub message: &'static str, pub home_page: String, pub full_name: String }

/// Padanan LoginManager.__init__: dipanggil karat-http sebelum routing dan sebelum CSRF.
pub async fn establish_session(
    ctx: &mut Ctx, store: &dyn SessionStore, req: &RequestParts, form: &mut FormDict,
) -> Result<SessionOutcome, AuthError>;

pub async fn logout(ctx: &mut Ctx, store: &dyn SessionStore) -> Result<LoginBody, AuthError>;

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("{0}")]
    Authentication(String),   // 401 {"message": .., "exc_type": "AuthenticationError"}, tanpa Set-Cookie bila saat login
    #[error("Invalid Request")]
    Csrf,                     // 400 CSRFTokenError via _server_messages
    #[error("session expired")]
    SessionExpired,           // 401 {"session_expired":1,"exc_type":"SessionExpired"}
    #[error("not supported by Karat (M1): {0}")]
    Unsupported(&'static str),// stub fail-closed, terdaftar
    #[error(transparent)]
    Hash(#[from] HashError),
    #[error(transparent)]
    Db(#[from] karat_db::Error),
}
```

`Ctx` (dari `karat-core`) perlu memuat: `session: Session`, `cookies: CookieManager`, `request_ip: String`,
`lang: String`, `response_extra: serde_json::Map` (untuk `session_expired`, `message`, `home_page`, `full_name`), dan
flag `commit`.

Urutan middleware di `karat-http`, meniru `app.py`:

1. Resolve site, buat `Ctx`.
2. Parse `form_dict` (query + form, atau JSON), buang `_`.
3. Bila bukan `OPTIONS`: `request_ip` → `establish_session` (login bila path persis `/api/method/login` atau
   `form.cmd == "login"`, selain itu resume) → lang → `validate_csrf` → `cookies.init_sid`. Error login dirender
   tanpa cookie.
4. Routing. Handler `/api/method/login` tidak melakukan apa-apa selain mengembalikan `response_extra`.
5. Sukses: commit bila method di `UNSAFE` atau `ctx.flags.commit`, selain itu rollback; lalu
   `store.update` bila ambang terlampaui. Di Frappe ini terjadi setelah respons terkirim; di Karat boleh sebelum
   (lebih aman, beda latensi saja), kecuali CSRF baru dan logout yang wajib sinkron.
6. `process_response`: `Cache-Control` default bila handler tidak mengisi, lalu header Set-Cookie dari
   `CookieManager`.

### 7.7 Skenario difftest yang diusulkan (`scenarios/desk/` atau `scenarios/auth/`)

- Login JSON sukses: status, body, nama dan atribut cookie (normalisasi nilai `sid` dan `Expires`).
- Login form + `cmd=login` + cookie Guest lengkap: memastikan dedup (`user_lang` tidak dikirim).
- Login password salah dan `pwd` kosong: 401, body, tidak ada Set-Cookie.
- `GET /desk` tanpa cookie: 301 dan `Location`.
- POST tanpa token sebelum dan sesudah `/desk`; POST dengan token; `QUERY` tanpa token.
- sid tak dikenal: 401 `SessionExpired` dan pasangan set/hapus cookie (dibandingkan sebagai multiset per fase).
- Bolak-balik DB: sesi dibuat Karat, baris `tabSessions` dibaca oracle (`frappe.sessions` cache-miss) dan sebaliknya.

## 8. Koreksi dan catatan implementasi (tahap S2)

Ditulis saat `karat-auth` diimplementasikan (7 Des 2026). Bila bertentangan dengan bagian di atas, bagian ini
yang berlaku.

1. **Bentuk fail-closed mengikuti D-4**, bukan 401 "Not supported by Karat (M1)" (§5.2 ditulis sebelum D-4):
   2FA, `force_user_to_reset_password`, `restrict_ip`, `deny_multiple_sessions`, cabang `home_page` yang belum
   di-port, Notification User saat login, dan Session Default saat logout menjawab 501
   `NotImplementedError` `Karat M1: <fitur>`. Daftar lengkap: `S-AUTH-01..10` di `docs/stubs.md`.
2. **Header `Authorization`** (§5.2 "diabaikan"): header dua bagian (`token a:b`, `Basic x`, `Bearer x`) dijawab
   D-4 (S-AUTH-07) supaya klien API tidak diam-diam diperlakukan sebagai Guest/sesi cookie; satu bagian tetap
   diabaikan seperti upstream (lifecycle §3.13).
3. **`WWW-Authenticate`** (§5.2 "tidak dikirim") sudah dikirim pipeline S1 untuk 401/403 bila OAuth Settings
   `show_protected_resource_metadata` = 1, sama dengan oracle.
4. **Login paralel 500 di oracle** (akar gaps J1) [O]: `update_user_metadata` dibungkus
   `savepoint(QueryDeadlockError)`, dan `database/mariadb/mysqlclient.py:is_deadlocked` juga menganggap
   `ER_CHECKREAD` (1020, `innodb_snapshot_isolation=1` di MariaDB 11.8) sebagai deadlock. MariaDB me-rollback
   seluruh transaksi pada 1020/1213, jadi `rollback to savepoint` gagal 1305 dan login berakhir 500
   `OperationalError: (1305, 'SAVEPOINT ... does not exist')`. Enam login Administrator serentak ke oracle:
   lima 500, satu 200. Karat meniru urutannya (savepoint, 1020/1213 ditelan, rollback ke savepoint), sehingga
   balapan yang sama juga 500 di Karat (`exc_type` `Exception`, bukan `OperationalError`, lihat DEV-1/S1).
   Harness dan uji `crates/karat-auth/tests/auth_db.rs` menjalankan login secara serial.
5. **`user_lang` Guest selalu `conf.lang or "en"`** (melengkapi §2.5): `set_user_info` berjalan sebelum
   `HTTPRequest.set_lang`, dan `Session.resume` hanya memanggil `get_user_lang` untuk sid bukan Guest. Jadi
   `Accept-Language`/`preferred_language` hanya mengubah `frappe.local.lang` untuk sisa request (terjemahan,
   boot web), bukan cookie. Untuk sesi login, cookie `user_lang` saat resume = `get_user_lang(user)`.
6. **Sesi user yang sudah dihapus**: `LoginManager.__init__` menangkap `AttributeError` dari `get_user_info`
   lalu membuat sesi Guest dengan `set_user_info(resume=False)`, jadi body mendapat `message: "No App"`,
   `home_page: "/login"`, `full_name: "Guest"` (lalu `message` ditimpa hasil method). Karat meniru cabang ini.
7. **`last_login` vs `last_active`**: `Session.start` mengirim string `now()` (6 digit) ke keduanya; `last_login`
   bertipe `varchar(140)` sehingga tersimpan sebagai teks itu. `Session.update` mengirim datetime.
8. **Desain Rust aktual** (berbeda dari §7): modul `session.rs` (sesi, cache, `update`), `login.rs`
   (`HTTPRequest`, `LoginManager`, cookie, logout), `csrf.rs`, `user.rs` (`tabUser`, `find_by_credentials`,
   `check_password`), `home.rs`, `lang.rs`, `layer.rs` (`SessionLayer`). Tanpa trait `SessionStore`: M1 hanya
   punya satu penyimpanan (tabSessions + cache in-process); Redis Karat di M2 menggantikan fungsi
   `cache_get/cache_set/cache_del`. Antarmuka publik: `docs/m1/interfaces.md` bagian `karat-auth`.
9. **`Session.update` setelah respons** di-spawn dari `SessionLayer::finish` (keputusan ambang memakai waktu
   saat respons dibangun). Bila request lain membuat `csrf_token` sejak data request ini dibaca, token itu
   dipertahankan (DEV-8).
