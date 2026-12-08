# M2: autentikasi lengkap (FR-AUTH-1..5) dan sesi di Redis milik Karat

Catatan riset untuk `karat-auth` di M2. Melanjutkan [docs/m1/auth.md](../m1/auth.md) (login Administrator, sesi
`tabSessions` + cache in-process, cookie, CSRF, logout); bagian yang sudah benar di M1 tidak diulang, hanya dirujuk.
Cakupan baru: login semua jenis user dan semua cabang gagal, Activity Log, hook login, `home_page` lengkap,
`validate_ip_address`, `deny_multiple_sessions`, header `Authorization` (`token`, `Basic`, `Bearer`), dekripsi
`api_secret`, sesi di Redis milik Karat, `needs_update`/hash baru, dan stub M1 bermilestone M2
(S-AUTH-01/02/04/05/07/08/10). Baseline: Frappe `v16.63.1` (`reference/frappe`), oracle `http://oracle.localhost:8020`,
Karat HEAD `2de37a8` (binary `target/debug/karat` build 16:29). Ditangkap 7 Des 2026 sekitar 19:10–19:30 WIB.

Label verifikasi:

- **[O]** diverifikasi ke oracle yang berjalan: curl, query DB, `redis-cli` baca-saja, atau bench console baca-saja
  (spy `frappe.db.sql`, transaksi di-rollback).
- **[P]** dihitung dengan library Python di container oracle tanpa DB/HTTP (Python 3.14.8, `base64`, `cryptography`
  50.0.2, `passlib` 1.7.4).
- **[K]** diamati pada Karat HEAD di DB pribadi `karat_m2auth` (port 18157, sudah dimatikan).
- **[S]** hanya dari membaca source; belum diamati.

`sid`, token CSRF, `__frappe_exc_id`, dan hash disamarkan (`<SID56>`, `<HEX>`). Semua tulisan ke oracle hanya efek
samping login/logout user uji (sesi, Activity Log, `tabUser.last_*`), sama seperti yang dilakukan harness.

## 0. Ringkasan

- Login `user_limited` dan `user_perm` dengan password buatan oracle **sudah** menghasilkan body dan cookie
  (nama, nilai ter-quote, atribut, dedup) yang sama di Karat HEAD [O][K]. Acceptance M2 butir 3 tinggal diformalkan
  sebagai skenario difftest; yang belum sama adalah efek DB (Activity Log, S-AUTH-01).
- `validate_auth` berjalan **setelah** CSRF dan login/resume, dan juga untuk `OPTIONS`. Header `Authorization` dua
  bagian yang gagal menghasilkan 401 `{"exc_type":"AuthenticationError"}` tanpa pesan, kecuali Basic yang base64-nya
  rusak (400 `InvalidAuthorizationToken`). `Bearer` tak dikenal diabaikan bila ada sesi cookie login, sedangkan
  `token` salah tetap 401 dan menghapus cookie [O].
- Jalur sukses token/Basic **tidak bisa** di-difftest terhadap oracle sekarang: oracle tidak punya `encryption_key`
  di `site_config.json` dan tidak ada user ber-`api_key` [O]. Membuat key di oracle menulis `site_config.json`
  (`get_encryption_key`), jadi itu perubahan konfigurasi oracle dan butuh keputusan (Pertanyaan 1).
- Redis Karat: hash `<db_name>|session`, field `sha256(sid)`, nilai JSON `sessiondata`, **tanpa TTL**, sama
  bentuknya dengan oracle kecuali encoding (pickle → JSON) [O]. Kegagalan koneksi Redis diperlakukan sebagai cache
  miss seperti `RedisWrapper` (sesi tetap jalan dari `tabSessions`) [S].
- S-AUTH-04 tidak bisa dihapus utuh di M2: 2FA dan `force_user_to_reset_password` mengirim email/SMS
  (`frappe.sendmail(delayed=False)`, FR-JOB-4 di M6). `restrict_ip` dan `deny_multiple_sessions` bisa nyata.
- Activity Log ditulis dari `karat-auth`, tetapi insert dokumen ada di `karat-doc`, yang bergantung pada `karat-auth`
  (siklus). Perlu jembatan (pola `SessionLayer`/`PermBridge`) atau memindahkan akses data sesi ke `karat-core`.

## 1. Sumber upstream

Path relatif ke `reference/frappe/frappe/`. Bagian yang sudah ada di M1 §1 (cookie, CSRF dasar, `Session.start`,
`resume`, `update`) tidak diulang kecuali ada temuan baru.

| Path:fungsi | Baris | Isi yang relevan untuk M2 |
| --- | --- | --- |
| `app.py:application` | 109-176 | `init_request` lalu `validate_auth()` **sebelum** cabang `OPTIONS` |
| `app.py:handle_exception` | 364-438 | `e.__class__ == AuthenticationError` (kelas persis) → `login_manager.clear_cookies()` bila ada; 401 HTML = ErrorPage "Session Expired" |
| `app.py:sync_database` | 441-455 | `session_obj.update` sebagai after-response (juga untuk request token) |
| `auth.py:HTTPRequest.__init__`, `validate_csrf_token` | 34-102 | CSRF sebelum `validate_auth` |
| `auth.py:LoginManager.__init__` | 129-149 | login vs resume; `except (AttributeError, DoesNotExistError)` → Guest |
| `auth.py:LoginManager.login` | 151-173 | `before_login`, `disable_user_pass_login`, `get_cached_user_pass`, authenticate, `clear_cache(user)`, 2FA, force reset |
| `auth.py:LoginManager.post_login` | 175-182 | `on_login` → IP → jam → info → `make_session` → `setup_boot_cache` → `set_user_info` |
| `auth.py:LoginManager.set_user_info` | 195-230 | Website User vs System User, `default_app`, `redirect_after_login` |
| `auth.py:LoginManager.make_session`, `clear_active_sessions` | 235-266 | `on_session_creation`; `deny_multiple_sessions` (conf atau System Settings) |
| `auth.py:LoginManager.authenticate` | 268-301 | urutan cek, tracker IP dan user, pesan `fail` |
| `auth.py:LoginManager.force_user_to_reset_password` | 303-319 | `last_password_reset_date or today()`, `date_diff > hari` |
| `auth.py:LoginManager.fail` | 330-336 | `response.message`, `add_authentication_log(..., "Failed")`, **commit**, `raise AuthenticationError` |
| `auth.py:LoginManager.run_trigger` | 338-340 | `frappe.call(get_attr(path), login_manager=self)` per hook |
| `auth.py:LoginManager.validate_hour` | 342-358 | `login_before`/`login_after` |
| `auth.py:LoginManager.logout` | 375-386 | `on_logout`, `delete_session(frappe.session.sid)`, `login_as_guest` |
| `auth.py:validate_ip_address` | 472-513 | lewati `/api/method/frappe.realtime.*`; `request_ip.startswith(ip)`; bypass 2FA |
| `auth.py:get_login_attempt_tracker`, `LoginAttemptTracker` | 516-638 | FR-AUTH-7 (M5), dicatat di 2.9 |
| `auth.py:validate_auth` | 641-664 | split header, OAuth, API key, hook, 401, `validate_ip_address` |
| `auth.py:validate_oauth` | 667-704 | `Bearer` → `OAuth Bearer Token.scopes`; `AttributeError` ditelan |
| `auth.py:validate_auth_via_api_keys` | 707-730 | `basic`/`token`, `binascii.Error` → `InvalidAuthorizationToken`, `(AttributeError, TypeError, ValueError)` ditelan |
| `auth.py:validate_api_key_secret` | 733-759 | lookup `api_key`+`enabled`, `get_decrypted_password`, `set_user` hanya bila login_manager Guest |
| `auth.py:validate_auth_via_hooks`, `check_request_ip` | 762-769 | `auth_hooks` |
| `__init__.py:set_user` | 381-394 | `session.user`, `session.sid = username`, `session.data = {}`, cache per request dibuang |
| `sessions.py:clear_sessions`, `get_sessions_to_clear` | 52-95 | offset `simultaneous_sessions`, `keep_current`, `force` |
| `sessions.py:delete_session` | 98-130 | cari `user` di `tabSessions`, `logout_feed`, DELETE, commit, `hdel` |
| `sessions.py:get_expired_sessions`, `clear_expired_sessions` | 142-154 | scheduler (M5) |
| `sessions.py:Session.*` | 248-494 | sama dengan M1 §2.4; `update()` memakai `frappe.session.user` |
| `sessions.py:update_user_metadata` | 497-533 | savepoint, `run_notifications` |
| `utils/password.py:passlibctx` | 15-20 | `CryptContext(schemes=["pbkdf2_sha256", "argon2"])` |
| `utils/password.py:get_decrypted_password` | 23-48 | `__Auth` `encrypted=1`, `decrypt`, `raise_exception` |
| `utils/password.py:check_password`, `update_password` | 100-177 | `needs_update` → hash ulang skema default |
| `utils/password.py:encrypt`, `decrypt`, `get_encryption_key` | 206-251 | Fernet; key dibuat **dan ditulis ke site config** bila tidak ada |
| `core/doctype/user/user.py:User.find_by_credentials` | 1003-1047 | email/`administrator`/mobile/username, `check_password(delete_tracker_cache=False)` |
| `core/doctype/user/user.py:notify_admin_access_to_system_manager` | 1562-1581 | hook `on_session_creation`, email bila `conf.notify_admin_access_to_system_manager` |
| `core/doctype/user/user.py:generate_keys` | 1701-1717 | api key/secret 15 karakter hex (`generate_hash(length=15)`) |
| `core/doctype/activity_log/activity_log.py:ActivityLog`, `add_authentication_log` | 12-81 | `before_insert` (full_name, `strip_html`), `validate` (status, timeline, `ip_address`) |
| `core/doctype/activity_log/feed.py:login_feed`, `logout_feed` | 11-20 | subject `"{0} logged in"`, `"{0} logged out: {1}"` dengan `frappe.bold` |
| `core/doctype/session_default_settings/session_default_settings.py:clear_session_defaults` | 58-61 | hook `on_logout` |
| `desk/doctype/note/note.py:_get_unseen_notes`, `get_unseen_notes` | 85-119 | hook `on_login` → Redis `unseen_notes::<user>` |
| `desk/page/setup_wizard/setup_wizard.py:complete_prefilled_setup`, `get_prefilled_setup_args` | 100-149 | hook `on_session_creation`, no-op bila setup selesai |
| `defaults.py:clear_user_default`, `clear_default` | 121-122, 196-234 | DELETE `tabDefaultValue` + cache |
| `website/utils.py:get_home_page`, `get_role_home_page`, `get_home_page_via_hooks`, `get_role_home_page_via_hooks` | 98-179 | rantai `home_page`, cache Redis `home_page` |
| `apps.py:get_apps`, `get_route`, `is_desk_apps`, `get_default_path`, `get_default_app` | 38-113 | `add_to_apps_screen` |
| `utils/user.py:UserPermissions.load_user_default_workspace`, `is_portal_user`, `get_portal_roles` | 221-240, 482-497 | workspace default dan peran portal |
| `utils/data.py:get_url_to_workspace`, `bold`, `strip_html` | 2076-2080, 2922-2924, 1838-1840 | |
| `utils/__init__.py:get_fullname` | 61-78 | first+last, atau nama user bila kosong/tidak ada |
| `twofactor.py:two_factor_is_enabled`, `should_run_2fa`, `get_cached_user_pass`, `send_token_via_email` | 45-79, 343-363 | 2FA (ditunda) |
| `cache_manager.py:user_cache_keys`, `clear_user_cache` | 59-106 | key yang dibersihkan `frappe.clear_cache(user)` saat login |
| `utils/redis_wrapper.py:make_key`, `set_value`, `hset`, `hget` | 60-90, 220-290 | `"<db_name>\|<key>"`, pickle, `ConnectionError` ditelan |
| `api/v2.py:login`, `logout` | 57-64 | v2 logout tanpa `is_whitelisted` |
| `exceptions.py` | 32-84, 224, 298 | `AuthenticationError` 401, `CSRFTokenError` 400, `InvalidAuthorizationToken(CSRFTokenError)` 400, `SecurityException` tanpa status (500) |
| `hooks.py` | 119-126, 653 | `on_session_creation`, `on_login`, `on_logout`, `add_to_apps_screen` |

Di luar `reference/`: `passlib/handlers/argon2.py:_calc_needs_update` (baris 567-581) dan
`passlib/context.py:CryptContext.needs_update` di env container oracle [O, dibaca]. `check_if_enabled` yang disebut di
tugas **tidak ada** di v16 (grep kosong); padanannya cek `enabled` di `authenticate` dan `Session.validate_user` [S].

## 2. Perilaku presisi

### 2.1 Posisi autentikasi dalam siklus request

Urutan `app.py:application` [S, dikonfirmasi O]:

1. `init_request`: site, `make_form_dict`, lalu (kecuali `OPTIONS`) `HTTPRequest`: request_ip → `CookieManager`
   → `LoginManager` (login bila path persis `/api/method/login` atau `form_dict.cmd == "login"`, selain itu resume)
   → `set_lang` → **`validate_csrf_token`** → `init_cookies`.
2. **`validate_auth()`**, untuk semua method termasuk `OPTIONS`.
3. Dispatch. 4. `sync_database` (commit/rollback, lalu `session_obj.update` after-response). 5. `process_response`.

Akibat yang terlihat:

- CSRF diperiksa terhadap sesi cookie **sebelum** header `Authorization` dibaca. Request token tanpa cookie selalu
  Guest saat CSRF (tanpa `csrf_token`) sehingga lolos. Request yang membawa cookie sesi ber-`csrf_token` **dan**
  header token tetap ditolak 400 `CSRFTokenError` bila token CSRF tidak dikirim [O, A21].
- Login (dan pembuatan sesi + commit) sudah terjadi sebelum `validate_auth`. `POST /api/method/login` dengan header
  token salah: sesi baru tetap tersimpan, body memuat `message/home_page/full_name` login **dan** field error, cookie
  sesi baru dikirim lalu dihapus [O, A20].
- `OPTIONS` dengan header `Authorization` dua bagian: 401 tanpa `Set-Cookie` (tidak ada `HTTPRequest`, tidak ada
  `login_manager`) [O, A23]. Untuk token yang benar pun hasilnya 401 [S]: `frappe.local.login_manager.user`
  melempar `AttributeError` yang ditelan, user tetap Guest.

### 2.2 Login: langkah lengkap

Melengkapi M1 §2.2. Setiap langkah bertanda `(M2)` belum nyata di Karat HEAD.

1. `run_trigger("before_login")`: tidak ada hook di frappe maupun karat_fixtures [S]. (M2: lewat manifest D-12)
2. `disable_user_pass_login` → `throw("Login with username and password is not allowed.", AuthenticationError)`:
   401 dengan `_server_messages` (bukan `message`), dan karena `login_manager` belum ada, tanpa hapus cookie [S].
   Sudah ada di Karat.
3. `get_cached_user_pass()`: hanya bila `form_dict.tmp_id` ada; membaca Redis `<tmp_id>_usr`/`_pwd`
   (`use_local_cache=False`). Tanpa 2FA kunci itu tidak pernah ada, jadi hasilnya `(None, None)` dan login memakai
   `usr`/`pwd` [S]. (M2: baca Redis Karat, nyata dan murah)
4. `authenticate()` [S, cabang O]:
   1. `usr`/`pwd` falsy → `fail("Incomplete login details", user=usr)`. `user` Activity Log = `usr` mentah, atau
      `_("Unknown User")` = `"Unknown User"` bila `usr` juga kosong [O: baris "Incomplete login details" user
      `Administrator`].
   2. `len(pwd) > 512` → `fail("Password size exceeded the maximum allowed size", user=usr)` [O: baris Activity Log].
   3. `User.find_by_credentials(usr, pwd)` (M1 §2.2). `usr.strip().lower()` dibandingkan dengan `email`;
      `"  USER_LIMITED@Example.COM "` berhasil sebagai `user_limited@example.com` [O, A6][K].
   4. `ip_tracker = get_login_attempt_tracker(request_ip)` dibuat **setelah** password diverifikasi; bila terkunci
      → `SecurityException` (2.9).
   5. Tidak ditemukan → `ip_tracker.add_failure_attempt()`, `fail("Invalid login credentials", user=<usr mentah>)`.
      Activity Log menyimpan `user` = string mentah (tanpa strip) dan `full_name` = string yang sama
      (`get_fullname` mengembalikan nama itu bila user tidak ada) [O: `tidak-ada@example.com`].
   6. `user_tracker = get_login_attempt_tracker(user.name)` (bisa melempar `SecurityException`).
   7. Password salah → tambah gagal di kedua tracker, `fail("Invalid login credentials", user=user.name)` [O].
   8. `user.name != "Administrator" and not enabled` → tambah gagal, `fail("User disabled or missing",
      user=user.name)` [S]. Urutan penting: password salah pada user nonaktif menghasilkan "Invalid login
      credentials", bukan "User disabled".
   9. Sukses → `user_tracker.add_success_attempt()` bila tidak 2FA, `ip_tracker.add_success_attempt()`;
      kedua field Redis `login_failed_count`/`login_failed_time` untuk IP dan user dihapus [O: HKEYS sebelum dan
      sesudah A6].
5. `frappe.clear_cache(user=...)`: hapus field `user` dari hash `user_cache_keys` (`bootinfo`, `user_recent`,
   `roles`, `user_doc`, `lang`, `defaults`, `user_permissions`, `home_page`, `linked_with`, `desktop_icons`,
   `portal_menu_items`, `user_perm_can_read`, `has_role:Page`, `has_role:Report`, `allowed_dashboards`,
   `desk_sidebar_items`, `contacts`), key `user:<user>:*`, defaults, notifikasi [S]. (M2: untuk key yang Karat simpan
   di Redis)
6. `should_run_2fa(user)` → 2.9. `force_user_to_reset_password()` → 2.9.
7. `form_dict.pop("pwd")`, lalu `post_login()`:
   1. `run_trigger("on_login")` (2.5). Catatan: pada titik ini `frappe.session.user` masih `"Guest"` (sesi baru belum
      dibuat; `frappe.init` mengisi `_dict(user="Guest")`), lihat jebakan 6.4.
   2. `validate_ip_address(self.user)` (2.7).
   3. `validate_hour()` (2.7).
   4. `get_user_info()`: `user_type, first_name, last_name, user_image` (cache dokumen).
   5. `make_session()` → `Session.start` (M1 §2.4: insert `tabSessions`, Redis, `update_user_metadata`, **commit**)
      → `clear_active_sessions()` (2.8) → `run_trigger("on_session_creation")` (2.5).
   6. `setup_boot_cache()`: cache Redis `information_schema:counts` dan domain [S]. Tidak terlihat dari luar.
   7. `set_user_info()` (2.6 dan M1 §2.5).
8. Akhir request: POST → commit; **GET → rollback**. Sesi sudah di-commit di langkah 7.5, tetapi Activity Log dari
   `on_session_creation` ikut di-rollback pada login lewat GET [O, A24]. Login gagal selalu menyimpan Activity Log
   karena `fail()` commit sendiri [O].

### 2.3 Hasil per jenis user

Semua status 200 kecuali disebut. Body login sukses: tiga string, urutan `message`, `home_page`, `full_name` (lalu
`redirect_to` bila ada). Cookie: M1 §2.5 (sid sliding HttpOnly; `system_user`, `full_name`, `user_id`, `user_image`,
`user_lang` dedup, tanpa `Secure` lewat http).

| Kasus | Status | Body | Cookie | Sumber |
| --- | --- | --- | --- | --- |
| Administrator | 200 | `{"message":"Logged In","home_page":"desk","full_name":"Administrator"}` | `system_user=yes`, `full_name=Administrator`, `user_id=Administrator` | M1 [O] |
| `user_limited` (JSON) | 200 | `{"message":"Logged In","home_page":"desk","full_name":"User Terbatas"}` | `full_name=User%20Terbatas`, `user_id=user_limited%40example.com`, `user_lang=en` | [O][K] A1 |
| `user_perm` (form + `cmd=login` + cookie Guest) | 200 | `{..."full_name":"User Permission"}` | sama, tanpa `user_lang` (dedup) | [O][K] A2 |
| Website User | 200 | `{"message":"No App","home_page":"<get_default_path() or "/" + get_home_page()>","full_name":...}` | `system_user=no` | [S] 2.6 |
| User `enabled=0`, password benar | 401 | `{"message":"User disabled or missing","exc_type":"AuthenticationError"}` | tanpa Set-Cookie | [S] |
| Administrator `enabled=0` | 417 | `ValidationError` `"User Administrator is disabled. Please contact your System Manager."` (`Session.validate_user`) | | [S], sudah di Karat |
| User tidak ada / password salah | 401 | `{"message":"Invalid login credentials","exc_type":"AuthenticationError"}` | tanpa Set-Cookie | [O][K] A4, A5 |
| `usr` atau `pwd` kosong | 401 | `{"message":"Incomplete login details",...}` | tanpa Set-Cookie | M1 [O] |
| `disable_user_pass_login=1` | 401 | `{"exc_type":"AuthenticationError","_server_messages":"[...Login with username and password is not allowed....]"}` | tanpa Set-Cookie | [S] |
| IP tidak diizinkan (`restrict_ip`) | 401 | `_server_messages` `"Access not allowed from this IP Address: <ip>"` | tanpa Set-Cookie | [S] 2.7 |
| Di luar jam (`login_before`/`login_after`) | 401 | `_server_messages` `"Login not allowed at this time"` | tanpa Set-Cookie | [S], sudah di Karat |
| Password kedaluwarsa (`force_user_to_reset_password`) | 200 | `{"message":"Password Reset"}`, email reset dikirim, tanpa sesi | (tanpa cookie login) | [S] 2.9 |
| 2FA aktif | 200 | `{"verification":{...},"tmp_id":"<8 hex>"}` tanpa sesi | | [S] 2.9 |
| Tracker terkunci | 500 | `SecurityException` `"Your account has been locked and will resume after 60 seconds"` | | [S] 2.9 |

Tipe: semua field body string; `full_name` bisa `""` bila first/last name kosong (cookie `full_name=` dedup terhadap
cookie request). `home_page` untuk System User tanpa slash (`"desk"`), untuk Website User berawalan `/`.

### 2.4 Activity Log (S-AUTH-01)

Ditulis dengan `frappe.get_doc({...}).insert(ignore_permissions=True, ignore_links=True)` [S], baris nyata [O]:

| Peristiwa | Pemanggil | `subject` | `operation` | `status` | `user` | `owner` | Commit |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Login sukses | hook `on_session_creation` → `feed.login_feed` (bukan Guest) | `"<full name> logged in"` | `Login` | `Success` | user | user (sesi baru) | akhir request: POST commit, GET rollback [O A24] |
| Login gagal | `LoginManager.fail` | pesan gagal apa adanya (`Invalid login credentials`, ...) | `Login` | `Failed` | user (2.2 langkah 4) | `Guest` | `fail()` commit |
| Logout | `delete_session(..., reason="User Manually Logged Out")` → `logout_feed` | `"<full name> logged out: <strong>User Manually Logged Out</strong>"` | `Logout` | `Success` | user | user | `delete_session` commit |
| Sesi kedaluwarsa | `delete_session(sid_hash, reason="Session Expired")` dari `Session.resume` | `"... logged out: <strong>Session Expired</strong>"` | `Logout` | `Success` | user dari `tabSessions` | `NULL` [S]: `Session.__init__` mengganti `frappe.local.session` dengan `{"data": {}}` tanpa `user`, dan `set_user_and_timestamp` memakai `frappe.session.user` | commit |
| Sesi lain dibersihkan | `clear_sessions` (2.8) | `"... logged out: <strong>Logged In From Another Session</strong>"` | `Logout` | `Success` | user | user sesi saat ini | per sesi |

Kolom lain [O]: `name` hash 10 karakter (`make_autoname("hash")`, `naming.py:289-290`), `communication_date` = default
`Now` (beberapa µs sebelum `creation`), `full_name` = `strip_html(get_fullname(user))`, `ip_address` =
`request_ip` (hanya untuk operation Login/Logout, `set_ip_address`), `docstatus` 0, `idx` 0, kolom referensi/timeline/
`content` NULL. Sesi tak dikenal (sid acak) tidak menulis apa pun karena lookup `user` di `tabSessions` kosong dan
`logout_feed(None, ...)` dilewati [O: tidak ada baris "Session Expired" di oracle].

### 2.5 Hook login (S-AUTH-02)

Manifest D-12 (`crates/karat-sdk/src/hooks/frappe.rs:423-440`) sama dengan `hooks.py:119-126` [S]:

| Event | Path | Efek untuk fixture | Bila kondisi tidak terpenuhi |
| --- | --- | --- | --- |
| `before_login` | (tidak ada) | | path lain → D-4 |
| `on_login` | `frappe.desk.doctype.note.note._get_unseen_notes` | query Note (`notify_on_login=1`, `expire_notification_on > now()`, user belum di `Note Seen By`) lalu `cache.set_value("unseen_notes::<frappe.session.user>", rows)` tanpa TTL | selalu nyata |
| `on_session_creation` | `frappe.core.doctype.activity_log.feed.login_feed` | Activity Log Login | |
| | `frappe.core.doctype.user.user.notify_admin_access_to_system_manager` | no-op kecuali user Administrator **dan** `conf.notify_admin_access_to_system_manager` | `frappe.sendmail` (email, M6) → D-4 |
| | `frappe.desk.page.setup_wizard.setup_wizard.complete_prefilled_setup` | `get_prefilled_setup_args()` → `None` karena setup selesai (`is_setup_complete`) atau tanpa hook `setup_wizard_auto_complete` | setup wizard (M5) → D-4 |
| `on_logout` | `frappe.core.doctype.session_default_settings.session_default_settings.clear_session_defaults` | baris `Session Default` kosong → no-op | tiap baris: `clear_user_default(scrub(ref_doctype))` = `DELETE FROM tabDefaultValue WHERE defkey=? AND parent=<frappe.session.user>` + cache defaults (nyata, murah) |
| `auth_hooks` | (tidak ada) | `validate_auth_via_hooks` no-op | path lain → D-4 |

`run_trigger` memanggil hook dengan `login_manager=self` lewat `frappe.call` (argumen yang tidak dikenal fungsi
dibuang) [S]. Hook dijalankan berurutan sesuai manifest; exception dari hook menggagalkan login.

Key Redis `unseen_notes::Guest`, `::Administrator`, `::user_limited@example.com`, `::user_perm@example.com` ada di
oracle [O]: yang bernama user berasal dari logout (`login_as_guest` → `post_login` saat `frappe.session.user` masih
user lama), yang `::Guest` dari login (jebakan 6.4). Boot (`sessions.py:get`) membaca `unseen_notes::<user>` atau
`[]` (S-BOOT-23).

### 2.6 `home_page` (S-AUTH-05)

`set_user_info(resume=False)` [S, cabang fixture O]:

- **Website User**: `message = "No App"`, `home_page = get_default_path() or "/" + get_home_page()`.
- **System User**: `message = "Logged In"`;
  `home_page = None`; bila `get_default_app()` truthy **dan** bukan (`get_role_home_page()` atau
  `get_role_home_page_via_hooks()` atau `load_user_default_workspace()`), maka `home_page = get_default_path()`;
  akhirnya `home_page or get_home_page() or "/desk"`.

Fungsi pendukung:

- `get_default_app()`: `User.default_app` (cache) atau System Settings `default_app` [S]. Di oracle keduanya NULL [O].
- `get_default_path()`: `get_apps()` = untuk tiap app terpasang (urutan `installed_apps`), lewati app yang setup
  wizard-nya belum selesai/tidak dibutuhkan bila user bukan System Manager, lewati `frappe`, ambil hook
  `add_to_apps_screen` app itu (panggil `has_permission` hook bila ada). Hasil kosong → `None`. Dengan frappe +
  karat_fixtures hasilnya selalu `[]` (karat_fixtures tidak punya `add_to_apps_screen`) [S, manifest D-12], jadi
  `default_app` terisi **tidak** mengubah `home_page` untuk fixture ini. Bila ada app: `default_app` → `get_route`;
  satu app → route-nya atau `/desk`; semua route `/desk(/.*)?` → `/desk`; selain itu `/apps`.
- `get_home_page()` (di-cache Redis hash `home_page` per `frappe.session.user`, dibersihkan `clear_cache(user)` saat
  login sehingga nilai login selalu segar) [O: hash `home_page` berisi `Administrator → "desk"`,
  `Guest → "login"`]:
  1. Bukan Guest: `get_role_home_page()` = `SELECT home_page FROM tabRole WHERE name IN (<get_roles()>) ORDER BY
     creation DESC`, ambil nilai **bukan None** pertama (string kosong `""` dihitung, lalu dianggap falsy) [O SQL].
  2. Bukan Guest dan masih kosong: Portal Settings `default_portal_home`.
  3. `get_home_page_via_hooks()`: hook `get_website_user_home_page` (callable) atau `website_user_home_page`, lalu
     `role_home_page` per peran, lalu hook `home_page`. frappe/karat_fixtures tidak punya satu pun [S].
  4. Website Settings `home_page`.
  5. Default `"login"` (Guest) / `"me"`.
  6. `strip("/")`; `"me"` + `session.data.user_type == "System User"` → `"desk"`; `"me"` + `is_portal_user()`
     (Website User dengan peran yang muncul di `Portal Settings.menu`; `tabPortal Menu Item` kosong di oracle [O])
     → `"portal"`.
  7. `default_workspace` user (`load_user().default_workspace`, Workspace ada) → `get_url_to_workspace(name,
     public)` = `"/desk/"` atau `"/desk/private/"` + `name.lower().replace(" ", "-")`. Workspace tidak ada →
     diabaikan.
- Untuk `user_limited`/`user_perm`: peran `KT User, All, Guest, Desk User`, tanpa `home_page` → `"desk"` [O].

### 2.7 `validate_ip_address` dan `validate_hour`

`validate_ip_address(user)` [S]:

1. Path request diawali `/api/method/frappe.realtime.` → lewati.
2. `get_cached_doc("User", user)`; tidak ada → lewati.
3. `restrict_ip` kosong → lewati. List = `restrict_ip.strip().split(",")` lalu strip per entri.
4. `request_ip or "127.0.0.1"`; lolos bila `request_ip.startswith(ip)` untuk salah satu entri (prefiks teks, bukan
   CIDR: `10.0.2.1` juga meloloskan `10.0.2.15`).
5. Bypass: System Settings `bypass_restrict_ip_check_if_2fa_enabled` truthy → lolos **walau 2FA mati**; bila 2FA
   aktif dan setelan sistem mati, pakai `User.bypass_restrict_ip_check_if_2fa_enabled`.
6. Selain itu `throw(_("Access not allowed from this IP Address") + f": {request_ip}", AuthenticationError)` → 401,
   `_server_messages` satu pesan (title `Message`, indicator `red`).

Dipanggil di tiga tempat dengan efek berbeda:

| Tempat | `login_manager` sudah ada? | Cookie | Traceback di body |
| --- | --- | --- | --- |
| `post_login` (login) | belum | tidak ada Set-Cookie | tidak (sesi masih default Guest) |
| `Session.resume` (cookie) | belum (di dalam konstruktor) | tidak ada Set-Cookie (`init_cookies` belum jalan) | **ya** untuk System User: `frappe.session.user` sudah diisi sebelum `validate_ip_address` |
| `validate_auth` (token) | ada | hapus enam cookie (kelas persis `AuthenticationError`) | ya untuk System User |

`validate_hour` sudah nyata di Karat (M1). `login_before`/`login_after` dibaca dengan `db.get_value(ignore=True)` lalu
`cint`; jam = `now_datetime()` zona sistem; `before` dan jam >= before → tolak; `after` dan jam < after → tolak [S].

### 2.8 `deny_multiple_sessions` dan `clear_sessions`

`LoginManager.clear_active_sessions` dipanggil di `make_session` untuk login **dan** setiap resume [S]: kembali bila
`frappe.session.user == "Guest"` atau `cint(conf.deny_multiple_sessions) or cint(System Settings)` falsy (oracle 0
[O]). Selain itu `clear_sessions(user, keep_current=True)`:

1. `offset = User.simultaneous_sessions or 1` (default DocType 2, semua user oracle 2 [O]) bila `user ==
   frappe.session.user` dan bukan `force`.
2. `keep_current` dan bukan `force` → `offset = max(0, offset - 1)`; tambah `sid != sha256(frappe.session.sid)`.
3. `SELECT sid FROM tabSessions WHERE user=? AND sid<>? ORDER BY lastupdate DESC LIMIT 100 OFFSET <offset>` [O SQL].
4. Tiap hasil: `delete_session(sid_hash=..., reason="Logged In From Another Session")` (Activity Log, DELETE, commit,
   `hdel`).

Jadi dengan `simultaneous_sessions = 2`, user menyimpan sesi saat ini + satu sesi lain terbaru. Karena juga jalan saat
resume, sesi lama dibersihkan pada request berikutnya dari sesi mana pun, termasuk GET (commit di `delete_session`).

### 2.9 Ditunda tetapi perilakunya dicatat: 2FA, reset paksa, tracker

- **2FA** [S]: `two_factor_is_enabled(user)` = System Settings `enable_two_factor_auth` (oracle 0 [O]), dikecualikan
  bila `bypass_2fa_for_retricted_ip_users` dan IP cocok `restrict_ip`, lalu per user/peran
  (`two_factor_is_enabled_for_`). Bila aktif: `authenticate_for_2factor` (OTP via email `delayed=False`, SMS, atau OTP
  App + email QR), body `verification`/`tmp_id`, Redis `<tmp_id>_token/_otp_secret/_usr/_pwd` ber-TTL, tanpa sesi.
  Butuh email/SMS → M6 (FR-JOB-4).
- **`force_user_to_reset_password`** [S]: bukan user standar dan System Settings (Int, oracle 0 [O]) > 0 dan
  `date_diff(today(), last_password_reset_date or today()) > hari` → `_reset_password(send_email=True,
  password_expired=True)` (tulis `reset_password_key`, kirim email), `response.message = "Password Reset"`, login
  berhenti tanpa sesi. Kondisinya murah dihitung; aksinya butuh email.
- **LoginAttemptTracker** (FR-AUTH-7, M5) [S, key O]: hash Redis `<db>|login_failed_count` dan `<db>|login_failed_time`,
  field = IP (`10.0.2.1` untuk semua klien oracle lewat nginx) dan nama user [O: HKEYS setelah A4]. Gagal pertama
  menyimpan waktu dan count 1; gagal dalam `allow_login_after_fail` (60 s) menambah count; terkunci bila `count >
  allow_consecutive_login_attempts` (10) dalam 60 s sejak gagal pertama. Cek kunci terjadi **setelah** verifikasi
  password, dan menghasilkan `SecurityException` yang tidak punya `http_status_code`, jadi **500** [S]. Sukses
  menghapus field IP dan user [O]. Peringatan: semua agen dan harness berbagi IP `10.0.2.1` di oracle; 11 kegagalan
  dalam 60 detik dari siapa pun mengunci semua login oracle selama 60 detik. Jangan pernah memicunya.

### 2.10 Header `Authorization` (`validate_auth`, S-AUTH-07)

Langkah [S, setiap cabang O kecuali jalur sukses]:

1. `header = get_request_header("Authorization", "").split(" ")` (split per spasi tunggal: `"token  a:b"` = 3
   bagian). `user_before = frappe.session.user`.
2. Bila tepat 2 bagian:
   1. **`validate_oauth`**: bagian 1 `.lower() != "bearer"` → kembali. Selain itu `frappe.db.get_value("OAuth Bearer
      Token", token, "scopes")` [O SQL]; `None` (token tidak ada, termasuk token `""`) → `.split` `AttributeError`
      ditelan → tidak ada efek. Token ada dengan `scopes` → `oauthlib` `verify_request` → `set_user(token.user)`
      (M7).
   2. **`validate_auth_via_api_keys`**: `auth_type.lower()`:
      - `basic`: `base64.b64decode(token)` → `binascii.Error` → `throw("Failed to decode token, please provide a
        valid base64-encoded token.", InvalidAuthorizationToken)` → **400** dengan `_server_messages`
        [O A5, A16]. Hasil decode → `safe_decode` (UTF-8; gagal = `UnicodeDecodeError` ⊂ `ValueError`, ditelan) →
        `.split(":")` harus tepat 2 bagian (selain itu `ValueError` ditelan) → `validate_api_key_secret`.
      - `token`: `token.split(":")` tepat 2 bagian → `validate_api_key_secret`.
      - lain (`Foo bar`, `Bearer x`): tidak ada efek.
      - `AttributeError`, `TypeError`, `ValueError` dari mana pun di blok ini (termasuk dari
        `validate_api_key_secret`) ditelan; `AuthenticationError` dan `InvalidAuthorizationToken` tidak.
3. `validate_auth_via_hooks()`: hook `auth_hooks` (kosong).
4. Bila 2 bagian dan `frappe.session.user in ("", "Guest")` → `raise AuthenticationError` (tanpa pesan) → 401
   `{"exc_type":"AuthenticationError"}`, `WWW-Authenticate` (OAuth metadata aktif), dan karena `login_manager` ada,
   `sid=Guest` + cookie Guest lalu hapus enam cookie [O A7].
5. Bila user berubah dan bukan Guest → `validate_ip_address(user)` (2.7).

**Aturan base64 Python** (`base64.b64decode(s)`, `validate=False`, CPython 3.14 `binascii.a2b_base64` non-strict)
[P, 33 masukan diuji]:

- `s` str harus ASCII; karakter non-ASCII → `ValueError` (bukan `binascii.Error`) → ditelan → **401**, bukan 400
  [O: `Basic YTp\xe9`, `Basic abc\xe9`, `token a\xe9:b` semuanya 401].
- Karakter di luar `A-Za-z0-9+/=` dibuang (spasi, `\n`, `-`, `_`, `!`, NUL).
- `=` hanya dihitung sebagai padding bila posisi dalam kuartet >= 2; karakter data berikutnya me-reset hitungan
  padding dan decode **berlanjut** (`"YQ==YQ=="` → `b"a\x06\x10"`, `"Y=Tpi"` → `b"a:b"`).
- Di akhir: sisa 1 karakter data → error; sisa 2 atau 3 → error bila `posisi + padding < 4`; sisa 0 → sukses
  (padding berlebih diabaikan: `"YTpi===="` → `b"a:b"`).

| Masukan | Hasil | Masukan | Hasil |
| --- | --- | --- | --- |
| `!!!`, `""` | `b""` → split `[""]` → 401 | `abc`, `YQ`, `YQ=`, `YTp`, `=YTp`, `YT=p` | error → 400 |
| `YQ==` | `b"a"` → 401 | `=YQ=`, `==YQ`, `Y=Q=`, `YQ==Y` | error → 400 |
| `YTpi`, `YTpi=`, `YT pi`, `YT-pi`, `YT_pi`, `=YTpi`, `YTpi\n` | `b"a:b"` | `YQ=!=`, `YQ=\n=`, `Y Q = =` | `b"a"` |
| `YTp=` | `b"a:"` → key `a`, secret `""` → 401 | `a`, `YQ==YTp=` | error (1 karakter sisa) → 400 |

**`validate_api_key_secret(api_key, api_secret, source)`** [S, SQL O]:

1. `api_key` atau `api_secret` kosong → `AuthenticationError`.
2. `doctype = source or "User"` (header `Frappe-Authorization-Source`). `docname = get_value(doctype, {"api_key":
   api_key, "enabled": True}, ["name"])` → `SELECT name FROM tab<doctype> WHERE api_key=? AND enabled=1 ORDER BY
   creation DESC LIMIT 1` [O SQL]. Exception apa pun (DocType tidak ada, kolom tidak ada) → `AuthenticationError`
   [O: `Nonexistent DocType`]. Nama yang gagal `TABLE_NAME_PATTERN` (`query_builder/builder.py:validate_doctype`,
   `^[\w -]*$` ASCII; header didekode latin-1) memberi satu pesan `Invalid DocType: X` sebelum meta dibaca; nama yang
   lolos pola tetapi tidak ada memberi dua pesan `DocType X not found` (`get_meta` per field filter) [O, temuan review
   RULE2-5]. Tidak ada baris → `AuthenticationError`. Perbandingan `api_key` mengikuti collation
   kolom (`utf8mb4_unicode_ci`, **tidak peka huruf besar-kecil**) [O: SHOW CREATE/INDEX].
3. `get_decrypted_password(doctype, docname, "api_secret", raise_exception=False)` (2.11).
4. `doc_secret` truthy dan `api_secret == doc_secret` (Python, peka huruf):
   - `User`: `user = get_value("User", {"api_key": api_key}, ["name"])` (tanpa filter `enabled`).
   - lain: `user = get_value(doctype, docname, "user")`.
   - `frappe.local.login_manager.user in ("", "Guest")` → `frappe.set_user(user)`. Bila request sudah punya sesi
     cookie login, user **tetap** user cookie (kunci tetap diverifikasi). Tanpa `login_manager` (OPTIONS) →
     `AttributeError` ditelan → 401 di langkah 4.
   - `form_dict` dipulihkan (`set_user` mengosongkannya).
5. Selain itu `AuthenticationError`.

**Efek `frappe.set_user(user)`** [S]: `session.user = user`, `session.sid = user` (nama user, bukan sid),
`session.data = {}` (hilang `user_type`, `csrf_token`), cache per request dibuang. Cookie **tidak** berubah: respons
token membawa cookie Guest (`sid=Guest`, `system_user=no`, `full_name=Guest`, `user_id=Guest`, `user_lang`) yang
sudah di-set `HTTPRequest` [S, konsisten dengan A7]. Setelah respons, `Session.update()` melihat
`frappe.session.user != "Guest"` dan `last_updated` kosong, jadi **setiap** request token menulis: `UPDATE tabSessions
... WHERE sid='Guest'` (0 baris), `update_user_metadata(user, last_active=now, last_ip=request_ip)`, commit, dan
`hset("session", "Guest", {...})` [S]. `tabUser.last_active`/`last_ip` user token berubah tiap request.

Kombinasi dengan sesi cookie [O]:

| Sesi cookie | Header | Hasil |
| --- | --- | --- |
| tidak ada | `token a:b`, `Basic YTpi`, `Bearer xyz`, `Foo bar`, `TOKEN a:b`, `token :b`, `token abc`, `token a:b:c`, Basic non-UTF-8 | 401 `{"exc_type":"AuthenticationError"}` + cookie Guest + hapus enam |
| tidak ada | `Basic abc`, `Basic YQ` | 400 `InvalidAuthorizationToken` + `_server_messages`; cookie Guest **tanpa** hapus (bukan kelas persis) |
| tidak ada | `token` (1 bagian), `token a:b c` (3 bagian) | diabaikan; method non-guest → 403 `PermissionError` seperti Guest |
| user_limited | `Bearer xyz` | 200, tetap `user_limited` |
| user_limited | `token a:b` | 401 dengan `exception`/`exc` (System User), `Set-Cookie: sid=<SID56>` lalu hapus enam; baris sesi **tetap hidup** |
| Administrator ber-CSRF | POST `token a:b` tanpa CSRF | 400 `CSRFTokenError` (CSRF lebih dulu) |
| Administrator ber-CSRF | POST `token a:b` + CSRF benar | 401 + traceback + hapus cookie |
| (login di request yang sama) | `token a:b` | 401, body `message/home_page/full_name` + error, sesi baru tersimpan |

Halaman web (`Accept: text/html`, mis. `GET /login`) dengan token salah: 401 HTML `ErrorPage` "Session Expired"
(`X-Page-Name: error`) [O].

### 2.11 Penyimpanan `api_key`/`api_secret` dan dekripsi

- `tabUser.api_key`: Data, `unique` (indeks unik `api_key`), permlevel 1, read only. `api_secret`: Password
  (nilai asli di `__Auth`, `fieldname='api_secret'`, `encrypted=1`) [O: JSON DocType dan indeks]. `generate_keys`
  membuat keduanya dengan `generate_hash(length=15)` (15 hex) [S]. Oracle: tidak ada user ber-`api_key`, tidak ada
  baris `__Auth` terenkripsi [O].
- `get_decrypted_password`: `SELECT password FROM __Auth WHERE doctype=? AND name=? AND fieldname=? AND encrypted=1
  LIMIT 1` [O SQL]; tidak ada/kosong → `None` (atau `throw("Password not found for {doctype} {name} {fieldname}")`
  bila `raise_exception`) [O].
- `decrypt(txt, key="User.<name>.api_secret")`: `Fernet(encryption_key).decrypt(txt)` tanpa TTL. `InvalidToken` →
  `frappe.throw(...)` (`ValidationError`) yang **ditambahkan ke `message_log` sebelum ditangkap**, jadi 401 berikutnya
  ikut membawa `_server_messages` `"Failed to decrypt key User.<name>.api_secret<br><br>Encryption key is invalid!
  Please check site_config.json<br><br>If you have recently restored ...<br><br>Please visit
  https://frappecloud.com/docs/sites/migrate-an-existing-site#encryption-key for more information."` [S]. Key yang
  bukan base64 32 byte → `ValueError` dari konstruktor `Fernet` → ditelan → 401 polos [S].
- `get_encryption_key()`: bila `encryption_key` tidak ada di `frappe.local.conf`, baca ulang site config; masih kosong
  → `Fernet.generate_key()` **ditulis ke `site_config.json`** (`update_site_config`) [S]. Oracle tidak punya key [O],
  jadi baris terenkripsi pertama yang dibaca/ditulis akan mengubah konfigurasi oracle.
- Format Fernet [P]: key = urlsafe base64 32 byte (16 signing + 16 enkripsi); token = urlsafe base64 dengan padding
  dari `0x80 || ts(8 BE) || iv(16) || AES-128-CBC(PKCS7) || HMAC-SHA256(32)`. Vektor uji (key sintetis):

  ```text
  key    AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=            (bytes 0..31)
  token  gAAAAABlU_EAAAAAAAAAAAAAAAAAAAAAAE-VLv1LmmtoHIRfNyl-r0pd4BTUDge3N2cswX8ewqgIY9b0Ah0KnXkZwNY3R7WskQ==
         -> "research-secret"   (ts 1700000000, iv nol)
  token  gAAAAABlU_EBAAECAwQFBgcICQoLDA0OD86WrWy1lXk7JpXMgwDHJs749b0vu3iNv6zYV-jZttrsGEIU48EjtWdkGkjTSeXlWA==
         -> "rahasia-ü"         (ts 1700000001, iv 0..15)
  ```

- Relasi dengan FR-AUTH-6 (M5): M2 hanya butuh **dekripsi** untuk `api_secret`; enkripsi dan fieldtype Password umum
  tetap M5.

### 2.12 CSRF: perubahan di M2

Aturan M1 §2.7 tidak berubah dan sudah nyata. Tambahan M2:

- Token auth tidak punya pengecualian CSRF eksplisit; ia lolos karena sesinya Guest (tanpa `csrf_token`) saat CSRF
  diperiksa (2.1). Klien yang mengirim cookie sesi Desk **dan** token tetap butuh `X-Frappe-CSRF-Token` [O A21].
- `allowed_referrers` dibaca lewat `frappe.cache.get_value("allowed_referrers", generator=...)`: di-cache Redis
  tanpa TTL (key string `<db>|allowed_referrers` = pickle `[]` di oracle [O]); perubahan config tidak terlihat sampai
  cache dibersihkan. Karat membaca config (S-HTTP-14); sama selama config tidak berubah saat berjalan.
- User selain Administrator baru mendapat `csrf_token` saat membuka `/desk`, yang untuk non-Administrator masih D-4
  sampai M4 (guard boot S-BOOT-01). Skenario CSRF untuk `user_limited` belum bisa lulus di Karat sebelum M4.

### 2.13 Sesi dan Redis

**Redis oracle** [O, `redis-cli` baca-saja + bench console]:

| Hal | Nilai |
| --- | --- |
| Key | `_3e181f3821d6dfc2\|session` (`make_key`: `f"{db_name}\|{key}"`), tipe hash |
| TTL | `-1` (tidak ada); field tidak pernah kedaluwarsa sendiri |
| Field | `sha256_hex(sid)`, 64 hex (`hash_sid`) |
| Nilai | pickle protokol 5 dari `frappe._dict` = `session.data.data` (kunci `user, session_ip, user_agent, last_updated, creation, session_expiry, full_name, user_type`, + `csrf_token`, `lang` setelah `update`) |
| Contoh isi (user_limited, segera setelah login) | `{"user":"user_limited@example.com","session_ip":"10.0.2.1","user_agent":"curl/7.81.0","last_updated":"2026-12-07 19:12:06.465040","creation":"2026-12-07 19:12:06.465060","session_expiry":"170:00:00","full_name":null,"user_type":"System User"}` |
| Jumlah | 27 field vs 22 baris `tabSessions` saat itu. Dugaan (belum ditelusuri): baris yang hilang tanpa `hdel` (mis. DB dipulihkan setelah flush terakhir). Field yatim seperti ini tetap bisa di-resume sampai kedaluwarsa menurut `last_updated`/`session_expiry` miliknya sendiri, karena hit cache tidak memeriksa DB |
| Key lain milik alur auth | `login_failed_count`, `login_failed_time` (hash, ada hanya setelah gagal), `home_page` (hash per user), `redirect_after_login` (hash, tidak ada), `unseen_notes::<user>` (string), `allowed_referrers` (string), `user_doc`, `defaults::<user>`, `user_permissions` |

**Semantik yang harus dipertahankan Karat** (M1 §2.4, sudah di `crates/karat-auth/src/session.rs`): hit cache memakai
`session_expiry` milik sesi dan `session_end`; miss → DB dengan ambang System Settings saat ini, `_update_in_cache`;
tidak ditemukan → `delete_session` (lookup user + `logout_feed` bila baris masih ada) + `session_expired: 1` + hapus
cookie; `update()` dengan ambang `min(expiry/2, 600) or 600`; CSRF baru dan logout sinkron.

**Kegagalan Redis** [S]: `RedisWrapper.hget`/`hset`/`set_value`/`exists` menelan `redis.exceptions.ConnectionError`
(miss/no-op); `hgetall` tidak. Jadi Redis mati → sesi tetap dilayani dari `tabSessions` (setiap request menjadi cache
miss dan `_update_in_cache`, sehingga setiap request menulis DB).

**`frappe.local.cache`**: memo per request di atas Redis (`hget` kedua dalam request yang sama tidak ke Redis) [S].
Tidak terlihat dari luar.

**Kompatibilitas**: nilai Redis Karat tidak perlu dan tidak boleh kompatibel dengan pickle Frappe (SPEC "Larangan
berbagi state"). Kompatibilitas yang dijaga adalah `tabSessions` (format kolom dan `sessiondata` identik, M1 §5.3),
sehingga sesi tetap bisa di-resume lintas implementasi lewat jalur cache-miss.

### 2.14 Password

- `passlibctx.verify` di oracle: `pbkdf2_sha256` saja; hash `argon2` → `MissingBackendError` (500), juga untuk
  `needs_update` dan `identify` tetap mengenalinya (`"argon2"`) [P]. String bukan hash → `UnknownHashError` [P].
- `needs_update(hash)` [P + passlib source]:
  - `pbkdf2_sha256`: selalu `False` (tanpa kebijakan `min_rounds`; 1000 rounds pun `False`) [P].
  - `argon2` (bila backend ada): `True` bila `type != id`, `version < 19`, `memory_cost != 512`, atau
    `checksum_size != 16`; `time_cost` dan `parallelism` tidak dicek. Hash bawaan crate `argon2` Rust
    (`m=19456,t=2,p=1`) → `True` [S, `passlib/handlers/argon2.py:567-581`].
- Hash baru (`passlibctx.hash`) = skema default `pbkdf2_sha256`, 29000 rounds, salt 16 byte, checksum 32 byte, format
  `$pbkdf2-sha256$29000$<salt ab64 22>$<checksum ab64 43>` [P, M1 §2.3 vektor].
- `update_password` SQL [O, dirender tanpa eksekusi]:
  `INSERT INTO __Auth (doctype,name,fieldname,password,encrypted) VALUES (?,?,?,?,0) ON DUPLICATE KEY UPDATE
  password=?, encrypted=0`. PK `__Auth` = `(doctype, name, fieldname)`, collation `utf8mb4_unicode_ci` [O].
- `check_password(..., delete_tracker_cache=False)` di jalur login; versi default menghapus
  `login_failed_count[user]` [S].

### 2.15 Logout

- v1 `POST /api/method/logout` untuk `user_limited`: sama dengan Administrator (M1 T23) [O][K]; Activity Log
  `"User Terbatas logged out: <strong>User Manually Logged Out</strong>"` [O].
- v2 `POST /api/v2/method/logout` (`api/v2.py:logout`, tanpa `is_whitelisted`): body **tidak** dibungkus `data`,
  sama dengan v1 `{"message":"No App","home_page":"/login","full_name":"Guest"}`; juga 200 untuk Guest tanpa cookie
  (plus `user_lang=en`) [O A25, A26]. Saat ini D-4 di Karat (S-HTTP-09, FR-API-2).
- Logout dengan token auth [S]: `user = frappe.session.user` (user token), `delete_session(frappe.session.sid =
  <nama user>)` → hash nama user, 0 baris dihapus, tetapi `logout_feed` tetap menulis Activity Log Logout untuk user
  token.

### 2.16 Tipe JSON tambahan

| Field | Tipe | Catatan |
| --- | --- | --- |
| `exc_type` untuk header salah | string `"AuthenticationError"` / `"InvalidAuthorizationToken"` | 401 tanpa `_server_messages`; 400 dengan |
| `exception` (System User) | string `"frappe.exceptions.AuthenticationError"` | hanya bila sesi System User dan `allow_error_traceback` (oracle 1) |
| `verification`, `tmp_id` (2FA) | objek, string 8 hex | ditunda |
| `redirect_to` | string | hanya bila hash `redirect_after_login` berisi user |
| Activity Log `user` | string mentah dari klien untuk login gagal user tak dikenal | `ignore_links` |
| `sessiondata` sesi token | tidak ada baris | token tidak membuat sesi |

## 3. Contoh request/response nyata (oracle)

Header nginx (`Server`, `Date`, `Connection`, `Strict-Transport-Security`, `X-Frame-Options`,
`X-Content-Type-Options`, `X-XSS-Protection`, `Referrer-Policy`) dihilangkan.

**A1. Login `user_limited`, JSON, tanpa cookie** [O; Karat HEAD identik di status, body, nama/atribut cookie [K]]

```http
POST /api/method/login
Content-Type: application/json

{"usr":"user_limited@example.com","pwd":"Karat#Test1"}
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 70
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID56>; Expires=Mon, 14 Dec 2026 14:12:06 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=yes; Path=/; SameSite=Lax
Set-Cookie: full_name=User%20Terbatas; Path=/; SameSite=Lax
Set-Cookie: user_id=user_limited%40example.com; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax

{"message":"Logged In","home_page":"desk","full_name":"User Terbatas"}
```

**A2. Login `user_perm` seperti browser** (form, `cmd=login`, `X-Frappe-CSRF-Token: None`, cookie Guest lengkap)
[O][K]

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 72
Set-Cookie: sid=<SID56>; Expires=...; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=yes; Path=/; SameSite=Lax
Set-Cookie: full_name=User%20Permission; Path=/; SameSite=Lax
Set-Cookie: user_id=user_perm%40example.com; Path=/; SameSite=Lax

{"message":"Logged In","home_page":"desk","full_name":"User Permission"}
```

**A4/A5. Password salah / user tidak ada** [O][K]: 401, `WWW-Authenticate: Bearer
resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"`, tanpa Set-Cookie,
`{"message":"Invalid login credentials","exc_type":"AuthenticationError"}`. Redis setelah A4: `login_failed_count`
dan `login_failed_time` berisi field `user_limited@example.com` dan `10.0.2.1`; setelah login sukses A6 keduanya
kosong.

**A6. `usr` huruf besar + spasi** `{"usr":"  USER_LIMITED@Example.COM ","pwd":"Karat#Test1"}` → 200, cookie
`user_id=user_limited%40example.com` [O][K].

**A7. `Authorization: token abc:def`, tanpa cookie** [O]

```http
HTTP/1.1 401 UNAUTHORIZED
Content-Type: application/json
Content-Length: 34
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"
Set-Cookie: sid=Guest; Expires=Mon, 14 Dec 2026 14:12:17 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=no; Path=/; SameSite=Lax
Set-Cookie: full_name=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=Guest; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax
Set-Cookie: user_image=; Expires=Sun, 06 Dec 2026 12:12:17 GMT; Path=/
Set-Cookie: user_lang=; Expires=Sun, 06 Dec 2026 12:12:17 GMT; Path=/
Set-Cookie: system_user=; Expires=Sun, 06 Dec 2026 12:12:17 GMT; Path=/
Set-Cookie: full_name=; Expires=Sun, 06 Dec 2026 12:12:17 GMT; Path=/
Set-Cookie: sid=; Expires=Sun, 06 Dec 2026 12:12:17 GMT; Path=/
Set-Cookie: user_id=; Expires=Sun, 06 Dec 2026 12:12:17 GMT; Path=/

{"exc_type":"AuthenticationError"}
```

Respons identik (status, body 34 byte, pola cookie) untuk `token abcdef`, `token a:b:c`, `Basic !!!`, `Basic
<b64("a:b")>`, `Basic <b64("ab")>`, `Bearer xyz`, `Foo bar`, `TOKEN a:b`, `token :b`, Basic non-UTF-8, juga ke
`/api/method/ping` (allow_guest) [O]. Karat HEAD: 501 `NotImplementedError` "Karat M1: header Authorization" [K].

**A5'. `Authorization: Basic abc`** (juga `Basic YQ`) [O]

```http
HTTP/1.1 400 BAD REQUEST
Content-Type: application/json
Content-Length: 360
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=Guest; Expires=...; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=no; Path=/; SameSite=Lax
Set-Cookie: full_name=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=Guest; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax

{"exc_type":"InvalidAuthorizationToken","_server_messages":"[\"{\\\"message\\\":\\\"Failed to decode token, please provide a valid base64-encoded token.\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<HEX>\\\"}\"]"}
```

**A10/A11. Satu atau tiga bagian** (`token`, `token a:b c`) ke method non-guest: 403 `PermissionError` "Function
<strong>frappe.auth.get_logged_user</strong> is not whitelisted." seperti Guest biasa [O].

**A17. Sesi cookie `user_limited` + `Bearer xyz`** → 200 `{"message":"user_limited@example.com"}`, hanya
`Set-Cookie: sid=<SID56>` [O].

**A18. Sesi cookie `user_limited` + `token a:b`** [O]

```http
HTTP/1.1 401 UNAUTHORIZED
Content-Length: 825
WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"
Set-Cookie: sid=<SID56>; Expires=...; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: user_image=; Expires=Sun, 06 Dec 2026 12:12:47 GMT; Path=/
Set-Cookie: user_lang=; Expires=...; Path=/
Set-Cookie: system_user=; Expires=...; Path=/
Set-Cookie: full_name=; Expires=...; Path=/
Set-Cookie: sid=; Expires=...; Path=/
Set-Cookie: user_id=; Expires=...; Path=/

{"exception":"frappe.exceptions.AuthenticationError","exc_type":"AuthenticationError","exc":"[\"Traceback (most recent call last):\\n  File \\\"apps/frappe/frappe/app.py\\\", line 117, in application\\n    validate_auth()\\n ..."}
```

Request berikutnya dengan cookie lama yang sama tetap `user_limited` (A19) [O].

**A20. `POST /api/method/login` (user_limited) + `token a:b`** [O]: 401, cookie sesi baru + cookie user lalu hapus
enam, body diawali `{"message":"Logged In","home_page":"desk","full_name":"User Terbatas","exception":...,
"exc_type":"AuthenticationError","exc":...}`. Baris `tabSessions` baru dan `tabUser.last_login` tersimpan; Activity
Log "logged in" **tidak** (rollback) [O DB].

**A21. Administrator setelah `/desk` (sesi ber-CSRF), POST `token a:b` tanpa CSRF** → 400 `CSRFTokenError`
(`"Invalid Request"`), hanya `Set-Cookie: sid` [O]. A22: dengan CSRF benar → 401 + traceback + hapus cookie [O].

**A23. `OPTIONS /api/method/ping` + `Authorization: token a:b` atau `Bearer x`** → 401
`{"exc_type":"AuthenticationError"}`, tanpa Set-Cookie [O]. Karat HEAD: 501 [K].

**A24. `GET /api/method/login?usr=user_perm%40example.com&pwd=...`** → 200 login; jumlah Activity Log `user_perm`
sebelum 11, sesudah 11; baris `tabSessions` baru ada [O].

**A25/A26. `POST /api/v2/method/logout`** sebagai `user_perm` dan sebagai Guest tanpa cookie → 200
`{"message":"No App","home_page":"/login","full_name":"Guest"}` + cookie Guest + hapus enam [O].

**Halaman web**: `GET /login` + `Accept: text/html` + `token a:b` → 401 HTML `<title>Error</title>` "Your session has
expired, please login again to continue.", `X-Page-Name: error` [O].

**Activity Log nyata** [O]:

```text
m4rjgh529m | User Terbatas logged in | Login | Success | user_limited@example.com | full_name User Terbatas | owner user_limited@example.com | ip 10.0.2.1
is5m83laq0 | User Terbatas logged out: <strong>User Manually Logged Out</strong> | Logout | Success | user_limited@example.com | owner user_limited@example.com
ok63bjm4n5 | Invalid login credentials | Login | Failed | tidak-ada@example.com | full_name tidak-ada@example.com | owner Guest
ok6gsm60qc | Incomplete login details | Login | Failed | Administrator | owner Guest
oiufbpoth5 | Password size exceeded the maximum allowed size | Login | Failed | user_limited@example.com | owner Guest
```

`communication_date` selalu 20-60 µs sebelum `creation`. Karat HEAD: 0 baris Activity Log setelah login, gagal, dan
logout [K].

**IP**: oracle mencatat `10.0.2.1` (gateway Docker; nginx `proxy_set_header X-Forwarded-For $remote_addr`
menimpa header klien, jadi `X-Forwarded-For: 203.0.113.7` dari klien tidak berpengaruh) [O]. Karat tanpa proxy
mencatat `127.0.0.1` [K].

## 4. Query SQL upstream

Ditangkap dengan spy `frappe.db.sql` di bench console (baca-saja) kecuali bertanda [S].

```sql
-- validate_api_key_secret: lookup key (juga dengan Frappe-Authorization-Source=<DocType>)
SELECT `name` FROM `tabUser` WHERE `api_key`=%(param1)s AND `enabled`=1 ORDER BY `creation` DESC LIMIT 1
-- sumber DocType tak dikenal: dua kali baca tabDocType (meta) lalu query yang gagal -> AuthenticationError
SELECT * FROM `tabDocType` WHERE `name`=%(param1)s ORDER BY `creation` DESC LIMIT 1
SELECT `name` FROM `tabNonexistent DocType` WHERE `api_key`=%(param1)s AND `enabled`=1 ORDER BY `creation` DESC LIMIT 1
-- get_decrypted_password
SELECT `password` FROM `__Auth` WHERE `doctype`=%(param1)s AND `name`=%(param2)s AND `fieldname`=%(param3)s AND `encrypted`=1 LIMIT 1
-- sukses (User) [S, pola get_value]
SELECT `name` FROM `tabUser` WHERE `api_key`=%(param1)s ORDER BY `creation` DESC LIMIT 1
-- validate_oauth
SELECT `scopes` FROM `tabOAuth Bearer Token` WHERE `name`=%(param1)s ORDER BY `creation` DESC LIMIT 1
-- get_role_home_page (roles dari get_roles, mis. user_limited: KT User, All, Guest, Desk User)
SELECT `home_page` FROM `tabRole` WHERE `name` IN (%(param1)s,%(param2)s,%(param3)s,%(param4)s) ORDER BY `creation` DESC
-- get_fullname (login_feed, logout_feed, before_insert Activity Log)
SELECT `first_name`,`last_name` FROM `tabUser` WHERE `name`=%(param1)s ORDER BY `creation` DESC LIMIT 1
-- clear_sessions(user, keep_current=True)
SELECT `simultaneous_sessions` FROM `tabUser` WHERE `name`=%(param1)s ORDER BY `creation` DESC LIMIT 1
SELECT `sid` FROM `tabSessions` WHERE `user`=%(param1)s AND `sid`<>%(param2)s ORDER BY `lastupdate` DESC LIMIT 100 OFFSET 1
-- clear_sessions(..., force=True): tanpa OFFSET
-- clear_expired_sessions (M5)
SELECT `sid` FROM `tabSessions` WHERE `lastupdate`<%(param1)s        -- param: now - 612000 s, zona sistem, string
-- delete_session(sid_hash) [S, M1 §4]
SELECT `user` FROM `tabSessions` WHERE `sid`=%(param1)s
INSERT INTO `tabActivity Log` (...)                                   -- logout_feed bila user ada
DELETE FROM `tabSessions` WHERE `sid`=%(param1)s
-- update_password / set_encrypted_password (dirender, tidak dieksekusi)
INSERT INTO `__Auth` (`doctype`,`name`,`fieldname`,`password`,`encrypted`) VALUES ('User','u@x','password','<HASH>',0)
  ON DUPLICATE KEY UPDATE `password`='<HASH>',`encrypted`=0
INSERT INTO `__Auth` (`doctype`,`name`,`fieldname`,`password`,`encrypted`) VALUES ('User','u@x','api_secret','<FERNET>',1)
  ON DUPLICATE KEY UPDATE `password`=VALUES(`password`)
-- on_login _get_unseen_notes [S]
SELECT `name`,`title`,`content`,`notify_on_every_login` FROM `tabNote`
 WHERE `notify_on_login`=1 AND `expire_notification_on`>%s
   AND %s NOT IN (SELECT `nsb`.`user` FROM `tabNote Seen By` `nsb` WHERE `nsb`.`parent`=`tabNote`.`name`)
-- clear_session_defaults per baris [S]
DELETE FROM `tabDefaultValue` WHERE `defkey`=%s AND `parent`=%s
```

Urutan query login sukses dan resume: M1 §4, ditambah (M2) `get_roles` + `tabRole` (home page), Portal Settings,
Website Settings, `default_workspace`, hook Note, insert Activity Log, dan bila `deny_multiple_sessions` query
`clear_sessions`.

## 5. Kebutuhan M2

### 5.1 Wajib nyata

| # | Perilaku | FR | Alasan |
| --- | --- | --- | --- |
| B1 | Redis milik Karat untuk hash `session` (D-1 berakhir), cache miss saat Redis gagal | FR-AUTH-2 | SPEC; banyak proses `karat serve`; S-AUTH-10 |
| B2 | `validate_auth`: split, `Bearer` lookup (tidak ada → no-op), `token`, `Basic` (aturan base64 Python), 401/400 persis 2.10, `set_user`, after-response update untuk user token, `validate_ip_address`, OPTIONS | FR-AUTH-3 | S-AUTH-07; klien REST |
| B3 | Dekripsi Fernet `api_secret` dengan `encryption_key` site config (tanpa menulis config) | FR-AUTH-3 | jalur sukses token |
| B4 | Activity Log Login/Failed/Logout/Session Expired/Another Session dengan aturan commit 2.4 | FR-AUTH-1 | S-AUTH-01; isi DB difftest |
| B5 | Hook login dari manifest (`before_login`, `on_login`, `on_session_creation`, `on_logout`, `auth_hooks`) dengan implementasi Rust untuk path frappe; path lain D-4 | FR-AUTH-1 | S-AUTH-02 |
| B6 | `restrict_ip` (tiga titik panggil, bypass) dan `deny_multiple_sessions`/`clear_sessions` | FR-AUTH-1/2 | S-AUTH-04 bagian yang tidak butuh email |
| B7 | `home_page` lengkap: `default_app`/`get_default_path` via manifest, role `ORDER BY creation DESC`, portal, `default_workspace`, Website User | FR-AUTH-1 | S-AUTH-05; login Website User |
| B8 | `needs_update` + hash default pbkdf2 + `update_password` | FR-AUTH-5 | S-AUTH-08; SPEC "hash baru memakai skema default oracle" |
| B9 | `frappe.clear_cache(user)` saat login untuk key user yang Karat simpan di Redis | FR-AUTH-2 | konsistensi cache (bootinfo, home_page, roles bila di-cache) |
| B10 | `get_cached_user_pass` membaca Redis (`tmp_id`) | FR-AUTH-1 | murah; tanpa 2FA selalu `(None, None)` |
| B11 | Skenario difftest login user uji (acceptance M2 butir 3) | FR-AUTH-1 | sudah sama [K], belum ada skenario |

### 5.2 Boleh ditunda

| Fitur | Milestone | Alasan | Bentuk sementara |
| --- | --- | --- | --- |
| 2FA (OTP email/SMS/App) | M6 (usul) | `frappe.sendmail(delayed=False)`, SMS Settings, QR email; FR-JOB-4 SMTP di M6 | fail-closed D-4 bila `two_factor_is_enabled(user)` |
| `force_user_to_reset_password` saat kondisi terpenuhi | M6 (usul) | `_reset_password(send_email=True)` | kondisi dihitung nyata; bila `True` → D-4 |
| `notify_admin_access_to_system_manager` dengan flag conf | M6 | email | D-4 bila flag ada dan user Administrator |
| `complete_prefilled_setup` dengan setup belum selesai + hook `setup_wizard_auto_complete` | M5 | setup wizard | D-4 bila `get_prefilled_setup_args()` tidak `None` |
| `LoginAttemptTracker` | M5 (SPEC FR-AUTH-7) | | tetap S-AUTH-03; jangan dipicu di oracle |
| OAuth Bearer dengan token yang ada di `tabOAuth Bearer Token` | M7 | oauthlib | D-4 (stub baru) |
| `redirect_after_login` | M5 (SPEC) atau M2 | hanya diisi alur OAuth | boleh dihapus di M2: `hget`+`hdel` Redis Karat yang selalu kosong adalah perilaku nyata |
| `clear_expired_sessions` (scheduler) | M5 | FR-JOB | sesi kedaluwarsa dihapus saat diakses (sama terlihat dari luar) |
| Enkripsi Password umum, `encryption_key` dibuat otomatis | M5 (FR-AUTH-6) | | dekripsi saja di M2 |
| CSRF untuk user non-Administrator | M4 | `/desk` non-Administrator masih D-4 (boot) | tidak ada skenario M2 |

### 5.3 Stub M1 dan nasibnya

| Stub | Nasib di M2 | Yang dibutuhkan |
| --- | --- | --- |
| S-AUTH-01 | **Hapus** | Insert Activity Log (controller `before_insert`/`validate` di-port), `get_fullname`, `frappe.bold`, lookup user di `delete_session`; jembatan ke `karat-doc` (7.5); aturan commit 2.4 |
| S-AUTH-02 | **Hapus** | Runner hook dari manifest `karat_sdk::hooks` + implementasi Rust untuk 5 path frappe (2.5), Redis `unseen_notes::<user>`; path tak dikenal = D-4 umum (aturan D-12, bukan stub) |
| S-AUTH-04 | **Persempit**: `restrict_ip` dan `deny_multiple_sessions` nyata; sisa (2FA, reset paksa yang terpicu) pindah ke stub baru bermilestone M6 | 2.7, 2.8; keputusan milestone (Pertanyaan 2) |
| S-AUTH-05 | **Hapus** | 2.6 dengan `get_roles` dari `karat-perm` (docs/m2/perm.md 7.2), manifest `add_to_apps_screen`/hook home page, Workspace, Portal Menu Item |
| S-AUTH-07 | **Hapus** | 2.10, 2.11; stub baru untuk Bearer token OAuth yang ada (M7) |
| S-AUTH-08 | **Hapus** | 2.14; DEV-7 diperbarui (argon2 non-default → hash ulang pbkdf2) |
| S-AUTH-10 | **Persempit** ke scheduler `clear_expired_sessions` (M5) | Redis Karat (7.2), `clear_user_cache` |
| S-AUTH-03, S-AUTH-06, S-AUTH-09 | tetap (M5, M5, M3) | S-AUTH-06 opsional dihapus (5.2) |
| S-BOOT-23 (boot) | bisa dihapus agen boot setelah B5 | boot membaca `unseen_notes::<user>` dari Redis Karat |
| S-WWW-06, S-WWW-08 (www) | memakai `karat_auth::home` yang sama | `get_apps`/`get_default_path`, `get_home_page` user login |

Stub baru yang diusulkan: **S-AUTH-11** 2FA + reset paksa terpicu + email admin + prefilled setup (D-4, M6/M5);
**S-AUTH-12** Bearer dengan baris `OAuth Bearer Token` (D-4, M7).

### 5.4 Data uji dan harness

- **Fixture yang tidak ada di snapshot**: user ber-`api_key`/`api_secret`, `encryption_key` di site config oracle,
  Website User, user nonaktif, user ber-`restrict_ip`/`default_workspace`/`default_app`. Jalur ini hanya bisa diuji di
  DB pribadi Karat (uji DB), kecuali fixture oracle diperluas (Pertanyaan 1).
- **IP**: oracle melihat `10.0.2.1`, Karat `127.0.0.1`. `sessiondata.session_ip`, `tabUser.last_ip`, Activity Log
  `ip_address`, dan pesan `restrict_ip` berbeda. Usul harness: kirim `X-Forwarded-For: <ip yang dilihat oracle>`
  hanya ke sisi Karat (Karat mempercayai entri pertama, sama dengan Frappe), atau batasi `db_check` dengan `columns`.
- **Redis Karat dikosongkan** saat pemulihan (SPEC "Cara kerja difftest" langkah 2), hanya key berprefiks
  `<db_name>|` milik DB itu.

## 6. Jebakan dan kasus tepi

1. **CSRF sebelum token.** Jangan memeriksa `Authorization` sebelum CSRF; klien dengan cookie Desk + token tanpa
   CSRF harus 400, bukan 200 (A21).
2. **`validate_auth` juga untuk OPTIONS**, dan tanpa `login_manager`: token benar pun 401, tanpa Set-Cookie (A23).
3. **Bearer tak dikenal diabaikan bila ada sesi cookie**, `token` salah tidak (A17 vs A18). Hanya `AuthenticationError`
   kelas persis yang menghapus cookie; `InvalidAuthorizationToken` tidak (A5').
4. **Bug upstream `on_login`**: `_get_unseen_notes` jalan sebelum `make_session`, jadi saat login hasilnya disimpan
   untuk `unseen_notes::Guest`, dan saat logout untuk user yang keluar. Boot membaca `unseen_notes::<user>` yang
   berasal dari logout terakhir user itu (atau kosong). Tiru (terlihat hanya bila ada Note `notify_on_login`).
5. **Base64 Python**, bukan RFC 4648 ketat: karakter asing dibuang, padding di tengah dilewati, non-ASCII → 401
   (2.10). Header non-ASCII juga harus terbaca: werkzeug memakai latin-1, sedangkan `HeaderValue::to_str()` di Rust
   gagal untuk byte >= 0x80; ambil `as_bytes()` lalu perlakukan setiap byte >= 0x80 sebagai non-ASCII.
6. **Split spasi tunggal** (`str.split(" ")`), bukan `split_whitespace`; tab tidak memisah.
7. **`api_key` tidak peka huruf** (collation), `api_secret` peka (perbandingan Python).
8. **`set_user` menimpa `frappe.session.sid` dengan nama user** dan mengosongkan `session.data`. Logout lewat token
   menghapus hash nama user (0 baris) tetapi tetap menulis Activity Log Logout.
9. **Setiap request token menulis `tabUser.last_active/last_ip`** setelah respons (`last_updated` selalu kosong),
   dan `hset("session","Guest",...)`. Karat cukup meniru tulisan DB; field Redis `Guest` tidak pernah dibaca.
10. **Cookie Guest pada respons token sukses**: jangan mengirim cookie user token.
11. **`get_decrypted_password` gagal dekripsi menambah pesan** ke `_server_messages` walau exception ditelan.
12. **`get_encryption_key` menulis `site_config.json`.** Karat tidak boleh menulis config diam-diam (usul DEV baru);
    oracle juga jangan dibuat menulisnya selain lewat keputusan fixture.
13. **Login GET**: sesi tersimpan, Activity Log login hilang (rollback); login gagal tersimpan (commit di `fail`).
    Dengan D-13 Karat, ini otomatis benar bila Activity Log ditulis di transaksi request setelah `commit_and_chain`
    `Session.start`.
14. **`fail()` meng-commit transaksi request** sebelum melempar; apa pun yang ditulis sebelumnya ikut tersimpan.
15. **`user` Activity Log gagal = teks mentah klien** (tanpa strip/lowercase) untuk user tak dikenal, `"Unknown User"`
    bila `usr` kosong; `full_name` = teks yang sama. Owner `Guest`.
16. **Urutan cek `enabled`**: password salah pada user nonaktif = "Invalid login credentials". Administrator
    dikecualikan di `authenticate`, tetapi kena `Session.validate_user` (417).
17. **Traceback pada `restrict_ip` saat resume**: `frappe.session.user` sudah user sesi, jadi body System User berisi
    `exception`/`exc`. Karat HEAD memanggil `validate_ip_address` sebelum `install_session` (`login.rs:84-89`); saat
    port, isi `ctx.user`/`ctx.user_type` dulu supaya keputusan traceback sama.
18. **`restrict_ip` prefiks teks**, bypass sistem berlaku walau 2FA mati.
19. **`clear_active_sessions` di setiap resume** bila `deny_multiple_sessions`, dengan commit per sesi yang dihapus.
20. **`get_role_home_page` `ORDER BY creation DESC`** dan `""` dihitung sebagai ditemukan; SQL M1
    (`home.rs:role_home_page`, `limit 1` tanpa `ORDER BY`) tidak deterministik bila lebih dari satu peran ber-home
    page.
21. **`default_app` tidak berpengaruh** selama tidak ada app selain frappe dengan `add_to_apps_screen`; jangan D-4
    hanya karena `default_app` terisi.
22. **v2 logout tidak dibungkus `data`** dan tanpa `is_whitelisted` (Guest boleh).
23. **Tracker berbagi IP 10.0.2.1** di oracle untuk semua klien; skenario difftest maksimal beberapa login gagal dan
    selalu diakhiri login sukses (yang mereset counter IP).
24. **`SecurityException` = 500**, bukan 401/429 (M5).
25. **Redis mati bukan error**: tiru penelanan `ConnectionError` (miss/no-op) supaya sesi tetap jalan dari DB; catat
    WARN. Jangan menelan error protokol/serialisasi.
26. **Port 6379 di server ini adalah Redis produksi** (dipakai bench v15), 6380 milik `dtamu-valkey`. Karat tidak boleh
    punya URL Redis default ke sana.
27. **argon2**: oracle 500 untuk semua jalur argon2 (`MissingBackendError`); Karat memverifikasi (DEV-7). `needs_update`
    untuk argon2 hanya relevan di Karat.
28. **`_("Unknown User")`, pesan login, dan subject Activity Log tidak diterjemahkan untuk `en`**; `login_feed` memakai
    `_("{0} logged in")` (bisa diterjemahkan di M7).
29. **Hit cache tidak memeriksa `tabSessions`.** Selama field Redis ada dan belum kedaluwarsa menurut datanya sendiri,
    sesi valid walau barisnya sudah tidak ada di DB. Karena itu pemulihan DB difftest wajib mengosongkan key Redis Karat
    (sekarang D-1 ditutupi restart Karat; dengan Redis, restart tidak lagi cukup).
30. **Owner Activity Log "Session Expired" `NULL`** [S]: ditulis dari dalam `Session.resume` saat
    `frappe.local.session` belum punya `user`. Bandingkan kolom `owner` di uji DB, jangan diisi `Guest`.

## 7. Usulan desain Rust

### 7.1 Graf crate dan jembatan

Graf sekarang: `karat-auth → core, db, http`; `karat-doc → auth, core, db, meta, sdk` (hanya untuk
`karat_auth::session()` di `version.rs:145`); perm.md 7.1 mengusulkan `karat-perm → core, db, sdk, meta`.

- `karat-auth` boleh bergantung pada `karat-sdk` (manifest hook) dan `karat-perm` (`get_roles` untuk home page);
  keduanya tidak bergantung pada `karat-auth`.
- Insert Activity Log butuh `karat-doc`, yang bergantung pada `karat-auth` (siklus). Dua opsi:
  - **(A, disarankan) Jembatan** di `karat-http` mengikuti pola `SessionLayer`/`PermBridge`:
    `reg.auth_events(Arc<dyn AuthEvents>)`, pipeline menaruh `Arc<dyn AuthEvents>` di `ctx.ext`.
    `karat-doc` (atau `karat-desk`) mengimplementasikannya; `karat-cli` mendaftarkannya.
  - (B) Pindahkan data sesi yang dibaca `karat-doc` (`impersonated_by`, `audit_user`) ke `karat-core` (mis.
    `ctx.session_data()`), cabut dependency `karat-doc → karat-auth`, lalu `karat-auth → karat-doc`. Lebih bersih
    jangka panjang, tetapi menyentuh lebih banyak crate di tengah M2.

```rust
// karat-http
pub trait AuthEvents: Send + Sync + std::fmt::Debug {
    /// activity_log.add_authentication_log(subject, user, operation, status): insert dokumen Activity Log di
    /// transaksi request (owner = ctx.user saat itu).
    fn add_authentication_log<'a>(&'a self, ctx: &'a mut Ctx, log: AuthLog<'a>) -> BoxFuture<'a, FrappeResult<()>>;
}
pub struct AuthLog<'a> { pub subject: &'a str, pub user: &'a str, pub operation: &'a str, pub status: &'a str }
```

### 7.2 Redis milik Karat

Infrastruktur dipakai bersama area lain (S-HTTP-14, S-META-01, S-BOOT-24/25, S-MISC-04, S-WWW-13); usul tempat:
`karat-db::cache` (pool DB dan config site sudah di `karat-db::sites`). Dependency `redis` (fitur `tokio-comp`,
`connection-manager`; versi stable terbaru saat ditambah, baris `docs/deps.md`).

```rust
// karat-db/src/cache.rs
pub struct SiteCache { prefix: String /* db_name */, conn: Option<redis::aio::ConnectionManager> }
impl SiteCache {
    pub fn make_key(&self, key: &str) -> String;                  // "<db_name>|<key>" (redis_wrapper.make_key)
    pub fn make_user_key(&self, user: &str, key: &str) -> String; // "<db_name>|user:<user>:<key>"
    pub async fn hget_str(&self, name: &str, field: &str) -> Option<String>;   // ConnectionError -> WARN, None
    pub async fn hset_str(&self, name: &str, field: &str, value: &str);        // ConnectionError -> WARN
    pub async fn hdel(&self, name: &str, fields: &[&str]);
    pub async fn get_str(&self, key: &str) -> Option<String>;
    pub async fn set_str(&self, key: &str, value: &str, ttl_secs: Option<u64>);
    pub async fn delete(&self, keys: &[&str]);
    pub async fn delete_prefixed(&self) -> Result<u64, CacheError>;            // harness/uji: SCAN+UNLINK "<db>|*"
}
pub fn site_cache(site: &Site) -> &SiteCache;                                  // disimpan di Site.ext saat Sites::get
```

- **Konfigurasi**: `redis_cache` di `common_site_config.json` (nama key sama dengan Frappe), mis.
  `redis://127.0.0.1:<port>` atau `redis+unix:///…/var/run/karat-redis.sock`. Tanpa default (jebakan 26);
  `karat serve` menolak start bila tidak ada, kecuali flag dev eksplisit yang memakai backend memori (perilaku M1).
  Uji unit memakai backend memori.
- **Proses Redis**: `scripts/karat-redis.sh` (idempoten) menyalakan `redis-server` host (6.0.16 terpasang) dengan
  `--save "" --appendonly no --bind 127.0.0.1`, atau satu socket Unix per direktori sites. `scripts/karat-env.sh`
  menulis `redis_cache`. Harness memanggil `delete_prefixed` untuk DB yang dipulihkan, bukan `FLUSHALL`, supaya agen
  paralel dengan DB lain tidak terganggu.
- **Sesi** (`karat-auth/src/session.rs`): `cache_get/cache_set/cache_del` menjadi async di atas `SiteCache` dengan
  hash `session`, field `sid_hash`, nilai `as_json_compact(data)` (byte sama dengan `sessiondata`). Tanpa TTL (2.13).
  DEV-8 (`write_detached`) membaca `csrf_token` dari Redis.
- **`clear_user_cache(site, user)`**: hapus field `user` dari hash `user_cache_keys` (2.2 langkah 5), key
  `user:<user>:*`, `defaults::<user>`. Dipanggil dari login.
- **Key auth lain**: `unseen_notes::<user>` (string JSON), `redirect_after_login` (hash), `<tmp_id>_usr/_pwd` (baca),
  `login_failed_*` (M5). `home_page`: tidak perlu di-cache di M2 (dihitung segar; sama terlihat karena login selalu
  membersihkannya).

### 7.3 Perubahan modul `karat-auth`

| Modul | Perubahan |
| --- | --- |
| `session.rs` | store Redis (7.2); `delete_session_hash` mencari `user` lalu `AuthEvents::add_authentication_log` (Logout); `clear_sessions(ctx, user, keep_current, force)`; `after_response_update` memakai `ctx.user` (user token) |
| `login.rs` | `authenticate` menulis log gagal di `fail`; hook runner; `validate_ip_address` nyata (`restrict_ip.rs`); `clear_active_sessions` nyata; 2FA/reset paksa → S-AUTH-11 |
| `layer.rs` → `authz.rs` (baru) | `validate_auth`, `validate_oauth`, `validate_api_keys`, `validate_api_key_secret`, `set_user` |
| `b64.rs` (baru) | `py_b64decode(&[u8]) -> Result<Vec<u8>, PyB64Error>` dengan `PyB64Error::{NonAscii, Binascii}` |
| `crypto.rs` (baru) | `decrypt(token, key) -> Result<String, DecryptError>` (Fernet) dan `encryption_key(&SiteConfig)`; dependency `fernet` (`default-features = false`, fitur `rustcrypto`) atau port kecil di atas `aes`/`cbc`/`hmac` (catat di `docs/deps.md`) |
| `hooks.rs` (baru) | `run_trigger(ctx, event, &LoginManagerView)`; tabel path → fn Rust: `_get_unseen_notes`, `login_feed`, `notify_admin_access_to_system_manager`, `complete_prefilled_setup`, `clear_session_defaults`; path lain → D-4 |
| `home.rs` | rantai 2.6 penuh; `get_apps`/`get_default_path` dari manifest (dibagi dengan `karat-desk::www`) |
| `password.rs` | `hash_default(pwd, salt16)`, `needs_update(hash)`; `user.rs:check_password` memanggil `update_password` |

### 7.4 Sketsa `validate_auth`

```rust
/// auth.py:validate_auth. Dipanggil untuk semua method (termasuk OPTIONS), setelah HTTPRequest.
pub async fn validate_auth(ctx: &mut Ctx) -> FrappeResult<()> {
    // helper baru di RequestHead: HeaderValue::as_bytes() (werkzeug membaca header sebagai latin-1, jebakan 6.5)
    let raw = ctx.request.header_bytes("authorization").unwrap_or_default();
    let parts: Vec<&[u8]> = raw.split(|b| *b == b' ').collect();             // str.split(" ")
    let before = ctx.user.clone();
    if parts.len() == 2 {
        validate_oauth(ctx, parts[0], parts[1]).await?;                       // Bearer: lookup, None -> Ok
        match validate_api_keys(ctx, parts[0], parts[1]).await {
            Err(e) if e.swallowed_by_python() => {}                           // AttributeError/TypeError/ValueError
            other => other?,
        }
    }
    validate_auth_via_hooks(ctx)?;                                            // manifest auth_hooks
    if parts.len() == 2 && (ctx.user.is_empty() || ctx.user == GUEST) {
        return Err(FrappeError::new(ExcType::AuthenticationError, ""));       // tanpa _server_messages
    }
    if ctx.user != before && !(ctx.user.is_empty() || ctx.user == GUEST) {
        let user = ctx.user.clone();
        restrict_ip::validate(ctx, &user).await?;
    }
    Ok(())
}
```

`ApiKeyError` internal membedakan `Swallowed` (ValueError/AttributeError: base64 non-ASCII, UTF-8 rusak, split bukan 2,
OPTIONS tanpa `LoginManager`, key Fernet rusak) dari `Raise(FrappeError)` (`AuthenticationError`,
`InvalidAuthorizationToken`). `set_user(ctx, user)`: `ctx.set_user(user, user_type dari tabUser)`, `Session.user =
user`, `Session.local_sid = user`, `Session.data = {}`, bersihkan cache per request di `ctx.ext` (mis. `PermCache`
dari perm.md 7.6), `form_dict` tetap. `is_traceback_allowed` memakai `user_type` user token.

### 7.5 Activity Log dan hook

- `karat-doc`: DocType Activity Log keluar dari `S-DOC-01` dengan controller Rust kecil: `before_insert` (`full_name =
  strip_html(get_fullname(user))`), `validate` (`set_status` hanya untuk referensi, `set_timeline_doc` tidak relevan
  tanpa referensi, `ip_address` untuk Login/Logout). Insert lewat `save::insert` (naming hash, default `Now` untuk
  `communication_date`, pagar S-DOC-08 untuk Activity Log).
- `karat-auth`: `feed::login_feed(ctx, user)`, `feed::logout_feed(ctx, user, reason)` (`"{full} logged out:
  <strong>{reason}</strong>"`), `fail()` → `add_authentication_log(message, user or "Unknown User", "Login",
  "Failed")` lalu `commit_and_chain`.
- Login sukses: `Session.start` sudah `commit_and_chain`; `login_feed` ditulis sesudahnya di transaksi request, jadi
  aturan akhir request D-13 menghasilkan perilaku GET-rollback yang sama dengan oracle.

### 7.6 Skenario difftest yang diusulkan

Semua `milestone: M2`, folder `scenarios/auth/`. Login gagal dibatasi (jebakan 23). `db_check` Activity Log memakai
subquery berbatas supaya stabil terhadap oracle hidup, mis. `where: "name in (select name from (select name from
\`tabActivity Log\` where user='user_perm@example.com' order by creation desc limit 2) t)"` dengan `columns: [subject,
operation, status, user, full_name, owner]`.

| File | Isi singkat |
| --- | --- |
| `auth/login_users.yaml` | Acceptance M2 butir 3: login JSON `user_limited`, login form+`cmd`+cookie Guest `user_perm`, `get_logged_user`, logout masing-masing; `status`, `raw`, `headers.set-cookie`, `cookies`; Activity Log Login/Logout |
| `auth/login_user_failures.yaml` | `user_limited` password salah (1x), user tak dikenal, `usr` huruf besar+spasi (sukses), `user_perm` tanpa `pwd`, `pwd` 513 code point; 401 tanpa cookie; Activity Log Failed (owner Guest, user mentah) |
| `auth/login_get_rollback.yaml` | `GET /api/method/login` `user_perm`: sesi dipakai langkah berikut; Activity Log terbaru tetap baris sebelumnya |
| `auth/authorization_errors.yaml` | Guest: 16 variasi 2.10 (token, Basic, Bearer, Foo, huruf besar, kosong, 1/3 bagian, base64 rusak 400, non-ASCII, `Frappe-Authorization-Source` tak dikenal) ke `ping` dan `get_logged_user`; `OPTIONS` dengan header |
| `auth/authorization_with_session.yaml` | `as: user_limited`: Bearer diabaikan (200), token salah 401 + traceback + hapus cookie, sesi masih hidup (kirim ulang `Cookie: sid=${sid}` hasil capture) |
| `auth/authorization_login_combo.yaml` | login + token salah: body campuran, cookie set lalu hapus |
| `auth/authorization_csrf_order.yaml` | `as: Administrator`: `/desk` (capture CSRF), POST token tanpa CSRF 400, dengan CSRF 401 |
| `auth/logout_variants.yaml` | v1 logout `user_limited`, v2 logout `user_perm` dan Guest, `GET /api/method/logout` 403; koordinasi dengan FR-API-2 |
| `auth/session_unknown_users.yaml` | sid acak + cookie `user_limited`: 401 `SessionExpired` (non-guest) dan `session_expired: 1` (`ping`) |
| `auth/session_two_logins.yaml` | dua login berurutan user yang sama, keduanya valid; logout satu tidak memengaruhi yang lain |
| `auth/api_key_valid.yaml` | **menunggu fixture** (Pertanyaan 1): `token`, `Basic`, `api_key` huruf besar, secret salah, dengan sesi cookie user lain, POST tanpa CSRF, logout lewat token, `OPTIONS` token benar 401, `db_check tabUser` (`last_ip`) |
| `auth/login_website_user.yaml`, `auth/login_disabled_user.yaml` | **menunggu fixture**: `No App` + `system_user=no`; `User disabled or missing` |

Perkiraan: 10 file siap (sekitar 70 langkah) + 3 file menunggu fixture (sekitar 20 langkah). Kemampuan harness yang
mungkin perlu ditambah: `capture` dari `cookies.sid`/header `set-cookie`, dan header per sisi (`X-Forwarded-For`
hanya untuk Karat, 5.4).

### 7.7 Unit test dan uji DB

Unit (tanpa server):

- `b64::py_b64decode`: 33 masukan 2.10 ([P], termasuk `YQ==YQ==` → `61 06 10`, `a` → error, non-ASCII → `NonAscii`).
- Parser header: `"token a:b"`, `"token  a:b"` (3 bagian), `"token\ta:b"` (1), `"TOKEN a:b"`, `"Bearer "`, tanpa
  header.
- `crypto::decrypt`: dua vektor Fernet 2.11; token dimodifikasi satu byte → `InvalidToken`; key salah → `InvalidToken`;
  key bukan base64 32 byte → `BadKey` (ditelan).
- `password::hash_default` (vektor M1 §2.3 salt `00..0f`), `needs_update` (pbkdf2 1000/29000 → false; argon2id
  m=512,t=2,p=2,len16 → false; m=19456 → true; argon2i → true; t=3 → false; len 32 → true).
- `restrict_ip::allowed("10.0.2.15", ["10.0.2.1"])` → true (prefiks), daftar dengan spasi/koma, bypass.
- `sessions_to_clear_offset(simultaneous, keep_current, force, same_user)`.
- `home::decide(...)` sebagai fungsi murni atas input (default_app, role pages berurutan, portal, hooks, website,
  user_type, portal roles, workspace) dengan tabel kasus 2.6.
- Subject feed (`"X logged in"`, `"X logged out: <strong>R</strong>"`), `get_fullname` fallback.
- `SiteCache::make_key`, `make_user_key`; backend memori untuk `hset/hget/hdel`.

Uji DB (`crates/karat-auth/tests/auth_db.rs`, DB pribadi + Redis pribadi):

- Sesi bertahan saat `AppState` dibuat ulang (restart); logout di `AppState` A langsung terlihat di B.
- Redis tidak bisa dihubungi → login dan resume tetap jalan dari `tabSessions`.
- Token/Basic sukses: tulis `encryption_key` ke config site pribadi, `api_key` + Fernet `api_secret` ke `tabUser`/
  `__Auth` pribadi; juga `Frappe-Authorization-Source`; `tabUser.last_active` berubah setelah respons.
- `deny_multiple_sessions` (System Settings pribadi): tiga login → satu sesi lama terhapus + Activity Log "Logged In
  From Another Session".
- `restrict_ip` di tiga titik (body dan ada/tidaknya cookie sesuai tabel 2.7).
- Website User, user nonaktif, `default_workspace` publik/privat, Role ber-`home_page`.
- Login GET tanpa Activity Log; login gagal dengan Activity Log.
- `needs_update` argon2 → baris `__Auth` menjadi `$pbkdf2-sha256$29000$...`.

## 8. Perkiraan ukuran dan urutan kerja

| Bagian | Kode (baris) | Uji (baris) |
| --- | --- | --- |
| `karat-db::cache` + config + skrip Redis + flush harness (bersama area lain) | 300–400 | 120 |
| Store sesi Redis + `clear_user_cache` | 100–150 | 80 |
| `validate_auth` + base64 Python + Fernet + `set_user` + update setelah respons | 300–400 | 250 |
| Activity Log (jembatan + controller `karat-doc`) + feed | 180–250 | 120 |
| Runner hook + 5 hook frappe | 150–220 | 80 |
| `restrict_ip`, `clear_sessions`, kondisi reset paksa | 150–200 | 120 |
| `home_page` lengkap + `get_apps`/`get_default_path` | 150–220 | 150 |
| `hash_default`, `needs_update`, `update_password` | 80–120 | 80 |
| **Total** | **1.400–1.950** | **1.000** |

Skenario: 10 file sekitar 70 langkah, ditambah 3 file sekitar 20 langkah setelah fixture diperluas.

Urutan (alur per fitur CLAUDE.md: skenario dulu, gagal di Karat, lulus di oracle):

1. Redis Karat (7.2) bila belum dikerjakan agen meta/infra; harness mengosongkan key Karat saat pemulihan.
2. S-AUTH-10: store sesi Redis + `clear_user_cache`; uji DB restart/dua proses/Redis mati.
3. `auth/login_users`, `auth/session_*` (formalisasi perilaku yang sudah sama).
4. S-AUTH-07: `auth/authorization_*` (gagal dulu) → `validate_auth`, base64 Python, Bearer lookup, Fernet; uji DB
   jalur sukses.
5. S-AUTH-01 + S-AUTH-02: jembatan `AuthEvents`, controller Activity Log, hook runner; `db_check` Activity Log di
   skenario login/logout; koordinasi S-BOOT-23.
6. S-AUTH-04 (persempit): `restrict_ip`, `deny_multiple_sessions`; stub baru S-AUTH-11.
7. S-AUTH-05: `home_page` setelah `karat-perm::roles` tersedia.
8. S-AUTH-08: `needs_update` + `hash_default`; perbarui DEV-7.
9. Setelah keputusan fixture: `auth/api_key_valid`, `auth/login_website_user`, `auth/login_disabled_user`.

## Pertanyaan terbuka

1. **Perluasan fixture oracle** (mengubah konfigurasi oracle dan snapshot, butuh keputusan user/orchestrator):
   `encryption_key` tetap di `site_config.json` oracle (dan sama di `karat-env.sh`), `api_key`/`api_secret` tetap
   untuk `user_limited`, satu Website User, satu user nonaktif. Tanpa ini jalur sukses FR-AUTH-3 hanya diuji di DB
   pribadi Karat, bukan terhadap oracle.
2. **Milestone sisa S-AUTH-04**: 2FA dan reset password paksa yang terpicu butuh email (FR-JOB-4, M6). Usul: stub baru
   S-AUTH-11 milestone M6; ini mengubah milestone di `docs/stubs.md`.
3. **Redis Karat**: port TCP khusus atau socket Unix per direktori sites; siapa yang menyalakan (skrip vs harness);
   apakah `karat serve` wajib menolak start tanpa `redis_cache`.
4. **Arah dependency Activity Log**: jembatan `AuthEvents` di `karat-http` (A) atau memindahkan data sesi ke
   `karat-core` (B).
5. **`encryption_key` hilang**: Frappe membuat dan menulis key baru ke site config; usul Karat tidak menulis dan
   memperlakukannya sebagai gagal dekripsi (DEV baru), keputusan akhir bersama FR-AUTH-6 (M5).
6. **IP di difftest**: kirim `X-Forwarded-For` ke sisi Karat supaya `session_ip`/`last_ip`/`ip_address` sama, atau
   tetap membatasi kolom `db_check`.
7. **S-AUTH-06** (`redirect_after_login`) dihapus di M2 atau tetap M5.
