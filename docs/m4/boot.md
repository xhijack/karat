# M4: boot, desktop, dan workspace (FR-DESK-1, FR-DESK-2, FR-DESK-6)

Catatan riset untuk perencanaan M4, ditulis 11 Desember 2026. Upstream: Frappe `v16.63.1` (`reference/frappe`); oracle
`oracle.localhost:8020` (fixture v3); Karat HEAD `2db826c` (instans pribadi DB `karat_m4r1`, port 18391, sudah
dibongkar). Path upstream relatif ke `reference/frappe/frappe/` kecuali disebut lain. Catatan M1 yang menjadi dasar:
[docs/m1/boot.md](../m1/boot.md) (90 key boot, eksperimen absen/kosong, normalisasi §5.4) dan
[docs/m1/misc-realtime.md](../m1/misc-realtime.md) (getpage). Dokumen ini tidak mengulang isi M1 kecuali yang berubah.

Label verifikasi:

- **[O]**: diamati di oracle hari ini (curl, Playwright, query MariaDB baca saja).
- **[K]**: diamati di Karat `2db826c` (instans pribadi).
- **[S]**: hanya dari membaca source, belum diamati.

## 0. Ringkasan

1. **Boot user terbatas Karat saat ini 501.** `GET /desk` sebagai `user_limited` dan `user_perm` dijawab 501
   `NotImplementedError: Karat M1: boot Desk untuk keadaan di luar rekaman stub S-BOOT (user ... (rekaman
   Administrator))` [K]. Penyebab tunggalnya guard rekaman S-BOOT-01..16 (`boot/snapshot.rs:check_guard`). Key boot
   lain sudah nyata untuk semua user, dan cabang S-BOOT-22 tidak terpicu untuk ketiga user uji pada data snapshot
   (Letter Head 0, Web Form `key_required` 0, Custom Icon 0, Notification Settings sudah ada) [K, O DB]. Acceptance
   M4 butir 1 terhalang di langkah pertama.
2. **Boot Administrator Karat sudah sama dengan oracle** setelah normalisasi difftest. Kunci dan urutannya sama (90
   key); beda hanya urutan list `set()`, `sitename`, urutan `os.listdir` `desktop_icon_urls`, dan `metadata_version`
   [O+K].
3. **Dari 15 key rekaman, hanya 6 yang berbeda antara Administrator dan `user_limited`** [O]: `page_info`,
   `allowed_reports`, `workspaces`, `module_sidebars`, `canonical_shell`, dan `app_data`. Sembilan lainnya sama untuk
   ketiga user di fixture ini: `dashboards`, `app_rail_host`, `dock`, `entity_module`, `home_shell`, `studio_apps`,
   `code_only_module_heirs`, `__messages`, `print_css`. Kesembilannya tetap dihitung per user oleh upstream (module
   visibility, permission dashboard), jadi sama di sini hanya karena fixture. Di fixture ini `user_perm` sama persis
   dengan `user_limited` untuk ke-13 key navigasi; bedanya hanya `user`, `sysdefaults`, `user_info`, dan
   `notification_settings`.
4. **Yang harus dihitung nyata agar acceptance 1 lulus**:
   - `DeskViews` (`page_info`, `allowed_reports`, `dashboards`);
   - `get_workspaces`;
   - resolusi sidebar v16 (`module_sidebars`: dokumen `Sidebar`, sidebar terhitung, aturan `Sidebar Item Type`,
     filter permission per item);
   - tangga `canonical_shell`/`home_shell`;
   - `dock`/`app_data`;
   - `frappe.desk.desktop.get_desktop_page` (sekarang 501 [K], jadi klik ikon "Framework" atau buka `/desk/build`
     memunculkan dialog error).

   Hook permission `Dashboard` (PQC) wajib di-port karena boot memanggil `frappe.get_list("Dashboard")` walau tabelnya
   kosong. `Dashboard Chart` dan `Number Card` (`has_permission`) juga wajib, karena `get_desktop_page` memeriksanya
   per widget untuk user non-Administrator.
5. **Rekaman S-BOOT-14 (`__messages`) dan S-BOOT-16 (`print_css`) boleh bertahan** (M7 dan M6), dengan syarat
   guard-nya dipersempit: tidak lagi bergantung pada user dan fingerprint 23 tabel. Kedua nilai itu sama untuk ketiga
   user [O].
6. **Temuan yang menentukan desain**, semuanya [O]:
   - FR-DESK-6 SPEC menyebut "Workspace Sidebar". Di v16.63.1 DocType itu arsip mati (0 baris; `validate` menolak
     baris baru). Sumber sidebar yang nyata adalah `Sidebar` + `Sidebar Item` + `Sidebar Item Type` + `Custom Sidebar`
     + `Dock`. Kandidat errata.
   - Bug upstream: sidebar terhitung untuk modul tanpa dokumen `Sidebar` (contoh `Karat Fixtures`) dikirim dengan
     `computed: 0`, bukan 1. Item terhitung membawa `null` untuk `child`/`collapsible`/`indent`/..., sedangkan item
     dokumen membawa `0`. Keduanya harus ditiru.
   - `get_desktop_page` tidak memeriksa `Workspace.is_permitted`. `user_limited` meminta workspace `Users` yang
     dibatasi role System Manager, lalu mendapat 200 dengan semua daftar widget kosong, bukan 403.
   - `GET /api/resource/Number Card` sebagai `user_limited` dijawab 500 `ProgrammingError` 1064. Penyebabnya PQC
     `Number Card` yang merender `report_name IN ()`.
   - `key` item sidebar yang tidak menaut ke mana pun (Section Break) adalah `sha1("<type>|<label>")[:10]`. Contoh:
     `7857d3fe30` = `Section Break|Customization`. Karat butuh SHA-1, dependency baru.
   - Di oracle sendiri, `/desk/users` dan `/desk/karat-fixtures` sebagai `user_limited` menghasilkan getpage 403 dan
     error console. E2E user terbatas tidak boleh menavigasi ke route itu, kecuali uji menuntut paritas error.
7. **Perkiraan**: sekitar 4.600–5.400 baris Rust produksi untuk inti FR-DESK-6. Widget data workspace (Number Card,
   Dashboard Chart) menambah sekitar 1.000 baris bila diputuskan masuk M4. Uji: sekitar 2.400 baris, 26–32 skenario
   difftest, 3 spec Playwright (bagian 8).

## 1. Sumber upstream yang dibaca

Server, perakitan boot dan navigasi:

| File | Fungsi (baris) |
| --- | --- |
| `boot.py` | `get_bootinfo` (40–153), `get_icon_style` (156), `get_letter_heads` (163), `get_boot_module_app` (186), `get_app_rail_host_map` (204), `load_desktop_data` (232–286), `get_app_data` (289–394), `get_app_modules` (397), `add_home_page` (457), `load_print_css` (490), `get_notification_settings` (539), `get_link_settings` (565), `get_module_sidebars` (673), `build_entity_module_map` (714), `get_desktop_icon_urls` (758) |
| `sessions.py` | `get` (157–227, cache `bootinfo`, overlay per request) |
| `www/desk.py` | `get_session_boot_failed_error` (20), `is_schema_out_of_date` (35), `get_context` (50–96) |
| `www/desk.html` | penyisipan boot (66–68) |
| `desk/desk_views.py` | `DeskViews.build_entities` (26), `add_to_boot` (35), properti malas `allowed_pages`/`allowed_reports`/`allowed_dashboards`/`restricted_doctypes`/`restricted_pages`/`can_read`/`allowed_workspaces` (45–83), `get_allowed_dashboards` (104–148), `_allowed_entity_cache` (151), `get_user_pages_or_reports` (167), `_build_user_pages_or_reports` (179–301) |
| `desk/desktop.py` | `handle_not_exist` (22), `Workspace.__init__` (35), `is_permitted` (67), `get_cached` (105), `get_onboarding_doc` (128), `build_workspace` (168), `_doctype_contains_a_record` (177), `_prepare_item` (189), `is_custom_block_permitted` (216), `get_links` (234), `get_charts` (273), `get_shortcuts` (287), `get_quick_lists` (315), `get_number_cards` (331), `get_custom_blocks` (346), `get_desktop_page` (365–395), `_overlay_customization_properties` (398), `get_shown_customization` (434), `get_workspaces` (440–534), `get_table_with_counts` (537), `get_custom_reports_and_doctypes` (545), `get_custom_doctype_list` (552), `get_custom_report_list` (571), `update_onboarding_step` (718), `get_installed_apps` (749) |
| `desk/utils.py` | `is_item_allowed` (36–80) |
| `desk/doctype/sidebar/sidebar.py` | `shell_slug` (108), `is_linked` (1036), `item_key` (1068), `unlinked_key` (1110), konstanta `MODULE_CONTENT_ENTITIES`/`COMPUTED_DOCTYPE_LIMIT`/`OVERFLOW_KEY`/`DEFAULT_HEADER_ICON`/`PRIVATE_HEADER_ICON` (1296–1317), `get_module_contents` (1320), `arrange_contents` (1351), `generate_items` (1374), `get_computed_bases` (1459), `copy_of` (1498), `build_computed_base` (1517), `own_page_icon` (1533), `SidebarContext.for_modules` (1583–1632), `ResolvedSidebar.as_boot_entry` (1674), `resolve_sidebar` (1698–1803), `resolve_private_sidebar` (1806), `get_navigable_modules` (1875), `get_sidebar_bases` (1914–1992), `module_of_shell` (1995), `get_sidebar_items` (2057), `get_module_workspaces` (2108), `get_private_workspaces` (2140), `filter_sidebar_items` (2184–2260), `attach_report` (2263), `allowed_added_item` (2297), `append_derived_items` (2317), `get_module_landing_route` (2346), `build_canonical_shells` (2418–2512), `home_shell` (2515), `app_of_module` (2548), `ShellIndex` (2554–2647), `routable_entities` (2650) |
| `desk/doctype/sidebar_item/sidebar_item.py` | `set_item_type`, `as_item_type_columns`, `item_type_columns`, `payload_columns`, `as_payload_row` |
| `desk/doctype/sidebar_item_type/visibility.py` | `ItemVisibility.visible`/`rule`/`decide`/`ask_the_type`, `sections_holding_something` |
| `desk/doctype/sidebar_item_type/sidebar_item_type.py` | `get_item_types`, `load_item_types` (cache `sidebar_item_types`) |
| `desk/doctype/custom_sidebar/address.py` | `get_layers_for` (359–392) |
| `desk/doctype/custom_sidebar/custom_sidebar.py` | `merge_layers` (341), `merged_arrangement` (346), `merged_for_viewer` (358), `without_hidden` (364), `has_permission` (1195), `get_permission_query_conditions` (1216) |
| `desk/doctype/custom_sidebar/arrangement.py`, `unseen.py`, `desk/layers.py` | `resolve_rows`, `resolve_for_viewer`, `apply_sidebar_layer`, `shape_added_item`; `reduce_for_viewer`; `resolve_layers` (52), `apply_layer` (103), `anchor_layer`, `place_by_anchors` (hanya jalur baca) |
| `desk/doctype/dock/dock.py` | `dock_records` (598), `get_dock_layers` (625), `mounted_apps` (630), `get_dock` (675), `stored_row` (687), `points_somewhere` (704), `dock_rows` (716), `get_app_dock` (729), `get_app_base` (773), `get_app_entry_set` (799), `apps_screen_sort_key` (809), `resolve_dock` (845), `docked_apps` (884), `resolve_app_dock` (906), `dock_key` (943), `apply_dock_row` (957), `rail_entry` (982), `is_reachable` (1033), `permitted_workspaces` (1069), `has_permission` (1370), `get_permission_query_conditions` (1386) |
| `desk/doctype/workspace/workspace.py` | `get_link_groups` (482), `is_workspace_manager` (1358), `has_permission` (1377), `get_permission_query_conditions` (1386) |
| `desk/doctype/custom_workspace/custom_workspace.py` | `get_customization` (98), `effective_roles` (110), `apply_customization` (118) |
| `desk/doctype/workspace_sidebar/workspace_sidebar.py` | docstring "inert archive", `refuse_new_rows` |
| `desk/doctype/module_onboarding/module_onboarding.py` | `get_permitted_onboardings` (185) |
| `desk/doctype/desktop_settings/desktop_settings.py` | `get_desktop_page` (74), `is_desktop_icons_page` (93), `on_update` (35, `frappe.enqueue(seed_desktop_icons)`) |
| `desk/doctype/desktop_icon/desktop_icon.py` | `is_icon_permitted` (128), `_has_app_permission` (162), `get_roles_by_icon` (185), `get_linked_workspace_modules` (201), `is_shared_icon` (224), `get_desktop_icons` (243–313) |
| `desk/RETIRING.md` | baris 42–47: Desktop Icons page dan seeding dijadwalkan pensiun |
| `desk/doctype/dashboard/dashboard.py` | `get_permission_query_conditions` (160), `get_permitted_charts` (178) |
| `desk/doctype/dashboard_chart/dashboard_chart.py` | `get_permission_query_conditions` (28), `has_permission` (72), `get` (93) |
| `desk/doctype/number_card/number_card.py` | `get_permission_query_conditions` (84), `has_permission` (105), `get_result` (125), `get_percentage_difference` (170) |
| `desk/doctype/dashboard_settings/dashboard_settings.py` | `create_dashboard_settings` (30), `get_permission_query_conditions` (39), `has_permission` (46) |
| `desk/doctype/notification_settings/notification_settings.py` | `create_notification_settings` (101) |
| `desk/page/desktop/desktop.py`, `desktop.html`, `desktop_icons.html` | `get_context` (konteks Jinja: `brand_logo`, `show_search_bar`, `desktop_layout`) |
| `core/doctype/custom_icon/custom_icon.py` | `get_symbols` (55), `to_symbol` (72), `strip_namespaces` |
| `utils/modules.py` | `get_module_placement`, `get_blocked_modules`, `is_module_visible`, `get_visible_modules`, `get_code_only_modules`, `get_code_only_module_heirs`, `get_modules_from_all_apps_for_user` |
| `cache_manager.py` | `user_cache_keys` (59), `build_table_count_cache` (226), `build_domain_restricted_doctype_cache` (263), `build_domain_restricted_page_cache` (280) |
| `studio/doctype/studio_app/studio_app.py` | `get_desktop_apps` (115) |
| `permissions.py` | `has_permission` (81; Administrator `True` di 108–110), `check_app_permission` (968) |
| `utils/error.py` | `log_error` (37: `error_log.insert` bila tidak read-only) |
| `database/database.py` | `exists` (1314) |
| `hooks.py` | `permission_query_conditions` (144–165), `has_permission` (179–197), `code_only_modules`, `add_to_apps_screen` |

Klien (`public/js/frappe`): pemanggil `frappe.desk.desktop.get_desktop_page` (workspace view),
`frappe.desk.desktop.get_installed_apps`, metode editor `sidebar`/`dock`/`custom_sidebar`/`workspace`/`desktop_layout`
(daftar lengkap lewat `grep -rhoE "frappe\.desk\.(desktop|doctype\.(sidebar|dock|...))"`, bagian 5.3).

## 2. Perilaku presisi

### 2.1 Urutan request Desk [O]

Direkam Playwright (Chromium headless, `nav.js`/`nav2.js` di scratch) terhadap oracle. Request aset, socket.io, dan
`/files` dibuang. `get_session_default_values` dan `get_notification_logs` muncul di setiap muat shell, dibahas di
catatan M1.

**Administrator**

| Langkah | Request (urut) | Catatan |
| --- | --- | --- |
| Login | `POST /api/method/login` (`cmd=login`), `GET /desk` | boot segar (cache `bootinfo` dibersihkan saat login) |
| `/desk` (apps screen) | `getpage?name=desktop` (sekali per profil browser), `get_session_default_values`, `get_notification_logs` ×2 | satu tile "Framework" (`app_data[0].on_apps_screen = true`) |
| Klik tile Framework → `/desk/build` | `GET frappe.desk.desktop.get_desktop_page?page={"name":"Build","title":"Build","public":1}`, lalu `POST reportview.get_count` `DocType` (dengan `stats_filter` shortcut) dan `Module Def` | argumen `page` adalah JSON tiga key dari `boot.workspaces.pages[]` |
| `/desk/kt-simple` | URL ditulis ulang klien menjadi `/desk/karat-fixtures/kt-simple` (`canonical_shell.DocType["KT Simple"]`), lalu `getdoctype`, `get_list_settings`, `get_list` (List Filter), `QUERY reportview.get`, `QUERY user_settings.save` ×2, `get_count` | tanpa request navigasi tambahan; sidebar dari `boot.module_sidebars` |
| `/desk/users` | `get_desktop_page` Users, `reportview.get_list` `Dashboard Settings`, **`POST dashboard_settings.create_dashboard_settings`** (insert `Dashboard Settings/Administrator`), `getdoc` `Dashboard Chart` ×1 dan `Number Card` ×3, `QUERY number_card.get_result` ×3, `QUERY number_card.get_percentage_difference` ×3, `QUERY dashboard_chart.get`, `frappe.client.get` `Dashboard Chart`, `getdoctype Activity Log` ×2 | widget chart dan kartu angka |
| `/desk/website` | pola sama: `get_desktop_page`, `get_list Dashboard Settings`, `getdoc` Number Card ×3 dan Dashboard Chart, `get_result`, `get_percentage_difference`, `dashboard_chart.get`, `frappe.client.get` | |
| `/desk/integrations` | `get_desktop_page`, `POST get_count Webhook` | |
| `/desk/karat-fixtures` | `getpage?name=karat-fixtures` → **404** `DoesNotExistError` "Page karat-fixtures not found"; error console "Failed to load resource: 404" | modul tanpa workspace; Desk mencoba Page |

**user_limited** (`user_perm` sama, dicek lewat boot)

| Langkah | Request | Catatan |
| --- | --- | --- |
| Login, `/desk` | sama, apps screen **kosong** (nol tile) | `check_app_permission`: bukan System Manager, jadi `app_data[*].on_apps_screen = false`, `dock = []` |
| `/desk/build` | `get_desktop_page` Build (tersaring), `POST get_count Module Def` | shortcut DocType hilang, hanya Module Def |
| `/desk/kt-simple` | sama dengan Administrator, prefix `/desk/karat-fixtures/` | sidebar 15 DocType KT (gambar `oracle-limited-kt-simple.png`) |
| `/desk/users` | `getpage?name=users` → **403** PermissionError ("does not have doctype access via role permission for document Page"); error console | workspace `Users` (role System Manager) tidak ada di `boot.workspaces`, jadi router memperlakukan `users` sebagai Page |
| `/desk/karat-fixtures` | `getpage` → **403** (bukan 404: `handle_does_not_exist_error` untuk user tanpa read Page) | error console di oracle |

### 2.2 Perakitan boot: bagian navigasi (`boot.py:get_bootinfo`) [S, urutan key O]

Urutan pemanggilan menentukan urutan key JSON (D-11). Key navigasi masuk di antara `user_info` dan `letter_heads`:

1. `DeskViews().build_entities()`: `pages = get_allowed_pages()`, `reports = get_allowed_reports()`
   (keduanya `cache=False`, dibangun ulang lalu ditulis ke cache), `workspaces = get_workspaces()`, dan
   `dashboards = get_allowed_dashboards(cache=True)`. `add_to_boot` lalu menulis `page_info`, `allowed_reports`,
   `workspaces`, dan `dashboards`.
2. `load_desktop_data(bootinfo, desk_views)`:
   1. `app_rail_host = mounted_apps()`;
   2. `dock = resolve_dock()`;
   3. `module_sidebars = get_module_sidebars()`;
   4. `entity_module = build_entity_module_map(module_sidebars)`;
   5. `canonical_shell, home_shell = build_canonical_shells(module_sidebars, entity_module, desk_views,
      default_workspace=user.default_workspace.name)`;
   6. bila `is_desktop_icons_page()`: `desktop_icons = get_desktop_icons(bootinfo=bootinfo)`;
   7. `app_data = get_app_data()`;
   8. `studio_apps = get_desktop_apps()`.
3. Setelah `module_app`: `code_only_module_heirs = get_code_only_module_heirs()`, yaitu hook `code_only_modules`
   tanpa filter (`{"Core": [...5], "Custom": ["Build"], "Desk": ["Build"]}`). Nilainya statis dari manifest hooks.
4. Setelah itu (sudah nyata di Karat): `add_home_page` (Page `desktop:home_page`, kalau tidak ada `"desktop"`),
   `desktop_icon_urls`, `desktop_icon_style`, `desktop_page`, dan `custom_icons = get_symbols()`.

Key `desktop_icons` hanya ada bila Desktop Settings = "Desktop Icons". Di snapshot nilainya "Apps", jadi key itu absen
[O].

### 2.3 `DeskViews` (`page_info`, `allowed_reports`, `dashboards`) [S, hasil O]

`_build_user_pages_or_reports(parent, user)` memakai `roles = frappe.get_roles(user)` dan menjalankan tiga query
berurutan. Urutan sisip dict = urutan hasil query, yang terlihat di JSON:

1. **Custom Role**: `FROM tabCustom Role, tabHas Role, tab<Parent>` dengan `hasRole.parent = customRole.name`,
   `parent.name = customRole.<page|report>`, `customRole.<page|report> IS NOT NULL`, dan `hasRole.role IN roles`
   (Report juga `disabled = 0`). Hasilnya `{modified, title, ref_doctype, module, [system_page|shared_page: 1]}`.
   Kolom: Page `title AS title, module, system_page, shared_page`; Report `name AS title, ref_doctype, report_type,
   module`.
2. **Role standar**: `FROM tabHas Role, tab<Parent> ... DISTINCT`, dengan `hasRole.role IN roles`,
   `hasRole.parent = parent.name`, dan `parent.name NOT IN (subquery Custom Role)`. Hanya nama yang belum ada yang
   ditambahkan; Report juga mendapat `ref_doctype`.
3. **Tanpa role**: `WHERE (SELECT COUNT(*) FROM tabHas Role WHERE parent = parent.name) = 0`.
4. Report saja: bila `not has_permission("Report", user)` → `{}`. Selain itu `frappe.get_list("Report",
   fields=["name","report_type"], filters={"name": ("in", keys)}, ignore_ifnull=True, user=user)`:
   `report_type` disisipkan, dan report yang tidak lolos `get_list` dibuang.

`shell_flags` hanya mengirim flag yang bernilai benar (`system_page: 1` atau `shared_page: 1`) [O].

Hasil [O]:

- Administrator: `page_info` 15 page, dengan urutan `backups, component-explorer, desktop, permission-manager,
  print-format-builder, print-format-builder-beta, setup-wizard, workflow-builder, workspace-restore` (role standar)
  lalu `dashboard-view, notifications, print, profile, report-print, search` (tanpa role). `allowed_reports` 9.
- `user_limited`: `page_info` 7 (`desktop` lewat role `All`, ditambah 6 page tanpa role), `allowed_reports` `{}`.

`get_allowed_dashboards(cache=True)`:

- `frappe.get_list("Dashboard", fields=["name","module"])` memakai PQC `dashboard.get_permission_query_conditions`
  untuk non-Administrator dan non-System Manager. PQC itu memfilter `module` ke modul semua app untuk user, atau
  `module` kosong.
- `PermissionError` ditelan menjadi `[]`.
- Dashboard yang punya baris `Dashboard Chart Link`/`Number Card Link` hanya diloloskan bila `get_permitted_charts`
  atau `get_permitted_cards` tidak kosong. Kedua fungsi itu memanggil `frappe.has_permission("Dashboard Chart",
  doc=...)` dan hook `Number Card`.
- Snapshot: `tabDashboard` kosong, jadi hasilnya `[]` untuk semua user [O]. Walau begitu PQC tetap dipanggil saat
  query dibangun. Di Karat PQC ini belum di-port, sehingga `GET /api/resource/Dashboard` sebagai `user_limited` 501
  [K].

Cache upstream: `frappe.cache.set_value(key, value, user, 6 jam)` dengan kunci `user:<user>:has_role:Page`,
`user:<user>:has_role:Report`, dan `user:<user>:allowed_dashboards`. Semua dibersihkan `clear_user_cache` lewat
`delete_keys("user:<user>")` [S].

### 2.4 `get_workspaces` dan `boot.workspaces` [S, hasil O]

- `has_access = "Workspace Manager" in roles`. Tanpa role itu, filter `restrict_to_domain IN [None, *active_domains]`;
  Workspace Manager tidak difilter (`filters = []`).
- `frappe.get_all("Workspace", fields=[16 kolom], filters, order_by="sequence_id asc", ignore_permissions=True)`. Ke-16
  kolom (urutan JSON): `name, title, for_user, parent_page, content, public, module, icon, indicator_color, is_hidden,
  sequence_id, standard, type, link_type, link_to, external_link`.
- `_overlay_customization_properties` membaca `Custom Workspace` (hanya untuk workspace `standard`) dan menimpa
  `content`, `is_hidden`, `icon`, `indicator_color`, dan `sequence_id`. Bila `sequence_id` ditimpa, list diurutkan
  ulang dengan `sort` Python yang stabil. Snapshot: 0 Custom Workspace [O].
- Per page: `Workspace(page, minimal=True)` memuat dokumen lewat `get_cached_doc`, atau `get_doc` +
  `apply_customization` bila ada kustomisasi. Lalu `has_access or workspace.is_permitted()`:
  - `for_user == session.user` → True;
  - `not is_module_visible(module)` (User `block_modules`) → False;
  - `allowed = doc.roles + get_custom_allowed_roles("page", name)`; kosong → True; ada role yang sama → True;
    selain itu `None` (falsy).
- Penempatan: `public and (has_access or not is_hidden)` → `pages`; `for_user == user` → `private_pages`; `not public
  and not for_user` → `pages`. Setelah itu selalu: `label = _(name)`, `app = get_module_placement(module) if module
  else None`, dan bila `link_type == "Report"`: `report = {report_type, ref_doctype}`. Ketiga field itu ditulis ke
  page dict **walau page tidak lolos**. Ini tidak terlihat karena page yang tidak lolos tidak masuk list.
- Kembalian: `{"pages": pages + private_pages, "has_access", "has_create_access": frappe.has_permission(doctype=
  "Workspace", ptype="create")}`. Fungsi ini `@request_cache`, dipakai ulang oleh `allowed_workspaces`,
  `get_module_workspaces`, `get_private_workspaces`, dan `permitted_workspaces` dalam satu request.

Hasil [O]:

- Administrator: 9 page (`Flow, Build, Users, Website, Integrations, Automation, Printing, System, Email`),
  `has_access: true`, `has_create_access: true`.
- `user_limited`: 7 page (tanpa `Flow` yang ber-role System Manager/Flow User, dan tanpa `Users` yang ber-role
  System Manager), `has_access: false`, `has_create_access: true`.

`Flow` dan `Build` sama-sama ber-`sequence_id` 1.0, dan `Flow` keluar lebih dulu. Ini tie-break MariaDB, dibahas di
bagian 6. `sequence_id` dikirim sebagai float JSON `1.0` [O].

### 2.5 `module_sidebars`: resolusi sidebar v16 [S, hasil O]

`get_module_sidebars()`:

1. **Modul navigable** (`get_navigable_modules`): `get_all("Module Def", pluck="name", order_by="name asc")`, lalu
   dikurangi modul yang di-block user (`User.block_modules`, user itu saja; tidak digabung dengan Administrator) dan
   modul `code_only_modules`. Modul `Private` dipertahankan bila ada. Snapshot: 18 Module Def, dikurangi Core,
   Custom, dan Desk, menjadi 15 [O DB].
2. **`SidebarContext.for_modules(modules, user)`**:
   - `bases = get_sidebar_bases(modules)`;
   - `workspaces = get_module_workspaces()`: `Workspace` ber-`module`, `order_by="sequence_id asc, creation asc"`,
     disaring ke `get_workspaces()["pages"]`;
   - `private_rows = get_private_workspaces(user)`;
   - `onboardings = get_permitted_onboardings()`: `Module Onboarding` `creation asc`, role lewat `Onboarding
     Permission` plus role implisit;
   - `layers = get_layers_for(user, modules, shells)`;
   - `perm_ctx = frappe.new_doc("Workspace")`, satu instance `DeskViews` untuk semua cek.
3. **`get_sidebar_bases`**:
   - Dokumen: `get_all("Sidebar", filters={"module": ["in", modules], "not_a_desk_shell": 0}, fields=[name, module,
     title, app, header_icon], order_by="name asc")`. Item: `get_all("Sidebar Item", parenttype="Sidebar", parent
     in names, 23 kolom, order_by="idx asc")`. Baris tanpa `item_type` mendapat `key = None`. Lalu `as_payload_row`
     (kolom `item_type`/`link_doctype` diganti `type`/`link_type` versi payload).
   - Modul tanpa dokumen, dan dokumen tanpa item, memakai `get_computed_bases`.
   - Hasil dikunci per shell: nama dokumen, atau nama modul untuk basis terhitung. Urutannya per modul (urutan
     nama), lalu per dokumen.
   - **Bug yang terlihat [O]**: `computed = 1` hanya diset untuk dokumen dengan item kosong. Basis terhitung murni
     tidak pernah membawa `computed`, sehingga `as_boot_entry` mengirim `0`. `module_sidebars["Karat Fixtures"]
     .computed` = 0 di oracle.
4. **Basis terhitung** (`get_module_contents`, `arrange_contents`, `generate_items`):
   - Lima query, satu per entitas `Workspace, Dashboard, DocType, Report, Page` dengan `module in modules`,
     `order_by="creation asc"`. DocType memakai `istable = 0`, Workspace memakai `public = 1` plus kolom `icon`, dan
     Page memakai kolom `title`.
   - DocType dipotong ke 15 (`COMPUTED_DOCTYPE_LIMIT`), dan jumlah yang terbuang dicatat.
   - Tanpa Workspace, DocType dipindah ke depan.
   - Item: `{"type": "Link", "link_type": entity, "link_to": name, "label": title (Page) | name, "icon":
     table|panel-top|wallpaper|None}`.
   - Workspace bernama modul diberi label `_("Home")`. DocType yang namanya memuat "settings" diberi ikon
     `settings`.
   - Report selalu di bawah Section Break "Reports" (`indent: 1, collapsible: 1`) dengan `child: 1`. Dashboard dan
     Page baru diberi section bila lebih dari satu.
   - Setelah blok DocType, bila ada yang terbuang, ditambahkan item `"{0} more not shown"` → `DocType` dengan
     `filters = json.dumps([["DocType", "module", "=", module]])`. `json.dumps` memakai pemisah `", "`, jadi
     hasilnya `[["DocType", "module", "=", "Karat Fixtures"]]` [O].
   - `header_icon` = ikon workspace bernama modul, atau `"hammer"`; `app = get_module_placement(module)`.
   - Cache upstream: hash Redis `sidebar_computed_base`, field = modul.
   - [O] `Karat Fixtures` menghasilkan 15 DocType urut `creation asc`: `KT Parent, KT Series, KT Simple, KT Single,
     KT Submittable, KT Tree, KT Owned, KT Types, KT Public, KT Rule, KT UUID, KT Format, KT Titled, KT AutoInc, KT
     Disable` (`KT Ref Doc` dan `KT Validate` terbuang), plus item "2 more not shown" untuk Administrator.
5. **Filter per user** (`filter_sidebar_items`):
   - Dedup per `item_key`; yang pertama menang.
   - `ItemVisibility(perm_ctx).visible` memakai aturan `Sidebar Item Type`. Snapshot [O DB]: `DocType`/`View` =
     Readable DocType; `Page`/`Report`/`Workspace`/`Dashboard` = Permitted Page; `Section`/`Spacer`/`URL` = Always
     Visible.
     - Tipe tak dikenal: hanya Administrator.
     - `Derived From Children`: tampil bila ada anak (`child`) yang tampil.
     - `Custom`: memanggil `can_see` Python milik app.
   - Entri payload (urutan key JSON) `key, label (_()), link_to, link_type, type, icon, child, collapsible, indent,
     keep_closed, url, show_arrow, filters, route, route_options, tab (= navigate_to_tab), open_in_new_tab,
     is_default_module`, lalu `hidden: 1` (hanya bila benar), lalu `report` lewat `attach_report` (Report yang ada dan
     tidak disabled).
   - Item basis terhitung tidak punya kolom `child`/`collapsible`/..., jadi nilainya `null`. Item dokumen bernilai
     `0` [O].
6. **`is_item_allowed(name, type, ctx)`**:
   - `workspace`: `name in allowed_workspaces`, berlaku juga untuk Administrator.
   - Administrator: `True` untuk tipe lain.
   - `doctype`: `name in can_read and name in restricted_doctypes and frappe.has_permission(name)`.
     `restricted_doctypes` = `get_all("DocType", filters={"restrict_to_domain": ("IN", active_domains)})` dengan
     `active_domains = [""]`; DocType ber-`restrict_to_domain` NULL ikut lolos [O: KT Simple tampil].
   - `page`: `name in allowed_pages and name in restricted_pages`.
   - `report`: tidak disabled dan `name in allowed_reports`.
   - `dashboard`: `name in allowed_dashboards`.
   - `help`/`url`: True.
   - Selain itu False.
7. **`resolve_sidebar`**:
   - Tanpa layer: `filter_sidebar_items(base.rows)`, lalu item ber-`hidden` dibuang.
   - Dengan layer: `merged_for_viewer` lalu `allowed_added_item`.
   - Lalu `append_derived_items` (workspace privat user yang belum ada barisnya, diberi `derived: 1`).
   - **Shell dibuang** bila tidak ada item selain Section Break/Spacer.
   - `label` = `layer.label` terakhir, atau `base.title`, atau shell. Hal yang sama berlaku untuk `header_icon`.
   - `module_onboarding = onboardings.get(module)`, `customized = bool(layers)`, `workspaces =
     context.workspaces.get(module, [])`.
   - Shell `Private` memakai `resolve_private_sidebar`: tidak pernah dibuang, hanya memakai layer milik user, ikon
     `user`.
8. **`as_boot_entry`** (urutan key): `name, module, label, app, header_icon, module_onboarding, customized,
   computed, workspaces, items`.

Hasil [O]:

- Administrator: 15 shell, total sekitar 64 KB JSON.
- `user_limited`: 13 shell (`Flow` dan `System` hilang karena tidak ada item yang lolos), sekitar 27 KB. Jumlah item
  per shell: `Build` 41→25, `Users` 21→6, `Karat Fixtures` 16→15 (item overflow hilang karena tidak punya read
  `DocType`), `Data` 10→3.

### 2.6 `entity_module`, `canonical_shell`, `home_shell` [S, hasil O]

- `entity_module`: untuk setiap item dengan `link_to` dan `is_default_module`, klaim `(install_index(app), shell)`.
  Pemenangnya `min(key=(-install_index, shell))`. Snapshot: tidak ada `is_default_module`, jadi `{}` [O].
- `routable_entities(perm_ctx)`:
  - `DocType`: `get_all("DocType", filters={"istable": 0}, fields=["name","module"])` (urutan bawaan `creation
    desc`), disaring `can_read`.
  - `Report`: `allowed_reports`.
  - `Page`: `allowed_pages` tanpa `system_page`.
  - `Dashboard`: `get_allowed_dashboards(cache=True)`.
- Per entitas: klaim `entity_module` bila shell-nya ada, atau `ShellIndex.resolve(kind, name, module)`. Tangganya:
  1. `own` (shell modul) bila `own` mencantumkan entitas itu;
  2. `own` bila `own` terhitung (efektif tidak pernah, karena bug `computed`);
  3. pewaris code-only yang mencantumkan;
  4. shell pertama yang mencantumkan (selain `Private`);
  5. pewaris pertama;
  6. `own`.
- Sisanya (homeless) jatuh ke shell pertama milik app modul (`frappe.local.module_app`), atau ke `home`.
- `home_shell`: shell `default_workspace` user bila terlihat. Selain itu shell dengan penempatan terbanyak (bukan
  `Private`); seri dimenangkan yang lebih awal di payload.
- Urutan key `canonical_shell`: `DocType, Report, Page, Dashboard`. Di dalam `DocType`, urutannya urutan
  `creation desc` dari `get_all` (`KT Rule, KT UUID, ...`) [O].
- Hasil Administrator [O]: DocType 229, Report 9, Page 9, Dashboard 0, `home_shell` `Build` (51 DocType).
- Hasil `user_limited` [O]: DocType 69 (= `len(can_read)`), Report 0, Page 3 (`dashboard-view`, `print`,
  `report-print`), `home_shell` `Build` (30).

### 2.7 Dock dan `app_data` [S, hasil O]

- `dock_records()`: `get_all("Dock", fields=[name, app, user, standard, mount_on])`, di-cache di `dock_layers`.
  Snapshot: satu dokumen `frappe` (standard, 14 baris `Dock Item`) [O DB].
- `mounted_apps()`: app pendamping yang `mount_on` ke host terpasang dengan dock sendiri. Snapshot: `{}`.
- `resolve_dock()`:
  - per app di `docked_apps()` (app dengan record dock, terpasang, bukan pendamping; diurutkan `(sequence_id
    add_to_apps_screen or 100, index installed, nama)`);
  - `resolve_app_dock` = `resolve_layers(get_app_base(app), [site_layer, user_layer], key=dock_key,
    apply_row=apply_dock_row, keep_unnamed=False)`;
  - disaring `is_reachable`: Sidebar = shell ada (Module Def atau Sidebar) dan modulnya visible; Workspace = di
    `permitted_workspaces()`; URL selalu lolos;
  - setiap entri `rail_entry + hidden`.
  - [O] Untuk ketiga user: `{"frappe": [14 entri {link_type, link_to, url, icon, title, hidden}]}`. Tidak ada modul
    yang di-block, jadi sama untuk semua user.
- `get_app_data()`, per app terpasang:
  - Bila `add_to_apps_screen[0].has_permission` ada dan bernilai salah: entri `on_apps_screen: false`, `app_route:
    ""`, `desk_route: ""`, `dock: []`.
  - Selain itu: `on_apps_screen = bool(apps) and app not in app_rail_host`, `sequence_id`, `app_name`, `app_title`,
    `app_route` (`route` atau hook `app_home`), `desk_route`, `app_logo_url` (atau `None`), `dock =
    get_app_entry_set(app)` (tanpa `hidden`).
  - [O] Administrator: `frappe` `on_apps_screen: true`, `app_route: "/desk/build"`, `dock` 14. `user_limited`: kedua
    app `on_apps_screen: false`, `dock: []`. Penyebabnya `check_app_permission` (System Manager dan System User).
    `karat_fixtures` tidak punya `add_to_apps_screen`, jadi `on_apps_screen: false`, `sequence_id: 100`,
    `app_logo_url: null`.
- `studio_apps`: `Studio App ⋈ Studio Page` dengan `published = 1` dan `show_on_desktop = 1`, `DISTINCT`, `ORDER BY
  app_title`. Snapshot `[]`.

### 2.8 Halaman Desktop Icons [S]

Hanya bila `Desktop Settings.desktop_page == "Desktop Icons"`. Snapshot memakai `Apps`, `tabDesktop Icon` 0, dan
`tabDesktop Layout` 0 [O DB]. Jalurnya:

- `get_desktop_icons(bootinfo=...)` (hash cache `desktop_icons`):
  - `get_all("Desktop Icon", 16 kolom + owner)`, disaring `standard`, owner Administrator/user, atau `is_shared_icon`;
  - diurutkan `idx` (stabil);
  - `is_icon_permitted`: modul visible, `Has Role` ikon, Folder → True, App → `_has_app_permission` (hook
    `add_to_apps_screen.has_permission`), lain → `sidebar_for_module(module_sidebars, module or label)`;
  - ikon anak dibuang bila induknya tidak lolos.
- Getpage `desktop` merender `desktop_icons.html` dengan `desktop_layout = Desktop Layout.layout`.
- Mengubah Desktop Settings memicu `frappe.enqueue(seed_desktop_icons)`, jadi butuh FR-JOB.
- `RETIRING.md:42-47` menjadwalkan jalur ini pensiun.

### 2.9 `frappe.desk.desktop.get_desktop_page(page: str)` [S, hasil O]

Dekorator `@frappe.whitelist()` dan `@frappe.read_only()`; GET dan POST diterima. Langkahnya:

1. `Workspace(loads(page))`:
   - `doc` = cached doc, atau doc segar + kustomisasi;
   - `can_read = get_cached("user_perm_can_read", ...)` (6 jam per user);
   - `allowed_pages`/`allowed_reports` (`cache=True`);
   - `onboarding_list` dari blok `onboarding` di `content`;
   - `table_counts = get_table_with_counts()` (cache `information_schema:counts`, atau `TABLE_ROWS`
     `information_schema`).
2. `has_permission(workspace.doc)` (hook Workspace: `public or not for_user or for_user == user or
   Workspace Manager`). Gagal → `PermissionError("You do not have access to this workspace.")`.
   **`is_permitted` (role) tidak diperiksa** [O].
3. `build_workspace()`; masing-masing dibungkus `handle_not_exist`, yang mengubah `DoesNotExistError` menjadi `[]`:
   - `cards = get_links()`:
     - `doc.get_link_groups()`: Card Break mengelompokkan link; `only_for` dibandingkan dengan System Settings
       `country`;
     - bila `not hide_custom`, ditambah kartu "Custom Documents"/"Custom Reports" (DocType kustom non-tabel di modul,
       dan Report `is_standard = No`);
     - link disaring `country` default dan `is_item_allowed`, lalu `_prepare_item`:
       - `dependencies` → `incomplete_dependencies` (list atau `""`);
       - `onboard` dan `type == "doctype"` → `count`. **Tidak pernah terjadi karena `type` adalah `"Link"`** [O:
         link `onboard: 1` di Website tanpa `count`];
       - `link_type == "DocType"` → `description = meta.description`;
       - `label = _(label or name)`;
     - kartu tanpa link dibuang.
   - `charts`: bila `has_permission("Dashboard Chart")` (doctype), setiap baris `Workspace Chart` yang lolos
     `has_permission("Dashboard Chart", doc=chart_name)` (hook) diberi label.
   - `shortcuts`: `is_item_allowed(link_to, type)` dan domain. Report → `is_query_report: 1` atau `ref_doctype`.
   - `onboardings`: hanya bila `enable_onboarding`.
   - `quick_lists`: `is_item_allowed(document_type, "doctype")`.
   - `number_cards`: pola sama dengan `charts`, hook `Number Card`.
   - `custom_blocks`: `Custom HTML Block`, plus `Has Role` blok.
4. Kembalian `{"charts": {"items"}, "shortcuts": {...}, "cards": {...}, "onboardings": {...}, "quick_lists": {...},
   "number_cards": {...}, "custom_blocks": {...}}`, dalam urutan key itu.
5. `DoesNotExistError` dari luar `build_workspace` (nama workspace tidak ada) → `frappe.log_error("Workspace
   Missing")` (**insert Error Log**, karena bukan read-only transaction) dan `{}` 200 [S; tidak diuji supaya oracle
   tidak ditulisi].

Error [O]:

| Kasus | Status | Bentuk |
| --- | --- | --- |
| Guest | 403 | `PermissionError`, `_server_messages` "You are not permitted to access this resource. Login to access ... Function frappe.desk.desktop.get_desktop_page is not whitelisted.", judul "Method Not Allowed" |
| tanpa `page` | 500 | `TypeError: get_desktop_page() missing 1 required positional argument: 'page'` di `exc` |
| `page=notjson` | 500 | `json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0)` |
| body JSON `{"page": {...}}` (dict) | 417 | `FrappeTypeError: Argument 'page' in 'frappe.desk.desktop.get_desktop_page' should be of type 'str' but got 'dict' instead.` |
| workspace ber-role (`Users`) untuk `user_limited` | 200 | semua `items: []` |

Tidak satu pun dari kasus 5xx itu menulis Error Log di oracle (dicek `count(*) tabError Log` = 0 sebelum dan sesudah)
[O].

Hasil [O]:

- `Build` sebagai Administrator: `charts 0, shortcuts 2, cards 6`.
- `Build` sebagai `user_limited`: `shortcuts 1` (`Module Def`), `cards 3` (`Modules`: Module Def; `Views`: Report,
  Dashboard, Workspace, Dashboard Chart; `System Logs`: Communication).
- `Website` sebagai `user_limited`: semua kosong, termasuk `charts` dan `number_cards`, yang tersaring hook.

`frappe.desk.desktop.get_installed_apps` → `{"message": ["frappe","karat_fixtures"]}` [O].

### 2.10 `getpage?name=desktop` (Jinja) [O+K]

- Satu-satunya page frappe dengan penanda `<!-- jinja -->` adalah `desk/page/desktop` (`desktop.html`,
  `desktop_icons.html`) [S, grep].
- Konteks `desktop.py:get_context`: `brand_logo` (Navbar Settings `app_logo`, atau hook `app_logo_url` frappe),
  `show_search_bar` (User `search_bar`), dan `desktop_layout` (hanya untuk Desktop Icons).
- Render memakai `DebugUndefined` dan escape MarkupSafe. `desktop_icons.html` tetap dirender walau halaman memakai
  "Apps", sehingga `{{ desktop_layout }}` yang undefined tercetak literal. Hasilnya dibungkus `html_to_js_template`.
- Karat (rekaman S-MISC-02) identik byte demi byte dengan oracle untuk Administrator **dan** `user_limited` (`cmp`
  sama, 33.938 byte) [O+K].

### 2.11 Efek samping

- **DB**:
  - `GET /desk` boot segar menulis `last_known_versions` bila NULL. Ini sudah nyata di M1 (gaps C6).
  - `get_notification_settings` membuat dokumen Notification Settings bila belum ada, lalu `flags.commit` [S].
    Ketiga user uji sudah punya [O DB].
  - `get_desktop_page` tidak menulis, kecuali Error Log "Workspace Missing".
  - Desk Administrator yang membuka workspace ber-chart memanggil `create_dashboard_settings`, yang meng-insert
    `Dashboard Settings/<user>` [O: tertulis di oracle, lalu dihapus, lihat pembersihan].
- **Redis upstream** [S] (Karat tidak wajib meniru kunci cache yang tidak terlihat dari luar):
  - `bootinfo` (hash per user);
  - `user:<u>:has_role:Page|Report`, `user:<u>:allowed_dashboards`, `user:<u>:user_perm_can_read` (TTL 6 jam);
  - `sidebar_computed_base` (hash per modul), `sidebar_item_types`, `dock_layers`, `desktop_icons` (hash per user),
    `custom_icon_symbols`, `information_schema:counts`, `domain_restricted_doctypes`, `domain_restricted_pages`.
- **Disk**: tidak ada tulisan. Baca: `public/icons/desktop_icons/*` (sudah nyata) dan template page desktop.

### 2.12 Beda per user (boot segar, fixture v3) [O]

| Key | Administrator | user_limited | user_perm |
| --- | --- | --- | --- |
| `user` | 37 KB, `can_read` 229 | 10 KB, `can_read` 69 | 11 KB (User Permission) |
| `sysdefaults`, `user_info`, `notification_settings` | berbeda per user | berbeda | berbeda |
| `page_info` | 15 | 7 | = limited |
| `allowed_reports` | 9 | `{}` | = limited |
| `workspaces.pages` | 9, `has_access: true` | 7, `has_access: false` | = limited |
| `module_sidebars` | 15 shell, 68 KB | 13 shell, 27 KB | = limited |
| `canonical_shell` | 229/9/9/0 | 69/0/3/0 | = limited |
| `app_data` | `frappe` di apps screen, dock 14 | dua app `on_apps_screen: false`, dock `[]` | = limited |
| `dashboards`, `app_rail_host`, `dock`, `entity_module`, `home_shell`, `studio_apps`, `code_only_module_heirs`, `__messages`, `print_css` | sama | sama | sama |
| Ukuran HTML `/desk` | 174 KB | 101 KB | 102 KB |
| Waktu `/desk` segar / dari cache | 0,59 s / 0,02 s | 0,49 s / 0,01 s | 0,16 s / 0,01 s |

## 3. Contoh request/response nyata (oracle, 11 Desember 2026)

Cookie, token, dan id exception disamarkan.

```console
$ curl -s -c jar -H 'Host: oracle.localhost' -H 'Content-Type: application/json' \
    -d '{"usr":"user_limited@example.com","pwd":"<PASSWORD>"}' http://127.0.0.1:8020/api/method/login
{"message":"Logged In","home_page":"desk","full_name":"User Terbatas"}
$ curl -s -b jar -H 'Host: oracle.localhost' http://127.0.0.1:8020/desk   # 200, 100.997 byte, boot segar
```

Potongan `frappe.boot` `user_limited` (key navigasi; `content` dipotong):

```json
"workspaces": {"pages": [{"name": "Build", "title": "Build", "for_user": "", "parent_page": "",
  "content": "[{\"id\": \"HXRmktXYHy\", \"type\": \"shortcut\", ...", "public": 1, "module": "Build", "icon": "hammer",
  "indicator_color": null, "is_hidden": 0, "sequence_id": 1.0, "standard": 1, "type": "Workspace", "link_type": null,
  "link_to": null, "external_link": null, "label": "Build", "app": "frappe"}, "... 6 lagi"],
  "has_access": false, "has_create_access": true},
"page_info": {"desktop": {"modified": "2026-06-17 12:56:17.129975", "title": "Desktop", "module": "Desk",
  "system_page": 1}, "dashboard-view": {"modified": "2020-12-16 12:29:08.610352", "title": "Dashboard",
  "module": "Core"}, "...": "5 lagi"},
"allowed_reports": {},
"dashboards": [],
"app_rail_host": {},
"module_sidebars": {"Karat Fixtures": {"name": "Karat Fixtures", "module": "Karat Fixtures", "label": "Karat Fixtures",
  "app": "karat_fixtures", "header_icon": "hammer", "module_onboarding": null, "customized": 0, "computed": 0,
  "workspaces": [], "items": [{"key": "Link|DocType|KT Parent||", "label": "KT Parent", "link_to": "KT Parent",
  "link_type": "DocType", "type": "Link", "icon": null, "child": null, "collapsible": null, "indent": null,
  "keep_closed": null, "url": null, "show_arrow": null, "filters": null, "route": null, "route_options": null,
  "tab": null, "open_in_new_tab": null, "is_default_module": null}, "... 14 lagi"]}, "...": "12 shell lagi"},
"entity_module": {},
"canonical_shell": {"DocType": {"KT Rule": "Karat Fixtures", "...": "68 lagi"}, "Report": {},
  "Page": {"dashboard-view": "Build", "print": "Printing", "report-print": "Printing"}, "Dashboard": {}},
"home_shell": "Build",
"app_data": [{"on_apps_screen": false, "sequence_id": 1000, "app_name": "frappe", "app_title": "Framework",
  "app_route": "", "desk_route": "", "app_logo_url": "/assets/frappe/images/frappe-framework-logo.svg", "dock": []},
  {"on_apps_screen": false, "sequence_id": 100, "app_name": "karat_fixtures", "app_title": "Karat Fixtures",
  "app_route": "", "desk_route": "", "app_logo_url": null, "dock": []}],
"studio_apps": []
```

Item sidebar dari dokumen `Sidebar` (Administrator, shell `Build`). Nilai `0`, bukan `null`; `key` Section Break
berupa hash:

```json
{"key": "Link|Workspace|Build||", "label": "Home", "link_to": "Build", "link_type": "Workspace", "type": "Link",
 "icon": "house", "child": 0, "collapsible": 0, "indent": 0, "keep_closed": 0, "url": null, "show_arrow": 0,
 "filters": null, "route": null, "route_options": null, "tab": null, "open_in_new_tab": 0, "is_default_module": 0}
{"key": "7857d3fe30", "label": "Customization", "link_to": null, "link_type": null, "type": "Section Break",
 "icon": "sliders-horizontal", "child": 0, "collapsible": 1, "indent": 1, "keep_closed": 1, "url": null, ...}
```

Entri `dock` dan `app_data[].dock` (Administrator):

```json
"dock": {"frappe": [{"link_type": "Sidebar", "link_to": "Build", "url": null, "icon": "code-app-soft",
  "title": "Build", "hidden": 0}, "... 13 lagi"]}
"app_data": [{"on_apps_screen": true, "sequence_id": 1000, "app_name": "frappe", "app_title": "Framework",
  "app_route": "/desk/build", "desk_route": "", "app_logo_url": "/assets/frappe/images/frappe-framework-logo.svg",
  "dock": [{"link_type": "Sidebar", "link_to": "Build", "url": null, "icon": "code-app-soft", "title": "Build"}, ...]}]
```

`get_desktop_page` sebagai `user_limited`:

```console
$ curl -s -b jar -H 'Host: oracle.localhost' -G --data-urlencode 'page={"name":"Build","title":"Build","public":1}' \
    http://127.0.0.1:8020/api/method/frappe.desk.desktop.get_desktop_page
```

```json
{"message": {"charts": {"items": []},
  "shortcuts": {"items": [{"name": "r8babqbbbe", "owner": "Administrator", "creation": "2021-01-02 10:51:16.579957",
    "modified": "2026-12-07 07:49:32.337504", "modified_by": "Administrator", "docstatus": 0, "idx": 2,
    "type": "DocType", "link_to": "Module Def", "url": null, "doc_view": "List", "kanban_board": null,
    "label": "Module Def", "icon": null, "restrict_to_domain": null, "report_ref_doctype": null, "stats_filter": "[]",
    "color": "Grey", "format": null, "parent": "Build", "parentfield": "shortcuts", "parenttype": "Workspace",
    "doctype": "Workspace Shortcut"}]},
  "cards": {"items": [{"name": "r8bom160q0", "...": "kolom Workspace Link Card Break", "type": "Card Break",
    "label": "Modules", "description": "Group your custom doctypes under modules", "link_count": 2,
    "doctype": "Workspace Link",
    "links": [{"name": "r8brq8qhq2", "...": "kolom Workspace Link", "type": "Link", "label": "Module Def",
      "description": null, "link_type": "DocType", "link_to": "Module Def", "only_for": "", "onboard": 0,
      "is_query_report": 0, "link_count": 0, "doctype": "Workspace Link"}]}, "... Views, System Logs"]},
  "onboardings": {"items": []}, "quick_lists": {"items": []}, "number_cards": {"items": []},
  "custom_blocks": {"items": []}}}
```

Getpage untuk route workspace yang tidak terlihat:

```console
$ curl -s -b jar_limited -H 'Host: oracle.localhost' 'http://127.0.0.1:8020/api/method/frappe.desk.desk_page.getpage?name=users'
{"exc_type":"PermissionError","_server_messages":"[\"{\\\"message\\\":\\\"User <strong>user_limited@example.com</strong> does not have doctype access via role permission for document <strong>Page</strong>\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\"}\"]","_error_message":"No permission for Page"}
# 403. Sebagai Administrator: 404 {"exc_type":"DoesNotExistError", ... "Page users not found" ...}
```

PQC `Number Card` rusak untuk user tanpa report:

```console
$ curl -s -b jar_limited -H 'Host: oracle.localhost' 'http://127.0.0.1:8020/api/resource/Number%20Card'
# 500, exc_type ProgrammingError:
# MySQLdb.ProgrammingError: (1064, "You have an error in your SQL syntax; ... near ')) OR (`type`='Custom' AND
#   `document_type` IN ('Google Contacts','Dock','Work...' at line 1")
```

REST list DocType navigasi sebagai `user_limited` [O]:

| DocType | Oracle | Karat |
| --- | --- | --- |
| Dashboard | 200 `[]` | 501 |
| Workspace | 200, 9 baris termasuk `Flow` dan `Users` yang ber-role (PQC hanya menyaring workspace privat) | 501 |
| Dock | 200 `[]` | 501 |
| Number Card | 500 1064 | 501 |
| Dashboard Chart | 200 `[{"name": "Notifications By Type"}]` | 501 |
| Custom Sidebar | 200 `[]` | 501 |
| Dashboard Settings | 200 `[]` | 501 |

Kueri DB yang dipakai untuk memeriksa tie-break urutan (sama di DB oracle dan `karat_m4r1` hasil snapshot) [O]:

```sql
SELECT `name`, `module` FROM `tabDocType` WHERE `module` IN ('Karat Fixtures', ...) AND `istable` = 0
ORDER BY `creation` ASC;
-- KT Parent, KT Series, KT Simple, KT Single, KT Submittable, KT Tree, KT Owned, KT Types, KT Public, KT Rule,
-- KT UUID, KT Format, KT Titled, KT AutoInc, KT Disable, KT Ref Doc, KT Validate
-- EXPLAIN: ref module_index, Using index condition; Using where; Using filesort (kedua DB)
```

## 4. Keadaan Karat sekarang (`2db826c`)

**Nyata** [K, kode]:

- Shell `/desk` (`www/desk.rs`): Guest redirect, Website User `PermissionError`, CSRF, dan konteks template
  (FR-DESK-1 sejak M1).
- Sekitar 75 key boot dihitung dari DB, hooks, dan aset (`boot/mod.rs`, `boot/keys.rs`, `boot/user.rs`), termasuk
  `user.can_*` per user dari `karat_perm::boot::build_permissions` (M2 S9).
- `code_only_modules` dan `add_to_apps_screen` ada di manifest hooks (`karat-sdk/src/hooks/frappe.rs`), dan
  `check_app_permission` di-port (`karat-auth/src/apps.rs`).
- `getpage` nyata kecuali template Jinja `desktop` (S-MISC-02).
- Cache `bootinfo` di Redis Karat, dan `clear_user_cache` memakai daftar `user_cache_keys` yang sama
  (`karat-auth/src/session.rs:228`).

**Stub** di area ini (ID `docs/stubs.md`):

| ID | Isi sekarang | Bukti |
| --- | --- | --- |
| S-BOOT-01..13 | 13 key navigasi dari `crates/karat-desk/data/boot-administrator.json`, guard user = Administrator + sha256 23 query `boot-guard.sql` | `user_limited`/`user_perm` `/desk` 501 [K] |
| S-BOOT-14, S-BOOT-16 | `__messages`, `print_css` dari rekaman yang sama, guard yang sama | ikut 501 untuk user lain [K] |
| S-BOOT-22 | cabang D-4: setup wizard, Page home page, Notification Settings baru, Desktop Icons, hook lain, `enable_combobox_link_field`, Custom Icon, Letter Head/Web Form non-Administrator, Frappe Cloud, Pulse | tidak terpicu di snapshot [K] |
| S-BOOT-26 | `SessionBootFailed` tidak dibungkus | — |
| S-MISC-02 | render Jinja page `desktop` dari rekaman, guard sha256 source + konteks | identik untuk Administrator dan `user_limited` [K] |
| S-MISC-03 | Jinja page lain, module Page tanpa app, field virtual | — |
| S-PERM-01 (bagian ini) | hook Dashboard, Dashboard Chart, Number Card, Dashboard Settings, Workspace, Dock, Custom Sidebar belum di-port | REST list 501 untuk ketujuhnya [K] |
| S-HTTP-02 | `frappe.desk.desktop.get_desktop_page` dan `get_installed_apps` tidak terdaftar | 501 "Karat M1: method frappe.desk.desktop.get_desktop_page" [K] |
| S-DOC-12 | `getdoc` Number Card dan Dashboard Chart (controller `Unported`, walau manifest keduanya tanpa `onload`: hooks Number Card `autoname, on_update, validate`) | 501 "(onload controller Python)" [K] |

**Salah atau mahal**:

- Boot dari cache menjalankan guard 23 query setiap `GET /desk`. Administrator: 47 query, 62 ms, dari cache, build
  debug. Boot segar: 414 query, 512 ms (oracle 0,59 s) [K, log `karat serve`].
- Fence status controller kasar: `getdoc` ditolak untuk semua controller `Unported`, walau event load-nya kosong.
  Ini relevan bila widget workspace masuk M4.
- Tidak ditemukan nilai yang salah diam-diam. Semua yang belum ada fail-closed.

## 5. Kebutuhan M4

### 5.1 Wajib nyata

| # | Isi | Acuan |
| --- | --- | --- |
| W1 | `DeskViews`: `page_info`, `allowed_reports`, `dashboards` (dengan `get_permitted_charts`/`get_permitted_cards`), `restricted_doctypes`/`restricted_pages`, `is_item_allowed` | FR-DESK-2, FR-DESK-6 (`SPEC.md:350,354`); acceptance 1 |
| W2 | `get_workspaces`: filter domain, `is_permitted` (roles + Custom Role + module visible + `for_user`), overlay `Custom Workspace`, `label`/`app`/`report` | FR-DESK-6 |
| W3 | `module_sidebars`: modul navigable, basis dokumen `Sidebar` + `Sidebar Item`, basis terhitung (bug `computed` ditiru), `Sidebar Item Type` (Readable DocType, Permitted Page, Always Visible, Derived From Children; `Custom` → hook app, lihat 5.2), `filter_sidebar_items`, `attach_report`, workspace privat (`derived`), onboarding per modul, layer `Custom Sidebar` jalur baca (`get_layers_for`, `merged_for_viewer`, `desk/layers.py:resolve_layers`), shell `Private` | FR-DESK-6; acceptance 1 ("hanya DocType yang diizinkan yang terlihat") |
| W4 | `entity_module`, `canonical_shell`, `home_shell` (`ShellIndex`, `routable_entities`) | FR-DESK-6; URL `/desk/<shell>/...` |
| W5 | `dock` (layer situs dan user lewat `resolve_layers`, `is_reachable`), `app_rail_host` (`mounted_apps`), `app_data` (`get_app_entry_set`, `has_permission` app), `studio_apps`, `code_only_module_heirs` | FR-DESK-6 |
| W6 | `desktop_icons` (Desktop Icons page, jalur baca) dan konteks `desktop_layout` getpage | FR-DESK-6; bagian M4 S-BOOT-22 |
| W7 | `frappe.desk.desktop.get_desktop_page` (cards, shortcuts, quick lists, charts, number cards, custom blocks; filter permission per item; error 403/417/500 bagian 2.9) dan `get_installed_apps` | FR-DESK-6; Gate 1 bagian 10 ("ikon desktop 501") |
| W8 | Hook permission S-PERM-01 bagian M4: Workspace, Dock, Custom Sidebar (`has_permission` + PQC), Dashboard (PQC), Dashboard Chart dan Number Card (PQC + `has_permission`, **termasuk bug 1064** PQC Number Card), Dashboard Settings (PQC + `has_permission`) | "permission penuh" `SPEC.md:542`; S-PERM-01 kolom "Dihapus di" |
| W9 | Bagian M4 S-BOOT-22: Page home page (`desk_page.get` + `docs.append`), Notification Settings baru (insert + commit), Desktop Icons (W6), Custom Icon (`to_symbol` port ElementTree), `get_link_settings`, Letter Head (`has_permission` + `get_list`) dan Web Form Request (`has_permission(..., "create")`) untuk non-Administrator | FR-DESK-6 dan FR-DESK-2 (kolom "Dihapus di" S-BOOT-22) |
| W10 | S-MISC-02: render Jinja `desktop.html`/`desktop_icons.html` (minijinja: `DebugUndefined`, escape MarkupSafe, `_()` identitas `en`, `repr` dict Python untuk `desktop_layout`) | FR-DESK-6 (kolom "Dihapus di" S-MISC-02) |
| W11 | Guard S-BOOT-14/16 dipersempit, bebas user (bagian 7.4); guard dihapus dari jalur cache untuk key yang sudah nyata | acceptance 1 dan 3; E-15 syarat (4) |
| W12 | S-BOOT-26: exception boot non-D-4 dibungkus `SessionBootFailed` (500; judul "This site needs a migration" bila 1146/1054 ada di rantai `__cause__`/`__context__`). Halaman error butuh renderer website (S-HTTP-04, topik www). D-4 tetap D-4 | ADR 0003 tabel: "tanpa jangkar, masuk rencana M4" |

Jalur yang menunggu keputusan (rekomendasi di kolom terakhir):

| # | Isi | Alasan | Rekomendasi |
| --- | --- | --- | --- |
| K-a | Data widget workspace: `number_card.get_result`, `get_percentage_difference`, `dashboard_chart.get` (Count/Sum/Average/Group By, timeseries dan heatmap), `create_dashboard_settings`, `reportview.get_list Dashboard Settings`, serta status `Load` untuk Number Card/Dashboard Chart (`getdoc`) | Administrator yang membuka workspace `Users` atau `Website` sekarang melihat 4–8 respons 501 [O urutan, K 501]. `user_limited` tidak memicunya di fixture v3 | **M4** untuk tipe Document Type/Count/Sum/Average/Group By, karena ini isi "desktop dari Workspace" FR-DESK-6. Tipe Report ditunda ke FR-DESK-12 (`SPEC.md:360`, M6). Tipe Custom (method Python app) ke FR-SDK-3 (`SPEC.md:385`, M6) |
| K-b | Penyuntingan navigasi: layer pribadi sidebar (`save_sidebar_customization`, `reset_user_sidebar`), dock pribadi (`save_user_dock`), `desktop_layout.save_layout` (siapa pun), editor Workspace Manager (`workspace.save_page`/`new_page`/`update_workspace_settings`/`delete_page`, `save_site_sidebar`, `save_app_sidebar`, `save_site_dock`, `mark_as_standard`) | Jalur baca (W3, W5) tidak butuh ini. Layer pribadi terbuka bagi semua Desk User, jadi bisa disebut "Desk user biasa". Jalur tulisnya (`reduce_arrangement`, anchor, `delta_row`) besar | Tanyakan user di Gate 2. Usul: jangkar M5 "kustomisasi" (`SPEC.md:552-554`) untuk layer pribadi, dan pengecualian biaya bernama untuk editor Workspace Manager. Sampai diputuskan, tetap di jalur S-HTTP-02 (D-4) |
| K-c | Bagian S-BOOT-22 tanpa jangkar: setup wizard (`setup_wizard_url`, `setup_wizard_requires`), Frappe Cloud (`is_fc_site`/`site_info`, Cloud Settings V2), telemetri Pulse | ADR 0003: "dinilai di rencana M4" | Setup wizard: jangkar FR-CLI-2 `new-site` (`SPEC.md:389`, M6), satu-satunya jalan Karat menghasilkan site dengan setup belum selesai. Frappe Cloud dan Pulse: pengecualian biaya bernama (integrasi vendor, gated config `fc_*`/`pilot_*`/`pulse_api_key`) |
| K-d | Teks FR-DESK-6 "Workspace Sidebar" | Di v16.63.1 arsip mati (`workspace_sidebar.py` docstring) | Errata baru: "Sidebar dan desktop dari `Sidebar`/`Custom Sidebar`/`Dock` dan Workspace" |

> **Catatan koreksi (11 Desember 2026, revisi rencana M4).** Kalimat K-a "`user_limited` tidak memicunya di fixture v3"
> terbukti salah. `frappe.desk.desktop.get_desktop_page` untuk workspace `System` sebagai `user_limited` (token,
> baca-saja) mengembalikan `charts` berisi satu chart, "Notifications By Type" [O]; `user_perm` juga KT User, jadi
> keduanya memicu K-a lewat workspace System. Selain itu `dashboard_chart.get` tidak hanya membaca: ia meng-enqueue
> `frappe.utils.dashboard.update_last_synced_on` (`utils/dashboard.py:14-82`), sehingga `last_synced_on` Dashboard
> Chart di oracle hidup bergeser setiap kali workspace ber-chart dibuka (Login Activity dan Webpage Views sudah
> bernilai 2026-12-11 saat revisi), dan `create_dashboard_settings` meng-insert serta meng-commit
> `Dashboard Settings/<user>`. Nilai itu dipulihkan `restore_oracle` di jendela gerbang. Rencana (`docs/m4/plan.md`
> M4-D4 b, M4-D6, S5b) memakai fakta yang dikoreksi ini; tabel di atas tidak diubah.

### 5.2 Boleh ditunda (dengan jangkar)

| Isi | Milestone | Jangkar | Alasan |
| --- | --- | --- | --- |
| `__messages` (S-BOOT-14) | M7 | `SPEC.md:80` | terjemahan; nilai `en` statis, sama untuk semua user [O] |
| `print_css` (S-BOOT-16) | M6 | `SPEC.md:361` (FR-DESK-13) | CSS print style; sama untuk semua user [O] |
| `get_desktop_page` untuk workspace yang tidak ada (`log_error("Workspace Missing")` = insert Error Log) | M5 | `SPEC.md:411` (controller Error Log) | Desk hanya meminta workspace dari boot |
| `Sidebar Item Type` ber-aturan `Custom` (`can_see` Python milik app) | M6 | `SPEC.md:383` (FR-SDK-1) / D-12 | frappe tidak mengirim tipe `Custom` [O DB: 9 tipe] |
| Hook `boot_session`, `extend_bootinfo`, dan `filters_config` app lain; `add_to_apps_screen.has_permission` app lain (S-AUTH-14) | M6 | `SPEC.md:383` | manifest D-12 |
| Blok onboarding workspace (`get_onboarding_doc`, `check_completion`, `get_step_details`) dan `update_onboarding_step` | dinilai | — | `enable_onboarding = 0` dan 0 Module Onboarding di snapshot [O DB]. Usul: port jalur baca bila murah. Bila tidak, D-4 fail-closed sebagai pengecualian bernama |
| Data widget tipe Report / Custom | M6 | `SPEC.md:360`, `SPEC.md:385` | lihat K-a |
| Seeding Desktop Icons (`Desktop Settings.on_update` → enqueue) | M5/M6 | `SPEC.md:367` (FR-JOB-1); controller Desktop Settings "sisanya" `SPEC.md:412` | jalur baca W6 tetap nyata |
| Jinja page selain `desktop` (S-MISC-03) | saat app di-port | D-12 / `SPEC.md:383` | tidak ada di frappe [S grep] |
| Field virtual di `getpage` (S-MISC-03) | M7 | `SPEC.md:83` | Page dan Has Role tanpa field virtual |

### 5.3 Baris `docs/stubs.md` yang terhapus atau terpecah

| ID | Nasib di M4 |
| --- | --- |
| S-BOOT-01..S-BOOT-13 | **Dihapus** (13 baris). `boot-administrator.json` menyusut ke `__messages`, `print_css`, dan `timezone_info` (pembanding uji) |
| S-BOOT-14 | Bertahan (M7 `SPEC.md:80`). Lokasi dan guard ditulis ulang: `lang == "en"`, `tabTranslation` tanpa baris untuk `en`, `versions` frappe sama dengan rekaman. Kelas guard D-4 |
| S-BOOT-16 | Bertahan (M6 `SPEC.md:361`). Guard: Print Settings singles + `tabPrint Style` + `versions` + sha256 source CSS print style. Kelas guard D-4 |
| S-BOOT-22 | **Dipecah**. Bagian M4 dihapus (W9). Sisa: baris baru "setup wizard" (M6 `SPEC.md:389`, bila K-c diterima), "hook app lain" (M6 `SPEC.md:383`), "Frappe Cloud/Pulse" (pengecualian biaya bernama) |
| S-BOOT-26 | **Dihapus** bila W12 selesai bersama renderer error website. Bila renderer website mundur, baris bertahan dengan jangkar ke baris renderer |
| S-MISC-02 | **Dihapus** (W10) |
| S-MISC-03 | **Dipecah**: Jinja page lain → "Saat app di-port" (D-12); field virtual → M7 `SPEC.md:83`; module Page tanpa app: upstream `get_module_path` dengan modul kustom tanpa folder (dugaan KeyError/500 [S, belum diamati]) → port tiruan error, atau baris bertahan bila tidak bisa direproduksi tanpa menulis Page di oracle |
| S-PERM-01 | Bagian Dashboard, Dashboard Chart, Number Card, Dashboard Settings, Workspace, Dock, dan Custom Sidebar **dihapus** dari teks baris. Bagian lain diurus topik masing-masing |
| S-HTTP-02 | `get_desktop_page` dan `get_installed_apps` keluar dari jalur ini. Metode editor (K-b) tetap di jalur ini sampai diputuskan |
| S-DOC-12 | Bila K-a diterima: Number Card dan Dashboard Chart diberi status `Internal(Load)` (manifest tanpa `onload`), atau fence `Use::Load` diperhalus per hook |
| Baru (usul) | S-DESK-02: `get_desktop_page` workspace tidak ada → D-4 (Error Log M5, `SPEC.md:411`). S-BOOT-27..29: pecahan S-BOOT-22 di atas |

### 5.4 Kebutuhan fixture v4

Semua lewat app `karat_fixtures`; agen riset tidak menulis Workspace/Sidebar/Dock ke oracle. Usulan:

1. **Workspace `KT Workspace`** (modul `Karat Fixtures`, public) berisi:
   - shortcut ke KT Simple (`stats_filter`), KT Submittable, dan `DocType` (harus hilang untuk `user_limited`);
   - kartu link ke KT DocType dan ke DocType tanpa read KT User (mis. `Error Log`), plus satu link `dependencies`;
   - quick list KT Simple;
   - Number Card dan Dashboard Chart bertipe Document Type atas `KT Simple` (terlihat oleh `user_limited`) dan atas
     `Error Log` (tersaring);
   - satu Custom HTML Block ber-role.

   Ini menguji `get_desktop_page` dan `workspaces` per user. Kartu "Custom Documents"/"Custom Reports" muncul bila
   `hide_custom = 0`.
2. **Workspace ber-role `KT User`** dan **workspace privat** (`for_user = user_limited`, `public = 0`, modul `Karat
   Fixtures`). Ini menguji `is_permitted`, `private_pages`, `derived`, dan shell `Private` (butuh Module Def
   `Private`; ada di instalasi baru? [S], cek saat fixture).
3. **Dokumen `Sidebar` standard untuk `Karat Fixtures`** (nama berbeda dari modul untuk menguji shell rename),
   berisi:
   - item DocType, Report, Page, Workspace, URL, Section Break, Spacer, item `hidden: 1`, item `is_default_module:
     1`, dan item `filters`;
   - satu DocType di modul lain (klaim `linked`).
   Pertahankan juga satu modul fixture tanpa dokumen (modul kedua, misalnya `Karat Fixtures Extra` dengan 16+
   DocType), supaya jalur terhitung, overflow, dan bug `computed: 0` tetap teruji.
4. **Report** non-standard (`is_standard = No`) di modul fixture, ber-role `KT User`, dan satu Report tanpa role.
   Ini menguji Section "Reports", `attach_report`, dan `allowed_reports` user.
5. **Custom Role** untuk satu Page/Report, termasuk jalur `customRole` `_build_user_pages_or_reports`.
6. **Dashboard** modul fixture dengan chart dan card. Ini menguji `dashboards` per user dan PQC Dashboard.
7. **Custom Sidebar**: layer situs (user kosong) dan layer `user_perm` (`hidden`, relabel, baris `added`).
   **Custom Workspace** untuk satu workspace standard (`visibility Hidden`, ikon, `override_sequence`).
8. **Dock**: layer situs (`user` kosong, `standard 0`) yang menyembunyikan satu entri, dan layer user `user_perm`
   yang mengurutkan ulang.
9. **`User.block_modules`** untuk `user_perm` (misalnya `Website`). Ini menguji `get_visible_modules`,
   `is_reachable`, dan `is_permitted`, sehingga `user_perm` tidak lagi identik dengan `user_limited`.
10. **Custom Icon** (SVG lucide dengan `stroke`, dan satu tanpa `stroke`, `id`/`width`/`height`). Ini menguji
    `to_symbol`. Korpus tambahan bisa dibuat tanpa fixture: `to_symbol` fungsi murni, panggil di `bench console`
    tanpa tulis.
11. **Letter Head** non-default (boot non-Administrator, `has_permission`) dan **Web Form** `key_required = 1`,
    `allow_edit = 1`, `published = 1`.
12. **User uji baru tanpa Notification Settings** (`user_nosettings@example.com`, KT User). Fixture menghapus
    Notification Settings-nya, sehingga boot pertama membuat dokumen dan commit.
13. Opsional, snapshot kedua atau skenario `write/` dengan pemulihan: `Desktop Settings.desktop_page = Desktop Icons`
    + baris Desktop Icon + Desktop Layout. Jalur ini tidak bisa diaktifkan lewat Karat tanpa FR-JOB.

## 6. Jebakan, kasus tepi, dan bug upstream yang harus ditiru

1. **Urutan tie MariaDB** [O]. Banyak `ORDER BY` tanpa tie-break:
   - `creation asc` DocType KT (8 DocType ber-`creation` sama);
   - `sequence_id asc` Workspace (`Flow` dan `Build` sama-sama 1.0, `Flow` di depan);
   - urutan `get_all` bawaan `creation desc` untuk `canonical_shell`;
   - `DISTINCT` tanpa `ORDER BY` di `_build_user_pages_or_reports`.

   Urutan ini sama di DB oracle dan DB hasil snapshot karena SQL, indeks (`module_index`, filesort), dan data sama.
   Karat **wajib membangun SQL dengan bentuk yang sama** (lewat `karat_db::query` mode `get_all`: kolom, filter,
   `ORDER BY`, tanpa `LIMIT` tambahan). Mengurutkan ulang di Rust tidak boleh. Urutan ini terlihat di urutan item
   sidebar dan urutan key objek (D-11), dan normalisasi `unordered` tidak berlaku untuk keduanya.
2. **Bug `computed`** [O]. Basis terhitung tanpa dokumen dikirim `computed: 0`. Akibatnya `ShellIndex.computed`
   kosong di fixture, dan tangga `module+computed` tidak pernah dipakai.
3. **`null` vs `0`** [O]. Item terhitung membawa `null` untuk `child, collapsible, indent, keep_closed, show_arrow,
   open_in_new_tab, is_default_module`, karena `generate_items` tidak membuat kolom itu. Item dokumen membawa nilai
   kolom (`0`).
4. **`key`** [O].
   - Item bertaut: `"|".join(type, link_type, link_to, url, filters)` ditambah `|route` bila ada. Contoh:
     `Link|DocType|KT Parent||` dengan dua `|` di akhir untuk `url` dan `filters` kosong.
   - Item tak bertaut: `key` tersimpan, atau `sha1("type|label")[:10]`.
   - `filters` bagian identitas ditulis apa adanya (teks JSON).
5. **`get_desktop_page` tanpa cek role** [O]. Workspace ber-role tetap 200, tetapi semua daftar tersaring.
6. **`_prepare_item.count` mati** [O, S]. `item.get("type") == "doctype"` tidak pernah benar.
   `incomplete_dependencies` bergantung pada `information_schema.TABLE_ROWS` (estimasi InnoDB) atau cache
   `information_schema:counts`, lalu fallback `frappe.db.exists(dt)` dan `get_all(dt, limit=1)`. Estimasi bisa beda
   antara DB oracle dan Karat. Pakai SQL yang sama, dan pastikan data uji tidak berada di ambang nol.
7. **`is_item_allowed("workspace")` berlaku juga untuk Administrator**. Baris sidebar ke workspace yang tidak ada
   tidak tampil.
8. **Label `_()`**: identitas untuk `en` (S-MISC-05). `"{0} more not shown"`, "Home", "Custom Documents", dan
   "Custom Reports" lewat `_()`.
9. **`json.dumps` Python** untuk `filters` overflow memakai pemisah `", "` (`karat_core::json::py_json_dumps`).
10. **Bug PQC Number Card** [O]. `report_name IN ()` dengan `allowed_reports` kosong menghasilkan 500
    `ProgrammingError` 1064. Pesannya memuat potongan SQL setelah titik error, sekitar 80 karakter dari MariaDB.
    Tiruan yang setia: kirim SQL dengan bentuk sama ke MariaDB (nilai di-escape, D-6 aman karena bukan teks klien),
    seperti tiruan 1054 M2-D8. Alternatifnya DEV, tetapi pesannya terlihat. *Koreksi review G1 A-3/D-1:
    diamati di fixture v3. Sejak fixture v4 daftar report semua user uji tidak pernah kosong (`kt4-report-limited`
    ber-Has Role KT User, `kt4-report-norole` tanpa Has Role diizinkan), jadi jalur HTTP menjawab 200; cabang `IN ()`
    diuji `crates/karat-perm/tests/perm_db.rs: number_card_tanpa_report_diizinkan_1064`.*
11. **Route yang error di oracle sendiri** [O]: `/desk/users` dan `/desk/karat-fixtures` sebagai `user_limited` (403
    getpage), dan `/desk/karat-fixtures` sebagai Administrator (404). E2E "nol error console" harus menghindari route
    ini, atau memperlakukannya sebagai paritas.
12. **`create_dashboard_settings` menulis saat GET halaman workspace** (Administrator, workspace ber-chart) [O].
    Skenario difftest harus di `write/` dengan pemulihan dan `db_check`, atau Dashboard Settings disediakan fixture.
13. **Cache upstream 6 jam per user** (`has_role:*`, `allowed_dashboards`, `user_perm_can_read`) dan `request_cache`
    `get_workspaces`. Oracle bisa melayani nilai basi setelah perubahan DB tanpa `clear_cache`. Karat menghitung
    segar per boot. Bedanya hanya terlihat bila tabel berubah tanpa pembersihan cache, sedangkan jalur tulis Karat
    untuk DocType terkait D-4 (controller `Unported`). Catat sebagai risiko diterima, bukan DEV.
14. **Cache `bootinfo` Karat**. Setelah guard hilang, boot dari cache dikirim apa adanya seperti upstream.
    Invalidasi harus mengikuti titik upstream yang bisa terjadi di Karat:
    - login (sudah ada);
    - `frappe.clear_cache()` (CLI M5);
    - perubahan DocShare dan User Permission yang memengaruhi `can_read`/`user_permissions` (cek bahwa jalur M3
      memanggil `clear_cache(user)` seperti upstream).
15. **`restrict_to_domain IN ("")`** harus ikut meloloskan NULL. Semantik itu milik mesin filter `get_all` (frappe
    `in` dengan `""`). Pakai mesin query, bukan SQL tulisan tangan.
16. **`page_info` disusun dari tiga query** dengan aturan "yang pertama menang" dan kolom berbeda per jalur:
    `ref_doctype` hanya untuk jalur Custom Role dan Report.
17. **`app_data` untuk app tanpa izin** tetap membawa `app_logo_url` dengan fallback ke hook `app_logo_url` frappe.
    Untuk app yang diizinkan tanpa logo, nilainya `None`, bukan fallback.
18. **Desktop Icons**: `desktop_icons.html` dirender juga di halaman Apps. `{{ desktop_layout }}` literal adalah efek
    `DebugUndefined`. Di halaman Desktop Icons nilainya `repr` dict Python yang di-escape.
19. **`sequence_id` float**. Kolom `decimal`/`float` dikirim `1.0`, bukan `1`. orjson menulis float apa adanya.
20. **Boot `user_perm` = `user_limited`** di fixture v3 untuk semua key navigasi. Tanpa fixture v4 (block modules,
    layer pribadi), difftest dua user ini tidak menguji jalur yang berbeda.

## 7. Usulan desain Rust

### 7.1 Tata letak

Modul baru `crates/karat-desk/src/nav/` (navigasi Desk), dipakai `boot` dan method Desk:

| File | Isi | Upstream |
| --- | --- | --- |
| `nav/mod.rs` | `NavCtx`: konteks per request (user, roles, `can_read`, `allowed_pages`, `allowed_reports`, `allowed_dashboards`, `restricted_doctypes`, `restricted_pages`, `workspaces` memo, `module_app`, hooks, `Sidebar Item Type`), dibangun malas seperti properti `DeskViews` | `desk_views.py`, `@request_cache` |
| `nav/desk_views.rs` | `user_pages_or_reports`, `allowed_dashboards`, `is_item_allowed` | `desk_views.py`, `desk/utils.py` |
| `nav/workspaces.rs` | `get_workspaces`, `is_permitted`, overlay `Custom Workspace` | `desktop.py:get_workspaces` |
| `nav/desktop_page.rs` | method `get_desktop_page`, `get_installed_apps`, build widget | `desktop.py:Workspace`, `workspace.py:get_link_groups` |
| `nav/sidebar.rs` | basis, terhitung, visibilitas, filter, resolve, `as_boot_entry`, `entity_module` | `sidebar.py`, `sidebar_item*.py`, `visibility.py` |
| `nav/layers.rs` | `resolve_layers`, `apply_layer`, anchor, jalur baca `Custom Sidebar` | `desk/layers.py`, `custom_sidebar/{arrangement,unseen,address}.py` |
| `nav/shells.rs` | `ShellIndex`, `build_canonical_shells`, `home_shell`, `routable_entities` | `sidebar.py:2418-2680` |
| `nav/dock.rs` | `dock_records`, `mounted_apps`, `resolve_dock`, `get_app_entry_set`, `is_reachable` | `dock.py` |
| `nav/apps.rs` | `get_app_data`, `studio_apps`, `code_only_module_heirs` | `boot.py:289`, `studio_app.py:115` |
| `nav/desktop_icons.rs` | `get_desktop_icons` | `desktop_icon.py` |
| `boot/custom_icon.rs` | `to_symbol` (parse dan serialisasi tiruan ElementTree) | `custom_icon.py` |
| `karat-perm/src/hooks.rs` (+ modul `desk_hooks.rs`) | 7 hook `has_permission`/PQC | `hooks.py:144-197` |

Prinsip:

- **Query lewat `karat_db::query::list::run_list`** (padanan `frappe.get_all`) dengan argumen yang sama persis dengan
  upstream, supaya SQL dan urutan tie sama (jebakan 1). Query `frappe.qb` (`_build_user_pages_or_reports`,
  `studio_apps`) ditulis sebagai `SelectStatement` dengan klausa yang sama.
- **Permission lewat `karat_perm`**: `has_permission(ctx, HasPerm{...})`, `get_roles`, `boot::build_permissions`
  (`can_read`), `get_doctypes_with_read`. Hook baru didaftarkan di `call_has_permission`/`call_query_conditions`.
  Contoh pola: `user_has_permission`/`user_condition`.
- **Tanpa cache Redis tambahan di M4.** Upstream meng-cache 9 kunci (2.11). Karat menghitung per boot segar, dan hasil
  akhirnya sudah di-cache di hash `bootinfo`. `get_desktop_page` menghitung per panggilan. Kunci upstream
  `sidebar_computed_base` dan sejenisnya tidak dibuat, jadi tidak perlu invalidasi. Bila profil menunjukkan biaya
  tinggi, tambah memo per proses ber-epoch (pola M3-D14).
- **Struktur data**: `IndexMap<String, Json>` untuk payload, karena urutan sisip = urutan JSON. Item sidebar memakai
  struct `SidebarRow` dengan `Option<Value>` per kolom, supaya beda `null`/`0` terjaga (jebakan 3).
- **Fail-closed** untuk cabang yang ditunda (5.2): aturan `Custom`, hook app lain, workspace tidak ada, dan onboarding
  bila tidak di-port. Masing-masing ber-`// STUB <ID>`.
- **Dependency baru**: crate `sha1` (RustCrypto, MIT/Apache) untuk `unlinked_key`. Entri `docs/deps.md` dan
  `deny.toml`. Alternatifnya port SHA-1 kecil, tetapi itu melanggar semangat "tanpa kriptografi buatan sendiri".
- **Jinja `desktop`**: `minijinja` sudah dipakai `www`. Undefined dibuat sebagai objek yang merender `{{ nama }}`
  apa adanya (`DebugUndefined`), dengan filter `e` versi MarkupSafe. `html_to_js_template` sudah ada di
  `karat_meta::include`.

### 7.2 Alur boot baru

`get_bootinfo`:

1. `NavCtx::new(user)`.
2. `page_info`/`allowed_reports`/`workspaces`/`dashboards`.
3. `app_rail_host`, `dock`, `module_sidebars`, `entity_module`, `canonical_shell`/`home_shell`, `desktop_icons?`,
   `app_data`, `studio_apps`.
4. Seterusnya sama dengan sekarang.

`code_only_module_heirs` diambil dari hooks. Kedua key rekaman tersisa (`__messages`, `print_css`) memakai guard
masing-masing (7.4). `cached_bootinfo` tidak lagi memeriksa guard umum; hanya guard dua key itu, dan bila gagal → D-4
seperti sekarang.

### 7.3 Method baru di registry

| Method | HTTP | Guest | Catatan |
| --- | --- | --- | --- |
| `frappe.desk.desktop.get_desktop_page` | semua (whitelist tanpa `methods`) | tidak | argumen `page: str` (validasi tipe → 417; JSON rusak → 500 `JSONDecodeError`) |
| `frappe.desk.desktop.get_installed_apps` | semua | tidak | |
| (K-a) `number_card.get_result`, `get_percentage_difference`, `dashboard_chart.get`, `dashboard_settings.create_dashboard_settings` | sesuai dekorator | tidak | dipanggil Desk dengan `QUERY`/`POST` [O] |

### 7.4 Guard rekaman yang tersisa

- `__messages`: `lang == "en"` (rekaman), `SELECT COUNT(*) FROM tabTranslation WHERE language IN ('en', induk)` = 0,
  `versions.frappe` sama. Babel dan `country_info.json` bergantung pada versi frappe.
- `print_css`: `versions.frappe` sama, sha256 dari baris Print Settings singles (`print_style` dan yang dibaca
  `get_print_style`), `tabPrint Style` (`name, disabled, modified, css`), dan sha256 source CSS
  `printing/print_style/*`/`templates/styles/*` yang dibaca `get_print_style(for_legacy=True)`.
- Rekam ulang oleh `scripts/record-boot.sh` (diganti nama: hanya dua key + `timezone_info`). Rekaman hanya dari
  Administrator; nilainya sudah terbukti sama untuk ketiga user [O].

### 7.5 Skenario difftest

`desk/`, Karat vs oracle berpemulihan:

| File | Isi |
| --- | --- |
| `desk/boot_user_limited.yaml` | Login `user_limited`, `/desk` segar dan dari cache; `expect_same: [boot]` lengkap dengan `unordered` sama seperti `www/desk_boot`; `boot.$keys`, `boot.user.$keys` |
| `desk/boot_user_perm.yaml` | sama untuk `user_perm` (`user_permissions`, `sysdefaults` default User Permission) |
| `desk/boot_user_website_disabled.yaml` | `user_website` → 403 `PermissionError` (Website User), `user_disabled` → login gagal; memastikan jalur navigasi tidak tersentuh |
| `desk/desktop_page_admin.yaml` | `get_desktop_page` untuk 9 workspace publik sebagai Administrator |
| `desk/desktop_page_limited.yaml` | `get_desktop_page` 7 workspace terlihat + `Users` dan `Flow` (ber-role → 200 kosong) sebagai `user_limited` |
| `desk/desktop_page_perm.yaml` | sama untuk `user_perm` (bermakna setelah fixture v4 butir 9) |
| `desk/desktop_page_errors.yaml` | Guest 403, tanpa `page` 500 `TypeError`, `page=notjson` 500, body dict 417, `POST` form vs JSON string, `page` tanpa `name` (→ `DoesNotExistError` → Error Log: tandai M5 atau `db_check` Error Log setelah M5) |
| `desk/desktop_installed_apps.yaml` | `get_installed_apps` Administrator, `user_limited`, Guest 403 |
| `desk/workspace_navigation.yaml` | urutan Desk `/desk/build`: shell `/desk/build` (boot sama), `get_desktop_page Build`, `POST get_count DocType` + stats filter, `POST get_count Module Def` |
| `desk/getpage_desktop_users.yaml` | `getpage desktop` sebagai Administrator, `user_limited`, `user_perm` (S-MISC-02 nyata) |
| `desk/getpage_workspace_routes.yaml` | `getpage users` dan `getpage karat-fixtures` sebagai Administrator (404) dan `user_limited` (403); paritas error |
| `read/perm/desk_doctypes_list.yaml` | `GET /api/resource/{Dashboard, Workspace, Dock, Number Card, Dashboard Chart, Custom Sidebar, Dashboard Settings}` + `frappe.client.get_list` sebagai tiga user. Number Card `user_limited` = 500 1064 |
| `read/perm/desk_doctypes_doc.yaml` | `GET /api/resource/Workspace/Build`, `Dock/frappe`, `Dashboard Chart/<nama>`, `Number Card/<nama>` (hook `has_permission`) per user |
| `read/perm/desk_doctypes_count.yaml` | `reportview.get_count` atas DocType yang sama (PQC lewat jalur count) |
| `desk/workspace_widgets_admin.yaml` (K-a) | `getdoc Number Card`/`Dashboard Chart`, `get_result`, `get_percentage_difference`, `dashboard_chart.get` (`refresh=1`), `frappe.client.get Dashboard Chart`, `get_list Dashboard Settings` |
| `write/desk/dashboard_settings_create.yaml` (K-a) | `create_dashboard_settings` + `db_check tabDashboard Settings`; idempoten pada panggilan kedua |
| `write/desk/notification_settings_boot.yaml` (fixture v4 butir 12) | boot pertama user tanpa Notification Settings: dokumen dibuat + commit, `db_check` |
| `desk/boot_fixture_v4_sidebar.yaml` | setelah fixture v4: dokumen `Sidebar` ter-rename, item `hidden`, `is_default_module` (`entity_module` ≠ `{}`), layer Custom Sidebar situs dan user, private workspace, Report section, Custom Role |
| `desk/boot_fixture_v4_dock.yaml` | layer dock situs dan user, `block_modules` `user_perm` |
| `desk/boot_fixture_v4_misc.yaml` | Custom Icon (`custom_icons`), Letter Head dan Web Form Request untuk `user_limited`, Dashboard (`dashboards` per user) |
| `desk/desktop_page_fixture_v4.yaml` | `KT Workspace` per user: shortcut, kartu, quick list, number card, chart, custom block, `dependencies` |
| `www/desk_boot.yaml` (diubah) | hapus komentar "stub hanya Administrator"; tambah langkah `/desk/karat-fixtures/kt-simple/new-kt-simple-1` sebagai pemeriksa `canonical_shell` |

Jumlah: sekitar 20–22 file baru atau diubah sebelum fixture v4, dan sekitar 5 lagi setelahnya. Langkah: sekitar
110–130.

### 7.6 E2E Playwright

| Spec | Isi | Catatan |
| --- | --- | --- |
| `e2e/tests/desk-limited.spec.ts` (bagian navigasi acceptance 1) | Login `user_limited` → `/desk`: nol tile apps. `/desk/kt-simple` → URL `/desk/karat-fixtures/kt-simple`; himpunan item sidebar = 15 DocType KT (tanpa `DocType`, tanpa "more not shown"). `/desk/build`: kartu hanya Module Def/Report/Dashboard/Workspace/Dashboard Chart/Communication, tanpa `Customize Form`/`Server Script`. Awesomebar tidak menawarkan `DocType`/`Error Log` (bersama topik search). Nol error console dan nol 5xx; jangan buka `/desk/users` atau `/desk/karat-fixtures` (jebakan 11) | dijalankan juga terhadap oracle |
| `e2e/tests/desk-workspace.spec.ts` | Administrator: klik tile "Framework" → `/desk/build` render (Gate 1 bagian 7, baris "Klik ikon desktop"); navigasi sidebar `Users`, `Website`, `Integrations` (dengan K-a); kembali ke `/desk` | |
| `e2e/tests/desk-perm.spec.ts` (setelah fixture v4) | `user_perm` dengan modul ter-block: shell hilang dari sidebar dan dock; layer pribadi diterapkan | |

Semua spec memakai `watchErrors` (`e2e/tests/helpers.ts`), dan dicek bersama log `karat serve` tanpa baris
`Karat M1:` (E-15 syarat 4).

### 7.7 Unit dan uji DB

- **Murni**:
  - `item_key`/`unlinked_key`: korpus dari 165 `Sidebar Item` oracle; `sha1` cocok dengan `7857d3fe30`.
  - `payload_columns`/`as_item_type_columns`: tabel kasus lama/baru dan huruf besar/kecil.
  - `arrange_contents`/`generate_items`: 0/1/2 Page, Report, overflow 15/16, label "Home", ikon `settings`.
  - `sections_holding_something`.
  - `resolve_layers`: kasus dari `test_sidebar_layers.py`, `test_anchored_layers.py`, `test_layer_moves.py`,
    `test_duplicate_items.py` (diterjemahkan ke data, bukan disalin).
  - `dock_key`/`apply_dock_row`/`overrides`.
  - `ShellIndex::resolve`: tabel tangga 7 langkah, seri `home_shell`.
  - `shell_slug`.
  - `get_link_groups` dengan `only_for`.
  - `to_symbol`: korpus ElementTree dari `bench console`, fungsi murni.
  - Render Jinja `desktop*.html` dibandingkan dengan rekaman S-MISC-02 lama.
  - `apps_screen_sort_key`.
- **DB** (`crates/karat-desk/tests/boot_db.rs`, `KARAT_TEST_SITES`):
  - boot tiga user dibandingkan dengan rekaman oracle (`tests/data/boot-{admin,limited,perm}.oracle.json` dari
    skrip rekam yang diperluas), memakai normalisasi `normalize.rs:desk_boot`;
  - `get_desktop_page` per workspace dibandingkan dengan korpus oracle;
  - hook permission baru dibandingkan dengan `perm.oracle.json` (perluas `gen_perm_oracle.py`).

## 8. Perkiraan ukuran dan urutan kerja

| Bagian | Produksi (baris Rust) | Uji (baris) |
| --- | --- | --- |
| `NavCtx` + `DeskViews` + `is_item_allowed` | 350 | 150 |
| `get_workspaces` + Custom Workspace | 300 | 120 |
| `get_desktop_page` + `get_installed_apps` | 500 | 200 |
| Sidebar (basis, terhitung, visibilitas, filter, resolve, privat, onboarding) | 900 | 400 |
| Layer (`layers.rs`, jalur baca Custom Sidebar) | 700 | 450 |
| Shell (`canonical_shell`, `home_shell`, `entity_module`) | 300 | 200 |
| Dock + `app_data` + `studio_apps` + `code_only` | 550 | 200 |
| Desktop Icons + konteks layout | 250 | 100 |
| Bagian M4 S-BOOT-22 (home page Page, Notification Settings, Custom Icon, link settings, Letter Head/Web Form) | 450 | 250 |
| Jinja `desktop` (S-MISC-02) | 200 | 100 |
| 7 hook permission | 350 | 200 |
| Guard rekaman tersisa + `SessionBootFailed` (tanpa renderer) | 180 | 80 |
| **Subtotal inti** | **≈ 5.030** | **≈ 2.450** |
| K-a: widget data (Number Card, Dashboard Chart, Dashboard Settings, status Load) | ≈ 1.000 | ≈ 400 |

Kalibrasi: modul `boot` M1/M2 sekitar 1.800 baris untuk sekitar 75 key sederhana. Port ini menyalin sekitar 3.500
baris Python logika (`sidebar.py` tanpa jalur tulis sekitar 1.300, `dock.py` sekitar 450, `desktop.py` sekitar 450,
layer sekitar 850, `desk_views.py` sekitar 200, sisanya sekitar 250). Rasio 1,3–1,5 baris Rust per baris Python
sesuai pengalaman M3. Skenario: 20–22 sebelum fixture v4, 5–6 sesudahnya, ditambah 3 spec Playwright.

Urutan kerja (setiap langkah diakhiri skenario yang gagal ke Karat dan lulus ke oracle, lalu implementasi):

1. **N0 (S)**: perluas `scripts/record-boot.sh` menjadi perekam korpus uji (boot tiga user, `get_desktop_page` per
   workspace per user) ke `crates/karat-desk/tests/data/`; tulis skenario `desk/boot_user_*`,
   `desk/desktop_page_*`, `read/perm/desk_doctypes_*`. Serahkan daftar fixture v4 (5.4) ke tahap fixture.
2. **N1 (M)**: 7 hook permission (W8) dan `NavCtx`/`DeskViews` (W1). Lulus: `read/perm/desk_doctypes_*`.
3. **N2 (M)**: `get_workspaces` (W2), `get_desktop_page`/`get_installed_apps` (W7). Lulus:
   `desk/desktop_page_*`, `desk/workspace_navigation`. Ini menutup "ikon desktop 501" sejak Gate 1, dan bisa
   di-merge sebelum boot diganti, karena boot Administrator masih rekaman.
4. **N3 (L)**: sidebar tanpa layer (W3 sebagian) dan `module_sidebars`/`entity_module`; uji DB terhadap korpus.
5. **N4 (L)**: `layers.rs` (jalur baca Custom Sidebar dan dock), `dock`/`app_rail_host`/`app_data`/`studio_apps`
   (W5).
6. **N5 (M)**: shell (W4). Ganti boot: hapus S-BOOT-01..13, persempit guard S-BOOT-14/16 (W11), hapus guard dari
   jalur cache. Lulus: `desk/boot_user_limited`, `desk/boot_user_perm`, `www/desk_boot`.
7. **N6 (M)**: bagian M4 S-BOOT-22 (W9), Desktop Icons (W6), Jinja `desktop` (W10), S-BOOT-26 (W12, setelah
   renderer website dari topik www), pecah S-MISC-03.
8. **N7 (L, bila K-a diterima)**: widget data workspace.
9. **N8 (S)**: setelah fixture v4, skenario `*_fixture_v4`, `desk-perm.spec.ts`, dan `desk-limited.spec.ts` bagian
   navigasi. Mutakhirkan `docs/stubs.md` (5.3), `docs/upstream-map.md` (baris "Boot dan Desk": `desk/desk_views.py`,
   `desk/doctype/{sidebar,dock,custom_sidebar,sidebar_item_type}`, `desk/layers.py`), `docs/deps.md` (`sha1`), dan
   `docs/spec-errata.md` (usul K-d).

Ketergantungan lintas topik:

- renderer halaman error website (S-HTTP-04/S-WWW-01) untuk W12;
- search (`search_link`, awesomebar) untuk E2E;
- realtime tidak terkait;
- fixture v4 untuk N8;
- keputusan user K-a sampai K-d sebelum N7 dan sebelum menutup S-HTTP-02 untuk editor.

## Lampiran A. Metode dan berkas sementara

- Rekaman di `/tmp/claude-1001/s/655688306844/scratchpad/m4-plan/boot/` (sementara, tidak di repo):
  - `rec/{admin,limited,perm}.boot{1,2}.json` (boot oracle segar dan dari cache);
  - `rec/*.gdp_*.json` (`get_desktop_page`);
  - `kar/admin.boot{1,2}.json` (boot Karat);
  - `pw/oracle-*.json` dan `pw/o2-admin.json` (urutan request Playwright) beserta tangkapan layar.
- Skrip:
  - `getboot.sh` (login lalu dua kali `GET /desk`, ekstrak `frappe.boot` seperti `normalize.rs:desk_boot`);
  - `pw/nav.js` dan `pw/nav2.js` (Playwright dari `e2e/node_modules`);
  - `q.sh` (`mariadb` baca saja ke DB oracle).
- Instans Karat: `scripts/karat-env.sh` dengan `KARAT_DB=karat_m4r1 KARAT_SITES_DIR=var/sites-karat_m4r1`, tanpa
  `FORCE=1`. DB belum ada, jadi tetap dipulihkan dari snapshot, sementara `var/assets` dan `var/apps` bersama tidak
  disalin ulang. `target/debug/karat serve --bind 127.0.0.1:18391`.

## Lampiran B. Pembersihan yang dilakukan

- Proses `karat serve` :18391 dihentikan. `DROP DATABASE karat_m4r1` (dan `karat_m4r1_pristine`, tidak ada),
  `DROP USER 'karat_m4r1'@'%'`, `var/sites-karat_m4r1` dihapus, dan `flush_karat_redis karat_m4r1` (20 kunci).
- Sesi curl oracle dan Karat untuk ketiga user di-logout. Sesi Playwright di oracle berakhir sendiri: login user uji
  diizinkan, dan `last_login`/Activity Log dipulihkan gerbang berikutnya.
- Satu tulisan oracle yang tidak disengaja: membuka `/desk/users` sebagai Administrator lewat Playwright membuat
  `Dashboard Settings/Administrator` (creation `2026-12-11 09:36:08.385185`, tanpa Version, tanpa Activity Log).
  Baris itu dihapus dengan `DELETE ... WHERE name='Administrator' AND creation='2026-12-11 09:36:08.385185'`, dan
  `tabDashboard Settings` kembali 0 baris. Tidak ada Error Log yang tertulis (0 sebelum dan sesudah uji error).
  Setelan list `KT Simple` (Redis `_user_settings` oracle) dari Playwright tidak disentuh, karena Redis oracle
  terlarang. Efeknya sama dengan pemakaian Desk biasa.
- Tidak ada dokumen `research-m4-*` yang dibuat. KT Simple `research-m4-s1` yang terlihat di list oracle bukan
  buatan riset ini.
