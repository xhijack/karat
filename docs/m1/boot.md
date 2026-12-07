# M1: boot payload Desk (`frappe.boot`)

Catatan port untuk FR-DESK-1 dan FR-DESK-2 (slice M1). Acuan: Frappe `v16.63.1`
(`reference/frappe`), oracle `oracle.localhost:8020`, diambil 2026-12-07. Path di bawah relatif ke
`reference/frappe/frappe/` kecuali disebut lain. Shell HTML `/desk`, CSRF, header, dan aset dibahas di
[`www.md`](www.md). Meta `Page` di `boot.docs` memakai loader dari [`meta.md`](meta.md).

Label verifikasi:

- **[O]**: ditangkap dari oracle yang berjalan (curl, query DB, `bench console` baca saja).
- **[E]**: eksperimen browser. Desk asli dari oracle dimuat Playwright, lalu boot diubah di sisi browser
  lewat `page.route` (oracle tidak diubah). Metode dan hasil lengkapnya ada di Lampiran A.
- **[S]**: hanya dari membaca source, belum diamati.

## 0. Ringkasan

1. Boot adalah satu objek JSON yang disisipkan inline di HTML `/desk`:
   `frappe.boot = <json>;`, lalu `frappe._messages = frappe.boot["__messages"];` dan
   `frappe.csrf_token = "<56 hex>";` (`www/desk.html:66-68`) [O]. Tidak ada endpoint API terpisah
   untuk boot.
2. Untuk Administrator di fixture ini, boot berisi **90 key tingkat atas** pada boot segar (request
   `/desk` pertama setelah login). Mulai request kedua ada 90 key juga: `change_log` hilang dan
   `from_cache: 1` muncul (§2.3) [O]. Ukuran JSON sekitar 163 KB. `user` (37 KB) dan
   `module_sidebars` (64 KB) adalah yang terbesar.
3. Bila absen, **18 key tingkat atas** (15 merusak langkah alur, 3 hanya mencetak error console) dan
   **8 sub-key `user`** membuat alur slice gagal [E] (§5.3). Desk tidak memvalidasi boot. Key yang
   hilang langsung menjadi `TypeError`.
4. Rekomendasi M1 (§5):
   - **Nyata**: 72 dari 90 key boot segar, yaitu identitas, config/build, query sederhana, dan `user`
     lengkap termasuk 17 list `can_*` (port `build_permissions`, terverifikasi 217 = oracle).
   - **Stub snapshot rekaman oracle** dengan guard: 16 key kompleks (S-BOOT-01..16), yaitu
     sidebar/dock/workspace v16, `page_info`, `allowed_reports`, `dashboards`, `print_css`,
     `__messages`, dan `timezone_info`.
   - **Stub nilai tetap**: `has_app_updates` dan `change_log` (S-BOOT-18/19).
   - **Cadangan**: meta `Page` di `docs` (S-BOOT-17).

   Semua stub didaftarkan di `docs/stubs.md`.
5. Empat jebakan yang langsung mematahkan slice:
   - `sitename` adalah namespace Socket.IO (`socketio_client.js:130`). Bila beda dengan namespace yang
     diterima server, console mencatat `Error connecting to socket.io: Invalid namespace` [E].
   - `user.can_read` harus memuat `KT Simple`. Router hanya mengenal slug doctype dari list ini
     (`router.js:127`).
   - `canonical_shell.DocType["KT Simple"] = "Karat Fixtures"` yang membuat URL form menjadi
     `/desk/karat-fixtures/kt-simple/<name>`. Tanpa entri itu URL menjadi `/desk/kt-simple/<name>`, tetap
     tanpa error, tetapi berbeda dari oracle [E].
   - `sysdefaults.setup_complete` harus truthy. Bila `false`, router pindah ke
     `/desk/setup-wizard/0` [E].

## 1. Sumber upstream yang dibaca

Server, perakitan boot:

| File | Fungsi | Baris |
| --- | --- | --- |
| `www/desk.py` | `get_context` (Guest → redirect, Website User → 403, `sessions.get()`, `get_csrf_token`, konteks template) | 50–96 |
| `www/desk.py` | `get_session_boot_failed_error`, `is_schema_out_of_date` | 20–47 |
| `www/desk.html` | penyisipan boot, `_messages`, `csrf_token` | 58–71 (boot 66) |
| `sessions.py` | `get` (cache boot, overlay per request, hook `extend_bootinfo`) | 157–227 |
| `sessions.py` | `get_csrf_token`, `generate_csrf_token` | 235–245 |
| `boot.py` | `get_bootinfo` | 40–153 |
| `boot.py` | `get_icon_style` 156, `get_letter_heads` 163, `load_conf_settings` 176, `get_boot_module_app` 186, `get_app_rail_host_map` 204, `load_desktop_data` 232, `get_app_data` 289, `load_translations` 437, `get_user_info` 444, `get_user` 452, `add_home_page` 457, `add_timezone_info` 475, `load_print` 483, `load_print_css` 490, `get_success_action` 498, `get_link_preview_doctypes` 502, `get_additional_filters_from_hooks` 519, `add_layouts` 528, `get_desk_settings` 533, `get_notification_settings` 539, `get_link_title_doctypes` 555, `get_link_settings` 565, `set_time_zone` 615, `load_country_doc` 623, `load_currency_docs` 633, `get_tree_view_doctypes` 655, `add_subscription_conf` 659, `get_sentry_dsn` 666, `get_module_sidebars` 673, `build_entity_module_map` 714, `get_desktop_icon_urls` 758 | |
| `utils/user.py` | `UserPermissions.__init__` 25, `build_doctype_map` 74, `build_perm_map` 96, `build_permissions` 110–202, `get_defaults` 204, `load_user` 242–308 | |
| `permissions.py` | `AUTOMATIC_ROLES` 40, `get_valid_perms` 513, `get_roles` 548, `get_perms_for` 591, `get_doctypes_with_custom_docperms` 601, `get_rights` 784 | |
| `share.py` | `get_shared_doctypes` | 217 |
| `defaults.py` | `get_defaults` 105, `get_defaults_for` 237 | |
| `__init__.py` | `get_active_domains` 1546, `is_setup_complete` 1553 | |
| `core/doctype/domain_settings/domain_settings.py` | `get_active_domains` 76, `get_active_modules` 94 | |
| `hooks.py` | `extend_bootinfo` | 569–573 |
| `core/doctype/user_permission/user_permission.py` | `send_user_permissions` 85, `get_user_permissions` 95 | |
| `utils/telemetry/__init__.py` | `add_bootinfo` 19, `site_age` 48 | |
| `flow/boot.py` | `boot_session` | 7 |
| `desk/desk_views.py` | `DeskViews.build_entities` 26, `add_to_boot` 35, `get_allowed_dashboards` 104, `_build_user_pages_or_reports` 179 | |
| `desk/desktop.py` | `get_workspaces` | 441 |
| `desk/doctype/sidebar/sidebar.py` | `as_boot_entry` 1674, `resolve_sidebar` 1698, `get_navigable_modules` 1875, `build_canonical_shells` 2418 | |
| `desk/doctype/dock/dock.py` | `mounted_apps` 630, `get_app_entry_set` 799, `resolve_dock` 845 | |
| `translate.py` | `get_user_lang` 96, `get_lang_dict` 122, `get_messages_for_boot` 129, `get_all_translations` 135, `get_translated_doctypes` 944 | |
| `geo/country_info.py` | `get_translated_countries` | 44 |
| `utils/momentjs.py` | `update` (data zona statis di file yang sama) | 2 |
| `utils/__init__.py` | `get_build_version` 1041, `get_assets_json` 1050, `add_user_info` 1170 | |
| `utils/data.py` | `DEFAULT_ORJSON_OPTIONS` 94, `get_system_timezone` 389, `nowdate` 428, `orjson_dumps` 2782 | |
| `utils/response.py` | `json_handler` | 222 |
| `utils/island.py` | `get_ui_islands` | 44 |
| `apps.py` | `get_apps` 38, `is_desk_apps` 84, `get_default_path` 92 | |
| `utils/change_log.py` | `get_change_log` 18, `update_last_known_versions` 93, `get_versions` 105, `has_app_update_notifications` 234 | |
| `cache_manager.py` | `user_cache_keys` 59, `reset_metadata_version` 342 | |
| `auth.py` | `LoginManager.login` (`frappe.clear_cache(user=...)`) | 150–159 |
| `core/api/file.py` | `get_max_file_size` 85, `get_file_chunk_size` 105 | |
| `core/doctype/navbar_settings/navbar_settings.py` | `get_app_logo` 28, `get_navbar_settings` 44 | |
| `core/doctype/user/user.py` | `desk_properties` | 47 |
| `desk/doctype/form_tour/form_tour.py` | `get_onboarding_ui_tours` | 108 |
| `desk/doctype/note/note.py` | `get_unseen_notes` | 85 |
| `flow/lib/model.py` | `is_enabled` | 18 |
| `desk/doctype/route_history/route_history.py` | `frequently_visited_links` | 48 |
| `email/inbox.py` | `get_email_accounts` | 7 |
| `core/doctype/permission_type/permission_type.py` | `get_doctype_ptype_map` | 154 |
| `website/doctype/web_form_request/web_form_request.py` | `get_request_forms_by_doctype` | 88 |
| `integrations/frappe_providers/cloud_settings.py` | `is_v2_site` 125, `get_boot_context` 140 | |
| `integrations/frappe_providers/frappecloud_billing.py` | `is_fc_site` | 181 |
| `core/doctype/installed_applications/installed_applications.py` | `get_setup_wizard_completed_apps` | 156 |
| `desk/doctype/desktop_settings/desktop_settings.py` | `get_desktop_page` 74, `is_desktop_icons_page` 93 | |
| `core/doctype/custom_icon/custom_icon.py` | `get_symbols` | 55 |
| `utils/legacy_gravatar_cleanup.py` | `should_show_gravatar_deletion_prompt` | 35 |
| `utils/new_navigation_nudge.py` | `should_show_new_navigation_prompt` | 46 |
| `www/printview.py` | `get_print_style` | 840 |
| `desk/form/load.py` | `get_meta_bundle` | 82 |

Klien, pembaca boot (`public/js/frappe/`):

| File | Bagian | Baris |
| --- | --- | --- |
| `desk.js` | `Application.startup` (urutan start) | 33–87 |
| `desk.js` | `setup_tours` 122, `show_notices` 142, `set_route` 193, `alias_removed_boot_keys` 299, `load_bootinfo` 317, `load_custom_icons` 340, `setup_workspaces` 355, `load_user_permissions` 366, `check_metadata_cache_status` 377, `set_globals` 384, `sync_pages` 400, `make_nav_bar` 435, `show_change_log` 497, `show_update_available` 536, `show_notes` 554, `setup_build_events` 585, `setup_moment` 650 | |
| `router.js` | `setup` (rute slug dari `user.can_read` dan `doctype_layouts`) 125–138, `setup_shell_routes` 143–170, `route` (setup wizard) 172–194, `segment_kind` 286–310 | |
| `socketio_client.js` | `init` (`disable_async`) 39–44, `get_host` (namespace `/${sitename}`) 120–131 | |
| `ui/sidebar/sidebar.js` | konstruktor (`setup_complete`, `module_sidebars`) 75–90, `get_sidebar_app` 236, `shell_for_route` dan peta kanonik 805–883 | |
| `ui/toolbar/toolbar.js` | `navbar_settings.announcement_widget` 9–29, `desk_settings.notifications` 58 | |
| `model/model.js` | `can_create`/`can_read`/… 347–469, `is_single` 399 | |
| `form/success_action.js` | `load_setting` (`success_action.find`) | 10–14 |
| `assets.js` | `check` 52–77, `bundled_asset` (`assets_json`) 145–155 | |

Peta lengkap key → file JS pembacanya ada di kolom "Dibaca JS" pada §2.5.

## 2. Perilaku

### 2.1 Penyisipan ke HTML

`GET /desk` dan semua `/desk/*` dirender `www/desk.py:get_context` + `www/desk.html` (detail di
[`www.md`](www.md) §2.4). Urutan yang relevan untuk boot [S, dikonfirmasi O]:

1. Guest → 301 ke `/login?redirect-to=<path>` (`desk.py:51-54`). Boot tidak dibangun [O].
2. `frappe.session.data.user_type == "Website User"` → `PermissionError` (`desk.py:56-57`) [S].
3. `boot = frappe.sessions.get()`. Exception apa pun dibungkus `SessionBootFailed`
   (`desk.py:59-62`) [S].
4. `csrf_token = frappe.sessions.get_csrf_token()`. Token dibuat bila sesi belum punya, lalu
   `Session.update(force=True)` menulis sesi dan `tabUser.last_active` (`sessions.py:235-245`) [S].
   Langkah ini bisa 500 bila login Administrator lain berjalan bersamaan (§6, J1) [O].
5. Konteks template: `boot`, `desk_theme = boot.get("desk_theme") or "Light"`, `lang = frappe.local.lang`,
   `csrf_token`, dan lainnya (`desk.py:75-94`).
6. `desk.html:58-71` [O]:

   ```html
   <script type="text/javascript">
   	window._version_number = "1796609268.0";
   	// browser support
   	window.app = true;
   	window.dev_server = 0;

   	if (!window.frappe) window.frappe = {};

   	frappe.boot = {"user":{"creation":"2026-12-07 07:49:40.488057",…},…,"show_new_navigation_prompt":false};
   	frappe._messages = frappe.boot["__messages"];
   	frappe.csrf_token = "<CSRF 56 hex>";


   </script>
   ```

   Boot ditulis dalam satu baris JSON dan langsung diikuti `;\n\t\t\tfrappe._messages` [O]. Atribut
   `<html>` mengambil dari boot: `data-theme-mode` dan `data-theme` = `desk_theme.lower()`, `lang` =
   `frappe.local.lang`.

### 2.2 Urutan perakitan (`sessions.get`, `sessions.py:157-227`)

1. Bila `conf.disable_session_cache` tidak diset, ambil `frappe.cache.hget("bootinfo", user)`. Bila ada:
   set `bootinfo["from_cache"] = 1` dan `bootinfo["user"]["recent"] =
   json.dumps(cache.hget("user_recent", user))`. Nilai itu string JSON, dan untuk fixture ini isinya
   `"null"` [O].
2. Bila belum ada di cache: `get_bootinfo()` (`boot.py:40-153`), simpan ke cache, lalu
   `cache.ping()`. Bila Redis mati, tambah `messages`. Bila ada request, set
   `change_log = get_change_log()`, yang tidak disimpan ke cache.
3. Overlay per request, selalu dihitung ulang: `metadata_version` (dari `client_cache`, dibuat dengan
   `reset_metadata_version()` bila kosong), `notes`, `flow_enabled`, `notification_unread_count`,
   `assets_json`, `ui_islands`, dan `read_only`.
4. Hook `extend_bootinfo` (`hooks.py:569-573`), dalam urutan:
   1. `utils.telemetry.add_bootinfo`: `telemetry_site_age` dan `telemetry_provider`. `enable_telemetry`
      dan `telemetry` hanya muncul bila Pulse aktif.
   2. `user_permission.send_user_permissions`: `user.user_permissions`.
   3. `flow.boot.boot_session`: `flow_supported_file_types`.

   App `karat_fixtures` tidak punya hook boot [O].
5. Overlay akhir: `lang = get_user_lang()`, `disable_async`, `setup_complete`, `apps_data`,
   `desk_theme`, `user.impersonated_by`, `navbar_settings` (ditimpa dengan
   `client_cache.get_doc("Navbar Settings")`), `has_app_updates`, `show_external_link_warning`,
   `show_gravatar_deletion_prompt`, dan `show_new_navigation_prompt`.

Urutan di dalam `get_bootinfo` (`boot.py:44-153`) menentukan urutan key di JSON:

1. `frappe.set_user_lang(user)`.
2. `user` (`get_user` → `UserPermissions.load_user`).
3. `sitename`, `sysdefaults` (lalu `sysdefaults["setup_complete"] = is_setup_complete()`), dan
   `setup_wizard_url` (hanya bila setup belum selesai).
4. `server_date` dan `user_info` (bukan Guest).
5. `DeskViews`: `page_info`, `allowed_reports`, `workspaces`, `dashboards`.
6. `load_desktop_data`: `app_rail_host`, `dock`, `module_sidebars`, `entity_module`, `canonical_shell`,
   `home_shell`, `desktop_icons` (hanya bila Desktop Settings = "Desktop Icons"), `app_data`, dan
   `studio_apps`.
7. `letter_heads`, `active_domains`, `all_domains`, `doctype_layouts`, `module_app`,
   `code_only_module_heirs`, `single_types`, `nested_set_doctypes`, `tree_view_doctypes`.
8. `add_home_page`: `home_page` (+`setup_wizard_requires` bila setup belum selesai). Bila ketemu, doc
   `Page` dimasukkan ke `docs`.
9. `load_translations`: `lang` dan `__messages`.
10. `timezone_info`.
11. `load_conf_settings`: `max_file_size`, `file_chunk_size`, lalu `developer_mode`, `socketio_port`,
    `socketio_backend`, dan `file_watcher_port` **hanya bila key itu ada di `frappe.conf`**.
12. `load_print`: `docs += [Print Settings]` dan `print_css`.
13. `docs += get_meta_bundle("Page")`.
14. `home_folder`, `navbar_settings`, `notification_settings`, `onboarding_tours`, `time_zone`, dan
    `ipinfo` (hanya bila ada di sesi).
15. `docs` diset, lalu `load_country_doc` dan `load_currency_docs`.
16. Hook `boot_session` (tidak ada untuk app di oracle).
17. Sisa key, `boot.py:110-152`.

Key bersyarat yang **absen** di oracle ini: `setup_wizard_url`, `setup_wizard_requires`,
`desktop_icons`, `ipinfo`, `sentry_dsn`, `site_info`, `messages`, `socketio_backend`,
`file_watcher_port`, `enable_telemetry`, dan `telemetry` [O]. Juga absen
`all_reports` di `user`, yang dihapus di v16 dan dialiaskan di klien (`desk.js:299-315`).

### 2.3 Cache dan dua varian boot [O]

- `LoginManager.login` memanggil `frappe.clear_cache(user=...)` (`auth.py:159`). `bootinfo` termasuk
  `user_cache_keys` (`cache_manager.py:59-77`), sehingga `/desk` pertama setelah login selalu membangun
  boot segar.
- Boot segar berisi `change_log` (di sini `[]`) dan tidak berisi `from_cache`.
- Boot dari cache berisi `from_cache: 1` (int), `user.recent: "null"` (string), dan tidak berisi
  `change_log`. Selain tiga hal itu, kedua varian identik untuk request berurutan [O, diff dua `GET /desk`].
- Akibat cache, bagian dari `get_bootinfo` (misalnya `server_date`, `notification_settings`,
  `frequently_visited_links`, dan urutan list `user.can_*`) bisa basi sampai cache user dihapus
  (login, `clear_cache`, perubahan Report/Form Tour/Web Form, dan lainnya). Contoh: `server_date` tidak
  diperbarui melewati tengah malam selama tidak ada login [S].
- Agen lain yang login sebagai Administrator ke oracle menghapus cache ini. Varian mana yang diterima
  difftest tidak deterministik, jadi normalisasi wajib membuang `from_cache`, `change_log`, dan
  `user.recent`.

### 2.4 Serialisasi

Rinciannya sudah ada di [`www.md`](www.md) §2.11. Ringkasnya: `orjson` dengan
`OPT_PASSTHROUGH_DATETIME | OPT_NON_STR_KEYS` dan `default=json_handler` (`utils/data.py:94,2782`,
`utils/response.py:222`).

- Output kompak, UTF-8 mentah, tanpa escape `/` atau `<`.
- `datetime` menjadi `str(dt)`: `"2026-12-07 07:49:40.488057"`. Mikrodetik hilang bila 0.
- Nilai yang berasal dari `tabSingles` lewat `get_singles_dict` adalah **string**. Contoh: Print Settings
  `"docstatus": "0"`, `"font_size": "0"`, `"creation": null` [O].
- Doc Single lewat `client_cache.get_doc` mencampur tipe: `navbar_settings.docstatus` int `0`, tetapi
  `navbar_settings.idx` string `"0"` [O].
- Urutan key = urutan insert dict Python (§2.2). Desk tidak bergantung pada urutan key.
- Urutan elemen di list `user.can_*`, `allow_modules`, dan sejenisnya berasal dari `list(set(...))`
  Python. Urutan itu bergantung `PYTHONHASHSEED` per proses, jadi tidak stabil antar worker atau restart.
  Bandingkan sebagai himpunan.

### 2.5 Semua key tingkat atas

Kolom:

- **Tipe**: tipe JSON di oracle.
- **Sumber**: `B:` = `boot.py`, `S:` = `sessions.py`.
- **Kelas**: A = konstan/config/file, B = query DB sederhana, C = kompleks.
- **Dibaca JS**: file `public/js/frappe/...` yang membaca `frappe.boot.<key>` (grep).
- **Absen [E]** dan **Kosong [E]**: hasil eksperimen pada alur desk → list → form baru → form lama (dan
  save untuk beberapa key). `ok` = nol error console dan semua langkah lulus. "Kosong" berarti nilai
  kosong setipe: `{}`, `[]`, `""`, `0`, atau `false`. `-` berarti tidak diuji karena nilai oracle sudah
  kosong atau `null`.
- **M1**: rekomendasi (§5).

Contoh nilai dipotong 70 karakter. Nilai lengkap ada di rekaman oracle (Lampiran B).

| Key | Contoh oracle | Tipe | Sumber upstream | Sumber data | Kelas | Dibaca JS | Absen [E] | Kosong [E] | M1 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `user` | `{"creation": "2026-12-07 07:49:40.488057", "desk_theme": "Light", "…` | object{38} | B:50 get_user -> B:452; utils/user.py:242 load_user (+S:174, S:220, hook user_permission.py:85) | tabUser, tabDocType, tabDocPerm, tabCustom DocPerm, tabDocShare, tabDefaultValue, tabRole | B/C | start (desk.js set_globals, router.setup can_read), list, form | gagal: desk,list,new,doc; `Cannot read properties of undefined (reading 'name')` | gagal: desk,list,new,doc; `frappe.boot.user.can_read is not iterable` | NYATA (lihat 2.6) |
| `sitename` | `"oracle.localhost"` | string | B:54 frappe.local.site | Host request | A | start (socketio_client.js:130 namespace) | `Error connecting to socket.io: Invalid namespace` | ok | NYATA |
| `sysdefaults` | `{"app_name": "Frappe", "enable_onboarding": "0", "setup_complete": …` | object{77} | B:55-56 defaults.get_defaults() + is_setup_complete() | tabDefaultValue (__default, user), tabInstalled Application | B | start (desk.js set_globals date_format), list, form (formatters, controls) | gagal: desk,list,new,doc; `Cannot read properties of undefined (reading 'date_format')` | gagal: desk,list,new,doc; `Cannot read properties of undefined (reading 'replace')` | NYATA |
| `server_date` | `"2026-12-07"` | string | B:60 utils/data.py:428 nowdate() | jam sistem + time_zone | A | - | ok | ok | NYATA |
| `user_info` | `{"Administrator": {"fullname": "Administrator", "image": null, "nam…` | object{1} | B:62-63 get_user_info B:444 -> utils/__init__.py:1170 add_user_info | tabUser | B | start (frappe.user_info() di set_globals), list, form | gagal: doc; `Cannot convert undefined or null to object` | ok | NYATA |
| `page_info` | `{"backups": {"modified": "2015-09-24 01:26:06.225378", "title": "Do…` | object{15} | B:65-67 DeskViews.add_to_boot; desk/desk_views.py:86,179 | tabPage, tabHas Role, tabCustom Role | B | start (sync_pages, router.segment_kind) | gagal: desk,list,new,doc; `Cannot convert undefined or null to object` | ok | STUB S-BOOT-01 |
| `allowed_reports` | `{"Addresses And Contacts": {"modified": "2017-04-10 15:04:12.498920…` | object{9} | desk/desk_views.py:90,179 | tabReport, tabHas Role, tabCustom Role | B | list (list_view_select), search | ok | ok | STUB S-BOOT-02 |
| `workspaces` | `{"pages": [{"name": "Flow", "title": "Flow", "for_user": "", "paren…` | object{3} | desk/desk_views.py:31 -> desk/desktop.py:441 get_workspaces | tabWorkspace (+child), Custom Workspace | C | start (setup_workspaces .pages) | gagal: desk,list,new,doc; `Cannot read properties of undefined (reading 'pages')` | ok | STUB S-BOOT-03 |
| `dashboards` | `[]` | array[0] | desk/desk_views.py:104 | tabDashboard, Dashboard Chart Link, Number Card Link | B | search_utils | ok | - | STUB S-BOOT-04 |
| `app_rail_host` | `{}` | object{0} | B:249 -> B:204 -> desk/doctype/dock/dock.py:630 | tabDock | C | sidebar | ok | - | STUB S-BOOT-05 |
| `dock` | `{"frappe": [{"link_type": "Sidebar", "link_to": "Build", "url": nul…` | object{1} | B:257 desk/doctype/dock/dock.py:845 resolve_dock | tabDock, tabDock Item, layer | C | sidebar/dock | ok | ok | STUB S-BOOT-06 |
| `module_sidebars` | `{"Automation": {"name": "Automation", "module": "Automation", "labe…` | object{15} | B:262 -> B:673 get_module_sidebars; desk/doctype/sidebar/sidebar.py:1698,1875 | tabSidebar, tabSidebar Item, tabCustom Sidebar, tabWorkspace, tabModule Def, tabDocType | C | start (router.setup_shell_routes), sidebar, form | gagal: new,doc; `Cannot read properties of undefined (reading 'Build')` | ok | STUB S-BOOT-07 |
| `entity_module` | `{}` | object{0} | B:263 -> B:714 | turunan module_sidebars | C | sidebar, workspace | ok | - | STUB S-BOOT-08 |
| `canonical_shell` | `{"DocType": {"KT Parent": "Karat Fixtures", "KT Series": "Karat Fix…` | object{4} | B:274-276 desk/doctype/sidebar/sidebar.py:2418 build_canonical_shells | turunan module_sidebars + DeskViews | C | sidebar (shell_for_route) -> URL /desk/<shell>/... | ok | ok | STUB S-BOOT-09 |
| `home_shell` | `"Build"` | string | B:274-276 (sama) | turunan | C | sidebar | ok | ok | STUB S-BOOT-10 |
| `app_data` | `[{"on_apps_screen": true, "sequence_id": 1000, "app_name": "frappe"…` | array[2] | B:285 -> B:289 get_app_data; dock.py:799 | hooks add_to_apps_screen + tabDock | C | sidebar (get_sidebar_app), apps screen | gagal: new,doc; `Cannot read properties of undefined (reading 'find')` | ok | STUB S-BOOT-11 |
| `studio_apps` | `[]` | array[0] | B:286 studio/doctype/studio_app/studio_app.py:115 | tabStudio App, tabStudio Page | B | utils.js apps screen | ok | - | STUB S-BOOT-12 |
| `letter_heads` | `{}` | object{0} | B:69 -> B:163 | tabLetter Head | B | form print_utils | ok | - | NYATA |
| `active_domains` | `[""]` | array[1] | B:70 core/doctype/domain_settings/domain_settings.py:76 | tabHas Domain (parent=Domain Settings) + '' | B | - | ok | ok | NYATA |
| `all_domains` | `[]` | array[0] | B:71 | tabDomain | B | - | ok | - | NYATA |
| `doctype_layouts` | `[]` | array[0] | B:72 -> B:528 | tabDocType Layout | B | router.setup | ok | - | NYATA |
| `module_app` | `{"core": "frappe", "website": "frappe", "workflow": "frappe", "emai…` | object{18} | B:75 -> B:186 | modules.txt tiap app + tabModule Def | A/B | router, form, model | ok | ok | NYATA (dari tabModule Def) |
| `code_only_module_heirs` | `{"Core": ["System", "Build", "Data", "Users", "Email"], "Custom": […` | object{3} | B:80-82 utils/modules.py:97 | Sidebar/Dock app | C | sidebar | ok | ok | STUB S-BOOT-13 |
| `single_types` | `["KT Single", "Flow Settings", "Automation Settings", "Flow Knowled…` | array[35] | B:83 | tabDocType issingle=1 | B | list (model.is_single), form | gagal: list,new,doc; `Cannot read properties of undefined (reading 'indexOf')` | ok | NYATA |
| `nested_set_doctypes` | `[]` | array[0] | B:84 | tabDocField fieldname='lft' | B | filter.js | ok | - | NYATA |
| `tree_view_doctypes` | `[]` | array[0] | B:85 -> B:655 (redis_cache) | tabDocType default_view='Tree' | B | search_utils | ok | - | NYATA |
| `home_page` | `"desktop"` | string | B:86 -> B:457 add_home_page | tabDefaultValue desktop:home_page + tabPage | B | start (pageview.js:71, desk.js:437) | `Cannot set properties of null (setting 'label')` | ok | NYATA |
| `lang` | `"en"` | string | B:87 -> B:440, ditimpa S:209 translate.py:96 get_user_lang | tabUser.language, System Settings | B | banyak (format, rtl) | ok | ok | NYATA |
| `__messages` | `{"Antigua and Barbuda": "Antigua & Barbuda", "Bolivia, Plurinationa…` | object{43} | B:87 -> B:441 translate.py:129 get_messages_for_boot | file terjemahan app + tabTranslation + babel CLDR | C | desk.html:67 frappe._messages | ok | ok | STUB S-BOOT-14 |
| `timezone_info` | `{"zones": {"Asia/Jakarta": ["7:7:12 - LMT 1867_7_10 7:7:12", "7:7:1…` | object{3} | B:88 -> B:475 utils/momentjs.py:2 | tabel statis momentjs.py | A | desk.js setup_moment | ok | ok | STUB S-BOOT-15 |
| `max_file_size` | `26214400` | int | B:179 core/api/file.py:85 | System Settings max_file_size, conf | A | request.js, uploader | ok | ok | NYATA |
| `file_chunk_size` | `26214400` | int | B:180 core/api/file.py:105 | conf file_chunk_size | A | FileUploader.vue | ok | ok | NYATA |
| `developer_mode` | `0` | int | B:181-183 (hanya bila ada di conf) | site_config/common_site_config | A | banyak (desk.js, form) | ok | - | NYATA |
| `socketio_port` | `9000` | int | B:181-183 (hanya bila ada di conf) | common_site_config | A | socketio_client.js:124 (hanya bila dev_server) | ok | ok | NYATA |
| `print_css` | `"@media screen {\n\t.print-format-gutter {\n\t\tbackground-color: #…` | string | B:90 -> B:490 www/printview.py:840 | Print Settings + tabPrint Style + file CSS | C | desk.js load_bootinfo | ok | ok | STUB S-BOOT-16 |
| `home_folder` | `"Home"` | string | B:92 | tabFile is_home_folder=1 | B | - | ok | ok | NYATA |
| `navbar_settings` | `{"name": "Navbar Settings", "owner": "Administrator", "modified": "…` | object{10} | B:93 navbar_settings.py:44, ditimpa S:221 client_cache.get_doc | tabSingles Navbar Settings + tabNavbar Item | B | start (toolbar.js:9) | gagal: desk,list,new,doc; `Cannot read properties of undefined (reading 'announcement_widget')` | ok | NYATA (loader doc Single) |
| `notification_settings` | `{"name": "Administrator", "owner": "Administrator", "creation": "20…` | object{18} | B:94 -> B:539 | tabNotification Settings (dibuat bila belum ada) | B | notifications.js:6 | ok | ok | NYATA (loader doc) |
| `onboarding_tours` | `[]` | array[0] | B:95 desk/doctype/form_tour/form_tour.py:108 | System Settings enable_onboarding + tabForm Tour | B | start (desk.js setup_tours) | ok | - | NYATA |
| `time_zone` | `{"system": "Asia/Jakarta", "user": "Asia/Jakarta"}` | object{2} | B:96 -> B:615 | System Settings time_zone + user_info.time_zone | B | datetime.js, controls | gagal: doc; `Cannot read properties of undefined (reading 'system')`; save juga gagal | gagal: doc; `Cannot read properties of undefined (reading 'format')` | NYATA |
| `docs` | `[{"add_draft_heading": "1", "allow_page_break_inside_tables": "0", …` | array[13] | B:90,91,103-105 | Print Settings singles, meta Page+Has Role, Country, Currency | C | start (frappe.model.sync) | gagal: desk,list,new,doc; `Cannot read properties of undefined (reading 'docs')` | ok | NYATA (meta Page: lihat 5.2 S-BOOT-17) |
| `versions` | `{"frappe": "16.63.1", "karat_fixtures": "0.0.1"}` | object{2} | B:112 utils/change_log.py:105 | hooks + __version__ app | A | request.js (laporan error) | ok | ok | NYATA |
| `error_report_email` | `null` | null | B:114 | conf | A | request.js | ok | - | NYATA |
| `calendars` | `["Event"]` | array[1] | B:115 hooks calendars | hooks | A | calendar | ok | ok | NYATA (konstan hooks) |
| `treeviews` | `[]` | array[0] | B:116 hooks treeviews | hooks | A | list base_list | ok | - | NYATA (konstan hooks) |
| `has_awesomebar_search` | `false` | bool | B:117 hooks awesomebar_search | hooks | A | awesome_bar | ok | - | NYATA (konstan hooks) |
| `lang_dict` | `{"Afrikaans": "af", "አማርኛ": "am", "العربية": "ar", "Български": "bg…` | object{82} | B:118 translate.py:122 | tabLanguage | B | translate.js | ok | ok | NYATA |
| `success_action` | `[]` | array[0] | B:119 -> B:498 | tabSuccess Action | B | form success_action.js:11 (saat save) | `Cannot read properties of undefined (reading 'find')` (saat save) | - | NYATA |
| `email_accounts` | `[]` | array[0] | B:120 email/inbox.py:7 | tabUser Email | B | list_view_select, form timeline | ok | - | NYATA |
| `all_accounts` | `""` | string | B:120 email/inbox.py:7 | tabUser Email | B | inbox | ok | - | NYATA |
| `sms_gateway_enabled` | `false` | bool | B:121 | tabSingles SMS Settings | B | - | ok | - | NYATA |
| `frequently_visited_links` | `[]` | array[0] | B:122 desk/doctype/route_history/route_history.py:48 | tabRoute History | B | search_utils | ok | - | NYATA |
| `link_preview_doctypes` | `[]` | array[0] | B:123 -> B:502 | tabDocType + tabProperty Setter | B | link_preview.js | ok | - | NYATA |
| `additional_filters_config` | `{}` | object{0} | B:124 -> B:519 | hooks filters_config | A | filter.js | ok | - | NYATA (konstan hooks) |
| `desk_settings` | `{"search_bar": 1, "notifications": 1, "bulk_actions": 1, "view_swit…` | object{11} | B:125 -> B:533 (core/doctype/user/user.py:47 desk_properties) | tabUser | B | start (toolbar, sidebar), list, form | gagal: desk,list,new,doc; `Cannot read properties of undefined (reading 'notifications')` | ok | NYATA |
| `app_logo_url` | `"/assets/frappe/images/frappe-framework-logo.svg"` | string | B:126 navbar_settings.py:28 | Website Settings/Navbar Settings app_logo + hooks | B | - | ok | ok | NYATA |
| `link_title_doctypes` | `["Flow Skill", "Flow Knowledge Base", "Flow Knowledge Source", "Flo…` | array[10] | B:127 -> B:555 | tabDocType + tabProperty Setter | B | list_view.js, link.js | ok | ok | NYATA |
| `link_settings` | `{}` | object{0} | B:129-131 -> B:565 | System Settings enable_combobox_link_field | B | link_combobox.js | ok | - | NYATA |
| `web_form_request_forms` | `{}` | object{0} | B:132 website/doctype/web_form_request/web_form_request.py:88 | tabWeb Form | B | form toolbar.js:425 | gagal: doc; `Cannot read properties of undefined (reading 'KT Simple')` | - | NYATA |
| `translated_doctypes` | `["Role Profile", "Salutation", "Gender", "DocType", "Country", "Rol…` | array[7] | B:133 translate.py:944 | tabDocType + tabProperty Setter | B | list, link | ok | ok | NYATA |
| `doctype_ptype_map` | `{"User": ["impersonate"]}` | object{1} | B:134 core/doctype/permission_type/permission_type.py:154 | tabPermission Type | B | perm.js | ok | ok | NYATA |
| `subscription_conf` | `null` | null | B:135 -> B:659 | conf subscription | A | - | ok | - | NYATA |
| `is_fc_site` | `false` | bool | B:136 integrations/frappe_providers/frappecloud_billing.py:181 | roles + conf | A | billing.bundle.js | ok | - | NYATA |
| `cloud_settings` | `{"enabled": false}` | object{1} | B:137 integrations/frappe_providers/cloud_settings.py:140 | conf pilot_* | A | - | ok | ok | NYATA |
| `is_v2_site` | `false` | bool | B:138 cloud_settings.py:125 | conf pilot_* | A | - | ok | - | NYATA |
| `enable_address_autocompletion` | `0` | int | B:139-141 | tabSingles Geolocation Settings | B | address_and_contact.js | ok | - | NYATA |
| `setup_wizard_completed_apps` | `["frappe"]` | array[1] | B:146 core/doctype/installed_applications/installed_applications.py:156 | tabInstalled Application | B | - | ok | ok | NYATA |
| `desktop_icon_urls` | `{"frappe": {"subtle": ["assets/frappe/icons/desktop_icons/subtle/sy…` | object{1} | B:147 -> B:758 | filesystem public/icons/desktop_icons | A | utils.js (apps screen) | ok | ok | NYATA (listing aset) |
| `desktop_icon_style` | `"Solid"` | string | B:148 -> B:156 | tabSingles Desktop Settings | B | utils.js | ok | ok | NYATA |
| `desktop_page` | `"Apps"` | string | B:149 desk/doctype/desktop_settings/desktop_settings.py:74 | tabSingles Desktop Settings | B | - | ok | ok | NYATA |
| `custom_icons` | `[]` | array[0] | B:150 core/doctype/custom_icon/custom_icon.py:55 | tabCustom Icon | B | desk.js load_custom_icons | ok | - | NYATA |
| `change_log` | `[]` | array[0] | S:190-191 utils/change_log.py:18 (hanya boot segar) | tabUser.last_known_versions + folder change_log app | B | desk.js show_change_log | - | - | STUB S-BOOT-19 (`[]`, §5.1 butir 9) |
| `metadata_version` | `"886cdfd5975a32d7b129ecb526db587a5c5cb0fe0f5eeea082124908"` | string | S:193-195 cache_manager.py:342 | redis client_cache | A | assets.js, desk.js | ok | ok | NYATA |
| `notes` | `[]` | array[0] | S:197 desk/doctype/note/note.py:85 (cache diisi hook `on_login` → note.py:100 `_get_unseen_notes`, hooks.py:125) | redis ← tabNote + tabNote Seen By | B | desk.js show_notes (.length) | gagal: list,new,doc; `Cannot read properties of undefined (reading 'length')` di `show_notes`, lalu sidebar rusak | - | NYATA (= []) |
| `flow_enabled` | `false` | bool | S:198 flow/lib/model.py:18 | tabFlow Provider, tabFlow Model, conf | B | flow.js | ok | - | NYATA (= false) |
| `notification_unread_count` | `0` | int | S:199-201 | tabNotification Log | B | notifications.js, dock.js | ok | - | NYATA |
| `assets_json` | `{"arrangement_editor.bundle.js": "/assets/frappe/dist/js/arrangemen…` | object{84} | S:202 utils/__init__.py:1050 | sites/assets/assets.json + assets-rtl.json | A | assets.js frappe.require, island loader | gagal: desk; `Cannot read properties of undefined (reading 'file_uploader.bundle.js')` | `Failed to load resource: the server responded with a status of 404 (NOT FOUND)` | NYATA |
| `ui_islands` | `["frappe.chart", "frappe.flow.chat", "frappe.page.notifications", "…` | array[5] | S:203 utils/island.py:44 | turunan assets_json | A | pageview, island loader | ok | ok | NYATA |
| `read_only` | `false` | bool | S:204 | frappe.flags.read_only | A | form, list, toolbar | ok | - | NYATA (= false) |
| `telemetry_site_age` | `1` | int | S:206 hook utils/telemetry/__init__.py:19,48 | tabUser Administrator.creation | B | telemetry/pulse.js | ok | ok | NYATA |
| `telemetry_provider` | `[]` | array[0] | S:206 hook utils/telemetry/__init__.py:19 | System Settings + conf | A | telemetry/index.js | ok | - | NYATA (= []) |
| `flow_supported_file_types` | `["bmp", "csv", "docx", "gif", "htm", "html", "jpeg", "jpg", "json",…` | array[24] | S:206 hook flow/boot.py:7 | konstanta FILE_EXTENSIONS | A | - | ok | ok | NYATA (konstan) |
| `disable_async` | `null` | null | S:210 frappe.conf.disable_async | conf | A | socketio_client.js:40 | ok | - | NYATA (= null) |
| `setup_complete` | `true` | bool | S:212 __init__.py:1553 is_setup_complete | tabInstalled Application | B | desk.js (lalu ditimpa dari sysdefaults) | ok | ok | NYATA |
| `apps_data` | `{"apps": [], "is_desk_apps": 1, "default_path": ""}` | object{3} | S:213-217 apps.py:38,84,92 | hooks add_to_apps_screen + roles | A | sidebar | ok | ok | NYATA |
| `desk_theme` | `"Light"` | string | S:219 | tabUser.desk_theme | B | desk.py:86 -> atribut `<html>` | ok | ok | NYATA |
| `has_app_updates` | `false` | bool | S:222 utils/change_log.py:234 | redis set changelog-update-user-set | A | desk.js | ok | - | STUB S-BOOT-18 (`false`) |
| `show_external_link_warning` | `"Never"` | string | S:223 | System Settings | B | router.js:1004 | ok | ok | NYATA |
| `show_gravatar_deletion_prompt` | `false` | bool | S:224 utils/legacy_gravatar_cleanup.py:35 | roles + DefaultValue __global + query LIKE gravatar | B | legacy_gravatar_cleanup.js | ok | - | NYATA (= false) |
| `show_new_navigation_prompt` | `false` | bool | S:225 utils/new_navigation_nudge.py:46 | Desktop Settings + DefaultValue + roles | B | new_navigation_nudge.js | ok | - | NYATA (= false) |
| `from_cache` | `1` | int | S:173 (hanya boot dari cache) | redis bootinfo | A | - | ok | ok | tidak dikirim (5.1) |

### 2.6 `boot.user` (38 key) [O]

Sumber: `UserPermissions.load_user` (`utils/user.py:242-308`), ditambah `user_permissions` (hook),
`impersonated_by` (`sessions.py:220`), dan `recent` (hanya boot dari cache).

1. `frappe.db.get_value("User", name, [16 kolom], as_dict=True)` (`utils/user.py:243-265`). Kolomnya
   `creation`, `desk_theme`, `code_editor_type`, `document_follow_notify`, `email`, `email_signature`,
   `first_name`, `language`, `last_name`, `mute_sounds`, `show_absolute_datetime_in_timeline`,
   `send_me_a_copy`, `send_read_receipt`, `user_type`, `onboarding_status`, dan `default_workspace`.
   Kolom Check menjadi int (`0`). Kolom kosong menjadi `null`, bukan `""`: `email_signature`,
   `language`, `last_name`, dan `default_workspace` bernilai `null` [O].
2. `build_permissions()` (`utils/user.py:110-202`) bila `can_read` belum terisi.
3. `default_workspace`: bila terisi, diganti objek `{name, public, title}` dari Workspace (bila
   Workspace tidak ada, `null`). Fixture: `null`.
4. `name` = user. `onboarding_status = parse_json(kolom)` → `{}` (objek, bukan string).
5. `roles = get_roles(user)`. Untuk Administrator nilainya **semua** `tabRole`
   (`frappe.get_all("Role", pluck="name")`, `permissions.py:557-558`), yaitu 30 role termasuk `Guest`,
   `All`, `Administrator`, `System Manager`, dan `Desk User` [O]. Untuk user lain: `Has Role` minus
   `AUTOMATIC_ROLES`, + `All`, `Guest`, dan `Desk User` bila System User (`permissions.py:559-574`).
6. `defaults = frappe.defaults.get_defaults(user)` (§2.7). `setup_complete` di sini adalah string
   `"0"`, **bukan** bool.
7. 17 list, masing-masing `list(set(...))`: `can_select`, `can_create`, `can_write`, `can_read`,
   `can_submit`, `can_cancel`, `can_delete`, `can_get_report`, `allow_modules`, `all_read`,
   `can_search`, `in_create`, `can_export`, `can_import`, `can_print`, `can_email`, dan
   `permitted_modules`.
8. Hook: `user_permissions = get_user_permissions()`. Untuk Administrator dan Guest nilainya `{}`
   tanpa query (`user_permission.py:99-100`).
9. `impersonated_by = session.data.get("impersonated_by")` → `null`.

Aturan `build_permissions` (`utils/user.py:110-202`), diringkas:

- `doctype_map`: semua `tabDocType` (`name, in_create, module, istable, issingle, read_only,
  restrict_to_domain`), dibuang yang `restrict_to_domain` tidak aktif.
- `perm_map[dt][right]`: OR dari `get_valid_perms()`. Isinya baris `tabDocPerm` dengan `permlevel=0`,
  `docstatus` 0/NULL, dan `role IN roles`. DocType yang punya `Custom DocPerm` memakai baris custom saja.
  `rights` = `std_rights` + `Permission Type` per doctype.
- Per doctype dalam `doctype_map`:
  - `read=1` bila doctype ada di `DocShare` untuk user atau everyone.
  - `select` → `can_select`.
  - Bukan child table:
    - `create` dan bukan single: masuk `in_create` bila `in_create=1`, selain itu `can_create`.
    - Selain itu, `write` → `can_write`.
    - Selain itu, `read`: bila `read_only` masuk `all_read` (dan "no list view link"). Selain itu masuk
      `can_read`, dan modulnya masuk `permitted_modules`.
  - `submit` dan meta `is_submittable` → `can_submit`. `cancel` → `can_cancel`. `delete` →
    `can_delete`.
  - Bila ada salah satu dari read/write/create:
    - `report` → `can_get_report`. `import`/`print`/`email` → `can_*` masing-masing.
    - Bukan child table: Administrator selalu masuk `can_search`. User lain hanya bila bukan single dan
      bukan `read_only`. Modul masuk `allow_modules` bila aktif.
    - `export` → `can_export`.
- Penutup:
  - `can_write += can_create + in_create`, lalu `can_read += can_write`.
  - `can_read = set(can_read + DocShare(read=1).share_doctype)`.
  - `all_read += can_read`.
  - Buang dari `can_read` doctype "no list view link".
  - System Manager: `can_import += DocType(allow_import=1) + Property Setter(allow_import=1)`.

Verifikasi [O]: query SQL tunggal di §4 (Q-perm) menghasilkan 217 doctype, sama dengan
`len(user.can_read)` oracle. Hitungan oracle: `can_read` 217, `can_write` 188, `can_create` 135,
`can_delete` 180, `can_print` 191, `can_email` 179, `can_get_report` 164, `can_export` 138,
`can_import` 29, `in_create` 18, `can_select` 14, `can_submit`/`can_cancel` 1 (`KT Submittable`),
`all_read` 217, `can_search` 217, `allow_modules` 14, `permitted_modules` 7.
`KT Simple` ada di `can_create`, `can_write`, `can_read`, `can_delete`, `can_get_report`, `can_export`,
`can_print`, `can_email`, `all_read`, dan `can_search`. `KT Single` ada di `can_write` (single dengan
create jatuh ke cabang write), `can_read`, `all_read`, `can_search`, `can_print`, dan `can_email`. `KT Child` tidak ada di list
mana pun.

Contoh nyata (dipotong) [O]:

```json
{
 "creation": "2026-12-07 07:49:40.488057", "desk_theme": "Light", "code_editor_type": "vscode",
 "document_follow_notify": 0, "email": "admin@example.com", "email_signature": null,
 "first_name": "Administrator", "language": null, "last_name": null, "mute_sounds": 0,
 "show_absolute_datetime_in_timeline": 0, "send_me_a_copy": 0, "send_read_receipt": 0,
 "user_type": "System User", "onboarding_status": {}, "default_workspace": null,
 "name": "Administrator",
 "roles": ["KT User", "Flow User", "Studio User", "… (30 item)"],
 "defaults": {"app_name": "Frappe", "setup_complete": "0", "currency_precision": "", "…": "(77 key)",
              "user": "Administrator", "owner": "Administrator"},
 "can_select": ["Module Def", "Role", "… (14)"], "can_create": ["KT Parent", "Role", "… (135)"],
 "can_write": ["… (188)"], "can_read": ["Version", "KT Parent", "… (217)"],
 "can_submit": ["KT Submittable"], "can_cancel": ["KT Submittable"], "can_delete": ["… (180)"],
 "can_get_report": ["… (164)"], "allow_modules": ["Desk", "Website", "… (14)"], "all_read": ["… (217)"],
 "can_search": ["… (217)"], "in_create": ["Language", "… (18)"], "can_export": ["… (138)"],
 "can_import": ["… (29)"], "can_print": ["… (191)"], "can_email": ["… (179)"],
 "permitted_modules": ["Desk", "Automation", "… (7)"],
 "user_permissions": {}, "impersonated_by": null
}
```

Boot dari cache menambah `"recent": "null"` [O].

Hasil eksperimen per sub-key `user` [E]:

| Sub-key | Contoh oracle | Tipe | Absen [E] | Kosong [E] |
| --- | --- | --- | --- | --- |
| `creation` | `"2026-12-07 07:49:40.488057"` | string | ok | ok |
| `desk_theme` | `"Light"` | string | ok | ok |
| `code_editor_type` | `"vscode"` | string | ok | ok |
| `document_follow_notify` | `0` | int | ok | - |
| `email` | `"admin@example.com"` | string | ok | ok |
| `email_signature` | `null` | null | ok | - |
| `first_name` | `"Administrator"` | string | ok | ok |
| `language` | `null` | null | ok | - |
| `last_name` | `null` | null | ok | - |
| `mute_sounds` | `0` | int | ok | - |
| `show_absolute_datetime_in_timeline` | `0` | int | ok | - |
| `send_me_a_copy` | `0` | int | ok | - |
| `send_read_receipt` | `0` | int | ok | - |
| `user_type` | `"System User"` | string | ok | ok |
| `onboarding_status` | `{}` | object{0} | ok | - |
| `default_workspace` | `null` | null | ok | - |
| `name` | `"Administrator"` | string | ok | ok |
| `roles` | `["KT User", "Flow User", "Studio User", "Maintenance User", "Mainte…` | array[30] | gagal: list,new,doc; `Cannot read properties of undefined (reading 'set_workspace_sidebar')` | gagal: new |
| `defaults` | `{"app_name": "Frappe", "enable_onboarding": "0", "setup_complete": …` | object{77} | `Cannot read properties of undefined (reading 'currency_precision')` | ok |
| `can_select` | `["Module Def", "Role", "Email Account", "Dashboard Chart Source", "…` | array[14] | ok | ok |
| `can_create` | `["KT Parent", "Role", "Package", "ToDo", "Email Template", "Custom …` | array[135] | gagal: list,new,doc; `Cannot read properties of undefined (reading 'indexOf')` | ok |
| `can_write` | `["KT Parent", "Role", "Package", "ToDo", "Language", "Email Templat…` | array[188] | gagal: list,new,doc; `Cannot read properties of undefined (reading 'indexOf')` | ok |
| `can_read` | `["Version", "KT Parent", "Package", "Role", "ToDo", "Email Template…` | array[217] | gagal: desk,list,new,doc; `frappe.boot.user.can_read is not iterable` | gagal: list,new,doc; `Failed to load resource: the server responded with a status of 404 (NOT FOUND)` |
| `can_submit` | `["KT Submittable"]` | array[1] | ok | ok |
| `can_cancel` | `["KT Submittable"]` | array[1] | gagal: list; `Cannot read properties of undefined (reading 'indexOf')` | ok |
| `can_delete` | `["KT Parent", "Version", "Package", "Language", "Role", "Email Temp…` | array[180] | gagal: list,doc; `Cannot read properties of undefined (reading 'indexOf')` | ok |
| `can_get_report` | `["KT Parent", "Version", "Package", "Role", "ToDo", "Email Template…` | array[164] | ok | ok |
| `allow_modules` | `["Desk", "Website", "Automation", "Core", "Studio", "Email", "Print…` | array[14] | ok | ok |
| `all_read` | `["Version", "KT Parent", "Package", "Role", "ToDo", "Email Template…` | array[217] | ok | ok |
| `can_search` | `["KT Parent", "Version", "Package", "Language", "Role", "Email Temp…` | array[217] | ok | ok |
| `in_create` | `["Language", "Webhook Request Log", "Automation Trigger Queue", "Sc…` | array[18] | ok | ok |
| `can_export` | `["KT Parent", "Version", "Package", "ToDo", "Email Template", "OAut…` | array[138] | ok | ok |
| `can_import` | `["Email Group Member", "Email Group", "Email Template", "Custom Fie…` | array[29] | ok | ok |
| `can_print` | `["KT Parent", "Role", "Package", "ToDo", "Custom Field", "Flow Trig…` | array[191] | gagal: list; `Cannot read properties of undefined (reading 'indexOf')` | ok |
| `can_email` | `["KT Parent", "Role", "Package", "ToDo", "Email Template", "Custom …` | array[179] | ok | ok |
| `permitted_modules` | `["Desk", "Automation", "Core", "Email", "Flow", "Integrations", "Wo…` | array[7] | ok | ok |
| `user_permissions` | `{}` | object{0} | ok | - |
| `impersonated_by` | `null` | null | ok | - |
| `recent` | `"null"` | string (hanya boot dari cache) | ok | ok |

### 2.7 `sysdefaults` dan `user.defaults` [O]

`frappe.defaults.get_defaults(user)` (`defaults.py:105-118`):

1. `get_defaults_for("__default")` (`defaults.py:237-269`): `SELECT defkey, defvalue FROM
   tabDefaultValue WHERE parent='__default' ORDER BY creation`.
   - Key yang muncul lagi dengan nilai berbeda menjadi list.
   - Baris dengan `defvalue IS NULL` dilewati.
   - `""` tetap disimpan. Contoh: `currency_precision: ""`.
   - Hasilnya di-cache di `client_cache`.
2. `copy()`, lalu `update(get_defaults_for(user))`. Administrator tidak punya baris sendiri.
3. `update(user=user, owner=user)`. Dua key ini selalu ada, di posisi akhir.

Baris `parent='__global'` (mis. `installed_apps`) **tidak** ikut. Semua nilai string, kecuali
`sysdefaults.setup_complete` yang ditimpa `frappe.is_setup_complete()` → `true` (bool, posisi key tetap).
Rumusnya: semua `tabInstalled Application.is_setup_complete` untuk `app_name IN ('frappe','erpnext')`
truthy (`__init__.py:1553-1567`). `user.defaults` dibangun dari panggilan terpisah, jadi
`setup_complete` di sana tetap `"0"` (nilai baris DefaultValue yang basi sejak install) [O].

Isi oracle (77 key): `app_name`, `enable_onboarding`, `setup_complete`, `disable_document_sharing`,
`time_format`, `use_number_format_from_currency`, `first_day_of_the_week`, `currency_precision`, …,
`country`, `language`, `time_zone`, `currency`, `date_format`, `number_format`, `float_precision`,
`rounding_method`, `enable_scheduler`, `lang`, `desktop:home_page`, `user`, dan `owner`. Nilai yang
dipakai Desk pada alur slice:

```json
{"date_format": "dd-mm-yyyy", "time_format": "HH:mm:ss", "number_format": "#.###,##",
 "float_precision": "3", "currency_precision": "", "currency": "IDR", "time_zone": "Asia/Jakarta",
 "first_day_of_the_week": "Sunday", "setup_complete": true, "link_field_results_limit": "10"}
```

Catatan: `tabDefaultValue` adalah salinan System Settings saat disimpan, dan bisa berbeda dengan
`tabSingles` System Settings. Contoh di oracle: DefaultValue `enable_onboarding="0"` dan
`enable_telemetry="1"`, sedangkan Singles `enable_onboarding=1` dan `enable_telemetry=0` [O]. Key
`sysdefaults` harus dibaca dari `tabDefaultValue`. Key boot lain yang memakai
`frappe.get_system_settings` (`show_external_link_warning`, `onboarding_tours`, `link_settings`, dan
lainnya) harus dibaca dari `tabSingles`.

### 2.8 `docs` (13 entri) [O]

`frappe.model.sync(frappe.boot.docs)` (`desk.js:322`) memasukkannya ke `locals`. Urutan:

1. `:Print Settings`: `frappe.db.get_singles_dict("Print Settings")` dengan `doctype` diganti
   `":Print Settings"` (`boot.py:483-487`). Semua nilai string, `creation: null`.
2. `get_meta_bundle("Page")`: meta `DocType Page` (21 KB, dengan `__js` dari `page.js`) dan meta child
   `DocType Has Role` (`boot.py:91`, `desk/form/load.py:82`). Formatnya sama dengan `getdoctype`. Lihat
   [`meta.md`](meta.md).
3. `Country` (`get_cached_doc("Country", default country)`) → doc `Indonesia` lengkap
   (`boot.py:623-630`). Dilewati diam-diam bila gagal.
4. `:Currency` untuk `enabled=1` (`boot.py:633-651`): kolom `name, fraction, fraction_units,
   number_format, smallest_currency_fraction_value, symbol, symbol_on_right`. Oracle: AED, AUD, CHF, CNY,
   EUR, GBP, INR, JPY, USD. **IDR (mata uang sistem) tidak aktif, jadi tidak ada.**
   `smallest_currency_fraction_value` float `0.0`, `fraction_units` int.

Tidak ada doc `Page` untuk home page karena `desktop:home_page = "workspace"` dan tidak ada `tabPage`
bernama `workspace` (query `SELECT * FROM tabPage WHERE name=%s` tercatat, lalu `DoesNotExistError`),
sehingga `home_page = "desktop"` (`boot.py:466-472`) [O].

### 2.9 Apa yang dibaca Desk pada alur slice

Fase start (`desk.js:33-87`), berurutan [S, dikonfirmasi E]:

1. `frappe.realtime.init()`: membaca `disable_async`, lalu koneksi ke
   `location.origin + "/" + sitename`. `socketio_port` hanya dipakai bila `window.dev_server` truthy
   (`socketio_client.js:120-131`). Di oracle `dev_server = 0`.
2. `load_bootinfo` (`desk.js:317-338`):
   - `setup_workspaces`: `workspaces.pages` wajib ada.
   - `load_custom_icons`.
   - `frappe.model.sync(docs)`.
   - `metadata_version` dibandingkan dengan `localStorage`. Bila beda, cache meta di localStorage
     dibersihkan.
   - `set_globals`: `user.name`, `user.email`, `frappe.user_info()` (butuh `user_info[user]`),
     `user.defaults`, `user.roles`, `sysdefaults` dan `sysdefaults.date_format.replace(...)`.
   - `sync_pages`: `Object.keys(page_info)`.
   - `router.setup()`: `user.can_read` (iterable), `doctype_layouts`, `module_sidebars`, `module_app`.
   - `setup_moment`: `timezone_info` opsional.
   - `print_css` opsional.
   - `frappe.boot.setup_complete = sysdefaults.setup_complete` (menimpa key `setup_complete` boot).
3. `load_user_permissions`: `user.user_permissions`.
4. `make_nav_bar`: `home_page !== "setup-wizard"` → `Toolbar` membaca
   `navbar_settings.announcement_widget`, `desk_settings.notifications`, `read_only`, dan
   `user.impersonated_by`.
5. `make_sidebar`: `setup_complete`, `module_sidebars`.
6. `setup_tours`: `onboarding_tours`, `user.onboarding_status`.
7. `set_route` → `router.route()`: `setup_complete`/`setup_wizard_url`, `page_info`, `canonical_shell`
   (menentukan prefix shell di URL), `home_shell`.
8. `show_notices`: `messages`, `developer_mode`, `change_log`, `has_app_updates`,
   `show_new_navigation_prompt`, `show_gravatar_deletion_prompt`. Prompt berjalan setelah
   `setTimeout(1000)` untuk System Manager.
9. `show_notes`: `notes.length`, jadi `notes` wajib array.
10. Bundle lain di `app_include_js`: `telemetry.bundle.js` (`telemetry_provider`, `enable_telemetry`,
    `sentry_dsn`), `billing.bundle.js` (`is_fc_site`, `setup_complete`, `sysdefaults`, `site_info`), dan
    `flow_launcher` (`flow_enabled`).
11. `frappe.require(...)` lazy (`file_uploader.bundle.js` dan lainnya) memetakan nama bundle lewat
    `assets_json` (`assets.js:145-155`).

List `KT Simple`: `single_types` (`model.is_single`), `user.can_create`, `can_write`, `can_delete`,
`can_print`, `can_cancel` (lewat `frappe.model.can_*` dengan `indexOf`), `desk_settings.view_switcher`,
`link_title_doctypes`, `translated_doctypes`, `read_only`, `user_info`, `treeviews`, `allowed_reports`
(menu view), dan `email_accounts` [E].

Form baru dan form lama: `module_sidebars`, `app_data` (sidebar `get_sidebar_app`), `desk_settings`
(timeline, form_sidebar, navigation buttons), `web_form_request_forms[doctype]` (`toolbar.js:425`),
`time_zone.system`/`user` (konversi datetime timeline), `user.can_create` (menu Duplicate),
`user.document_follow_notify`, `module_app`, `developer_mode`, dan `sysdefaults` (format Currency, Int,
Date). Saat save: `success_action.find(...)` (`form.js:1873`, `success_action.js:11`), `user.mute_sounds`.

Key yang **dibaca JS tetapi tidak pernah dikirim server** v16.63.1:

- `website_tracking_enabled` (`form_sidebar.js:133`, `form_timeline.js:130`; dibungkus `cint`).
- `app_name_style` (`sidebar_header.html`).
- `user.can_share` (`model.js:469`, hanya dipanggil fitur share).
- `user.all_reports`: alias getter dengan `console.warn` (`desk.js:299-315`).

Key yang diisi klien sendiri: `allowed_workspaces` (`desk.js:358`), `allowed_pages` (`desk.js:401-412`),
`session_defaults` (dari API `get_session_default_values`), `user.last_selected_values`
(`desk.js:398`), dan `setup_complete` (`desk.js:332`). Karat **tidak** perlu mengirim key-key itu.

## 3. Contoh request/response nyata (oracle, 2026-12-07)

### 3.1 Login

```http
POST /api/method/login HTTP/1.1
Host: oracle.localhost
Content-Type: application/json

{"usr":"Administrator","pwd":"admin"}
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 05:48:59 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=yes; Path=/; SameSite=Lax
Set-Cookie: full_name=Administrator; Path=/; SameSite=Lax
Set-Cookie: user_id=Administrator; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax

{"message":"Logged In","home_page":"desk","full_name":"Administrator"}
```

(`Date: Mon, 07 Dec 2026 03:48:59 GMT`. `Max-Age=612000` = `session_expiry` "170:00" jam. Header
keamanan nginx dihilangkan di sini, lihat [`www.md`](www.md).)

### 3.2 `GET /desk` sebagai Administrator

```http
GET /desk HTTP/1.1
Host: oracle.localhost
Cookie: sid=<SID>; system_user=yes; full_name=Administrator; user_id=Administrator; user_lang=en
```

```http
HTTP/1.1 200 OK
Content-Type: text/html; charset=utf-8
Content-Length: 168446
Vary: Accept-Encoding
X-Page-Name: desk
X-From-Cache: False
Link: </assets/frappe/dist/css/desk.bundle.GPRFI6XE.css>; rel=preload; as=style,…
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 05:48:59 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
```

Body: lihat §2.1. Boot JSON 162811 karakter (boot segar, 90 key).

### 3.3 `GET /desk/kt-simple` tanpa sesi

```http
HTTP/1.1 301 MOVED PERMANENTLY
Content-Type: text/html; charset=utf-8
Content-Length: 0
X-Page-Name: desk
X-From-Cache: False
Location: /login?redirect-to=%2Fdesk%2Fkt-simple
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=Guest; Expires=…; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=no; Path=/; SameSite=Lax
Set-Cookie: full_name=Guest; Path=/; SameSite=Lax
Set-Cookie: user_id=Guest; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax
```

Kode di `desk.py:52` men-set `status_code = 403`, tetapi `frappe.redirect` menang, sehingga hasilnya
301 [O].

### 3.4 Potongan boot lain [O]

Potongan (bukan JSON lengkap; `…` = dipotong):

```text
"sitename": "oracle.localhost",
"server_date": "2026-12-07",
"user_info": {"Administrator": {"fullname": "Administrator", "image": null, "name": "Administrator",
              "email": "admin@example.com", "time_zone": "Asia/Jakarta"}},
"time_zone": {"system": "Asia/Jakarta", "user": "Asia/Jakarta"},
"timezone_info": {"zones": {"Asia/Jakarta": ["7:7:12 - LMT 1867_7_10 7:7:12", "…", "7 - WIT"]},
                  "rules": {}, "links": {"Asia/Jakarta": "Asia/Jakarta"}},
"lang": "en",
"max_file_size": 26214400, "file_chunk_size": 26214400, "developer_mode": 0, "socketio_port": 9000,
"home_page": "desktop", "home_folder": "Home", "active_domains": [""], "all_domains": [],
"desk_settings": {"search_bar": 1, "notifications": 1, "bulk_actions": 1, "view_switcher": 1,
                  "form_sidebar": 1, "form_navigation_buttons": 1, "timeline": 1, "dashboard": 1,
                  "report_split_view": 1, "show_my_space": 0, "dock_mode": "Pinned"},
"notification_settings": {"name": "Administrator", "owner": "Administrator",
  "creation": "2026-12-07 07:49:40.517845", "modified": "2026-12-07 07:49:40.517845",
  "modified_by": "Administrator", "docstatus": 0, "idx": 0, "enabled": 1,
  "enable_email_notifications": 1, "enable_email_threads_on_assigned_document": 1,
  "enable_email_event_reminders": 1, "enable_email_mention": 1, "enable_email_assignment": 1,
  "enable_email_share": 1, "seen": 0, "doctype": "Notification Settings",
  "subscribed_documents": [], "email_notification_types": []},
"navbar_settings": {"name": "Navbar Settings", "owner": "Administrator",
  "modified": "2026-12-07 07:49:41.202955", "modified_by": "Administrator", "docstatus": 0, "idx": "0",
  "dismissible_announcement_widget": 1, "doctype": "Navbar Settings", "settings_dropdown": [],
  "help_dropdown": [{"name": "rb4i3od45f", "…": "…", "idx": 1, "item_label": "About",
    "item_type": "Action", "action": "frappe.ui.toolbar.show_about()", "hidden": 0, "is_standard": 1,
    "parent": "Navbar Settings", "parentfield": "help_dropdown", "parenttype": "Navbar Settings",
    "doctype": "Navbar Item"}, "… 3 item"]},
"module_sidebars": {"Karat Fixtures": {"name": "Karat Fixtures", "module": "Karat Fixtures",
  "label": "Karat Fixtures", "app": "karat_fixtures", "header_icon": "hammer",
  "module_onboarding": null, "customized": 0, "computed": 0, "workspaces": [],
  "items": [{"key": "Link|DocType|KT Simple||", "label": "KT Simple", "link_to": "KT Simple",
             "link_type": "DocType", "type": "Link", "icon": null, "child": null, "collapsible": null,
             "indent": null, "keep_closed": null, "url": null, "show_arrow": null, "filters": null,
             "route": null, "route_options": null, "tab": null, "open_in_new_tab": null,
             "is_default_module": null}, "… 5 item: KT Parent, KT Series, KT Simple, KT Single, KT Submittable"]},
  "…": "14 shell lain: Automation, Build, Contacts, Data, Email, Flow, Geo, Integrations, Printing, Studio, System, Users, Website, Workflow"},
"canonical_shell": {"DocType": {"KT Simple": "Karat Fixtures", "…": "…"}, "Report": {…}, "Page": {…},
                    "Dashboard": {…}},
"home_shell": "Build",
"apps_data": {"apps": [], "is_desk_apps": 1, "default_path": ""},
"versions": {"frappe": "16.63.1", "karat_fixtures": "0.0.1"},
"metadata_version": "<56 hex, stabil antar request>",
"setup_complete": true, "read_only": false, "disable_async": null, "error_report_email": null,
"subscription_conf": null, "cloud_settings": {"enabled": false}, "is_fc_site": false,
"is_v2_site": false, "enable_address_autocompletion": 0, "desktop_icon_style": "Solid",
"desktop_page": "Apps", "show_external_link_warning": "Never", "telemetry_site_age": 1,
"telemetry_provider": [], "flow_enabled": false, "notification_unread_count": 0
```

`module_sidebars["Karat Fixtures"]` tidak punya baris `tabSidebar`. Baris itu dihitung dari DocType
modul (`items` diurutkan berdasarkan nama), dengan `computed: 0` [O]. Oracle hanya punya 14 baris
`tabSidebar` (semua app `frappe`), 1 `tabDock` (`frappe`), dan 0 `tabDesktop Icon`.

## 4. Query DB

Rekaman nyata [O]: `frappe.db.sql` dibungkus di `bench console`, lalu `get_bootinfo()` dipanggil untuk
Administrator dan transaksi di-rollback. Hasilnya **85 query dengan cache Redis hangat**. Query yang
hasilnya di-cache (`get_defaults_for`, `get_roles`, meta, `get_active_domains`, terjemahan, tree view,
user permissions, dan lainnya) tidak muncul di sini, tetapi muncul pada boot dingin.

Urutan (diringkas, `%s` = parameter):

| # | Query | Untuk key |
| --- | --- | --- |
| 1–2 | `SELECT module, custom, is_tree FROM tabDocType WHERE name=%s` | meta (cache) |
| 3 | `SELECT creation, desk_theme, …(16 kolom) FROM tabUser WHERE name=%s` | `user` |
| 4 | `SELECT name, in_create, module, istable, issingle, read_only, restrict_to_domain FROM tabDocType ORDER BY creation DESC` | `user.can_*` |
| 5 | `SELECT * FROM tabDocPerm WHERE permlevel=0 AND (docstatus IS NULL OR docstatus=0) AND role IN (…30 role…)` | `user.can_*` |
| 6 | `SELECT * FROM tabCustom DocPerm WHERE …sama…` | `user.can_*` |
| 7 | `SELECT DISTINCT parent FROM tabCustom DocPerm ORDER BY creation` | `user.can_*` |
| 8 | `SELECT perm_type, doc_type FROM tabPermission Type ORDER BY perm_type` | `get_rights` (cache request) |
| 9 | `SELECT DISTINCT share_doctype FROM tabDocShare WHERE user=%s OR everyone=1` | `user.can_*` |
| 10 | `SELECT DISTINCT share_doctype FROM tabDocShare WHERE user=%s AND read=1` | `user.can_read` |
| 11 | `SELECT name FROM tabDocType WHERE allow_import=1` | `user.can_import` |
| 12 | `SELECT doc_type FROM tabProperty Setter WHERE property='allow_import' AND value='1'` | `user.can_import` |
| 13 | `SELECT is_setup_complete FROM tabInstalled Application WHERE app_name IN ('frappe','erpnext')` | `sysdefaults.setup_complete` |
| 14 | `SELECT full_name, user_image, name, email, time_zone FROM tabUser WHERE name IN (%s)` | `user_info` |
| 15–17 | Custom Role/Has Role/Page (3 query) | `page_info` |
| 18–21 | Custom Role/Has Role/Report (3 query) + `SELECT name, report_type FROM tabReport WHERE name IN (…)` | `allowed_reports` |
| 22 | `SELECT name, title, for_user, …(16 kolom) FROM tabWorkspace ORDER BY sequence_id` | `workspaces` |
| 23–36 | `SELECT name FROM tabModule Def WHERE name=%s LIMIT 1` ×14 | `workspaces.app` |
| 37–50 | Module Def, `tabSidebar`, `tabSidebar Item` (…), `tabWorkspace`, `tabModule Onboarding`, `tabCustom Sidebar`, 7× `tabReport` | `module_sidebars`, `canonical_shell` |
| 51 | `SELECT name, module FROM tabDocType WHERE istable=0` | `canonical_shell` |
| 52 | `SELECT value FROM tabSingles WHERE doctype=%s AND field=%s` | cek `is_desktop_icons_page` (`desktop_icons` bersyarat) |
| 53 | `tabStudio App JOIN tabStudio Page …` | `studio_apps` |
| 54 | `SELECT name, content, footer FROM tabLetter Head` | `letter_heads` |
| 55 | `SELECT name FROM tabDomain` | `all_domains` |
| 56 | `SELECT name, route, document_type FROM tabDocType Layout` | `doctype_layouts` |
| 57 | `SELECT name, app_name FROM tabModule Def` | `module_app` |
| 58 | `SELECT name FROM tabDocType WHERE issingle=1` | `single_types` |
| 59 | `SELECT parent FROM tabDocField WHERE fieldname='lft'` | `nested_set_doctypes` |
| 60–61 | meta Page; `SELECT * FROM tabPage WHERE name='workspace'` (kosong) | `home_page` |
| 62–63 | `SELECT field, value FROM tabSingles WHERE doctype='Print Settings'`; `SELECT css FROM tabPrint Style WHERE name=%s AND disabled=0` | `docs`, `print_css` |
| 64 | `SELECT name FROM tabFile WHERE is_home_folder=1 LIMIT 1` | `home_folder` |
| 65–68 | Singles Navbar Settings + `SELECT * FROM tabNavbar Item` (×2) | `navbar_settings` |
| 69–70 | meta; `SELECT page_route, name FROM tabForm Tour WHERE ui_tour=1` | `onboarding_tours` |
| 71 | `SELECT name, fraction, … FROM tabCurrency WHERE enabled=1` | `docs` |
| 72 | `SELECT language_name, name FROM tabLanguage ORDER BY creation` | `lang_dict` |
| 73 | `SELECT * FROM tabSuccess Action` | `success_action` |
| 74 | `SELECT DISTINCT email_account, email_id, enable_outgoing FROM tabUser Email WHERE parent=%s ORDER BY idx` | `email_accounts` |
| 75 | Singles SMS Settings `sms_gateway_url` | `sms_gateway_enabled` |
| 76 | `SELECT route, COUNT(name) count FROM tabRoute History WHERE user=%s GROUP BY route ORDER BY count DESC LIMIT 5` | `frequently_visited_links` |
| 77–78 | `tabDocType show_preview_popup=1`; `tabProperty Setter property='show_preview_popup'` | `link_preview_doctypes` |
| 79 | `SELECT search_bar, …(11 kolom) FROM tabUser WHERE name=%s` | `desk_settings` |
| 80–81 | `tabDocType show_title_field_in_link=1`; Property Setter | `link_title_doctypes` |
| 82–83 | `tabDocType translated_doctype=1`; Property Setter | `translated_doctypes` |
| 84–85 | `SELECT value FROM tabSingles WHERE doctype=%s AND field=%s` ×2 | `enable_address_autocompletion`, `desktop_icon_style`/`desktop_page` (sebagian terjawab cache, sehingga hanya 2 query) |

Query `sessions.get` di luar `get_bootinfo` [S]: `SELECT COUNT(*) FROM tabNotification Log WHERE
read=0 AND for_user=%s` (`notification_unread_count`), `tabUser.desk_theme` (cache), `Navbar Settings`
(`client_cache`), `tabFlow Provider`/`tabFlow Model` (cache `flow_enabled`), dan query `LIKE` gravatar
(hanya bila System Manager dan prompt belum di-skip).

Tambahan pada boot dingin [S]: `tabDefaultValue` (`__default`, lalu user), `tabRole` (roles
Administrator), `tabHas Domain`, `tabLanguage`/`tabTranslation` (terjemahan), `tabUser Permission`
(bukan Administrator), `tabCustom Icon`, `tabDocType default_view='Tree'`, `tabInstalled Applications`
(`setup_wizard_completed_apps`), dan `tabNotification Settings` (dibuat + commit bila belum ada,
`boot.py:539-552`).

Q-perm, query verifikasi `can_read` Administrator (217 baris = oracle) [O]:

```sql
SELECT COUNT(DISTINCT dt.name) FROM tabDocType dt
JOIN tabDocPerm p ON p.parent = dt.name AND p.permlevel = 0 AND p.docstatus = 0
WHERE dt.istable = 0 AND (dt.restrict_to_domain IS NULL OR dt.restrict_to_domain = '')
  AND (p.`read` = 1 OR p.`write` = 1 OR p.`create` = 1)
  AND NOT (dt.read_only = 1 AND NOT EXISTS (
        SELECT 1 FROM tabDocPerm q WHERE q.parent = dt.name AND q.permlevel = 0 AND q.docstatus = 0
          AND (q.`write` = 1 OR q.`create` = 1)));
-- oracle: tabCustom DocPerm kosong, tabDocShare kosong
```

## 5. Kebutuhan M1

Prinsip: slice M1 hanya memakai Administrator di satu site fixture. Boot Karat harus **sama dengan boot
oracle** setelah normalisasi (§5.4). Key yang murah dihitung nyata. Key kompleks yang nilainya stabil
untuk Administrator di fixture ini diisi dari rekaman oracle dan didaftarkan sebagai stub. Mengosongkan
key kompleks **tidak** boleh dipakai, meskipun Desk tetap jalan (§5.3, varian
`custom:all-C-keys-emptied` lulus tanpa error). Alasannya, hasil kosong berbeda yang terlihat dari luar:
sidebar kosong, dan URL form `/desk/kt-simple/<name>` alih-alih `/desk/karat-fixtures/kt-simple/<name>`
[E].

### 5.1 Wajib nyata

Dikelompokkan menurut cara hitung. Semua dihitung per request (Karat tidak meng-cache boot di M1, §6 J3).

1. **Identitas dan waktu**:
   - `sitename`: nama site hasil resolusi request (FR-SITE-2), **bukan** header Host mentah. Nilai
     ini juga menjadi namespace Socket.IO yang harus diterima stub `/socket.io` (`40/<sitename>,`).
   - `server_date`: tanggal hari ini di `System Settings.time_zone`, format `YYYY-MM-DD`.
   - `lang`: `User.language` → `System Settings.language` → `"en"`. Nilai yang sama dipakai untuk
     `<html lang>`.
   - `time_zone`: `{"system": SS.time_zone, "user": User.time_zone or system}`.
   - `desk_theme`: `User.desk_theme or "Light"`.
   - `telemetry_site_age`: `(today - date(User Administrator.creation)).days + 1` (int).
   - `metadata_version`: hash acak 56 hex. Dibuat sekali, disimpan di Redis Karat, dan stabil antar
     request. Diganti bila meta berubah. Bila berubah tiap request, Desk membersihkan cache
     localStorage di setiap navigasi penuh (boros, tetapi tidak error [E]).
2. **`user`** (§2.6):
   - Baris `tabUser` dengan 16 kolom dan tipe persis.
   - `roles`: Administrator = semua `tabRole`.
   - `defaults` (§2.7).
   - 17 list dari port `build_permissions`. Ini bukan penegakan permission, hanya isi boot, dan wajib
     karena router dan `frappe.model.can_*` membacanya [E].
   - `user_permissions: {}` untuk Administrator.
   - `impersonated_by: null`.
3. **Default dan setting**:
   - `sysdefaults`: dari `tabDefaultValue`, + `setup_complete` bool dari `tabInstalled Application`.
   - `setup_complete` (key tingkat atas, bool).
   - `desk_settings`: 11 kolom `tabUser`, tipe int kecuali `dock_mode` string.
   - `show_external_link_warning`: Singles System Settings.
   - `desktop_icon_style`: `"Solid"` bila nilai bukan Subtle/Solid.
   - `desktop_page`: `"Apps"` default.
   - `enable_address_autocompletion` (int).
   - `sms_gateway_enabled` (bool dari `sms_gateway_url`).
   - `link_settings`: `{}` bila `enable_combobox_link_field` = 0.
   - `onboarding_tours`: `[]` bila `enable_onboarding` = 0. Bila 1, query `tabForm Tour ui_tour=1`.
4. **Query satu tabel**:

   | Key | Isi |
   | --- | --- |
   | `user_info` | |
   | `single_types` | |
   | `nested_set_doctypes` | |
   | `tree_view_doctypes` | |
   | `doctype_layouts` | |
   | `module_app` | `{scrub(Module Def.name): app_name}`. Untuk fixture hasilnya sama dengan `modules.txt` + DB [S] |
   | `active_domains` | `[...Has Domain, ""]` |
   | `all_domains` | |
   | `letter_heads` | |
   | `home_folder` | |
   | `home_page` | `"desktop"` bila Page `desktop:home_page` tidak ada |
   | `lang_dict` | `{language_name: name}`, urut `creation` |
   | `success_action` | `SELECT *` |
   | `email_accounts`, `all_accounts` | `[]` dan `""` bila tidak ada User Email |
   | `frequently_visited_links` | |
   | `link_preview_doctypes` | |
   | `link_title_doctypes` | |
   | `translated_doctypes` | |
   | `doctype_ptype_map` | |
   | `web_form_request_forms` | Web Form `published=1`, `key_required=1`, `allow_edit=1` |
   | `setup_wizard_completed_apps` | |
   | `custom_icons` | |
   | `notification_unread_count` | |
   | `notes` | Query `_get_unseen_notes` (`note.py:100-119`): Note dengan `notify_on_login=1`, `expire_notification_on > now()`, dan user belum ada di `Note Seen By`, kolom `name, title, content, notify_on_every_login`. Upstream mengisinya ke Redis saat login (hook `on_login`, `hooks.py:125`). Karat menghitungnya saat boot. Fixture: `tabNote` kosong → `[]` |

5. **Doc lewat loader doc** (sama dengan `getdoc`):
   - `navbar_settings`: Single, + child `settings_dropdown` dan `help_dropdown`. Perhatikan
     `idx: "0"` string (§6 J7).
   - `notification_settings`: doc `Notification Settings/<user>` + 2 child table kosong.
   - `docs`: `:Print Settings` (singles dict string), `get_meta_bundle("Page")` dari loader meta M1
     ([`meta.md`](meta.md)), Country default, dan `:Currency` aktif (§2.8). Bila loader meta belum
     bisa memuat `Page` saat boot pertama kali diintegrasikan, pakai S-BOOT-17.
6. **Config dan build** (karat-core config, FR-SITE-1):
   - `max_file_size`: `SS.max_file_size*1MiB` atau `conf` atau 25 MiB.
   - `file_chunk_size`.
   - `developer_mode`, `socketio_port`, `socketio_backend`, `file_watcher_port`: **hanya bila key ada
     di config**, dengan nilai dan tipe apa adanya.
   - `disable_async`: `conf.disable_async`, `null` bila tidak ada.
   - `error_report_email`: `null`.
   - `subscription_conf`: `null`.
   - `is_v2_site`: `false`.
   - `cloud_settings`: `{"enabled": false}`.
   - `is_fc_site`: `false` (bool).
   - `assets_json`: `assets.json` digabung `assets-rtl.json` dari salinan aset yang **dilayani Karat
     sendiri**. Bila tidak cocok, `frappe.require` memuat path tanpa hash dan menghasilkan 404 [E]
     (`empty:assets_json`).
   - `ui_islands`: diturunkan dari key `assets_json` yang berakhiran sufiks island, difilter app
     terpasang, lalu diurutkan.
   - `desktop_icon_urls`: listing `public/icons/desktop_icons/{subtle,solid}/*.svg` per app dari
     salinan aset. Urutan `os.listdir` tidak dijamin, jadi bandingkan sebagai himpunan.
   - `read_only`: `false`.
7. **Manifest app dan hooks** (konstanta port hooks, bukan stub):
   - `versions`: `{"frappe": "16.63.1", "karat_fixtures": "0.0.1"}`.
   - `calendars`: `["Event"]`.
   - `treeviews`: `[]`.
   - `has_awesomebar_search`: `false`.
   - `additional_filters_config`: `{}`.
   - `flow_supported_file_types`: 24 ekstensi, terurut.
   - `telemetry_provider`: `[]`.
   - `apps_data`: `{"apps": [], "is_desk_apps": 1, "default_path": ""}`.
   - `app_logo_url`: `"/assets/frappe/images/frappe-framework-logo.svg"` (hook `app_logo_url`
     frappe, karena Website/Navbar Settings `app_logo` kosong).
8. **Flag yang false untuk fixture** (dihitung, bukan dikonstankan):
   - `flow_enabled`: tidak ada Flow Provider/Model aktif dan tidak ada key di conf.
   - `show_gravatar_deletion_prompt`: tidak ada URL gravatar.
   - `show_new_navigation_prompt`: `desktop_page` ≠ "Desktop Icons".

   Pengecualian: `has_app_updates` dikirim `false` tetap (S-BOOT-18). Sumbernya set Redis
   `changelog-update-user-set` yang diisi job update-check, dan job itu tidak ada di Karat.
9. **Varian boot**: kirim bentuk **boot segar**. `change_log` ada, `from_cache` tidak ada, `user.recent`
   tidak ada. Nilai `change_log`: `[]` bila `User.last_known_versions` memuat versi yang sama dengan
   `versions` (benar untuk fixture [O]). Bila berbeda, M1 tetap mengirim `[]`, menulis log `WARN`, dan
   tidak menulis `last_known_versions` (S-BOOT-19).

Juga wajib, walaupun di luar objek boot: `frappe.csrf_token` dari sesi (lihat [`www.md`](www.md) §5.1
dan [`auth.md`](auth.md)), dan `window._version_number`.

### 5.2 Boleh stub (snapshot rekaman oracle)

Bentuk stub untuk S-BOOT-01 sampai S-BOOT-16: **nilai JSON persis** dari boot segar oracle untuk
Administrator, direkam dalam satu file (usulan: `fixtures/boot/administrator.json`, dibuat oleh skrip
yang sama yang membuat `fixtures/snapshot.sql.gz`, §7). Karat menyisipkannya apa adanya.

Guard wajib: stub hanya dipakai bila `user == "Administrator"`, site = site fixture, dan meta rekaman
cocok:

- `versions` sama,
- `lang == "en"`,
- `sysdefaults.time_zone == "Asia/Jakarta"`,
- `Print Settings.print_style == "Redesign"`,
- hash `tabDocType.name`+`module` dan `tabSidebar`/`tabWorkspace`/`tabDock` `modified` sama dengan saat
  rekam.

Bila guard gagal, kembalikan error 500 dengan pesan jelas. Jangan diam-diam mengirim nilai yang menyimpang.

| ID | Key | Kenapa aman untuk slice | Dihapus di |
| --- | --- | --- | --- |
| S-BOOT-01 | `page_info` | Berasal dari `tabPage`/`Has Role`/`Custom Role`. Administrator memegang semua role, jadi isinya semua Page (15). Tidak berubah selama slice. `{}` juga lulus [E], tetapi berbeda dari oracle | M4 (FR-DESK-6) |
| S-BOOT-02 | `allowed_reports` | Sama, 9 Report. Hanya dibaca menu view list dan pencarian | M4 |
| S-BOOT-03 | `workspaces` | `{pages[9], has_access, has_create_access}`. `content` adalah JSON blok editor. Slice tidak membuka workspace | M4 (FR-DESK-6) |
| S-BOOT-04 | `dashboards` | `[]` di oracle | M4 |
| S-BOOT-05 | `app_rail_host` | `{}` di oracle | M4 (FR-DESK-6) |
| S-BOOT-06 | `dock` | Satu rail `frappe` (14 baris, `Build` sampai `System`). Hanya dibaca sidebar/dock | M4 (FR-DESK-6) |
| S-BOOT-07 | `module_sidebars` | 15 shell. `Karat Fixtures` dihitung dari DocType modul. Absen → error form [E]. Kosong lulus, tetapi sidebar kosong | M4 (FR-DESK-6) |
| S-BOOT-08 | `entity_module` | `{}` di oracle (tidak ada item `is_default_module`) | M4 |
| S-BOOT-09 | `canonical_shell` | **Menentukan URL form** (`/desk/karat-fixtures/kt-simple/<name>`) [E]. Isinya hanya bergantung pada daftar DocType/Report/Page/Dashboard dan modul, yang tetap selama slice | M4 (FR-DESK-6) |
| S-BOOT-10 | `home_shell` | `"Build"` | M4 |
| S-BOOT-11 | `app_data` | 2 entri: `frappe` (`on_apps_screen: true`, `sequence_id` 1000, `app_route` `/desk/build`, `dock` 14 baris) dan `karat_fixtures` (`on_apps_screen: false`, `sequence_id` 100, `app_route` `""`, `app_logo_url: null`, `dock: []`). Absen → error form [E] | M4 (FR-DESK-6) |
| S-BOOT-12 | `studio_apps` | `[]` | M4 |
| S-BOOT-13 | `code_only_module_heirs` | `{"Core": [...], "Custom": ["Build"], "Desk": ["Build"]}`, berasal dari Sidebar/Dock app frappe yang tetap | M4 |
| S-BOOT-14 | `__messages` | 43 nama negara versi CLDR (babel) untuk `en`. Tidak ada terjemahan app untuk `en`. Guard `lang == "en"` | M7 (SPEC: terjemahan ditunda sampai M7) |
| S-BOOT-15 | `timezone_info` | Potongan data `utils/momentjs.py` untuk `Asia/Jakarta`. Guard zona waktu. Absen lulus [E] | M2 (port tabel momentjs, kelas A) |
| S-BOOT-16 | `print_css` | CSS `Redesign` (5.4 KB) dari `get_print_style(for_legacy=True)`. Guard `print_style`. Absen lulus [E] | M6 (FR-DESK-13) |
| S-BOOT-17 | `docs[1..2]` (meta `Page` + `Has Role`) | Cadangan bila loader meta belum bisa memuat `Page`. `docs: []` lulus [E], tetapi `locals` berbeda dari oracle | M2 |
| S-BOOT-18 | `has_app_updates` | `false`. Sumber oracle adalah set Redis `changelog-update-user-set` yang diisi job update-check. Karat tidak punya job itu | M5 (FR-JOB) |
| S-BOOT-19 | `change_log` | `[]` + `WARN` bila `last_known_versions` ≠ `versions` | M5 |

Usulan baris untuk `docs/stubs.md` (ditambahkan saat implementasi, bukan oleh catatan ini):

```markdown
| `/desk` boot: `page_info`, `allowed_reports`, `workspaces`, `dashboards`, `app_rail_host`, `dock`, `module_sidebars`, `entity_module`, `canonical_shell`, `home_shell`, `app_data`, `studio_apps`, `code_only_module_heirs` (S-BOOT-01..13) | Nilai persis dari `fixtures/boot/administrator.json` (rekaman boot segar oracle). Hanya untuk Administrator dan site fixture, dengan guard hash DocType/Sidebar/Workspace/Dock. Selain itu 500 | M1 | M4 |
| `/desk` boot: `__messages` (S-BOOT-14) | Rekaman `en`, guard `lang == "en"` | M1 | M7 |
| `/desk` boot: `timezone_info` (S-BOOT-15) | Rekaman `Asia/Jakarta`, guard zona waktu | M1 | M2 |
| `/desk` boot: `print_css` (S-BOOT-16) | Rekaman `Redesign`, guard `print_style` | M1 | M6 |
| `/desk` boot: `docs` meta `Page` + `Has Role` (S-BOOT-17, hanya bila loader meta belum siap) | Rekaman dua entri meta dari oracle, guard `modified` DocType Page/Has Role | M1 | M2 |
| `/desk` boot: `has_app_updates` (S-BOOT-18), `change_log` (S-BOOT-19) | `false` / `[]` (+WARN bila versi berbeda) | M1 | M5 |
```

### 5.3 Hasil eksperimen yang menentukan rekomendasi [E]

Satu key dihapus atau dikosongkan per varian, Desk asli oracle, alur desk → list → form baru → form
`kt-simple-seed-1` (+ save untuk 10 varian). Baseline: 0 error.

Key tingkat atas yang **absen** dan memicu error (18):

| Key | Error pertama | Langkah yang gagal |
| --- | --- | --- |
| `user` | `Cannot read properties of undefined (reading 'name')` | semua |
| `sysdefaults` | `... (reading 'date_format')` (`set_globals`) | semua |
| `workspaces` | `... (reading 'pages')` (`setup_workspaces`) | semua |
| `docs` | `... (reading 'docs')` (`frappe.model.sync`) | semua |
| `page_info` | `Cannot convert undefined or null to object` (`sync_pages`) | semua |
| `navbar_settings` | `... (reading 'announcement_widget')` (Toolbar) | semua |
| `desk_settings` | `... (reading 'notifications')` (Toolbar) | semua |
| `assets_json` | `... (reading 'file_uploader.bundle.js')`, `Class extends value undefined` | start |
| `notes` | `... (reading 'length')` (`show_notes`), lalu sidebar rusak | list, form |
| `single_types` | `... (reading 'indexOf')` (`model.is_single`) | list, form |
| `module_sidebars` | `... (reading 'Build')` (`Sidebar.get_sidebar_app`) | form |
| `app_data` | `... (reading 'find')` (`Sidebar.get_sidebar_app`) | form |
| `time_zone` | `... (reading 'system')` (`datetime.str_to_user`, timeline) | form lama, save |
| `user_info` | `Cannot convert undefined or null to object` (`sync_docinfo`) | form lama |
| `web_form_request_forms` | `... (reading 'KT Simple')` (`toolbar.js:425`) | form lama |
| `success_action` | `... (reading 'find')` (`SuccessAction.load_setting`) | setelah save |
| `sitename` | `Error connecting to socket.io: Invalid namespace` | tidak ada (hanya console) |
| `home_page` | `Cannot set properties of null (setting 'label')` | tidak ada (hanya pageerror) |

Sub-key `user` yang absen dan memicu error (8): `can_read` (`not iterable`, semua langkah), `can_create`,
`can_write`, `can_delete`, `can_print`, `can_cancel` (`indexOf` di `frappe.model.can_*`), `roles`
(`frappe.user_roles` undefined, lalu sidebar rusak), dan `defaults` (`currency_precision`).

Nilai kosong yang memicu masalah:

- `sysdefaults: {}` → `.replace` pada `date_format`.
- `time_zone: {}` → `.format`.
- `user: {}`.
- `assets_json: {}` → 404 + `Refused to execute script ... MIME type ('text/html')`.
- `user.can_read: []` → route `kt-simple` tidak dikenal, lalu 404 dan list tidak tampil.
- `user.roles: []` → form baru tidak tampil, **tanpa** error console. Kegagalan senyap.

Varian khusus:

- `canonical_shell` tanpa `KT Simple`, atau absen → semua langkah dan save lulus, tetapi URL menjadi
  `/desk/kt-simple/<name>`.
- `module_sidebars` tanpa `Karat Fixtures` → URL tetap `/desk/karat-fixtures/...`. Prefix shell
  berasal dari `canonical_shell`.
- `sysdefaults.setup_complete = false` → `/desk/setup-wizard/0`, dan list/form tidak tampil.
  `setup_complete = "0"` (string) lulus, karena string non-kosong truthy di JS.
- `sitename = "karat.localhost"` → `Invalid namespace`.
- `metadata_version` acak → lulus.
- `workspaces = {"pages": []}` → lulus.
- Semua 17 key kompleks dikosongkan sekaligus → lulus, URL tanpa prefix shell.

Absen tanpa efek pada alur slice: 72 key tingkat atas lain dan 31 sub-key `user`, termasuk `lang`,
`__messages`, `timezone_info`, `print_css`, `module_app`, `developer_mode`, `metadata_version`, `server_date`, `socketio_port`,
`read_only`, `canonical_shell`, `dock`, `home_shell`, `entity_module`, `allowed_reports`, dan
`notification_settings` (lihat kolom di §2.5). "Lulus" di sini hanya berarti tidak ada error pada
alur slice. Key-key ini tetap dikirim nyata atau sebagai stub, karena bentuknya harus sama dengan
oracle.

### 5.4 Normalisasi difftest boot

Untuk skenario difftest yang membandingkan boot oracle dan Karat:

1. Ekstrak JSON antara `frappe.boot = ` dan `;\n\t\t\tfrappe._messages`.
2. Buang `from_cache`, `change_log`, dan `user.recent` (varian cache, §2.3).
3. Ganti `metadata_version` dengan placeholder (nilai acak per instans).
4. Bandingkan sebagai himpunan: semua list di `user` yang berasal dari `set()`, `single_types`,
   `desktop_icon_urls.*.*`, dan list lain yang urutannya dari `ORDER BY creation` tanpa tie-break.
5. `server_date` dan `telemetry_site_age` harus sama bila kedua sisi dijalankan di hari yang sama.
   Sebaliknya, ganti dengan placeholder.
6. Jangan menormalisasi tipe. `int` vs `bool` vs `string` adalah bagian kontrak.

## 6. Jebakan dan kasus tepi

- **J1. `/desk` bisa 500 di oracle saat login Administrator lain berjalan bersamaan [O].**
  - Penyebab: `GET /desk` pertama untuk sesi baru membuat CSRF, lalu `Session.update(force=True)` →
    `update_user_metadata` → `UPDATE tabUser SET last_active…`. Login lain mengubah baris yang sama, dan
    MariaDB membalas `1020 Record has changed since last read in table 'tabUser'`. Rollback ke
    savepoint ikut gagal, sehingga hasilnya 500 (traceback `desk.py:65` → `sessions.py:245` → `:483` →
    `:523`).
  - Reproduksi: 25 `GET /desk` sambil 15 login paralel menghasilkan 1×500 pada request pertama.
  - Akibat: e2e/difftest oracle untuk Administrator harus serial, dan sesi Administrator tidak boleh
    dibagi dengan agen lain.
  - Karat tidak perlu meniru race ini.
  - Terkait: login paralel juga bisa 500, dan `simultaneous_sessions = 2` membuat login ketiga menghapus
    sesi lama.
- **J2. Dua sumber "setup_complete".** `sysdefaults.setup_complete` dan `setup_complete` tingkat atas
  bertipe bool `true` dari `tabInstalled Application`. `user.defaults.setup_complete` bertipe string
  `"0"` dari `tabDefaultValue` yang basi. Jangan menyalin satu ke yang lain. `false` di `sysdefaults`
  mengirim Desk ke setup wizard [E].
- **J3. Cache boot upstream.**
  - Oracle meng-cache `get_bootinfo` per user, sehingga `server_date` dan nilai lain bisa basi (§2.3).
  - Karat M1 menghitung ulang setiap request. Perbedaan hanya terlihat bila cache oracle basi.
    Ini bukan deviasi kontrak, tetapi catat di `docs/deviations.md` bila difftest menemukannya.
  - Jangan meniru `from_cache` (§5.1 butir 9).
- **J4. `sitename` = namespace Socket.IO.**
  - Klien connect ke `location.origin + "/" + sitename` (`window.dev_server = 0`). Saat Karat diuji
    di `http://127.0.0.1:8021`, Host-nya `127.0.0.1:8021`, tetapi `sitename` harus nama site hasil
    resolusi (`oracle.localhost`, via `default_site`).
  - Stub `/socket.io` harus menerima CONNECT `40/<sitename>,` dan menjawab connect sukses, bukan
    error namespace. Kalau tidak, console mencatat `Error connecting to socket.io: Invalid namespace`
    [E] dan acceptance gagal.
  - `socketio_port` di boot tidak dipakai selama `dev_server = 0`.
- **J5. `can_read` adalah tabel rute.**
  - `router.setup()` hanya membuat rute slug untuk doctype di `user.can_read` (+`doctype_layouts`).
  - Bila `KT Simple` hilang, `/desk/kt-simple` menjadi 404 Page Not Found tanpa pesan yang jelas [E].
  - `can_read` sudah mencakup `can_write`, `can_create`, dan `in_create` (§2.6), tetapi **tidak**
    mencakup doctype read-only. Doctype read-only masuk `all_read` saja.
- **J6. `user.roles = []` gagal senyap**: form baru tidak tampil, dan tidak ada error di console [E].
  Acceptance yang hanya memeriksa console tidak akan menangkapnya. Untuk Administrator, roles = semua
  `tabRole`, bukan `Has Role`.
- **J7. Tipe campuran.**
  - Singles lewat `get_singles_dict` semuanya string (`Print Settings`).
  - Singles lewat doc/`client_cache` bertipe sesuai fieldtype, kecuali `idx` yang string `"0"`
    (`navbar_settings`).
  - Check lewat `get_value`/`get_single_value` int (`enable_address_autocompletion: 0`).
  - `has_awesomebar_search`, `sms_gateway_enabled`, `is_fc_site`, `is_v2_site`, `read_only`,
    `flow_enabled`, `has_app_updates`, dan `show_*_prompt` bool.
  - `apps_data.is_desk_apps` int 1. `from_cache` int 1. `developer_mode` int (tipe dari config).
  - Boot halaman web (`/login`) memakai tipe yang **berbeda** untuk key bernama sama: `is_fc_site` int,
    `sysdefaults.float_precision` int, `currency_precision` null (lihat [`www.md`](www.md) §2.11). Jangan
    memakai satu struct untuk keduanya.
- **J8. `null` vs absen vs `""`.**
  - Kolom DB NULL menjadi `null` (`email_signature`, `language`, `last_name`, `user_image`).
  - Key bersyarat absen (§2.2).
  - `DefaultValue` `""` tetap `""` (`currency_precision`).
  - `DefaultValue` NULL dibuang dari `sysdefaults`.
  - `all_accounts` `""` (string kosong, bukan `null`) bila tidak ada akun.
  - `disable_async`, `error_report_email`, dan `subscription_conf` `null` (bukan absen).
- **J9. `active_domains` selalu diakhiri `""`**, jadi oracle mengirim `[""]` dan bukan `[]`
  (`domain_settings.py:88`).
- **J10. `home_page = "desktop"` lewat jalur exception.** Default `desktop:home_page = "workspace"`
  tidak ada sebagai Page, sehingga `DoesNotExistError` ditelan (`clear_last_message`) dan hasilnya
  `"desktop"`. Pastikan pencarian Page gagal tanpa menambah pesan ke `_server_messages`.
- **J11. `notification_settings` menulis saat GET.** Bila doc belum ada, upstream membuatnya dan
  menandai commit (`boot.py:546-552`). Untuk Administrator di fixture, doc sudah ada. Karat M1: bila
  tidak ada, kembalikan error yang jelas. Pembuatan otomatis menunggu jalur insert (M3).
- **J12. `currency` sistem IDR tidak aktif**, jadi tidak ada `:Currency IDR` di `docs`. Format
  Currency di form KT Simple memakai `sysdefaults.number_format` (`#.###,##`). Jangan "memperbaiki"
  dengan menambahkan IDR.
- **J13. Urutan list tidak stabil** (`set()` Python, `os.listdir`, `ORDER BY creation` dengan nilai
  `creation` kembar dari install). Desk memakai `includes`/`indexOf`, jadi aman. Difftest membandingkan
  sebagai himpunan.
- **J14. Tidak ada escape `</script>`.** `orjson` tidak meng-escape `<` atau `/`. Boot yang memuat
  string `</script>` (mis. `workspaces.content` atau `print_css`) akan memotong tag script. Di fixture
  tidak ada [O]. Karat harus memilih: tiru byte-identik (risiko XSS sama seperti upstream), atau escape
  `</` menjadi `<\/` (setara JSON, berbeda byte). Keputusan ini sudah dicatat di [`www.md`](www.md)
  (tiru upstream).
- **J15. `server_date` dan `telemetry_site_age` bergantung zona waktu sistem**, bukan UTC. Oracle di
  `Asia/Jakarta` (UTC+7). Antara 17:00 dan 24:00 UTC tanggalnya sudah berganti.
- **J16. `assets_json` harus berasal dari salinan aset yang dilayani.** Bila Karat memakai salinan aset
  dari build berbeda, hash bundle tidak cocok. Hasilnya `frappe.require` → 404 + `MIME type
  ('text/html')` [E]. `window._version_number` juga dari mtime file yang sama ([`www.md`](www.md) §2.9).
- **J17. `module_sidebars["Karat Fixtures"].computed` bernilai `0`**, walaupun baris itu dihitung dari
  DocType modul. `computed=1` hanya diset untuk dokumen `Sidebar` yang item-nya kosong
  (`sidebar.py:1966-1990`). Snapshot meniru nilai ini apa adanya.
- **J18. Key yang dibaca JS tetapi tidak pernah dikirim** (`website_tracking_enabled`, `app_name_style`,
  `user.can_share`) jangan ditambahkan. Key yang diisi klien sendiri (`allowed_workspaces`,
  `allowed_pages`, `session_defaults`, `user.last_selected_values`) juga jangan dikirim (§2.9).
- **J19. `frappe.boot.user.all_reports` dihapus di v16**, dan klien memasang getter dengan
  `console.warn`. Jangan mengirim `all_reports` (oracle tidak mengirim). Jangan juga membacanya di kode
  e2e, karena `console.warn` bukan error, tetapi tetap muncul di log.

## 7. Usulan desain Rust

Selaras SPEC (crate `karat-desk` memiliki boot payload, `Ctx` eksplisit, `Value` dinamis, `thiserror`,
tanpa `unwrap`/`expect`/`unsafe`).

```rust
// karat-desk/src/boot/mod.rs
use indexmap::IndexMap;
use serde_json::Value as Json;

#[derive(Debug, thiserror::Error)]
pub enum BootError {
    #[error(transparent)]
    Db(#[from] karat_db::DbError),
    #[error(transparent)]
    Meta(#[from] karat_meta::MetaError),
    #[error("boot snapshot tidak cocok dengan site: {0}")]
    SnapshotGuard(String),          // stub S-BOOT-* dipakai di luar kondisi rekaman
    #[error("asset manifest tidak terbaca: {0}")]
    Assets(String),
    #[error("dokumen wajib tidak ada: {doctype} {name}")]
    MissingDoc { doctype: String, name: String }, // mis. Notification Settings (J11)
}

/// Objek boot berurutan. IndexMap menjaga urutan key seperti upstream (§2.2), supaya diff mudah dibaca.
#[derive(Default)]
pub struct Boot(IndexMap<String, Json>);

impl Boot {
    fn put(&mut self, key: &str, value: Json) {
        self.0.insert(key.to_owned(), value);
    }
}

/// Data per proses yang tidak berubah antar request.
pub struct BootStatic {
    pub assets: AssetsManifest,          // assets.json + assets-rtl.json + mtime (build_version)
    pub hooks: AppHooksSnapshot,         // calendars, treeviews, filters_config, apps screen, versions
    pub momentjs: TimezoneTable,         // M2; di M1 hanya dipakai lewat snapshot
    pub snapshot: Option<BootSnapshot>,  // fixtures/boot/administrator.json + guard (S-BOOT-01..17)
}

pub async fn build_boot(ctx: &mut Ctx, st: &BootStatic) -> Result<Boot, BootError> {
    let mut b = Boot::default();
    b.put("user", user::load(ctx).await?);          // §2.6, termasuk 17 list dari perm::boot_lists
    b.put("sitename", Json::from(ctx.site.name.clone()));
    b.put("sysdefaults", defaults::sysdefaults(ctx).await?); // §2.7 + setup_complete bool
    // … urutan persis §2.2; tiap key satu fungsi kecil yang mengembalikan Json …
    Ok(b)
}
```

Keputusan desain:

1. **Satu fungsi per key, urutan eksplisit.** Daftar key ditulis sebagai urutan pemanggilan di
   `build_boot`, mengikuti `boot.py:44-153` lalu `sessions.py:193-225`. Ini memudahkan audit terhadap
   tabel §2.5. Key bersyarat memakai `if let Some(v) = …` agar **absen**, bukan `null` (§2.2, J8).
2. **Tipe JSON eksplisit di tepi.** Fungsi key mengembalikan `serde_json::Value` yang dibangun dengan
   tipe upstream (`Json::from(0i64)` untuk Check, `Json::Bool` untuk flag, `Json::String` untuk singles
   dict). Konversi `karat_core::Value` → JSON memakai serializer yang sama dengan `getdoc`
   ([`meta.md`](meta.md) §5.1), termasuk `str(datetime)` (mikrodetik dibuang bila 0).
3. **`perm::boot_lists(ctx, user) -> BootPermLists`** di `karat-perm`, dipanggil dari `karat-desk`. Ini
   port `build_permissions` (§2.6). Input: query 4–12 di §4, sekali per request. Output: 17
   `Vec<String>` yang di-dedup dengan `IndexSet`. Urutan bebas (J13). Fungsi ini dipakai lagi di M2
   untuk FR-PERM jalur baca. Unit test: kasus Administrator (217/188/135/…) dari snapshot DB fixture,
   plus satu user `KT User`.
4. **Defaults** di `karat-core` atau `karat-db`: `get_defaults_for(parent)` dengan aturan listify dan
   skip-NULL, cache per proses yang diinvalidasi saat DefaultValue ditulis (M5). M1 cukup tanpa cache.
5. **Snapshot stub** (`BootSnapshot`):
   - Dimuat saat `karat serve` start dari path config, bukan `include_str!`, supaya bisa direkam ulang
     tanpa rebuild.
   - Guard (§5.2) dihitung sekali per request dengan query ringan. Hash diambil dari
     `SELECT name, module FROM tabDocType` + `modified` Sidebar/Workspace/Dock, lalu di-cache per
     proses dengan TTL pendek. *Implementasi (temuan review DOC-2, BOOT-1):* fingerprint
     `data/boot-guard.sql` dihitung ulang setiap boot tanpa cache (cache seumur proses sempat dipakai dan
     menyimpan hasil lolos maupun gagal sampai restart).
   - Gagal guard → `BootError::SnapshotGuard` → 500 dengan halaman error ala `SessionBootFailed`.
   - Setiap key snapshot ditandai `StubId("S-BOOT-07")` di kode. Satu test memastikan daftar stub di
     kode sama dengan `docs/stubs.md`. (Realisasi: `snapshot::STUB_KEYS` dengan komentar `// STUB S-BOOT-NN` per
     key; test sinkron registri umum `crates/karat-cli/tests/stub_registry.rs`, temuan review RULE-DOC-7.)
6. **Rekam snapshot**: skrip `scripts/record-boot.sh` (usulan) login ke oracle, `GET /desk` segar
   (login → GET pertama), ekstrak JSON (§5.4 langkah 1), lalu simpan hanya key S-BOOT ke
   `fixtures/boot/administrator.json` beserta metadata guard. Jalankan bersama pembuatan
   `snapshot.sql.gz`.
7. **Render**: boot diserialisasi `serde_json::to_string` (kompak, UTF-8 mentah, tanpa escape `/`),
   setara orjson untuk tipe yang dipakai. Float `0.0` tetap `0.0`
   (`smallest_currency_fraction_value`). Disisipkan ke template `desk.html` lewat minijinja dengan
   filter `safe` ([`www.md`](www.md) §5.4).
8. **Commit**: boot M1 tidak menulis apa pun (J11 → error, `change_log` tidak menulis). Yang menulis di
   `GET /desk` hanya pembuatan CSRF di sesi, milik `karat-auth`.
9. **Tes**:
   - Unit: `defaults` (listify, skip NULL, `""`), `boot_lists`, `server_date` dengan zona waktu, dan
     `active_domains` (`[""]`).
   - Difftest `scenarios/desk/boot_admin`: normalisasi §5.4, bandingkan Karat dengan oracle.
   - e2e M1 menangkap kegagalan perilaku (J5, J6).

## Lampiran A. Metode eksperimen [E]

- Playwright 1.65.1 dari `e2e/node_modules`, Chromium headless dengan
  `--disable-features=LocalNetworkAccessChecks,…`. Tanpa flag ini, `route.fulfill` membuat Chromium
  memblokir WebSocket ke `oracle.localhost`, yang menghasilkan 4 error palsu di baseline.
- Per varian: context baru → `POST /api/method/login` (login diserialkan, J1) → `page.route` mencegat
  dokumen `/desk` dan `/desk/*` → `route.fetch()` → JSON boot diganti (hapus key, set kosong, atau set
  nilai khusus) → `route.fulfill`. Oracle tidak diubah.
- Langkah:
  1. `desk`: `/desk`, tunggu `frappe.app` dan splash hilang, +1.5 s.
  2. `list`: `/desk/kt-simple`, tunggu `.list-row-container, .no-result`.
  3. `new`: `/desk/kt-simple/new`, tunggu input `title`.
  4. `doc`: `/desk/kt-simple/kt-simple-seed-1`, `title == "Alpha"`.
  5. `save` (10 varian): form baru, judul `research-boot-<varian>-<ts>`, `qty` 3, Ctrl+S, tunggu URL
     `/kt-simple/<name>`, reload, `qty` 5, Ctrl+S.

  Gagal = timeout 8 s pada langkah itu, atau ada pesan console bertipe `error` atau `pageerror` (sama
  dengan `e2e/tests/helpers.ts:watchErrors`).
- Varian: 129 absen, 80 kosong, 9 khusus, 10 save. Varian yang terkena 500 `/desk` dari J1 (bukan
  akibat boot) diulang serial. Hasil ulang dipakai: `absent:user_info`, `absent:user.can_import`,
  `absent:user`, `custom:can_read-minus-KT-Simple`, `empty:user.all_read`, `empty:user.roles`.
- Efek samping di oracle:
  - 10 dokumen `KT Simple` berjudul `research-boot-*`.
  - Sesi login baru, dan `tabUser.last_active` Administrator berubah.
  - Data biasa Desk dari navigasi (`__UserSettings` list KT Simple).

  Tidak ada perubahan config atau penghapusan data.
- Skrip dan data mentah di scratchpad sesi:
  - `/tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/m1-boot/tools/bootexp.cjs` (runner),
  - `/tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/m1-boot/exp/` (varian `v-*.json`, hasil `r-*.json`, ringkasan `labels.json`).

  Ini bukan artefak repo. Bila dibutuhkan sebagai alat permanen, port ke `e2e/` sebagai tugas
  terpisah.

## Lampiran B. Rekaman boot

- Boot segar (90 key) dan boot dari cache (90 key) diambil 2026-12-07 03:48 UTC:
  - `/tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/m1-boot/boot.json`
  - `/tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/m1-boot/boot2.json`

  Keduanya tidak memuat sid atau CSRF. Boot tidak berisi rahasia.
- Rekaman permanen untuk stub dibuat ulang oleh skrip implementasi (§7 butir 6), bukan disalin dari
  scratchpad.
- Daftar 85 query `get_bootinfo` (cache hangat): `/tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/m1-boot/queries-warm.txt`.

## Lampiran C. Koreksi dan hasil implementasi (tahap S5, 7 Des 2026)

Implementasi: `crates/karat-desk/src/boot/` (antarmuka di [interfaces.md](interfaces.md) "Boot Desk"), dipanggil
`www::desk::session_boot`.

- Hasil: `GET /desk`, `/desk/kt-simple`, dan form baru untuk Administrator memberi boot yang identik dengan oracle
  setelah normalisasi §5.4, termasuk urutan key, tipe nilai, dan panjang JSON (162.730 byte untuk kedua sisi
  pada boot pertama); selisih hanya urutan 15 list dari `set()` Python. HTML di luar boot identik kecuali Flow
  launcher (DEV-9). Sekitar 84 query per `/desk` (build debug, ~110 ms).
- Penomoran stub final di `docs/stubs.md`: S-BOOT-01..16 rekaman ber-guard (§5.2), S-BOOT-18 `has_app_updates`,
  S-BOOT-19..26 untuk cabang lain. S-BOOT-17 (cadangan meta `Page`) tidak dipakai: `karat_meta::get_meta_bundle`
  memberi meta `Page` + `Has Role` nyata.
- Guard (§5.2, §7 butir 5) dihitung sebagai sha256 keluaran `crates/karat-desk/data/boot-guard.sql` (teks seperti
  `mariadb -N -B -r`), bukan TTL; hasilnya di-cache per site per proses. Gagal guard menjawab D-4 (501), bukan
  500, sesuai D-4. Rekaman ada di `crates/karat-desk/data/boot-administrator.json` (di-include saat kompilasi,
  bukan dibaca dari config), dibuat `scripts/record-boot.sh` dari boot segar oracle; sidik jari DB oracle hidup
  sama dengan `fixtures/snapshot.sql.gz` saat direkam.
- §5.1 butir 9 dikoreksi oleh gaps C6: cabang `last_known_versions` NULL nyata (`py_json_dumps(get_versions())`,
  ter-commit oleh pembuatan CSRF). Versi yang berbeda dijawab D-4 (S-BOOT-19), bukan `[]` + WARN.
- `get_versions.branch` selalu `""`: oracle menjalankan `git -C ../apps/<app>` yang gagal (tanpa `.git`); Karat
  tidak menjalankan git karena `var/apps` berada di dalam repo Karat (git akan menjawab cabang repo Karat).
- J11 (Notification Settings belum ada) dan cabang kondisional lain dijawab D-4 (S-BOOT-22), bukan error 500.
- `notes` dihitung saat boot dari query `_get_unseen_notes` (S-BOOT-23); `metadata_version` dibuat sekali per site
  per proses (S-BOOT-24, D-1).
- Config: boot mengirim `developer_mode` dan `socketio_port` hanya bila ada di `frappe.conf`; oracle punya
  keduanya (`site_config.json` dan `common_site_config.json`), jadi `scripts/karat-env.sh` kini menulis nilai yang
  sama untuk site Karat.
- `sysdefaults` adalah `get_defaults()` user sesi (berisi `user` dan `owner` di akhir), dengan `setup_complete`
  bool di posisi key `DefaultValue` semula; `user.defaults` dari panggilan terpisah tetap `"0"` (J2).
- Urutan default `frappe.get_all` mengikuti `database/utils.py:get_doctype_sort_info` (`creation DESC` untuk
  `CORE_DOCTYPES`, selain itu `sort_field`/`sort_order` meta, mode compat). `order_by="creation"` eksplisit di
  `get_all` adalah ASC (compat), sedangkan `frappe.qb ... .orderby("creation")` juga ASC.
