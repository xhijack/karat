# M1: halaman www (`/login`, `/desk`, `/desk/*`, `/website_script.js`) dan aset statis

Catatan riset port untuk FR-DESK-1 dan FR-API-6 (bagian `/assets/**`). Upstream: frappe `v16.63.1`
(`042b5897`). Diambil 2026-12-07 dari oracle `karat-oracle` (image `karat-oracle:v16.63.1`).

Penanda keyakinan di seluruh catatan:

- **[O]** diverifikasi ke oracle yang berjalan (curl lewat nginx `:8020`, curl langsung ke gunicorn
  `backend:8000`, atau `bench console` baca-saja).
- **[P]** diverifikasi dengan prototipe minijinja 3.1.0 yang merender file template upstream asli lalu
  di-diff dengan HTML oracle (lihat Lampiran A). Prototipe ada di scratchpad, bukan di repo.
- **[S]** hanya dari membaca source upstream.

## 0. Ringkasan

1. `/desk` dan semua `/desk/*` merender `www/desk.html` yang sama persis. Path tidak memengaruhi HTML;
   hanya isi boot yang bisa berbeda antar request. [O] Render `www/desk.html` upstream dengan minijinja
   menghasilkan HTML **byte-identik** dengan oracle di luar JSON boot, token CSRF, dan sisipan Flow
   launcher. [P]
2. `/login` (Guest) merender `www/login.html` → `templates/web.html` → `templates/base.html`.
   minijinja **menolak** `templates/web.html` upstream karena web.html punya `{% block %}` di dalam
   `{% macro %}` (error minijinja: "block tags in macros are not allowed"). [P] Dengan satu file override
   `templates/web.html` milik Karat (macro di-inline), seluruh halaman login identik dengan oracle,
   kecuali dua hal: urutan meta tag (harus memakai map berurutan) dan blok footer `web_block`. Blok footer
   berbeda karena upstream melewatkannya ke BeautifulSoup, yang menormalkan whitespace dan mengurutkan
   atribut. [P]
3. Rekomendasi: **render template upstream dengan minijinja** (D10), plus satu override `web.html`,
   fungsi global Jinja yang di-port ke Rust, dan `web_block` "Standard Footer" sebagai stub konstan di M1.
   Port manual tidak disarankan. Alasannya ada di §5.4.
4. `/assets/**` di oracle dilayani **nginx**, bukan Frappe. gunicorn sendiri menjawab 404 untuk
   `/assets/...`. [O] Karat (tanpa nginx) wajib menyajikannya sendiri, meniru perilaku nginx yang
   teramati: MIME dari `mime.types`, `Last-Modified`, 304, Range/206, dan 404. Tidak ada `Cache-Control`.
5. Flow launcher (`after_request` → `frappe/flow/launcher.py`) menyisipkan `<script ...flow_launcher...>`
   sebelum `</body>` di `/desk`. Flow adalah non-goal, jadi diusulkan **tidak disisipkan** dan dicatat
   sebagai deviasi.

## 1. Sumber upstream yang dibaca

Path relatif ke `reference/frappe/frappe/`.

| Path | Fungsi / bagian | Baris |
| --- | --- | --- |
| `app.py` | `application` (dispatch: `/api/`, `/private/files/`, lalu `get_response()` untuk GET/HEAD/POST) | 109–179 |
| `app.py` | `run_after_request_hooks` | 182–187 |
| `app.py` | `init_request` | 190–221 |
| `app.py` | `NO_CACHE_HEADERS`, `process_response` (default `Cache-Control`, cookie hanya bila tidak `public`) | 259–292 |
| `app.py` | `serve` / `application_with_statics` (hanya dev: `SharedDataMiddleware` untuk `/assets`) | 506–560 |
| `website/serve.py` | `get_response`, `handle_exception` (Redirect → `RedirectPage`) | 12–37 |
| `website/path_resolver.py` | `PathResolver.resolve`: `desk` dan `desk/*` di-hardcode ke `TemplatePage("desk")` | 37–85 (44–45) |
| `website/path_resolver.py` | `resolve_redirect` (hook `website_redirects`) | 114–199 |
| `website/page_renderers/template_page.py` | `TemplatePage.render`, `get_html`, `update_context`, `set_page_properties`, `set_properties_from_source`, `render_template`, `set_user_info` | 81–102, 153–241, 306–312 |
| `website/page_renderers/base_template_page.py` | `init_context`, `add_csrf_token`, `post_process_context`, `set_base_template_if_missing`, `set_missing_values` | 13–67 |
| `website/page_renderers/base_renderer.py` | `build_response` | 24–27 |
| `website/page_renderers/redirect_page.py` | `RedirectPage.render` | 5–21 |
| `website/utils.py` | `can_cache` | 49–58 |
| `website/utils.py` | `get_boot_data` (boot halaman web/login) | 181–212 |
| `website/utils.py` | `abs_url` | 233–245 |
| `website/utils.py` | `cache_html`, `build_response`, `set_content_type`, `add_preload_for_bundled_assets`, `_fit_links_within_limit` | 538–633 |
| `website/doctype/website_settings/website_settings.py` | `get_website_settings` (konteks dasar semua halaman web, termasuk `boot`) | 171–274 |
| `website/website_components/metatags.py` | `MetaTags` (urutan tag) | 9–72 |
| `website/doctype/web_page/web_page.py` | `get_web_blocks_html`, `extract_script_and_style_tags` (BeautifulSoup) | 240–287 |
| `website/doctype/web_template/web_template.py` | `WebTemplate.get_template`, `render` | 107–129 |
| `website/web_template/standard_footer/standard_footer.html` | footer standar (`{% include "templates/includes/footer/footer.html" %}`) | 1 |
| `www/desk.py` | `get_context` | 50–96 |
| `www/desk.html` | shell Desk | 1–89 |
| `www/login.py` | `get_context`, `sanitize_redirect` | 25–116, 233–253 |
| `www/login.html` | halaman login | 1–221 |
| `www/website_script.py`, `www/website_script.js` | `get_context`, `not_modified_recently`, template | seluruhnya |
| `templates/base.html`, `templates/web.html` | template dasar web | seluruhnya |
| `templates/includes/{meta_block,head,breadcrumbs,splash_screen,web_block}.html`, `templates/includes/login/{macros.html,login.js}`, `templates/includes/footer/*.html`, `templates/includes/app_analytics/google_analytics.html`, `templates/signup.html` | include yang terpakai | seluruhnya |
| `utils/jinja_globals.py` | `resolve_class`, `web_block`, `web_blocks`, `include_script`, `include_icons`, `include_style`, `bundled_asset`, `is_rtl` | 5–165 |
| `utils/jinja.py` | `get_jenv`, `_get_jenv` (SandboxedEnvironment, `DebugUndefined`, tanpa autoescape), `render_template`, `guess_is_path`, `_get_jloader`, `set_filters`, `get_jinja_hooks` | 9–260 |
| `utils/safe_exec.py` | `render_safe_globals` (global `frappe.*`, `_`, `dev_server`, dst.) | 536–645 |
| `utils/__init__.py` | `get_build_version`, `get_assets_json` | 1041–1068 |
| `utils/__init__.py` | `set_request`, `get_html_for_route` | 1009–1022 |
| `utils/data.py` | `DEFAULT_ORJSON_OPTIONS`, `orjson_dumps`, `get_request_host` | 94, 2782–2798, 2030–2031 |
| `utils/response.py` | `json_handler` | 222–261 |
| `sessions.py` | `get` (boot), `get_csrf_token`, `generate_csrf_token`, `Session.update` | 157–, 235–245, 448–489 |
| `__init__.py` | `local.preload_assets` (init per request), `generate_hash`, `redirect` | 217, 720–732, 1328–1333 |
| `hooks.py` | `app_include_js/css/icons`, `web_include_js/css/icons`, `website_route_rules`, `website_redirects`, `base_template`, `jinja`, `sounds`, `after_request`, `add_to_apps_screen` | 41–96, 208–215, 362–371, 544–547, 653–663 |
| `flow/launcher.py` | `add_to_page`, `get_app_roots` | 19–46 |
| `core/doctype/navbar_settings/navbar_settings.py` | `get_app_logo` | 28–41 |
| `apps.py` | `get_apps`, `get_default_path` | 38–, 92–106 |
| `translate.py` | `get_language` (bahasa Guest dari Accept-Language) | 33– |
| `public/js/frappe/assets.js` | `frappe.require`, `AssetManager.bundled_asset` (resolusi bundle di browser lewat `frappe.boot.assets_json`) | 8–20, 145–155 |
| `public/js/frappe/upload.js` | `frappe.require("file_uploader.bundle.js")` | 4–10 |
| `public/js/flow_launcher.bundle.js` | prefetch island Flow | 1–60 |
| `public/css/fonts/inter/inter.css` | `@font-face` InterVariable | 1–14 |

Konfigurasi deployment oracle yang dibaca: `/etc/nginx/conf.d/frappe.conf`, `/etc/nginx/snippets/security_headers.conf`,
`/etc/nginx/nginx.conf`, dan `/etc/nginx/mime.types` di container `frontend` (nginx 1.26.3). [O]

## 2. Perilaku

### 2.1 Siapa menjawab apa (oracle)

Oracle punya dua lapis: nginx di depan, gunicorn (Frappe) di belakang. Karat menggantikan keduanya,
jadi perilaku yang terlihat dari luar adalah gabungan keduanya. [O]

| Path | Dijawab oleh | Keterangan |
| --- | --- | --- |
| `/assets/**` | nginx `location /assets { try_files $uri =404; }`, root `/home/frappe/frappe-bench/sites` | gunicorn menjawab `404 NOT FOUND` (halaman 404 Frappe) untuk `/assets/...` [O] |
| `/socket.io` | nginx → node `websocket:9000` | bukan topik catatan ini |
| `/<x>/` (slash di akhir) | nginx `rewrite ^(.+)/$ $1 permanent` | `301 Moved Permanently`, `Location: /desk` (relatif, `absolute_redirect off`), body HTML nginx [O] |
| `/<x>.html`, `/<x>/index.html` | nginx rewrite 301 ke tanpa akhiran | [S] dari conf |
| lainnya | nginx `try_files /oracle.localhost/public/$uri @webserver` → gunicorn | file publik site dulu, lalu Frappe |

Header keamanan berikut ditambahkan **nginx** ke semua respons (`add_header ... always`, termasuk 404),
bukan oleh Frappe. Respons langsung dari gunicorn tidak punya header ini. [O]

```text
X-Frame-Options: SAMEORIGIN
Strict-Transport-Security: max-age=63072000; includeSubDomains; preload
X-Content-Type-Options: nosniff
X-XSS-Protection: 1; mode=block
Referrer-Policy: same-origin, strict-origin-when-cross-origin
```

Di dalam Frappe (`app.py:application`), request non-`/api/` dengan method GET, HEAD, atau POST jatuh ke
`website.serve.get_response()`. Method lain menghasilkan `NotFound`. `validate_auth()` (cek CSRF) jalan
sebelum dispatch. Akibatnya `POST /desk` dengan sesi login tanpa token menjawab `400 BAD REQUEST`. [O]

### 2.2 Resolusi path halaman

`PathResolver.resolve` (`website/path_resolver.py:37`) [S, diperkuat O]:

1. `self.path = path.strip("/ ")`.
2. Bila `path == "desk"` atau diawali `"desk/"`, langsung `return "desk", TemplatePage("desk")` tanpa
   query DB (hardcode "for better performance"). Karena itu `X-Page-Name: desk` untuk semua `/desk/*`. [O]
3. Path lain: cek cache 404 di Redis, lalu `resolve_redirect` (hook `website_redirects`: `/app/(.*)` →
   `/desk/\1` dengan forward query, `/apps` → `/desk`, `/app` → `/desk`; status 301), `resolve_path`
   (`""`/`index` → `get_home_page()`, `website_route_rules`), lalu renderer berurutan: custom
   (`StudioAppRenderer`), `StaticPage`, `WebFormPage`, `DocumentPage`, `TemplatePage`, `PrintPage`,
   `ListPage`. Fallback `NotFoundPage`.
4. `TemplatePage.set_template_path` mencari `<app>/www/<path>{,.html,.md,/index.html,/index.md}` lalu
   `templates/pages/...` untuk tiap app, dari app terakhir ke pertama. Untuk `login`, `desk`, dan
   `website_script.js` hasilnya `frappe/www/login.html`, `frappe/www/desk.html`, dan
   `frappe/www/website_script.js`.

Trace query console menunjukkan untuk `login` Frappe tetap menanyai `tabStudio App`, `tabHelp Article`,
dan `tabWeb Page` sebelum sampai ke `TemplatePage` (§4). [O] Karat memakai routing statis, jadi query ini
tidak perlu. Catat sebagai jebakan (§6.10).

### 2.3 Pipeline `TemplatePage.render`

`render()` = `get_html()` → `add_csrf_token(html)` → `build_response(html)`. [S]

`get_html` (dibungkus `@cache_html`):

1. `init_context`: `context = get_website_settings()` ditambah `conf.website_context`. Hasil
   `get_website_settings` sudah memuat `boot = get_boot_data()`, `favicon`, `web_include_*`, `theme`,
   `disable_signup` (int), dan lainnya. Rinciannya di §2.6.
2. `set_pymodule`: `www/<name>.py` → modul `frappe.www.<name>`.
3. `update_context`: `set_page_properties` (`base_template`, `basepath`, `basename`, `name`, `path`,
   `route`, `template`). Lalu `build_version = get_build_version()`. Properti modul (`base_template_path`,
   `template`, `no_cache`, `sitemap`, `condition_field`) disalin, lalu `get_context(context)` dipanggil dan
   hasilnya di-`update`. Terakhir `developer_mode`; `http_status_code` dari context menimpa status.
4. `setup_template_source`: source mentah dari loader, frontmatter, markdown.
5. `load_colocated_files`: `www/<name>.js` dan `.css` di-set ke `colocated_js`/`colocated_css` hanya
   bila source tidak punya `{% block script %}`/`{% block style %}`. `login.html` punya
   `{% block script %}`, dan tidak ada `login.js` di `www/`, jadi tidak berpengaruh.
6. `set_properties_from_source`: `title` dari source bila kosong. Source yang tidak `extends` dan tidak
   memuat `</body>` dibungkus `{% extends base_template %}{% block page_content %}...`, tetapi hanya bila
   `context.base_template` ada. `base_template` berasal dari hook `base_template_map`, yang tidak
   didefinisikan frappe. Jadi `website_script.js` dirender apa adanya.
7. `post_process_context`: `set_user_info` (`fullname`, `user_image`, `user`), sidebar, `MetaTags`,
   `base_template_path` (hook `base_template` → `"templates/base.html"`), `title_prefix`, hook
   `update_website_context` (frappe tidak punya), `_context_dict = context`, lalu `set_missing_values`
   (`canonical`, `url_prefix=""`, `path`, `pathname`).
8. `render_template`: `frappe.render_template(context.template, context)` lewat jenv Frappe (§2.8).
9. `update_toc` mengganti `{index}`/`{next}` bila ada.

`cache_html` (`website/utils.py:538`): HTML disimpan di Redis `website_page::<path>` per bahasa hanya bila
`can_cache(context.no_cache)`. `desk.py`, `login.py`, dan `website_script.py` semuanya `no_cache`, jadi
ketiga halaman ini **tidak pernah di-cache**: `X-From-Cache: False`. [O]

`add_csrf_token` mengganti literal `<!-- csrf_token -->` dengan
`<script>frappe.csrf_token = "{csrf_token}";</script>` bila `frappe.local.session.data` ada. Ini Python
f-string, jadi untuk Guest (token `None`) hasilnya **`"None"`**. [O] Komentar ini ada di `base.html`
(halaman login), tidak di `desk.html`. Desk memasang token lewat template-nya sendiri.

`build_response(path, data, status, headers)` (`website/utils.py:567`) [S, header O]:

- `Content-Type`: `text/html; charset=utf-8`. Bila path memuat `.` (dan tidak berakhir `.com`), MIME
  ditebak dengan `mimetypes.guess_type`. `website_script.js` → `text/javascript; charset=utf-8`. [O]
- `X-Page-Name: <path>`: path ter-strip, non-ASCII jadi `&#NNN;`. Nilainya `desk`, `login`, atau
  `website_script.js`. [O]
- `X-From-Cache: False`, dari bool Python dicetak sebagai string. [O]
- `Link: ...` preload (§2.10), hanya bila status ≠ 404 dan daftar preload tidak kosong.
- Header tambahan (`Location`) dari renderer.

Setelah itu `app.py:process_response` [S, O]:

- `Cache-Control: no-store,no-cache,must-revalidate,max-age=0` di-`setdefault`, kecuali respons sudah
  punya (`website_script.js` memasang `public,...`).
- `frappe.local.response_headers` digabung.
- Cookie di-flush (`cookie_manager.flush_cookies`) **hanya bila tidak ada `public` di `Cache-Control`**.
  Karena itu `/website_script.js` tidak membawa `Set-Cookie`. [O]

### 2.4 `GET /desk` dan `GET /desk/*`

`www/desk.py:get_context` [S], hasil diverifikasi [O]:

1. **Guest**: set `response.status_code=403`, `msgprint(...)`, lalu
   `frappe.redirect(f"/login?{urlencode({'redirect-to': frappe.request.path})}")` (raise `Redirect`, 301).
   `serve.handle_exception` merender `RedirectPage("desk", 301)`. Hasilnya: status **301**, body kosong,
   `Content-Type: text/html; charset=utf-8`, `X-Page-Name: desk`, `Location` relatif. Pesan `msgprint`
   dan status 403 tidak terlihat. [O]
   - `urlencode` = `quote_plus` atas path yang **sudah di-decode**; query string dibuang. [O]
     - `/desk` → `/login?redirect-to=%2Fdesk`
     - `/desk/kt-simple?x=1` → `/login?redirect-to=%2Fdesk%2Fkt-simple`
     - `/desk/karat-fixtures/kt-simple/abc%20d` → `...%2Fabc+d`
   - Tanpa nginx, `/desk/` → `redirect-to=%2Fdesk%2F` [O, gunicorn]. Dengan nginx, `/desk/` lebih dulu
     di-301 ke `/desk`.
2. `user_type == "Website User"` → `PermissionError` (halaman 403). Tidak relevan di M1.
3. `boot = frappe.sessions.get()`. Exception apa pun dibungkus `SessionBootFailed` (halaman "This site needs
   a migration"). Isi boot adalah topik catatan boot.
4. `csrf_token = frappe.sessions.get_csrf_token()`. Bila `session.data.csrf_token` kosong, token
   dibangkitkan dengan `generate_hash()` (56 karakter hex dari `secrets.token_hex(28)`), lalu
   `session_obj.update(force=True)`. `update` menulis `tabSessions.sessiondata` dan `lastupdate`, memanggil
   `update_user_metadata`, lalu **`frappe.db.commit()` eksplisit walau request GET**, dan menyimpan ke
   Redis `session`. [S] Terverifikasi: tepat setelah `POST /api/method/login`, `sessiondata` belum punya
   `csrf_token`. Setelah `GET /desk` pertama, token 56 hex tersimpan. Request `/desk/*` berikutnya dalam
   sesi yang sama memakai token yang sama. [O]
5. Hook: `app_include_js` = hooks + `conf.app_include_js`, `app_include_css` = hooks +
   `conf.app_include_css`, `app_include_icons` = hooks saja. Bila `enable_telemetry` dan env
   `FRAPPE_SENTRY_DSN` ada, ditambah `sentry.bundle.js`. Di oracle `enable_telemetry=0`.
6. Context:

| Key | Nilai oracle | Sumber |
| --- | --- | --- |
| `no_cache` | `1` | |
| `build_version` | `"1796609268.0"` | `str(os.path.getmtime("sites/assets/assets.json"))` (§2.9) |
| `app_include_js` | `libs, billing, desk, list, form, controls, report, telemetry` (`*.bundle.js`) | `hooks.py:41` |
| `app_include_css` | `desk.bundle.css`, `report.bundle.css` | `hooks.py:52` |
| `app_include_icons` | `/assets/frappe/icons/{lucide/icons,timeless/icons,espresso/icons,desktop_icons/alphabets,module-icons}.svg` | `hooks.py:56` |
| `layout_direction` | `"ltr"` (`"rtl"` bila `lang` ∈ ar, he, fa, ps) | `jinja_globals.is_rtl` |
| `lang` | `"en"` | `frappe.local.lang` |
| `sounds` | 7 entri `{name, src, volume}` (email 0.1, submit 0.1, cancel 0.1, delete 0.05, click 0.05, error 0.1, alert 0.2) | `hooks.py:362` |
| `boot` | dict boot sesi | `sessions.get()` |
| `desk_theme` | `boot.get("desk_theme") or "Light"` → `"Light"` | |
| `csrf_token` | 56 hex | |
| `google_analytics_id`, `google_analytics_anonymize_ip` | `None` | `frappe.conf` |
| `app_name` | `"Frappe"` | Website Settings `app_name` → System Settings `app_name` → `"Frappe"` (tidak diterjemahkan di desk.py) |
| `favicon`, `splash_image` | `/assets/frappe/images/frappe-favicon.svg`, `None` | `get_website_settings` |
| `dev_server` | `0` | global `render_safe_globals` = `frappe._dev_server` |

7. `www/desk.html` dirender (lihat §3.3). Bagian yang dinamis:
   - `<html data-theme-mode="{{ desk_theme.lower() }}" data-theme="{{ desk_theme.lower() }}" dir={{ layout_direction }} lang="{{ lang }}">`.
     Atribut `dir` tanpa kutip.
   - Bila `desk_theme.lower() == "automatic"`, ditambah blok `<style>` `prefers-color-scheme`.
   - `<title>{{ app_name }}</title>`. Favicon dua kali (`shortcut icon` dan `icon`), memakai
     `favicon or "/assets/frappe/images/frappe-favicon.svg"` **tanpa** `abs_url`.
   - `include_style` per `app_include_css`, digabung tanpa pemisah (`-%}` dan `{%-`).
   - Bila `lang == "eo"`, ditambah skrip crowdin.
   - Include `templates/includes/splash_screen.html` (`splash_image or logo`).
   - Blok `<script>`: `window._version_number`, `window.app = true`, `window.dev_server`, lalu
     `frappe.boot = {{ frappe.utils.orjson_dumps(boot, default=frappe.json_handler) }};`,
     `frappe._messages = frappe.boot["__messages"];`, dan `frappe.csrf_token = "{{ csrf_token }}";`.
   - `include_icons` per `app_include_icons`, lalu `include_script` per `app_include_js`, lalu include
     `google_analytics.html`, lalu `<audio>` per sound (`volume={{ sound.volume or 1 }}`, tanpa kutip).
8. `after_request` → `flow.launcher.add_to_page`: bila request GET, status 200, mimetype `text/html`,
   segmen path pertama ∈ `get_app_roots()` (`{"desk", "studio"}`), user punya izin baca `Flow Session`,
   dan `is_enabled() or can_connect()`, sisipkan sebelum `</body>` terakhir:
   `<script src="/assets/frappe/dist/js/flow_launcher.bundle.4OJYS4AM.js" defer data-island="/assets/frappe/dist/flow/frappe.flow.chat.island.CkOJuTbe.js" data-island-css="/assets/frappe/dist/flow/frappe.island.BQybrvTG.css"></script>`.
   Untuk Administrator di oracle, skrip ini disisipkan. [O] Skrip itu mem-prefetch JS dan CSS island,
   yang menjelaskan request `dist/flow/*` di HAR. Ia tidak memanggil API saat dimuat. [S]

Semua `/desk`, `/desk/kt-simple`, `/desk/kt-simple/new`, dan `/desk/karat-fixtures/kt-simple/xyz` memberi
bagian HTML non-boot yang identik. Selisih panjang hanya dari boot (`from_cache: 1` mulai request kedua,
`user.recent`, `change_log`). [O]

### 2.5 `GET /login`

`www/login.py:get_context` [S], hasil [O]:

1. `redirect_to = sanitize_redirect(request.args.get("redirect-to"))`.
2. **Sudah login** (bukan Guest): bila `redirect_to` kosong, `get_default_path() or "/desk"` (Website User:
   `get_default_path() or get_home_page()`). Bila `redirect_to != "login"`, maka
   `flags.redirect_location = redirect_to` dan `raise Redirect` → **301** dengan body kosong,
   `X-Page-Name: login`, dan cookie `sid` di-refresh. [O]
   - `GET /login` (Administrator) → `Location: /desk`. [O] `get_default_path()` = `None` karena
     `get_apps()` kosong: app selain frappe tidak punya `add_to_apps_screen`.
   - `GET /login?redirect-to=/desk/kt-simple` → `Location: http://oracle.localhost/desk/kt-simple`.
     Hasilnya URL **absolut**: `sanitize_redirect` mengganti netloc dengan `request.host` (termasuk port
     bila ada di header Host) dan scheme dengan `request.scheme`. Netloc asing → path diganti `/desk`.
     [O untuk kasus path relatif]
3. Guest: `no_header=True`, `for_test="login.html"`, `title="Login"`, `hide_login=True`,
   `provider_logins=[]`, `disable_signup=cint(WS.disable_signup)` (oracle 1),
   `show_footer_on_login=cint(...)` (0), `disable_user_pass_login=cint(SS...)` (0),
   `logo=get_app_logo()` → `/assets/frappe/images/frappe-framework-logo.svg` (hook `app_logo_url`),
   `app_name=WS.app_name or SS.app_name or _("Frappe")`.
4. `signup_form_template`: hook `signup_form_template` kosong, jadi `path = "frappe/templates/signup.html"`.
   Template ini dirender **tanpa context** (`frappe.get_template(path).render()`), lalu hasilnya disimpan
   sebagai string. Path berprefiks `frappe/` diselesaikan oleh `PrefixLoader`. Karena `disable_signup=1`,
   string ini tidak dicetak di oracle.
5. Social login: `frappe.get_all("Social Login Key", filters={"enable_social_login": 1}, fields=[name,
   client_id, base_url, provider_name, icon], order_by="name")`. Tiap baris butuh `client_secret`
   terdekripsi, `get_oauth_keys`, dan `get_oauth2_authorize_url`. Bila ada, `context.social_login=True`.
   Di oracle hasilnya kosong. [O]
6. LDAP: `cint(db.get_value("LDAP Settings", ..., "enabled"))` = 0. [O]
7. `login_label = " / ".join([_("Email")] + Mobile/Username bila diizinkan)` → `"Email"`.
8. `login_with_email_link = SS.login_with_email_link` → oracle `1`, jadi tombol "Login with Email Link"
   tampil. [O]

Template: `www/login.html` diawali `{% from "templates/includes/login/macros.html" import alert_banner %}`
lalu `{% extends "templates/web.html" %}`. Newline setelah tag `from` **ikut tercetak**, sehingga HTML
login oracle diawali `"\n<!DOCTYPE html>"`. [O, P] `web.html` `{% extends base_template_path %}`
(`templates/base.html`). Blok yang di-override `login.html`: `navbar` (hanya `super()` bila
`show_language_picker`), `head_include` (`include_style('login.bundle.css')`), `page_content`, `script`
(`<script>{% include "templates/includes/login/login.js" %}</script>`), dan `sidebar` (kosong).

`base.html` menghasilkan, berurutan:

- `<html lang="{{boot.lang}}" dir="...">`.
- `meta_block.html` (iterasi `metatags` sesuai **urutan sisip**: `title`, `language`, `og:type`,
  `og:title`, `twitter:title`, `twitter:card`).
- `<title>{{ title | striptags }}</title>`.
- Favicon dengan filter `abs_url`.
- `head.html`: `head_html` bila `is defined`. Theme `Standard` → `include_style('website.bundle.css')`,
  lalu `web_include_css` (kosong).
- Blok `head_include`.
- `<script>` dengan `window.frappe`, `_version_number`, `frappe.ready`, `window.dev_server`,
  `window.socketio_port = {{ (frappe.socketio_port or 9000) }}` (oracle 9000 dari
  `common_site_config`), dan `window.show_language_picker = {{ show_language_picker or 'false' }}`.
- `<body frappe-session-status="logged-out" data-path="login" class="">`.
- `banner_extension.html ignore missing` (file tidak ada).
- Blok `navbar` (kosong untuk login).
- Blok `content` dari web.html (breadcrumbs, `<main class="container">`, `page_content`).
- Blok `footer` = `web_block('Standard Footer', values=dict(_context_dict, **(footer_template_values or {})), add_container=0, add_top_padding=0, add_bottom_padding=0)`.
- `<div id="all-symbols">` dan `include_icons` per `web_include_icons` (lucide, timeless, espresso).
- `base_scripts`: `frappe.boot = {{ orjson_dumps(boot) }}` (boot web, §2.11), `frappe.sys_defaults = ...`,
  dan `include_script('frappe-web.bundle.js')`.
- `include_script` per `web_include_js` (`website_script.js`).
- Blok `script` (login.js).
- `<!-- csrf_token -->`, yang diganti `add_csrf_token` menjadi `<script>frappe.csrf_token = "None";</script>`.

`web_block` → `web_blocks` → `get_web_blocks_html`: `Web Template "Standard Footer"` (standard=1, type
Footer) dibaca dari file `website/web_template/standard_footer/standard_footer.html`, dirender dengan
`values` (seluruh context halaman + `values`), dibungkus `templates/includes/web_block.html` (type bukan
Section → dicetak apa adanya), lalu **diparse ulang BeautifulSoup 4.13.5 `html.parser` dan
diserialisasi `str(soup)`**. Normalisasi ini teramati di oracle [O]:

- Text node yang hanya whitespace dipadatkan menjadi `"\n"` bila mengandung newline, atau `" "` bila tidak.
- Atribut diurutkan alfabetis (`<a href target class>` → `<a class href target>`).
- Void element ditulis self-closing (`<br>` → `<br/>`), atribut boolean menjadi `=""`, entitas di-decode
  (`&copy;` → `©`).

Footer disembunyikan login.js kecuali `show_footer_on_login`.

Bahasa Guest (`translate.get_language`): `_lang` di form_dict, lalu cookie `preferred_language`, lalu
`Accept-Language` yang ada di daftar bahasa aktif, lalu System Settings. [S] Terverifikasi:
`Accept-Language: de` menghasilkan `<html lang="de">` dan teks "Anmelden". `id-ID` dan `en-US`
menghasilkan `en`. [O]

### 2.6 Konteks dasar dari `get_website_settings` (halaman web)

Dipakai oleh `/login` dan `/website_script.js`, juga ada di `/desk` walau desk.html hanya memakai
`favicon`/`splash_image`. Di bawah ini key yang benar-benar dipakai template M1 [S, nilai O]:

| Key | Nilai oracle | Catatan |
| --- | --- | --- |
| `top_bar_items`, `footer_items` | `[]` | child `Top Bar Item` dari Website Settings |
| `disable_signup` | `1` (int) | dipaksa `cint` |
| `show_language_picker`, `head_html`, `banner_html`, `footer_*`, `copyright`, `title_prefix`, `navbar_template`, `footer_template` | tidak di-set | hanya di-set bila truthy, sehingga *undefined* di template |
| `web_include_js` | `["website_script.js"]` | hook |
| `web_include_css` | `[]` | hook |
| `web_include_icons` | 3 svg (lucide, timeless, espresso) | hook |
| `theme` | doc Website Theme `Standard` | `name == 'Standard'` → pakai `website.bundle.css` |
| `favicon` | `/assets/frappe/images/frappe-favicon.svg` | Website Settings `favicon` menimpa |
| `hide_login` | `0` | ditimpa `login.py` menjadi `True` |
| `boot` | `get_boot_data()` | §2.11 |

### 2.7 `GET /website_script.js`

`www/website_script.py` [S], hasil [O]:

- `base_template_path = "www/website_script.js"`, `no_cache = True` (tidak masuk cache Redis; komentar
  upstream: cache diserahkan ke proxy).
- `get_context`: `javascript = Website Script.javascript or ""`. Bila ada theme aktif, `theme.js`
  ditambahkan. Bila bukan `developer_mode`, `google_analytics_id` dan `google_analytics_anonymize_ip`
  diambil dari Website Settings lalu `conf`.
- `should_cache` = Website Settings, Website Script, dan Website Theme aktif **semuanya** punya
  `modified` lebih lama dari 10 menit, dibandingkan dengan `now_datetime()` dalam zona waktu sistem. Bila
  benar, `response_headers["Cache-Control"] = "public,max-age=300,stale-while-revalidate=10800"`, yang
  berarti tanpa cookie. Bila salah, default `no-store` dan cookie ikut dikirim.
- Template `www/website_script.js` memakai `enable_view_tracking` dari Website Settings (oracle 0).
- Hasil oracle: tepat 25 byte, `"// website_script.js\n\n\n\n\n"`. [O] Template tidak memanggil
  `include_*`, jadi tidak ada header `Link`. [O]

### 2.8 Lingkungan Jinja Frappe

`utils/jinja.py:_get_jenv` [S]:

- `FrappeSandboxedEnvironment(SandboxedEnvironment)` dengan `undefined=DebugUndefined` dan
  `cache_size=32`. **Tanpa autoescape**, karena default Jinja2 `autoescape=False`. Escape hanya lewat
  filter `e`/`escape` eksplisit.
- `trim_blocks`, `lstrip_blocks`, dan `keep_trailing_newline` default (False). Newline terakhir file
  dibuang.
- Loader (`_get_jloader`): `ChoiceLoader([PrefixLoader({app: PackageLoader(app, ".")}), PackageLoader(app,
  ".") per app])`, app dari terakhir ke pertama (`karat_fixtures`, lalu `frappe`). Nama `templates/...`
  dan `frappe/templates/...` sama-sama valid.
- Filter tambahan: `json` (`frappe.as_json`), `len`, `int` (`cint`), `str` (`cstr`), `flt`. Hook `jinja`
  menambah filter `global_date_format`, `markdown`, `abs_url`, dan semua fungsi modul
  `frappe.utils.jinja_globals` sebagai global (`include_script`, `include_style`, `include_icons`,
  `bundled_asset`, `is_rtl`, `web_block`, `web_blocks`, `resolve_class`, `inspect`, `get_dom_id`).
- Global dari `render_safe_globals` (`utils/safe_exec.py:536`): `frappe` (namespace: `session.user`,
  `socketio_port`, `utils.*` termasuk `orjson_dumps`, `ceil`; `json_handler`; `lang`; dst.), `_`
  (`frappe._`), `dev_server`, `dict`, `scrub`, dan builtin Python aman.

Fitur Jinja yang dipakai template M1, dengan status di minijinja 3.1.0 [P]:

| Fitur | Dipakai di | minijinja 3.1 |
| --- | --- | --- |
| `{% extends <variabel> %}` | web.html (`base_template_path`) | ok |
| Teks atau tag sebelum `{% extends %}` dicetak | login.html (`{% from ... import %}` + newline) | ok, newline ikut tercetak |
| `{% from "x" import m %}`, `{% macro %}`, argumen default `title=null` | login.html, macros.html | ok |
| **`{% block %}` di dalam `{% macro %}`** | **web.html** (`main_content()`, `sidebar()`) | **ditolak: "block tags in macros are not allowed"** |
| Blok di file yang di-`include` | footer_info.html (`{% block powered %}`), footer_logo_extension.html | ok |
| `{{ super() }}`, `{% if self.header_actions() %}` | login.html, web.html | ok |
| `{% include ... ignore missing %}` | base.html | ok |
| `for x in xs if cond`, `loop.index` | footer_*.html, breadcrumbs | ok |
| `dict(_context_dict, **(x or {}))` (splat kwargs) | base.html | ok |
| `.lower()`, `.startswith()`, `.endswith()`, `.get()`, `.format()` (str.format posisional) | desk.html, meta_block, base, login.html, footer_powered | ok **dengan** `minijinja_contrib::pycompat::unknown_method_callback` |
| `striptags`, `e`/`escape`, `tojson` | base, meta_block, login.js | `striptags` dari `minijinja-contrib`; `tojson` butuh fitur `json` |
| `abs_url`, `len` (filter Frappe) | base, footer_grouped_links | daftarkan sendiri |
| `None` dicetak `None`, `True`/`False` dicetak kapital, float `0.1`/`1.0` | `volume=`, `"None"` | sama dengan Python di minijinja 3.1 |
| `DebugUndefined` (undefined dicetak `{{ nama }}`) | | tidak ada padanan. `Lenient` mencetak `""`. HTML oracle untuk M1 tidak memuat `{{` sama sekali, jadi tidak terlihat [O] |

### 2.9 Resolusi bundle ber-hash dan `build_version`

`jinja_globals.bundled_asset(path, rtl=None)` (`:147`) [S, P]:

1. Hanya bila `".bundle." in path` dan path **tidak** diawali `/assets`.
2. `.css` dengan RTL (`is_rtl(rtl)`, yaitu `lang` ∈ ar, he, fa, ps) diberi awalan `rtl_`.
3. `path = assets_json.get(path) or path`. Bila tidak ditemukan, path asli dipakai (berujung 404 di
   browser).
4. `abs_url(path)`: `http(s)://`, `tel:`, dan `data:` dibiarkan. Selain itu diberi awalan `/` bila belum
   ada. Contoh: `website_script.js` → `/website_script.js`.

`get_assets_json()` (`utils/__init__.py:1050`): `assets/assets.json` lalu `.update(assets/assets-rtl.json)`.
Urutan key: semua key `assets.json`, lalu key `rtl_*`. Hasilnya di-cache `client_cache` (shared) kecuali
`developer_mode`. Isi oracle: 72 entri + 12 `rtl_*` = 84. Peta yang sama dikirim utuh ke browser sebagai
`frappe.boot.assets_json` (boot web dan boot desk), dipakai `frappe.require()` di browser
(`public/js/frappe/assets.js:145`). [O]

`include_script(path, preload=True)` → `<script type="text/javascript" src="{path}"></script>`.
`include_style(path, rtl=None, preload=True)` → `<link type="text/css" rel="stylesheet" href="{path}">`
(parameter `rtl` diabaikan di sini; `bundled_asset` dipanggil tanpa `rtl`).
`include_icons(path, preload=True)` menghasilkan satu baris, persis:

```html
<script type="text/javascript">fetch(`{path}?v=${window._version_number}`, {credentials: "same-origin"}).then((r) => r.text()).then((svg) => {let c = document.getElementById("all-symbols"); c.insertAdjacentHTML("beforeend", svg);});</script>
```

Ketiganya mencatat path ke `frappe.local.preload_assets["style"|"script"|"icons"]`. Daftar ini di-reset
per request di `frappe.init` (`__init__.py:217`).

`get_build_version()` = `str(os.path.getmtime("sites/assets/assets.json"))`, yaitu repr float Python.
Bila gagal, hasilnya `random_string(8)`. Oracle: mtime `1796609268` (2026-12-07 02:07:48 UTC), sehingga
`"1796609268.0"`. [O] Nilai ini dipakai di `window._version_number` dan `?v=` pada `Link`/ikon.
Browser membandingkannya dengan `localStorage._version_number` untuk membersihkan cache aset
(`assets.js:check`).

### 2.10 Header `Link` (preload)

`add_preload_for_bundled_assets` (`website/utils.py:605`) [S, O]:

1. Urutan dikelompokkan per jenis: semua `style`, lalu `script`, lalu `icons`. Di dalam tiap jenis,
   urutannya mengikuti urutan pemanggilan saat render.
2. Format: `<{css}>; rel=preload; as=style`, `<{js}>; rel=preload; as=script`, dan
   `<{svg}?v={build_version}>; rel=preload; as=fetch; crossorigin`. Pemisahnya `,` tanpa spasi.
3. `_fit_links_within_limit(links, 1000)`: link ditambahkan selama total byte (termasuk koma) ≤ 1000.
   Begitu satu link tidak muat, **berhenti** (bukan dilewati). `/desk`: 12 dari 15 link, 931 byte (hanya
   ikon lucide dan timeless yang masuk). `/login`: 7 link, 552 byte. [O]
4. Tidak dipasang untuk status 404, dan tidak ada bila daftar kosong (redirect, `website_script.js`).

### 2.11 Boot di dalam HTML

- `/desk`: `frappe.boot = {{ frappe.utils.orjson_dumps(boot, default=frappe.json_handler) }};`. Isi boot
  dibahas di catatan boot.
- `/login` (dan semua halaman web): `frappe.boot = {{ ... }}` **tanpa titik koma** dan diikuti newline,
  lalu `frappe.sys_defaults = frappe.boot.sysdefaults;`. Isinya `get_boot_data()` (`website/utils.py:181`).

Serialisasi (`utils/data.py:2782`): `orjson.dumps` dengan `OPT_PASSTHROUGH_DATETIME | OPT_NON_STR_KEYS`
dan `default=json_handler`. Output kompak tanpa spasi, UTF-8 mentah (tanpa `\uXXXX`), dan tanpa escape `/`
atau `<`. Datetime dan date menjadi `str(obj)` (contoh `"2026-12-07 07:49:40.488057"`). Key non-string
diizinkan. Bila orjson gagal, fallback ke `json.dumps(obj, default=...)` dengan spasi setelah `:` dan `,`.
Tidak ada escape `</script>`: `SCRIPT_TAG_PATTERN` di `desk.py:16` didefinisikan tetapi tidak dipakai di
mana pun. Ini bug upstream yang harus ditiru apa adanya.

Boot web oracle (tanpa `assets_json`) [O]:

```json
{"lang":"en","apps_data":{"apps":[],"is_desk_apps":1,"default_path":""},"sysdefaults":{"float_precision":3,"currency_precision":null,"date_format":"dd-mm-yyyy","time_format":"HH:mm:ss","first_day_of_the_week":"Sunday","number_format":"#.###,##","rounding_method":"Banker's Rounding","currency":"IDR"},"time_zone":{"system":"Asia/Jakarta","user":"Asia/Jakarta"},"assets_json":{…84 key…},"sitename":"oracle.localhost","is_fc_site":0}
```

Tipe field: `is_desk_apps` dan `is_fc_site` int 0/1 (bukan bool). `float_precision` int (`cint(...) or 3`).
`currency_precision` adalah `cint(x, None)`, sehingga `null` bila kosong. `default_path` string `""`
(bukan null). Urutan key sama seperti di atas.

### 2.12 Asal request aset di HAR

Semua dari `/assets/frappe/...` = `apps/frappe/frappe/public/...`. [O, S]

| Request | Pemicu |
| --- | --- |
| `dist/css/website.bundle.*.css`, `dist/css/login.bundle.*.css`, `dist/js/frappe-web.bundle.*.js`, `/website_script.js` | `<link>`/`<script>` di HTML `/login` |
| `dist/css/{desk,report}.bundle.*.css`, `dist/js/{libs,billing,desk,list,form,controls,report,telemetry}.bundle.*.js` | `<link>`/`<script>` di HTML `/desk` |
| `icons/lucide/icons.svg?v=…`, `icons/timeless/icons.svg?v=…`, `icons/espresso/icons.svg?v=…` | `include_icons` (fetch) di login dan desk |
| `icons/desktop_icons/alphabets.svg?v=…`, `icons/module-icons.svg?v=…` | `include_icons` hanya di desk |
| `images/frappe-framework-logo.svg` | `<img class="app-logo">` di login, splash di desk |
| `images/frappe-favicon.svg` | `<link rel=icon>` (tidak tercatat di HAR) |
| `css/fonts/inter/InterVariable.woff2`, `InterVariable-Italic.woff2` | `@font-face` di `public/css/fonts/inter/inter.css` (dibundel ke CSS) |
| `sounds/{email,submit,cancel,delete,click,error,alert}.mp3` (206) | `<audio preload="auto">` di desk.html. Browser meminta dengan `Range: bytes=0-` |
| `dist/js/file_uploader.bundle.*.js` | `public/js/frappe/upload.js` → `frappe.require("file_uploader.bundle.js")`, di login dan desk, diselesaikan lewat `frappe.boot.assets_json` |
| `dist/js/list_filter.bundle.*.js` | `public/js/frappe/list/base_list.js:658` → `frappe.require` saat list dibuka |
| `dist/js/flow_launcher.bundle.*.js`, `dist/flow/frappe.flow.chat.island.*.js`, `dist/flow/frappe.island.*.css` | sisipan Flow launcher (`after_request`) dan prefetch island |

### 2.13 Aset statis di oracle (nginx)

Lokasi di image [O]:

- `sites/assets` → symlink ke `/home/frappe/frappe-bench/assets`.
- `assets/assets.json` dan `assets/assets-rtl.json` adalah file biasa (`bench build`).
- `assets/frappe` → symlink ke `apps/frappe/frappe/public`.
- `assets/css`, `assets/js` kosong.
- `assets/locale/<lang>/LC_MESSAGES/*.mo` hanya dipakai Python.
- `public/node_modules` → symlink ke `apps/frappe/node_modules`, sekitar 350 MB.
- `public/` tanpa `node_modules`: sekitar 88 MB, 1432 file. `dist/` sekitar 58 MB, 164 file, termasuk
  `*.map`. Tidak ada symlink lain di `public/`.

Perilaku nginx untuk `/assets` [O]:

| Kasus | Hasil |
| --- | --- |
| file ada | 200, `Content-Length`, `Last-Modified` (mtime), `ETag: "<mtime hex>-<size hex>"`, `Accept-Ranges: bytes`, 5 header keamanan. **Tanpa `Cache-Control`/`Expires`**, tanpa cookie |
| MIME (`/etc/nginx/mime.types`) | `.js` `application/javascript`; `.css` `text/css`; `.svg` `image/svg+xml`; `.woff2` `font/woff2`; `.woff` `font/woff`; `.mp3` `audio/mpeg`; `.json` `application/json`; `.png` `image/png`; `.map` dan tak dikenal `application/octet-stream` |
| `Accept-Encoding: gzip` | gzip on-the-fly bila tipe ada di `gzip_types` dan ≥256 byte: `Content-Encoding: gzip`, chunked, `ETag` jadi weak `W/"…"`, `Vary: Accept-Encoding`. woff2 dan mp3 tidak dikompres. `Vary` juga muncul tanpa permintaan gzip untuk tipe yang bisa dikompres. Tidak ada brotli |
| `If-None-Match` cocok / `If-Modified-Since` **sama persis** dengan mtime (`if_modified_since exact`; tanggal lebih baru tetap 200, dicek ulang S3) | 304 |
| `Range: bytes=0-` | 206, `Content-Range: bytes 0-9742/9743`. Beberapa rentang -> `multipart/byteranges` (boundary penghitung per proses), tidak terpenuhi -> 416 + `Content-Range: bytes */<len>` [O, S3] |
| file tidak ada, direktori (`/assets/frappe`, `/assets/frappe/`) | 404 `text/html` body HTML nginx 146 byte |
| `HEAD` | 200 tanpa body |
| `POST` (dan method lain selain GET/HEAD) | 405 Not Allowed bila file ada; 404 bila tidak (try_files lebih dulu) [O, S3] |
| `..` | dinormalisasi nginx sebelum location, sehingga tidak bisa keluar dari root (`/assets/../x` jatuh ke Frappe → 404) |
| query string (`?v=`) | diabaikan |

## 3. Contoh request/response nyata (oracle, 2026-12-07)

Nilai `sid` (selain `Guest`) dan CSRF disamarkan. `Date`/`Server` dan 5 header keamanan nginx
dihilangkan dari contoh kecuali disebut.

### 3.1 `GET /login` tanpa sesi

```text
GET /login HTTP/1.1
Host: oracle.localhost

HTTP/1.1 200 OK
Content-Type: text/html; charset=utf-8
Content-Length: 34132
Vary: Accept-Encoding
X-Page-Name: login
X-From-Cache: False
Link: </assets/frappe/dist/css/website.bundle.KMSTKB73.css>; rel=preload; as=style,</assets/frappe/dist/css/login.bundle.VI46WCZ6.css>; rel=preload; as=style,</assets/frappe/dist/js/frappe-web.bundle.Z4QAYSAD.js>; rel=preload; as=script,</website_script.js>; rel=preload; as=script,</assets/frappe/icons/lucide/icons.svg?v=1796609268.0>; rel=preload; as=fetch; crossorigin,</assets/frappe/icons/timeless/icons.svg?v=1796609268.0>; rel=preload; as=fetch; crossorigin,</assets/frappe/icons/espresso/icons.svg?v=1796609268.0>; rel=preload; as=fetch; crossorigin
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=Guest; Expires=Mon, 14 Dec 2026 05:49:09 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=no; Path=/; SameSite=Lax
Set-Cookie: full_name=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=Guest; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax
X-Frame-Options: SAMEORIGIN            (nginx)
...4 header keamanan nginx lain
```

`sid=Guest` adalah literal, bukan rahasia. `Max-Age=612000` = 170 jam, dan `Expires` = Date + 170 jam.
Cookie adalah wewenang catatan auth. Dengan `Accept-Encoding: gzip`, nginx mengirim
`Content-Encoding: gzip` secara chunked. Langsung dari gunicorn: header yang sama minus header nginx.
[O]

Potongan body (whitespace asli, `\t` = tab):

```text
\n<!DOCTYPE html>\n<!-- Built on Frappe. https://frappeframework.com/ -->\n<html lang="en" dir="ltr">\n<head>
\t\t<meta name="title" content="Login"><meta name="language" content="en"><meta property="og:type"  content="article"><meta property="og:title"  content="Login"><meta name="twitter:title" content="Login"><meta name="twitter:card" content="summary">
\t<title>Login</title>
...
\t\twindow.dev_server = 0;\n\t\twindow.socketio_port = 9000;\n\t\twindow.show_language_picker = false;
<body frappe-session-status="logged-out" data-path="login" class="">
<div id="page-login" data-path="login">
...
<footer class="web-footer">…(664 byte, §5.2)…</footer><div id="all-symbols" style="display:none"></div><script type="text/javascript">fetch(`/assets/frappe/icons/lucide/icons.svg?v=${window._version_number}` …
\t<!-- js should be loaded in body! -->\n\t<script>\n\t\tfrappe.boot = {"lang":"en",…}\n\t\t// for backward compatibility of some libs\n\t\tfrappe.sys_defaults = frappe.boot.sysdefaults;\n\t</script>
\t<script type="text/javascript" src="/assets/frappe/dist/js/frappe-web.bundle.Z4QAYSAD.js"></script>
\t<script type="text/javascript" src="/website_script.js"></script>
<script>// login.js
// don't remove this line (used in test)

window.disable_signup = true;
window.show_footer_on_login = false;
…
\t<script>frappe.csrf_token = "None";</script></body>
</html>
```

Elemen yang dipakai Playwright (`e2e/tests/helpers.ts`): `#login_email`, `#login_password`, dan
`section.for-login .form-login button[type="submit"]` (`<button class="es-button w-full"
data-variant="solid" type="submit">`). Semuanya dari `login.html`. [O]

### 3.2 `GET /desk` tanpa sesi

```text
GET /desk HTTP/1.1
Host: oracle.localhost

HTTP/1.1 301 MOVED PERMANENTLY
Content-Type: text/html; charset=utf-8
Content-Length: 0
X-Page-Name: desk
X-From-Cache: False
Location: /login?redirect-to=%2Fdesk
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=Guest; Expires=…; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=no; Path=/; SameSite=Lax
Set-Cookie: full_name=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=Guest; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax
```

Tidak ada header `Link` karena daftar preload kosong. Reason phrase `MOVED PERMANENTLY` berasal dari
werkzeug; nginx sendiri menulis `Moved Permanently`.

### 3.3 `GET /desk` (juga `/desk/kt-simple`, `/desk/kt-simple/new`) sebagai Administrator

```text
GET /desk/kt-simple HTTP/1.1
Host: oracle.localhost
Cookie: sid=<SID>; …

HTTP/1.1 200 OK
Content-Type: text/html; charset=utf-8
Content-Length: 168461
Vary: Accept-Encoding
X-Page-Name: desk
X-From-Cache: False
Link: </assets/frappe/dist/css/desk.bundle.GPRFI6XE.css>; rel=preload; as=style,</assets/frappe/dist/css/report.bundle.3KSJT6MS.css>; rel=preload; as=style,</assets/frappe/dist/js/libs.bundle.2C7YIMWO.js>; rel=preload; as=script,</assets/frappe/dist/js/billing.bundle.36I6UHPJ.js>; rel=preload; as=script,</assets/frappe/dist/js/desk.bundle.IXLOD7NR.js>; rel=preload; as=script,</assets/frappe/dist/js/list.bundle.QEC7Z6ZA.js>; rel=preload; as=script,</assets/frappe/dist/js/form.bundle.YPRKEMU4.js>; rel=preload; as=script,</assets/frappe/dist/js/controls.bundle.OFSVREPW.js>; rel=preload; as=script,</assets/frappe/dist/js/report.bundle.ZPXD3SHJ.js>; rel=preload; as=script,</assets/frappe/dist/js/telemetry.bundle.RXBBNH3H.js>; rel=preload; as=script,</assets/frappe/icons/lucide/icons.svg?v=1796609268.0>; rel=preload; as=fetch; crossorigin,</assets/frappe/icons/timeless/icons.svg?v=1796609268.0>; rel=preload; as=fetch; crossorigin
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=…; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
```

Untuk user login, hanya cookie `sid` yang dikirim ulang. Body lengkap di luar boot dan CSRF di bawah ini.
Body ini juga output render minijinja dari `www/desk.html` upstream, byte demi byte [O, P]:

```html
<!DOCTYPE html>
<html data-theme-mode="light" data-theme="light" dir=ltr lang="en">
	<head>
		<meta charset="UTF-8">
		<!-- Chrome, Firefox OS and Opera -->
		<meta name="theme-color" content="#0089FF">
		<!-- Windows Phone -->
		<meta name="msapplication-navbutton-color" content="#0089FF">
		<!-- iOS Safari -->
		<meta name="apple-mobile-web-app-status-bar-style" content="#0089FF">
		<meta content="text/html;charset=utf-8" http-equiv="Content-Type">
		<meta content="utf-8" http-equiv="encoding">
		<meta name="author" content="">
		<meta name="viewport" content="width=device-width, initial-scale=1.0,
			maximum-scale=1.0, minimum-scale=1.0, user-scalable=no, minimal-ui, viewport-fit=cover">
		<meta name="apple-mobile-web-app-capable" content="yes">
		<meta name="apple-mobile-web-app-status-bar-style" content="white">
		<meta name="mobile-web-app-capable" content="yes">
		<title>Frappe</title>
		
		<link rel="shortcut icon"
			href="/assets/frappe/images/frappe-favicon.svg" type="image/x-icon">
		<link rel="icon"
			href="/assets/frappe/images/frappe-favicon.svg" type="image/x-icon">
		<link type="text/css" rel="stylesheet" href="/assets/frappe/dist/css/desk.bundle.GPRFI6XE.css"><link type="text/css" rel="stylesheet" href="/assets/frappe/dist/css/report.bundle.3KSJT6MS.css">
	</head>
	<body>
		<div class="centered splash">
	<img src="/assets/frappe/images/frappe-framework-logo.svg"
		style="width: auto; max-width: 200px;">
</div>
		<div class="main-section">
			<header></header>
			<div id="body"></div>
			<footer></footer>
		</div>
		<div id="all-symbols" style="display:none"></div>
		<div id="build-events-overlay"></div>

		<script type="text/javascript">
			window._version_number = "1796609268.0";
			// browser support
			window.app = true;
			window.dev_server = 0;

			if (!window.frappe) window.frappe = {};

			frappe.boot = <BOOT-JSON>;
			frappe._messages = frappe.boot["__messages"];
			frappe.csrf_token = "<CSRF-56-HEX>";


		</script><script type="text/javascript">fetch(`/assets/frappe/icons/lucide/icons.svg?v=${window._version_number}`, …);</script>…(5 skrip ikon, tanpa pemisah)…
	<script type="text/javascript" src="/assets/frappe/dist/js/libs.bundle.2C7YIMWO.js"></script>
	
	…(8 skrip, tiap skrip diikuti "\n\t\n\t")…

	

		
		<audio preload="auto" id="sound-email" volume=0.1>
			<source src="/assets/frappe/sounds/email.mp3"></source>
		</audio>
		…(7 audio)…
	<script src="/assets/frappe/dist/js/flow_launcher.bundle.4OJYS4AM.js" defer data-island="/assets/frappe/dist/flow/frappe.flow.chat.island.CkOJuTbe.js" data-island-css="/assets/frappe/dist/flow/frappe.island.BQybrvTG.css"></script></body>
</html>
```

Baris terakhir sebelum `</body>` adalah sisipan Flow launcher, bukan bagian `desk.html`. File tidak
diakhiri newline.

### 3.4 `GET /login` sebagai Administrator

```text
HTTP/1.1 301 MOVED PERMANENTLY
Content-Type: text/html; charset=utf-8
Content-Length: 0
X-Page-Name: login
X-From-Cache: False
Location: /desk
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=…; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
```

`GET /login?redirect-to=/desk/kt-simple` (header `Host: oracle.localhost` tanpa port) →
`Location: http://oracle.localhost/desk/kt-simple`.

### 3.5 `GET /website_script.js`

```text
HTTP/1.1 200 OK
Content-Type: text/javascript; charset=utf-8
Content-Length: 25
X-Page-Name: website_script.js
X-From-Cache: False
Cache-Control: public,max-age=300,stale-while-revalidate=10800

// website_script.js\n\n\n\n\n
```

Tidak ada `Set-Cookie` (karena `public`), tidak ada `Link`. Body tidak di-gzip karena < 256 byte. Hasil
sama dengan atau tanpa cookie sesi.

### 3.6 Aset

```text
GET /assets/frappe/dist/js/desk.bundle.IXLOD7NR.js
HTTP/1.1 200 OK
Content-Type: application/javascript
Content-Length: 1441208
Last-Modified: Mon, 07 Dec 2026 01:56:19 GMT
Vary: Accept-Encoding
ETag: "6b161243-15fdb8"
Accept-Ranges: bytes
(+5 header keamanan nginx)

GET /assets/frappe/sounds/email.mp3   Range: bytes=0-
HTTP/1.1 206 Partial Content
Content-Type: audio/mpeg
Content-Length: 9743
Content-Range: bytes 0-9742/9743
ETag: "6b161152-260f"

GET /assets/frappe/nope.js
HTTP/1.1 404 Not Found
Content-Type: text/html
Content-Length: 146
```

## 4. Query DB yang terlibat

Trace di bawah diambil dari `bench console` (baca-saja; `frappe.db.sql` dibungkus logger, lalu
`get_html_for_route`, lalu `rollback`) dengan Redis oracle dalam keadaan hangat. Banyak sumber lain sudah
tersaji dari cache (`client_cache`/Redis), sehingga daftar ini **bukan** daftar lengkap pada cache
dingin. Kolom "sumber data" melengkapinya dari source. [O untuk trace, S untuk sumber]

`login` (Guest), urutan trace:

1. `SELECT name FROM tabStudio App WHERE route=%s ORDER BY creation DESC LIMIT 1`. Dari
   `StudioAppRenderer.can_render`; bagian resolusi path, tidak perlu di Karat.
2. `SELECT name FROM tabHelp Article WHERE route=%s AND published=1 ...`, dari `DocumentPage`. Idem.
3. `SELECT name FROM tabWeb Page WHERE route=%s AND published=1 ...`. Idem.
4. `SELECT name,route,modified FROM tabWeb Page WHERE published=1 AND dynamic_route=1 ...`. Idem.
5. `SELECT name,client_id,base_url,provider_name,icon FROM tabSocial Login Key WHERE enable_social_login=1 ORDER BY name ASC`.
6. `SELECT field,value FROM tabSingles WHERE field IN (%s) AND doctype=%s`, untuk `LDAP Settings.enabled`.
7. `SELECT name FROM tabWebsite Route Meta WHERE name=%s LIMIT 1` (`MetaTags.has_meta_tags("login")`).

Sumber data `/login` di luar trace (cache): `tabSingles` Website Settings (seluruh field, plus child
`tabTop Bar Item` `parentfield IN (top_bar_items, footer_items)` `ORDER BY idx`); System Settings
(`app_name`, `disable_user_pass_login`, `allow_login_using_mobile_number`, `allow_login_using_user_name`,
`login_with_email_link`, `language`, `time_zone`, `float_precision`, `currency_precision`, `date_format`,
`time_format`, `first_day_of_the_week`, `number_format`, `rounding_method`, `currency`); Navbar Settings
`app_logo`; `tabWebsite Theme` `Standard`; `tabWeb Template` `Standard Footer` (`standard=1`, template dari
file); `tabUser.time_zone` untuk Guest (null); app terpasang (`apps_data`); dan daftar bahasa aktif untuk
negosiasi bahasa Guest.

`desk` (Administrator), urutan trace: query boot (`tabNotification Log` count, `tabUser.creation`,
`tabInstalled Application.is_setup_complete`, gravatar `tabUser.user_image LIKE`, `tabContact.image LIKE`,
satu `tabSingles` value), lalu `tabWebsite Route Meta` untuk `desk`. Query boot adalah topik catatan boot.
Tambahan khas halaman ini: pembuatan CSRF pertama menjalankan `UPDATE tabSessions SET sessiondata=…,
lastupdate=… WHERE sid=<sid_hash>`, update `tabUser` `last_active`/`last_ip`, lalu COMMIT (§2.4). [S, efek O]

`website_script.js`: query resolusi path 1–3 di atas, lalu dari cache `tabSingles` Website Script
(`javascript`, `modified`), Website Settings (`modified`, `google_analytics_id`,
`google_analytics_anonymize_ip`, `enable_view_tracking`), dan `tabWebsite Theme` (`js`, `modified`).

Nilai oracle yang relevan [O]: Website Settings `app_name=Frappe`, `disable_signup=1`,
`show_footer_on_login=0`, `show_language_picker=0`, `website_theme=Standard`, `favicon=NULL`,
`modified=2026-12-07 07:49:39.819267`. System Settings `app_name=Frappe`, `disable_user_pass_login=0`,
`login_with_email_link=1`, `language=en`, `time_zone=Asia/Jakarta`, `enable_telemetry=0`. Website Script
`javascript=NULL`, `modified=2026-12-07 07:49:40.062795`. Website Theme `Standard` `modified=2020-06-15`.
Social Login Key aktif: tidak ada.

## 5. Kebutuhan M1

### 5.1 Wajib nyata

1. **Router www** (karat-http): `GET`/`HEAD` `/login`, `/desk`, `/desk/{*rest}`, `/website_script.js`.
   Redirect slash akhir ala nginx (`/x/` → 301 `Location: /x`). Redirect `website_redirects`
   (`/app`, `/app/*` → `/desk...` dengan forward query, `/apps` → `/desk`) murah dan disarankan.
2. **`/desk` untuk Guest**: 301 `Location: /login?redirect-to=<quote_plus(path ter-decode)>`, body
   kosong, `Content-Type: text/html; charset=utf-8`, `X-Page-Name: desk`, `X-From-Cache: False`,
   `Cache-Control` no-store, dan cookie Guest dari lapisan auth.
3. **`/desk` untuk Administrator**: render `www/desk.html` upstream dengan minijinja (§7.2). Isinya:
   - boot nyata dari catatan boot, diserialisasi kompatibel orjson;
   - CSRF dari sesi: buat 56 hex bila belum ada, simpan ke store sesi yang **sama** dengan yang diperiksa
     validasi CSRF pada `savedocs`. Kalau berbeda, langkah Save gagal 400;
   - `build_version` dari mtime `assets.json` salinan Karat;
   - daftar `app_include_*` dan `sounds` dari snapshot hook (§7.4);
   - header `Link` dengan aturan 1000 byte, `X-Page-Name: desk`, `X-From-Cache: False`, dan
     `Cache-Control` no-store.
   Semua `/desk/*` memberi HTML yang sama.
4. **`/login` untuk Guest**: render `www/login.html` upstream dengan minijinja, memakai override
   `templates/web.html` (§7.2). Isinya:
   - konteks dari Website Settings dan System Settings;
   - boot web `get_boot_data()` nyata. `assets_json` wajib ada karena `frappe.require` di frappe-web
     memakainya, kalau tidak terjadi TypeError di console;
   - pengganti `<!-- csrf_token -->` → `<script>frappe.csrf_token = "None";</script>` untuk Guest;
   - header `Link`, `X-Page-Name: login`, dan cookie Guest.
   Untuk user yang sudah login: 301 `Location: /desk`, atau URL absolut dari `sanitize_redirect` bila ada
   `redirect-to`.
5. **`/website_script.js`**: render `www/website_script.js` upstream (Website Script, theme js, GA,
   `enable_view_tracking`). Pakai heuristik 10 menit untuk `Cache-Control: public,...`, dan cookie tidak
   dikirim bila `public`. Body oracle: `"// website_script.js\n\n\n\n\n"`.
6. **`/assets/**`** dari salinan lokal `var/assets` (§5.5). Semua file yang dirujuk HTML, CSS, dan
   `frappe.require` harus ada. Chrome mencatat setiap 404 sumber daya sebagai pesan console bertipe
   `error` ("Failed to load resource"), dan `watchErrors` di Playwright akan menangkapnya. Yang wajib:
   200/404, MIME setara nginx, `Last-Modified` dan 304, Range/206 (untuk `<audio preload>`), HEAD, tanpa
   `Cache-Control` dan tanpa cookie.
7. **`<audio>` dan `#all-symbols` di desk.html** harus utuh. Fungsi `frappe.utils.play_sound` mencari
   elemen `#sound-*`.

### 5.2 Boleh stub (daftarkan di `docs/stubs.md`)

| Endpoint / fitur | Perilaku stub persis | Kenapa aman untuk fixture | Hapus di |
| --- | --- | --- | --- |
| `/login`: blok footer `web_block("Standard Footer")` | Cetak konstanta 664 byte di bawah ini, hanya bila Website Settings `footer_items` kosong dan `copyright`, `address`, `footer_powered`, `footer_logo`, `footer_template` kosong. Selain itu error 500 dengan pesan jelas, bukan output yang menyimpang diam-diam | Oracle mencetak persis konstanta ini untuk Website Settings fixture [O]. Footer disembunyikan login.js (`show_footer_on_login=0`) | M5 (port normalisasi BeautifulSoup + render footer.html) |
| `/login`: social login, LDAP | `provider_logins=[]`, `social_login` dan `ldap_settings` tidak di-set. Bila `tabSocial Login Key` punya baris `enable_social_login=1` atau `LDAP Settings.enabled=1`, log `WARN` | Oracle fixture: kosong dan 0 [O]. SPEC menunda social login dan LDAP ke M7 | M7 |
| `/login`: navbar `web_block` saat `show_language_picker=1` | Blok navbar kosong dan log `WARN` | Fixture `show_language_picker=0`, sehingga oracle juga tidak merender navbar [O] | M7 |
| `/login` dan `/desk`: Website Route Meta | Tidak dibaca. Meta tag hanya dari context | Fixture tidak punya baris `Website Route Meta` (query oracle tidak menemukan baris) | M5 |
| Path website lain (bukan `/api`, `/assets`, `/socket.io`, dan halaman di atas) | `404`, `Content-Type: text/html; charset=utf-8`, body pendek, tanpa `Link` | Alur slice tidak mengunjunginya. Oracle merender halaman 404 website lengkap (10523 byte, `X-Page-Name: 404`, `Cache-Control: private,max-age=300,stale-while-revalidate=10800`) | M4 |

Konstanta footer (literal Rust; `\n` dan `\t` adalah escape) [O]:

```text
<footer class="web-footer">\n<div class="container">\n<div class="footer-logo-extension">\n<div class="row">\n<div class="text-left col-md-6"></div>\n<div class="text-right col-md-6">\n</div>\n</div>\n</div>\n<div class="footer-links">\n<div class="row">\n<div class="footer-col-left col-sm-6"></div>\n<div class="footer-col-right col-sm-6"></div>\n</div>\n</div>\n<div class="footer-info">\n<div class="row">\n<div class="footer-col-left col-sm-6 col-12">\n</div>\n<div class="footer-col-right col-sm-6 col-12 footer-powered">\n\t\t\tBuilt on <a class="text-muted" href="https://frappeframework.com?source=website_footer" target="_blank">Frappe</a>\n</div>\n</div>\n</div>\n</div>\n</footer>
```

### 5.3 Deviasi yang diusulkan (catat di `docs/deviations.md`)

| Usulan | Deviasi | Alasan |
| --- | --- | --- |
| DEV-6 | `/desk` tidak menyisipkan `<script …flow_launcher…>` sebelum `</body>` (hook `after_request` `frappe.flow.launcher.add_to_page`) | Flow adalah non-goal SPEC. Menyisipkannya membuat tombol dan Cmd/Ctrl+I membuka chat yang memanggil API `frappe.flow.*`, yang tidak ada di Karat, sehingga fiturnya palsu. Tanpa skrip ini Desk tetap jalan; tiga request `flow_launcher`/`dist/flow/*` dari HAR hilang |
| DEV-7 | Bahasa Guest di `/login` selalu `en`, tanpa negosiasi `Accept-Language`/`preferred_language`/`_lang` | SPEC: terjemahan ditunda ke M7. Oracle merender `de` untuk `Accept-Language: de` [O]. Playwright memakai `en-US`, jadi hasilnya sama |
| DEV-8 (bila tidak diimplementasikan) | Header keamanan nginx, `ETag`, dan gzip tidak dikirim Karat | Ketiganya berasal dari nginx deployment oracle, bukan Frappe. Disarankan tetap ditiru (§7.5), sehingga deviasi ini tidak perlu |

### 5.4 Keputusan: minijinja + template upstream, bukan port manual

Pilihan yang dibandingkan: (a) render template upstream dengan minijinja, (b) port manual ke template atau
kode Rust milik Karat.

Rekomendasi: **(a)**, dengan tiga penyesuaian terukur:

1. Satu override `templates/web.html` milik Karat. Isinya macro `main_content()` dan `sidebar()`
   di-inline, dan cabang `show_sidebar` dibuang. Halaman login tidak memakai sidebar; modul website
   adalah non-goal.
2. `web_block` diimplementasikan di Rust. M1 memakai stub konstanta footer (§5.2).
3. Fungsi global dan filter Frappe di-port ke Rust (§7.3).

Alasan:

- Bukti: desk.html identik byte demi byte [P]. Login identik kecuali urutan meta (cukup pakai
  `preserve_order`) dan footer BeautifulSoup [P]. Termasuk ±700 baris `login.js` yang di-include dengan
  `tojson` dan `.format()`.
- Naik tag (SPEC "Upstream rilis tiap bulan") cukup dengan menyalin ulang template. Port manual harus
  di-diff ulang tiap rilis untuk ±1000 baris HTML dan JS.
- Sesuai D10 (minijinja sudah dipilih untuk print format dan email).
- Risiko (a) sempit dan terdeteksi saat startup: template yang tidak bisa di-compile langsung gagal saat
  `karat serve` mulai. Uji equivalence (render Karat vs HTML oracle yang disimpan) menangkap pergeseran.

### 5.5 Mendapatkan salinan aset dan template

- Aset: `scripts/karat-env.sh` (sudah ada di repo) menjalankan
  `docker compose -p karat-oracle exec -T backend tar -chf - -C /home/frappe/frappe-bench/sites/assets --exclude='./frappe/node_modules' --exclude='*/.cache' .`
  ke `var/assets` (±107 MB), dengan penanda `.tag`. `tar -h` mengikuti symlink `frappe →
  apps/frappe/frappe/public`. **mtime dipertahankan**: `var/assets/assets.json` ber-mtime `1796609268`, sama
  dengan oracle, sehingga `build_version` Karat juga `"1796609268.0"`. [O] `docker cp` juga mempertahankan
  mtime [O], tetapi hanya mengikuti symlink teratas (`-L`). Symlink `frappe` di dalamnya tetap tersalin
  sebagai symlink absolut yang menggantung, jadi `tar -h` lebih tepat.
- `node_modules` tidak disalin. Untuk M1 aman: `KT Simple` hanya punya Data, Int, Currency, Select,
  Date, Link, dan Text Editor (Quill ada di bundle). Runtime yang membaca `/assets/frappe/node_modules/`
  adalah `ace-builds` (control Code), `html5-qrcode` (scanner), `photoswipe`, `js-sha256`, dan `qz-tray`
  (print) [S]. Salin subset itu di M4.
- Template: perlu `apps/frappe/frappe/www/`, `templates/`, dan `website/web_template/` pada tag yang
  sama. Usulan: `karat-env.sh` menyalinnya dari container yang sama ke `var/frappe/` (dengan `.tag`).
  Alternatifnya membaca `reference/frappe/frappe/` langsung, tetapi `reference/` hanya ada di mesin dev.
  M6 (tanpa oracle) memakai hasil build dari tag (D14).

## 6. Jebakan dan kasus tepi

1. **Autoescape**. minijinja meng-escape otomatis file `.html` secara default. Frappe **tidak** (Jinja2
   `autoescape=False`). Wajib `env.set_auto_escape_callback(|_| AutoEscape::None)`. Kalau tidak, boot dan
   tag `<script>` hasil `include_*` rusak. [P]
2. **Block di dalam macro** di `templates/web.html` ditolak minijinja (lihat §5.4). Override harus
   diletakkan **setelah** `{% extends %}`. Bila ditaruh sebelumnya, komentar atau whitespace di depan
   `extends` ikut tercetak.
3. **Newline sebelum `<!DOCTYPE html>`** di `/login` berasal dari `{% from %}` sebelum `{% extends %}`.
   minijinja meniru ini dengan benar. Jangan "rapikan". [P]
4. **Urutan map**. `metatags` dan `assets_json` harus urut-sisip. Aktifkan fitur `preserve_order`
   (IndexMap) di minijinja. Tanpa itu, urutan meta di HTML berbeda. [P]
5. **`"None"` untuk CSRF Guest**: Python f-string terhadap `None`. HAR membuktikan `login.js` mengirim
   header `X-Frappe-CSRF-Token: None` saat login. [O]
6. **CSRF dibuat malas di `/desk`** dan di-commit walau request GET (§2.4). Karat harus menulis ke store
   sesi yang sama dengan pemeriksa CSRF, dan tidak boleh me-rollback tulisan ini. Ini menyimpang dari
   aturan "GET di-rollback" di SPEC "Jalur satu request".
7. **`build_version`** = `str(float(mtime))` Python. Di Rust, `format!("{:?}", secs_f64)` memberi `"…0"`
   untuk nilai bulat. Untuk mtime dengan nanodetik, Python menghitung `sec + nsec*1e-9`, sedangkan
   `Duration::as_secs_f64` menghitung `sec + nsec/1e9`. Ulp terakhir bisa berbeda. Hitung dengan rumus
   Python. Salinan `tar` dan `docker cp` membuat nsec = 0, jadi tidak muncul di M1.
8. **Link header berhenti** pada link pertama yang membuat total > 1000 byte, bukan dilewati. Ikon
   dihitung dengan `?v=`.
9. **`X-Page-Name: desk`** untuk semua `/desk/*`, bukan path lengkap.
10. **Resolusi path Frappe bisa dibajak data**: Web Page terbit dengan `route = "login"` akan menang atas
    `www/login.html`, karena `DocumentPage` dicoba sebelum `TemplatePage`. `desk` kebal karena di-hardcode.
    Karat memakai routing statis. Untuk fixture tidak ada barisnya [O], tetapi ini perlu dicatat.
11. **`/desk/` (slash akhir)**: perilaku nginx (301 ke `/desk`) berbeda dengan Frappe tanpa nginx (render
    langsung, atau `redirect-to=%2Fdesk%2F` untuk Guest). Tiru nginx, karena itu yang terlihat di oracle
    `:8020`.
12. **`redirect-to` absolut** untuk user login memakai header Host apa adanya. Karat diakses Playwright
    lewat `127.0.0.1:8021`, jadi Location-nya `http://127.0.0.1:8021/...`. Jangan mengganti dengan nama
    site.
13. **Boot tanpa escape `</script>`**: string boot yang memuat `</script>` merusak halaman di oracle.
    Ditiru (jangan escape `/`). serde_json juga tidak meng-escape `/`, jadi aman-sama.
14. **`DebugUndefined` vs `Lenient`**: bila context Karat lupa sebuah key, oracle akan mencetak
    `{{ key }}` sedangkan Karat mencetak `""`. Pasang tes: HTML render tidak boleh memuat `{{`, dan jalankan
    unit test dengan `UndefinedBehavior::SemiStrict` untuk menangkap key yang hilang.
15. **`_()` identitas** hanya terverifikasi untuk string di halaman ini dengan `lang=en`. Katalog `en`
    upstream tetap punya override (lihat `boot.__messages`, misalnya nama negara). Jangan berasumsi `_` =
    identitas untuk template lain.
16. **`disable_signup`** adalah int, tetapi `login.js` memakai `{{ disable_signup and "true" or "false" }}`.
    Pertahankan tipe int agar semantik truthy sama.
17. **Heuristik `website_script.js`** membandingkan `modified` (naive, zona System Settings
    `Asia/Jakarta`) dengan jam sekarang di zona yang sama. Jangan bandingkan dengan UTC. Selama 10 menit
    setelah Website Settings atau Website Script diubah, respons tidak `public` dan membawa cookie.
18. **MIME `.js`**: nginx `application/javascript`, Frappe untuk `website_script.js` `text/javascript`.
    `mime_guess` di Rust bisa berbeda dari nginx (periksa versi saat implementasi). Pakai tabel override
    eksplisit.
19. **Semua 404 aset adalah error console** di Chromium. File yang dirujuk boot (`assets_json`), CSS
    (`url(...)`), atau `frappe.require` harus ada di `var/assets`.
20. **POST ke halaman**: Frappe merender halaman juga untuk POST (CSRF diperiksa dulu). Logged-in POST
    `/desk` tanpa token menjawab 400. Tidak ada di slice; cukup GET/HEAD, method lain 405/404 sesuai
    keputusan tim (catat bila beda).

## 7. Usulan desain Rust

### 7.1 Pembagian crate

- `karat-http`:
  - router www: route `/login`, `/desk`, `/desk/{*rest}`, `/website_script.js`, `/app`, `/app/{*rest}`, `/apps`;
  - `nest_service("/assets", AssetService)`;
  - layer `TrailingSlashRedirect` dan `NginxCompatHeaders`;
  - finalisasi respons halaman: default `Cache-Control` no-store, cookie hanya bila tidak `public`;
  - fallback 404 (stub).
- `karat-desk::www`: renderer halaman (`render_desk`, `render_login`, `render_website_script`),
  `WwwEnv` (minijinja `Environment<'static>` sekali per proses), `AssetManifest`, `DeskHooks`, boot web
  `get_boot_data`, dan fungsi global Jinja.
- `karat-auth`: `session.csrf_token()` yang malas dan persisten, ditambah cookie (di luar catatan ini).
- `karat-db`: pembaca Singles (`Website Settings`, `System Settings`, `Navbar Settings`, `LDAP Settings`,
  `Website Script`) dan query `Social Login Key`/`Website Theme`.
- `karat-core`: `Ctx` (site, user, `lang`, sesi, request host/scheme). Fungsi renderer menerima `&mut Ctx`
  secara eksplisit.

### 7.2 Environment minijinja

Konfigurasi minimum yang lolos uji equivalence [P]: minijinja `3.1.0` dengan fitur default + `json`,
`preserve_order`, `serde`; minijinja-contrib `3.1.0` dengan fitur `pycompat`.

```rust
let mut env = Environment::new();
env.set_auto_escape_callback(|_| AutoEscape::None);           // Jinja2 Frappe: autoescape=False
env.set_undefined_behavior(UndefinedBehavior::Lenient);       // SemiStrict di unit test
env.set_unknown_method_callback(minijinja_contrib::pycompat::unknown_method_callback); // .lower() .format()
minijinja_contrib::add_to_environment(&mut env);              // striptags
env.add_template("templates/web.html", include_str!("../templates/web.html"))?; // override, menang atas loader
env.set_loader(frappe_loader(upstream_root));                 // "frappe/templates/x" -> "templates/x"
```

`frappe_loader` membungkus `minijinja::path_loader(var/frappe)`. Nama berawalan `frappe/` dipetakan ke
tanpa prefiks, meniru `PrefixLoader`. Saat startup, compile semua template M1 dan gagal cepat
(`WwwError::Template`) bila ada yang rusak.

### 7.3 Global, filter, dan state per-render

- `include_script(path, preload=true)`, `include_style(path, rtl=none, preload=true)`,
  `include_icons(path, preload=true)`, `bundled_asset(path, rtl=none)`: fungsi dengan `&mut State` yang
  mencatat ke extension render-lokal `state.get_or_insert_extension::<PreloadAssets>()`. Ambil kembali
  dengan `Template::render_captured(..)` lalu `captured.state().get_extension::<PreloadAssets>()`. Tidak
  perlu `Mutex` atau state global, sesuai aturan "tanpa state global per request".
- `is_rtl(rtl=none)` membaca `lang` dari context. `_(s, ...)` mengembalikan `s` (en, M1).
  `resolve_class(*classes)` di-port dari `jinja_globals.py:5`. `web_block(template, values=, **kw)`
  mengembalikan konstanta footer atau error (§5.2).
- Filter: `abs_url`, `len`, `json` (`frappe.as_json`), `int` (`cint`), `str`, `flt`.
- `frappe` (namespace per render): `session.user`, `socketio_port` (conf atau `None`), `utils.orjson_dumps`,
  `utils.ceil`, `json_handler` (placeholder yang diabaikan), `lang`. Lalu `dev_server = 0`.
- `boot` dikirim sebagai `Object` pembungkus `Arc<serde_json::Value>` (`BootJson`).
  - `get_value` dipakai untuk `boot.lang`.
  - `orjson_dumps(boot, default=...)` men-downcast ke `BootJson` lalu menulis JSON kompak gaya orjson.
    Hasilnya diberikan sebagai safe string.
  - Dengan begitu boot tidak bolak-balik dikonversi ke `minijinja::Value`, sehingga tipe int/float/null
    dan urutan key aman.

```rust
#[derive(Default)]
pub struct PreloadAssets { pub style: Vec<String>, pub script: Vec<String>, pub icons: Vec<String> }
impl PreloadAssets {
    /// website/utils.py:add_preload_for_bundled_assets + _fit_links_within_limit(…, 1000)
    pub fn link_header(&self, build_version: &str) -> Option<String>;
}

pub struct AssetManifest { map: IndexMap<String, String>, build_version: String }
impl AssetManifest {
    /// assets.json lalu .update(assets-rtl.json); build_version = repr float Python dari mtime.
    pub fn load(assets_dir: &Path) -> Result<Self, WwwError>;
    /// jinja_globals.bundled_asset + website.utils.abs_url
    pub fn bundled_asset(&self, path: &str, rtl: bool) -> String;
}

pub enum Page {
    Html { status: StatusCode, page_name: String, body: String, preload: PreloadAssets, cache: CachePolicy },
    Redirect { page_name: String, location: String },          // selalu 301 di M1
}
pub enum CachePolicy { NoStore, Public(&'static str) }          // Public => tanpa Set-Cookie

pub async fn render_desk(ctx: &mut Ctx, www: &WwwEnv) -> Result<Page, WwwError>;
pub async fn render_login(ctx: &mut Ctx, www: &WwwEnv) -> Result<Page, WwwError>;
pub async fn render_website_script(ctx: &mut Ctx, www: &WwwEnv) -> Result<Page, WwwError>;

#[derive(Debug, thiserror::Error)]
pub enum WwwError {
    #[error("template: {0}")] Template(#[from] minijinja::Error),
    #[error("aset tidak ditemukan: {0}")] AssetsMissing(PathBuf),
    #[error("web_block {0} belum didukung")] UnsupportedWebBlock(String),
    #[error(transparent)] Db(#[from] karat_db::Error),
}
```

### 7.4 Data hook

`app_include_js/css/icons`, `web_include_js/css/icons`, `sounds`, `app_logo_url`, `base_template`, dan
`website_redirects` adalah data literal di `hooks.py`. Usulan: ekspor sekali dari oracle (`bench console`:
`frappe.get_hooks(...)`) ke JSON yang di-commit, misalnya `crates/karat-desk/data/hooks.v16.63.1.json`.
Lalu muat dengan `include_str!`. Ditambah `conf.app_include_js/css` dari site config. Jangan
menulis ulang dari ingatan.

### 7.5 `AssetService` (nginx-compat)

- Basis: `tower_http::services::ServeDir::new(var/assets)`. Fitur yang sudah tersedia: Range/206,
  `Last-Modified`, `If-Modified-Since`/304, penolakan `..`, dan HEAD. Tanpa `append_index_html_on_directories`
  (direktori → 404, seperti nginx).
- Tambahan layer:
  - override `Content-Type` berdasarkan ekstensi, mengikuti tabel §2.13 (`.map` →
    `application/octet-stream`);
  - `ETag: "{mtime_secs:x}-{len:x}"` dan `If-None-Match` (opsional, untuk difftest header);
  - 405 untuk method selain GET/HEAD;
  - gzip opsional (`CompressionLayer`, hanya gzip, ≥256 byte, daftar `gzip_types` nginx, plus
    `Vary: Accept-Encoding`).
- Respons `/assets` tidak melewati finalisasi halaman: tanpa `Cache-Control` dan tanpa `Set-Cookie`.
- `NginxCompatHeaders` (disarankan, global): lima header keamanan dari `security_headers.conf`, untuk
  semua respons termasuk error.

### 7.6 Uji yang diusulkan

- Equivalence: simpan HTML oracle (`/desk` dengan boot dan CSRF dinormalkan, `/login` dengan boot
  dinormalkan) sebagai fixture `insta`. Bandingkan render Karat byte demi byte. Penanda `__BOOT__` dan
  `__CSRF__` dipakai seperti di Lampiran A.
- Unit: `bundled_asset` (bundle, rtl, fallback, abs_url), `link_header` (batas 1000 byte), repr
  `build_version`, `quote_plus` untuk `redirect-to`, dan heuristik 10 menit `website_script.js`.
- Difftest: `GET /website_script.js` (status, `Content-Type`, `Cache-Control`, body), Guest
  `GET /desk/kt-simple` (status, `Location`), dan `GET /assets/...` (status, `Content-Type`,
  `Content-Length`).

## Lampiran A: probe minijinja (cara mengulang)

Lokasi (scratchpad sesi, bukan repo): `/tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/m1-www/mj`.
Program Rust kecil yang:

1. memuat template dari `reference/frappe/frappe` lewat `path_loader`;
2. mendaftarkan global dan filter §7.3 dalam versi sederhana;
3. merender `www/desk.html` dan `www/login.html` dengan context yang meniru oracle;
4. men-diff hasilnya dengan HTML oracle setelah boot diganti `__BOOT__`, CSRF diganti `__CSRF__`, dan
   sisipan Flow launcher dibuang.

Hasil:

- `compile`: semua template M1 lolos kecuali `templates/web.html` ("block tags in macros are not allowed").
- `desk`: **IDENTIK** dengan oracle.
- `login` (dengan `web.html` versi inline macro): beda hanya di urutan `metatags` (probe memakai map
  terurut alfabetis), blok footer (BeautifulSoup), dan `<!-- csrf_token -->` (diganti oleh
  `add_csrf_token` di luar template, bukan bagian render).
- `syntax`: `dict(a, **b)` ok, `self.block()` ok, `from` sebelum `extends` ok, `.format()` ok,
  `for … if` ok, `ignore missing` ok, `none` dan bool dicetak `None`/`True` seperti Python, float `0.1`
  dan `1.0` ok.

## Lampiran B: koreksi dan hasil implementasi (tahap S3, 7 Des 2026)

Implementasi: `crates/karat-http/src/{nginx,static_files}.rs`, `crates/karat-desk/src/www/`,
`crates/karat-sdk/src/hooks/`. Antarmuka di [interfaces.md](interfaces.md).

- Keputusan §5.4 dijalankan: minijinja 3.1 + template upstream dari `KARAT_APPS` (D-3) + override
  `crates/karat-desk/templates/web.html`. `/login` Guest identik byte demi byte dengan oracle (selain
  `sitename`), termasuk boot web, meta tag, footer konstanta, dan `Link`; shell `/desk` identik setelah boot,
  CSRF, dan Flow launcher dinormalkan (`crates/karat-desk/tests/www_render.rs`, difftest `scenarios/www/`).
- `/` untuk Guest merender halaman login dengan `X-Page-Name: login` (`resolve_path` -> `get_home_page()`)
  [O]. Untuk user login: D-4 (`S-WWW-08`).
- `Location` semua respons halaman melewati `werkzeug.urls.iri_to_uri` (`Response.get_wsgi_headers`):
  `redirect-to` dengan spasi/non-ASCII di-quote, hostname diturunkan ke huruf kecil [S, O].
- Rewrite nginx `location /` juga berlaku untuk `/api/...` dan POST (`POST /api/method/ping/` -> 301) [O].
  Bila URI mentah memuat `%`, capture di `Location` di-escape (spasi, `"`, `#`, `%`, kontrol, byte >= 0x7F);
  tanpa `%` disalin apa adanya [O].
- `/assets/../x`: nginx menormalkan untuk pemilihan location tetapi meneruskan URI mentah ke Frappe (404
  `X-Page-Name: 404`) [O]. Karat meneruskan path mentah ke siklus Frappe (D-4 `S-WWW-01`).
- Nomor deviasi akhir: Flow launcher = DEV-9; gzip/`Server`/reason phrase nginx = DEV-10 (usulan DEV-8
  "header keamanan dan ETag" tidak perlu: keduanya ditiru). Usulan DEV-7 (bahasa Guest selalu `en`) tidak
  dipakai: bahasa dinegosiasikan nyata oleh `karat-auth` (S2), teks template tetap Inggris sebagai stub
  `S-WWW-03`.
- Footer `web_block` = `S-WWW-02`; social login/LDAP/hook signup = `S-WWW-11`; Website Route Meta =
  `S-WWW-10`; path website lain = `S-WWW-01` (D-4, bukan 404 seperti usulan §5.2, karena D-4 mengikat).
- Hooks (§7.4) memakai manifest Rust `karat-sdk::hooks` (D-12), bukan JSON dump; dump oracle hanya fixture uji.
