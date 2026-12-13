# Riset M5: fieldtype Password, pembatasan login, DEV-46, sisa keamanan

Status: riset perencanaan M5 (13 Des 2026), bukan kode. Topik: FR-AUTH-6 (`SPEC.md:329`), FR-AUTH-7 (`SPEC.md:330`),
E-14, DEV-46 (keputusan Gate 2 butir 10), dan butir keamanan `docs/m4/report.md` bagian 10. Batas dengan riset lain:
alur User/Role di Desk (acceptance 2) milik `docs/m5/users.md`; dokumen ini menetapkan primitif password yang dipakai
controller User (hash, kekuatan password, `change_password`, `update_password`, `ignore_save_passwords`) dan pembatas
laju. Backup/restore (acceptance 5) hanya disentuh sebatas `encryption_key`.

Penanda bukti: **[O]** diverifikasi ke oracle hidup (HTTP atau `bench console`, keluaran di bagian 3); **[K]**
diverifikasi di Karat pribadi (`karat_m5r5`, port 18795, binary `target/debug/karat` setara `ede91dd`); **[S]** hanya
dari membaca source; **[GV]** perlu verifikasi di jendela gerbang (DDL, User/Role baru, perubahan password, hapus
massal, penguncian yang memblok agen lain).

## 1. Sumber upstream

Tag dipatok v16.63.1 (`reference/frappe`, `042b589`). Paket Python oracle: passlib 1.7.4, cryptography 50.0.2,
pydantic 2.12.5, PyMySQL 1.1.2, zxcvbn 4.5.0 (dwolfhub/zxcvbn-python, MIT) [O].

| Berkas | Fungsi (baris) |
| --- | --- |
| `frappe/utils/password.py` | `passlibctx` (15-20), `get_decrypted_password` (23-48), `set_encrypted_password` (51-76), `remove_encrypted_password` (79-80), `has_password` (83-97), `check_password` (100-130), `delete_login_failed_cache` (133-134), `update_password` (137-177), `delete_all_passwords_for` (180-185), `rename_password` (188-192), `encrypt` (206-215), `decrypt` (218-237), `get_encryption_key` (240-251), `get_password_reset_limit` (254-259) |
| `frappe/model/document.py` | `_validate` (1072-1102; `_save_passwords` di 1082 induk, 1095 child), `db_update` (2920-2963; `name = cstr(d["name"])` 2932), `_save_passwords` (3475-3495), `get_password` (3497-3503), `is_dummy_password` (3505-3506), `RESERVED_KEYWORDS` (3724-3733, `flags` tidak bisa dikirim klien) |
| `frappe/client.py` | `delete` (296-302), `get_password` (356-364), `delete_doc` (557-579) |
| `frappe/auth.py` | `MAX_PASSWORD_SIZE = 512` (30), `HTTPRequest.set_request_ip` (62-78), `LoginManager.login` (151-173), `authenticate` (268-301), `force_user_to_reset_password` (303-320), `check_password` (322-328), `fail` (330-336), `get_login_attempt_tracker` (516-539), `LoginAttemptTracker` (542-638: `add_failure_attempt` 598-616, `add_success_attempt` 618-621, `is_user_allowed` 623-638) |
| `frappe/app.py` | `application` (111-179), `handle_exception` (364-438; status `getattr(e, "http_status_code", 500)`, `log_error_snapshot` untuk >= 500) |
| `frappe/exceptions.py` | `AuthenticationError` 401 `skip_error_log` (32-34), `TooManyRequestsError` 429 (87-88), `RateLimitExceededError(ValidationError)` 429 (140-141), `SecurityException` tanpa status, `skip_error_log` (224-225) |
| `frappe/utils/error.py` | `log_error_snapshot` (163-174: `skip_error_log` dilewati) |
| `frappe/utils/redis_wrapper.py` | `make_key` (60-70), `hset` (220-241, key `None` no-op), `hget` (264-289, key falsy `None`, cache lokal per request), `hdel` (291-) |
| `frappe/rate_limiter.py` | `apply`/`update`/`respond` (15-29), `RateLimiter` (32-101), dekorator `rate_limit` (104-191) |
| `frappe/__init__.py` | `whitelist.innerfn` (463-482: `validate_argument_types` membungkus fungsi **di luar** wrapper `rate_limit`), `generate_hash` (720-732) |
| `frappe/utils/typing_validations.py` | `validate_argument_types` (31-44) |
| `frappe/core/doctype/user/user.py` | `active_sessions` (160-195), `__setup__` (197-199, `ignore_save_passwords = ["new_password"]`), `validate` (233-278, `password_strength_test`), `on_update` (341-363), `set_new_password` (407-443), `send_password_notification` (492-523), `_reset_password` (528-544), `password_strength_test` (912-923), `find_by_credentials` (1003-1047), `update_password` (1128-1183), `test_password_strength` (1186-1222), `_get_user_for_update_password` (1254-1280), `verify_password` (1316-1318), `set_first_password` (1391-1412, `@rate_limit(5, 60)`), `reset_password` (1415-1442, `@rate_limit(get_password_reset_limit, 3600)`), `change_password` (1445-1451), `handle_password_test_fail` (1584-1608), `generate_keys` (1700-1717), `clear_session` (1773-1787, `@rate_limit(10, 3600, methods="POST")`) |
| `frappe/core/doctype/user/user.json` | `new_password` Password `hidden: 1`, `change_password` Section `hidden: 1`, `send_welcome_email` default 1 (`depends_on: eval:doc.__islocal`), `api_secret` Password `permlevel` 1 `read_only` |
| `frappe/utils/password_strength.py` | `test_password_strength` (20-30: potong 128 karakter, `zxcvbn(password, user_inputs, max_length=128)`), `get_feedback` (50-) dan teks umpan balik terjemahan |
| `frappe/model/delete_doc.py` | `delete_doc` (24-260: `exists` 109-114, lock 168-176, `get_doc` 177, `delete_from_table(doctype, name, ...)` 202, `remove_all(doctype, name)` 206, `delete_all_passwords_for(doctype, name)` 223), `delete_from_table` (273-293) |
| `frappe/utils/file_manager.py` | `remove_all` (250-268: File `attached_to_name = dn`, `delete_doc("File", ..., ignore_permissions=True)`) |
| `frappe/desk/reportview.py` | `delete_items` (804-816), `delete_bulk` (819-) |
| `frappe/database/database.py` | `exists` (1314-1347: `get_value(dt, dn, order_by=None)`) |
| `frappe/model/naming.py` | `make_autoname("hash")` (289), `_get_timestamp_prefix` (295-307: karakter request dari `monitor.get_trace_id()`, kosong tanpa `conf.monitor`, lalu 3 karakter base32hex stempel waktu) |
| `frappe/www/login.py` | `send_login_link` (138-160, `@rate_limit`), `login_via_key` (208-) |
| JS Desk | `public/js/frappe/form/controls/password.js` (3-6 `enable_password_checks = true` untuk **semua** Password control; 29-36 `keyup` debounce 500 ms; 61-86 POST `test_password_strength`, hanya memakai `score`), `public/js/frappe/utils/user.js:show_change_password_dialog` (27-60, `change_password`), `core/doctype/user/user.js` (166-187 tombol Change Password dan Reset Password, 350 `generate_keys`), `public/js/frappe/ui/messages.js:verify_password` (357-367) |

## 2. Perilaku presisi

### 2.1 Fieldtype Password: simpan (FR-AUTH-6, bagian enkripsi sudah M3 lewat E-14)

`Document._validate` memanggil `_save_passwords()` untuk induk lalu setiap baris child (`document.py` 1082, 1095),
sesudah `_sanitize_content` dan sebelum `_validate_length` [S, sudah di-port M3: `crates/karat-doc/src/validate.rs:
run_validate`]. Per field ber-fieldtype `Password` (urutan meta):

1. `flags.ignore_save_passwords is True` -> tidak ada yang disimpan (3479-3480). List -> field yang namanya ada di list
   dilewati (3483-3484). Klien tidak bisa mengirim `flags` (`RESERVED_KEYWORDS`). Pemakai di frappe: hanya `User.__setup__`
   (`["new_password"]`, karena `new_password` ditangani controller lewat `update_password` hash, bukan Fernet).
2. Nilai falsy (`None`, `""`, `0`) -> `remove_encrypted_password(doctype, name, fieldname)` =
   `DELETE FROM __Auth WHERE doctype=%s AND name=%s AND fieldname=%s`.
3. Nilai truthy dan bukan dummy (`"".join(set(pwd)) == "*"`) -> `set_encrypted_password`: `INSERT INTO __Auth (doctype,
   name, fieldname, password, encrypted) VALUES (..., <token Fernet>, 1) ON DUPLICATE KEY UPDATE password =
   VALUES(password)`; `DataError` 1406 -> `frappe.throw("Most probably your password is too long.", exc=e)`. Lalu kolom
   diisi `"*" * len(pwd)`.
4. Dummy (semua `*`) -> tidak ada tulisan; kolom tetap bintang.

Token: `Fernet(encryption_key).encrypt(utf8)`; key dari `frappe.local.conf.encryption_key`; tanpa key upstream
membangkitkan `Fernet.generate_key()` lalu menulis `site_config.json` (`get_encryption_key` 240-251, membaca ulang
berkas dulu karena proses lain mungkin baru menulisnya; tetap ada balapan dua proses yang sama-sama membangkitkan key).
Key bukan format Fernet -> `frappe.throw("Encryption key is in invalid format!")` 417. Tokennya acak per simpan
(timestamp + IV acak; DEV-2 untuk difftest).

Bentuk di DB oracle [O]: kolom `tabKT Types.password` = `*********` (9 bintang = panjang `Rahasia#1`), baris `__Auth`
`('KT Types','ktt-001','password',1,'gAAAAAB...')`; `__Auth` oracle: 6 baris KT Types `encrypted=1`, 3 `api_secret`
User `encrypted=1`, 7 `password` User `encrypted=0` (hash `$pbkdf2-sha256$29000$...`).

### 2.2 Fieldtype Password: baca dan dekripsi

- `frappe.client.get`, `get_value`, `get_list`, `/api/resource`, form load: kolom apa adanya (`"*********"`), tidak
  pernah didekripsi [O: `frappe.client.get` Administrator dan `get_value` token user_limited sama-sama `*********`].
- `Document.get_password(fieldname="password", raise_exception=True)` (3497-3503): bila nilai kolom truthy dan bukan
  dummy, **nilai kolom itu dikembalikan apa adanya** (jadi field bukan Password pun terbaca); selain itu
  `get_decrypted_password(doctype, name, fieldname, raise_exception)`. Nilai truthy bukan `str` (int 1, float, date)
  -> `set(pwd)` `TypeError` 500 [S].
- `get_decrypted_password` (23-48): `SELECT password FROM __Auth WHERE doctype, name, fieldname, encrypted=1 LIMIT 1`.
  Ada dan truthy -> `decrypt(token, key="<doctype>.<name>.<fieldname>")`; `InvalidToken` -> `frappe.throw` pesan
  panjang (`Failed to decrypt key ...<br><br>Encryption key is invalid! ...`) sebagai `ValidationError`; dengan
  `raise_exception=False` ditelan (pesan tetap di `message_log`) dan `None`. Tidak ada baris dan
  `raise_exception=True` -> `frappe.throw("Password not found for {doctype} {name} {fieldname}")` 417.
- `frappe.client.get_password(doctype: str, name: str | int, fieldname: str)` (356-364, `@frappe.whitelist()` tanpa
  batas method): `frappe.only_for("System Manager")` (bukan System Manager -> `PermissionError` 403 tanpa
  `_server_messages`), `frappe.get_lazy_doc(doctype, name)` (tidak ada -> `DoesNotExistError` 404 "<DocType> <name> not
  found"), lalu `.get_password(fieldname)` dengan `raise_exception=True`.

Bentuk respons oracle [O] (Administrator, sesi cookie): `{"message": "Rahasia#1"}` untuk KT Types `ktt-001`;
`{"message": "ktlimitedsec001"}` untuk `api_secret` user_limited; field `title` -> `{"message": "Types 001"}`
(nilai kolom); `ktt-002` (Password kosong), `password` User (hash `encrypted=0`, tidak dibaca), dan field tak ada
`nofield` -> 417 `ValidationError` "Password not found for ..."; dokumen tak ada -> 404 `DoesNotExistError`; token
user_limited -> 403 `{"exception": "frappe.exceptions.PermissionError", "exc_type": "PermissionError", "exc": ...}`.

### 2.3 Hash password login (`__Auth encrypted=0`, FR-AUTH-5 sudah M2)

- `passlibctx = CryptContext(schemes=["pbkdf2_sha256", "argon2"])`: hash baru `pbkdf2_sha256` 29000 putaran, salt 16
  byte (sudah `karat-auth/src/password.rs:hash_default`).
- `check_password(user, pwd, doctype="User", fieldname="password", delete_tracker_cache=True)` (100-130): baris
  `encrypted=0`; tidak ada atau tidak cocok -> `AuthenticationError("Incorrect User or Password")`; `user = result.name`
  (huruf sesuai DB); bila `delete_tracker_cache` -> `frappe.cache.hdel("login_failed_count", user)` (**hanya count,
  `login_failed_time` tidak dihapus**); `needs_update` -> `update_password`. `find_by_credentials` memanggilnya dengan
  `delete_tracker_cache=False`; `verify_password` dan `_get_user_for_update_password(old_password)` lewat
  `LoginManager.check_password` memakai bawaan `True`.
- `update_password(user, pwd, doctype, fieldname, logout_all_sessions=False)` (137-177): `INSERT ... VALUES (doctype,
  user, fieldname, hash, 0) ON DUPLICATE KEY UPDATE password=<hash>, encrypted=0`; `logout_all_sessions` ->
  `clear_sessions(user=user, keep_current=True, force=True)` (alasan Activity Log "Force Logged out by the user").
- `rename_password` (188-192) dipanggil `rename_doc` (bukan cakupan M5); `delete_all_passwords_for` dipanggil
  `delete_doc` (sudah di-port M3 di `karat-doc/src/delete.rs:delete_one`).

### 2.4 Kebijakan kekuatan password (zxcvbn)

System Settings oracle [O, `tabSingles`]: `enable_password_policy` = 1, `minimum_password_score` = 2,
`logout_on_password_reset` = 1, `password_reset_limit` = 3, `reset_password_link_expiry_duration` = 1200,
`force_user_to_reset_password` = 0.

- `test_password_strength(new_password, key=None, old_password=None, user_data=None)` (1186-1222,
  `@frappe.whitelist(allow_guest=True)`, GET/POST): `enable_password_policy` mati -> `{}`; `user_data` kosong ->
  `get_value("User", session.user, [first_name, middle_name, last_name, email, birth_date])`; `new_password` kosong ->
  `None` (body `{}`); selain itu hasil `zxcvbn` lengkap (`guesses` float, `guesses_log10`, `sequence`, `calc_time`
  timedelta, `crack_times_seconds`, `crack_times_display`, `score`) dengan `feedback` diganti `get_feedback` frappe dan
  `feedback.password_policy_validation_passed = score and score >= minimum_password_score`.
- Desk memanggilnya (POST) dari **setiap** Password control saat `keyup` (debounce 500 ms), termasuk dialog Change
  Password dan field Password DocType biasa seperti KT Types (`password.js` 3-6, 61-86); Desk hanya memakai `score`
  untuk indikator. Karat kini menjawab 501 (D-4 S-HTTP-02) [K], jadi mengetik di field Password mana pun di Desk Karat
  memunculkan dialog galat.
- Validasi server: `User.validate` -> `password_strength_test()` (912-923, dilewati `flags.ignore_password_policy` dan
  `frappe.in_test`) untuk `__new_password`; `update_password` dan `set_first_password` juga. Gagal ->
  `handle_password_test_fail(feedback)` (1584-1608): `frappe.throw(msg="<div>{warning}</div><ul><li>..</li></ul>",
  title="Password requirements not met")` 417.

### 2.5 Alur password di Desk dan API (dipakai acceptance 2)

Urutan Desk Administrator membuat user lalu memberi password (tanpa email, karena email M6) [S; GV]:

1. Form User baru: `send_welcome_email` default 1. Bila tetap dicentang, `on_update` -> `send_password_notification`
   -> `send_welcome_mail_to_user` -> `_reset_password()` (`db_set reset_password_key` hash sha256 dan
   `last_reset_password_key_generated_on`) lalu `frappe.sendmail` (Email Queue, M6) -> di Karat M5 D-4. E2E acceptance 2
   wajib menghapus centang "Send Welcome Email" (atau users.md memutuskan lain).
2. `new_password` dan section Change Password `hidden: 1` di v16: password diberi lewat tombol **Password > Change
   Password** (`user.js` 166-176, hanya bila `enabled` dan `has_perm("write")`) -> dialog Password control (setiap
   ketikan: POST `test_password_strength`) -> POST `frappe.core.doctype.user.user.change_password` `{user,
   new_password, logout_all_sessions: 1}` (1445-1451, `methods=["POST"]`): `get_doc("User", user)`,
   `check_permission("write")`, `new_password = ...`, `logout_all_sessions = ...`, `save()`.
3. `save()` User: `validate` memindah `new_password` ke `__new_password` dan mengosongkan kolom (1. tidak ada
   `__Auth` Fernet karena `ignore_save_passwords`), `password_strength_test` (zxcvbn, skor >= 2), `on_update` ->
   `send_password_notification` -> bukan `in_insert` -> `set_new_password` (407-443): `update_password(user, pwd,
   logout_all_sessions)` (hash pbkdf2 ke `__Auth`, `clear_sessions` user itu kecuali sesi saat ini), lalu bila yang
   mengubah bukan user itu sendiri `enqueue_create_notification` (Notification Log "Your password was changed by
   {fullname}", lewat job), lalu bila ada Email Account `default_outgoing=1, awaiting_password=0` `frappe.sendmail`
   (fixture: tidak ada) -> Desk `show_alert("Password changed")` dan `frm.reload_doc()`.
4. User baru login dengan password itu (FR-AUTH-1 sudah ada).

Endpoint password lain:

- `update_password(new_password, logout_all_sessions=0, key=None, old_password=None)` (1128-1183,
  `allow_guest=True, methods=["POST"]`): panjang > 512 -> 417 "Password size exceeded the maximum allowed size."; uji
  kekuatan (gagal 417); `_get_user_for_update_password`: `key` -> cari `reset_password_key = sha256(key)`; tidak ada ->
  respons 410 `{"message": "The reset password link has either been used before or is invalid"}`; kedaluwarsa (lebih
  dari `reset_password_link_expiry_duration` detik) -> 410 "The reset password link has been expired"; `old_password`
  -> `LoginManager.check_password` (salah: Activity Log "Incorrect password" Failed, commit, 401, cookie dibersihkan);
  tanpa keduanya -> `res["user"]` `KeyError` 500 (Error Log) [S]; sukses: `update_password` dengan
  `logout_all_sessions or logout_on_password_reset`, `reset_user_data` (simpan User `ignore_permissions`),
  `last_password_reset_date`, `reset_password_key = ""`, `login_as(user)` (sesi baru), kembalian path Desk/home. GET ->
  403 "Not permitted".
- `verify_password(password)` (1316-1318, POST): `LoginManager.check_password(session.user, password)` -> benar: 200
  `{}` dan `hdel login_failed_count[user]`; salah: `fail("Incorrect password")` (Activity Log, commit, 401,
  `clear_cookies`).
- `reset_password(user)` (1415-1442, Guest, POST, `@rate_limit(limit=get_password_reset_limit, seconds=3600)`;
  System Manager 1000 per jam, selain itu `password_reset_limit or 3`): user tidak ada/Administrator/nonaktif -> diam;
  user aktif -> `_reset_password(send_email=True)` (email, M6); galat apa pun ditelan (`log_error`); selalu msgprint
  "If this email is registered with us, we have sent password reset instructions to it. Please check your inbox."
  judul "Password Reset" (anti enumerasi).
- `generate_keys(user)` (1700-1717, POST): `only_for("System Manager")`, `api_secret = generate_hash(15)`, `api_key`
  bila kosong, `save()` (Fernet `api_secret`), kembalian `{api_key, api_secret}`.
- `set_first_password` (1391-1412): khusus user tanpa password (Frappe Cloud), `@rate_limit(5, 60)`.

### 2.6 Pembatasan percobaan login (FR-AUTH-7)

`LoginManager.authenticate(user, pwd)` (268-301), urutan persis:

1. `usr`/`pwd` dari cache 2FA atau `form_dict`; tidak lengkap -> `fail("Incomplete login details")`; `len(pwd) > 512`
   -> `fail("Password size exceeded the maximum allowed size")`. Keduanya **tidak** menyentuh tracker.
2. `user = User.find_by_credentials(user, pwd)` (password diverifikasi lebih dulu, `delete_tracker_cache=False`).
3. `ip_tracker = get_login_attempt_tracker(frappe.local.request_ip)` -> bisa melempar (IP terkunci) walau password
   benar.
4. User tidak ditemukan -> `ip_tracker.add_failure_attempt()`, `fail("Invalid login credentials", user=<teks mentah>)`.
5. `user_tracker = get_login_attempt_tracker(user.name)` -> bisa melempar (user terkunci) walau password benar dan
   walau user nonaktif.
6. Password salah -> `user_tracker.add_failure_attempt()`, `ip_tracker.add_failure_attempt()`, `fail("Invalid login
   credentials", user=user.name)`.
7. Bukan Administrator dan `enabled` = 0 -> kedua tracker `add_failure_attempt`, `fail("User disabled or missing")`.
8. Sukses -> `user_tracker.add_success_attempt()` hanya bila 2FA tidak berjalan; `ip_tracker.add_success_attempt()`
   selalu.

`get_login_attempt_tracker(key, raise_locked_exception=True)` (516-539): `sys_settings = frappe.get_doc("System
Settings")`; `track = allow_consecutive_login_attempts > 0`; bila `track`: `lock_interval = allow_login_after_fail`
detik, `max = allow_consecutive_login_attempts`; selain itu bawaan kelas (`max` 3, `lock_interval` 300) **dan tracker
tetap menulis** (`add_failure_attempt` memakai jendela 300 detik), hanya cek kunci yang dilewati. Terkunci ->
`frappe.throw(_("Your account has been locked and will resume after {0} seconds").format(allow_login_after_fail),
frappe.SecurityException)`.

`LoginAttemptTracker` (542-638), dua hash Redis per site: `<db_name>|login_failed_count` dan
`<db_name>|login_failed_time`, field = key (IP atau nama user), nilai pickle (count `int`, time `datetime` naif waktu
sistem dari `get_datetime()`), tanpa TTL:

- `add_failure_attempt`: baca time dan count; salah satu kosong -> `(now, 0)`; `time + lock_interval > now` -> `count
  += 1`, selain itu `(now, 1)`; tulis keduanya. Jadi `time` = kegagalan **pertama** di jendela, bukan yang terakhir.
  Baca-ubah-tulis tidak atomik (dua proses bisa menghitung satu).
- `add_success_attempt`: `hdel` count dan time.
- `is_user_allowed`: terkunci bila `time` ada, `time + lock_interval > now`, dan `count > max` (lebih dari, bukan sama
  dengan): dengan oracle (10, 60) percobaan ke-12 dalam 60 detik sejak kegagalan pertama yang ditolak.
- `hget`/`hset` lewat `RedisWrapper` dengan cache lokal per request; `request_ip` `None` -> `hget` `None`, `hset`
  no-op.

Respons terkunci [O, keluaran 3.3]: HTTP **500**, body `{"exc_type": "SecurityException", "_server_messages":
"[{\"message\": \"Your account has been locked and will resume after 60 seconds\", \"title\": \"Message\",
\"indicator\": \"red\", \"raise_exception\": 1, ...}]"}` (tanpa `message`, tanpa `exc` untuk Guest), tanpa
`Set-Cookie`, tanpa Activity Log (`fail` tidak dipanggil), counter tidak bertambah pada percobaan yang ditolak; tanpa
Error Log karena `skip_error_log` [S, tidak dihitung di probe]. Kegagalan biasa [O]: 401 `{"message": "Invalid login credentials", "exc_type":
"AuthenticationError"}`, Activity Log `Failed` (`ip_address` = IP request, owner Guest), tracker IP `(1, datetime)`.

IP request (`set_request_ip`): entri pertama `X-Forwarded-For`, lalu `Remote-Addr`, lalu `127.0.0.1`. Di oracle nginx
menimpa `X-Forwarded-For` dengan `$remote_addr` dan `set_real_ip_from 127.0.0.1` tidak berlaku untuk peer gateway,
sehingga **semua klien host terlihat sebagai `10.0.2.1`** [O: semua Activity Log login di oracle ber-`ip_address`
`10.0.2.1`; sudah dicatat M2 di `scenarios/auth/login_user_failures.yaml`]. Akibatnya tracker IP oracle dipakai
bersama semua agen dan CI: 11 kegagalan beruntun dari host dalam 60 detik mengunci login **semua** user termasuk
Administrator sampai 60 detik sejak kegagalan pertama; login sukses siapa pun sebelum itu mereset tracker IP (langkah
8). Tracker user `user_disabled` tidak pernah direset login sukses (user itu tidak bisa sukses), hanya oleh jendela 60
detik yang lewat.

### 2.7 Pembatas laju (`rate_limit` dan `conf.rate_limit`)

Dekorator `rate_limit(key=None, limit=5, seconds=86400, methods="ALL", ip_based=True, endpoint=None,
user_based=False)` (104-191):

1. `whitelist` membungkus wrapper `rate_limit` dengan `validate_argument_types` (`__init__.py` 469), jadi validasi tipe
   pydantic jalan **sebelum** counter, sedangkan argumen wajib yang hilang (`TypeError` CPython saat `fn(*args)`) jalan
   **sesudah** counter naik (dikonfirmasi oracle di M4 G2: `send_login_link` tanpa `email` 500 x5 lalu 429).
2. Tanpa `frappe.request` (job, console) atau method HTTP tidak di `methods` -> tanpa batas.
3. `identity`: `user_based` -> user sesi bila bukan Guest, selain itu IP; `key` -> `<identity>:<form_dict[key]>`; tanpa
   `user_based` -> `ip:form_dict[key]` atau `ip` atau nilai key; kosong -> `frappe.throw("Either key, IP flag, or User
   flag is required.")`.
4. `cache_key = make_key(f"rl:{counter}:{identity}") + f":{seconds}"`, `counter = endpoint or
   f"{fn.__module__}.{fn.__qualname__}"` (sama untuk v1 dan v2).
5. `SET cache_key 0 EX seconds NX`, `INCRBY cache_key 1`; nilai > `limit` (callable dievaluasi tiap request) ->
   `response_headers["Retry-After"] = str(max(ttl, 1))` lalu `frappe.throw("You hit the rate limit because of too many
   requests. Please try after sometime.", RateLimitExceededError)` 429. Counter tetap naik pada request yang ditolak.

Contoh oracle [O, 3.4]: `reset_password` Guest dari satu IP: 3 x 200 msgprint generik, lalu 429 dengan header
`Retry-After: 3600` dan body `{"exc_type": "RateLimitExceededError", "_server_messages": "[... You hit the rate limit
...]"}`; kunci `<db>|rl:frappe.core.doctype.user.user.reset_password:<ip>:3600` bernilai `5` ber-TTL 3600.

`frappe.rate_limiter.apply` (hook `before_request`, 15-19) hanya bila `conf.rate_limit = {"limit": L, "window": W}`
(oracle tidak punya): kunci `rate-limit-counter-<floor(now/W)>` menjumlah **mikrodetik durasi request** (`update` di
`after_request`), menolak bila jumlah > `L * 1e6` dengan `TooManyRequestsError` 429 (JSON lewat `report_error`, non-JSON
`Response("Too Many Requests", 429)`), header `X-RateLimit-Reset`, `X-RateLimit-Limit`, `X-RateLimit-Remaining`
(`round(remaining, -6)`), dan `Retry-After` bila ditolak [S].

### 2.8 Bug hapus dengan nama bukan teks (DEV-46)

`delete_doc(doctype, name)` (`model/delete_doc.py`): `isinstance(name, str | int)` -> `[name]` (`bool` adalah `int`);
per nama: `frappe.db.exists(doctype, name)` -> `get_value(..., order_by=None)` -> `WHERE name = <angka>`; MariaDB
membandingkan kolom teks dengan angka secara numerik, sehingga `0`/`False` cocok dengan **setiap nama yang tidak diawali
digit** (dan `"0..."`), `1`/`True` dengan nama berawalan `1` + bukan digit, dst. Baris pertama yang cocok (urutan PK)
dimuat `get_doc` dan **hanya baris itu** yang dicek izinnya (`check_permission_and_not_submitted`), `on_trash`, dan
`check_if_doc_is_linked`; lalu `delete_from_table(doctype, name=<angka asli>)` -> `DELETE FROM tab<dt> WHERE name = 0`
menghapus semua baris yang cocok beserta baris child (`parent = 0`), `remove_all(doctype, 0)` menghapus semua File
yang `attached_to_name` cocok (`ignore_permissions=True`, termasuk berkas disk), `delete_all_passwords_for(doctype, 0)`
menghapus baris `__Auth`-nya; hanya satu Deleted Document (dokumen pertama), jadi tidak bisa dipulihkan.

Bukti:

- [O, `bench console` baca saja, 3.5]: `frappe.qb.get_query("KT Simple", filters={"name": False}, delete=True)` ->
  `DELETE FROM \`tabKT Simple\` WHERE \`name\`=0`; `frappe.db.exists("KT Simple", 0)` dan `exists(..., False)` ->
  `kt-m2-001`; `select count(*) from tabKT Simple where name = 0` = 46 = seluruh tabel; `frappe.get_doc("KT Owned", 0)`
  memuat `kto-admin-1`. Pydantic `str | int` (`frappe.client.delete`): `True -> 1`, `False -> 0`, `1.0 -> 1`.
- [K, Karat meniru upstream sejak `ede91dd`]: `frappe.client.delete {"doctype": "KT Owned", "name": 0}` (JSON) sebagai
  token user_limited (role KT User, `delete` **`if_owner`**) sesudah user_limited membuat KT Owned `a-research-m5`
  (nama klien diterima untuk DocType hash; terurut sebelum `kto-*`): 200 `{}`, **ke-11 baris KT Owned terhapus**
  termasuk milik Administrator dan user_perm, Deleted Document hanya `a-research-m5`. Varian `{"doctype": "KT Simple",
  "name": false}` gagal karena baris pertama `kt-m2-001` ditautkan KT Parent (`LinkExistsError`, pesannya membocorkan
  nama dokumen yang cocok).
- Jalur masuk: `frappe.desk.reportview.delete_items` (item JSON apa pun; >10 item lewat job `delete_bulk`) dan
  `frappe.client.delete` (`name: str | int`, body JSON). REST `DELETE /api/resource|v2/document/<dt>/<name>` aman (nama
  dari path selalu teks). `savedocs`/`db_update` aman karena `name = cstr(d["name"])` (`document.py` 2932) [S, K:
  `savedocs` nama int 1 di Karat tidak mengubah baris `1-*`]. Varian sisa: `_save_passwords` dokumen lama ber-nama int
  dengan Password kosong menjalankan `remove_encrypted_password(doctype, <int>, field)` = `DELETE FROM __Auth WHERE
  name = <int>` [S, GV].
- Cakupan lebih luas dari laporan M4 (yang hanya menyebut item `true` di `delete_items`): nilai `0`/`false` adalah
  varian terparah (nama hash v16 = 3 karakter stempel waktu base32hex + 7 acak, karena trace id kosong tanpa
  `monitor`; karakter pertama berganti tiap sekitar 102 detik dan 22 dari 32 nilainya huruf `a`-`v`, jadi kira-kira dua
  pertiga nama hash bernilai numerik 0, ditambah semua nama Prompt/field yang tidak diawali digit; nama berawalan
  digit bisa bernilai eksponensial, mis. `4e6aie72j5` = 4000000), dan `frappe.client.delete` adalah jalur kedua. Fakta ini perlu
  masuk draf GHSA orchestrator (di luar repo).

### 2.9 Sesi aktif dan `clear_session` (K-G2-8, sisi keamanan)

`User.active_sessions` (160-195) hanya terisi bila dokumen User = user sesi ("sec: only allow users to see their
sessions"); baris: `name` = hash sid tersimpan (bukan sid mentah, jadi bukan kredensial), `id` = 4 karakter pertama +
10 bintang, `ip_address`, `last_updated`, `is_current` (dibanding `hash_sid(session.sid)`), `session_created`,
`user_agent`. `clear_session(sid_hash)` (1773-1787, `@rate_limit(10, 3600, methods="POST")`): hanya sesi milik user
sesi (`user = session.user AND sid = sid_hash`), `delete_session(..., reason="Force Logged out by the user")`,
`frappe.toast("Successfully signed out")` [S]. Port utuhnya milik users.md; dokumen ini hanya mensyaratkan dekorator
`rate_limit` dan uji bahwa user lain tidak bisa membaca atau menghapus sesi.

## 3. Contoh request/response nyata dari oracle

Semua di bawah dijalankan dengan `oracle_lock_shared`. Cookie, CSRF, dan `__frappe_exc_id` disamarkan.

### 3.1 HTTP baca saja (skrip probe sementara di scratch agen, 13 Des 2026 sekitar 22.00 WIB)

```text
# Administrator (sesi cookie)
GET /api/method/frappe.client.get_password?doctype=KT%20Types&name=ktt-001&fieldname=password
[200] {"message": "Rahasia#1"}
GET ...get_password?doctype=KT%20Types&name=ktt-002&fieldname=password
[417] {"exception": "frappe.exceptions.ValidationError: Password not found for KT Types ktt-002 password",
       "exc_type": "ValidationError", "exc": "<traceback>", "_server_messages": "[\"{\\\"message\\\":\\\"Password not
       found for KT Types ktt-002 password\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":
       \\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<id>\\\"}\"]"}
GET ...get_password?doctype=KT%20Types&name=ktt-nope&fieldname=password
[404] {"exc_type": "DoesNotExistError", "_server_messages": "[... KT Types ktt-nope not found ...]"}
GET ...get_password?doctype=User&name=user_limited@example.com&fieldname=api_secret
[200] {"message": "ktlimitedsec001"}
GET ...get_password?doctype=User&name=user_limited@example.com&fieldname=password
[417] ... "Password not found for User user_limited@example.com password"
GET ...get_password?doctype=KT%20Types&name=ktt-001&fieldname=title
[200] {"message": "Types 001"}
GET ...get_password?doctype=KT%20Types&name=ktt-001&fieldname=nofield
[417] ... "Password not found for KT Types ktt-001 nofield"
# token user_limited
GET ...get_password?doctype=KT%20Types&name=ktt-001&fieldname=password
[403] {"exception": "frappe.exceptions.PermissionError", "exc_type": "PermissionError", "exc": "<traceback>"}
GET /api/method/frappe.client.get_value?doctype=KT%20Types&filters=ktt-001&fieldname=password
[200] {"message": {"password": "*********"}}
```

### 3.2 Kekuatan password dan `update_password` tanpa tulisan (Guest)

```text
POST /api/method/frappe.core.doctype.user.user.test_password_strength  new_password=admin
[200] {"message": {"guesses": 716.0, "guesses_log10": 2.8549130223078554, "sequence": [{"pattern": "dictionary",
  "i": 0, "j": 4, "token": "admin", "matched_word": "admin", "rank": 715, "dictionary_name": "passwords",
  "reversed": false, "l33t": false, "base_guesses": 715, "uppercase_variations": 1, "l33t_variations": 1,
  "guesses": 715, "guesses_log10": 2.85430604180108}], "calc_time": "<timedelta>", "crack_times_seconds":
  {"online_throttling_100_per_hour": 25776.0, "online_no_throttling_10_per_second": 71.6,
  "offline_slow_hashing_1e4_per_second": 0.0716, "offline_fast_hashing_1e10_per_second": 7.16e-08},
  "crack_times_display": {"online_throttling_100_per_hour": "7 hours", "online_no_throttling_10_per_second":
  "1 minute", "offline_slow_hashing_1e4_per_second": "less than a second", "offline_fast_hashing_1e10_per_second":
  "less than a second"}, "score": 0, "feedback": {"warning": "This is a very common password.", "suggestions": [],
  "password_policy_validation_passed": false}}}
POST ...test_password_strength  new_password=correct horse battery staple 9
[200] {"message": {"guesses": 1.283811813712e+23, ... "sequence": [dictionary "correct" (us_tv_and_film, rank 1140),
  bruteforce " horse ", dictionary "battery" (english_wikipedia), bruteforce " ", dictionary "staple", bruteforce
  " 9"], ...}}   # catatan: float Python repr `1.283811813712e+23`
POST ...test_password_strength  new_password=
[200] {}
POST ...update_password  new_password=admin
[417] {"exc_type": "ValidationError", "_server_messages": "[\"{\\\"message\\\":\\\"<div>This is a very common
  password.</div>\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Password requirements not met\\\",\\\"indicator\\\":
  \\\"red\\\",\\\"raise_exception\\\":1,...}\"]"}
POST ...update_password  new_password=correct horse battery staple 9, key=research-m5-invalid-key
[410] {"message": "The reset password link has either been used before or is invalid"}
POST ...update_password  new_password=<513 x a>
[417] ... "Password size exceeded the maximum allowed size."
GET  ...update_password?new_password=x
[403] {"exc_type": "PermissionError", "_server_messages": "[... Not permitted ...]"}
```

Tidak dijalankan di oracle (menulis Error Log): `update_password` kuat tanpa `key`/`old_password` (`KeyError` 500).

### 3.3 Penguncian login (`bench console`, `werkzeug.test.Client(frappe.app.application)` in-process)

Request in-process tidak lewat nginx, jadi `X-Forwarded-For` dipercaya dan setiap kasus memakai IP palsu sendiri
(203.0.113.77-79, TEST-NET-3), sehingga tracker IP bersama `10.0.2.1` tidak tersentuh. Kunci user hanya untuk
`user_disabled` (diizinkan tugas); keadaan sebelum (`None`) dipulihkan; Activity Log uji dihapus. Skrip dan keluaran ada di scratch
agen (tidak disimpan di repo):

```text
BEFORE {'203.0.113.77': (None, None), '203.0.113.78': (None, None), '203.0.113.79': (None, None),
        'user_disabled@example.com': (None, None), 'Administrator': (None, None)}
ALLOWED 10 0 True            # count 10, kegagalan pertama 0 detik lalu: boleh (max 10)
ALLOWED 11 0 False           # count 11 > 10: terkunci
ALLOWED 11 59 False
ALLOWED 11 61 True           # jendela 60 detik sejak kegagalan PERTAMA lewat
RESET_WINDOW 1 True          # add_failure_attempt sesudah jendela: count kembali 1, time = sekarang
AFTER_SUCCESS None None      # add_success_attempt menghapus kedua field
RAW b'_3e181f3821d6dfc2|login_failed_count'
# IP 203.0.113.77 di-seed count 11, login Administrator password BENAR
LOCK_IP 500 [] {"exc_type":"SecurityException","_server_messages":"[\"{\\\"message\\\":\\\"Your account has been
  locked and will resume after 60 seconds\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":
  \\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<id>\\\"}\"]"}
AFTER_LOCK_IP {'203.0.113.77': (11, datetime(...)), 'Administrator': (None, None)}   # tidak bertambah
# user_disabled di-seed count 11, password BENAR, dari IP bersih 203.0.113.78
LOCK_USER 500 [] {"exc_type":"SecurityException", ... "Your account has been locked and will resume after 60 seconds" ...}
AFTER_LOCK_USER {'user_disabled@example.com': (11, datetime(...)), '203.0.113.78': (None, None)}
# user tidak dikenal dari IP 203.0.113.79
FAIL1 401 [] {"message":"Invalid login credentials","exc_type":"AuthenticationError"}
AFTER_FAIL1 {'203.0.113.79': (1, datetime.datetime(2026, 12, 13, 22, 8, 42, 275138))} datetime
ACTLOG [{'name': '4e6aie72j5', 'subject': 'Invalid login credentials', 'user': 'research-m5-nobody@example.com',
  'full_name': 'research-m5-nobody@example.com', 'status': 'Failed', 'operation': 'Login', 'owner': 'Guest',
  'ip_address': '203.0.113.79'}]
FINAL {... semua (None, None)}   ACTLOG_LEFT ((0,),)
```

Kunci user dicek walau IP bersih, password benar, dan user nonaktif; IP terkunci menolak Administrator berpassword
benar; percobaan yang ditolak tidak menambah count dan tidak menulis Activity Log.

### 3.4 Dekorator `rate_limit` (`reset_password`, IP palsu 203.0.113.80, `rl.py`)

```text
KEY b'_3e181f3821d6dfc2|rl:frappe.core.doctype.user.user.reset_password:203.0.113.80:3600' BEFORE None
RL 1 200 {'Content-Type': 'application/json'} {"_server_messages":"[\"{\\\"message\\\":\\\"If this email is
  registered with us, we have sent password reset instructions to it. Please check your inbox.\\\",
  \\\"as_table\\\":false,\\\"title\\\":\\\"Password Reset\\\"}\"]"}
RL 2 200 (sama)   RL 3 200 (sama)
RL 4 429 {'Content-Type': 'application/json', 'Retry-After': '3600'} {"exc_type":"RateLimitExceededError",
  "_server_messages":"[\"{\\\"message\\\":\\\"You hit the rate limit because of too many requests. Please try after
  sometime.\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",
  \\\"raise_exception\\\":1,...}\"]"}
RL 5 429 (sama)
AFTER b'5' 3600       # counter naik juga pada request yang ditolak
FINAL None            # kunci dihapus sesudah probe
ERRLOG ((0,),)        # tidak ada Error Log baru
```

### 3.5 Perbandingan nama bukan teks (`ro1.py`, baca saja, diakhiri `frappe.db.rollback()`)

```text
PYD True -> 1 int   PYD False -> 0 int   PYD 0 -> 0 int   PYD 1 -> 1 int   PYD '1' -> '1' str   PYD 1.0 -> 1 int
SQL1 SELECT `name` FROM `tabKT Simple` WHERE `name`=0
SQL2 DELETE FROM `tabKT Simple` WHERE `name`=0          # filters {"name": False}
SQL3 DELETE FROM `tabKT Simple` WHERE `name`=1          # filters {"name": True}
EXISTS0 kt-m2-001 EXISTSF kt-m2-001 EXISTST None
CNT0 ((46,),) CNTALL ((46,),)      # name = 0 mencocokkan seluruh tabel KT Simple
CNT1 ((0,),)
GETDOC0 kto-admin-1 Administrator  # frappe.get_doc("KT Owned", 0)
SEC None RLE 429                    # SecurityException tanpa http_status_code; RateLimitExceededError 429
AUTH_ROWS (('KT Types', 'password', 1, 6), ('User', 'api_secret', 1, 3), ('User', 'password', 0, 7))
```

### 3.6 Karat sekarang (Karat pribadi `karat_m5r5`)

```text
# 12 login gagal user_limited lalu login benar: tidak pernah terkunci (S-AUTH-03 diam), Redis tanpa kunci login_*
1:401 2:401 ... 12:401
{"message":"Logged In","home_page":"desk","full_name":"User Terbatas"} [200]
# probe 3.1/3.2 terhadap Karat: get_password, test_password_strength, update_password -> 501 NotImplementedError
# "Karat M1: method ..." (S-HTTP-02); GET update_password -> 403 sama dengan oracle
# DEV-46 (lihat 2.8): client.delete KT Owned name=0 sebagai user_limited menghapus 11 baris
```

## 4. Keadaan Karat sekarang

| Area | Keadaan | Lokasi |
| --- | --- | --- |
| Fernet dekripsi | Nyata sejak M2 (`api_secret` token/Basic), bentuk galat `InvalidToken`/`ValueError` dipisah | `crates/karat-auth/src/crypto.rs:fernet_decrypt`, `get_decrypted_password` (hanya varian `raise_exception=False`) |
| Fernet enkripsi saat simpan | Nyata sejak M3 S10 (E-14, M3-D17): induk dan child, dummy `*`, nilai kosong menghapus `__Auth`, 1406 -> pesan "too long", `TypeError` nilai bukan str, baris child asing tidak menulis `__Auth` (DEV-25) | `crates/karat-doc/src/validate.rs:save_passwords_doc`, `encrypt`; `crates/karat-auth/src/crypto.rs:fernet_encrypt` |
| `flags.ignore_save_passwords` | **Belum ada** (E-14; syarat promosi controller User) | `crates/karat-doc/src/flags.rs:DocFlags` |
| `encryption_key` tidak ada | DEV-21: dekripsi = key salah, enkripsi `Exception` 500, config tidak pernah ditulis | `validate.rs:encrypt`, `crypto.rs:get_decrypted_password` |
| Hash login | Nyata (M2): `verify`, `hash_default`, `needs_update`, `check_password` (tanpa `delete_tracker_cache`), `update_password(hash)` | `crates/karat-auth/src/password.rs`, `crates/karat-auth/src/user.rs:check_password`, `update_password` |
| `clear_sessions` | Nyata (M2/M3) | `crates/karat-auth/src/session.rs:clear_sessions` |
| `frappe.client.get_password`, `user.test_password_strength`, `update_password`, `change_password`, `verify_password`, `generate_keys`, `reset_password`, `clear_session`, `set_first_password` | Tidak terdaftar: 501 D-4 lewat S-HTTP-02 [K] | `crates/karat-http/src/pymodule.rs` (S-HTTP-02) |
| LoginAttemptTracker | Tidak ada, diam: **S-AUTH-03** ("Dihapus di" M5) [K: 12 gagal lalu sukses] | `crates/karat-auth/src/login.rs:authenticate` (komentar `STUB S-AUTH-03`) |
| `conf.rate_limit` | D-4 bila truthy: bagian **S-HTTP-13** (`rate_limit` berjangkar M5; tiga key lain pengecualian biaya M7) | `crates/karat-http/src/pipeline.rs:before_request`, `crates/karat-http/src/response.rs:213` |
| Dekorator `@rate_limit` | Tidak ada; `send_login_link` POST dijawab D-4 di kedua cabang: **S-AUTH-15** ("Dihapus di" M5, M6) | `crates/karat-auth/src/login.rs:send_login_link` |
| `ExcType` | `SecurityException` (tanpa status -> 500), `RateLimitExceededError` 429, `TooManyRequestsError` 429 sudah ada | `crates/karat-core/src/error.rs` 59, 72, 83, 105 |
| Error Log untuk 5xx | Tidak ditulis: **S-HTTP-12** (M5, milik riset Error Log/jobs); bila di-port wajib menghormati `skip_error_log` (`SecurityException`, `AuthenticationError`) | `crates/karat-http/src/pipeline.rs:handle_exception` |
| Hapus nama bukan teks | **Meniru bug** (bukan stub, bukan DEV): `delete_name` mengikat `bool` sebagai int, int diikat apa adanya | `crates/karat-doc/src/delete.rs:delete_name`, `delete_doc_json`, `delete_one`; skenario `scenarios/write/bulk/delete_items_bool_name.yaml` (reset) |
| `remove_encrypted_password` nama int | Meniru (mengikat `Value::Int`) | `validate.rs:save_passwords_doc` |
| Controller User | `Unported` (registri ADR 0004) | `crates/karat-doc/src/controller.rs` |

Baris `docs/stubs.md` di area ini: S-AUTH-03 (diam, M5), S-AUTH-15 (D-4, M5+M6), S-HTTP-13 (D-4, bagian `rate_limit`
M5), S-AUTH-13 (D-4, M6: `force_user_to_reset_password` yang terpicu), S-HTTP-12 (diam, M5, bukan topik ini),
S-AUTH-10 (diam, M5, scheduler `clear_expired_sessions`, milik riset jobs). Yang salah atau meleset sekarang:
dialog galat 501 di Desk saat mengetik di Password control mana pun (S-HTTP-02, belum pernah diuji E2E), dan DEV-46
(Karat meniru penghapusan massal).

## 5. Kebutuhan M5

### 5.1 Wajib nyata

| # | Butir | Acuan | Catatan |
| --- | --- | --- | --- |
| W1 | **DEV-46** fail-safe hapus nama bukan teks, tahap pertama M5 | Gate 2 butir 10, K-GATE2-10 | Lihat 7.1. Satu fungsi bersama (`karat-doc/src/delete.rs:delete_one`) menutup `delete_items` (langsung dan job `delete_bulk`) **dan** `frappe.client.delete` |
| W2 | `LoginAttemptTracker` per IP dan per user, `get_login_attempt_tracker`, urutan `authenticate` persis 2.6, `SecurityException` 500 | FR-AUTH-7 `SPEC.md:330`; S-AUTH-03 | Menghapus S-AUTH-03 |
| W3 | Dekorator `rate_limit` di registri method (identity, `methods`, limit callable, `Retry-After`, urutan validasi tipe -> counter -> argumen hilang) | FR-AUTH-7 (jangkar S-AUTH-15 dan S-HTTP-13) | Dipakai `send_login_link` (counter + cabang `login_with_email_link` = 0 dan argumen hilang), `reset_password`, `clear_session` (K-G2-8), `set_first_password` |
| W4 | `conf.rate_limit` (`RateLimiter` `apply`/`update`/`headers`/`respond`) | jangkar S-HTTP-13 bagian `rate_limit` = M5 (`SPEC.md:330`); aturan 6 registri | Kecil (sekitar 150 baris); alternatifnya jangkar ulang M7 sebagai pengecualian biaya bernama baru (butuh persetujuan user). Tidak bisa di-difftest (oracle tanpa `conf.rate_limit`, config oracle dilarang diubah): uji unit dari source |
| W5 | `flags.ignore_save_passwords` (`True` dan list) di `save_passwords_doc` | E-14, ADR 0004 syarat promosi User | Tanpa ini `new_password` User akan ter-Fernet ke `__Auth` |
| W6 | `frappe.client.get_password`, `Document::get_password`, `get_decrypted_password(raise_exception=True)` | FR-AUTH-6 "dekripsi" `SPEC.md:329` | Bentuk 2.2/3.1 |
| W7 | `test_password_strength` dengan port zxcvbn 4.5.0 + `get_feedback` frappe + `handle_password_test_fail` | Acceptance 2 (User save dengan `enable_password_policy` = 1 di oracle), FR-DESK-9 | Tanpa ini setiap Password control di Desk memunculkan dialog 501 dan User save dengan password tidak bisa menyamai oracle |
| W8 | Primitif password untuk controller User (bersama users.md): `update_password(user, pwd, logout_all_sessions)` (hash + `clear_sessions` force), `check_password(..., delete_tracker_cache)`, `change_password`, `update_password` (endpoint, cabang `key` dan `old_password`; cabang tanpa keduanya `KeyError` 500), `verify_password`, `generate_keys` | Acceptance 2, FR-DESK-9, controller User `SPEC.md:411` | Pesan, status, dan efek samping 2.5. Notification Log "Your password was changed by" lewat job: milik riset jobs/timeline |
| W9 | `reset_password` dengan rate limit; cabang user tidak ada/Administrator/nonaktif nyata, cabang user aktif (email) D-4 | FR-AUTH-7 (rate limit), tombol Reset Password Desk | Email M6 (`SPEC.md:370`, `:412`) |
| W10 | Uji bahwa `active_sessions`/`clear_session` hanya untuk sesi milik user sesi | K-G2-8 (Gate 2 butir 9) | Port milik users.md; auth menyediakan W3 |

### 5.2 Boleh ditunda

| Butir | Milestone dan jangkar | Alasan |
| --- | --- | --- |
| Membangkitkan dan menulis `encryption_key` saat tidak ada (DEV-21 tetap) | M6, `karat new-site` FR-CLI-2 `SPEC.md:389` menulis key saat site dibuat | Sampai M5 site dibuat oracle (`SPEC.md:133`); site fixture dan site restore membawa key. Port penulis config lazy upstream punya balapan antarproses |
| Email: `_reset_password(send_email=True)`, welcome mail, `set_new_password` sendmail, `force_user_to_reset_password` yang terpicu, `send_login_link` cabang aktif, `login_via_key` | M6, FR-JOB-4 `SPEC.md:370`, `:412` | S-AUTH-13 diperluas (lihat 5.3) |
| Halaman `/update-password` (www) | M6 (dicapai lewat tautan email reset) | Tetap S-WWW-12 |
| 2FA (`should_run_2fa` lalu `add_success_attempt` user dilewati) | M7, `SPEC.md:81` | S-AUTH-11 tetap |
| `rename_password` | M7 rename dokumen `SPEC.md:579`, `:82` | Tidak ada rename di M5 |
| Uji penguncian IP di difftest oracle | Tidak dijadwalkan | Mengunci semua login host 60 detik (2.6); cukup bukti 3.3 dan uji integrasi Karat |

### 5.3 Baris stub

- **S-AUTH-03**: dihapus (W2).
- **S-AUTH-15**: dipecah. Bagian rate limit (counter `@rate_limit`, argumen hilang 500 lalu 429, cabang
  `login_with_email_link` = 0 `return None`) di-port M5; sisa baris = cabang aktif saja (upstream `frappe.enqueue(
  _send_login_link, queue="short")` lalu 200; job itu yang membuat kunci login dan `frappe.sendmail`), tetap D-4 di
  request (bukan di job, supaya tidak ada job gagal diam-diam sesudah 200), "Dihapus di" M6.
- **S-HTTP-13**: `rate_limit` keluar dari daftar key D-4 bila W4 dikerjakan; baris tetap untuk `monitor`,
  `enable_frappe_logger`, `read_from_replica` (pengecualian biaya M7 yang sudah disetujui). Bila W4 ditunda: jangkar
  ulang ke M7 dan pengecualian biaya bernama baru (keputusan user).
- **S-AUTH-13**: diperluas (bukan baris baru) dengan `reset_password` cabang user aktif, `send_welcome_mail_to_user`,
  dan sendmail `set_new_password` bila ada Email Account keluar; "Dihapus di" tetap M6.
- Tidak ada baris baru untuk zxcvbn bila port penuh (W7). Bila parity tidak tercapai untuk sebagian masukan, jangan
  stub diam: hasil yang berbeda harus D-4 atau DEV ber-uji.
- DEV baru/berubah: DEV-46 (baris `docs/deviations.md`, penanda di skenario). DEV-21 tetap.

### 5.4 Kebutuhan fixture v5

1. User `user_lockout@example.com` (KT User, aktif, password `Karat#Test1`, tanpa API key), hanya dipakai skenario
   `isolation: reset`: target penguncian dan `change_password`, supaya `user_nosettings` tetap untuk Notification
   Settings dan `user_disabled` tidak dikunci di oracle hidup.
2. Dokumen KT Types `kt5-badtoken` dengan `password` = `*****` dan baris `__Auth` yang dienkripsi key Fernet lain:
   jalur `InvalidToken` `get_password` (417, pesan panjang) dibaca tanpa tulisan.
3. Tidak mengubah System Settings (10/60, kebijakan password aktif, skor minimum 2) dan tidak menambah Email Account
   keluar (jalur sendmail tetap mati).

### 5.5 Kebutuhan harness

1. `isolation: reset` sudah `FLUSHALL` Redis cache oracle dan menghapus `<db>|*` Karat, jadi tracker login dan counter
   `rl:*` mulai bersih; semua skenario penguncian dan rate limit wajib `reset` (tracker IP dan kuota `reset_password`
   oracle dipakai bersama semua agen karena IP `10.0.2.1`).
2. Pembanding header bertoleransi: `Retry-After` 3600 vs 3599 (detik bergeser) lewat `volatile` atau regex.
3. `volatile`: `calc_time` zxcvbn, hash `__Auth` `encrypted=0` (cek pola `^\$pbkdf2-sha256\$29000\$`), `api_key` dan
   `api_secret` hasil `generate_keys` (capture lalu dipakai ulang per sisi).
4. Mode property baru `karat-difftest --property-password N [--seed HEX]`: korpus password terbangkitkan (kamus, l33t,
   tanggal, keyboard, ulang, urutan, unicode, panjang > 128) ke `test_password_strength` sebagai Guest dan dua user
   (beda `user_inputs`), bandingkan seluruh body kecuali `calc_time`. Baca saja, aman di oracle hidup dengan kunci
   bersama.
5. Uji dua proses (8021/8023): tracker berbagi Redis Karat; satu skenario Karat-saja atau uji integrasi yang memecah
   kegagalan ke dua proses lalu memastikan percobaan ke-12 di proses lain terkunci.
6. Tidak perlu isolasi DDL untuk topik ini.

## 6. Jebakan, kasus tepi, bug upstream

1. **Tracker IP bersama di oracle** (`10.0.2.1`): skenario yang menggagalkan lebih dari 10 login beruntun dalam 60 detik
   di oracle hidup mengunci semua agen, termasuk Administrator (IP dicek sebelum sukses). Login sukses siapa pun
   mereset tracker IP. Skenario penguncian harus menyelipkan login sukses Administrator sebelum count IP melewati 10.
2. **`user_disabled` tidak pernah direset** login sukses. Sesudah W2, skenario bersama yang memakai login
   `user_disabled` tetap dibatasi dua kegagalan per run (sudah begitu sejak M2); oracle bisa lebih dulu terkunci karena
   agen lain, Karat tidak (Karat hanya menghitung request run-nya sendiri).
3. Tracker tetap menulis saat `allow_consecutive_login_attempts` = 0, dengan jendela bawaan 300 detik; bila pengaturan
   dinyalakan lagi, count lama di jendela ikut dihitung.
4. Ambang `count > max` (bukan `>=`), `time` = kegagalan pertama, percobaan yang ditolak tidak menambah count, dan
   kunci tidak bisa dibuka login sukses (kunci dicek dulu). Password tetap diverifikasi sebelum cek kunci; respons
   sama untuk password benar dan salah, jadi tidak ada oracle kebenaran password.
5. `check_password(delete_tracker_cache=True)` (`verify_password`, `old_password`) hanya menghapus count; efeknya sama
   dengan reset karena `add_failure_attempt` mulai dari `(now, 0)` bila salah satu kosong.
6. `SecurityException` tanpa `http_status_code` -> 500; `skip_error_log` -> tanpa Error Log. Saat S-HTTP-12 di-port
   (riset Error Log), Karat wajib menghormati `skip_error_log` untuk `SecurityException` dan `AuthenticationError`.
   `on_error` Karat hanya membersihkan cookie untuk `AuthenticationError` (sudah benar).
7. IP request Karat bergantung lapisan `karat_http::nginx` (percaya `X-Forwarded-For` hanya dari peer 127.0.0.1,
   temuan SEC-3); deployment di balik proxy lain harus memetakan IP klien dengan benar, karena kunci tracker per IP.
8. **`rate_limit`**: counter naik juga pada request yang ditolak dan pada `TypeError` argumen hilang, tetapi tidak pada
   galat validasi tipe pydantic. Identity IP berarti kuota `reset_password` Guest (3 per jam) di oracle dipakai bersama
   semua agen. `get_password_reset_limit` callable: System Manager 1000, selain itu 3, tetapi kuncinya (IP) sama,
   jadi Administrator masih lolos sesudah Guest habis. `Retry-After` lewat `frappe.local.response_headers`.
9. `rate_limit` menyimpan angka mentah (`SET NX EX`, `INCRBY`, `TTL`); `SiteCache` Karat sekarang hanya JSON dan
   tidak punya ketiga perintah itu. Galat koneksi Redis di jalur ini **tidak** ditelan upstream (bukan perintah yang
   dibungkus `suppress`), jadi 500.
10. `Document.get_password` mengembalikan nilai field apa pun yang truthy dan bukan dummy (bukan hanya Password); nilai
    truthy bukan str -> `TypeError` 500 dari `set(pwd)`. `frappe.client.get_password` dengan nama int pada DocType
    ber-`name` teks memuat baris pertama yang cocok secara numerik (hanya System Manager, ditiru).
11. `is_dummy_password`: `"".join(set(pwd)) == "*"`; `"*a*"` bukan dummy; `""` falsy lebih dulu.
12. `update_password` tanpa `key` dan `old_password` -> `KeyError: 'user'` 500 (ditiru; jangan diuji di oracle hidup
    karena menulis Error Log). `verify_password` salah membersihkan cookie klien tetapi sesi server tetap.
13. **zxcvbn**: (a) pola ulang memakai backreference `(.+)\1+` dan `(.+?)\1+` yang tidak didukung crate `regex`, jadi
    harus ditulis manual dengan semantik `re.search` CPython (greedy: panjang dasar terbesar dulu; lazy: terkecil);
    (b) zxcvbn-python 4.5.0 memakai konstanta `REFERENCE_YEAR = 2017`, `DATE_MIN_YEAR = 1000`, `DATE_MAX_YEAR = 2050`
    (bukan tahun berjalan seperti zxcvbn JS asli), jadi crate Rust yang memakai tahun berjalan akan beda skor
    untuk tanggal dan tahun; (c) `user_inputs` `None` menjadi `"none"`, tanggal lahir menjadi teks ISO; Guest memberi
    `("Guest", None, None, <email>, None)`; (d) `max_length` 128 dan pemotongan 128 karakter oleh frappe; (e)
    `guesses` float vs int per level dan repr float Python (`1.283811813712e+23`, `7.16e-08`) di JSON; (f)
    `ranked_dictionaries['user_inputs']` global modul (balapan antar-thread di oracle, tidak ditiru); (g) teks umpan
    balik lewat `_()`/`_lt` (bahasa Inggris sampai M7, S-MISC-05).
14. **DEV-46 tidak boleh menolak semua int**: Desk mengirim nama int untuk DocType autoincrement (`reportview.get` KT
    AutoInc mengembalikan `[[2],[1]]` [K]), jadi `delete_items "[2,1]"` sah. Int dan bool pada kolom `name` bigint
    cocok persis (paling banyak satu baris) dan tetap ditiru.
15. **Pola DEV-46 di jalur M5 lain** [S, GV]: `frappe.desk.form.assign_to.remove(doctype, name: str | int, assign_to)`
    dan `remove_multiple` -> `set_status`: izin dicek pada dokumen pertama yang cocok secara numerik, lalu ToDo pertama
    dengan `reference_name = <int>` (bisa milik dokumen lain yang tidak boleh diakses) di-Cancel, dan
    `frappe.db.set_value(doctype, <int>, "assigned_to", None)` meng-UPDATE semua baris yang cocok bila field
    `assigned_to` ada. `remove_encrypted_password` dengan nama int (2.8). Riset timeline/ToDo dan tahap DEV-46 perlu
    menyapu jalur yang mengikat nama klien bertipe int ke kolom teks.
16. `encryption_key` oracle dan Karat sama (fixture `a2FyYXQt...`); restore silang acceptance 5 hanya bisa
    mendekripsi `__Auth` karena itu. `bench restore` tidak memulihkan key; `karat restore` juga tidak boleh
    membangkitkan key baru (riset backup).
17. Desk memanggil `test_password_strength` untuk setiap Password control (termasuk KT Types), jadi uji E2E apa pun
    yang mengetik di field Password butuh W7 lebih dulu.

Keamanan yang menyentuh topik ini dan usulan sikapnya:

| Perilaku upstream | Usulan | Preseden |
| --- | --- | --- |
| Hapus massal lewat nama bukan teks (`delete_items`, `frappe.client.delete`) | **DEV-46**, perlakukan sebagai dokumen tidak ada (7.1) | Gate 2 butir 10; DEV-25 (baris asing diperlakukan seperti nama tidak ada) |
| `remove_encrypted_password` nama int | Masuk DEV-46: ikat `cstr(name)` (bentuk yang sama dengan INSERT) bila kolom `name` teks | DEV-46 |
| `assign_to.remove`/`set_status` nama int | Usul masuk DEV-46 (keputusan ORCH, karena memperluas cakupan Gate 2) | DEV-42, DEV-45 (fail-safe keamanan) |
| Tracker IP bersama, kunci tidak terbuka oleh sukses, pesan "account locked" juga untuk IP | Tiru | perilaku fungsional, bukan celah |
| `get_password` membaca field non-Password | Tiru (hanya System Manager) | - |
| `verify_password` salah membersihkan cookie | Tiru | - |
| `encryption_key` dibangkitkan lazy dan berbalapan | Tidak ditiru (DEV-21 tetap) | DEV-21 |

## 7. Usulan desain Rust, difftest, E2E, unit test

### 7.1 DEV-46 (tahap pertama M5)

Bentuk yang diusulkan: **nama bukan str untuk DocType ber-`name` teks diperlakukan sebagai dokumen yang tidak ada,
tanpa query** (bukan galat baru). Alasan: respons identik dengan oracle di semua kasus yang tidak cocok numerik (langkah
1 dan 5 `write/bulk/delete_items_bool_name` tetap tanpa `deviation`), beda hanya muncul tepat saat upstream menghapus
massal, dan sejalan dengan preseden DEV-25 ("sama seperti baris ber-`name` yang tidak ada di DB"). Alternatif "tolak
dengan galat" (mis. `ValidationError` "Document name must be a string") membuat setiap item bukan str menjadi
`undeleted` + "Bulk Operation Failed", berbeda dari oracle juga di kasus yang tidak berbahaya.

```rust
// crates/karat-doc/src/delete.rs
/// DEV-46: hanya nama yang dibandingkan persis oleh MariaDB yang boleh sampai ke query hapus.
fn name_comparable(meta: &DocMeta, name: &Value) -> bool {
    match name {
        Value::Str(_) => true,
        // Kolom `name` bigint (autoincrement): int dan bool (`delete_name`) cocok persis, maksimal satu baris.
        Value::Int(_) => crate::naming::is_autoincremented(meta),
        _ => false,
    }
}
```

- Dipanggil di `delete_doc` per nama sesudah `get_meta`/cek virtual dan **sebelum** `exists`: tidak sebanding ->
  `tracing::warn!(doctype, name = ?name, "DEV-46: nama bukan str diabaikan")`, lalu `opts.ignore_missing` ? `Ok(Deleted::
  Missing)` : `DoesNotExistError` tanpa pesan (`with_doctype`), sama dengan cabang "already deleted" upstream.
- Menutup `delete_items` (langsung dan job `delete_bulk` lewat `delete_bulk_items` -> `delete_doc_json` -> `delete_doc`)
  dan `frappe.client.delete` (`client_write.rs:delete_doc` -> `delete::delete_doc` dengan `ignore_missing=false`), juga
  elemen list/dict `delete_doc_json`. Float tetap gagal di jalur lama (`TypeError`/`ValueError` sebelum query).
- `validate.rs:save_passwords_doc`: bila `name` bukan `Value::Str` dan DocType bukan autoincrement, `DELETE __Auth`
  mengikat bentuk teks yang sama dengan yang disimpan INSERT (int -> desimal, bool -> `1`/`0`), bukan angka.
- `docs/deviations.md` baris DEV-46 (perilaku, jalur, bukti 2.8, uji); `write/bulk/delete_items_bool_name` langkah 4
  `db_check` ber-`deviation: DEV-46`; komentar `delete_name` diperbarui (tidak lagi "meniru").
- Keputusan ORCH yang diusulkan: perluasan ke `assign_to.remove`/`remove_multiple`/`set_status` (jebakan 15) di tahap
  timeline dengan helper bersama `karat_doc::delete::name_comparable` (dipindah ke modul `naming` atau `pyval`).

### 7.2 FR-AUTH-7: tracker

Modul baru `crates/karat-auth/src/tracker.rs`:

```rust
pub struct LoginAttemptTracker { key: Option<String>, max_failed: i64, lock_interval: time::Duration }

/// `auth.py:get_login_attempt_tracker(key, raise_locked_exception=True)`.
pub async fn get_login_attempt_tracker(ctx: &mut Ctx, key: Option<&str>) -> FrappeResult<LoginAttemptTracker>;
impl LoginAttemptTracker {
    pub async fn add_failure_attempt(&self, ctx: &Ctx) -> FrappeResult<()>;
    pub async fn add_success_attempt(&self, ctx: &Ctx) -> FrappeResult<()>;
    pub async fn is_user_allowed(&self, ctx: &Ctx) -> FrappeResult<bool>;
}
/// `utils/password.py:delete_login_failed_cache(user)`: `hdel login_failed_count` saja.
pub async fn delete_login_failed_cache(ctx: &Ctx, user: &str) -> FrappeResult<()>;
```

- Redis Karat: hash `login_failed_count` dan `login_failed_time` (`SiteCache::hget/hset/hdel`, fail-open seperti
  upstream); nilai JSON: count `i64`, time = mikrodetik epoch UTC (format internal Karat, tidak terlihat dari luar; tidak
  meniru `datetime` naif zona sistem). Key `None` -> no-op.
- `allow_consecutive_login_attempts`/`allow_login_after_fail` dari `ctx.system_settings.get_int`; nol -> bawaan (3,
  300) dan tanpa cek kunci. Pesan `format!("Your account has been locked and will resume after {} seconds",
  allow_login_after_fail)`, `ctx.throw(ExcType::SecurityException, ...)` (500, `_server_messages`, tanpa `message`).
- `login.rs:authenticate` disusun ulang persis 2.6 (langkah 3 dan 5 di antara `find_by_credentials` dan cabang hasil);
  komentar `STUB S-AUTH-03` dihapus. `user.rs:check_password` mendapat parameter `delete_tracker_cache`.
- Baca-ubah-tulis tidak atomik seperti upstream (dua proses Karat bisa kehilangan satu hitungan). Opsi Lua atomik
  tidak diusulkan karena tidak terlihat dari luar dan menyimpang dari upstream tanpa alasan keamanan yang kuat.

### 7.3 Dekorator `rate_limit` dan `conf.rate_limit`

- `crates/karat-core/src/cache.rs`: `CacheBackend` + `set_nx_ex`, `incrby`, `ttl`, `expire` (nilai mentah, galat
  koneksi diteruskan), `SiteCache::raw_*`, dukungan `MemoryBackend`.
- `crates/karat-http/src/registry.rs`: `MethodSpec::rate_limit(RateLimit { key: Option<&'static str>, limit:
  Limit::Fixed(u64) | Limit::Dynamic(fn(&mut Ctx) -> BoxFuture<FrappeResult<u64>>), seconds: u64, methods:
  Option<&'static [&'static str]>, ip_based: bool, user_based: bool, endpoint: Option<&'static str> })`. `call_bind`
  dipecah: fase 1 (`get_newargs` + `transform_parameter_types`) -> **cek rate limit** -> fase 2 (binding CPython:
  "multiple values", argumen hilang) -> handler. Tanpa request HTTP (job) cek dilewati.
- `crates/karat-http/src/rate_limit.rs` (baru): identity, `cache_key = <db>|rl:<py_module>.<qualname>:<identity>:<seconds>`,
  `SET NX EX`, `INCRBY`, `Retry-After` ke `ctx.response_headers`, `RateLimitExceededError` lewat `ctx.throw`.
- Pemakai M5: `frappe.www.login.send_login_link` (limit `rate_limit_email_link_login or 5`, 3600), `reset_password`
  (`get_password_reset_limit`), `clear_session` (10, 3600, `methods=["POST"]`), `set_first_password` (5, 60).
- `crates/karat-http/src/rate_limiter.rs` (baru, W4): `RateLimiter::new(limit, window, now)` dari `conf.rate_limit`
  (`KeyError 'limit'`/`'window'` dan `TypeError` untuk bentuk salah ditiru per request), `apply` di
  `pipeline::before_request` menggantikan D-4, `update` di after-request, header di `response::process_response`
  (menggantikan komentar `STUB S-HTTP-13` di `response.rs:213`), 429 non-JSON "Too Many Requests".

### 7.4 Password field dan endpoint

- `crates/karat-doc/src/flags.rs`: `ignore_save_passwords: IgnoreSavePasswords { No, All, Fields(Vec<String>) }`;
  `save_passwords_doc` menghormatinya (induk dan child, seperti `self.flags` per dokumen upstream).
- `crates/karat-auth/src/crypto.rs`: varian `raise_exception=True` (`Password not found for {dt} {name} {field}`,
  pesan `InvalidToken` dilempar, bukan hanya dicatat).
- `crates/karat-doc/src/password.rs` (baru): `get_password(ctx, doc, fieldname, raise)` dengan semantik
  `is_dummy_password` Python (`set(pwd)`; nilai bukan str -> `TypeError` sesuai tipe).
- `frappe.client.get_password` di `crates/karat-desk/src/client.rs` (params `doctype` str, `name` str|int, `fieldname`
  str; `karat_perm::roles::only_for(ctx, &["System Manager"], false)`; muat dokumen; `get_password`).
- Kebijakan password `crates/karat-auth/src/password_policy.rs`: `test_password_strength`, `get_feedback` frappe,
  `handle_password_test_fail`; endpoint `frappe.core.doctype.user.user.test_password_strength` (allow_guest, semua
  method).
- zxcvbn: crate baru `crates/karat-zxcvbn` (port zxcvbn-python 4.5.0, MIT; menjaga waktu build crate auth, NFR-6):
  `matching`, `scoring`, `time_estimates`, data `frequency_lists`/`adjacency_graphs` sebagai JSON yang dibangkitkan
  sekali dari container oracle oleh `scripts/gen-zxcvbn-data.sh` (sha256 dicatat), notice MIT zxcvbn-python + Dropbox
  di `THIRD_PARTY_NOTICES.md` (kebijakan ADR 0006). Tanpa dependency baru (backreference ditulis manual). Keluaran
  memakai helper repr float Python yang sudah ada untuk JSON. Alternatif crate `zxcvbn` crates.io ditolak: data dan
  tipe keluaran (u64, tanpa `calc_time`) berbeda, parity skor tidak terjamin.
- Endpoint User (bersama users.md, di modul controller User): `change_password`, `update_password`, `verify_password`,
  `generate_keys`, `reset_password` (D-4 cabang email), `set_first_password`; primitif `update_password(ctx, user, pwd,
  logout_all_sessions)` membungkus `hash_default` (spawn_blocking) + upsert + `clear_sessions(user, true, true)`.

### 7.5 Skenario difftest

| Nama | Isi singkat | Isolation |
| --- | --- | --- |
| `read/auth/get_password` | 3.1: Administrator (ktt-001, ktt-002, ktt-nope, `api_secret`, `password` User, `title`, `nofield`, KT AutoInc nama int), token user_limited 403, Guest 403, GET dan POST; `kt5-badtoken` 417 bila fixture v5 | shared |
| `read/auth/password_strength` | 3.2: Guest, Administrator, user_limited (beda `user_inputs`): kosong, `admin`, frasa panjang, nama/email user sendiri, l33t, tanggal, keyboard, ulang, urutan, unicode, > 128 karakter, GET; `volatile: calc_time` | shared |
| property `--property-password 300` | korpus terbangkitkan, seluruh body kecuali `calc_time` | shared (baca) |
| `read/auth/update_password_guest` | lemah 417, > 512 417, `key` salah 410, GET 403, tipe `logout_all_sessions` salah 417 | shared |
| `read/auth/verify_password` | Administrator benar 200 `{}`; user_limited salah 401 + Activity Log "Incorrect password" + `Set-Cookie` pembersih | shared |
| `write/auth/login_lockout` | `user_lockout`: 6 gagal, sukses Administrator, 5 gagal (count user 11, IP 5), sukses Administrator, percobaan ke-12 password benar -> 500 `SecurityException`, tanpa Activity Log baru, Administrator tetap bisa login; varian user tak dikenal hanya menambah IP | reset |
| `write/auth/rate_limit_reset_password` | Guest 3 x 200 lalu 429 + `Retry-After` (toleransi), Administrator 200 (limit 1000, kunci IP sama), Guest 429; hanya user tak ada/Administrator/nonaktif | reset |
| `write/auth/send_login_link_rate` | POST tanpa `email` x6: 500 `TypeError` x5 lalu 429 (Error Log: aturan dbdiff DEV-37) | reset |
| `write/auth/change_password` | Administrator `change_password` `user_lockout`: lemah 417, kuat 200; sesi lama user hilang; login baru 200, password lama 401; `__Auth` `encrypted=0` pola pbkdf2; Notification Log (settle) | reset (butuh User Ported) |
| `write/auth/update_password_old` | `user_lockout` login, `update_password` dengan `old_password` salah 401, benar 200 + sesi baru | reset |
| `write/auth/generate_keys` | Administrator `generate_keys` `user_lockout` (capture, volatile) lalu panggilan token per sisi; non-System Manager 403 | reset |
| `write/bulk/delete_items_bool_name` (ubah) | langkah 4 `db_check` ber-`deviation: DEV-46` | reset |
| `write/delete/non_str_name` | token user_limited: buat KT Owned `a-e2e-${uniq}`, `frappe.client.delete` JSON `name: 0` dan `delete_items "[false]"` (oracle hapus massal, Karat 404/`[]`: `deviation: DEV-46`), KT AutoInc nama int (identik), `name: 1.0` | reset |

### 7.6 E2E Playwright

- `e2e/tests/desk-password.spec.ts` (`@M5`, kedua target, Administrator, tanpa simpan di oracle hidup): buka form
  KT Types `ktt-001`, ketik di field Password -> tidak ada dialog galat, indikator "Weak" untuk `admin` dan "Excellent"
  untuk frasa panjang; field tetap ber-mask setelah reload.
- Langkah password acceptance 2 (milik users.md, jendela gerbang atau Karat): dialog Change Password untuk user baru,
  indikator kekuatan, simpan, login user baru di konteks kedua.
- Tidak ada E2E penguncian di oracle (mengunci host); opsional spec Karat-saja.

### 7.7 Unit test dan uji integrasi

- tracker (FixedClock): ambang 10/11, 59/61 detik, reset jendela, sukses menghapus, tracking mati tetap menulis
  (jendela 300), key `None`, urutan `authenticate` (tidak lengkap/terlalu panjang tanpa tracker, user tak dikenal hanya
  IP, password salah dan nonaktif keduanya, IP terkunci mendahului user, Administrator nonaktif tetap boleh); uji DB
  `karat-auth/tests/auth_db.rs` dua `Ctx` berbagi Redis (dua proses).
- rate limit: matriks identity (`key`, `ip_based`, `user_based`), `methods`, limit callable, counter naik saat ditolak,
  `Retry-After = max(ttl, 1)`, argumen hilang sesudah counter, galat tipe sebelum counter; `RateLimiter` window,
  reject `> limit * 1e6`, header, `KeyError`.
- Password: `ignore_save_passwords` True/list, dummy, nilai bukan str, `raise_exception`, `InvalidToken`.
- DEV-46: Str lolos, Int di autoincrement lolos, Int/Bool di kolom teks -> Missing/DoesNotExist **tanpa SQL**
  (penghitung query), job `delete_bulk` ikut, `__Auth` DELETE mengikat teks.
- zxcvbn: vektor emas dari oracle (puluhan, termasuk 3.2), semantik ulang greedy/lazy, `REFERENCE_YEAR` 2017, pemotongan
  128, `user_inputs` None -> `"none"`, repr float.

## 8. Perkiraan ukuran dan urutan kerja

Ukuran (baris produksi / baris uji / skenario), dasar laju M4 sekitar 1.000 baris produksi per jam aktif gabungan:

| Paket | Produksi | Uji | Skenario |
| --- | --- | --- | --- |
| DEV-46 (7.1) | 60 | 150 | 1 baru + 1 ubah |
| Tracker FR-AUTH-7 (7.2) | 220 | 350 | 1 |
| Dekorator `rate_limit` + perintah cache (7.3) | 260 | 300 | 2 |
| `conf.rate_limit` (7.3, W4) | 150 | 200 | 0 (unit saja) |
| Password field: flag, `get_password`, dekripsi ketat (7.4) | 180 | 200 | 1 |
| zxcvbn + kebijakan + `test_password_strength` (7.4) | 1.500 (+ data JSON sekitar 800 KB, skrip 80) | 450 + harness property 200 | 1 + property |
| Endpoint password User (7.4, bersama users.md) | 400 | 300 | 5 |
| Total | sekitar 2.800 | sekitar 2.150 | 12 + property + 1 spec E2E |

Urutan kerja:

1. **DEV-46** (awal M5, keputusan Gate 2; independen, hanya `karat-doc/src/delete.rs`, `validate.rs`, satu skenario
   baru, satu skenario diubah, `docs/deviations.md`).
2. **zxcvbn** dimulai paralel sejak awal (paket terbesar, independen, jalur kritis acceptance 2): data, port, vektor
   emas, property terhadap oracle hidup.
3. **Tracker FR-AUTH-7** (independen dari controller User; menghapus S-AUTH-03).
4. **Dekorator `rate_limit`** + perintah cache, lalu `send_login_link` (memecah S-AUTH-15) dan `conf.rate_limit`
   (S-HTTP-13 bagian `rate_limit`).
5. **Password field**: `ignore_save_passwords` (syarat promosi User, harus selesai sebelum users.md mem-port `User`),
   `get_password`.
6. **Endpoint password User** sesudah controller User `Ported` (users.md): `change_password`, `update_password`,
   `verify_password`, `generate_keys`, `reset_password`, `clear_session` (K-G2-8); skenario `write/auth/*` dan E2E di
   jendela gerbang.

Pertanyaan untuk rencana (default di kurung): (a) bentuk DEV-46 "dianggap tidak ada" vs "galat" (dianggap tidak ada);
(b) DEV-46 diperluas ke `remove_encrypted_password` dan `assign_to` (ya, keputusan ORCH); (c) zxcvbn port sendiri vs
crate (port sendiri); (d) `conf.rate_limit` di-port M5 vs jangkar ulang M7 (port M5); (e) DEV-21 tetap sampai M6 (ya);
(f) fixture v5 `user_lockout` dan `kt5-badtoken` (ya); (g) draf GHSA orchestrator memasukkan varian `0`/`false` dan
`frappe.client.delete` (ya, di luar repo). Q2 tetap default (tidak ada pilot); tidak memengaruhi topik ini.
