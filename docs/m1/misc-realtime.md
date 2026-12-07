# M1: endpoint pendukung Desk dan realtime (Socket.IO)

Catatan port untuk tiga method kecil yang dipanggil Desk di setiap halaman
(`get_session_default_values`, `getpage`, `get_notification_logs`), daftar method lain yang bisa terpanggil
selama alur slice, dan endpoint `/socket.io`. Crate yang terdampak: `karat-desk`, `karat-realtime`,
`karat-http`, sedikit `karat-db` dan `karat-auth`. Baseline: Frappe `v16.63.1` (`reference/frappe`), oracle
`http://oracle.localhost:8020`, ditangkap 2026-12-07.

Label verifikasi:

- **[O]** diverifikasi ke oracle yang berjalan (curl, query DB, `bench console`) saat menulis catatan ini.
- **[H]** terlihat di rekaman `e2e/har/desk-flow.har`.
- **[P]** diverifikasi dengan skrip Playwright sementara (bundle Desk asli, Chromium) terhadap oracle, termasuk
  eksperimen `page.route` yang mengganti respons di sisi browser. Skrip ada di scratchpad, bukan di repo.
- **[R]** diverifikasi dengan program Rust sementara (axum 0.8.9 + socketioxide 0.19.1) di scratchpad.
- **[S]** hanya dari membaca source; belum diamati di oracle.

Nilai `sid`, `csrf_token`, `__frappe_exc_id`, sid engine.io, dan sid Socket.IO disamarkan (`<SID>`, `<CSRF>`,
`<HEX56>`, `<EIO_SID>`, `<SIO_SID>`).

Data yang ditulis ke oracle selama riset: lima dokumen KT Simple berjudul `research-misc-rt-*` (masing-masing
insert lalu update, jadi ada baris `tabVersion`), plus sesi login. Tidak ada data lain yang diubah dengan sengaja.

## Ringkasan

1. `get_session_default_values` mengembalikan **string** berisi JSON (`{"message":"[]"}`), bukan array. Desk
   memanggil `JSON.parse(data.message)`. Array atau key yang hilang menghasilkan `console.error` [P]. Cukup
   dua query sederhana, jadi diimplementasikan nyata.
2. `getpage?name=desktop` dipanggil sekali per profil browser baru, tepat setelah login, lalu di-cache di
   `localStorage`. Responsnya `{"docs":[...]}` tanpa `message`. Field Page dan `roles` dari DB itu murah.
   `script` berisi dua template HTML yang dirender Jinja (konteks dari DB) plus `desktop.js`. Port penuhnya
   butuh Jinja yang bug-compatible (DebugUndefined, escape MarkupSafe), jadi untuk M1 diusulkan stub
   snapshot untuk `script`/`style` page `desktop` saja. Bila getpage gagal (404), console error dan M1 gagal [P].
3. `get_notification_logs` cukup satu SELECT pada `tabNotification Log` plus SELECT `tabUser` untuk
   `user_info`. Diimplementasikan nyata. Dipanggil 2× di `/desk` (sidebar + popover desktop) dan 1× di halaman
   lain [H][P].
4. Selain method yang sudah ada di HAR, tidak ada method lain yang terpanggil di alur `desk-slice.spec.ts`
   terhadap oracle, termasuk saat idle 4 detik per halaman dan saat update kedua [P]. Semua method lain yang
   ditemukan di source bersifat kondisional (klik, flag boot, atau event realtime) dan tidak tersentuh selama
   boot Karat meniru nilai flag oracle (§2.4).
5. `/socket.io` wajib ada dan wajib menerima koneksi. 404 menghasilkan 2 console error per percobaan koneksi
   (3 percobaan teramati dalam 4 detik, maksimum 4 menurut `reconnectionAttempts: 3`). CONNECT yang ditolak
   menghasilkan 1 console error per halaman [P]. Server minimal yang menerima CONNECT
   tanpa pernah mengirim event menghasilkan nol console error [P]. socketioxide 0.19.1 dengan namespace dinamis
   `/{site}` dan middleware auth lulus alur slice dengan bundle Desk asli, termasuk upgrade websocket,
   tanpa satu pun console error [P][R].

## 1. Sumber upstream

### 1.1 Python (relatif `reference/frappe/frappe/`)

| Path:fungsi | Baris | Isi yang relevan |
| --- | --- | --- |
| `core/doctype/session_default_settings/session_default_settings.py:get_session_default_values` | 28–43 | `get_single`, loop `session_defaults`, `json.dumps(fields)` |
| `core/doctype/session_default_settings/session_default_settings.py:set_session_default_values` | 46–54 | hanya dari dialog Session Defaults (klik) |
| `desk/desk_page.py:get` | 7–21 | `get_doc("Page")`, `is_permitted`, `load_assets`, `_dynamic_page`, `response["403"]` |
| `desk/desk_page.py:getpage` | 24–31 | `@whitelist(allow_guest=True)`, `frappe.response.docs.append(doc)` |
| `core/doctype/page/page.py:Page.as_dict` | 178–188 | menambah `script`, `style`, `content`; `island` dari `_island` |
| `core/doctype/page/page.py:Page.get_island_name` | 190–198 | `island` atau `<app>.page.<name>` |
| `core/doctype/page/page.py:Page.is_permitted` | 225–240 | Has Role per `parent` saja, plus Custom Role |
| `core/doctype/page/page.py:Page.load_assets` | 242–307 | `.js` + `render_include`, `.css`, `.html` (Jinja bila ada `<!-- jinja -->`), hook `page_js` |
| `core/doctype/custom_role/custom_role.py:get_custom_allowed_roles` | 34–41 | `Custom Role` dengan `page = name` |
| `bundler.py` (`WHITESPACE_PATTERN`, `HTML_COMMENT_PATTERN`) | 22–23 | `\s+` dan `(<!--.*?-->)` |
| `bundler.py:scrub_html_template` | 550–558 | spasi diringkas **lalu** komentar dibuang; `replace("'", "'")` no-op |
| `bundler.py:html_to_js_template` | 561–565 | `frappe.templates["<nama>"] = '<isi>';\n` |
| `model/utils/__init__.py:render_include` | 57–92 | `{% include "app/path" %}` di JS (desktop.js tidak memakainya) |
| `utils/jinja.py:get_jenv` / `render_template` | 51, 66, 111–156 | `SandboxedEnvironment`, `undefined=DebugUndefined` |
| `desk/page/desktop/desktop.py:get_context` | 7–27 | `brand_logo`, `show_search_bar`, `desktop_layout` |
| `desk/doctype/desktop_settings/desktop_settings.py:get_desktop_page`, `is_desktop_icons_page` | 74–95 | default `Apps` |
| `utils/island.py:page_island_name` | 39–41 | `f"{app}.page.{page}"` |
| `hooks.py` | 10, 38, 145, 191 | `app_logo_url`, `page_js`, permission hook Notification Log |
| `desk/doctype/notification_log/notification_log.py:get_permission_query_conditions` | 105–112 | `None` untuk Administrator |
| `desk/doctype/notification_log/notification_log.py:has_permission` | 115–118 | |
| `desk/doctype/notification_log/notification_log.py:get_notification_logs` | 254–277 | `get_list(fields=["*"], filters={"for_user"...}, order_by="creation desc")` |
| `desk/doctype/notification_log/notification_log.py:mark_*`, `trigger_indicator_hide` | 280–306 | hanya dari klik panel |
| `utils/__init__.py:add_user_info` | 1170–1194 | `get_all("User", ...)`, bentuk entri `user_info` |
| `database/query.py` (ekspansi `*`) | 1585–1588 | `list(permitted_fields_set)`: urutan dari set |
| `database/database.py:get_singles_dict` | 800–818 | `SELECT field, value FROM tabSingles WHERE doctype=` |
| `model/document.py:load_from_db`, `_load_child_table_from_db`, `get_single` | 491–520, 608–624, 4116–4118 | |
| `model/document.py:notify_update` | 1816–1836 | `doc_update` dan `list_update`, after commit (M4) |
| `handler.py:handle`, `execute_cmd` | 59–65, 89 | `message` hanya bila nilai kembali bukan `None` |
| `__init__.py:get_newargs` | 1182–1204 | argumen yang tidak ada di signature dibuang |
| `__init__.py` (`local.response = _dict({"docs": []})`) | 195 | |
| `app.py:make_form_dict` | 356 | `form_dict.pop("_")` |
| `utils/response.py` | 92–93 | `docs` kosong dibuang dari respons |
| `sessions.py:get` | 199–201, 210 | `notification_unread_count`, `disable_async` |
| `boot.py` | 54, 175–183 | `sitename`; `socketio_port` hanya bila ada di conf |
| `realtime/__init__.py` | 30–90, 93–104, 107–122, 125–128, 131–147, 150–164, 167–188 | `publish_realtime`, after-commit log, `emit_via_redis` (channel `events`), `has_permission`, secret, `get_user_info`, nama room |
| `realtime/auth.py` (server Python, **bukan** yang dipakai oracle) | 99–157, 257–271 | port bersih dari middleware Node: `_validate_site`, `_validate_origin`, `_read_credentials`, `_get_user_info` |
| `realtime/server.py:TolerantManager`, `create_sio` | 46–75 | `cors_allowed_origins="*"`, `namespaces="*"` |

Catatan: v16.63.1 membawa dua server realtime. Server Node (`socketio.js` → `realtime/`) dan server Python
(`python -m frappe.realtime.server`, dipilih lewat conf `socketio_backend`). Oracle menjalankan Node
(`oracle/compose.yaml`, service `websocket`: `node .../socketio.js`). `docs/upstream-map.md` baru menyebut
`realtime/__init__.py` dan server Node.

### 1.2 Server Node (relatif `reference/frappe/`)

| Path:fungsi | Baris | Isi |
| --- | --- | --- |
| `socketio.js` | 1 | `require("./realtime")` |
| `node_utils.js:get_conf` | 17–57 | default `socketio_port: 9000`, baca `sites/common_site_config.json` |
| `realtime/index.js` | 11–18 | `new Server(server, {cors: {origin: true, credentials: true}, cleanupEmptyChildNamespaces: true})` |
| `realtime/index.js` | 23, 27 | `io.of(/^\/.*$/)` (namespace apa pun), `realtime.use(authenticate)` |
| `realtime/index.js:on_connection` | 30–46 | handler per app terpasang (`<app>/realtime/handlers.js`) |
| `realtime/index.js` | 74–89 | subscribe Redis channel `events`, `io.of("/"+namespace).to(room).emit(event, message)` |
| `realtime/middlewares/authenticate.js:authenticate_with_frappe` | 14–90 | cek namespace, Origin, cookie, lalu `GET /api/method/frappe.realtime.get_user_info` |
| `realtime/middlewares/authenticate.js:get_site_name` | 92–108 | `x-frappe-site-name` → `default_site` (host localhost/127.0.0.1) → Origin → Host |
| `realtime/utils.js:get_hostname`, `get_url` | 4–10, 12–34 | buang skema dan port |
| `realtime/handlers.js:frappe_handlers` | 6–110 | room awal, `doctype_subscribe`, `doc_subscribe`, `doc_open`, `doc_close`, `task_*`, `ping` |
| `realtime/handlers.js` | 120–146, 148–152 | `doc_viewers`; nama room `doc:`, `open_doc:`, `user:`, `doctype:`, `task_progress:` |
| `realtime/flow_handlers.js` | 25–45 | `flow:subscribe`, `flow:unsubscribe` (fitur Flow, tidak dipakai slice) |
| `package.json` | 80–81 | `socket.io ^4.8.4`, `socket.io-client ^4.8.4` |
| `yarn.lock` | 1234–1237, 1250–1253, 3081–3084, 3099–3102 | engine.io-client 6.6.7, engine.io 6.6.13, socket.io-client 4.8.4, socket.io 4.8.4 |

### 1.3 Client JS (relatif `reference/frappe/frappe/public/js/frappe/`)

| Path:fungsi | Baris | Isi |
| --- | --- | --- |
| `desk.js:Application.startup` | 33–88 | `frappe.realtime.init()` paling awal |
| `desk.js:show_notices` | 142–191 | timer 1 detik untuk System Manager / Workspace Manager |
| `desk.js:load_bootinfo` | 317–338 | `frappe.ui.toolbar.fetch_session_defaults()` di akhir, setiap page load |
| `ui/toolbar/toolbar.js:fetch_session_defaults` | 281–289 | `JSON.parse(data.message)` |
| `views/pageview.js:with_page`, `show` | 25–67, 69–83 | cache `locals.Page`, `localStorage["_page:<nama>"]`, lalu `getpage` |
| `desk.js:sync_pages` | 400–415 | hapus `_page:<nama>` bila `page_info[nama].modified` berubah |
| `ui/notifications/notifications.js:NotificationsView.make` | 270–287 | `get_notifications_list(20)` saat konstruksi |
| `ui/notifications/notifications.js` | 289–302, 416–422, 475–485, 487–510 | `update_dropdown` (event `notification`), pemanggil, listener realtime, `on_open` |
| `ui/sidebar/sidebar.js:setup_notifications` | 622–626 | `desk_settings.notifications && user !== "Guest"` |
| `../../../desk/page/desktop/desktop.js:setup_notifications` | 251–256 | popover di halaman desktop |
| `socketio_client.js:RealTimeClient` | 39–118, 72–74, 120–131, 133–179 | `init`, handler `connect_error` (console.error), `get_host`, API subscribe |
| `request.js` | 121–220, 289–297, 489–501 | handler status (404 → msgprint), `catch` → `console.error`, `exc` → `console.error` |
| `model/model.js:init` | 152–181 | listener `doc_update` |
| `list/list_view.js:setup_realtime_updates` | 2622–2664 | `doctype_subscribe`, listener `list_update` |
| `form/form.js:setup_docinfo_change_listener` | 2436–2446 | `doc_subscribe` untuk dokumen tersimpan |
| `utils/user.js:update_user_info` | 17–25 | `for (let user in user_info)` |
| `model/user_settings.js:save` | 9–29 | hanya memanggil server bila isi berubah |

## 2. Perilaku

### 2.1 `frappe.core.doctype.session_default_settings.session_default_settings.get_session_default_values`

Pemanggil: `desk.js:337` (`load_bootinfo`) → `toolbar.js:281` di setiap full page load, termasuk `/desk`,
list, form baru, dan reload form [H][P]. Request: `GET` tanpa argumen selain `_=<epoch ms>` (cache buster
jQuery, dibuang `app.py:356`). Header dari Desk: `Accept: application/json`, `X-Frappe-CSRF-Token`,
`X-Frappe-CMD:` (kosong), `X-Requested-With: XMLHttpRequest` [H].

Langkah server:

1. `@frappe.whitelist()` tanpa `allow_guest`. Guest → 403 `PermissionError` "... is not whitelisted." [O].
   Tidak membatasi HTTP method, jadi POST juga boleh (dengan CSRF) [S].
2. `frappe.get_single("Session Default Settings")` → `get_doc(dt, dt)` → `load_from_db`: baca `tabSingles`,
   lalu child table `session_defaults` (`tabSession Default`) urut `idx ASC` [S, document.py:491–520, 608–624].
3. Untuk setiap baris child, urut `idx`: buat dict
   `{"fieldname": scrub(ref_doctype), "fieldtype": "Link", "options": ref_doctype,
   "label": _("Default {0}").format(_(ref_doctype)), "default": frappe.defaults.get_user_default(scrub(ref_doctype))}`.
   `default` bernilai string atau `null` [S].
4. Kembalikan `json.dumps(fields)`. Hasilnya **string**. Untuk list kosong `"[]"` [O]. Untuk list berisi, separator
   default Python adalah `", "` dan `": "`, jadi `[{"fieldname": "company", ...}]` [S].
5. `handler.py:65` membungkus ke `{"message": "<string>"}`.

Tipe JSON: `message` selalu string. Data oracle: `tabSession Default` kosong, `tabSingles` untuk doctype ini
hanya 7 baris standar (`creation` NULL, `docstatus` 0, `idx` 0, `modified`, `modified_by`, `name`, `owner`) [O].

Callback client: `frappe.boot.session_defaults = JSON.parse(data.message)`. Bila `message` berupa array `[]`,
`JSON.parse([])` menjadi `JSON.parse("")` dan melempar `SyntaxError: Unexpected end of JSON input`. Bila `message`
absen, `SyntaxError: "undefined" is not valid JSON`. Keduanya ditangkap `request.js:294–296` lalu dicetak
`console.error` [P, varian `sd_array` dan `sd_missing`].

### 2.2 `frappe.desk.desk_page.getpage`

Pemanggil: `views/pageview.js:47` lewat `frappe.views.pageview.show(name)`. Di alur slice hanya
`name=desktop` (route `/desk` = `boot.home_page` `"desktop"`), dipanggil tepat setelah login [H][P].
Urutan cache di client (`pageview.js:34–66`):

1. `locals.Page[name].script` sudah ada → tidak memanggil server.
2. `localStorage["_page:" + name]` ada dan `boot.developer_mode != 1` → `frappe.model.sync` dari cache.
3. Selain itu `GET getpage?name=<nama>&_=<ms>` dengan `freeze: true`. Callback menyimpan
   `localStorage["_page:"+name] = JSON.stringify(r.docs)` bila `!r.docs._dynamic_page`. Karena `r.docs` adalah
   array, kondisi ini selalu benar, jadi page dinamis pun tetap di-cache (bug upstream). Akibatnya getpage hanya
   terpanggil sekali per profil browser. Kunjungan `/desk` kedua di HAR tidak memanggilnya [H].
   `sync_pages` (`desk.js:400–415`) menghapus cache bila `boot.page_info[nama].modified` berubah.
4. Sebelum memanggil getpage, `pageview.js:73` menjalankan `frappe.model.with_doctype("Page")`. Di oracle meta
   `Page` dan `Has Role` sudah ada di `boot.docs`, jadi tidak ada `getdoctype?doctype=Page` [O][H].

Langkah server (`desk_page.py:7–31`, `page.py`):

1. `frappe.get_doc("Page", name)`. Tidak ada → `DoesNotExistError`, HTTP 404,
   `_server_messages` berisi `"Page <nama> not found"` [O].
2. `page.is_permitted()`: `frappe.get_all("Has Role", fields=["role"], filters={"parent": name})`. Filternya
   **hanya `parent`**, tanpa `parenttype`. Ditambah role dari `Custom Role` dengan `page = name`. Kalau daftar kosong,
   diizinkan. Kalau tidak, cek irisan dengan `frappe.get_roles()`. Kalau gagal: `frappe.response["403"] = 1` lalu
   `PermissionError` → 403 `{"403":1,"exc_type":"PermissionError",...}` [O untuk Guest].
3. `page.load_assets()`, dengan `self.script = ""` sebagai awal:
   - `type == "Frappe UI"`: `_island = island or "<app>.page.<nama>"`, lalu kembali. `style` tetap nilai DB (`null`)
     [O, page `notifications`].
   - Selain itu: `path = <module path>/page/<scrub(name)>/`.
     - `<page>.js` ada → `script = render_include(isi) + "\n\n//# sourceURL=<page>.js"`.
     - `<page>.css` ada → `style = isi` (byte-identik dengan file, [O] untuk `desktop.css`).
     - Untuk setiap `*.html` menurut urutan `os.listdir`: bila memuat `<!-- jinja -->`, panggil
       `<app>.<module>.page.<page>.<page>.get_context(context)` lalu render Jinja. Setelah itu
       `script = html_to_js_template(fname, template) + script` (di-*prepend*) dan `_dynamic_page = True`.
     - Tambahkan JS dari hook `page_js` untuk page itu. Di frappe hanya ada `setup-wizard`.
4. `docs = page.as_dict()` (field dokumen + child `roles` + `script`, `style`, `content`, serta `island` bila
   `_island`), ditambah `docs["_dynamic_page"] = 1` bila di-set.
5. `getpage` melakukan `frappe.response.docs.append(doc)` dan mengembalikan `None`, jadi body hanya
   `{"docs":[{...}]}` tanpa key `message` [O].

Konteks Jinja untuk `desktop` (`desktop.py:7–27`) [S, nilai DB [O]]:

| Variabel | Sumber | Nilai di oracle |
| --- | --- | --- |
| `brand_logo` | `Navbar Settings.app_logo`, kalau kosong `hooks.app_logo_url[0]` | `/assets/frappe/images/frappe-framework-logo.svg` (app_logo NULL) |
| `show_search_bar` | `User.search_bar` (cached value) | `1` |
| `desktop_layout` | hanya bila `Desktop Settings.desktop_page == "Desktop Icons"` | tidak di-set (`desktop_page = "Apps"`) |
| `_` | fungsi terjemahan | bahasa `en` |

Hasil di oracle [O]:

- Urutan di `script`: `frappe.templates["desktop"]`, lalu `frappe.templates["desktop_icons"]`, lalu isi
  `desktop.js`. Artinya `os.listdir` di container mengembalikan `desktop_icons.html` lebih dulu.
- `desktop.html`: blok `{% if desktop_layout is defined %}` tidak dirender.
- `desktop_icons.html`: `{{ desktop_layout }}` tercetak **literal** `{{ desktop_layout }}` karena `DebugUndefined`.
- Spasi diringkas sebelum komentar dibuang, sehingga muncul dua spasi `</button>  <div class="desktop-notifications">`.
  String template diawali spasi (`' <div class="desktop-wrapper">`) dari newline setelah `<!-- jinja -->`.
- `script` tidak bisa direproduksi tanpa render Jinja. Selisih pertama ada di offset 195 (`{{ brand_logo |e }}`).

Tipe JSON doc `desktop` [O]: `docstatus` 0, `idx` 0, `system_page` 1, dan `shared_page` 0 sebagai int.
`type`, `island`, `restrict_to_domain`, dan `content` bernilai `null`. `icon` bernilai `""` (DB `''`).
`standard` adalah string `"Yes"`. `_dynamic_page` bernilai int `1` dan menjadi key terakhir. `roles` berisi
baris `Has Role` lengkap (`name`, `owner`, `creation`, `modified`, `modified_by`, `docstatus`, `idx`, `role`,
`parent`, `parentfield`, `parenttype`, `doctype`). Datetime berformat `"YYYY-MM-DD HH:MM:SS.ffffff"`.

### 2.3 `frappe.desk.doctype.notification_log.notification_log.get_notification_logs`

Pemanggil:

- `NotificationsView.make` (`notifications.js:281`) saat `frappe.ui.Notifications` dibuat, dengan `limit=20`.
  Instance dibuat oleh sidebar (`sidebar.js:622–626`, setiap halaman desk) dan oleh popover halaman desktop
  (`desktop.js:251–256`). Hasilnya 2 panggilan di `/desk` dan 1 di list/form [H][P].
- `update_dropdown` dengan `limit=1` saat event realtime `notification` datang (`notifications.js:289–302, 476`).
  Tidak terjadi bila server realtime tidak pernah emit.
- `on_open` saat panel dibuka (klik), hanya bila belum pernah fetch.

Langkah server:

1. `@frappe.whitelist()` (Guest → 403 [O]). `limit: int = 20`, `read: int | None = None`. String query `"20"`
   divalidasi lalu dikonversi ke int. `limit=abc` → 417 `FrappeTypeError` dengan pesan
   `Argument 'limit' in '<path>' should be of type 'int' but got 'str' instead.` [O]. `_` dibuang.
2. `filters = {"for_user": session.user}`, ditambah `read` bila diberikan. Administrator pun hanya melihat log
   miliknya sendiri.
3. `frappe.db.get_list` = `frappe.get_list` (dengan permission). Untuk Administrator hook
   `get_permission_query_conditions` mengembalikan `None`, jadi tidak ada kondisi tambahan. SQL yang dihasilkan
   [O, `run=0` di bench console]:

   ```sql
   SELECT `name`,`document_name`,`title`,`source_doctype`,`email_header`,`from_user`,`modified`,`app`,
          `creation`,`docstatus`,`idx`,`email_content`,`attached_file`,`link`,`owner`,`modified_by`,`read`,
          `for_user`,`source_name`,`type`,`document_type`,`subject`,`description`
   FROM `tabNotification Log` WHERE `for_user`='Administrator' ORDER BY `creation` DESC LIMIT 20
   ```

   `*` diekspansi menjadi field yang diizinkan (standar + semua field meta). Field opsional `_user_tags`,
   `_comments`, `_assign`, `_liked_by`, dan `_seen` tidak ikut. Urutan kolom berasal dari iterasi `set`
   Python (`query.py:1587`), jadi tidak stabil antar proses.
4. `users = list(set(log.from_user ...))`. Untuk setiap user (urutan dari set), `add_user_info` menjalankan
   `frappe.get_all("User", {"name": ("in", missing)}, ["full_name","user_image","name","email","time_zone"])`
   lalu mengisi `user_info[name] = {"fullname": full_name or name, "image": user_image, "name", "email",
   "time_zone"}` [S]. Kalau `from_user` NULL, `add_user_info(None)` langsung kembali.
5. Kembalikan `{"notification_logs": [...], "user_info": {...}}` → `{"message": {...}}`.

Tipe JSON: `notification_logs` adalah array object, dengan `read`, `docstatus`, dan `idx` sebagai int, datetime
sebagai string mikrodetik, kolom NULL sebagai `null` [S, karena oracle tidak punya baris]. `user_info` adalah
**object**, dan `{}` bila kosong [O]. Client toleran terhadap `user_info: []` karena `for...in` atas array
kosong tidak melakukan apa-apa [P, varian `nl_userinfo_list`], tetapi bentuk oracle tetap `{}`.

### 2.4 Method lain yang mungkin dipanggil Desk selama alur slice

Pengamatan dinamis: skrip [P] menjalankan alur yang sama dengan `e2e/tests/desk-slice.spec.ts` (login, list,
form baru dengan `title` dan `qty`, simpan, reload, ubah `qty`, simpan) dengan idle 4 detik di setiap
langkah. Method `/api/method/*` yang terpanggil di oracle, berurutan:

| Langkah | Method (HTTP method) |
| --- | --- |
| login | `login` (POST) |
| `/desk` | `get_session_default_values` (GET), `desk_page.getpage?name=desktop` (GET), `get_notification_logs?limit=20` (GET) ×2 |
| `/desk/kt-simple` | `get_session_default_values`, `form.load.getdoctype?doctype=KT Simple&with_parent=1`, `get_notification_logs`, `listview.get_list_settings`, `reportview.get_list` (List Filter), `reportview.get` (QUERY), `reportview.get_count` |
| `/desk/kt-simple/new` | `get_session_default_values`, `getdoctype`, `form.load.getdoc?name=new`, `get_notification_logs` |
| simpan 1 | `form.save.savedocs` (POST) |
| reload form | `get_session_default_values`, `getdoctype`, `getdoc?name=<nama>`, `get_notification_logs` |
| simpan 2 | `savedocs` (POST) |

`model.utils.user_settings.save` (QUERY) muncul di HAR [H] tetapi tidak muncul di run [P].
`user_settings.js:9–29` hanya memanggil server bila settings berubah. Karena DB Karat berasal dari snapshot,
panggilan ini bisa muncul. Statusnya **kondisional, tetapi harus siap**. Pemiliknya catatan lain.

Method yang ada di source tetapi **tidak** terpanggil di alur slice. Kolom "Slice?" menyebut alasannya.

| Method | File:baris (public/js/frappe) | Pemicu | Slice? |
| --- | --- | --- | --- |
| `frappe.core.doctype.user.user.get_email_awaiting` | `desk.js:72–79, 207–225` | `sys_defaults.email_user_password` memuat user | tidak: key absen di boot [O] |
| `frappe.utils.change_log.show_update_popup` (xcall GET) | `desk.js:536–539` | role System/Workspace Manager, 1 detik setelah boot, `boot.has_app_updates && setup_complete` | tidak: `has_app_updates=false` [O]. Boot Karat wajib `false` |
| `frappe.utils.change_log.update_last_known_versions` | `desk.js:497–534` | dialog change log ditutup | tidak: `change_log=[]`, dan `navigator.webdriver` |
| `frappe.desk.doctype.note.note.mark_as_seen` / `reset_notes` | `desk.js:554–583` | `boot.notes` tidak kosong | tidak: `notes=[]` [O] |
| `frappe.utils.new_navigation_nudge.submit_new_navigation_prompt` | `new_navigation_nudge.js:7–21` | `boot.show_new_navigation_prompt` | tidak: `false` [O] |
| `frappe.utils.legacy_gravatar_cleanup.submit_gravatar_deletion_prompt` | `legacy_gravatar_cleanup.js:8, 48` | `boot.show_gravatar_deletion_prompt` | tidak: `false` [O] |
| `frappe.desk.form.load.getdoctype?doctype=Page` | `views/pageview.js:73` | meta `Page` tidak ada di `boot.docs` | tidak di oracle [O]. **Wajib** dijaga oleh boot Karat |
| aset `onboarding_tours.bundle.js` | `desk.js:122–140` | `!navigator.webdriver` dan `boot.onboarding_tours` tidak kosong | tidak: `[]` |
| `...session_default_settings.set_session_default_values` | `ui/toolbar/toolbar.js:291–332` | dialog Session Defaults | klik |
| `frappe.sessions.clear` | `ui/toolbar/toolbar.js:251–259` | Clear Cache | klik |
| `get_notification_logs?limit=1` | `ui/notifications/notifications.js:289–302` | event realtime `notification` | tidak: realtime tidak emit |
| `...notification_settings.set_seen_value` | `notifications.js:465–473` | panel dibuka | klik |
| `...notification_log.trigger_indicator_hide`, `mark_as_read`, `mark_all_as_read` | `notifications.js:315–338, 502–509` | panel atau item diklik | klik |
| `frappe.desk.doctype.event.event.get_events` | `notifications.js:518–530` | tab Events dibuka | klik |
| `frappe.desk.notifications.get_notification_info` | `notifications.js:196–203` | `show_open_count_list` | klik |
| `frappe.desk.doctype.dock.dock.*`, `...custom_sidebar.*`, `...sidebar.sidebar.*` | `ui/sidebar/dock_manager.js:21–44, 115`, `sidebar_manager.js:30–70` | dialog kustomisasi dock/sidebar | klik |
| `frappe.desk.link_preview.get_preview_data` | `ui/link_preview.js:135–145` | hover pada link | tidak (Playwright tidak hover) |
| `frappe.desk.search.awesomebar_search`, `frappe.utils.global_search.search` | `ui/toolbar/awesome_bar.js:355`, `search_utils.js:519` | mengetik di search | tidak |
| `frappe.desk.reportview.get_sidebar_stats` | `list/base_list.js:1025–1045` | dropdown Tags | klik |
| `frappe.desk.listview.get_group_by_count` (QUERY) | `list/base_list.js:1076–1104`, `list_sidebar_group_by.js:126` | dropdown group-by | klik |
| `...list_view_settings.save_listview_settings` | `list/list_view.js:1166`, `list_settings.js:79` | dialog List Settings | klik |
| `...list_filter.update_list_filter` / `delete_list_filter` | `list/list_filter/list_filter_api.js:144–209` | simpan atau hapus filter | klik |
| `frappe.desk.reportview.get` (refresh) | `list/list_view.js:478–485` | `setInterval` 5 menit, atau event `list_update` | tidak: slice < 5 menit dan tidak ada event |
| `frappe.desk.search.search_link` | `form/controls/link.js:490` | fokus atau ketik di Link `user` | tidak |
| `frappe.client.validate_link_and_fetch` | `form/controls/link.js:986` | nilai Link diisi | tidak |
| `frappe.desk.search.get_names_for_mentions` | `form/controls/text_editor.js:475` | ketik `@` di Text Editor `notes` | tidak |
| `frappe.desk.form.load.get_docinfo` (QUERY) | `form/sidebar/form_sidebar.js:263–279` | reload docinfo setelah attach/share | klik |
| `frappe.desk.form.load.get_communications` | `form/footer/form_timeline.js:255–268` | "load more" timeline | klik |
| `frappe.desk.form.utils.get_next` | `form/form.js:1684` | tombol prev/next | klik |
| `frappe.desk.form.load.get_user_info_for_viewers` (QUERY) | `form/form_viewers.js:72–86` | event realtime `doc_viewers` | tidak: realtime tidak emit |
| `frappe.desk.notifications.get_open_count` | `form/dashboard.js:445` | meta punya `transactions` dashboard | tidak: KT Simple `links: []` [S] |
| `frappe.client.is_document_amended` | `form/toolbar.js:781–785` | status Amend | tidak: bukan submittable |
| `...submission_queue.get_latest_submissions` | `form/form.js:2585–2600` | doctype `queue_in_background` | tidak |
| `frappe.desk.reportview.get_list` via `frappe.db.get_list` | `form/success_action.js:32` | `boot.success_action` punya entri untuk doctype | tidak: `[]` [O] |
| `frappe.client.get` / `frappe.client.get_value` (Form Tour) | `form/form_tour.js:38–42` | tour dijalankan | tidak |
| `frappe.rename_doc`, `frappe.client.delete`, `...like`, `...tag`, `...assign_to`, `frappe.share.*`, `...document_follow.update_follow`, `...form.utils.remove_attach` | `model/model.js:744–786`, `ui/like.js:19`, `ui/tag_editor.js`, `form/sidebar/*.js`, `form/toolbar.js:1052` | aksi menu atau sidebar | klik |
| `frappe.realtime.subscribe(task_id)` → event `task_subscribe` | `request.js:66–68` | respons method berisi `task_id` (async) | tidak |

Method yang dipanggil oleh **server realtime**, bukan browser: `frappe.realtime.get_user_info` (saat
connect) dan `frappe.realtime.has_permission` (pada `doctype_subscribe`, `doc_subscribe`, `doc_open`). Karat
menjalankan realtime di proses yang sama, jadi keduanya tidak dibutuhkan untuk Desk di M1 (§5).

### 2.5 Realtime: client

`frappe.realtime.init()` dipanggil pertama kali di `Application.startup` (`desk.js:34`) [S]:

1. `boot.disable_async` truthy → client dimatikan total, tanpa koneksi dan semua `emit` jadi no-op
   (`socketio_client.js:40–43`). Di oracle `disable_async = null` [O].
2. URL: `window.location.origin + "/" + boot.sitename`. Bila `window.dev_server` truthy, port diganti
   `boot.socketio_port`. Oracle merender `window.dev_server = 0` [O]. Path default socket.io adalah `/socket.io/`
   dan namespace-nya `/<sitename>`.
3. `io(url, {withCredentials: true, reconnectionAttempts: 3, autoConnect: true})` dengan transport default
   socket.io-client 4.8.4: mulai polling, lalu upgrade ke websocket.
4. Listener: `connect_error` → `console.error("Error connecting to socket.io:", err.message)`
   (`socketio_client.js:72–74`). Ini satu-satunya jalur realtime yang menulis console error. Lalu `msgprint`,
   `progress`, `task_status_change`, `task_progress`.
5. Event yang dikirim client [H][P]:
   - Halaman `/desk` saja: tidak ada event aplikasi.
   - List: `42/<site>,["doctype_subscribe","KT Simple"]` (`list_view.js:2628`).
   - Form dokumen tersimpan: `doc_subscribe` (event `form-load`, di-throttle 1 detik dan dicetak
     `console.log("throttled")`), lalu `doc_open` saat `form-refresh` (bisa 2×). `doc_close` saat `form-unload`.
     Form baru (`is_new`) tidak mengirim apa pun.
   - Tidak ada `task_subscribe` atau `progress_subscribe` di alur slice.
6. Listener event dari server yang terpasang: `doc_update` (`model.js:154`), `list_update`, `docinfo_update`,
   `doc_viewers`, `notification`, `indicator_hide`, `version-update`, `update_user_permissions`, `doc_rename`.
   Di oracle, simpan kedua memicu `42/oracle.localhost,["doc_update",{"doctype":"KT Simple","modified":"...","name":"..."}]`
   lewat websocket [P]. Handler-nya tidak melakukan apa-apa bila `modified` sama dengan dokumen yang sedang
   dibuka (`model.js:158–166`). Tanpa event ini alur slice tetap lulus [P, mode `siominimal` dan socketioxide].

### 2.6 Realtime: server Node di oracle

Urutan protokol yang teramati [H][O]. Engine.io v4 memakai paket `0` open, `1` close, `2` ping, `3` pong,
`4` message, `5` upgrade, dan `6` noop. Paket Socket.IO berada di dalam paket message `4`: `40` CONNECT,
`41` DISCONNECT, `42` EVENT, `43` ACK, dan `44` CONNECT_ERROR. Payload polling dipisah byte `0x1E`.

1. `GET /socket.io/?EIO=4&transport=polling&t=<acak>` (handshake). Browser **tidak** mengirim header `Origin`
   karena request ini GET same-origin [H]. Respons:
   `0{"sid":"<EIO_SID>","upgrades":["websocket"],"pingInterval":25000,"pingTimeout":20000,"maxPayload":1000000}`.
2. `POST ...&sid=<EIO_SID>` dengan body `40/<site>,` (CONNECT ke namespace, tanpa payload auth). Respons `ok`.
3. `GET ...&sid=<EIO_SID>` (long-poll) → `40/<site>,{"sid":"<SIO_SID>"}` bila middleware lolos, atau
   `44/<site>,{"message":"<alasan>"}` bila ditolak.
4. `GET ws://.../socket.io/?EIO=4&transport=websocket&sid=<EIO_SID>` → 101. Frame: client `2probe`, server
   `3probe`, client `5`. Long-poll yang masih menggantung dijawab `6` (noop) [H].
5. Event lewat frame `42/<site>,[...]`. Ping engine.io dikirim server pertama kali setelah `pingInterval`
   (25 detik, [O]), dan client membalas `3`.

Middleware `authenticate_with_frappe` (`authenticate.js:14–90`), berurutan:

1. `namespace != get_site_name(socket)` → `next(new Error("Invalid namespace"))` **tanpa `return`**, sehingga
   eksekusi berlanjut. Oracle mengirim `44/<ns>,{"message":"Invalid namespace"}` lalu `40/<ns>,{"sid":...}` dalam
   satu payload [O].
2. `get_hostname(Host) != get_hostname(Origin)` → `"Invalid origin"`. Origin `undefined` juga dianggap beda.
   Di oracle, nginx menimpa `Origin` menjadi `http://oracle.localhost` dan menambah `X-Frappe-Site-Name` untuk
   semua `/socket.io` (`/etc/nginx/conf.d/frappe.conf` di container `frontend`) [O]. Karena itu header
   `Access-Control-Allow-Origin: http://oracle.localhost` di HAR tidak berport [H].
3. Tanpa `Cookie` dan tanpa `Authorization` →
   `"Missing cookie and authorization header. Either one needed for authentication."` [O].
4. Cookie ada tetapi tanpa `sid`, dan tidak ada `Authorization` →
   `"No authentication method used. Use cookie or authorization header."` [O].
5. `GET <webserver>/api/method/frappe.realtime.get_user_info` dengan `Cookie: sid=...` (atau `Authorization`),
   `X-Frappe-Socket-Secret: <redis socketio_auth_secret>`, `X-Frappe-Site-Name`. Bila `installed_apps` kosong dan
   user bukan Guest, coba sekali lagi. Error fetch → `"Unauthorized: <e>"`.
6. `sid` tidak valid berarti sesi Guest. `get_user_info` mengembalikan `user: "Guest"`, jadi koneksi
   **diterima** sebagai Guest [O, sid acak dan `sid=Guest` keduanya dapat `40`].

Setelah CONNECT (`handlers.js:6–12`): join `user:<user>` dan `website`, lalu `all` bila `user_type == "System User"`.
Handler event: `ping` → emit `pong` [O], `doctype_subscribe` → `has_permission` lewat HTTP lalu join
`doctype:<dt>`, `doc_subscribe` → join `doc:<dt>/<dn>`, `doc_open` → join `open_doc:<dt>/<dn>` dan emit
`doc_viewers` bila ada user lain, `task_subscribe`/`progress_subscribe` → join `task_progress:<id>`, ditambah
pasangan unsubscribe dan `flow:*`.

Event dari Python (`realtime/__init__.py:107–122`): `PUBLISH events {"event","message","room","namespace"}` di
`redis_queue`, diteruskan ke `io.of("/"+namespace).to(room)` (`index.js:79–87`). `doc_update` dan `list_update`
dikirim after commit oleh `Document.notify_update` (`model/document.py:1816–1836`). Ini lingkup M4.

Kasus tepi engine.io di oracle [O]:

| Request | Respons |
| --- | --- |
| `sid` engine.io tidak dikenal | 400 `application/json` `{"code":1,"message":"Session ID unknown"}` |
| `EIO=3` | 400 `{"code":5,"message":"Unsupported protocol version"}` |
| tanpa `transport` / transport aneh | 400 `{"code":0,"message":"Transport unknown"}` |
| CONNECT kedua ke namespace yang sama pada sesi yang sama | long-poll berikutnya `6\x1e1` (noop + close), sesi ditutup |
| CONNECT ke namespace root (`40`) | `40{"sid":...}` (root tidak punya middleware) |

### 2.7 Apa yang terjadi di client bila `/socket.io` gagal [P]

Diukur dengan `page.route` di browser terhadap oracle. Oracle sendiri tidak diubah.

| Kondisi | Efek per full page load | Lulus M1? |
| --- | --- | --- |
| `/socket.io` → 404 | Percobaan awal lalu reconnect dengan jeda yang membesar (teramati 3 percobaan dalam 4 detik, maksimum 4 menurut `reconnectionAttempts: 3`). Tiap percobaan: `console.error "Failed to load resource: ... 404"` dan `console.error "Error connecting to socket.io: xhr poll error"` | tidak |
| handshake OK, CONNECT dibalas `44/<site>,{"message":"Invalid origin"}` | 1× `console.error "Error connecting to socket.io: Invalid origin"`. Client menutup engine (`1`) dan tidak reconnect | tidak |
| handshake OK (`upgrades: []`), CONNECT dibalas `40`, tidak pernah ada event | nol console error. Event client tetap dikirim lewat POST polling. Long-poll yang dibatalkan saat navigasi hanya muncul sebagai `requestfailed net::ERR_ABORTED`, bukan console | ya |
| socketioxide 0.19.1 (polling + websocket) lewat proxy lokal | nol console error, upgrade websocket berhasil, event client diterima | ya |

Alur simpan dokumen tetap berhasil di semua kondisi. Realtime tidak memblokir save, tetapi console error
membuat acceptance M1 gagal (`helpers.ts:watchErrors`).

## 3. Contoh request/response nyata

Semua ditangkap dengan curl ke `http://127.0.0.1:8020` dengan header `Host: oracle.localhost`, setelah login
`Administrator` (jar cookie). Header keamanan dari nginx (`X-Frame-Options`, `Strict-Transport-Security`,
`X-Content-Type-Options`, `X-XSS-Protection`, `Referrer-Policy`, `Server: nginx`) muncul di semua respons API
dan tidak diulang di bawah.

### 3.1 `get_session_default_values` [O]

```http
GET /api/method/frappe.core.doctype.session_default_settings.session_default_settings.get_session_default_values?_=1 HTTP/1.1
Host: oracle.localhost
Accept: application/json
Cookie: sid=<SID>; ...
X-Frappe-CSRF-Token: <CSRF>

HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 16
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 06:08:54 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax

{"message":"[]"}
```

Guest (tanpa cookie) → 403 [O]:

```json
{"exc_type": "PermissionError", "_server_messages": "[\"{\\\"message\\\":\\\"<p>You are not permitted to access this resource. Login to access</p><div>Function <strong>frappe.core.doctype.session_default_settings.session_default_settings.get_session_default_values</strong> is not whitelisted.</div>\\\", ..."}
```

### 3.2 `getpage?name=desktop` [O]

```http
GET /api/method/frappe.desk.desk_page.getpage?name=desktop&_=3 HTTP/1.1
Host: oracle.localhost
Accept: application/json
Cookie: sid=<SID>
X-Frappe-CSRF-Token: <CSRF>

HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 33938
Vary: Accept-Encoding
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 06:09:00 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
```

Body (dipendekkan, `script` 15.319 karakter, `style` 15.902 karakter):

```json
{"docs":[{"name":"desktop","owner":"Administrator","creation":"2025-08-18 16:17:07.259326",
"modified":"2026-06-17 12:56:17.129975","modified_by":"Administrator","docstatus":0,"idx":0,"system_page":1,
"shared_page":0,"page_name":"desktop","title":"Desktop","type":null,"island":null,"icon":"","module":"Desk",
"restrict_to_domain":null,"standard":"Yes","doctype":"Page",
"roles":[{"name":"r4npld8qs7","owner":"Administrator","creation":"2025-08-18 16:17:07.259326",
  "modified":"2026-12-07 07:49:20.737726","modified_by":"Administrator","docstatus":0,"idx":1,"role":"All",
  "parent":"desktop","parentfield":"roles","parenttype":"Page","doctype":"Has Role"}],
"script":"frappe.templates[\"desktop\"] = ' <div class=\"desktop-wrapper\"> <header class=\"desktop-navbar navbar-expand navbar-container\" role=\"navigation\"> <div class=\"navbar-home\"> <img id=\"brand-logo\" src=\"/assets/frappe/images/frappe-framework-logo.svg\" alt=\"App Logo\" > </div> <p class=\"desktop-navbar-title\">Desktop</p> <div class=\"search-widget-wrapper input-group search-bar\"> …';\nfrappe.templates[\"desktop_icons\"] = ' … <div class=\"hidden\" id=\"desktop-layout\">{{ desktop_layout }}</div> </div>';\nconst DEFAULT_MENU_ITEM_ORDER = 50; … frappe.ui.DesktopPage = DesktopPage;\n\n\n//# sourceURL=desktop.js",
"style":"/* Styles for /app/desktop. Both forms of the page, picked by Desktop Settings -> Desktop Page,\n * render the same heade…",
"content":null,"_dynamic_page":1}]}
```

Page `Frappe UI` (`name=notifications`), body lengkap [O]:

```json
{"docs":[{"name":"notifications","owner":"Administrator","creation":"2026-10-02 15:33:32.625636","modified":"2026-10-02 18:19:48.368751","modified_by":"Administrator","docstatus":0,"idx":0,"system_page":1,"shared_page":0,"page_name":"notifications","title":"Notifications","type":"Frappe UI","island":"frappe.page.notifications","icon":null,"module":"Desk","restrict_to_domain":null,"standard":"Yes","doctype":"Page","roles":[],"script":"","style":null,"content":null}]}
```

Page tidak ada → `HTTP/1.1 404 NOT FOUND`, `Content-Type: application/json` [O]:

```json
{"exc_type":"DoesNotExistError","_server_messages":"[\"{\\\"message\\\":\\\"Page nonexistent-page not found\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<HEX56>\\\"}\"]"}
```

Guest `getpage?name=desktop` → 403 `{"403":1,"exc_type":"PermissionError"}` [O].

### 3.3 `get_notification_logs` [O]

```http
GET /api/method/frappe.desk.doctype.notification_log.notification_log.get_notification_logs?limit=20&_=2 HTTP/1.1
Host: oracle.localhost
Accept: application/json
Cookie: sid=<SID>
X-Frappe-CSRF-Token: <CSRF>

HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 51
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 06:08:54 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax

{"message":{"notification_logs":[],"user_info":{}}}
```

Respons yang sama untuk tanpa argumen, `limit=1&read=0`, dan `limit=20&read=1`. Untuk `limit=abc` → 417:

```json
{"exception":"frappe.exceptions.FrappeTypeError: Argument 'limit' in 'frappe.desk.doctype.notification_log.notification_log.get_notification_logs' should be of type 'int' but got 'str' instead.","exc_type":"FrappeTypeError","exc":"[\"Traceback ...\"]"}
```

### 3.4 Socket.IO lewat polling (curl) [O]

```text
GET /socket.io/?EIO=4&transport=polling&t=a1   (Cookie: sid=<SID>)
HTTP/1.1 200 OK
Content-Type: text/plain; charset=UTF-8
Content-Length: 118
Access-Control-Allow-Origin: http://oracle.localhost
Vary: Origin
Access-Control-Allow-Credentials: true
cache-control: no-store

0{"sid":"<EIO_SID>","upgrades":["websocket"],"pingInterval":25000,"pingTimeout":20000,"maxPayload":1000000}

POST /socket.io/?EIO=4&transport=polling&t=a2&sid=<EIO_SID>
Content-Type: text/plain;charset=UTF-8
40/oracle.localhost,
HTTP/1.1 200 OK
Content-Type: text/html
Content-Length: 2
cache-control: no-store

ok

GET ...&t=a3&sid=<EIO_SID>
HTTP/1.1 200 OK
Content-Type: text/plain; charset=UTF-8
Content-Length: 50

40/oracle.localhost,{"sid":"<SIO_SID>"}

POST ...&sid=<EIO_SID>
42/oracle.localhost,["doctype_subscribe","KT Simple"]\x1e42/oracle.localhost,["ping"]
→ ok
GET ...&sid=<EIO_SID>
→ 42/oracle.localhost,["pong"]
```

Penolakan (body long-poll setelah `POST 40<ns>,`) [O]:

```text
tanpa cookie            → 44/oracle.localhost,{"message":"Missing cookie and authorization header. Either one needed for authentication."}
Cookie: user_lang=en    → 44/oracle.localhost,{"message":"No authentication method used. Use cookie or authorization header."}
sid acak / sid=Guest    → 40/oracle.localhost,{"sid":"<SIO_SID>"}            (diterima sebagai Guest)
namespace /other.site   → 44/other.site,{"message":"Invalid namespace"}\x1e40/other.site,{"sid":"<SIO_SID>"}
```

Endpoint callback yang dipakai server Node. Tanpa secret, hasilnya kosong [O]:

```text
GET /api/method/frappe.realtime.get_user_info                         → {"message":{}}
GET /api/method/frappe.realtime.get_user_info (X-Frappe-Socket-Secret: wrong) → {"message":{}}
GET /api/method/frappe.realtime.has_permission?doctype=KT%20Simple&name=      → {"message":true}
```

### 3.5 Socket.IO dari HAR [H]

Header request handshake: `Accept: */*`, `Cookie` (`user_lang`, `sid`, `system_user`, `full_name`,
`user_id`), `Referer`, `Sec-Fetch-Mode: cors`, `Sec-Fetch-Site: same-origin`, **tanpa `Origin`**. POST polling
membawa `Origin: http://oracle.localhost:8020` dan `Content-type: text/plain;charset=UTF-8`. Upgrade
websocket membawa `Origin`, `Cookie`, dan `Sec-WebSocket-Extensions: permessage-deflate; client_max_window_bits`.

Frame websocket di form dokumen tersimpan (HAR entri 161):

```text
send 2probe
recv 3probe
send 5
send 42/oracle.localhost,["doc_subscribe","KT Simple","s9agrku9m2"]
send 42/oracle.localhost,["doc_open","KT Simple","s9agrku9m2"]
send 42/oracle.localhost,["doc_open","KT Simple","s9agrku9m2"]
```

Simpan kedua pada run [P] (dokumen `utge1pss8i`):

```text
recv 42/oracle.localhost,["doc_update",{"doctype":"KT Simple","modified":"2026-12-07 11:15:05.466762","name":"utge1pss8i"}]
```

### 3.6 Server socketioxide (scratch) [R]

Server uji: `SocketIo::builder().req_path("/socket.io").max_payload(1_000_000).build_layer()`,
`io.dyn_ns("/{site}", on_connect.with(authenticate))`, dipasang sebagai layer axum. Pemanggilnya
curl dengan `Host: karat.localhost:8021`.

```text
GET /socket.io/?EIO=4&transport=polling
HTTP/1.1 200 OK
content-length: 114
content-type: text/plain; charset=UTF-8

0{"sid":"<EIO_SID>","upgrades":["websocket"],"pingInterval":25000,"pingTimeout":20000,"maxPayload":1000000}

POST 40/karat.localhost,          → 200 content-type: text/plain; charset=UTF-8  "ok"
GET (long-poll)                   → "2" (ping langsung, lihat §6) lalu 40/karat.localhost,{"sid":"<EIO_SID>"}
POST 42/...["doctype_subscribe",...]\x1e42/...["doc_open",...]  → ok (event tanpa handler diabaikan)
tanpa cookie         → 44/karat.localhost,{"message":"Missing cookie and authorization header. Either one needed for authentication."}
cookie tanpa sid     → 44/karat.localhost,{"message":"No authentication method used. Use cookie or authorization header."}
namespace /other.site → 44/other.site,{"message":"Invalid namespace"}
namespace root (40)  → 44{"message":"Invalid namespace"}
CONNECT ganda        → tidak ada balasan (diabaikan)
sid engine tak dikenal → 400 application/json {"code":"1","message":"Session ID unknown"}
EIO=3                → 400 {"code":"5","message":"Unsupported protocol version"}
tanpa transport      → 400 {"code":"0","message":"Transport unknown"}
```

Log middleware menunjukkan `req_parts()` adalah request **handshake**. Di sana `origin=None` meskipun POST
CONNECT membawa `Origin`.

## 4. Query DB yang terlibat

### 4.1 `get_session_default_values`

1. `SELECT field, value FROM tabSingles WHERE doctype='Session Default Settings'` (lewat `frappe.qb`,
   `database.py:813–818`) [S]. Di oracle ada 7 baris standar [O].
2. `SELECT * FROM `tabSession Default` WHERE parent='Session Default Settings' AND parenttype='Session Default Settings' AND parentfield='session_defaults' ORDER BY idx ASC`
   (`document.py:613–623`) [S]. Di oracle tidak ada baris [O]. Kolomnya: `name`, `creation`, `modified`,
   `modified_by`, `owner`, `docstatus`, `idx`, `ref_doctype`, `parent`, `parentfield`, `parenttype` [O].
3. Untuk setiap baris: `frappe.defaults.get_user_default` (`defaults.py:20–39`): default user dari
   `tabDefaultValue` dan cache, dengan logika User Permission [S]. Tidak dijalankan di fixture.

### 4.2 `getpage`

1. `SELECT * FROM tabPage WHERE name=%s` (`document.py:511–520`) [S]. Ada 15 baris Page di oracle. `desktop`:
   `type` NULL, `system_page` 1 [O].
2. `SELECT * FROM `tabHas Role` WHERE parent=%s AND parenttype='Page' AND parentfield='roles' ORDER BY idx ASC` [S].
   `desktop` punya 1 baris `role='All'` [O].
3. `is_permitted`: `SELECT role FROM `tabHas Role` WHERE parent=%s` (tanpa `parenttype`), lalu
   `SELECT name FROM `tabCustom Role` WHERE page=%s` (dan `get_doc("Custom Role")` bila ada). Oracle: 0 Custom
   Role untuk `desktop` [O]. Role user berasal dari cache (`frappe.get_roles`).
4. `get_context` desktop: `tabSingles` (`Navbar Settings.app_logo`, NULL), `tabUser.search_bar` untuk user (1),
   meta `Desktop Settings` dan `tabSingles` `Desktop Settings.desktop_page` (`Apps`). `Desktop Layout` hanya
   dibaca bila mode `Desktop Icons` [O untuk nilai].

### 4.3 `get_notification_logs`

1. SQL di §2.3 butir 3 [O].
2. Bila ada `from_user`: `SELECT full_name, user_image, name, email, time_zone FROM tabUser WHERE name IN (...)`
   (`get_all` dengan urutan default) [S].

Terkait boot: `notification_unread_count = frappe.db.count("Notification Log", {"read": 0, "for_user": user})`
(`sessions.py:199–201`) [S]. Oracle punya 0 baris `tabNotification Log` [O].

### 4.4 Realtime

Server Node tidak menyentuh DB. Ia hanya memanggil `get_user_info` lewat HTTP, yang membaca sesi dari
Redis/`tabSessions`, `user_type`, dan `installed_apps`. Di Karat, middleware memanggil lookup sesi `karat-auth`
yang sama dengan HTTP (lihat `docs/m1/auth.md`). Tidak ada query baru.

## 5. Kebutuhan M1

### 5.1 Wajib nyata

1. **`/socket.io` (transport dan CONNECT nyata, event stub).** engine.io v4 polling dan upgrade websocket,
   `pingInterval` 25000, `pingTimeout` 20000, `maxPayload` 1000000 (harus di-set, default engineioxide 100000),
   path `/socket.io`. Namespace dinamis `/<site>` dengan middleware yang menolak memakai teks yang persis sama
   dengan oracle (§2.6). Setelah lolos, `CONNECT` dibalas `40/<site>,{"sid":...}`. Ini wajib karena tanpa
   koneksi yang diterima, setiap page load menulis console error (§2.7).
   - Site diambil dari resolver yang sama dengan HTTP (FR-SITE-2), lalu dibandingkan dengan namespace.
   - Origin hanya diperiksa **bila ada**, mengikuti `frappe/realtime/auth.py:_validate_origin` (130–137). Tanpa
     nginx, handshake GET same-origin tidak membawa `Origin` [H][R].
   - Cookie/Authorization diperiksa dengan dua pesan oracle. `sid` diselesaikan lewat `karat-auth`. Sid tidak
     valid diterima sebagai Guest, sama dengan oracle.
   - Join room `user:<user>`, `website`, dan `all` (System User). Murah dan sudah benar untuk M4.
   - `/socket.io` tidak boleh melewati CSRF, transaksi DB, refresh cookie `sid`, `TimeoutLayer` (long-poll
     ≤ 25 detik), atau fallback 404 site.
2. **`get_session_default_values`.** Dua query (§4.1), loop baris, lalu `serde_json::to_string` dengan separator
   Python (`", "`, `": "`) bila tidak kosong. `message` selalu string.
3. **`get_notification_logs`.** Query §2.3 dan §4.3. Validasi `limit` sebagai int (417 `FrappeTypeError`
   seperti oracle, mengikuti aturan tipe argumen method registry). `user_info` harus object JSON.
4. **`getpage`, bagian dokumen.** `tabPage` dan `tabHas Role` dari DB, 404 `DoesNotExistError` untuk nama yang tidak
   ada, cek role (`is_permitted`), page `Frappe UI` nyata (`script: ""`, `style` dari DB, `island` turunan).
   Body memakai `docs`, bukan `message`. Method registry `karat-http` harus mendukung keluaran `docs`, yang juga
   dipakai `getdoc` dan `savedocs`.
5. **Boot (milik catatan boot).** `sitename` = nama site Karat (`karat.localhost`), `disable_async` `null`
   (jangan di-set di `site_config.json` Karat), `boot.docs` memuat meta `Page` dan `Has Role`,
   `has_app_updates=false`, `notes=[]`, `show_new_navigation_prompt=false`, `show_gravatar_deletion_prompt=false`,
   `success_action=[]`, dan `notification_unread_count` int. Semua ini menjaga method kondisional di §2.4
   tetap tidak terpanggil.

### 5.2 Boleh stub (daftarkan di `docs/stubs.md`)

| Endpoint / fitur | Perilaku stub persis | Kenapa aman untuk fixture | Dihapus di |
| --- | --- | --- | --- |
| `/socket.io` event | Koneksi nyata (§5.1). Semua event client (`doctype_subscribe`, `doctype_unsubscribe`, `doc_subscribe`, `doc_unsubscribe`, `doc_open`, `doc_close`, `task_subscribe`, `task_unsubscribe`, `progress_subscribe`, `ping`, `flow:*`, `open_in_editor`) diterima lalu diabaikan, tanpa ack dan tanpa `pong`. Server tidak pernah emit (`doc_update`, `list_update`, `docinfo_update`, `doc_viewers`, `notification`, `msgprint`, `progress`, `task_*`). Tidak ada bridge Redis `events` | Alur slice lulus tanpa event apa pun, nol console error [P]. `doc_update` milik save sendiri adalah no-op di client (`model.js:158–166`). Desk tidak pernah menunggu ack | M4 (FR-RT-1..4) |
| `frappe.desk.desk_page.getpage`, field `script`, `style`, `_dynamic_page` untuk page klasik `desktop` | Field dokumen dan `roles` nyata dari DB (§5.1). `script`, `style`, dan `_dynamic_page: 1` diambil dari snapshot respons oracle v16.63.1 untuk Administrator (`app_logo` kosong, `search_bar=1`, `desktop_page=Apps`). Page klasik lain mengembalikan error eksplisit, misalnya 501 dengan kelas error yang sudah dipakai Karat untuk "belum diimplementasikan". Bukan 404, karena 404 berarti page tidak ada | Slice hanya meminta `desktop`, dan konteks Jinja-nya ditentukan DB fixture yang sama dengan oracle. `style` byte-identik dengan `desktop.css` upstream [O] | M4 (FR-DESK-6) |
| `get_session_default_values`, field `default` | Bila tabel `Session Default` berisi baris, `default` diisi `null` (port `frappe.defaults.get_user_default` belum ada) | Fixture tidak punya baris, jadi respons identik `"[]"` [O] | M4 |
| `frappe.realtime.get_user_info`, `frappe.realtime.has_permission` (HTTP) | Tidak diimplementasikan. Respons oracle untuk method tak dikenal dipakai (FR-API-4) | Dipanggil hanya oleh server realtime eksternal. Karat memanggil lookup in-process | M4, bila perlu kompatibilitas server eksternal |

Snapshot `getpage` bisa dihasilkan skrip (misalnya `scripts/capture-page-assets.sh`) yang memanggil getpage di
oracle lalu menyimpan `{script, style}`. Tambahkan juga dua uji drift: `style == reference/.../desktop.css`, dan
`script` diakhiri isi `desktop.js` + `"\n\n//# sourceURL=desktop.js"` [O, keduanya sudah dicek di riset].

### 5.3 Usulan baris `docs/stubs.md`

```markdown
| `/socket.io` (event) | Koneksi engine.io v4 + CONNECT `/<site>` nyata; event client diabaikan, server tidak pernah emit | M1 | M4 |
| `frappe.desk.desk_page.getpage` (`script`/`style` page `desktop`) | Snapshot oracle v16.63.1 untuk Administrator; field Page + roles dari DB; page klasik lain error eksplisit | M1 | M4 |
| `get_session_default_values` (`default`) | `null` bila ada baris Session Default (fixture: tidak ada) | M1 | M4 |
```

## 6. Jebakan dan kasus tepi

1. **String JSON di dalam JSON.** `get_session_default_values` → `{"message":"[]"}`. Mengembalikan
   `Value::Json([])` membuat Desk menulis console error [P].
2. **`getpage` memakai `docs`, bukan `message`.** `docs` kosong dibuang (`utils/response.py:92–93`). `_dynamic_page`
   bernilai int `1`, bukan `true`.
3. **Cache getpage di browser.** Karena bug `r.docs._dynamic_page` (§2.2), getpage hanya dipanggil sekali per
   profil browser per origin. Uji manual dengan profil lama bisa menyembunyikan bug getpage. Playwright selalu
   memakai context baru, jadi selalu memanggilnya. `localStorage` oracle (`:8020`) dan Karat (`:8021`) terpisah
   karena origin-nya beda.
4. **Jinja di getpage.** Frappe memakai `DebugUndefined` (`{{ x }}` yang undefined tercetak literal, `is defined`
   bernilai false) dan escape MarkupSafe: `"`→`&#34;`, `'`→`&#39;`, `/` tidak di-escape [O, bench console].
   minijinja 3.1.0 tidak punya padanan `DebugUndefined` (hanya `Lenient`, `Chainable`, `SemiStrict`, `Strict`),
   dan `HtmlEscape`-nya mengubah `/` menjadi `&#x2f;` serta `'` menjadi `&#x27;` (`minijinja/src/utils.rs:127, 414`) [R].
   Port nyata `{{ brand_logo |e }}` dengan filter `e` bawaan minijinja menghasilkan
   `src="&#x2f;assets&#x2f;..."`, yang berbeda dari oracle. Filter `e`/`escape` perlu ditulis ulang dengan
   semantik MarkupSafe. Ini juga relevan untuk `docs/m1/www.md` dan print format (D10).
5. **`scrub_html_template`.** Spasi diringkas **sebelum** komentar dibuang, sehingga sisa dua spasi.
   `replace("'", "'")` adalah no-op, jadi `'` di template HTML page akan memecah literal JS (bug upstream). Urutan
   template di `script` mengikuti `os.listdir` (tidak deterministik antar filesystem). Di oracle urutannya
   `desktop`, lalu `desktop_icons`.
6. **`is_permitted`** hanya memfilter `Has Role` berdasarkan `parent`, tanpa `parenttype`. Kalau ada DocType atau
   Report dengan nama yang sama dengan page, role-nya ikut terhitung. Tiru apa adanya.
7. **Ekspansi `fields=["*"]`** memakai urutan `set` Python, jadi urutan key tidak stabil (DEV-3 sudah menutup ini).
   Field opsional (`_user_tags`, `_comments`, `_assign`, `_liked_by`, `_seen`) tidak ikut.
8. **Administrator di `get_notification_logs`** tetap difilter `for_user = session.user`. Hook permission
   `None` untuk Administrator tidak berarti semua log dikembalikan.
9. **`user_info` harus `{}`.** Di Rust, map kosong yang diserialisasi sebagai `Vec` menghasilkan `[]`. Client
   toleran, tetapi difftest akan gagal.
10. **Origin di handshake.** Middleware Node mensyaratkan Origin sama dengan Host. Di oracle syarat ini selalu
    lolos karena nginx menyuntikkan `Origin: http://oracle.localhost`. Itu juga sebabnya membuka oracle lewat
    `127.0.0.1` gagal (CLAUDE.md). Karat tanpa proxy menerima handshake GET tanpa Origin. Kalau Karat meniru
    Node secara harfiah (Origin wajib), semua koneksi ditolak "Invalid origin" dan M1 gagal.
11. **Bug namespace Node** (§2.6 butir 1): CONNECT_ERROR lalu CONNECT. Jangan ditiru. Desk tidak pernah meminta
    namespace selain `/<sitename>`. Catat sebagai deviasi bila difftest socket.io dibuat.
12. **Site untuk host `127.0.0.1`/`localhost`.** Node memetakan host itu ke `default_site`, sedangkan HTTP Frappe
    tidak (lihat `docs/m1/lifecycle.md`). Bila Karat dibuka lewat `127.0.0.1:8021`, namespace dari
    `boot.sitename` harus cocok dengan site hasil resolver realtime, atau CONNECT ditolak "Invalid namespace".
13. **Ping pertama.** engineioxide mengirim ping `2` segera setelah handshake karena `tokio::time::interval`
    langsung tick (`engineioxide/src/socket.rs:363–378`), sedangkan Node menunggu 25 detik [O][R]. Client
    socket.io 4.8.4 menerima ini tanpa error [P].
14. **CONNECT ganda.** Node menutup sesi engine (`6\x1e1`) [O], sedangkan socketioxide mengabaikannya [R]. Komentar
    `TolerantManager` di `frappe/realtime/server.py:46–58` menyebut "the old Node server tolerated it", padahal
    oracle menutup sesi. Ini hanya komentar di server Python, bukan perilaku yang dipakai oracle. Desk tidak
    mengirim CONNECT ganda di alur normal.
15. **Perbedaan kecil socketioxide vs Node** [O][R]: `code` error engine.io berupa string (`"1"`) di socketioxide
    dan angka (`1`) di Node. Content-Type POST `ok` adalah `text/plain; charset=UTF-8` vs `text/html`.
    socketioxide tidak mengirim `cache-control: no-store` maupun header CORS. Sid Socket.IO sama dengan sid
    engine.io (Node membuat id berbeda). Namespace root `/` ditolak "Invalid namespace" (Node menerima). Client
    tidak memakai satu pun dari perbedaan ini. Bila difftest socket.io dibuat, normalkan atau catat di
    `docs/deviations.md`.
16. **`maxPayload`.** Default engineioxide 100000, sedangkan oracle 1000000. Set eksplisit, karena nilainya
    terlihat di handshake.
17. **`disable_async` bukan jalan pintas.** Mengisinya di site config memang membuat client tidak pernah konek,
    tetapi boot jadi berbeda dari oracle dan melanggar acceptance "/socket.io cukup menerima koneksi".
18. **Request 4xx apa pun adalah console error.** Chromium mencatat setiap respons ≥ 400 sebagai
    `console.error "Failed to load resource"` [P], dan `watchErrors` menghitungnya. Server realtime yang di-restart
    di tengah sesi menghasilkan 400 "Session ID unknown" pada long-poll lama, lalu client reconnect. Di run
    Playwright normal ini tidak terjadi karena server tidak di-restart.
19. **Long-poll dan navigasi.** Long-poll yang dibatalkan oleh `page.goto` hanya menjadi `requestfailed`
    (`net::ERR_ABORTED`), bukan console error [P]. Server harus membersihkan sesi lewat ping timeout, karena tidak
    ada paket close.
20. **Argumen ekstra.** `_` dibuang di `make_form_dict` dan argumen di luar signature dibuang di `get_newargs`.
    Karat tidak boleh menolak `_` atau argumen tak dikenal untuk ketiga method ini.

## 7. Usulan desain Rust

### 7.1 Dependency

`socketioxide = { version = "0.19.1", features = ["state", "extensions"] }`, tanpa fitur `v4` karena fitur itu
untuk protokol lama engine.io v3. Dicek [R]:

- `cargo info socketioxide` → 0.19.1, MIT, `rust-version` 1.94 (repo memakai 1.100.1).
- Ter-compile bersama axum 0.8.9, hyper 1.13.0, dan tokio 1.54.1, versi yang sama dengan `Cargo.lock` workspace.
- Crate baru yang ditarik: `engineioxide` 0.18.1, `engineioxide-core` 0.3.0, `socketioxide-core` 0.21.0,
  `socketioxide-parser-common` 0.18.0, `matchit` 0.9.2, `tokio-tungstenite`/`tungstenite` 0.30.0, `tokio-util`
  0.7.20, `data-encoding`, `arbitrary`. Build scratch lengkap (axum + tokio + socketioxide) 23 detik.
- Namespace dinamis `io.dyn_ns("/{site}", handler)`: pola `matchit`, satu segmen, dan titik pada
  `karat.localhost`/`oracle.localhost` cocok [R]. Middleware connect `handler.with(mw)` dengan
  `Result<(), E: Display>`. Error dikirim sebagai `44<ns>,{"message":"<Display>"}` (`ns.rs:147–168`) [R].
- `socket.req_parts()` adalah request handshake (`socket.rs:888`), jadi Cookie, Host, dan Origin dibaca dari sana.
  Extractor `MaybeHttpExtension<T>` membaca `http::Extensions` dari request handshake (`extract/extensions.rs:42–60`).
  Artinya resolver site `karat-http` bisa menaruh nilai di extensions sebelum layer Socket.IO.
- Polling + websocket dengan probe `2probe`/`3probe`/`5` (`engineioxide/src/transport/ws.rs:386–460`) lulus
  dengan bundle Desk asli lewat proxy, tanpa console error [P].

Entri `docs/deps.md`: `socketioxide | karat-realtime | Server Socket.IO v5 (engine.io v4) untuk client Desk tanpa
modifikasi (D12)`.

### 7.2 `karat-realtime`

Sketsa (belum di-compile di repo. Bagian dyn_ns, middleware, dan layer sudah dibuktikan di scratch [R]):

```rust
//! karat-realtime: server Socket.IO (M1: koneksi nyata, event stub; lihat docs/stubs.md)
use std::{sync::Arc, time::Duration};

use socketioxide::{
    SocketIo,
    extract::{Extension, MaybeHttpExtension, SocketRef, State},
    handler::ConnectHandler,
    layer::SocketIoLayer,
};

/// Site hasil resolver karat-http, ditaruh di `http::Extensions` request handshake.
#[derive(Clone, Debug)]
pub struct HandshakeSite(pub karat_core::SiteName);

#[derive(Clone, Debug)]
pub struct RealtimeIdentity {
    pub site: karat_core::SiteName,
    pub user: String,
    pub user_type: Option<String>,
}

pub enum Credential<'a> {
    Sid(&'a str),
    Authorization(&'a str),
}

#[async_trait::async_trait]
pub trait IdentityLookup: Send + Sync + 'static {
    /// Sid tidak dikenal harus menghasilkan Guest (perilaku oracle), bukan error.
    async fn identity(
        &self,
        site: &karat_core::SiteName,
        cred: Credential<'_>,
    ) -> Result<RealtimeIdentity, LookupError>;
}

/// Teks persis dari realtime/middlewares/authenticate.js (oracle Node).
#[derive(Debug, thiserror::Error)]
pub enum ConnectReject {
    #[error("Invalid namespace")]
    InvalidNamespace,
    #[error("Invalid origin")]
    InvalidOrigin,
    #[error("Missing cookie and authorization header. Either one needed for authentication.")]
    MissingCredentials,
    #[error("No authentication method used. Use cookie or authorization header.")]
    NoAuthMethod,
    #[error("Unauthorized: {0}")]
    Unauthorized(String),
}

#[derive(Debug, thiserror::Error)]
pub enum RealtimeError {
    #[error("pola namespace tidak valid: {0}")]
    Namespace(#[from] socketioxide::NsInsertError),
}

pub struct RealtimeConfig {
    pub ping_interval: Duration, // 25 s
    pub ping_timeout: Duration,  // 20 s
    pub max_payload: u64,        // 1_000_000, sama dengan handshake oracle
}

type Lookup = Arc<dyn IdentityLookup>;

pub fn build(cfg: &RealtimeConfig, lookup: Lookup) -> Result<(SocketIoLayer, SocketIo), RealtimeError> {
    let (layer, io) = SocketIo::builder()
        .req_path("/socket.io")
        .ping_interval(cfg.ping_interval)
        .ping_timeout(cfg.ping_timeout)
        .max_payload(cfg.max_payload)
        .with_state(lookup)
        .build_layer();
    io.dyn_ns("/{site}", on_connect.with(authenticate))?;
    Ok((layer, io))
}

async fn authenticate(
    s: SocketRef,
    MaybeHttpExtension(site): MaybeHttpExtension<HandshakeSite>,
    State(lookup): State<Lookup>,
) -> Result<(), ConnectReject> {
    let site = site.ok_or(ConnectReject::InvalidNamespace)?;
    if s.ns().strip_prefix('/') != Some(site.0.as_str()) {
        return Err(ConnectReject::InvalidNamespace);
    }
    let headers = &s.req_parts().headers;
    origin_matches_host(headers)?; // hanya bila Origin ada (frappe/realtime/auth.py:130-137)
    let cred = read_credentials(headers)?; // dua pesan oracle, parser cookie tanpa unwrap
    let ident = lookup
        .identity(&site.0, cred)
        .await
        .map_err(|e| ConnectReject::Unauthorized(e.to_string()))?;
    s.extensions.insert(ident);
    Ok(())
}

async fn on_connect(s: SocketRef, Extension(ident): Extension<RealtimeIdentity>) {
    s.join(format!("user:{}", ident.user));
    s.join("website");
    if ident.user_type.as_deref() == Some("System User") {
        s.join("all");
    }
    // M1: tidak ada handler event (stub terdaftar). M4: doctype_subscribe, doc_subscribe, doc_open,
    // doc_close, task_*, progress_subscribe, ping/pong, dengan cek karat-perm; plus bridge Redis `events`.
}
```

Catatan desain:

- `origin_matches_host` dan `read_credentials` adalah fungsi murni atas `http::HeaderMap` yang mengembalikan
  `Result<_, ConnectReject>`. Beri unit test untuk empat kasus penolakan, tanpa Origin, Origin beda port
  (hostname sama → lolos), dan cookie tanpa `sid`.
- `get_hostname` versi Frappe: buang `scheme://`, ambil sampai `/`, lalu potong di `:` pertama. Host IPv6 rusak di
  Node (`[::1]` jadi `[`), dan tidak perlu ditiru.
- Implementasi `IdentityLookup` berada di `karat-auth` (resolver sesi yang sama dengan HTTP), tanpa loopback HTTP
  dan tanpa `socketio_auth_secret`.
- M4: publish lewat `io.of(format!("/{site}")).to(room).emit(event, &payload)`. Antrean after-commit di `Ctx`
  (lihat `docs/m1/document.md` §7.6) di-flush ke Redis pub/sub channel `events` dengan bentuk Frappe
  `{"event","message","room","namespace"}`, supaya proses `karat worker` juga bisa publish (FR-RT-4).
- Shutdown (NFR-3): panggil `io.close().await` sebelum server HTTP berhenti.

### 7.3 Pemasangan di `karat-http`

Urutan layer: yang terluar menerima request lebih dulu.

```rust
let (sio_layer, io) = karat_realtime::build(&cfg.realtime, identity_lookup)?;
let app = Router::new()
    .merge(api_routes)            // /api/method/*, /api/resource/*, ...
    .merge(desk_routes)           // /login, /desk/*, /assets/*
    .layer(per_request_layers)    // auth sid, CSRF, transaksi, TimeoutLayer, refresh cookie
    .layer(sio_layer)             // /socket.io dicegat di sini, tidak melewati layer di atas
    .layer(ResolveSiteLayer)      // isi HandshakeSite / Ctx site di http::Extensions
    .layer(TraceLayer::new_for_http());
```

- `ResolveSiteLayer` tidak boleh menjawab 404 sendiri untuk `/socket.io`. Bila site tidak dikenal, biarkan
  extension kosong agar middleware Socket.IO menjawab `Invalid namespace` dalam protokolnya sendiri.
- Hindari kompresi respons pada `/socket.io`. Engine.io tidak membutuhkannya, dan buffering bisa menahan
  long-poll.

### 7.4 `karat-desk`

```rust
/// frappe.core.doctype.session_default_settings.session_default_settings.get_session_default_values
pub async fn get_session_default_values(ctx: &mut Ctx) -> Result<MethodOutput, DeskError> {
    let rows = karat_db::child_rows(ctx, "Session Default", "Session Default Settings",
        "Session Default Settings", "session_defaults").await?; // ORDER BY idx ASC
    let fields: Vec<serde_json::Value> = rows.iter().map(session_default_field).collect::<Result<_, _>>()?;
    // json.dumps Python: separator ", " dan ": " (bukan serde_json::to_string standar)
    Ok(MethodOutput::Message(Value::Str(python_json_dumps(&fields)?)))
}

/// frappe.desk.desk_page.getpage (allow_guest)
pub async fn getpage(ctx: &mut Ctx, name: &str) -> Result<MethodOutput, DeskError> {
    let page = karat_doc::get_doc(ctx, "Page", name).await?;   // DoesNotExistError -> 404
    page_permitted(ctx, &page).await?;                         // PermissionError + {"403": 1}
    let mut doc = page.as_json_with_children();                // + script/style/content
    page_assets::apply(ctx, &page, &mut doc)?;                 // Frappe UI nyata; desktop = snapshot (stub)
    Ok(MethodOutput::Docs(vec![doc]))                          // body {"docs":[...]} tanpa "message"
}

/// frappe.desk.doctype.notification_log.notification_log.get_notification_logs
pub async fn get_notification_logs(
    ctx: &mut Ctx, limit: i64, read: Option<i64>,
) -> Result<MethodOutput, DeskError> {
    let user = ctx.user().to_owned();
    let logs = karat_db::select_star_permitted(ctx, "Notification Log",
        &[("for_user", Value::Str(user.clone()))], read, "creation desc", limit).await?;
    let user_info = karat_desk::user_info(ctx, logs.iter().filter_map(|l| l.get_str("from_user"))).await?;
    Ok(MethodOutput::Message(Value::Json(serde_json::json!({
        "notification_logs": logs, "user_info": user_info, // user_info: serde_json::Map, bukan Vec
    }))))
}
```

- `MethodOutput { Message(Value), Docs(Vec<serde_json::Value>), Empty }` dimiliki `karat-http` (method registry).
  `Empty` berarti tanpa key `message`, dan `Docs` kosong tidak dikirim.
- Argumen `limit` lewat konversi tipe registry: string `"20"` → `i64`. Gagal → `FrappeTypeError` 417 dengan pesan
  oracle (§3.3). `_` dan argumen lain yang tidak dikenal diabaikan.
- `page_assets` M1: `HashMap<&'static str, PageAssets>` dari `include_str!` file snapshot. Hanya entri `desktop`,
  dan entri lain mengembalikan error eksplisit (stub terdaftar). M4 mengganti dengan port `load_assets`: file
  page dari upstream disematkan saat build (seperti FR-CLI-15), `get_context` per page di-port, Jinja dirender
  dengan filter `e` versi MarkupSafe, dan `DebugUndefined` diemulasikan.

### 7.5 Skenario uji yang diusulkan

- `scenarios/desk/session_defaults.yaml`: GET Administrator → `{"message":"[]"}`. Guest → 403 `PermissionError`.
- `scenarios/desk/notification_logs.yaml`: `limit=20`, tanpa argumen, `limit=1&read=0` → body sama. `limit=abc`
  → 417 `FrappeTypeError` (abaikan `exc`, DEV-1). Guest → 403.
- `scenarios/desk/getpage.yaml`: `desktop` (body penuh, normalkan `modified` bila perlu), `notifications`
  (Frappe UI), `nonexistent-page` (404, `__frappe_exc_id` dinormalkan), Guest `desktop` (403 `{"403":1,...}`).
- Unit test `karat-realtime`: `origin_matches_host`, `read_credentials`, dan pencocokan namespace.
- Uji integrasi Rust (tokio, axum `oneshot` atau listener lokal): handshake polling → body `0{...}` dengan
  `maxPayload` 1000000. `POST 40/<site>,` lalu long-poll berisi `40/<site>,{"sid":...}` (dengan kemungkinan
  `2` di depannya, §6.13). Empat kasus `44`.
- E2E: `desk-slice.spec.ts` dengan `TARGET=karat` menjadi bukti akhir bahwa console bersih.

## 8. Catatan implementasi tahap S6 (7 Desember 2026)

- **Koreksi §3.2 / §5.2.** `getpage` untuk Page yang tidak ada hanya 404 bila user punya read DocType Page
  (Administrator). Guest mendapat **403** `PermissionError` dengan `_server_messages` "User Guest does not have
  doctype access via role permission for document Page" dan `_error_message` "No permission for Page" [O]:
  `app.py:handle_exception` dibungkus `permissions.py:handle_does_not_exist_error`, yang mengganti
  `DoesNotExistError(doctype=...)` dengan PermissionError lewat `check_doctype_permission`. Ini berlaku umum di
  siklus request (bukan khusus getpage) dan butuh mesin permission (M2). Karat M1 menjawab D-4 untuk user selain
  Administrator pada cabang ini (S-MISC-03); skenario `read/getpage_guest_not_found` bermilestone M2.
- **`getpage` lebih nyata dari usulan §5.2.** Hanya render Jinja page `desktop` yang berasal dari rekaman
  (S-MISC-02, per file template, dengan guard sha256 source + konteks `get_context` + bahasa). Dokumen, `roles`,
  cek role, `desktop.js`, `desktop.css`, urutan `os.listdir`, `_dynamic_page`, page klasik lain (HTML tanpa
  Jinja), page `Frappe UI`, dan hook `page_js` (`setup-wizard`) dihitung nyata; ke-15 Page snapshot sama byte demi
  byte dengan oracle (`read/getpage_desktop`, `read/getpage_variants`).
- **Namespace root** diterima seperti Node (`40{"sid":...}`), bukan ditolak seperti sketsa §3.6.
- `/socket.io` di Karat tidak pernah melewati siklus Frappe; identitas memakai request sintetis
  `GET /api/method/frappe.realtime.get_user_info` lewat `AppState.session` (resume, `validate_auth`, rollback,
  `Session.update` setelahnya), sehingga aturan sesi sama dengan HTTP tanpa loopback dan tanpa secret Redis.
