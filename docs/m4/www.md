# M4 riset: halaman web, login, shell Desk, CSRF, dan endpoint wajib-POST (FR-DESK-1, FR-API-8, sisa www)

Riset 11 Des 2026 terhadap oracle Frappe v16.63.1 (`042b5897`, fixture v3, `http://127.0.0.1:8020` dengan
`Host: oracle.localhost`) dan source `reference/frappe` pada tag yang sama. Karat diamati di HEAD `2db826c`
(`target/debug/karat`, DB pribadi `karat_m4r2`, port 18392, `Host: karat.localhost`). Catatan ini melanjutkan
[docs/m1/www.md](../m1/www.md) (render `/login`, `/desk` Administrator, `website_script.js`, aset, minijinja) dan
[docs/m3/writeapi.md](../m3/writeapi.md) bagian 2.2 dan 4.3 (CSRF). Isi yang sudah ada di sana tidak diulang.

Cakupan: `www/login.py` dan `login.html` untuk user login; renderer website umum (`website/serve.py`,
`path_resolver.py`, `page_renderers/*`); `www/desk.py` untuk user non-Administrator dan Website User; sub-path
`/desk/*` dan `/app` lama; CSRF untuk user Desk non-Administrator (`write/api/csrf_user_desk`); FR-API-8; logout dan
kedaluwarsa sesi dari sisi Desk; baris stub S-HTTP-04, S-WWW-01, S-WWW-07, serta S-WWW/S-HTTP lain yang menyebut M4 atau
"dinilai di rencana M4" (ADR 0003). Boot Desk non-Administrator (isi `frappe.boot`, S-BOOT-01..22), upload File
(FR-API-7, S-HTTP-03/20), `/private/files` (FR-API-6), dan socket.io (FR-RT) adalah topik catatan lain; di sini hanya
antarmukanya.

Penanda verifikasi:

- **[O]** diverifikasi ke oracle yang berjalan: curl lewat nginx `:8020`, Playwright (Chromium headless, skrip di
  scratch), atau `mariadb` baca-saja.
- **[K]** diamati pada Karat `2db826c` (instans pribadi di atas).
- **[S]** hanya dari membaca source.

## 0. Ringkasan temuan

1. **FR-API-8 sudah setara untuk jalur tolak** [O, K]. Keempat endpoint wajib-POST v16 adalah `logout`,
   `web_logout`, `upload_file` (`frappe/handler.py:116`, `:122`, `:131`) dan `frappe.www.login.send_login_link`
   (`www/login.py:138`). GET/PUT/DELETE/PATCH/HEAD ke keempatnya, lewat nama pendek, nama bertitik, v2, dan `?cmd=`,
   dijawab 403 `PermissionError` "Not permitted" di oracle dan Karat. Karat mencapainya lewat dekorator yang dibaca
   heuristik S-HTTP-02, bukan registrasi eksplisit. Yang belum nyata adalah sisi POST: `web_logout` D-4,
   `send_login_link` D-4, `upload_file` D-4 (topik File). Belum ada skenario difftest untuk FR-API-8.
2. **Shell `/desk` user terbatas identik byte demi byte dengan shell Administrator, kecuali Flow launcher** [O].
   Oracle menyisipkan `<script …flow_launcher…>` hanya untuk Administrator. User tanpa izin baca `Flow Session` tidak
   mendapatkannya, jadi untuk user_limited dan user_perm DEV-9 tidak berlaku. Renderer `www/desk.html` Karat sudah siap.
   Satu-satunya penghalang `/desk` non-Administrator adalah boot: guard rekaman S-BOOT-01 hanya menerima
   Administrator [K].
3. **`write/api/csrf_user_desk` berlabel M4 karena token CSRF non-Administrator hanya lahir dari `/desk`**, dan
   upstream membuat token *setelah* `frappe.sessions.get()` berhasil (`www/desk.py:59-65`). Begitu boot
   non-Administrator nyata, skenario ini lulus tanpa kode CSRF baru. Logika CSRF Karat sudah setara (`auth/csrf`).
4. **Website User di `/desk` dan `/desk/*` mendapat `NotPermittedPage`** (403, `X-Page-Name: message`, HTML halaman
   pesan "Not Permitted" dengan tombol ke `/login`), bukan halaman error `app.py` [O]. HTML ini tetap HTML walau
   `Accept: application/json` dan `X-Requested-With` dikirim, karena exception ditangkap
   `website/serve.py:handle_exception` di dalam renderer. Karat saat ini menjawab 403 dengan HTML minimal 152 byte
   (S-HTTP-04) [K].
5. **Halaman web lain yang terjangkau dari alur M4 semuanya D-4 di Karat** [K]: `/me` (beranda Website User setelah
   login), `/logout` (halaman www yang memanggil `POST /` `cmd=logout`), 404 umum, `web_logout`, halaman error HTML
   untuk request non-AJAX, dan `frappe.sessions.clear` (menu "Reload" Desk). Oracle merender semuanya lewat mesin
   `TemplatePage` yang sama dengan `/login` [O].
6. **Halaman 404 oracle di-cache HTML-nya di Redis dan dibagi lintas user** (`cache_html`, `website_page::404`) [O].
   HTML yang dikirim memuat `data-path` dan `frappe-session-status` milik request pertama yang merendernya. Contoh:
   HTML 404 untuk `/research-m4-nope2` berisi `data-path="files/research-m4-nonexist.txt"` milik agen paralel lain,
   dan `frappe-session-status="logged-out"` untuk user yang sedang login. Ini bug upstream yang nondeterministik
   terhadap riwayat oracle. Usulan: DEV (tanpa cache HTML), dengan header `Cache-Control` tetap ditiru.
7. **`respond_as_web_page` (respons bertipe `page`) dipakai di jalur M4 lain**: `web_logout`, dan
   `frappe.desk.search.search_link` dengan `query` tidak valid, yang menjawab HTML 404 "Invalid Method" untuk XHR
   (FR-DESK-5) [O]. Mesin `as_page` perlu ada di `karat-http` lebih dulu.
8. **Kedaluwarsa sesi dari sisi Desk sudah setara di lapisan HTTP** [O, K]: sid tak dikenal memberi
   `{"session_expired":1,"exc_type":"SessionExpired"}` 401 untuk XHR, 301 ke `/login?redirect-to=…` untuk `/desk`, dan
   enam cookie dihapus. Playwright oracle: XHR `getdoctype` 401, dialog "Session Expired", lalu
   `/login?redirect-to=%2Fdesk%2Fkt-simple`. Karat tinggal butuh `/desk` non-Administrator untuk alur yang sama.

## 1. Sumber upstream yang dibaca

Path relatif ke `reference/frappe/frappe/`.

| Path | Fungsi / bagian | Baris |
| --- | --- | --- |
| `app.py` | `application` (urutan `validate_auth`, dispatch `cmd`/`/api/`/`/backups`/`/private/files/`/`/.well-known/`/`get_response`) | 111–160 |
| `app.py` | `handle_exception` (`respond_as_json`, ErrorPage 401/403/404/lainnya, 508, 429) | 364–438 |
| `app.py` | `sync_database` | 441–455 |
| `website/serve.py` | `get_response`, `handle_exception` (Redirect, PermissionError, PageDoesNotExistError, lainnya) | 12–37 |
| `permissions.py` | `handle_does_not_exist_error` | 941–957 |
| `website/path_resolver.py` | `_is_frappe_test_fixture`, `PathResolver.resolve`, `get_custom_page_renderers` | 20–111 |
| `website/path_resolver.py` | `resolve_redirect`, `resolve_path`, `resolve_from_map`, `get_website_rules` | 114–244 |
| `website/page_renderers/base_renderer.py` | `BaseRenderer`, `build_response` | 5–27 |
| `website/page_renderers/base_template_page.py` | `init_context`, `add_csrf_token`, `post_process_context`, `set_missing_values`, `update_website_context` | 7–75 |
| `website/page_renderers/template_page.py` | `set_template_path`, `can_render`, `render`, `get_html`, `set_pymodule`, `update_context`, `set_properties_from_source`, `render_template`, `load_colocated_files`, `update_toc`, `set_standard_path`, `set_user_info` | 40–316 |
| `website/page_renderers/not_found_page.py` | `NotFoundPage` (path `404`, cache `website_404`) | 11–35 |
| `website/page_renderers/not_permitted_page.py` | `NotPermittedPage.render` (aksi `/login` untuk `/desk*`) | 9–27 |
| `website/page_renderers/error_page.py` | `ErrorPage.init_context` | 4–23 |
| `website/page_renderers/redirect_page.py` | `RedirectPage.render` | 5–21 |
| `website/page_renderers/static_page.py` | `StaticPage` (file biner di `www/`) | 12–62 |
| `website/page_renderers/document_page.py`, `web_form.py`, `print_page.py`, `list_renderer.py` | `can_render` tiap renderer | seluruhnya |
| `website/router.py` | `get_page_info_from_web_page_with_dynamic_routes`, `get_page_info_from_web_form`, `evaluate_dynamic_routes`, `get_base_template`, `get_doctypes_with_web_view` | 14–80, 248–306 |
| `website/utils.py` | `delete_page_cache`, `can_cache`, `get_home_page`, `get_boot_data`, `get_sidebar_items`, `get_portal_sidebar_items`, `cache_html`, `build_response` | 34–57, 98–212, 446–499, 538–582 |
| `website/website_components/metatags.py` | `MetaTags.set_metatags_from_website_route_meta`, `has_meta_tags` | 58–80 |
| `website/doctype/website_settings/website_settings.py` | `get_website_settings` (`post_login`, footer/top bar, `boot`) | 171–274 |
| `studio/doctype/studio_app/studio_app.py` | `StudioAppRenderer.can_render` (hook `page_renderer`) | 47–77 |
| `integrations/frappe_providers/frappecloud_billing.py` | `mock_billing_enabled`, `is_fc_site` | 27–, 181–186 |
| `www/desk.py` | `get_session_boot_failed_error`, `is_schema_out_of_date`, `get_context` | 20–96 |
| `www/login.py` | `get_context`, `send_login_link`, `site_redirect`, `_send_login_link`, `login_via_key`, `sanitize_redirect` | 25–253 |
| `www/me.py`, `www/me.html`, `www/me.css` | `get_context`, template, CSS colocated | seluruhnya |
| `www/logout.py`, `www/logout.html` | halaman yang memanggil `frappe.logout()` | seluruhnya |
| `www/message.py`, `www/message.html` | halaman pesan (`respond_as_web_page`, NotPermittedPage) | seluruhnya |
| `www/404.py`, `www/404.html`, `www/error.py`, `www/error.html` | halaman 404 dan error | seluruhnya |
| `www/robots.py`, `www/sitemap.py`, `www/about.py` | contoh halaman modul website | seluruhnya |
| `handler.py` | `execute_cmd`, `is_valid_http_method`, `logout`, `web_logout`, `upload_file` (awal) | 68–135 |
| `__init__.py` | `is_whitelisted`, `respond_as_web_page`, `redirect` | 485–503, 1270–1333 |
| `utils/response.py` | `is_traceback_allowed`, `build_response` (`page`, `redirect`), `as_page` | 68–78, 91–106, 264–272 |
| `auth.py` | `HTTPRequest.__init__`, `validate_csrf_token`, `is_allowed_referrer`, `LoginManager.__init__`/`set_user_info`/`clear_active_sessions`/`logout` | 33–127, 129–266, 375–389 |
| `sessions.py` | `clear` (whitelisted), `get_sessions_to_clear`, `delete_session`, `get_csrf_token`, `generate_csrf_token`, `Session.resume`/`get_session_record`/`get_session_data_from_cache`/`update` | 43–130, 235–245, 362–489 |
| `rate_limiter.py` | `rate_limit` (counter per fungsi + IP) | 104–180 |
| `utils/user.py` | `is_portal_user`, `get_portal_roles` | 482–496 |
| `utils/data.py` | `get_user_info_for_avatar` | 2807–2822 |
| `templates/web.html`, `templates/includes/avatar_macro.html` | `container_attributes` (`data-path`), macro avatar | seluruhnya |
| `templates/includes/login/login.js` | `send_login_link`, pengalihan setelah login (`Logged In`/`No App`) | 80–100, 320–350 |
| `public/js/frappe/request.js` | handler status 401/403, `is_session_expired`, `handle_session_expiry` | 117–160, 416–443 |
| `public/js/frappe/desk.js` | `logout`, `handle_session_expired`, `redirect_to_login` | 441–476 |
| `public/js/frappe/ui/sidebar/sidebar.js` | `user_menu_options` (My Settings, Manage Dock, Reload, Logout) | 383–455 |
| `public/js/frappe/ui/toolbar/toolbar.js` | `clear_cache` (`frappe.sessions.clear`) | 251–260 |
| `public/js/frappe/utils/logout.js` | `frappe.logout` (`POST /` `cmd=logout`) | seluruhnya |
| `hooks.py` | `website_route_rules`, `website_redirects`, `page_renderer` | 88, `website_route_rules`, `website_redirects` |

Kode Karat yang dibaca: `crates/karat-desk/src/www/{mod,desk,login,page,settings,env,redirect}.rs`,
`crates/karat-http/src/{pipeline,response,pymodule}.rs`, `crates/karat-auth/src/{lib,csrf}.rs`,
`crates/karat-http/tests/router.rs`, skenario `scenarios/{www,auth,desk}/*` dan `scenarios/write/api/csrf_user_desk.yaml`.

## 2. Perilaku presisi

### 2.1 Siklus request halaman (ringkasan, sudah benar di Karat)

`app.py:application` (111–160) [S, O]: `init_request` → `HTTPRequest` (sesi, bahasa, **CSRF**) → `validate_auth`
(117) → dispatch. Request non-`/api/` dengan GET, HEAD, atau POST jatuh ke `website.serve.get_response()` (152);
method lain `NotFound`. Exception yang lolos dari dispatch masuk `app.py:handle_exception` (158). Tetapi
`get_response` **menangkap sendiri** exception renderer (`serve.py:17-23`) dan memetakannya:

| Exception di dalam renderer | Halaman (`serve.py:handle_exception`) | Status |
| --- | --- | --- |
| `frappe.Redirect` | `RedirectPage(endpoint or path, e.http_status_code)` | 301/302, body kosong, `Location` dari `flags.redirect_location` |
| `frappe.PermissionError` (termasuk `DoesNotExistError` yang diubah `handle_does_not_exist_error` bila user tidak punya izin DocType-nya) | `NotPermittedPage(endpoint, http_status_code, exception=e)` | 403 |
| `frappe.PageDoesNotExistError` | `NotFoundPage(endpoint)` | 404 |
| lainnya | `ErrorPage(exception=e)` | `e.http_status_code` atau 500 |

Akibatnya halaman web **selalu HTML**, apa pun header `Accept`. `app.py:handle_exception` hanya dipakai untuk exception
di luar renderer website: `/api/*`, CSRF, `validate_auth`, dan sejenisnya. Di cabang itu `respond_as_json` bernilai
benar bila `Accept` ada dan (`is_ajax` atau memuat `application/json`), atau bila path `/api/` dan `Accept` tidak diawali
`text`. Selain itu dirender `ErrorPage` dengan judul tetap per status (`app.py:398-425`):

| Status | `title` | `message` |
| --- | --- | --- |
| 401 | Session Expired | Your session has expired, please login again to continue. |
| 403 | Not Permitted | You do not have enough permissions to complete the action |
| 404 | Not Found | The resource you are looking for is not available |
| 429 | (`rate_limiter.respond()`) | |
| lainnya (400, 417, 500, …) | Server Error | Uncaught Exception |

Pengecualian: `SessionStopped` memakai `handle_session_stopped`, dan cabang 508 (deadlock/timeout DB) di upstream
meninggalkan `response = None`.

### 2.2 `PathResolver.resolve` lengkap (`path_resolver.py:37-85`)

Urutan [S], hasil per path diverifikasi [O] di bagian 3.6:

1. `path.strip("/ ")`. Bila `desk` atau `desk/…`, kembalikan `TemplatePage("desk")` tanpa query apa pun.
   `frappe.local.path` **tidak** di-set, sehingga `pathname` di konteks halaman bernilai `None`. Halaman yang
   akhirnya dirender untuk `/desk` (misalnya NotPermittedPage Website User) mencetak `data-path="None"` [O].
2. Cache `website_404` (hash Redis, key = URL lengkap request) hanya bila `can_cache()`. Kalau ada, langsung
   `NotFoundPage`.
3. `resolve_redirect` (hook `website_redirects`, lalu Website Settings `route_redirects`) → `RedirectPage`.
4. Hook `website_path_resolver` (frappe tidak punya) atau `resolve_path`:
   - `""` → `index`;
   - akhiran `.html` dibuang;
   - `index` → `get_home_page()`;
   - `frappe.local.path = path`;
   - `resolve_from_map` dengan aturan werkzeug dari hook `website_route_rules` (`/profile` → `me`,
     `/kb/<category>` → `Help Article`, `/desk/<path:app_path>` → `desk`, `/studio/<path:app_path>` → `studio`,
     `/flow/<path:app_path>` → `flow`) ditambah `route` DocType ber-`has_web_view`.
5. Bila bukan `developer_mode`/`allow_tests` dan endpoint `_test` atau `_test/…` ada di `frappe/www`, kembalikan
   `NotFoundPage`.
6. Renderer dicoba berurutan, yang pertama `can_render()` menang: custom (`page_renderer` =
   `StudioAppRenderer`), `StaticPage`, `WebFormPage`, `DocumentPage`, `TemplatePage`, `PrintPage`, `ListPage`. Bila
   tidak ada yang bisa, `NotFoundPage(endpoint)`.

`can_render` tiap renderer [S]:

| Renderer | Bisa merender bila | Query/IO |
| --- | --- | --- |
| `StudioAppRenderer` | segmen pertama path = `route` sebuah Studio App | `tabStudio App` |
| `StaticPage` | ekstensi bukan css/html/js/json/md/py/pyc/pyo/txt/xml, dan `<app>/www/<path>` berkas biner di dalam `www/` | filesystem |
| `WebFormPage` | Web Form terbit dengan `route` cocok `/r`, `/r/list`, `/r/new`, `/r/<name>`, `/r/<name>/edit` | `tabWeb Form` |
| `DocumentPage` | dokumen DocType ber-web-view (oracle: Web Page, Help Article; field `published`) dengan `route` = path, plus izin baca/guest; atau Web Page `dynamic_route` | `tabDocType`, tabel tiap DocType |
| `TemplatePage` | file `<app>/{www,templates/pages}/<path>{,.html,.md,/index.html,/index.md}` ada dan bukan biner, app dari terakhir ke pertama | filesystem |
| `PrintPage` | `a/b` dan `frappe.db.exists("DocType", a, True) == a` | `tabDocType` |
| `ListPage` | path nama DocType (bukan Web Page) yang `has_web_view`, atau DocType standar yang modulnya punya `get_list_context` | meta + modul Python |

### 2.3 `TemplatePage` umum (`template_page.py`)

Sudah dirinci untuk `/login` di [m1/www.md](../m1/www.md) §2.3. Yang baru untuk halaman selain login/desk [S, O]:

- `set_pymodule`: modul `www/<nama>.py` (tanda `-` jadi `_`), misalnya `update-password.html` → `update_password.py`.
  Properti modul `base_template_path`, `template`, `no_cache`, `sitemap`, `condition_field` disalin ke konteks, lalu
  `get_context(context)` dipanggil (dengan atau tanpa argumen menurut signature) dan hasilnya di-`update`.
- `context.http_status_code` menimpa status (`404.py` mengisi 404).
- `load_colocated_files`: `www/me.css` dimuat ke `colocated_css` karena `me.html` tidak punya `{% block style %}`.
  `base.html:32` mencetaknya sebagai `<style>…</style>`.
- `post_process_context` memanggil `set_user_info` (`fullname`, `user_image`, `user` lewat
  `get_fullname_and_avatar`) dan `add_sidebar_and_breadcrumbs`. `sidebar_items` selalu dihitung (`_sidebar.json`
  bila hook `look_for_sidebar_json`, lalu Website Sidebar, lalu menu Portal Settings untuk role user, di-cache
  `portal_menu_items` per user), tetapi hanya dicetak bila `show_sidebar`. Halaman M4 tidak ada yang `show_sidebar`.
- `set_missing_values`: `canonical = get_url(escape_html(path))`, `url_prefix`, `path`, `pathname =
  frappe.local.path`, `docs_base_url = "/docs"`.
- `cache_html` (`website/utils.py:538-564`): bila `can_cache(context.no_cache)`, HTML disimpan di
  `website_page::<path>` per bahasa selama 30 menit, dan `Cache-Control: private,max-age=300,
  stale-while-revalidate=10800` dipasang, baik saat menyimpan maupun saat menyajikan dari cache. `can_cache` salah
  bila `developer_mode`, `disable_website_cache`, `frappe.local.no_cache`, **ada query string**, atau halaman
  `no_cache`. Dari halaman M4 hanya `404` (dan `robots.txt`) yang tidak `no_cache`. `login`, `desk`, `message`,
  `error`, `logout`, `me`, dan `website_script.js` semuanya `no_cache`.
- `add_csrf_token` hanya mengganti `<!-- csrf_token -->` (ada di `base.html`) **setelah** cache. Jadi token tetap
  per sesi walau HTML 404 diambil dari cache [O].

### 2.4 Halaman turunan: NotFoundPage, NotPermittedPage, ErrorPage, RedirectPage

- `NotFoundPage(path)` [S, O]: `request_path = path`, lalu path renderer menjadi `"404"`, status 404, template
  `www/404.html` (judul "Not Found", isi "Page not found" + "Back to Home"). Bila `can_cache_404()`, URL request
  ditandai di hash `website_404`. `build_response` tidak memasang `Link` untuk status 404, dan `X-Page-Name: 404`.
- `NotPermittedPage(path, status, exception)` [S, O]:
  1. `frappe.local.message = cstr(exception)`, status dipaksa 403;
  2. aksi `"/login?redirect-to=" + quote_plus(request.path)`, kecuali request `/desk` atau `/desk/…` yang memakai
     `"/login"` saja;
  3. `message_title = "Not Permitted"`, `response.context = {indicator_color: red, primary_action, primary_label:
     "Login", fullpage: True}`;
  4. `set_standard_path("message")`: template `www/message.html`, `X-Page-Name: message`. Tetapi `self.name` tetap
     nama endpoint asal, jadi container-nya `id="page-desk"` untuk `/desk` [O].
- `ErrorPage(exception, http_status_code, title, message)` [S, O]: path `"error"`, `X-Page-Name: error`, template
  `www/error.html`, `<title>Error</title>`. Isinya `<h4>{title or "Server Error"}</h4>` dan
  `<p>{status} : {message}</p>`, lalu blok `command` (SessionBootFailed). Bila `is_traceback_allowed()`
  (`allow_error_traceback` System Settings, tanpa `flags.disable_traceback`, dan user System User), ditambah tombol
  "Show Error" dan `<pre><code>` berisi **traceback Python** (`<`/`>` di-escape). Itu berarti user_limited (System
  User) juga melihat traceback [O]. `error.py` mengisi `title`/`message` default bila kosong.
- `RedirectPage(path, status)`: body kosong, `Location` dari `flags.redirect_location` atau `response.location`,
  tanpa `Link`.

### 2.5 `/desk` dan `/desk/*` per jenis user (`www/desk.py:50-96`)

| Sesi | Hasil |
| --- | --- |
| Guest | 301 `Location: /login?redirect-to=<quote_plus(path)>` (M1, sudah nyata) |
| Website User (`session.data.user_type == "Website User"`) | `frappe.throw(PermissionError)` → `NotPermittedPage` 403, judul "Not Permitted", pesan "You are not permitted to access this page.", tombol `href='/login'` [O] |
| System User mana pun | `frappe.sessions.get()` (boot); exception apa pun dibungkus `SessionBootFailed` (500; bila tabel/kolom hilang, judul "This site needs a migration" dan `command` `bench --site <site> migrate`) → ErrorPage. Lalu `get_csrf_token()`: token dibuat bila belum ada, `Session.update(force=True)` menulis `tabSessions.sessiondata`/`lastupdate`, `tabUser.last_active`/`last_ip`, lalu **commit walau GET**. Kemudian konteks dan `www/desk.html` |

Untuk System User, satu-satunya bagian shell yang bergantung user adalah boot (`frappe.boot`), `desk_theme`
(`boot.desk_theme`), `lang`/`layout_direction`, token CSRF, dan sisipan Flow launcher `after_request`. Sisipan itu
hanya muncul bila user punya izin baca `Flow Session`, dan di fixture hanya Administrator yang punya. user_limited dan
user_perm mendapat HTML shell yang sama persis satu sama lain, dan sama dengan Administrator tanpa skrip Flow [O]
(bagian 3.3).

Efek samping `GET /desk` pertama user_limited di oracle [O]:

- `tabSessions.sessiondata` mendapat `csrf_token` (56 hex), `lang`, dan `last_updated`;
- `tabUser.last_active`/`last_ip`;
- `tabUser.last_known_versions` diisi `json.dumps(get_versions())` (efek boot, `utils/change_log.py`), di snapshot
  `NULL` untuk user_limited;
- hash Redis `session` dan cache `bootinfo` (topik boot).

Semua di-commit oleh `Session.update(force=True)` di tengah request GET.

Sub-path: semua `/desk/…` memakai renderer yang sama (`X-Page-Name: desk`). `/app`, `/apps`, dan `/app/<x>` di-301
lewat hook `website_redirects` ke `/desk…` (query diteruskan untuk `/app/(.*)`) untuk user apa pun. Setelah itu
aturan `/desk` di atas berlaku: Website User mendapat 403 setelah redirect. `/` untuk user login di-resolve
`get_home_page()`: System User → `desk` (halaman desk dirender langsung, `X-Page-Name: desk`), Website User → `me`.

### 2.6 `/login` untuk user login (`www/login.py:25-41`)

`redirect_to = sanitize_redirect(args["redirect-to"])`. Bila kosong: Website User → `get_default_path() or
get_home_page()`, lainnya → `get_default_path() or "/desk"`. Bila `redirect_to != "login"` → 301. Hasil [O, K
identik]:

| User | Query | `Location` |
| --- | --- | --- |
| user_limited | — | `/desk` |
| user_limited | `redirect-to=/desk/kt-simple` | `http://oracle.localhost/desk/kt-simple` (absolut, host request) |
| user_limited | `redirect-to=login` | `http://oracle.localhost/login` (tidak pernah sama dengan `"login"` setelah di-sanitize; request berikutnya 301 ke `/desk`) |
| user_limited | `redirect-to=me` | `http://oracle.localhost/me` |
| user_website | — | `me` (**relatif tanpa slash**; `get_home_page()` mengembalikan `"me"`) |
| user_website | `redirect-to=/desk` | `http://oracle.localhost/desk` |

Cabang ini sudah nyata di Karat ([K], `crates/karat-desk/src/www/login.rs:render`).

### 2.7 Urutan request Desk (Playwright, oracle) [O]

**user_limited: login → Desk → logout**

1. `GET /login` (200, cookie Guest), `GET /website_script.js`.
2. `POST /api/method/login` body `cmd=login&usr=…&pwd=…` →
   `{"message":"Logged In","home_page":"desk","full_name":"User Terbatas"}`. `login.js:325-328` lalu mengarahkan ke
   `redirect-to` atau `home_page` (`desk` relatif → `/desk`).
3. `GET /desk` (200, boot dan CSRF dibuat, commit).
4. Socket.io polling (`/socket.io/?EIO=4…`, CONNECT `40/oracle.localhost,`) dan XHR
   `session_default_settings.get_session_default_values`, `notification_log.get_notification_logs?limit=20` (dua
   kali), `frappe.desk.desk_page.getpage?name=desktop` (topik boot/desktop/realtime).
5. Menu user sidebar "Logout" (`sidebar.js:440-447` → `desk.js:441`): `frappe.confirm("Are you sure you want to log
   out?")`, lalu `POST /api/method/logout` (header `X-Frappe-CSRF-Token`), lalu `window.location.href = "/login"`,
   `GET /login`, `GET /website_script.js`.

**user_website: login → /me → /desk → /logout**

1. `POST /api/method/login` → `{"message":"No App","home_page":"/me","full_name":"User Website"}`, lalu `GET /me`.
2. `GET /desk/kt-simple` → 403 halaman "Not Permitted". Chromium mencatat satu error console "Failed to load
   resource: … 403 (FORBIDDEN)".
3. `GET /logout` → halaman `logout.html` → `window.onload = frappe.logout()` → `POST /` body `cmd=logout`
   (`utils/logout.js`) → `GET /login`.

**Kedaluwarsa sesi (sesi user_limited dihapus dari luar lewat `POST /api/method/logout` dengan sid yang sama)**

1. `frappe.set_route("List", "KT Simple")` → `GET /api/method/frappe.desk.form.load.getdoctype?...` → 401
   `{"session_expired":1,"exc_type":"SessionExpired"}`.
2. `request.js:125-128` → `handle_session_expiry` → dialog "Session Expired" / "Your session has expired due to
   inactivity. Please log in again to continue.". Oracle juga mencatat satu `pageerror` ("Object", promise ditolak)
   dan satu error console 401.
3. Dialog ditutup → `redirect_to_login()` → `GET /login?redirect-to=%2Fdesk%2Fkt-simple`.

### 2.8 CSRF untuk user Desk non-Administrator

Logika lengkap ada di [writeapi.md](../m3/writeapi.md) §2.2 dan `karat-auth/src/csrf.rs`, dan tidak bergantung user.
Fakta tambahan [S, O]:

- Token dibuat di `sessions.get_csrf_token()`. Pemanggilnya: `www/desk.py:65`, `www/studio.py:10`,
  `www/flow/index.py:35`, `www/billing.py:19`, `integrations/oauth2.py:157`, `studio_app.py:159`. Website User
  biasanya tidak pernah punya token, sehingga POST-nya **tidak** dilindungi CSRF dan halaman web mencetak
  `frappe.csrf_token = "None"`. Pengecualiannya bila Website User membuka `/studio` atau `/flow`: token dibuat, dan HTML
  404 berikutnya memuat token 56 hex [O].
- `www/desk.py` memanggil `get_csrf_token()` **sesudah** `sessions.get()`. Bila boot gagal, token tidak dibuat.
- Skenario `write/api/csrf_user_desk` (M4) gagal 8 langkah di Karat hanya karena langkah pertama (`GET /desk` sebagai
  user_limited) 501. Token tidak ter-capture, lalu semua langkah sesudahnya berbeda (report M3 bagian 2 butir 1).
  Langkah pertama hanya membandingkan `status`.

### 2.9 FR-API-8: empat endpoint wajib-POST

Daftar dari source (grep `methods=["POST"]` di luar test dan app non-goal):

| Endpoint | Dekorator | Isi |
| --- | --- | --- |
| `logout` = `frappe.handler.logout` | `handler.py:116` `whitelist(allow_guest=True, methods=["POST"])` | `login_manager.logout()`, commit |
| `web_logout` = `frappe.handler.web_logout` | `handler.py:122` sama | `logout()`, commit, `respond_as_web_page("Logged Out", "You have been successfully logged out", indicator_color="green")` |
| `upload_file` = `frappe.handler.upload_file` | `handler.py:131` sama | multipart → dokumen File (FR-API-7, topik File) |
| `frappe.www.login.send_login_link` | `www/login.py:138` `whitelist(allow_guest=True, methods=["POST"])` + `rate_limit(limit=rate_limit_email_link_login or 5, seconds=3600)` | `return` bila `login_with_email_link` mati; selain itu `frappe.enqueue(_send_login_link, queue="short", …)` |

Penolakan terjadi di `handler.py:execute_cmd` → `is_whitelisted` (Guest diperiksa lebih dulu; keempatnya
`allow_guest`) → `is_valid_http_method` → `frappe.throw_permission_error()`. Hasilnya 403 `PermissionError`
`_server_messages` "Not permitted" (title "Message", indicator red). Untuk System User, `exception` dan `exc`
traceback ikut. CSRF diperiksa lebih dulu di `HTTPRequest`, jadi PUT dengan sesi bertoken tanpa header → 400
`CSRFTokenError`, bukan 403 [O]. v2 (`/api/v2/method/<m>`) memakai `frappe.get_attr`: nama pendek (`logout`) → 417
`Failed to get method logout with App logout is not installed`, nama bertitik → 403 `{"errors":[{"type":
"PermissionError","message":"Not permitted",…}]}` [O].

Endpoint wajib-POST lain di v16 di luar FR-API-8 (ditangani registry atau S-HTTP-02 sampai di-port):
`model/rename_doc.py:22` `update_document_title`, `model/document.py:3825` `unlock_document`,
`model/workflow.py:323` `bulk_workflow_approval`, `utils/print_format.py:590` `download_report_pdf`,
`automation/doctype/auto_repeat/auto_repeat.py:649`, `integrations/oauth2.py:67,168,189,252,360`. Kebalikannya,
`www/login.py:208` `login_via_key` wajib GET.

### 2.10 Logout dan `web_logout`

`LoginManager.logout` (`auth.py:375-386`): trigger `on_logout` (`session_default_settings.clear_session_defaults`),
`delete_session(sid, reason="User Manually Logged Out")` (`logout_feed` → Activity Log, `DELETE tabSessions`,
commit, `hdel session`), `clear_cookies()`, `login_as_guest()`. Karat sudah memiliki `logout` nyata (`desk/logout`,
`auth/logout_*`).

`web_logout` (POST) [O]: 200 `text/html`, `X-Page-Name: message`, judul dan `<h4>` "Logged Out", isi "You have been
successfully logged out", `id="page-message" data-path="message"`, `frappe.csrf_token = "None"`. Cookie: `sid=Guest`
(Max-Age 612000), lalu `system_user=no`, `full_name=Guest`, `user_id=Guest` (hanya bila sebelumnya login), lalu enam
cookie dihapus (`user_id`, `system_user`, `sid`, `user_image`, `full_name`, `user_lang`, urutan dari `set()`). HTML
untuk Guest dan user login identik setelah `sitename` disamarkan.

`frappe.sessions.clear` (`sessions.py:43-48`, `@whitelist()`, tanpa batas method) [O]: `session_obj.update(force=True)`
(commit), `clear_user_cache(user)`, `{"message":"Cache Cleared"}`. GET juga diterima (200, dan tetap menulis
`tabSessions`). POST tanpa token CSRF pada sesi bertoken → 400. Dipanggil menu sidebar "Reload"
(`toolbar.js:251-260`) dan pintasan `Ctrl+Shift+R`.

### 2.11 Kedaluwarsa sesi

`Session.get_session_record` (`sessions.py:379-391`): sid tidak ada di cache maupun `tabSessions` (atau lewat
`session_expiry` 170 jam, atau `session_end`) → `response["session_expired"] = 1`, `clear_cookies()`, sesi Guest.
Lalu:

- method non-guest: `is_whitelisted` → `SessionExpired` 401 `{"session_expired":1,"exc_type":"SessionExpired"}`;
- method guest (`ping`, `logout`): jalan, `session_expired: 1` ikut di body;
- REST tanpa izin Guest: 403 `PermissionError` dengan `session_expired: 1`;
- halaman `/desk`: 301 ke login;
- halaman API non-AJAX dengan `Accept: text/html`: `respond_as_json` salah → ErrorPage 401 "Session Expired"
  (`app.py:398-403`) [S].

Semua jalur JSON dan redirect di atas identik di Karat [K] (bagian 3.8), dan sudah dikunci `auth/session_expired`
(M2). Yang tersisa untuk M4 adalah ErrorPage 401 HTML (S-HTTP-04) dan alur Desk end-to-end.

### 2.12 Boot halaman web untuk user login (`website/utils.py:get_boot_data`, S-WWW-07)

Sama dengan Guest kecuali tiga bagian [S]:

- `time_zone.user` diambil dari `User.time_zone` user sesi (fallback zona sistem);
- `apps_data.apps` dan `default_path` dari `get_apps()`, yang menyaring entri `add_to_apps_screen` dengan
  `has_permission` per user;
- `is_fc_site = 1` bila user punya role System Manager **dan** (`mock_billing_enabled()`, yaitu `developer_mode` dan
  `mock_fc_billing` di config, atau `conf.fc_communication_secret`).

Di fixture ketiga bagian itu menghasilkan nilai yang sama dengan Guest untuk user_limited, user_perm, user_website, dan
Administrator: `apps: []`, `is_fc_site: 0`, zona `Asia/Jakarta` [O] (boot web dari NotPermittedPage, web_logout, dan
404 dibandingkan).

## 3. Contoh nyata dari oracle

Secret disamarkan: `sid` → `<SID>`, token CSRF → `<CSRF>`. Header keamanan nginx, `Date`, dan `Server` dihilangkan.

### 3.1 Website User membuka `/desk`

```text
GET /desk   (Cookie sid=<SID> user_website; Accept: text/html  — sama dengan Accept: application/json + X-Requested-With)
HTTP/1.1 403 FORBIDDEN
Content-Type: text/html; charset=utf-8
Content-Length: 10855
X-Page-Name: message
X-From-Cache: False
Link: </assets/frappe/dist/css/website.bundle.KMSTKB73.css>; rel=preload; as=style,</assets/frappe/dist/js/frappe-web.bundle.Z4QAYSAD.js>; rel=preload; as=script,</website_script.js>; rel=preload; as=script,</assets/frappe/icons/lucide/icons.svg?v=1796609268.0>; rel=preload; as=fetch; crossorigin,</assets/frappe/icons/timeless/icons.svg?v=1796609268.0>; rel=preload; as=fetch; crossorigin,</assets/frappe/icons/espresso/icons.svg?v=1796609268.0>; rel=preload; as=fetch; crossorigin
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"
Set-Cookie: sid=<SID>; Expires=…; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
```

Potongan body (whitespace asli dipadatkan):

```html
<meta name="title" content="Not Permitted">…<title>Not Permitted</title>
<body frappe-session-status="logged-in" data-path="message" class="">
<div id="page-desk" data-path="None">
…<h4 class='page-card-head'>Not Permitted</h4>
<p>You are not permitted to access this page.</p>
<div><a href='/login' class='btn btn-primary btn-sm btn-block'>Login</a></div>
…frappe.boot = {"lang":"en","apps_data":{"apps":[],"is_desk_apps":1,"default_path":""},…,"time_zone":{"system":"Asia/Jakarta","user":"Asia/Jakarta"},"assets_json":{…},"sitename":"oracle.localhost","is_fc_site":0}
<script>frappe.csrf_token = "None";</script></body>
```

`/desk/kt-simple` memberi hasil sama. `/app/kt-simple` → 301 `Location: /desk/kt-simple` (`X-Page-Name:
app/kt-simple`), lalu 403. Guest di `/me` → 403 halaman pesan "You need to be logged in to access this page" dengan
tombol `href='/login?redirect-to=%2Fme'`.

### 3.2 FR-API-8

```text
GET /api/method/logout                (Guest)
HTTP/1.1 403 FORBIDDEN
Content-Type: application/json
{"exc_type":"PermissionError","_server_messages":"[\"{\\\"message\\\":\\\"Not permitted\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<EXC_ID>\\\"}\"]"}
```

Matriks [O], semuanya sama dengan Karat [K] kecuali reason phrase werkzeug (DEV-10):

| Request | Guest | user_limited / Administrator |
| --- | --- | --- |
| `GET /api/method/{logout,web_logout,upload_file,frappe.www.login.send_login_link}` | 403 di atas | 403, plus `exception`/`exc` traceback |
| `GET /api/method/frappe.handler.{logout,web_logout,upload_file}` | 403 | 403 |
| `PUT`/`DELETE`/`PATCH /api/method/logout`, sesi tanpa token | — | 403 |
| `PUT /api/method/logout`, sesi bertoken tanpa header | — | 400 `CSRFTokenError` |
| `HEAD /api/method/logout` | — | 403 tanpa body |
| `GET /?cmd=logout` (juga web_logout, upload_file, send_login_link) | 403 | — |
| `POST /` body `cmd=logout` | 200 `{"message":"No App","home_page":"/login","full_name":"Guest"}` | — |
| `GET /api/v2/method/{logout,web_logout,upload_file}` | 417 `Failed to get method logout with App logout is not installed` | — |
| `GET /api/v2/method/frappe.handler.logout` (juga web_logout, upload_file, send_login_link bertitik) | 403 `{"errors":[{"type":"PermissionError","message":"Not permitted",…}]}` | — |

Sisi POST yang diamati [O]:

```text
POST /api/method/frappe.www.login.send_login_link   (Guest; email=research-m4-nobody@example.com, redirect_to=/desk)
HTTP/1.1 200 OK
Content-Type: application/json
{}
```

Job RQ `short` dibuat. User tidak ada, jadi job berhenti di `DoesNotExistError` → `clear_messages()`. Tidak ada
Error Log maupun Email Queue (dicek ke DB). Counter rate limit `rl:frappe.www.login.send_login_link:<IP>` naik
(batas 5 per jam per IP, `rate_limit_email_link_login` = 0 → 5).

```text
POST /api/method/web_logout   (sesi user_perm, belum punya token CSRF)
HTTP/1.1 200 OK
Content-Length: 10836
X-Page-Name: message
Set-Cookie: sid=Guest; Expires=…; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=no; Path=/; SameSite=Lax
Set-Cookie: full_name=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=; Expires=<kemarin>; Path=/
Set-Cookie: system_user=; Expires=<kemarin>; Path=/
Set-Cookie: sid=; Expires=<kemarin>; Path=/
Set-Cookie: user_image=; Expires=<kemarin>; Path=/
Set-Cookie: full_name=; Expires=<kemarin>; Path=/
Set-Cookie: user_lang=; Expires=<kemarin>; Path=/
<title>Logged Out</title> … <h4 class='page-card-head'>Logged Out</h4> … <p>You have been successfully logged out</p>
```

Sesudahnya `GET /desk` dengan jar yang sama → 301 `/login?redirect-to=%2Fdesk`.

### 3.3 Shell `/desk` per user

`GET /desk/kt-simple` [O]: Administrator 174065 byte, user_limited 100997 byte, user_perm 101644 byte (selisih dari
boot). Setelah boot diganti `__BOOT__` dan token diganti `__CSRF__`:

```diff
-	<script src="/assets/frappe/dist/js/flow_launcher.bundle.4OJYS4AM.js" defer data-island="/assets/frappe/dist/flow/frappe.flow.chat.island.CkOJuTbe.js" data-island-css="/assets/frappe/dist/flow/frappe.island.BQybrvTG.css"></script></body>
+	</body>
```

user_limited dan user_perm identik satu sama lain. Boot user_limited berisi 90 key (95,6 KB), `desk_theme: "Light"`,
`lang: "en"`. `GET /` sebagai user_limited → 200 `X-Page-Name: desk` 101012 byte (shell desk lewat
`get_home_page()`).

`tabSessions.sessiondata` user_limited setelah `/desk` (token dan sid disamarkan):

```json
{"creation": "2026-12-11 09:44:08.884101", "csrf_token": "<56 hex>", "full_name": null, "lang": "en", "last_updated": "2026-12-11 09:44:09.083787", "session_expiry": "170:00:00", "session_ip": "10.0.2.1", "user": "user_limited@example.com", "user_agent": "Mozilla/5.0 … HeadlessChrome/159.0.8154.6 Safari/537.36", "user_type": "System User"}
```

Sesi yang hanya login lewat API (belum `/desk`) tidak punya `csrf_token` maupun `lang`.

### 3.4 Halaman error HTML (`app.py:handle_exception` → ErrorPage)

```text
GET /api/method/frappe.client.get_list   (Guest, Accept: text/html,application/xhtml+xml)
HTTP/1.1 403 FORBIDDEN
Content-Type: text/html; charset=utf-8
Content-Length: 11277
X-Page-Name: error
Link: </assets/frappe/dist/css/website.bundle.KMSTKB73.css>; rel=preload; as=style,…
WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"
<title>Error</title> … <h4>Not Permitted</h4> … <p>403 : You do not have enough permissions to complete the action</p>
```

`GET /api/resource/KT%20Simple/nonexistent-x` sebagai user_limited (`text/html`) → 404, 13095 byte, tanpa `Link`,
`<body … data-path="error">`, `<div id="page-error" data-path="None">`, dan blok traceback:

```html
<p>404 : The resource you are looking for is not available</p>
…<button class="btn btn-xs btn-secondary text-muted small view-error" >Show Error</button>
<div class="error-content hidden"><pre><code>Traceback (most recent call last):
  File "apps/frappe/frappe/app.py", line 134, in application
    response = frappe.api.handle(request)
…</code></pre></div>
```

`POST /desk` Administrator (sesi bertoken, tanpa header) → 400 `X-Page-Name: error`, `<p>400 : Uncaught
Exception</p>`, tanpa traceback (`flags.disable_traceback`). `/private/files/<tidak ada>` → 403 HTML werkzeug 136 byte
"You don't have permission to access this file" (bukan ErrorPage; topik File).

### 3.5 404 umum dan cache HTML

```text
GET /research-m4-nope2   (Accept: text/html)
HTTP/1.1 404 NOT FOUND
Content-Type: text/html; charset=utf-8
Content-Length: 10520            (Guest; 10572 bila sesi punya token CSRF: "None" vs 56 hex)
X-Page-Name: 404
X-From-Cache: True               (False bila cache website_page::404 kosong)
Cache-Control: private,max-age=300,stale-while-revalidate=10800
Set-Cookie: sid=Guest; …
<title>Not Found</title> … <h4>Page not found</h4> … <a href='/' class="text-muted">Back to Home</a>
```

Bukti cache bersama [O]: Guest, user_limited, user_website, dan Administrator menerima `X-From-Cache: True`, semuanya
dengan `<body frappe-session-status="logged-out" data-path="404">` dan `<div id="page-404"
data-path="files/research-m4-nonexist.txt">`, yaitu path milik request agen lain yang pertama mengisi cache. Dengan
query string (`/research-m4-nope3?x=1`): `X-From-Cache: False`, `Cache-Control: no-store,…` (`can_cache` salah).
Dengan `Accept: application/json`: tetap HTML 404.

### 3.6 Peta halaman www frappe [O]

Status dan `X-Page-Name` (Guest / user_limited / user_website):

| Path | Hasil | Renderer / sebab |
| --- | --- | --- |
| `/about`, `/contact` | 301 `Location: /404` (ketiganya) | `about.py`/`contact.py`: settings `is_disabled` → `frappe.redirect` |
| `/attribution` | 403 message / 200 (129 KB) / 200 | daftar lisensi paket Python terpasang |
| `/list`, `/billing`, `/_test`, `/KT%20Public` | 404 | `list.py` tanpa template; billing bukan FC; fixture `_test`; KT Public tanpa web view |
| `/portal` | 200 `portal` | ListPage/portal |
| `/kb/x` | 200 `portal` | `website_route_rules` → Help Article → ListPage |
| `/printview` | 200 (1984 byte) | `printview.html` |
| `/printpreview` | 500 `error` | `printpreview.py` tanpa argumen |
| `/KT%20Simple/kt-simple-seed-1` | 403 message / 200 `printview` / 403 | PrintPage |
| `/qrcode` | 403 message | 2FA |
| `/third_party_apps` | 403 message / 200 / 200 | OAuth provider |
| `/update-password` | 200 | reset/ubah password |
| `/complete_signup` | 200 | signup sosial |
| `/confirm_workflow_action`, `/modified_doc_alert` | 200 | workflow/email |
| `/studio` | 200 (1432 byte) | Studio SPA (membuat token CSRF) |
| `/flow` | 301 `/login?redirect-to=%2Fflow` / 403 / 403 | Flow (membuat token CSRF) |
| `/robots.txt` | 200 body kosong, `X-Page-Name: robots.txt` | Website Settings `robots_txt` |
| `/sitemap.xml` | 200 (111 byte) | `sitemap.py` |
| `/message`, `/error`, `/404` | 200 | template langsung |
| `/me` | 403 message / 200 `me` / 200 `me` | `me.py` |
| `/profile` | 403 message / 200 `me` / 200 `me` | `website_route_rules` `/profile` → `me` |
| `/logout` | 200 `logout` | `logout.html` |
| `/request-data`, `/update-profile`, `/request-for-account-deletion` | 301 ke `/<route>/new` | WebFormPage (Web Form standar terbit) |
| `/index` | `login` / `desk` / `me` | `get_home_page()` |

### 3.7 `respond_as_web_page` di jalur Link search (FR-DESK-5)

```text
GET /api/method/frappe.desk.search.search_link?doctype=KT%20Simple&txt=&query=frappe.nope.nothing
    (user_limited; Accept: application/json; X-Requested-With: XMLHttpRequest)
HTTP/1.1 404 NOT FOUND
Content-Type: text/html; charset=utf-8
X-Page-Name: message
<title>Invalid Method</title> … <p>Method not found</p>
```

### 3.8 Kedaluwarsa sesi (sid tak dikenal) [O = K]

```text
GET /api/method/frappe.auth.get_logged_user   (Cookie: sid=0123…67; X-Requested-With: XMLHttpRequest)
HTTP/1.1 401 UNAUTHORIZED
Content-Type: application/json
WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"
Set-Cookie: sid=Guest; …   system_user=no   full_name=Guest   user_id=Guest   user_lang=en
Set-Cookie: user_id=; Expires=<kemarin>   … (enam cookie dihapus)
{"session_expired":1,"exc_type":"SessionExpired"}
```

`GET /desk` dengan sid yang sama → 301 `/login?redirect-to=%2Fdesk` dengan cookie yang sama.
`POST /api/method/logout` → 200 `{"session_expired":1,"message":"No App","home_page":"/login","full_name":"Guest"}`.

### 3.9 `frappe.sessions.clear`

```text
POST /api/method/frappe.sessions.clear   (user_limited, X-Frappe-CSRF-Token: <CSRF>)
HTTP/1.1 200 OK
{"message":"Cache Cleared"}
```

Tanpa header token → 400 `CSRFTokenError`. `GET` → 200 `{"message":"Cache Cleared"}`.

## 4. Keadaan Karat sekarang

### 4.1 Yang sudah nyata [K]

- `/login` Guest (byte-identik), `/login` user login (redirect, termasuk `Location: me` Website User),
  `/website_script.js`, `/desk` Guest (301), `/desk` Administrator (shell + boot rekaman + CSRF commit), `/`
  Guest (halaman login), `/app*`/`/apps` (hook `website_redirects`), rewrite nginx slash dan `.html`
  (`crates/karat-desk/src/www/`, `crates/karat-http/src/nginx.rs`).
- Login API untuk keempat user uji (`home_page` sama), logout, kedaluwarsa sesi (semua bentuk JSON/cookie di
  3.8), CSRF (`karat-auth/src/csrf.rs`, termasuk `ignore_csrf`, `allowed_referrers`, `csrf_token` di form), cabang
  `pathname`/`frappe.session.data.user_type` Website User di `www/desk.rs` (melempar `PermissionError`).
- FR-API-8 sisi tolak (bagian 3.2), lewat `pymodule.rs:unported` yang membaca `methods=[...]` dari teks dekorator
  (S-HTTP-02). `logout` terdaftar eksplisit `MethodSpec::new("frappe.handler.logout").methods(&["POST"]).allow_guest()`
  (`karat-auth/src/lib.rs:register`).

### 4.2 Yang stub (ID `docs/stubs.md`) atau D-4 [K]

| Jalur | Karat sekarang | Stub |
| --- | --- | --- |
| `/desk`, `/desk/*`, `/` sebagai user_limited/user_perm | 501 "Karat M1: boot Desk untuk keadaan di luar rekaman stub S-BOOT (user user_limited@example.com (rekaman Administrator))" | S-BOOT-01 (guard) |
| `/desk` Website User | 403 HTML minimal 152 byte (`response.rs:error_page`) | S-HTTP-04 (dan S-WWW-01 untuk NotPermittedPage) |
| HTML error untuk request non-AJAX (`/api/...` `Accept: text/html`, POST `/desk` tanpa token) | HTML minimal `<title>403 Not Permitted</title>`/`400 Server Error` | S-HTTP-04 |
| `/me`, `/profile`, `/logout` (www), path tak dikenal, `/robots.txt`, halaman www lain | 501 "Karat M1: halaman web /<path>" | S-WWW-01 |
| Boot web untuk user login (halaman apa pun selain `/desk` saat login) | 501 "boot halaman web untuk user login" | S-WWW-07 |
| `POST web_logout` | 501 "Karat M1: method web_logout" | S-HTTP-02 (jalur method belum di-port) |
| `POST frappe.www.login.send_login_link` | 501 | S-HTTP-02 |
| `frappe.sessions.clear` (menu Reload) | 501 "Karat M1: method frappe.sessions.clear" | S-HTTP-02 |
| `respond_as_web_page` / `response.type = "page"` | tidak ada | (belum ada stub, tidak terjangkau) |
| Exception boot → `SessionBootFailed` | D-4 tetap 501, error DB 500 | S-BOOT-26 |
| Footer Website Settings berisi, top bar | D-4 `/login` | S-WWW-02, S-WWW-04 |
| Hook `website_context`/`update_website_context` | D-4 | S-WWW-05 |
| Pola redirect Python tak didukung `regex` | D-4 | S-WWW-09 |
| Website Route Meta ada | D-4 | S-WWW-10 |
| `/backups*`, `/.well-known/*` | D-4 | S-HTTP-06 |

Playwright terhadap Karat [K]: user_limited berhenti di `GET /desk` 501 (`frappe is not defined`). Website User:
`/me` 501 setelah login, `/desk/kt-simple` 403 HTML minimal, `/logout` 501 tanpa redirect.

### 4.3 Yang salah atau berisiko

- `www/desk.rs` melempar `ctx.throw(PermissionError)` untuk Website User. Exception itu lolos ke
  `pipeline.rs:handle_exception` (jalur `app.py`), sedangkan upstream menangkapnya di `serve.py` → NotPermittedPage.
  Status sama (403), tetapi body, `X-Page-Name`, dan `Link` salah. Begitu ErrorPage ada, perbedaannya tetap terlihat
  bila pemetaan `serve.py` tidak di-port: ErrorPage 403 "You do not have enough permissions…" vs NotPermittedPage
  "You are not permitted to access this page.".
- `login.rs:render` mengisi `pathname` = endpoint. Itu benar untuk `/login` lewat `resolve_path`. Mesin umum perlu
  meniru `frappe.local.path`, yaitu `None` untuk jalur hardcode `desk` dan untuk ErrorPage dari `app.py`.
- `response.rs:respond_as_json` sudah benar. ErrorPage nanti harus dipanggil hanya di cabang non-JSON.

## 5. Kebutuhan M4

### 5.1 Wajib nyata

| # | Kebutuhan | Acuan | Catatan |
| --- | --- | --- | --- |
| W1 | `/desk`, `/desk/*`, `/` untuk System User non-Administrator: shell `www/desk.html` dengan boot nyata, CSRF dibuat dan di-commit | FR-DESK-1 `SPEC.md:349`, acceptance 1 `SPEC.md:546`, `write/api/csrf_user_desk` | Bagian shell sudah ada. Boot = topik boot (S-BOOT-01..13, 22). Tidak ada kode CSRF baru |
| W2 | Mesin website umum: `serve.get_response` + pemetaan exception `serve.py:handle_exception` (+ `handle_does_not_exist_error`), `PathResolver` lengkap (bagian 2.2) dengan `can_render` semua renderer, `TemplatePage` umum (pymodule registry, colocated, `set_user_info`, metatags, `cache_html` versi DEV), `RedirectPage`, `NotFoundPage`, `NotPermittedPage`, `ErrorPage`, `StaticPage` | FR-DESK-1, penghapusan S-WWW-01 (M4) | Renderer yang `can_render` tetapi non-goal atau ditunda tetap D-4 (5.2) |
| W3 | Halaman `404`, `error`, `message`, `logout`, `me` (+ aturan `/profile` → `me`) dengan `get_context` Rust | S-WWW-01 | `/me` adalah beranda Website User setelah login dan `/` Website User. `/logout` dipakai Website User dan tautan `post_login` |
| W4 | `app.py:handle_exception` cabang HTML → ErrorPage (judul per status, traceback bila `is_traceback_allowed`) | S-HTTP-04 (M4) | Teks traceback = teks `exc` Karat, di-escape `<`/`>` |
| W5 | `respond_as_web_page` + `build_response` tipe `page` (`as_page`) di `karat-http`; tipe `redirect` (`werkzeug.redirect(response.location)`) sekalian | FR-API-8 (`web_logout`), FR-DESK-5 (`search_link` query tak valid) | Antarmuka untuk topik search |
| W6 | `web_logout` (POST, allow_guest): logout + commit + halaman "Logged Out" | FR-API-8 `SPEC.md:343` | |
| W7 | `send_login_link` terdaftar eksplisit (`methods=["POST"]`, `allow_guest`): cabang `login_with_email_link` mati → `{}` nyata; cabang hidup D-4 (5.2) | FR-API-8 | Menghapus ketergantungan pada heuristik S-HTTP-02 untuk endpoint FR-API-8 |
| W8 | Skenario difftest FR-API-8 (matriks 3.2) | FR-API-8, acceptance DoD | Belum ada sama sekali |
| W9 | Boot web untuk user login (`get_boot_data`: `time_zone.user`, `is_fc_site`, `get_apps` per user) | S-WWW-07 (M4) | Dipakai semua halaman web di W3/W4 bila sesi login |
| W10 | `SessionBootFailed` (`desk.py:20-47`): bungkus error boot jadi ErrorPage 500 (+ judul migrasi bila MariaDB 1146/1054 di rantai sebab). D-4 tidak dibungkus | S-BOOT-26 (tanpa jangkar, ADR 0003) | Murah setelah W4 |
| W11 | `frappe.sessions.clear` (menu Reload Desk) | FR-DESK-6 (sidebar) `SPEC.md:354`, syarat (4) E-15 | `karat_auth::session::clear_user_cache` sudah ada (`session.rs:253`, port `cache_manager.py:92-104` dengan 17 `user_cache_keys` `:59-77`); tinggal handler ±25 baris |
| W12 | Website Route Meta (`MetaTags.set_metatags_from_website_route_meta`) | S-WWW-10 ("dinilai di rencana M4") | Murah (child `Website Meta Tag`), menghapus satu baris tanpa jangkar |
| W13 | E2E Playwright user_limited: login, `/desk`, logout lewat menu, login ulang; Website User: `/me`, `/desk` 403, `/logout`; kedaluwarsa sesi | acceptance 1, syarat (4) E-15 | Bagian 7.3 |

### 5.2 Boleh ditunda (dengan jangkar)

| Bagian | Perilaku Karat setelah M4 | Jangkar | Alasan |
| --- | --- | --- | --- |
| PrintPage (`/<DocType>/<name>`), `/printview`, `/printpreview` | D-4 | M6, `SPEC.md:361` (FR-DESK-13) | Print view HTML |
| `/confirm_workflow_action` | D-4 | M6, `SPEC.md:359` (FR-DESK-11) | Workflow |
| `/update-password` | D-4 | M5, `SPEC.md:357` (FR-DESK-9, pengelolaan User) | Ubah/reset password; tautan email reset butuh email M6 (`SPEC.md:370`) |
| `/third_party_apps`, `/.well-known/*` (S-HTTP-06), `/qrcode`, `/complete_signup` | D-4 | M7, `SPEC.md:81` (OAuth provider, 2FA, social login) | |
| `/backups*` (S-HTTP-06) | D-4 | M5, `SPEC.md:396` (FR-CLI-9 backup) | `download_backup` butuh file backup |
| `send_login_link` cabang hidup (`login_with_email_link=1`: enqueue `_send_login_link`, rate limit 5/jam/IP), `login_via_key` | D-4 | M6, `SPEC.md:370` (FR-JOB-4) dan `SPEC.md:412` (Email Queue); rate limit M5 `SPEC.md:330` | Butuh antrean job dan email. Tombol "Login with Email Link" tampil di oracle |
| Hook `website_path_resolver`, `website_context`, `update_website_context`, `base_template_map`, `page_renderer` app lain (S-WWW-05) | D-4 | "Saat app" (D-12) | frappe dan karat_fixtures tidak mendefinisikannya, kecuali `page_renderer` Studio (lihat baris non-goal) |
| Non-goal modul website (`SPEC.md:69-75`): WebFormPage, DocumentPage (Web Page, Help Article, dynamic route), ListPage/portal (`/portal`, `/kb/*`), StudioAppRenderer, `/studio`, `/flow`, `/billing`, `/about`, `/contact`, `/sitemap.xml`, `/attribution`, `update_toc`, halaman `.md` | D-4 tetap (fail-closed) | Tidak ada jangkar E-15 yang cocok, lihat pertanyaan Q-W1 | Non-goal SPEC. Usulan: DEV baru "modul website non-goal: D-4 permanen", dengan persetujuan user |
| Footer/top bar Website Settings berisi (S-WWW-02, S-WWW-04) | D-4 di `/login` | Tanpa jangkar; usulan pengecualian biaya bernama (Q-W2) | Hanya `/login` yang memakai blok footer/navbar (`404`/`error`/`message`/`me`/`logout` mengosongkannya). Port penuh butuh render `footer.html` + serializer setara BeautifulSoup `html.parser` (~400–600 baris) |
| Pola redirect lookaround/backreference (S-WWW-09) | D-4 | Tanpa jangkar; pengecualian biaya atau non-goal (Route Redirect = konfigurasi modul website) | Butuh `fancy-regex` (dependency baru) dan semantik `$` Python tetap berbeda |
| Cache HTML halaman web (`cache_html`, `website_404`) | Tidak di-cache: `X-From-Cache: False` selalu, HTML dirender per request | DEV baru (bagian 6 butir 1) | Bug upstream nondeterministik. `Cache-Control` tetap ditiru |
| `/robots.txt` | Disarankan port (±20 baris, `robots.py`), boleh ikut non-goal | — | Murah, sering diminta bot |

### 5.3 Baris stub yang terhapus atau terpecah

- **S-HTTP-04**: dihapus (W4).
- **S-WWW-01**: bagian M4 dihapus (W2, W3). Sisanya dipecah menjadi:
  - (a) **S-WWW-12** (usulan) "halaman www ber-jangkar": PrintPage/printview/printpreview M6 `SPEC.md:361`,
    `confirm_workflow_action` M6 `SPEC.md:359`, `update-password` M5 `SPEC.md:357`, `third_party_apps`/`qrcode`/
    `complete_signup` M7 `SPEC.md:81`. Pola penulisan per bagian seperti S-HTTP-21.
  - (b) non-goal website: DEV baru, atau baris "M7 (dinilai; non-goal `SPEC.md:74`)" bila user memilih menambah
    non-goal ke daftar jangkar E-15 (Q-W1).
  - (c) hook app lain → ikut S-WWW-05 "Saat app".
- **S-WWW-07**: dihapus (W9).
- **S-BOOT-26**: dihapus (W10).
- **S-WWW-10**: dihapus (W12).
- **S-WWW-05**: "Dihapus di" diganti "Saat app (D-12)" (jangkar sah E-15).
- **S-WWW-02/04/09**: pengecualian biaya bernama di ADR 0003 (Q-W2), kecuali user memilih port.
- **S-HTTP-06**: dipecah. `/private/files` → topik File (M4, FR-API-6, hilang di M4); `/backups` → M5
  `SPEC.md:396`; `/.well-known` → M7 `SPEC.md:81`.
- **Baris baru** (usulan) **S-AUTH-15**: `send_login_link`/`login_via_key` cabang email → M6 `SPEC.md:370`,
  `SPEC.md:412`. Guard: `login_with_email_link` System Settings (oracle 1); D-4 fail-closed.
- S-HTTP-02 tidak berubah, tetapi FR-API-8 tidak lagi bergantung padanya (W6, W7).
- Catatan untuk S-HTTP lain yang "dinilai di rencana M4" di ADR 0003 [S, belum diverifikasi oracle]:
  - **S-HTTP-08**: `log_api_requests` upstream memakai `doc.deferred_insert()` (`api/__init__.py:47-56`), yang di
    Karat sudah nyata sampai Redis (S-MISC-04). Port ±15 baris membuat perilaku setara oracle (scheduler oracle mati),
    lalu baris berjangkar ke S-MISC-04/FR-JOB-3 `SPEC.md:369`.
  - **S-HTTP-13**: bagian `rate_limit` berjangkar `SPEC.md:330`. CORS/`monitor`/`read_from_replica` perlu dijadikan
    fail-closed atau di-port oleh pemilik pipeline.
  - **S-HTTP-19**: MCP = non-goal, ikut keputusan Q-W1.

### 5.4 Kebutuhan fixture v4

Tidak ada yang wajib untuk topik ini. Usulan opsional, digabung ke jendela fixture v4:

1. Satu baris `Website Route Meta` untuk route `me` (meta tag `description`) untuk menguji W12 tanpa mengubah HTML
   `/login` yang dibandingkan byte demi byte oleh `www/login`.
2. `User.time_zone` user_website diubah ke zona selain sistem (misalnya `Asia/Makassar`) untuk menguji
   `time_zone.user` boot web (W9). Cek dampaknya ke `auth/login_website_user` dan `read/perm/website_shared`.
3. Tidak menambah Web Page/Web Form: non-goal, dan Web Form standar sudah ada untuk menguji guard `can_render`.

## 6. Jebakan, kasus tepi, dan bug upstream

1. **Cache HTML 404 lintas user** (3.5): HTML membawa `data-path` dan `frappe-session-status` milik request pertama,
   dan `website_404` membuat path yang belakangan valid tetap 404 sampai cache dibersihkan. Usulan DEV: Karat tidak
   meng-cache. Konsekuensi di difftest: `X-From-Cache` dan isi HTML 404 oracle bergantung riwayat Redis oracle (agen
   paralel ikut mengisinya), jadi bandingkan header secara ketat di satu langkah dan HTML di langkah lain ber-
   `deviation`. Self-check tetap stabil karena kedua putaran membaca cache yang sama.
2. **`Cache-Control` 404 bergantung query string**: tanpa query `private,max-age=300,…`, dengan query
   `no-store,…` (`can_cache`). Ini juga berlaku untuk halaman yang tidak `no_cache` lainnya (`robots.txt`).
3. **`pathname`/`data-path="None"`**: jalur hardcode `desk` dan ErrorPage dari `app.py` tidak pernah mengisi
   `frappe.local.path`. Untuk NotPermittedPage di `/desk`, `id="page-desk"` (nama endpoint asal), tetapi `<body
   data-path="message">` (path renderer). Untuk web_logout: `id="page-message" data-path="message"`.
4. **Halaman website selalu HTML**, walau XHR (3.1, 3.5). Jangan memilih JSON berdasarkan `Accept` di jalur
   `serve.py`.
5. **Traceback Python di ErrorPage untuk System User** (termasuk user_limited). Karat tidak bisa menghasilkan
   traceback yang sama. Struktur blok (tombol "Show Error" + `<pre><code>`) wajib sama, dan isinya dinormalisasi
   harness (bagian 7.2). Pemicunya `allow_error_traceback` di System Settings oracle.
6. **`Location: me` relatif** untuk Website User di `/login` (`get_home_page()` tanpa slash). Sudah ditiru. Jangan
   "dirapikan".
7. **Rate limit `send_login_link`** 5 per jam per IP (`X-Forwarded-For` → IP gateway docker `10.0.2.1` untuk semua
   klien lokal). Skenario POST `send_login_link` terhadap oracle menghabiskan kuota bersama, sehingga run difftest
   ke-6 dalam satu jam mendapat 429. Jangan buat skenario POST cabang hidup sampai M6, dan pakai email
   `research-*` yang tidak ada agar job tidak mengirim email.
8. **CSRF dibuat sesudah boot**: Karat tidak boleh membuat token sebelum boot hanya demi `csrf_user_desk`, karena
   upstream tidak membuat token bila boot gagal.
9. **Website User tidak pernah punya token CSRF** (kecuali sesudah `/studio` atau `/flow`). POST Website User tidak
   diperiksa CSRF. Jangan "memperketat".
10. **`frappe.sessions.clear` lewat GET menulis DB dan commit** (`Session.update(force=True)` commit eksplisit).
    Karat harus mengikuti `commit_and_chain` seperti CSRF `/desk`, bukan aturan "GET di-rollback".
11. **NotPermittedPage memakai `self.name` endpoint asal** untuk container (`page-desk`) tetapi template dan
    `X-Page-Name` `message`. Pesan diambil dari `cstr(exception)` (teks `frappe.throw`), dan `_server_messages` tidak
    ikut di HTML.
12. **`DoesNotExistError` di renderer website** diubah jadi `PermissionError` (→ NotPermittedPage) bila user tidak
    punya izin DocType-nya (`handle_does_not_exist_error`). Kalau punya izin → ErrorPage 404 (`http_status_code`
    `DoesNotExistError` = 404).
13. **Route website dapat dibajak data** (m1/www.md §6.10): `can_render` WebFormPage/DocumentPage dicek **sebelum**
    TemplatePage. Guard Karat wajib memeriksa Web Form terbit, dokumen web-view terbit, dan Web Page dynamic route
    sebelum merender TemplatePage atau 404. Bila salah satunya cocok → D-4 non-goal, jangan 404. Di snapshot ada tiga
    Web Form terbit (`update-profile`, `request-data`, `request-for-account-deletion`).
14. **`PrintPage.can_render` sensitif huruf**: `frappe.db.exists("DocType", a, True) == a` membandingkan nama
    tersimpan dengan segmen path apa adanya. `/kt simple/x` tidak cocok, `/KT Simple/x` cocok.
15. **`about.py`/`contact.py` me-redirect ke `/404`** dengan 301 (`frappe.redirect`). Itu perilaku modul website
    non-goal. Karat D-4.
16. **`get_sidebar_items` dihitung untuk setiap TemplatePage** dan mengisi cache `portal_menu_items` per user,
    walau tidak dicetak bila `show_sidebar` salah. Karat cukup menghitungnya bila `show_sidebar` (non-goal, D-4 di
    override `web.html`). Untuk halaman M4 hasilnya tidak terlihat.
17. **`/printpreview` 500 di oracle** (argumen hilang) dan `/attribution` 129 KB berisi paket Python. Keduanya di
    luar M4. Jangan dijadikan skenario bergerbang M4.
18. **Fungsi Jinja ber-DB di template** (`me.html` memanggil `frappe.db.get_single_value("Website Settings",
    "show_account_deletion_link")`, `avatar_macro.html` memanggil `frappe.utils.get_user_info_for_avatar`).
    minijinja sinkron, DB Karat async. Nilainya harus di-prefetch oleh `get_context` Rust. Panggilan di luar daftar
    prefetch → D-4, bukan nilai kosong diam-diam.
19. **Reason phrase** (`FORBIDDEN` vs `Forbidden`) sudah DEV-10. Tidak perlu tindakan.
20. **Error console 403 di Chromium** untuk Website User di `/desk` juga muncul di oracle. E2E Website User perlu
    daftar pengecualian eksplisit (URL + status), bukan melonggarkan `watchErrors` umum. Hal yang sama berlaku untuk
    401 dan `pageerror` "Object" pada alur sesi kedaluwarsa.

## 7. Usulan desain Rust, skenario, dan uji

### 7.1 Desain di atas crate yang ada

**`karat-http`**

- `Registry::page_renderer(fn(&mut Ctx, route: &str, status: Option<u16>, exc: Option<&FrappeError>) ->
  BoxFuture<FrappeResult<Response>>)`: titik injeksi yang diisi `karat-desk`, karena `karat-http` tidak boleh
  bergantung pada `karat-desk`. Dipakai oleh:
  - `response.rs:error_page` (S-HTTP-04) → `page_renderer("error", status, Some(err))` dengan judul/pesan tabel 2.1.
    Bila render ErrorPage sendiri gagal, ikuti upstream: exception lolos → `gunicorn::internal_error()` (jalur
    `uncaught` yang sudah ada).
  - `build_json` → `build_response(ctx)`: bila `ctx.response["type"] == "page"`, panggil
    `page_renderer(route, http_status_code)`. Tipe `redirect` → 302 `Location` `response.location`.
- `karat_core`/`karat-http`: `respond_as_web_page(ctx, title, html, opts)` mengisi `ctx.local.message_title`,
  `message`, `response.type/route/context/http_status_code`, `no_cache`. Logika `indicator_color` mengikuti
  `__init__.py:1306-1324`.

**`karat-desk::www`** (modul baru di bawah `crates/karat-desk/src/www/`)

- `serve.rs`: `get_response(ctx, path, status)` = `resolver::resolve` + `render`, lalu
  `handle_exception` (`serve.py:26-37`) dengan `handle_does_not_exist_error` (fungsi yang sama dengan
  `pipeline.rs`). `mod.rs:serve` memanggil ini. Error D-4 (`NotImplementedError`) **tidak** ditangkap jadi
  ErrorPage, supaya 501 tetap terlihat (fail-closed).
- `resolver.rs`: port `PathResolver.resolve` (2.2). Pencocok aturan werkzeug kecil untuk `<name>` dan
  `<path:name>` (hanya bentuk yang dipakai hook frappe dan route DocType web-view). `_is_frappe_test_fixture` dari
  `var/apps`. `can_render` per renderer:
  - Studio App (`SELECT name FROM tabStudio App WHERE route=?`);
  - StaticPage (biner di `<app>/www`; port penuh, sederhana);
  - Web Form terbit (`get_published_web_forms` + pola rute);
  - DocumentPage (`has_web_view` + `route` + field terbit; Web Page `dynamic_route`);
  - TemplatePage (filesystem);
  - PrintPage (`exists("DocType", a)` persis);
  - ListPage (`has_web_view` atau modul `get_list_context`: dicek dari teks source seperti `pymodule.rs`).

  Renderer yang bisa merender tetapi belum di-port → D-4 dengan ID stub/DEV dari 5.2.
- `template_page.rs`: `TemplatePage` umum. `set_template_path` (app terbalik, folder `www` dan `templates/pages`,
  lima opsi akhiran, lewati biner), `set_pymodule` → `PageModules` (registri Rust: `{"login", "desk",
  "website_script", "404", "error", "message", "logout", "me", "robots"?}` → `PageModule { no_cache,
  base_template_path, template, sitemap, condition_field, get_context }`). Status modul seperti ADR 0004:
  `Ported`, `Plain` (tanpa `.py`), `Unported` (ada `.py` tetapi belum di-port → D-4). Lalu frontmatter dan `.md`
  (D-4 non-goal), `load_colocated_files`, `set_properties_from_source` (`extract_title`, `base_template` dari
  komentar), `post_process_context` (`set_user_info`, metatags + Website Route Meta W12, `base_template_path`,
  `title_prefix`, `set_missing_values` dengan `pathname` dari `ctx.local.path: Option<String>`), render, lalu
  `update_toc` (D-4 non-goal bila `{index}`/`{next}`). `login.rs` dan `desk.rs` dipindah menjadi `PageModule`
  sehingga jalurnya satu.
- `pages/{not_found,not_permitted,error,message,logout,me}.rs`: subkelas 2.4 dan `get_context` (`message.py`:
  `local.message*`, `form_dict.id` → cache `message_id:` (D-4 bila ada, tidak dipakai M4), `clean_html(title/message)`;
  `me.py`: Guest → PermissionError, `current_user`, `is_portal_user`).
- `cache.rs`: keputusan `Cache-Control` `private,max-age=300,stale-while-revalidate=10800` = `can_cache(no_cache)`
  (`developer_mode`, `disable_website_cache`, `local.no_cache`, query string). Tanpa penyimpanan HTML (DEV).
- `settings.rs:get_boot_data`: hapus cabang S-WWW-07. `is_fc_site` = role System Manager dan
  (`developer_mode && mock_fc_billing` atau `fc_communication_secret`); `time_zone.user` = `User.time_zone` atau zona
  sistem.
- `env.rs`: global baru `frappe.db.get_single_value` dan `frappe.utils.get_user_info_for_avatar` sebagai objek yang
  membaca peta prefetch dari konteks (D-4 di luar peta), serta `frappe.utils.get_abbr` (port murni).
- `desk.rs`: Website User → `PermissionError` dilempar ke `serve.rs` (NotPermittedPage). `session_boot` membungkus
  error non-D-4 menjadi `SessionBootFailed` (W10); cek `is_missing_table_or_column` pada kode MariaDB 1146/1054 di
  rantai `FrappeError::source`.

**`karat-auth`**

- `web_logout` (`MethodSpec::new("frappe.handler.web_logout").methods(&["POST"]).allow_guest()`, alias
  `web_logout`): `login::logout`, `commit_and_chain`, `respond_as_web_page(...)`.
- `frappe.www.login.send_login_link` (POST, allow_guest): `login_with_email_link` mati → `Ok(None)`. Hidup →
  `// STUB S-AUTH-15` D-4. Parameter `email: str` dan `redirect_to` divalidasi seperti `@whitelist` (typing) sebelum
  D-4.
- `frappe.sessions.clear` (`@whitelist()`, semua method): `session::update(ctx, true)` (commit seperti CSRF
  `/desk`), `session::clear_user_cache(ctx, user)` yang sudah ada, `message = "Cache Cleared"`.
  `clear_notifications(user)` upstream tidak punya padanan karena Karat tidak menyimpan hitungan notifikasi di
  Redis (komentar `session.rs:248-252`).

### 7.2 Harness difftest

- Normalizer baru `traceback_html` (`crates/karat-difftest/src/normalize.rs`): di body HTML ErrorPage, isi
  `<div class="error-content hidden">\s*<pre><code>…</code></pre>` diganti `<TRACEBACK>` di `raw`. Ini padanan
  "isi `exc` diabaikan" (SPEC normalisasi). Unit test di `normalize.rs`, catat di `docs/difftest.md` bagian
  Normalisasi.
- Opsional: akar turunan `web_boot` (JSON `frappe.boot = …\n\t\t// for backward` di halaman web) agar boot web bisa
  dibandingkan per key seperti `boot` Desk. `www/login` sekarang cukup memakai `raw` karena boot web deterministik.

### 7.3 Skenario difftest yang diusulkan

| File | Milestone | Isi singkat |
| --- | --- | --- |
| `scenarios/www/desk_user_limited.yaml` | M4 | `as: user_limited`: `GET /desk` (status, `content-type`, `x-page-name`, `link`, `cache-control`, `set-cookie`, `shell`, `boot.$keys`, `boot` dengan `unordered` seperti `www/desk_boot`), `/desk/kt-simple`, `/desk/karat-fixtures/kt-simple/new-kt-simple-1`, `GET /` (`x-page-name: desk`), `/app/kt-simple?x=1` 301, `/login` 301 `/desk`; `db_check` `tabUser` (`last_known_versions`) |
| `scenarios/www/desk_user_perm.yaml` | M4 | Sama untuk user_perm (User Permission memengaruhi boot) |
| `scenarios/www/desk_website_user.yaml` | M4 | `as: user_website`: `/desk`, `/desk/kt-simple`, `/desk` dengan `Accept: application/json` + XHR, `POST /desk/kt-simple` → 403 NotPermittedPage (`status`, `x-page-name`, `link`, `www-authenticate`, `raw`); `/app/x` 301; `/login` → `Location: me`; `/login?redirect-to=/desk` |
| `scenarios/www/website_user_pages.yaml` | M4 | `as: user_website`: `GET /` dan `/me` (200 `me`), `/profile` (200 `me`), `/logout` (200), `POST /` `cmd=logout` (cookies) |
| `scenarios/www/guest_pages.yaml` | M4 | Guest: `/me` 403 (`redirect-to=%2Fme`), `/logout` 200, `/message?title=a&message=<b>x</b>` (clean_html), `/error` 200, `/404` 200, `/_test` 404, `/list` 404, `/index` (login) |
| `scenarios/www/not_found.yaml` | M4 | Guest dan `as: user_limited`: `/research-m4-404` → langkah header ketat (`status`, `x-page-name`, `cache-control`, `content-type`, `link`), langkah `raw` ber-`deviation: DEV-NN` (cache HTML); `/research-m4-404?x=1` (`cache-control` no-store, `x-from-cache: False`, `raw` ketat); `Accept: application/json` tetap HTML |
| `scenarios/www/error_page.yaml` | M4 | ErrorPage `app.py`: Guest `GET /api/method/frappe.client.get_list` (`text/html`) 403; `as: user_limited` `GET /api/resource/KT Simple/nonexistent-x` 404 (traceback dinormalisasi); Administrator `POST /desk` tanpa token 400; sid basi `GET /api/method/frappe.auth.get_logged_user` (`text/html`, tanpa XHR) 401 "Session Expired" |
| `scenarios/read/api/post_only_methods.yaml` | M4 | FR-API-8 Guest: matriks 3.2 (nama pendek, bertitik, v2 pendek 417, v2 bertitik 403, `?cmd=`, HEAD), `expect_same: [status, raw, headers.content-type]` |
| `scenarios/read/api/post_only_methods_user.yaml` | M4 | `as: user_limited`: GET keempatnya 403 (`exc` diabaikan), PUT/DELETE/PATCH `logout` 403 sebelum `/desk`; sesudah `GET /desk`, PUT `logout` 400 `CSRFTokenError` (urutan CSRF sebelum method) |
| `scenarios/write/api/web_logout.yaml` | M4 | Guest `POST web_logout` (`raw`, cookies multiset, `x-page-name`); `as: user_limited`: `/desk` (capture CSRF), POST tanpa token 400, POST dengan token 200 halaman "Logged Out", lalu `GET /desk` 301; `db_check` `tabActivity Log` (`logout_feed`, `activity_log/feed.py:17-20`: subject `"{0} logged out: {1}"`, `operation` `Logout`) dan `tabSessions` sesuai K14 |
| `scenarios/write/api/sessions_clear.yaml` | M4 | `as: user_limited`: `/desk`, POST `frappe.sessions.clear` dengan token → `Cache Cleared`, tanpa token 400, GET 200 |
| `scenarios/desk/logout_user_limited.yaml` | M4 | Header Desk (`X-Frappe-CMD`, XHR, Origin): `/desk`, POST `logout` dengan token, `GET /login` (halaman Guest), `GET /desk` 301 |
| `scenarios/desk/session_expired_desk.yaml` | M4 | `as: user_limited`: `/desk` (capture `sid` dan CSRF), POST `logout`, lalu dengan `Cookie: sid=${sid}` lama: XHR `getdoctype` 401 `session_expired`, `GET /desk/kt-simple` 301 `redirect-to=%2Fdesk%2Fkt-simple`, `GET /login?redirect-to=…` (halaman login Guest) |
| `scenarios/www/search_link_page.yaml` (milik topik search) | M4 | `search_link` dengan `query` tak valid → 404 HTML `message` "Invalid Method"; bergantung W5 |
| `scenarios/www/print_page.yaml` | M6 | `/KT%20Simple/kt-simple-seed-1` per user (Guest 403, user_limited printview). Ditulis sekarang, di luar gerbang |

`write/api/csrf_user_desk.yaml` (sudah ada) lulus tanpa perubahan setelah W1. Jangan mengubah skenarionya.

### 7.4 E2E Playwright

Spec baru di `e2e/tests/`, dijalankan terhadap oracle dan Karat:

- `www-user-limited.spec.ts`: login UI user_limited → `/desk` tanpa error console dan tanpa respons ≥ 500 (penghitung
  `watchErrors`); `frappe.csrf_token` 56 hex; menu sidebar → Logout → konfirmasi "Yes" → URL `/login`; login ulang
  dengan `?redirect-to=/desk/kt-simple` → URL `/desk/kt-simple`.
- `www-website-user.spec.ts`: login UI user_website → URL `/me`, judul "My Account"; `goto /desk/kt-simple` → judul
  "Not Permitted" (pengecualian eksplisit: satu error console resource 403 untuk URL itu); `goto /logout` → URL
  `/login`.
- `www-session-expired.spec.ts`: user_limited login; sesi dihapus lewat `request.post("/api/method/logout")` dari
  context lain dengan sid sama; `frappe.set_route("List", "KT Simple")` → dialog "Session Expired"; Escape → URL
  `/login?redirect-to=%2Fdesk%2Fkt-simple`. Pengecualian eksplisit: error console 401 dan `pageerror` "Object", karena
  oracle juga menghasilkannya.

Skrip prototipe yang dipakai riset ini ada di
`/tmp/claude-1001/s/655688306844/scratchpad/m4-plan/www/pw/flow.mjs` (scratch, bukan repo).

### 7.5 Unit test

- `resolver`: urutan renderer (guard Web Form/Web Page sebelum TemplatePage); `/profile` → `me`, `/kb/x` → Help Article
  (D-4); `_test` → 404 tanpa `developer_mode`; `desk/*` tanpa `local.path`; `PrintPage` sensitif huruf.
- `template_page`: `set_template_path` (lima opsi, app terbalik, lewati biner); `set_pymodule` (`-` → `_`);
  `PageModule` Unported → D-4.
- `cache`: matriks `can_cache` (dev mode, query string, `no_cache`, `local.no_cache`).
- `not_permitted`: aksi `/login` untuk `/desk` dan `/desk/…`, `quote_plus` untuk path lain (`/me` →
  `%2Fme`, spasi → `+`).
- `respond_as_web_page`: `indicator_color` (success → green, status > 300 → red, lainnya blue), `primary_action`
  default `/`.
- `get_boot_data`: `is_fc_site` (role × `mock_fc_billing`+`developer_mode` × `fc_communication_secret`),
  `time_zone.user` NULL → sistem.
- `SessionBootFailed`: rantai sebab 1146/1054 → judul migrasi; D-4 tidak dibungkus.
- `get_abbr`, `get_user_info_for_avatar` (user hilang → `{email: id, image: "", name: id}`).
- Registry: keempat spec FR-API-8 punya `methods == [POST]` dan `allow_guest` (uji di `karat-cli` yang merakit
  registry penuh).
- Ekuivalensi render (`crates/karat-desk/tests/www_render.rs`): golden HTML oracle untuk `404` (dirender segar, cache
  oracle dihindari dengan query string), `message` (web_logout), NotPermittedPage `/desk`, `me`, `logout`, `error` 403
  Guest, dengan penanda `__BOOT__`/`__CSRF__`.

## 8. Perkiraan ukuran dan urutan kerja

### 8.1 Ukuran

| Bagian | Produksi (baris) | Uji (baris) |
| --- | --- | --- |
| `serve.rs` + `resolver.rs` (renderer chain, guard `can_render`, aturan werkzeug) | 450 | 250 |
| `template_page.rs` + registri `PageModule` + pindahan login/desk | 400 | 150 |
| Halaman 404/error/message/logout/me/robots + NotFound/NotPermitted/ErrorPage | 350 | 200 (golden) |
| `karat-http`: `page_renderer`, `build_response` page/redirect, `respond_as_web_page`, ganti `error_page` | 180 | 120 |
| S-WWW-07, S-WWW-10, S-BOOT-26 | 150 | 100 |
| `karat-auth`: `web_logout`, `send_login_link`, `sessions.clear` + `clear_user_cache` | 150 | 100 |
| Jinja `frappe.db`/`frappe.utils` prefetch, `get_abbr` | 120 | 60 |
| Harness `traceback_html` | 50 | 40 |
| **Jumlah** | **±1.850** | **±1.020** |

Skenario: 14 file baru (±75 langkah), 13 di antaranya bergerbang M4 dan satu M6. E2E: 3 spec (±250 baris). Dokumen:
`docs/stubs.md` (hapus S-HTTP-04, S-WWW-01 bagian M4, S-WWW-07, S-WWW-10, S-BOOT-26; tambah S-WWW-12, S-AUTH-15;
ubah S-WWW-05, S-HTTP-06), `docs/deviations.md` (DEV cache HTML; DEV non-goal website bila Q-W1 disetujui),
`docs/difftest.md` (normalizer), ADR 0003 (pengecualian biaya S-WWW-02/04/09 bila Q-W2 disetujui),
`docs/upstream-map.md`.

Perkiraan waktu: ±2,5–3,5 hari kerja agen untuk topik ini, di luar boot non-Administrator.

### 8.2 Urutan kerja

1. **W5 + W4** (`karat-http`: tipe respons `page`, `page_renderer`, ErrorPage). Tidak bergantung boot. Membuka jalan
   untuk W6 dan untuk topik search (FR-DESK-5).
2. **W2 + W3 + W9** (mesin website, halaman 404/message/error/logout/me, boot web user login). Skenario
   `www/desk_website_user`, `www/website_user_pages`, `www/guest_pages`, `www/not_found`, `www/error_page`. Uji ini
   lulus tanpa boot Desk non-Administrator.
3. **W6, W7, W8, W11** (`web_logout`, `send_login_link`, `sessions.clear`, skenario FR-API-8).
4. **W10, W12** dan pembersihan registri stub (S-WWW-05/S-HTTP-06 dipecah, baris baru).
5. **W1** setelah boot non-Administrator nyata (topik boot): `www/desk_user_limited`, `www/desk_user_perm`,
   `desk/logout_user_limited`, `desk/session_expired_desk`, dan `write/api/csrf_user_desk` naik ke gerbang M4.
6. **W13** E2E, lalu putaran difftest berpemulihan dan dokumen.

### 8.3 Pertanyaan untuk user / orchestrator

- **Q-W1**: Daftar jangkar E-15 tidak memuat non-goal (`SPEC.md:69-75`). Untuk renderer modul website (Web Form, Web
  Page, portal, Studio, Flow, about/contact, sitemap) dan MCP (S-HTTP-19): (a) DEV baru "D-4 permanen untuk non-goal",
  atau (b) errata E-15 menambah non-goal sebagai jangkar sah dengan baris "M7 (dinilai)". Rekomendasi: (a), karena
  non-goal memang perbedaan permanen. Nilai `Dihapus di` "M7 (dinilai)" pada (b) tidak akan pernah dikerjakan.
- **Q-W2**: S-WWW-02/04 (footer dan top bar `/login`) dan S-WWW-09 (regex Python): pengecualian biaya bernama di
  Gate 2 (rekomendasi), atau port di M4 (±400–600 baris untuk footer + serializer BeautifulSoup; S-WWW-09 butuh
  dependency `fancy-regex`).
- **Q-W3**: DEV cache HTML halaman web (bagian 6 butir 1). Alternatifnya meniru `cache_html` dan `website_404` di
  Redis Karat lengkap dengan invalidasi `clear_website_cache`. Peniruan tetap tidak membuat difftest deterministik
  (cache oracle dibagi agen lain), jadi rekomendasinya DEV.

## Lampiran: cara mengulang

- Helper curl: `/tmp/claude-1001/s/655688306844/scratchpad/m4-plan/www/{lib,klib}.sh` (`login`, `req`); skrip sesi basi
  `expiry.sh`; Playwright `pw/flow.mjs` (`BASE=… OUT=… node flow.mjs`). Semua di scratch, bukan repo.
- Data mentah: HTML oracle tersimpan di `…/www/o/` (`web_desk.html` NotPermittedPage, `web_logout_*.html`, `404_*.html`,
  `desk_{admin,lim,perm}.html`) dan log Playwright `…/www/pw/{oracle,karat}/*.txt`.
