# Riset M5: User, Role, Permission Manager (FR-DESK-9, acceptance 2)

Status: draf riset perencanaan M5, 13 Desember 2026 (percobaan kedua; percobaan pertama terputus batas pemakaian
sebelum menulis berkas ini). Cakupan: FR-DESK-9 (pengelolaan User, Role, dan Role Permission lewat Desk), controller
User, Role, Has Role, Custom DocPerm, User Permission, DocShare (`SPEC.md:411`), K-G2-8 (`active_sessions`/My
Settings, keputusan Gate 2), dan acceptance 2 (`SPEC.md:559`: "Admin membuat user dan role lewat Desk, dan
permission-nya langsung berlaku").

Penanda bukti di seluruh dokumen:

- **[O]** diverifikasi ke oracle hidup (v16.63.1, fixture v4) pada 13 Desember 2026, hanya jalur baca (request GET/POST
  yang tidak menulis) dan `bench console` tanpa tulisan. Keluaran mentah di scratch
  `.../m5-plan/users/o2/*.txt` (dibuang saat pembersihan; cuplikan yang menentukan desain disalin ke bagian 3).
- **[S]** hanya dari membaca source `reference/frappe` (tag dipatok). Semua jalur tulis User/Role/Has Role/User
  Permission/Custom DocPerm termasuk di sini karena dilarang diuji di oracle hidup. Tanda **[V]** = perlu
  verifikasi di jendela gerbang (oracle eksklusif, skenario `isolation: reset`).
- **[K]** diamati di Karat pribadi (`karat_m5r3`, port 18793, binary HEAD kode `9f123c9`/`10a376d`, yang hanya
  berbeda di `docs/`).

## 1. Sumber upstream

Semua path relatif `reference/frappe/frappe/`. Nomor baris pada tag yang dipatok (`UPSTREAM.md`).

### 1.1 Controller dan fungsi modul

| Berkas | Fungsi (baris) |
| --- | --- |
| `core/doctype/user/user.py` | `desk_properties` (47-59); `User.active_sessions` `cached_property` (160-195); `__setup__` (197-199, `flags.ignore_save_passwords = ["new_password"]`); `before_naming` (201-204); `autoname` (206-212); `onload` (214-222); `before_insert` (224-226); `after_insert` (228-231); `validate` (233-278); `disable_email_fields_if_user_disabled` (280-284); `populate_role_profile_roles` whitelisted (286-302); `move_role_profile_name_to_role_profiles` (304-324); `sync_role_profile_name` (326-328); `validate_allowed_modules` (330-335); `validate_user_image` (337-339); `on_update` (341-380); `has_website_permission` (382-384); `clean_name` (386-389); `set_full_name` (391-392); `check_enable_disable` (394-405); `set_new_password` (407-443); `set_system_user` (445-456); `set_roles_and_modules_based_on_user_type` (458-471); `has_desk_access` (473-482); `share_with_self` (484-490); `send_password_notification` (492-523); `validate_reset_password` (525-526, `@Document.hook`); `_reset_password` (528-544); `password_reset_mail` (550-563); `send_welcome_mail_to_user` (565-593); `send_login_mail` (595-638); `on_trash` (640-721); `before_rename`/`validate_rename`/`validate_no_pending_owner_sweep`/`after_rename` (723-816); `append_roles`/`add_roles`/`remove_roles` (818-838); `remove_all_roles_for_guest` (840-842); `remove_disabled_roles` (844-848); `ensure_unique_roles` (850-855); `ensure_unique_role_profiles` (857-862); `validate_username` (864-880); `free_username` (882-890); `db_insert` override (892-910); `password_strength_test` (912-923); `suggest_username` (925-942); `username_exists` (944-945); `validate_user_email_inbox` (951-956); `set_frappe_social_login_userid` (974-998); `find_by_credentials` (1003-1047, sudah di-port M2); `set_time_zone` (1049-1051); `get_permission_log_options` (1053-1054); `check_roles_added` (1056-1069); `validate_ip_addr` (1071-1072) |
| `core/doctype/user/user.py` (modul) | `get_timezones` (1075-1084); `get_all_roles` (1087-1108); `get_current_user_roles` (1111-1118); `get_perm_info` (1121-1126); `update_password` (1129-1182); `test_password_strength` (1185-1221); `has_email_account` (1224-1226); `get_email_awaiting` (1229-1238); `ask_pass_update` (1241-1251); `_get_user_for_update_password` (1254-1281); `reset_user_data` (1306-1313); `verify_password` (1316-1318); `sign_up` (1321-1371); `needs_password_setup` (1374-1388); `set_first_password` (1391-1412); `reset_password` (1415-1442); `change_password` (1445-1451); `user_query` (1454-1485, sudah di-port M4); `get_permission_query_conditions` (1546-1552) dan `has_permission` (1555-1559, sudah di-port M2/M4, `karat_perm::hooks::core`); `handle_password_test_fail` (1584-1608); `throttle_user_creation` (1611-1616); `get_module_profile` (1619-1623); `create_contact` (1626-1690); `get_restricted_ip_list` (1693-1697); `generate_keys` (1700-1717); `switch_theme` (1720-1723); `get_enabled_users` (1726-1731); `impersonate` (1734-1770); `clear_session` (1773-1788); `bulk_add_roles`/`bulk_remove_roles` (1791-1852); `_validate_bulk_role_args`/`_assign_roles`/`_unassign_roles` (1855-1882) |
| `core/doctype/user_session_display/user_session_display.py` | kelas virtual: `db_insert`/`load_from_db`/`db_update`/`delete` semuanya `pass` (28-38) |
| `core/doctype/role/role.py` | `STANDARD_ROLES` (9); `before_rename` (32-34); `after_insert` (36-37, `frappe.cache.hdel("roles", "Administrator")`); `validate` (39-44); `disable_role` (46-50); `validate_homepage` (52-57); `set_desk_properties` (59-61); `remove_roles` (64-66, `DELETE Has Role` + `frappe.clear_cache()`); `on_update` (68-73); `update_user_type_on_change` (75-89); `replicate_role` whitelisted (91-116); `get_info_based_on_role` (119-135); `get_user_info` (138-145); `get_users` (148-154); `role_query` (157-171) |
| `core/doctype/has_role/has_role.py` | `before_insert` (23-25): duplikat `parent`+`role` tanpa saringan `parenttype` |
| `core/doctype/custom_docperm/custom_docperm.py` | `on_update` (37-38, `frappe.clear_cache(doctype=self.parent)`); `get_permission_log_options` (40-41, `for_doctype="DocType"`, `for_document=self.parent`); `update_custom_docperm` (44-47) |
| `core/doctype/user_permission/user_permission.py` | `validate` (31-33); `on_update`/`on_trash` (35-41, `hdel("user_permissions", user)` + realtime `update_user_permissions`); `validate_user_permission` (43-59); `validate_default_permission` (61-76); `get_permission_log_options` (78-79, `pass` = semua field); `get_current_user_permissions` (89-92, sudah di-port); `get_user_permissions` (95-152, sudah di-port `karat_perm::user_perm`); `user_permission_exists` (155-164); `get_applicable_for_doctype_list` (167-188); `get_permitted_documents` (191-199); `check_applicable_doc_perm` (201-231); `clear_user_permissions` (233-249); `get_user_permission_list` (251-287); `add_user_permissions` (289-337); `insert_user_perm` (340-354); `remove_applicable`/`remove_apply_to_all`/`update_applicable` (357-393) |
| `core/doctype/docshare/docshare.py` | `no_feed_on_delete = True`; `validate` (34-39); `cascade_permissions_downwards` (41-45); `get_doc` (47-50); `validate_user` (52-56); `check_share_permission` (58-62); `check_is_submittable` (64-70); `after_insert` (72-81, Comment `Shared`); `on_trash` (83-92, Comment `Unshared`); `on_doctype_update` (95-98) |
| `core/doctype/permission_log/permission_log.py` | `make_perm_log` (31-37); `insert_perm_log` (40-68); `get_changes` (71-95); `get_changes_diff` (98-121); `get_filtered_changes` (124-145) (sebagian sudah di-port untuk Report, `karat-doc/src/report.rs`) |
| `core/doctype/user_type/user_type.py` | `user_linked_with_permission_on_doctype`, `apply_permissions_for_non_standard_user_type` (handler `doc_events["*"].on_update`; pagar `guard.rs` Source::UserType sudah ada) |
| `desk/doctype/notification_settings/notification_settings.py` | `create_notification_settings`, `toggle_notifications` (dipanggil `User.after_insert`/`check_enable_disable`) |
| `contacts/doctype/contact/contact.py` | `autoname` (54-63), `validate` (65-78), `add_email`, `add_phone`, `set_primary_email` (dipanggil job `create_contact`) |

### 1.2 Permission, cache, sesi

| Berkas | Fungsi (baris) |
| --- | --- |
| `core/page/permission_manager/permission_manager.py` | `not_allowed_in_permission_manager` (26); `get_roles_and_doctypes` (29-77); `get_permissions` (80-111); `add` (115-118); `update` (121-159); `remove` (162-176); `reset` (179-183); `get_users_with_role` (186-189); `get_standard_permissions` (192-201) |
| `core/page/permission_manager/permission_manager.js` | `make` (30-41), `get_standard_permissions` (99-112), `reset_std_permissions` (114-150), `refresh` (175-193), `add_delete_button` (416-444), `add_check_events` (446-487), `show_add_rule` (489-552) |
| `permissions.py` | `AUTOMATIC_ROLES` (40); `get_valid_perms` (513-533); `get_all_perms` (536-545); `get_roles` (548-582, sudah di-port); `get_perms_for` (591-598); `get_doctypes_with_custom_docperms` (601-605); `add_user_permission` (608-633); `remove_user_permission` (636-642); `clear_user_permissions_for_doctype` (645-651); `update_permission_property` (674-698); `setup_custom_perms` (701-705); `add_permission` (708-745); `copy_perms` (748-753); `reset_perms` (756-762); `get_linked_doctypes` (765-775) |
| `core/doctype/doctype/doctype.py` | `validate_permissions_for_doctype` (1949-1958); `clear_permissions_cache` (1961-1967); `validate_permissions` (1970-2104) |
| `model/meta.py` | `Meta.set_custom_permissions` (638-651): Custom DocPerm menggantikan DocPerm di meta |
| `__init__.py` / `cache_manager.py` | `frappe.clear_cache(user, doctype)` (`cache_manager.py:clear_cache` 297-339); `user_cache_keys` (59-77); `global_cache_keys` (23-57); `clear_user_cache` (92-106); `clear_global_cache` (114-121); `clear_defaults_cache` (124-129); `clear_doctype_cache` (132-144); `_clear_doctype_cache_from_redis` (147-199) |
| `sessions.py` | `hash_sid` (30); `clear_sessions` (52-65); `get_sessions_to_clear` (68-95); `delete_session` (98-130, `frappe.db.commit(chain=True)` di dalamnya) |
| `auth.py` | `LoginManager.logout` (`user` lain -> `clear_sessions(user)`); `run_trigger("on_logout")` |
| `utils/password.py` | `update_password` (137-177, `clear_sessions(keep_current=True, force=True)` bila `logout_all_sessions`) |
| `utils/password_strength.py` | `test_password_strength` (20-29, `zxcvbn~=4.5.0`), `get_feedback`, `get_match_feedback` |
| `defaults.py` | `set_default` (149-178), `add_default` (181-193), `clear_default` (196-) |
| `share.py` | `add`/`add_docshare` (18-102), `get_users` (157-174), `get_share_name`, `check_share_permission`, `notify_assignment` |
| `utils/error.py` | `log_error` (37-97): `error` = traceback Python, `fingerprint` dari frame stack |
| `email/doctype/email_account/email_account.py` | `find_outgoing` (502-528, `OutgoingEmailError`), `find_default_outgoing` (531-536) |
| `utils/global_search.py` | `update_global_search` (244-288): User punya 2 field `in_global_search` + `show_name_in_global_search` |
| `desk/form/linked_with.py` | `get_linked_doctypes` (918-936, cache Redis `linked_doctypes`), `_get_linked_doctypes` (939-), `remove_excluded_doctypes` (973-) |
| `apps.py` | `get_apps` (38-), `get_default_path` (92-) (port internal sudah ada `karat_auth::apps`) |
| `utils/user.py` | `get_users_with_role` (463-479, tanpa `ORDER BY`) |

### 1.3 Desk (JS, untuk urutan request)

| Berkas | Isi |
| --- | --- |
| `core/doctype/user/user.js` | `before_load` (11-27, `get_timezones` GET sekali per sesi browser), `module_profile` (41-63), `onload` (65-102, RoleEditor/ModuleEditor), `refresh` (103-305: `frappe.apps.get_apps` GET, `reload_doc` sekali bila RoleEditor belum ada, tombol "Set User Permissions", Change/Reset Password), `has_access_to_edit_user` (480-492), `User Session Display.sign_out` -> `clear_session` (530-536) |
| `public/js/frappe/roles_editor.js` | `get_all_roles` (41), `get_perm_info` (88), `set_roles_in_table` (154-) |
| `core/doctype/role/role.js` | Role form v16: tab Users/Documents/Reports/Pages/Workspaces lewat `frappe.desk.reportview.get_list` (`Has Role` + `parent_doctype`), `frappe.client.save` User (tambah/hapus role), `permission_manager.get_permissions(role)`/`add`/`update`/`remove`, `frappe.client.set_value` Custom DocPerm, `replicate_role` (`run_doc_method`) |
| `core/doctype/user_permission/user_permission.js`, `user_permission_list.js` | `set_query applicable_for` (query `get_applicable_for_doctype_list`), dialog "Add / Update" (`check_applicable_doc_perm`, `frappe.desk.form.linked_with.get_linked_doctypes`, `add_user_permissions`, `clear_user_permissions`) |
| `public/js/frappe/desk.js` (366-374), `defaults.js` (112-128) | event realtime `update_user_permissions` -> `get_current_user_permissions` GET (debounce 500 ms) |
| `public/js/frappe/form/quick_entry.js` (239-347) | User (`quick_entry: 1`, field `email`, `first_name`, `role_profiles`) dan Role (`quick_entry: 1`) dibuat lewat `frappe.client.save`, lalu `set_route("Form", ...)` |

## 2. Perilaku presisi

### 2.1 Alur Desk acceptance 2 (urutan request)

Urutan di bawah dari JS di bagian 1.3 dan pemetaan endpoint [S]; endpoint baca yang namanya disebut sudah dicocokkan
bentuknya ke oracle [O] (bagian 3). Semua request tak-aman bersesi membawa `X-Frappe-CSRF-Token`.

**A. Administrator membuat user** (`/desk/user` -> tombol tambah; DocType User `quick_entry: 1`):

1. `GET /api/method/frappe.desk.form.load.getdoctype?doctype=User` (sudah nyata di Karat [K]).
2. Dialog Quick Entry (email, first name, role profiles) -> `POST frappe.client.save` `doc={"doctype":"User",
   "__islocal":1,"email":...,"first_name":...,"enabled":1,"send_welcome_email":1,...}`. Insert penuh (bagian 2.2),
   jawaban `{"message": <doc as_dict>}` + `_server_messages` (urutan pesan [S][V]: "No Roles Specified" dari
   `check_roles_added` bila tanpa role, alert "Please setup default outgoing Email Account from Settings > Email
   Account" bila tidak ada Email Account keluar, dan seterusnya; bagian 2.11).
3. `frappe.set_route("Form", "User", name)` -> `GET getdoc?doctype=User&name=<email>` -> form JS:
   `GET frappe.core.doctype.user.user.get_timezones` (sekali per sesi browser), `GET frappe.apps.get_apps`,
   lalu karena RoleEditor belum ada dan `user_type` System/Website User, `frm.reload_doc()` (getdoc kedua).
4. RoleEditor: `POST frappe.core.doctype.user.user.get_all_roles` (`xcall` = POST) -> daftar role; klik label role
   -> `get_perm_info(role)`.
5. Admin mencentang role -> `POST frappe.desk.form.save.savedocs` `action=Save`, `doc` berisi `roles: [{"role":
   "<Role>", "__islocal":1, "doctype":"Has Role", "parentfield":"roles", ...}]`. Save User (bagian 2.2): `user_type`
   dihitung ulang, `frappe.clear_cache(user=name)`, Permission Log `roles`, Version, dan seterusnya.
6. Tombol "Set User Permissions" -> list `User Permission` dengan `route_options={"user": name}` (alur D).

Jalur form penuh `/desk/user/new` sama dengan langkah 5 tetapi `savedocs` pertama berupa insert.

**B. Administrator membuat role** (`/desk/role` -> Quick Entry `role_name`): `frappe.client.save`
`{"doctype":"Role","role_name":"X","desk_access":1,...}` -> controller Role (2.3) -> form Role: `getdoc Role`, lalu
role.js v16 memuat tab lewat `frappe.desk.reportview.get_list` `Has Role` (`parent_doctype` `Role Profile`/`User`),
`get_list User`, `permission_manager.get_permissions(role=X)`, `get_list Report/Page/Workspace` dengan filter
`[["Has Role","role","=",X]]`. Menambah user ke role dari tab Users = `frappe.db.get_doc("User", u)` (= `GET
/api/resource/User/u` atau `frappe.client.get`) lalu `frappe.client.save` dokumen User utuh (dengan
`active_sessions`, bagian 6 butir J5).

**C. Role Permission Manager** (`/desk/permission-manager[/<DocType>]`):

1. `GET frappe.desk.desk_page.getpage?name=permission-manager` (nyata [K]).
2. `POST frappe.core.page.permission_manager.permission_manager.get_roles_and_doctypes` (`frappe.call` dengan
   `module`/`page`, path bertitik di atas).
3. Pilih DocType/role -> `POST ...get_permissions` `{doctype, role}`.
4. "Add A New Rule" -> `POST ...add` `{parent, role, permlevel}` (nilai form string).
5. Centang kotak -> `POST ...update` `{role, permlevel, doctype, ptype, value: 1|0, if_owner}` (semua string di
   form-urlencoded; `value` dan `if_owner` dibandingkan dengan `"1"`, bagian 6 butir J10).
6. Tombol hapus -> `POST ...remove` `{doctype, role, permlevel, if_owner}`.
7. "Restore Original Permissions" -> `GET ...get_standard_permissions?doctype=` lalu `POST ...reset {doctype}`.
8. Daftar user ber-role -> `POST ...get_users_with_role {role}`.

**D. User Permission dari form user**: list `User Permission` (filter `user`) -> form baru (`savedocs` insert
`{user, allow, for_value, apply_to_all_doctypes, applicable_for, is_default, hide_descendants}`), `search_link`
`applicable_for` dengan `query=...get_applicable_for_doctype_list` dan `filters={"doctype": allow}`. Dialog list
"Add / Update": `check_applicable_doc_perm`, `frappe.desk.form.linked_with.get_linked_doctypes`,
`add_user_permissions`; tombol hapus massal: `clear_user_permissions`.

**E. "Permission langsung berlaku"** untuk user target di proses mana pun: request berikutnya user itu membaca role
dari Redis `roles` (dibuang `frappe.clear_cache(user)` saat User disimpan), User Permission dari Redis
`user_permissions` (dibuang `UserPermission.on_update/on_trash`), dan DocPerm dari meta (dibuang
`frappe.clear_cache(doctype)` saat Custom DocPerm disimpan). Tab yang sudah terbuka menerima realtime
`update_user_permissions` (hanya untuk User Permission) lalu `GET get_current_user_permissions`; perubahan role dan
DocPerm baru terlihat di Desk sesudah reload (boot baru). Bagian 2.8 memetakan setiap invalidasi ke Karat.

**F. My Settings (user terbatas, K-G2-8)**. Di v16.63.1 menu sidebar "My Settings" **bukan** form User lagi, melainkan
dialog `frappe.ui.open_user_settings` (`public/js/frappe/ui/sidebar/sidebar.js:55-66`, `ui/user_settings_dialog.js`,
921 baris) yang memuat `user_settings_dialog.bundle.js` lalu:

- `GET frappe.core.doctype.user.user.get_timezones` (sekali per sesi browser) dan `frappe.db.get_value("User",
  session.user, [25 field: full_name, user_image, first/middle/last_name, username, thread_notify, time_zone,
  notifications, search_bar, bulk_actions, view_switcher, form_sidebar, timeline, dashboard,
  form_navigation_buttons, report_split_view, show_my_space, dock_mode, email_signature, language, mute_sounds,
  send_me_a_copy, send_read_receipt, show_absolute_datetime_in_timeline])` = `frappe.client.get_value`;
- setiap perubahan disimpan `frappe.db.set_value("User", session.user, field|dict, value)` = `POST
  frappe.client.set_value` -> muat User (dengan `active_sessions`), `doc.update`, `save()` penuh controller User,
  toast "Saved"; profil (first/middle/last name, username) dict sekaligus; foto lewat `FileUploader` (`upload_file`
  `doctype=User`, `fieldname=user_image`) lalu `set_value user_image`; tab Session Defaults
  `set_session_default_values` (M4 hanya mem-port `get_session_default_values`, `karat-desk/src/misc/session_defaults.rs`;
  `set_session_default_values` menulis DefaultValue user lewat `set_user_default` -> W15, ikut M5 di topik ini);
- tombol "Change Password" -> `frappe.ui.show_change_password_dialog` -> `POST change_password {user: self,
  new_password, logout_all_sessions: 1}` (user terbatas lolos `check_permission("write")` lewat DocShare write
  dirinya, lalu policy zxcvbn, `__Auth`, sesi lain dirinya dihapus kecuali sesi sekarang);
- aksi "View Full Profile" -> form `/desk/user/<self>` (getdoc User self, di bawah).

Percobaan pertama riset ini merekam di Karat [K]: `frappe.client.get_value` User 200, `get_timezones` 501, `frappe.client.
set_value` User 501 "child table virtual User.active_sessions". Jadi "My Settings" Karat sekarang terbuka tetapi
setiap simpan gagal.

Form User diri sendiri (`getdoc User <self>`; user punya DocShare `read/write/share` atas dokumennya sendiri dari
`share_with_self`): field permlevel 1 (`roles`,
`role_profiles`, `block_modules`, `user_type`, `api_key`, `api_secret`, `restrict_ip`, `user_emails`,
`login_after`/`login_before`, ...) dibuang dari `docs[0]`, `__onload` tidak ada, `active_sessions` berisi sesi user
itu sendiri [O]. Form memanggil `get_timezones` dan `get_apps`; simpan pengaturan sendiri = `savedocs` Update dengan
`validate_higher_perm_levels` mengembalikan field permlevel 1 ke nilai DB. Tombol "Sign Out" per baris sesi ->
`POST frappe.core.doctype.user.user.clear_session {sid_hash}` (rate limit 10/jam untuk POST) lalu `reload_doc`.

**G. Password di Desk**: field `new_password` di form (Set New Password) mengetik -> `test_password_strength`
(allow_guest, `zxcvbn`), simpan -> `validate` memindahkan ke `__new_password`, `on_update` ->
`send_password_notification` -> `_update_password` (`__Auth`), `clear_sessions(keep_current=True, force=True)` bila
`logout_all_sessions`. Dialog "Change Password" -> `POST change_password {user, new_password,
logout_all_sessions}` (`check_permission("write")`, lalu save). "Reset Password" -> `POST reset_password {user}`
(allow_guest, rate limit `password_reset_limit`/jam, jawaban generik selalu sama). "Generate Keys" -> `POST
generate_keys {user}` (`only_for("System Manager")`).

### 2.2 Controller User [S kecuali disebut]

Urutan event `Document.insert` (`model/document.py` 711-760) dengan hook User:

1. `__setup__` (setiap `init_from_dict`/`load_from_db`): `flags.ignore_save_passwords = ["new_password"]`, jadi
   `_save_passwords` melewati `new_password` (Password lain, `api_secret`, tetap dienkripsi ke `__Auth`; FR-AUTH-6).
2. `check_permission("create")`, `_validate_links`.
3. `before_insert`: `flags.in_insert = True`; `throttle_user_creation()`: bila `frappe.flags.in_import` tidak,
   `frappe.db.get_creation_count("User", 60) > conf.throttle_user_limit (60)` -> `throw("Throttled")`
   (ValidationError 417).
4. `set_new_name`: `before_naming` (nama klien yang bukan Administrator/Guest di-`strip().lower()`), lalu `autoname`
   (`is_admin`/`is_guest` -> `first_name`; selain itu `email = email.strip().lower(); name = email`). Email kosong
   -> `AttributeError: 'NoneType' object has no attribute 'strip'` (500) sebelum cek mandatory [S][V].
5. `validate_higher_perm_levels` (non-Administrator tanpa permlevel 1: `roles`, `user_type`, `api_key`, ... diisi
   ulang dari template dokumen baru; sudah nyata `perm_write.rs`).
6. `run_before_save_methods` -> `validate` (urutan baris 233-278):
   1. `new_password` dipindah ke `__new_password`, field dikosongkan;
   2. `password_strength_test()` (lewati bila `flags.ignore_password_policy` atau tanpa password baru): System
      Settings `enable_password_policy` (oracle 1, `minimum_password_score` 2 [O DB]) -> `zxcvbn` dengan
      `user_inputs=(first_name, middle_name, last_name, email, birth_date)`; gagal -> `handle_password_test_fail` =
      `throw(msg=<div>warning</div><ul><li>saran</li></ul>, title="Password requirements not met")`;
   3. bukan STANDARD_USERS dan tanpa `flags.skip_email_from_name`: `email = name`, `validate_email_address(name,
      throw=True)` (InvalidEmailAddressError);
   4. `email` di-`strip().lower()`; bila berubah: `validate_email_domain` (akhiran `.invalid` ditolak);
   5. `move_role_profile_name_to_role_profiles`, `populate_role_profile_roles` (Role Profile: `roles` diganti
      gabungan role semua profil; STANDARD_USERS: `role_profiles = []`);
   6. `check_roles_added` **sebelum** `set_system_user`: user baru ber-`user_type` "System User" (bawaan JSON)
      tanpa role -> msgprint "Newly created user <b>x</b> has no roles enabled." judul "No Roles Specified",
      indikator orange, `primary_action` `{"label":"Add Roles","client_action":"frappe.set_route","args":
      "/desk/user/<x>?scroll_to=roles_html"}` (`Document.get_url()` = `/desk/user/user_limited%40example.com`, `@`
      di-quote [O console]);
   7. `set_system_user`: User Type non-standar -> `set_roles_and_modules_based_on_user_type` (jalur User Type
      kustom, fixture tidak punya); selain itu `user_type = "System User"` bila ada role ber-`desk_access`
      (`SELECT COUNT(*) FROM tabRole WHERE desk_access=1 AND name IN (...)`), selain itu "Website User";
   8. `clean_name` (`sanitize_html(always_sanitize=True, disallowed_tags="*")` untuk first/middle/last name),
      `set_full_name` (gabungan dengan spasi);
   9. `check_enable_disable`: STANDARD_USERS tidak boleh nonaktif (`User {0} cannot be disabled`); **nonaktif dan
      ada `frappe.local.login_manager`** (selalu ada di request HTTP) -> `login_manager.logout(user=name)` =
      `run_trigger("on_logout")` (hook frappe `clear_session_defaults` untuk **user sesi**, bukan user target) lalu
      `clear_sessions(name)` (bukan `force`: alasan "Logged In From Another Session") -> per sesi `delete_session`:
      Activity Log `logout_feed`, `DELETE tabSessions`, **`frappe.db.commit(chain=True)`** (commit nyata di tengah
      save, karena hook controller tidak dibungkus `_disable_transaction_control`; bagian 6 butir J1), `hdel
      session`. Berjalan di **setiap** save selama `enabled = 0`. Lalu `toggle_notifications(name,
      enable=cint(enabled))` (Notification Settings `enabled` disimpan bila beda; dokumen tidak ada ->
      `clear_last_message`) dan `disable_email_fields_if_user_disabled` (`thread_notify`, `send_me_a_copy`,
      `allowed_in_mentions` = 0);
   10. `ensure_unique_roles` (baris tanpa role atau duplikat dibuang), `ensure_unique_role_profiles`,
       `sync_role_profile_name`, `remove_all_roles_for_guest`;
   11. `validate_username`: dokumen baru tanpa username -> `free_username(scrub(first_name))` (`base`, atau
       `base-<max+1>` dari `username LIKE 'base-%'`) dan `flags.username_from_first_name`; `strip(" @")`; username
       dipakai user lain -> System User: msgprint "Username {0} already exists" + "Suggested Username: ..." lalu
       `username = ""`;
   12. `remove_disabled_roles`, `validate_user_email_inbox` (Email Account ganda -> throw), `ask_pass_update()` bila
       ada `user_emails` (DefaultValue `email_user_password` global), `validate_allowed_modules` (Module Profile ->
       `block_modules` diganti), `validate_user_image` (> 2000 karakter), `set_time_zone` (kosong -> System Settings
       `time_zone`), `validate_ip_addr` bila `restrict_ip`;
   13. `language == "Loading..."` -> None; `default_app` bukan app terpasang -> `""`;
   14. `set_frappe_social_login_userid`: baris `User Social Login` provider `frappe` dibuat sekali dengan
       `userid = generate_hash(length=39)` (nilai acak: dbdiff harus memasker), kemudian dipaksa tetap.
7. `db_insert` override: bila `flags.username_from_first_name`, sampai 5 percobaan dengan savepoint
   `user_username`; `UniqueValidationError` yang memuat `username` -> rollback ke savepoint, buang `message_log`
   baru, username dinaikkan (`base-1`, `base-2`, ...).
8. child: `Has Role` dan lainnya `db_insert` langsung (hook `HasRole.before_insert` **tidak** berjalan untuk baris
   child yang ikut insert/save induk; hanya untuk insert Has Role berdiri sendiri).
9. `after_insert`: `create_notification_settings(name)` (sudah di-port `karat-doc/src/notification_settings.rs`),
   `frappe.cache.delete_key("users_for_mentions")`, `delete_key("enabled_users")`.
10. `run_post_save_methods` -> `on_update` (baris 341-380):
    1. `share_with_self()`: bukan STANDARD_USERS -> `frappe.share.add_docshare("User", name, name, write=1, share=1,
       flags={"ignore_share_permission": True})` -> DocShare baru (controller DocShare, 2.7) atau update, Comment
       `Shared` ("{owner_fullname} shared this document with {fullname}"), `notify_assignment` (notify=0: no-op),
       `_follow_document` bila `follow_shared_documents` user target dan bukan dirinya sendiri (untuk User sendiri
       dilewati);
    2. `clear_notifications(user=name)` (Redis `notification_count:*`), `frappe.clear_cache(user=name)`;
    3. `send_password_notification(__new_password)` (2.11), `__new_password = None`;
    4. `frappe.enqueue("frappe.core.doctype.user.user.create_contact", user=self, ignore_mandatory=True,
       enqueue_after_commit=True)` (antrean `default`, worker): Contact baru (nama = full name, `email_ids` primer,
       `phone_nos`) atau Contact lama diperbarui; Administrator/Guest dilewati;
    5. `time_zone` -> `frappe.defaults.set_default("time_zone", tz, name)` (DefaultValue `parenttype="__default"`,
       `parentfield="system_defaults"`; tidak tersentuh child `defaults` User yang ber-`parenttype="User"`);
    6. `language` berubah -> default per user `date_format`, `time_format`, `number_format`,
       `first_day_of_the_week` dari dokumen Language, atau `clear_default` bila language kosong;
    7. `enabled` berubah -> hapus `users_for_mentions` dan `enabled_users`; selain itu `allowed_in_mentions` atau
       `user_type` berubah -> `users_for_mentions`;
    8. `user_type` berubah -> `clear_sessions(user=name, force=True)` (alasan "Force Logged out by the user",
       commit per sesi). Untuk dokumen baru `has_value_changed` selalu True, jadi berjalan juga saat insert (tanpa
       sesi = tanpa efek).
11. `doc_events["*"].on_update` (urutan hooks.py): `clear_doctype_notifications`, `process_workflow_actions`,
    `attach_files_to_document` (field `user_image` Attach Image), `assignment_rule.apply`/`update_due_date`,
    `apply_permissions_for_non_standard_user_type` (keluar bila tidak ada User Type non-standar),
    **`make_perm_log`** (User: `fields=("role_profile_name","roles","module_profile","block_modules")`, 2.12),
    `sqlite_search.update_doc_index`, `flow.triggers.dispatch`.
12. `clear_cache()` dokumen (`document_cache::User::<name>` setelah commit dan rollback), `notify_update` (realtime
    `doc_update`/`list_update`), **`update_global_search`** (User: `full_name`, `username`, dan `name` karena
    `show_name_in_global_search`; dilewati bila `enabled = 0`) ke antrean Redis `global_search_queue`, `save_version`
    (`track_changes: 1`; Version hanya untuk update), `on_change`.

`save()` (update) sama tanpa langkah 3-4, 7-9, plus `check_if_latest` dan `update_children` (baris child yang hilang
dihapus; field Table virtual `active_sessions` dilewati: `update_child_table` keluar bila `df.is_virtual`, dan
`get_all_children` tidak memuat baris virtual).

`onload` (hanya lewat `run_onload` di `getdoc`; `frappe.client.get` dan REST GET tidak memanggilnya): bila user sesi punya
akses tulis permlevel field `block_modules` (permlevel 1: System Manager) -> `set_onload("all_modules",
get_blockable_module_names(blocked=[...]))`. Teramati: admin melihat `__onload.all_modules` 20 modul termasuk
`Karat Fixtures`/`Karat Fixtures V4`; user terbatas tanpa `__onload` [O].

`active_sessions` (`cached_property`, child virtual `User Session Display`, `is_virtual` di DocField dan DocType):
kosong bila `self.name != frappe.session.user`; selain itu `SELECT user, sessiondata, sid FROM tabSessions WHERE
user = name` **tanpa ORDER BY**; per baris `{"name": sid_hash, "id": sid_hash[:4] + "*"*10, "owner": user,
"modified_by": user, "ip_address": data.session_ip, "last_updated": data.last_updated, "is_current": sid ==
hash_sid(frappe.session.sid), "session_created": data.creation, "user_agent": data.user_agent}`. Dibungkus
`_init_child` lalu ikut `as_dict` (getdoc, REST GET, `frappe.client.get`). Bentuk JSON teramati [O]: urutan key
`name, owner, modified_by, docstatus, idx, id, is_current, ip_address, user_agent, session_created, last_updated,
parent, parentfield, parenttype, doctype`; `is_current` int 0/1 (cast Check), tanpa `creation`/`modified`;
lewat API key semua baris `is_current: 0` (sid sesi token bukan sesi tersimpan) [O].

`on_trash` (hapus User; tidak dibutuhkan acceptance 2): STANDARD_USERS ditolak, `validate_no_pending_owner_sweep`
(membaca antrean RQ `long`), logout user, hapus ToDo/Event pribadi/DocShare/User Permission/OAuth/List Filter,
lepas Contact.user, hapus Notification Settings, Custom Sidebar, Dock, Note seen_by, User Invitation, defaults.
Diusulkan tetap D-4 di M5 (bagian 5.2).

Method kelas whitelisted: `populate_role_profile_roles` (form memanggil `frm.call("populate_role_profile_roles")`
saat Role Profile dipilih; `run_doc_method`, kembali dokumen).

Catatan G4-fix-u (K-M5-71, DEV-58): method `Document` whitelisted `add_comment` (`model/document.py` 2066-2087) lewat
`run_doc_method` v1/v2 dan REST `execute_doc_method` v1/v2 untuk pemanggil selain Administrator menolak `comment_type`
selain "Comment" (PermissionError) dan memaksa `comment_email`/`comment_by` ke user sesi
(`crates/karat-doc/src/ops.rs:add_comment_author`), seperti `desk/form/utils.py:add_comment`; upstream memakai nilai
klien (pemalsuan penulis oleh pembaca, kandidat GHSA K-M5-80).

### 2.3 Controller Role [S]

- `validate`: `disabled` -> `disable_role` (STANDARD_ROLES `Administrator`, `System Manager`, `Script Manager`,
  `All`, `Guest` ditolak "Standard roles cannot be disabled"; lainnya `DELETE FROM tabHas Role WHERE role=name` lalu
  **`frappe.clear_cache()`** penuh: semua kunci site di Redis kecuali `persistent_cache_keys`, termasuk hash
  `session` (sesi jatuh ke `tabSessions`), `_SITE_CACHE`, `client_cache`); tidak disabled -> `set_desk_properties`
  (`Guest`: `desk_access = 0`). `validate_homepage`: `validate_path(home_page)` saat ada request; `home_page`
  berubah -> `clear_routing_cache()`.
- `after_insert`: `frappe.cache.hdel("roles", "Administrator")` (Administrator memegang semua role).
- `on_update`: kecuali `in_install`, bila `desk_access` berubah (selalu True untuk dokumen baru) ->
  `update_user_type_on_change`: user ber-role ini yang `user_type`-nya beda dari target dihitung ulang
  `set_system_user()` dan disimpan bila berubah (save User penuh, 2.2, termasuk `clear_sessions` karena `user_type`
  berubah). Role baru tidak punya user, jadi no-op.
- `before_rename` (rename M7) dan `replicate_role` whitelisted (`only_for("System Manager")`; role ada ->
  `frappe.errprint` lalu kembali None; insert Role baru lalu salin semua `get_permissions(role=cur)` menjadi Custom
  DocPerm dengan `setup_custom_perms(parent)` dulu).
- `doc_events["*"]`: Role tidak punya `get_permission_log_options`, tanpa `in_global_search`, `track_changes: 1`
  (Version untuk update).

### 2.4 Has Role [S]

Child `Has Role` (`autoname: hash`) dipakai User, Role Profile, Page, Report, Workspace, Custom Role, dan lainnya.
`before_insert` hanya untuk insert berdiri sendiri (`frappe.get_doc({"doctype":"Has Role",...}).insert()`): duplikat
dicari dengan `{"parent": parent, "role": role}` **tanpa** `parenttype`, jadi Page bernama sama dengan user bisa
memicu throw palsu "User '{0}' already has the role '{1}'". Tidak ada jalur Desk acceptance 2 yang menyisipkan Has
Role berdiri sendiri: role ditambah lewat save User (child ikut induk, hook tidak jalan). `bulk_add_roles` juga lewat
`User.add_roles` -> save.

### 2.5 Role Permission Manager dan Custom DocPerm [S kecuali disebut]

- `get_roles_and_doctypes` [O]: `only_for("System Manager")` (403 `PermissionError` tanpa `_server_messages`);
  DocType `istable=0`, bukan `DocType`/`Patch Log`/`Module Def`, domain aktif; role tanpa `Administrator` (dan untuk
  non-Administrator juga role User Type kustom dan `AUTOMATIC_ROLES`), `disabled=0`, domain aktif; diurutkan
  `label.casefold()`; `doctype_ptype_map` = `get_doctype_ptype_map()` (oracle `{"User": ["impersonate"]}`).
  Administrator melihat `All`, `Desk User`, `Guest` di daftar role (29 role) [O].
- `get_permissions(doctype, role)` [O]: `only_for`. Dengan `role`: `get_all_perms(role)` (semua DocPerm role itu yang
  DocType-nya tidak punya Custom DocPerm, plus semua Custom DocPerm role itu; urutan: Custom dulu lalu DocPerm,
  masing-masing urutan bawaan `get_all`), disaring `parent == doctype` bila ada. Tanpa `role`: `Custom DocPerm`
  `fields="*"` `order_by="permlevel"` (non-Administrator: tanpa role `is_custom`), atau `DocPerm` bila kosong. Setiap
  baris ditambah `linked_doctypes` (`permissions.get_linked_doctypes` = `list(set(...))`: **urutan iterasi set
  Python ber-seed hash per proses**, nondeterministik antar worker), `is_submittable`, `in_create`. Baris DocPerm
  membawa `parentfield`/`parenttype`/`match`; baris Custom DocPerm tidak (tabelnya bukan child), dan role.js memakai
  ada/tidaknya `parenttype` untuk label "Standard"/"Custom" [O].
- `add(parent, role, permlevel)` -> `add_permission`: `setup_custom_perms(doctype)` (bila belum ada Custom DocPerm:
  `copy_perms` = setiap baris DocPerm `fields="*"` -> `frappe.new_doc("Custom DocPerm").update(d).insert(
  ignore_permissions=True)`; `name` DocPerm dibuang `set_new_name` (autoname hash, bukan prompt), `creation`/`owner`
  ditimpa `set_user_and_timestamp`, `idx`, `parent`, `permlevel`, hak, `if_owner`, `mask`, `impersonate` ikut);
  sudah ada Custom DocPerm `(parent, role, permlevel, if_owner=0)` -> msgprint alert "Rule for this doctype, role,
  permlevel and if-owner combination already exists." lalu kembali tanpa error; selain itu Custom DocPerm baru
  `{parent, role, permlevel, read: 1}` (`__islocal`, `parenttype`/`parentfield` diabaikan karena bukan kolom),
  `save()` (check_permission create sebagai System Manager), lalu `validate_permissions_for_doctype(doctype)`.
- `update(doctype, role, permlevel, ptype, value, if_owner)`: `ptype == "report" and value == "1" and if_owner ==
  "1"` -> throw "Cannot set 'Report' permission if 'Only If Creator' permission is set" (perbandingan string).
  `update_permission_property`: `setup_custom_perms`, lalu Custom DocPerm pertama `(parent, role, permlevel)`
  **tanpa `if_owner`** (`frappe.db.get_value` = `SELECT name FROM tabCustom DocPerm WHERE parent=.. AND role=.. AND
  permlevel=0 ORDER BY creation DESC LIMIT 1` [O console `run=0`]: aturan yang **terbaru**) -> `update_custom_docperm(name,
  {ptype: value})` (save
  `ignore_permissions`), lalu `validate_permissions_for_doctype`. `ptype == "if_owner" and value == "1"` -> ulangi
  dengan `report = "0"`. `frappe.db.after_commit.add(clear_cache)` (`clear_cache(doctype)`). Kembali `"refresh"` bila
  `setup_custom_perms` baru menyalin, selain itu None.
- `remove(doctype, role, permlevel, if_owner)`: `setup_custom_perms`; hapus semua Custom DocPerm cocok
  (`delete_doc(..., ignore_permissions=True, force=True)`; controller tanpa `on_trash`, tetapi `after_delete` ->
  `make_perm_log` status "Removed"); bila tidak tersisa Custom DocPerm untuk DocType itu -> throw "There must be
  atleast one permission rule." judul "Cannot Remove" (transaksi di-rollback, termasuk salinan `setup_custom_perms`);
  lalu `validate_permissions_for_doctype(doctype, for_remove=True, alert=True)`.
- `reset(doctype)`: `reset_perms` = `delete_notification_count_for(doctype)` + hapus semua Custom DocPerm DocType itu
  (force), lalu `clear_permissions_cache(doctype)`.
- `validate_permissions_for_doctype(doctype)`: **memuat dokumen DocType** (`frappe.get_doc("DocType", doctype)`,
  `permissions` = baris **DocPerm standar**, bukan Custom DocPerm), menjalankan `validate_permissions` atas baris
  itu (bukan atas Custom DocPerm yang baru diubah; bagian 6 butir J9), `perm.db_update()` setiap baris DocPerm,
  lalu `clear_permissions_cache(doctype)` = `frappe.clear_cache(doctype=doctype)` + `delete_notification_count_for`
  + **`clear_user_cache()` tanpa user** (semua hash `user_cache_keys`, semua `defaults::*`, `clear_global_cache()`:
  semua cache DocType, website, `global_cache_keys`, `setup_module_map`).
- `get_users_with_role(role)` [O]: `only_for`; `SELECT DISTINCT User.name FROM Has Role, User WHERE role=? AND
  name != 'Administrator' AND enabled=1 AND Has Role.parent = User.name` tanpa ORDER BY dan **tanpa saringan
  `parenttype`**.
- `get_standard_permissions(doctype)` [O]: DocType kustom -> `doc.permissions` as_dict; selain itu baris
  `permissions` JSON DocType di disk (`read_doc_from_file`), bentuk key sesuai JSON (hanya hak yang 1).
- Custom DocPerm controller: `on_update` = `frappe.clear_cache(doctype=self.parent)`; Permission Log
  `for_doctype="DocType", for_document=parent`, `fields=None` (semua field non-default), `reference_type="Custom
  DocPerm"`, `reference=<name>` (karena `for_doctype` diisi).
- Efek meta: `Meta.set_custom_permissions` mengganti `meta.permissions` dengan Custom DocPerm (bukan untuk
  `istable` dan DocType/DocField/DocPerm/Custom DocPerm), jadi permission yang dihitung `karat-perm` dari meta
  otomatis memakai aturan baru begitu cache meta dibuang.

### 2.6 User Permission [S kecuali disebut]

- `validate_user_permission`: `frappe.get_all(UP, filters={allow, for_value, user, applicable_for:
  cstr(applicable_for), apply_to_all_doctypes, name != self.name}, limit=1)` -> throw "User permission already
  exists" (`DuplicateEntryError` turunan `NameError`, status 409). Filter `applicable_for: ""` diterjemahkan engine v16
  menjadi `(`applicable_for` IS NULL OR `applicable_for`='')` [O console `run=0`], jadi NULL dan `""` setara dan
  duplikat apply-to-all terdeteksi; SQL lengkap: `SELECT name FROM tabUser Permission WHERE allow=.. AND
  for_value=.. AND user=.. AND (applicable_for IS NULL OR applicable_for='') AND apply_to_all_doctypes=1 AND
  name<>.. ORDER BY creation DESC LIMIT 1`. `validate_default_permission`: `... AND is_default=1 AND name<>.. AND
  (applicable_for IS NULL OR applicable_for='' OR apply_to_all_doctypes=1)` [O console].
- `validate_default_permission`: `is_default` -> cari UP lain user+allow `is_default=1` dengan `or_filters
  {applicable_for: cstr(...), apply_to_all_doctypes: 1}` -> throw "{desk_link} has already assigned default value for
  {allow}." (`get_desk_link` HTML).
- `on_update`/`on_trash`: `frappe.cache.hdel("user_permissions", user)` (langsung, bukan setelah commit) dan
  `publish_realtime("update_user_permissions", user=user, after_commit=True)` (room user target).
- `make_perm_log` (on_update dan after_delete): `get_permission_log_options` mengembalikan None -> `fields=None`:
  `changes` memuat semua field non-default `as_dict(no_default_fields, no_child_table_fields,
  no_private_properties)`.
- `track_changes: 1` -> Version untuk update.
- Endpoint: `get_applicable_for_doctype_list` [O] (search query; `linked_doctypes[start:page_len]`, bukan
  `[start:start+page_len]`; duplikat child dipertahankan; urutan `sort()`); `check_applicable_doc_perm` [O]
  (`only_for`; dengan `apply_to_all_doctypes=1` mengembalikan kunci `get_linked_doctypes(doctype)`, selain itu
  `applicable_for` baris yang ada); `get_user_permission_list` [O] (`only_for`, LEFT JOIN User, urut `modified desc,
  name desc`, `txt` LIKE ke 4 kolom); `clear_user_permissions` (`only_for`, `DELETE` langsung tanpa controller, tanpa
  Permission Log, lalu `frappe.clear_cache()` penuh); `add_user_permissions` (`only_for`, insert lewat controller
  dan `DELETE` langsung untuk baris yang diganti).
- Cache baca: `get_user_permissions(user)` Redis hash `user_permissions` (sudah di-port, M3-D14); turunan nested
  set ikut di-cache.

### 2.7 DocShare (bagian yang diseret User) [S]

`share_with_self` memanggil `add_docshare` dengan `ignore_share_permission`: `get_share_name` (`frappe.db.get_value`
DocShare `{user, share_name, share_doctype}`) -> dokumen lama (save) atau `new_doc` dengan `user`, `share_doctype`,
`share_name`, `everyone`; `doc.update({"read":1,"write":1,"submit":0,"share":1})`; `save(ignore_permissions=True)`.
Controller: `validate` (`validate_user`, `check_share_permission` dilewati karena flag, `check_is_submittable`
(`submit` 0), `cascade_permissions_downwards` (`share`/`write` -> `read=1`), `get_doc().run_method("validate_share",
self)` (User tidak punya `validate_share`: no-op), `after_insert` -> `get_doc().add_comment("Shared", "{0} shared
this document with {1}")` dengan `get_fullname(owner)` dan `get_fullname(user)` (Comment tipe `Shared`; key_map
`notify_change` tidak memuat `Shared`, jadi tanpa realtime docinfo). `track_changes: 1` -> Version untuk update
DocShare (save ulang User yang share-nya sudah ada: `doc.update` dengan nilai sama -> Version tanpa perubahan tidak
ditulis). `doc_events["DocShare"].on_trash` = `flow_session.on_share_removed` (hanya hapus). Jalur `frappe.share.add`
dari dialog share (FR-DESK-7) di luar topik ini (riset timeline); controller DocShare cukup satu milik.

### 2.8 Invalidasi cache: upstream -> Karat

Syarat "permission-nya langsung berlaku" di semua proses Karat (dua proses E2E 8021/8023, `SPEC.md:559`).

| Pemicu upstream | Yang dibuang upstream | Padanan Karat yang sudah ada | Lintas proses? | Kebutuhan M5 |
| --- | --- | --- | --- | --- |
| `User.on_update`: `frappe.clear_cache(user=name)` | hash `user_cache_keys` field user (`roles`, `bootinfo`, `user_permissions`, `defaults`, `user_doc`, `has_role:Page`, ...), `user:<user>*`, `defaults::<user>` + umum, `frappe.local.role_permissions` | `karat_auth::session::clear_user_cache` (`USER_CACHE_KEYS` 17 hash, `user:<u>`, `defaults::*`, `karat_perm::cache::clear`) | ya (Redis Karat) | panggil di `on_update`; **ulangi setelah commit** (usul J3) |
| `Document.clear_cache()` User | `document_cache::User::<name>` setelah commit dan rollback | B7 `karat_auth::user::clear_user_info_cache` (kunci `karat:user_info:v1::<u>`, TTL 3600) | ya | wajib (dokumen modul `karat-auth/src/user.rs:11-16`): `AfterCommit`/`AfterRollback` `Invalidate::Keys` |
| `User.after_insert`/`on_update`: `users_for_mentions`, `enabled_users` | kunci global | Karat belum meng-cache keduanya [K grep] | n/a | hapus kunci (murah, aman) |
| `PermCache` request (`user_type` sesi, `roles`, `role_perms`) | `frappe.local.role_permissions` | `karat_perm::cache::bypass` (request penulis membaca di transaksinya) | per request | `bypass` di awal save User/Has Role/UP/Custom DocPerm |
| `ctx.user_type` sesi target | `session.data.user_type` tidak diperbarui | data sesi Redis/`tabSessions` | ya | `user_type` berubah -> `clear_sessions(force)` (sudah ada `karat_auth::session::clear_sessions`) |
| `UserPermission.on_update/on_trash` | `hdel("user_permissions", user)` | hash Redis sama (`karat_perm::user_perm`, M3-D14) | ya | panggil + realtime `update_user_permissions` after-commit |
| `CustomDocPerm.on_update`, `permission_manager.update/remove/reset` | `frappe.clear_cache(doctype=parent)` (meta Redis + `client_cache` + `doctype_cache_keys`, pengulangan after_commit/rollback) | `karat_meta::cache::clear_doctype_cache` (L1 epoch `Meta` + publish `karat:invalidate`, `doctype_meta::<dt>`, `*<dt>*`) | ya (bus pub/sub M2-D4) | panggil + daftarkan ulang after-commit/after-rollback (komentar fungsi itu menyebut pengulangan "milik M3", belum ada) |
| `clear_permissions_cache` (`validate_permissions_for_doctype`, `reset`) | + `clear_user_cache()` semua user + `clear_global_cache()` | belum ada fungsi "semua user" dan "global" | perlu | fungsi baru `clear_user_cache_all` (hapus 17 hash utuh + `defaults::*`) dan `clear_global_cache` (publish `Invalidation::new(CacheKind::All)`, `karat_db::globals::clear_installed_apps`, ...) |
| `Role.after_insert` | `hdel("roles","Administrator")` | hash `roles` | ya | panggil |
| `Role.disable_role`, `clear_user_permissions` | `frappe.clear_cache()` penuh | belum ada | perlu | `clear_site_cache` = semua kunci `<db>|*` kecuali padanan `persistent_cache_keys` (jangan `FLUSHALL`), publish `All`; hati-hati hash `session` (sesi tetap hidup lewat `tabSessions`, B7 miss) |
| `rights.rs` B8 `PtypeCache`, B9 `server_script_map` | `@site_cache` | L1 epoch `Meta` | ya | tidak terpengaruh (Permission Type dan Server Script bukan topik ini); `clear_cache(doctype="DocType")` = epoch `All` |

Catatan desain: upstream membuang cache **sebelum** commit (dalam hook). Proses lain yang membaca di antara buang dan
commit mengisi ulang cache dengan nilai lama yang tidak pernah kedaluwarsa (`roles` tanpa TTL). Upstream punya celah
ini (jarang). Karat sebaiknya menjalankan pembuangan yang sama sekali lagi setelah commit (perilaku paling lambat sama
segar dengan upstream, preseden B7), karena acceptance 2 diuji dua proses (bagian 6 butir J3).

### 2.9 Sesi saat user dinonaktifkan, `user_type` berubah, atau password diganti [S]

| Pemicu | Fungsi | Sesi yang dihapus | Alasan Activity Log | Commit |
| --- | --- | --- | --- | --- |
| save User `enabled=0` (setiap save) | `LoginManager.logout(user=x)` -> `clear_sessions(x)` | semua sesi x (offset 0 karena x bukan user sesi) | "Logged In From Another Session" | per sesi `commit(chain=True)` |
| `user_type` berubah | `clear_sessions(x, force=True)` | semua sesi x | "Force Logged out by the user" | per sesi |
| password diganti, `logout_all_sessions` (bawaan 1) | `update_password` -> `clear_sessions(x, keep_current=True, force=True)` | semua sesi x kecuali sid user sesi (untuk admin yang mengganti password user lain: semua) | "Force Logged out by the user" | per sesi |
| `update_password` (halaman `/update-password`) | `logout_all_sessions or System Settings logout_on_password_reset` | sama | sama | sama |

`karat_auth::session::{clear_sessions, delete_session_hash}` sudah meniru ketiganya termasuk commit tengah dan
`logout_feed` [K source]. Yang belum ada: pemanggil di controller User, dan `LoginManager.logout(user)` untuk user
lain (cabang `user != session.user` hanya `clear_sessions`, plus `run_trigger("on_logout")` =
`karat_auth::hooks::clear_session_defaults` untuk user **sesi**).

### 2.10 My Settings / `active_sessions` (K-G2-8)

Dialog My Settings v16 (2.1 F) membutuhkan `get_timezones`, `frappe.client.get_value`/`set_value` User (simpan
controller User penuh), `change_password`, `upload_file` + `user_image`, dan `set_session_default_values`. Tabel sesi
(`active_sessions`) hanya ada di form penuh ("View Full Profile"). Selain `active_sessions` (2.2), form penuh membutuhkan: muat dokumen User dengan child virtual (Karat
`load.rs:116` sekarang D-4 **sebelum** cek izin, jadi `getdoc User Administrator` sebagai user terbatas menjawab 501,
oracle 403 [O][K]); `onload` lewat registri controller; `get_timezones`; `frappe.apps.get_apps`; simpan dokumen
sendiri (controller User `Ported`); `clear_session` (POST ber-rate-limit, `delete_session(sid_hash, reason="Force
Logged out by the user", user=session.user)` hanya bila sid milik user sesi, lalu `frappe.toast("Successfully signed
out")`: realtime/`msgprint` alert [V]; GET dengan sid asing -> `{}` [O]). REST `GET /api/resource/User/<self>` juga
memuat `active_sessions` [O].

### 2.11 Email selamat datang, reset password, dan Email Account (M6)

Oracle tidak punya Email Account, `mail_server`, maupun `mute_emails` [O DB/config], jadi
`EmailAccount.find_outgoing(_raise_error=True)` melempar `OutgoingEmailError`.

- Insert User dengan `send_welcome_email=1` (bawaan JSON 1; form baru mencentangnya): `send_welcome_mail_to_user` ->
  **`_reset_password()` lebih dulu** (`db_set("reset_password_key", sha256(generate_hash()))`,
  `db_set("last_reset_password_key_generated_on", now)`: tertulis walau email gagal) -> subject "Welcome to
  {site_name}" atau "Complete Registration" (hook `welcome_email` tidak ada di frappe) -> `send_login_mail`
  (`enabled` 0 -> keluar) -> `frappe.sendmail(..., delayed=None)` -> `QueueBuilder.process(send_now=True)` ->
  `as_dict` -> `get_outgoing_email_account` -> `OutgoingEmailError`. Ditangkap `send_password_notification`:
  `frappe.clear_last_message()` (membuang msgprint throw itu), `msgprint("Please setup default outgoing Email Account
  from Settings > Email Account", alert=True)`, `self.log_error("Unable to send new password notification")` ->
  **Error Log** (`method` = judul, `error` = traceback Python `get_traceback(with_context=True)`, `reference_doctype`
  "User", `reference_name`, `trace_id`, `metadata`, `fingerprint`). Save tetap berhasil. [S][V]
- Ada Email Account keluar: Email Queue dibuat dan dikirim sekarang (`send_now`), M6 (`SPEC.md:370`, `:412`).
- `set_new_password` (update dengan password baru): Notification Log ke user target lewat
  `enqueue_create_notification` (job after-commit) bila pengubahnya orang lain; email "Security Alert" hanya bila
  ada Email Account `default_outgoing` (oracle: tidak).
- `reset_password` (allow_guest, POST): selalu jawaban generik msgprint judul "Password Reset"; user aktif bukan
  Administrator -> `_reset_password(send_email=True)` (db_set kunci) -> `OutgoingEmailError` -> `clear_messages()` +
  `log_error("Password reset email could not be sent", traceback)`; rate limit `password_reset_limit` (oracle 3)
  per jam.

### 2.12 Permission Log [S]

`make_perm_log(doc)` di `doc_events["*"]` `on_update` dan `after_delete` untuk kelas yang punya
`get_permission_log_options`: User, Custom DocPerm, User Permission, Role Profile, Module Profile, Custom Role, Report
(Report sudah di-port, `karat-doc/src/report.rs:make_perm_log`/`insert_perm_log`/`get_changes_diff`). Bentuk baris:
`owner`/`changed_by` = user sesi, `reference_type = for_doctype and doc.doctype`, `reference = for_document and
doc.name`, `for_doctype`/`for_document` (bawaan doctype/name dokumen), `status` "Updated" (ada `doc_before_save`),
"Added" (`flags.in_insert`), selain itu "Removed", `changes = as_json({"from": prev, "to": cur}, indent=0)`; dilewati
bila tidak ada perubahan atau `in_install`/`in_migrate`; `db_insert` langsung (nama hash). Nilai diambil dari
`doc.as_dict(no_default_fields=True, no_child_table_fields=True, no_private_properties=True)`; field Table (User
`roles`, `block_modules`) berupa list baris child tanpa field bawaan dan tanpa `parent*`, dibandingkan sebagai
`frozenset(row.items())` (bentuk yang sama sudah di-port untuk Report `roles`, `report.rs:get_changes_diff`).
User Permission dan Custom DocPerm memakai `fields=None` (semua key `as_dict` tersebut).

### 2.13 Bentuk error yang menentukan [O kecuali disebut]

- `only_for("System Manager")` gagal: 403, `{"exception": "frappe.exceptions.PermissionError", "exc_type":
  "PermissionError", "exc": "[traceback]"}` tanpa `_server_messages` (Karat sudah punya `karat_perm::roles::only_for`).
- `getdoc User Administrator` sebagai user terbatas: 403 `_server_messages` "User <strong>user_limited@example.com
  </strong> does not have doctype access via role permission for document <strong>User</strong>", `_error_message`
  "No permission for User" (Karat 501 sekarang).
- `get_perm_info(role)` dan `get_all_roles()` **tanpa cek izin**: user terbatas membaca seluruh DocPerm role `System
  Manager` (bagian 6 butir J8).

## 3. Contoh request/response nyata dari oracle

Cookie, CSRF, dan sid disamarkan. Admin login sesi lalu logout di akhir; user terbatas memakai API key fixture.

```text
# [O] get_roles_and_doctypes sebagai Administrator (dipotong)
POST /api/method/frappe.core.page.permission_manager.permission_manager.get_roles_and_doctypes
Host: oracle.localhost; Cookie: sid=<SID>; X-Frappe-CSRF-Token: <CSRF>
200 {"message":{"doctypes":[{"label":"About Us Settings","value":"About Us Settings"}, ... 243 baris],
     "roles":[{"label":"Accounts Manager","value":"Accounts Manager"}, ... {"label":"All","value":"All"},
              {"label":"Desk User","value":"Desk User"}, ... {"label":"Guest","value":"Guest"}, ... 29 baris],
     "doctype_ptype_map":{"User":["impersonate"]}}}

# [O] sebagai user_limited (Authorization: token <key>:<secret>)
403 {"exception":"frappe.exceptions.PermissionError","exc_type":"PermissionError","exc":"[\"Traceback ...
     permission_manager.py\\\", line 31, in get_roles_and_doctypes\\n    frappe.only_for(\\\"System Manager\\\") ..."]"}

# [O] get_permissions doctype=KT Simple (DocPerm standar; baris pertama dari 4)
POST ...permission_manager.get_permissions  doctype=KT Simple
200 {"message":[{"name":"rd21aa72eu","creation":"2026-12-07 00:00:00","modified":"2026-12-07 07:49:47.423756",
     "modified_by":"Administrator","owner":"Administrator","docstatus":0,"parent":"KT Simple",
     "parentfield":"permissions","parenttype":"DocType","idx":1,"permlevel":0,"role":"System Manager","match":null,
     "read":1,"write":1,"create":1,"submit":0,"cancel":0,"delete":1,"amend":0,"report":1,"export":1,"import":0,
     "share":1,"print":1,"email":1,"if_owner":0,"select":0,"mask":0,"impersonate":0,
     "linked_doctypes":["User","KT Simple"],"is_submittable":0,"in_create":0}, ...]}

# [O] get_permissions doctype=KT Series (Custom DocPerm: tanpa parentfield/parenttype, dengan _user_tags dkk.)
200 {"message":[{"name":"t6jmlib31n","creation":"2026-12-07 00:00:00","modified":"2026-12-08 00:51:17.127570",
     "modified_by":"Administrator","owner":"Administrator","docstatus":0,"idx":1,"parent":"KT Series",
     "role":"System Manager","if_owner":0,"permlevel":0,"select":0,"read":1,"write":1,"create":1,"delete":1,
     "submit":0,"cancel":0,"amend":0,"mask":0,"report":1,"export":1,"import":0,"share":1,"print":1,"email":1,
     "_user_tags":null,"_comments":null,"_assign":null,"_liked_by":null,"impersonate":0,
     "linked_doctypes":["KT Series"],"is_submittable":0,"in_create":0}, ...]}

# [O] get_permissions role=KT User: 34 baris, Custom DocPerm (KT Series) lebih dulu, lalu DocPerm
# [O] get_standard_permissions?doctype=KT Series (dari JSON di disk; hanya key bernilai 1 + role/permlevel)
200 {"message":[{"create":1,"delete":1,"email":1,"export":1,"permlevel":0,"print":1,"read":1,"report":1,
     "role":"System Manager","share":1,"write":1},{... "role":"KT User" ...}]}

# [O] get_users_with_role role=KT User
200 {"message":["user_limited@example.com","user_nosettings@example.com","user_perm@example.com",
     "user_perm2@example.com"]}           # user_disabled tidak ada (enabled=0)

# [O] get_all_roles (Administrator dan user_limited sama): urut nama, tanpa AUTOMATIC_ROLES, tanpa disabled
200 {"message":["Accounts Manager","Accounts User","Dashboard Manager","Flow User","Inbox User","KT User", ...]}

# [O] get_current_user_roles sebagai user_limited
200 {"message":["KT User","All","Guest","Desk User"]}

# [O] get_perm_info role=System Manager sebagai user_limited: 200, daftar Custom DocPerm/DocPerm lengkap (tanpa cek)

# [O] getdoc Role KT User (Administrator)
GET /api/method/frappe.desk.form.load.getdoc?doctype=Role&name=KT%20User
200 {"docs":[{"name":"KT User","owner":"Administrator","creation":"2026-12-07 07:49:46.840938",
     "modified":"2026-12-07 07:49:46.840938","modified_by":"Administrator","docstatus":0,"idx":0,
     "role_name":"KT User","disabled":0,"is_custom":0,"desk_access":1,"two_factor_auth":0,"doctype":"Role"}],
     "docinfo":{... "permissions":{"select":1,"read":1,"write":1,"create":1,"delete":1,"submit":0,"cancel":1,
     "amend":1,"print":1,"email":1,"report":1,"import":0,"export":1,"share":1}, ...},"_link_titles":{}}

# [O] getdoc Custom DocPerm t6jo83rihn dan getdoc User Permission t6j42j44d9: 200, docs[0] berisi semua kolom,
#     docinfo standar, _link_titles {}, tanpa __onload

# [O] getdoc User user_limited@example.com sebagai Administrator: roles 1 baris (Has Role KT User),
#     social_logins (provider frappe, userid 39 hex), active_sessions [] (bukan user sesi),
#     __onload {"all_modules":["Automation","Build","Contacts","Core","Custom","Data","Desk","Email","Flow","Geo",
#     "Integrations","Karat Fixtures","Karat Fixtures V4","Printing","Private","Studio","System","Users",
#     "Website","Workflow"]}, api_key "ktlimitedkey001", api_secret "***************",
#     docinfo.share_logs: Comment Shared "Administrator shared this document with User Terbatas",
#     docinfo.shared: DocShare rdgjkho35u read/write/share 1, notify_by_email 1

# [O] getdoc User user_limited@example.com sebagai user_limited (API key): roles [] (permlevel 1 dibuang),
#     tanpa user_type/api_key/api_secret/__onload; active_sessions:
  {"name":"07592b4f...cef289","owner":"user_limited@example.com","modified_by":"user_limited@example.com",
   "docstatus":0,"idx":1,"id":"0759**********","is_current":0,"ip_address":"10.0.2.1","user_agent":"curl/7.81.0",
   "session_created":"2026-12-13 16:08:37.872666","last_updated":"2026-12-13 16:08:38.936362",
   "parent":"user_limited@example.com","parentfield":"active_sessions","parenttype":"User",
   "doctype":"User Session Display"}
#     docinfo.permissions {"if_owner":{},"has_if_owner_enabled":false,"select":1,"read":0,"write":0,...,"impersonate":0}

# [O] getdoc User Administrator sebagai user_limited
403 {"exc_type":"PermissionError","_server_messages":"[\"{\\\"message\\\":\\\"User <strong>user_limited@example.com
     </strong> does not have doctype access via role permission for document <strong>User</strong>\\\", ...}\"]",
     "_error_message":"No permission for User"}

# [O] search_link applicable_for (query get_applicable_for_doctype_list, filters {"doctype":"KT Simple"}, page 10)
200 {"message":[{"value":"Comment","description":"","label":"Comment"},{"value":"KT Attach",...},
     {"value":"KT Parent",...},{"value":"KT Rule V4",...},{"value":"KT Simple",...},{"value":"KT Types",...},
     {"value":"KT Validate",...},{"value":"KT Validate Tag",...},{"value":"KT Validate Tag",...},
     {"value":"Tag Link",...}]}        # duplikat dipertahankan

# [O] check_applicable_doc_perm user=user_perm doctype=KT Simple docname=kt-simple-seed-1 (apply_to_all)
200 {"message":["KT Link V4","KT Attach","KT Validate","KT Types","KT Parent","KT Rule V4","User Permission",
     "Comment","Tag Link"]}            # kunci dict get_linked_doctypes (urutan dict)

# [O] get_user_permission_list allow=KT Simple (3 baris; full_name "User Permission" = nama fixture user_perm)
200 {"message":[{"name":"rdjrrcek6d","user":"user_perm@example.com","for_value":"kt-simple-seed-1",
     "applicable_for":null,"apply_to_all_doctypes":1,"full_name":"User Permission","user_image":null}, ...]}

# [O] frappe.desk.reportview.get_list Has Role {role: KT User, parenttype: User} fields [parent] parent_doctype User
200 {"message":[{"parent":"user_perm@example.com"},{"parent":"user_limited@example.com"},
     {"parent":"user_nosettings@example.com"},{"parent":"user_perm2@example.com"},
     {"parent":"user_disabled@example.com"}]}     # Karat sama [K]

# [O] reportview.get_list User fields [name] sebagai user_limited: 6 baris tanpa Administrator/Guest (PQC),
#     berkat hak select Desk User. Karat sama [K].

# [O] clear_session?sid_hash=deadbeef (GET, user_limited): 200 {}
# [O] frappe.apps.get_apps (Administrator): 200 {"message":[]}
# [O] get_timezones: 200 {"message":{"timezones":["Africa/Abidjan", ... pytz.common_timezones terurut]}}
# [O] test_password_strength new_password=abc: 200 {"message":{"guesses":13.0,"guesses_log10":1.1139...,
#     "sequence":[{"pattern":"sequence",...}],"calc_time":"0:00:0.000202","crack_times_seconds":{...},
#     "crack_times_display":{...},"score":0,"feedback":{"suggestions":["Avoid sequences like abc or 6543 as they
#     are easy to guess"],"password_policy_validation_passed":false}}}
```

`bench console` (tanpa tulisan) [O]: SQL `get_user_permission_list` = `SELECT `tabUser Permission`.`name`, ...,
`tabUser`.`full_name`,`tabUser`.`user_image` FROM `tabUser Permission` LEFT JOIN `tabUser` ON `tabUser
Permission`.`user`=`tabUser`.`name` WHERE `tabUser Permission`.`allow`='KT Simple' ...` (dugaan bug `full_name`
dibatalkan: nama lengkap fixture `user_perm` memang "User Permission").

Jalur tulis (insert/save User, Role, Custom DocPerm, User Permission, `add`/`update`/`remove`/`reset`,
`change_password`, `generate_keys`, `clear_session` sid sendiri, `reset_password`) **tidak** diuji di oracle hidup;
semuanya [S][V]. Request tulis yang diharapkan ditolak cek izin sebelum menyentuh data (insert User sebagai
user_limited, `generate_keys` sebagai user_limited) juga tidak dijalankan karena ditolak pengklasifikasi aksi sesi
riset ini; bentuknya diturunkan dari `check_permission("create")`/`only_for` [S][V].

## 4. Keadaan Karat sekarang

### 4.1 Sudah nyata [K]

- Baca: `getdoctype` User/Role/User Permission, `getpage permission-manager`, `reportview.get`/`get_list` User dan Has
  Role (termasuk PQC User), `search_link` Role tanpa query, `get_current_user_permissions`, `user_query` (registri
  query), `frappe.client.get_list` User Permission.
- Permission baca/tulis M2/M3: `karat_perm::get_roles` (Redis `roles`), `get_user_permissions` (Redis
  `user_permissions`), hook `has_permission`/PQC User (`karat_perm::hooks::core`), `only_for`, meta dengan Custom
  DocPerm, `perm_write::validate_higher_perm_levels` (termasuk reset field Table permlevel tinggi).
- Infrastruktur yang dipakai ulang: `karat_auth::session::{clear_user_cache, clear_sessions,
  get_sessions_to_clear, delete_session_hash}`, `karat_auth::user::clear_user_info_cache` (B7),
  `karat_auth::hooks::{clear_session_defaults, clear_default}`, `karat_auth::apps::get_apps` (belum terdaftar sebagai
  method), `karat_meta::cache::clear_doctype_cache`, `karat_doc::notification_settings::create_notification_settings`,
  `karat_doc::report::{insert_perm_log, get_changes_diff}` (hanya bentuk `fields: &[&str]`), `comment.rs`
  (`add_comment` Attachment), `AfterCommit::{Realtime, Job, Invalidate::Keys}`, `publish_realtime`, penjaga
  `guard.rs` Source::UserType.

### 4.2 Stub dan D-4 yang menyentuh area ini

| ID | Isi yang relevan | Teramati [K] |
| --- | --- | --- |
| S-DOC-12 | User/Role/Has Role/Custom DocPerm/User Permission/DocShare `Unported`: `getdoc` 501 "getdoc <DT> (onload controller Python)", simpan 501 "simpan <DT> (controller Python)"; `make_perm_log` DocType inti ber-`perm_log` 501; `load.rs:116` child virtual 501; muat dokumen DocType `DocType` 501 | `getdoc Role` 501, `getdoc Custom DocPerm` 501, `getdoc User Permission` 501, `frappe.client.save` User/Role 501, `insert` UP 501, `set_value` Custom DocPerm 501 |
| S-DOC-16 | field/child virtual di `as_dict`, baris child virtual saat simpan; jangkar M7 | `getdoc User` 501 "child table virtual User.active_sessions", REST GET User 501 |
| S-HTTP-02 | method belum di-port: `get_timezones`, `get_all_roles`, `get_current_user_roles`, `get_perm_info`, `test_password_strength`, `clear_session`, `generate_keys`, `change_password`, `reset_password`, `update_password`, `frappe.apps.get_apps`, semua `permission_manager.*`, `check_applicable_doc_perm`, `get_user_permission_list`, `add_user_permissions`, `clear_user_permissions`, `frappe.share.get_users`, `frappe.desk.form.linked_with.get_linked_doctypes` | semuanya 501 "method ..." |
| S-DESK-02 | query `role_query`, `get_applicable_for_doctype_list`, `get_user_linked_doctypes` | `search_link` applicable_for 501 |
| S-DOC-08 | User punya `in_global_search` dan `show_name_in_global_search`; Contact juga: simpan D-4 sampai global search | belum terjangkau (controller lebih dulu 501) |
| S-WWW-12 (a) | `/update-password` (tautan dari email reset dan `/me`) D-4, jangkar M5 FR-DESK-9 | - |
| S-PERM-01 | hook User sudah di-port; User Invitation M5 | - |
| S-AUTH-10 | `clear_expired_sessions` scheduler (topik jobs) | - |
| S-DOC-17 | Error Log berisi traceback (jalur `log_error`) | - |
| S-HTTP-12 | Error Log untuk status >= 500 | - |

### 4.3 Salah atau berisiko

1. `getdoc User <lain>` sebagai user terbatas menjawab 501 (D-4 child virtual) padahal oracle 403: D-4 dicek sebelum
   izin (`load.rs:116`, sudah dicatat handoff-s13). Fail-closed, tidak bocor, tetapi beda status.
2. `form/load.rs:getdoc` hanya memanggil `run_onload` kosong untuk status yang `allows(Use::Load)`; `Ported` dengan
   `onload` di manifest (User) akan **diam-diam** melewati `onload` begitu User dipromosikan. Wajib diganti dispatch
   `Event::Onload` lewat registri (D-4 bila manifest punya hook `onload` yang tidak diklaim).
3. `make_perm_log` hanya Report; `insert_perm_log` tidak menerima `for_doctype`/`for_document` dan `fields=None`.
4. `clear_doctype_cache` belum mengulang pembuangan setelah commit/rollback (komentar fungsinya sendiri).
5. Tidak ada `set_default`/`add_default` (DefaultValue insert) di Karat; dibutuhkan `User.on_update` (`time_zone`).
6. `karat-jobs` masih kerangka (3 baris): `frappe.enqueue(create_contact)` dan `enqueue_create_notification` belum
   punya tujuan selain `AfterCommit::Job` in-process (DEV-29).

## 5. Kebutuhan M5

### 5.1 Wajib nyata

Acuan: FR-DESK-9 (`SPEC.md:357`), tabel controller M5 (`SPEC.md:411`), acceptance 2 (`SPEC.md:559`), K-G2-8
(`docs/m4/decisions.md` K-GATE2-9), FR-PERM-1..7 tetap benar setelah perubahan.

| # | Butir | Alasan / acuan |
| --- | --- | --- |
| W1 | Controller **User** `Ported`: `__setup__` (`ignore_save_passwords`), `before_naming`, `autoname`, `before_insert` (throttle), `validate` lengkap (2.2 langkah 6, kecuali cabang yang di-D-4 di 5.2), `db_insert` override (retry username), `after_insert`, `on_update` lengkap, `onload`; `populate_role_profile_roles` (method kelas) | acceptance 2, `SPEC.md:411`; ADR 0004 butir 7 dan varian D+ (`DocFlags::ignore_save_passwords` wajib sebelum promosi) |
| W2 | `active_sessions` (child virtual `User Session Display`) di muat dokumen, `as_dict`, REST GET, `frappe.client.get`, dan diabaikan saat simpan (`update_child_table` lewat `df.is_virtual`) | K-G2-8 (keputusan Gate 2, pengecualian jangkar M7 S-DOC-16 untuk satu child ini) |
| W3 | `getdoc` memanggil `onload` lewat registri untuk `Ported`; D-4 bila manifest punya `onload` yang tidak diklaim | bagian 4.3 butir 2 (tanpa ini promosi User diam-diam salah) |
| W4 | `getdoc`/muat dokumen: izin dicek sebelum D-4 child virtual (403 seperti oracle) | bagian 4.3 butir 1; preseden fail-closed tetap |
| W5 | Controller **Role** `Ported`: `validate` (disable_role + `frappe.clear_cache()` penuh, `set_desk_properties`, `validate_homepage`), `after_insert`, `on_update` (`update_user_type_on_change`); `replicate_role` | acceptance 2 (membuat role), `SPEC.md:411` |
| W6 | **Has Role**: `before_insert` untuk insert berdiri sendiri (status `Ported` dengan satu event); tidak berjalan untuk child yang ikut induk | `SPEC.md:411` |
| W7 | **Custom DocPerm** `Ported`: `on_update` (`clear_doctype_cache(parent)`), Permission Log `for_doctype/for_document`; dan `permission_manager.*` (8 method) + `permissions.py` (`setup_custom_perms`, `copy_perms`, `add_permission`, `update_permission_property`, `reset_perms`, `get_all_perms`, `get_linked_doctypes`) + `validate_permissions_for_doctype` sempit (baca header DocType + baris DocPerm, `validate_permissions`, `db_update` baris DocPerm, `clear_permissions_cache`) | FR-DESK-9 "Role Permission"; acceptance 2 "permission-nya langsung berlaku" |
| W8 | **User Permission** `Ported`: `validate` (duplikat, default), `on_update`/`on_trash` (Redis + realtime after-commit), Permission Log semua field; endpoint `get_applicable_for_doctype_list` (registri query S-DESK-02), `check_applicable_doc_perm`, `get_user_permission_list`, `add_user_permissions`, `clear_user_permissions`, `frappe.desk.form.linked_with.get_linked_doctypes` (cache Redis `linked_doctypes`) | FR-DESK-9 "User Permission dari form user" |
| W9 | **DocShare** `Ported` (minimal yang diseret `share_with_self`: `validate`, `after_insert` Comment `Shared`, `on_trash` Comment `Unshared`, `no_feed_on_delete`); satu pemilik bersama topik timeline (FR-DESK-7) | `SPEC.md:411`; insert User selalu membuat DocShare |
| W10 | `make_perm_log` umum: `insert_perm_log(doc, before, for_doctype, for_document, fields: Option<...>)` untuk User, Custom DocPerm, User Permission (dan Report yang sudah ada); `after_delete` | `doc_events["*"]`; dbdiff `tabPermission Log` |
| W11 | Invalidasi cache tabel 2.8: `clear_user_cache` di `User.on_update` + pengulangan setelah commit; `clear_user_info_cache` (B7) after-commit/after-rollback; `clear_doctype_cache` + pengulangan after-commit/rollback; fungsi baru `clear_user_cache_all`, `clear_global_cache`, `clear_site_cache` (tanpa `FLUSHALL`); `hdel roles Administrator`; `hdel user_permissions` | acceptance 2 dua proses (8021/8023) |
| W12 | Sesi: `LoginManager.logout(user=x)` cabang user lain (`run_trigger("on_logout")` + `clear_sessions(x)`), `clear_sessions(force)` saat `user_type` berubah, `update_password` + `clear_sessions(keep_current, force)`, commit tengah save seperti upstream | 2.9; user nonaktif harus kehilangan sesi |
| W13 | Method User: `get_timezones` (daftar `pytz.common_timezones` oracle sebagai data terbangkit), `get_all_roles`, `get_current_user_roles`, `get_perm_info`, `get_module_profile`, `switch_theme`, `clear_session` (rate limit POST 10/jam), `change_password`, `generate_keys` (butuh FR-AUTH-6 untuk `api_secret`), `has_email_account`, `get_email_awaiting`, `verify_password`; `frappe.apps.get_apps` (port internal sudah ada);
`set_session_default_values` (tab dialog My Settings, `set_user_default` per entri, `except Exception: return` = None) | alur Desk A, F, G |
| W14 | Password Desk: `password_strength_test`/`test_password_strength` (`zxcvbn`; oracle `enable_password_policy=1`), `_update_password` (`__Auth` pbkdf2, FR-AUTH-5 sudah ada), `handle_password_test_fail` | acceptance 2 butuh user baru bisa login (admin memberi password lewat form atau Change Password) |
| W15 | `frappe.defaults.set_default`/`add_default`/`clear_default(key, parent)` (DefaultValue insert, `defaults::<parent>` dibuang) | `User.on_update` `time_zone`, `language` |
| W16 | Jalur email selamat datang tanpa Email Account: `_reset_password` db_set, alert "Please setup default outgoing Email Account...", Error Log "Unable to send new password notification" (isi `error` Karat: DEV baru, 6 butir J6); ada Email Account keluar -> D-4 (Email Queue M6) | `send_welcome_email` bawaan 1: tanpa ini acceptance 2 dengan form bawaan D-4 |
| W17 | Job `create_contact` (FR-JOB-1 `enqueue_after_commit`, antrean `default`) dan controller Contact sempit `Ported` (`autoname`, `validate`; handler `doc_events["Contact"]` Google Contacts sebagai no-op bersyarat dengan pagar `Google Contacts` ada); `enqueue_create_notification` (Notification Log, password diganti orang lain) | `User.on_update` selalu meng-enqueue; DocType di luar tabel SPEC boleh masuk karena acceptance membutuhkannya (ADR 0004 butir 8, dicatat di laporan M5) |
| W18 | Global search antrean (`update_global_search` -> Redis `global_search_queue`, job `sync_global_search` 15 menit) untuk User dan Contact: pecahan S-DOC-08 | User punya `in_global_search`; milik topik jobs/scheduler (FR-JOB-1/3), prasyarat W1 |
| W19 | `/update-password` (S-WWW-12 a) dan `update_password` method: tautan email reset/selamat datang; tanpa Email Account tautan tidak pernah terkirim, tetapi `/me` menautkannya | S-WWW-12 (a) jangkar M5 FR-DESK-9 |

### 5.2 Boleh ditunda (tetap D-4 berjangkar)

| Butir | Milestone | Jangkar | Alasan |
| --- | --- | --- | --- |
| Hapus User (`on_trash`: ToDo, Event, OAuth, Token Cache, Workflow Action, List Filter, Custom Sidebar, Dock, Note, User Invitation, `validate_no_pending_owner_sweep` membaca antrean RQ) | M6 | `SPEC.md:412` (Workflow Action, Email), `SPEC.md:566` | Tidak dibutuhkan acceptance 2; menyeret DocType M6 dan antrean RQ. **Catatan**: `SPEC.md:411` mendaftar User di M5; usul jadikan baris stub baru berjangkar `SPEC.md:566` (M6 "controller inti kelompok M6" tidak memuat User) atau pengecualian biaya bernama -> butuh keputusan (bagian 9 pertanyaan P2) |
| Rename User (`before_rename`, `after_rename`, `rewrite_owner_fields`) dan Role | M7 | `SPEC.md:82` | rename M7 |
| User Type non-standar (`set_roles_and_modules_based_on_user_type`, `apply_permissions_for_non_standard_user_type`) | Saat app | `docs/m1/decisions.md:23` (D-12) | fixture tanpa User Type kustom; pagar Source::UserType sudah ada |
| Email nyata (welcome/reset/security alert, Email Queue, Email Template) bila ada Email Account keluar | M6 | `SPEC.md:370` (FR-JOB-4), `SPEC.md:412` | Email Queue M6 |
| `impersonate` (Activity Log, Notification Log, `login_manager.impersonate`, sesi ber-`impersonated_by`) | M5 (bagian FR-DESK-9) atau ditunda dengan keputusan | `SPEC.md:357` (FR-DESK-9 sendiri M5, jadi tidak ada jangkar sah sesudah M5) | tombol form User untuk System Manager ber-hak `impersonate`; usul ditunda sebagai pengecualian biaya bernama baru, butuh keputusan user (8.3 P4) |
| `sign_up` cabang signup aktif (Website User, `Portal Settings.default_role`, `redirect_after_login`, email selamat datang) | M6 | `SPEC.md:412` (Email Queue, Email Account) | koreksi G4-fix-u (K-M5-72): jawaban `1`/`2` bergantung `user.flags.email_sent`; cabang `disable_signup` di-port (417 "Sign Up is disabled"); jangkar lama `SPEC.md:81` tidak memuat `sign_up` |
| `set_first_password`/`needs_password_setup`, LDAP reset, `reset_otp_secret` | M7 | `SPEC.md:81` (2FA, OAuth, social login) | bukan jalur Desk admin |
| `bulk_add_roles`/`bulk_remove_roles` > 20 user (enqueue `long`) | M5 bila FR-JOB-1 siap; selain itu D-4 | `SPEC.md:367` | jalur <= 20 user cukup `add_roles` sinkron |
| Role Profile / Module Profile controller (`autoname`, `on_update`, `onload`) | M6 | `SPEC.md:412` (tidak terdaftar) atau Saat app | fixture tanpa profil; `populate_role_profile_roles` tanpa profil no-op |
| `get_standard_permissions` untuk DocType standar app lain | nyata untuk frappe dan `karat_fixtures` (baca JSON di `KARAT_APPS`) | - | source app sudah tersedia `var/apps` |
| `validate_permission_for_all_role` cabang DocType kustom | M6 | `SPEC.md:360` (FR-DESK-10 DocType kustom) | fixture tanpa DocType kustom |
| Notifikasi `notify_assignment` (notify=1) | M5 timeline | `SPEC.md:355` | milik topik timeline |

### 5.3 Baris stub yang berubah

| ID | Perubahan |
| --- | --- |
| S-DOC-12 | Bagian M5 menyempit: User, Role, Has Role, Custom DocPerm, User Permission, DocShare (dan Contact sempit) keluar dari "`Unported`"; "child table virtual" untuk `User.active_sessions` keluar; "muat dokumen DocType `DocType`" tetap (W7 memakai pembaca sempit, bukan muat dokumen); `make_perm_log` DocType inti: sisa Role Profile/Module Profile/Custom Role |
| S-DOC-16 | Tulis ulang: pengecualian `User.active_sessions` nyata (K-G2-8); sisa field/child virtual tetap M7 `SPEC.md:83` |
| S-HTTP-02 | Daftar "keluar dari jalur ini" bertambah method W8, W13, W14, `permission_manager.*`, `frappe.apps.get_apps` |
| S-DESK-02 | `role_query` dan `get_applicable_for_doctype_list` keluar; `get_user_linked_doctypes` (User Type, Saat app) tetap |
| S-WWW-12 | Bagian (a) `/update-password` dihapus bila W19 dikerjakan |
| S-DOC-08 | Pecahan global search User/Contact (milik topik jobs) |
| Baru (usul) | `S-DOC-2x` hapus/rename User (5.2 baris 1-2) bila P2 memilih baris stub; `S-AUTH-1x` `impersonate`; jalur email saat ada Email Account keluar (bisa digabung baris email M6 yang sudah ada bila ada) |

### 5.4 Kebutuhan fixture v5

Tambahan (snapshot oracle baru; semua di modul fixture, tanpa logika controller):

1. `user_sysmgr@example.com` (System Manager + KT User, password `Karat#Test1`, API key) untuk cabang
   non-Administrator yang berbeda: `get_roles_and_doctypes` (tanpa AUTOMATIC_ROLES), `get_permissions` (tanpa role
   `is_custom`), `validate_higher_perm_levels` berjalan (Administrator dilewati), `validate_permission_for_all_role`,
   `has_access_to_edit_user`, Permission Log `changed_by` bukan Administrator.
2. Role `KT Manager` (`desk_access` 1, tanpa user, tanpa DocPerm) dan Role `KT Custom Role` (`is_custom` 1) untuk
   `add`/`update`/`remove` dan saringan role kustom tanpa menyentuh `KT User`.
3. DocType `KT Perm Target` (hash, permlevel 0 dan 1, submittable? tidak; satu Link ke KT Simple untuk
   `get_linked_doctypes`) tanpa Custom DocPerm, khusus skenario Role Permission Manager `isolation: reset`.
4. Opsional: baris `Session Default` (ref_doctype `KT Simple`) di `Session Default Settings` + DefaultValue
   Administrator `kt_simple` untuk meniru bug 6 butir J2 (disable user lain membuang default sesi admin).
5. Opsional: Role Profile `KT Profile` (role `KT User`) untuk `populate_role_profile_roles`.
6. Jangan menambah Email Account (jalur `OutgoingEmailError` adalah keadaan yang diuji).

### 5.5 Kebutuhan harness

- **Isolasi**: semua skenario tulis User/Role/Has Role/Custom DocPerm/User Permission/`permission_manager` di
  `isolation: reset` (jendela eksklusif berpemulihan; penjaga counter juga menghitung baris User Permission).
  Skenario baca boleh `shared` di oracle hidup (bagian 7.2).
- **Masker dbdiff** (`scenarios/write/dbdiff.yaml`): `tabUser.reset_password_key`,
  `last_reset_password_key_generated_on`, `last_password_reset_date`; `tabUser Social Login.userid` (acak 39);
  `__Auth.password` (salt pbkdf2) dan `api_secret` terenkripsi (pakai `decrypt` yang ada); `tabError Log.error`,
  `fingerprint`, `trace_id`, `metadata` (DEV baru J6); `tabPermission Log.changes` stabil kecuali nama hash di dalam
  baris child (`name` Has Role tidak ikut karena `no_default_fields`, perlu dicek [V]); `tabContact.name` bisa
  ber-sufiks `append_number_if_name_exists`; `tabSessions`/`tabActivity Log` logout.
- **Job oracle**: `create_contact` berjalan di worker RQ oracle setelah commit; langkah sesudah save User memakai
  `settle` (mekanisme `write/harness/settle_job`) sebelum `db_check` Contact. Karat: job FR-JOB-1 (atau
  `AfterCommit::Job` in-process sampai worker ada, DEV-29).
- **Antrean global search**: Redis oracle `global_search_queue` tidak boleh disentuh; dbdiff `__global_search`
  hanya setelah `sync_global_search` (scheduler 15 menit), jadi skenario tidak menunggu scheduler: bandingkan
  `__global_search` tidak berubah dalam skenario dan biarkan topik jobs menguji sinkronnya.
- **Dua proses**: acceptance 2 diuji E2E dengan Karat A (8021) dan B (8023): admin mengubah role/User Permission/
  Custom DocPerm di A, user target bekerja di B (H9 tetap). Difftest `parallel` tidak perlu varian baru.
- **Normalisasi**: `linked_doctypes` (urutan set Python, stabil per proses oracle tetapi bukan urutan sisip
  [O 12x]) dan `get_users_with_role` (tanpa ORDER BY, stabil [O 8x]) dibandingkan `unordered`; `active_sessions`
  hanya bentuk (sid, IP, waktu berbeda per sisi): `unordered` + masker `<SID_HASH>` (sudah ada) untuk `name`, masker
  baru untuk `id` (`^[0-9a-f]{4}\*{10}$`).
- **Rate limit**: `clear_session` POST (10/jam) dan `reset_password` (3/jam per user? per IP [V]) memakai Redis;
  skenario memakai variasi `${uniq}` dan menghindari mengulang dalam satu jam di oracle.

## 6. Jebakan, kasus tepi, bug upstream

Keamanan memakai preseden fail-safe DEV-25/42/45/46: bug yang membuka akses tidak ditiru; bug yang hanya membatasi
atau mengubah tampilan ditiru.

| # | Temuan | Bukti | Usul |
| --- | --- | --- | --- |
| J1 | Commit nyata di tengah save User: `delete_session` memanggil `frappe.db.commit(chain=True)`; hook controller tidak dibungkus `_disable_transaction_control` (hanya handler `doc_events`). Terjadi saat menonaktifkan user bersesi, `user_type` berubah, atau password diganti dengan `logout_all_sessions`. Bila langkah sesudahnya gagal, sebagian tulisan sudah commit | [S] `model/document.py:1955-1968`, `sessions.py:126` | Tiru (`delete_session_hash` sudah commit tengah); `ctx.flush_after_commit` di titik itu (M4-D10). Uji DB: save yang gagal setelah logout menyisakan baris yang sudah commit |
| J2 | `check_enable_disable` memanggil `login_manager.logout(user=x)` yang menjalankan `run_trigger("on_logout")` = `clear_session_defaults` milik **user sesi** (admin), bukan x; berjalan di setiap save selama nonaktif | [S] `user.py:399-400`, `auth.py:logout`, `session_default_settings.py` | Tiru (efek terlihat di DefaultValue admin bila ada Session Default; fixture opsional 5.4 butir 4) |
| J3 | Pembuangan cache sebelum commit (`frappe.clear_cache(user)`, `hdel user_permissions`): proses lain yang membaca di sela itu mengisi ulang dengan nilai lama (tanpa TTL untuk `roles`) | [S] | Jalankan pembuangan yang sama lagi setelah commit (tanpa beda yang bisa diamati selain lebih segar; preseden B7). Catat di `docs/m5/decisions` bukan DEV |
| J4 | `frappe.clear_cache()` penuh (Role nonaktif, `clear_user_permissions`) menghapus hash `session`: sesi semua user jatuh ke `tabSessions` (masih login), cache info B7 hilang | [S] `cache_manager.py:316-321` | Tiru dengan `delete_keys("<db>|*")` minus padanan `persistent_cache_keys`; jangan `FLUSHALL` |
| J5 | Role form v16 "Add User" mengambil dokumen User utuh lalu `frappe.client.save`: dokumen membawa `active_sessions` (bila user target = user sesi) dan field Password bertopeng. Upstream mengabaikan baris child virtual; Karat sekarang D-4 (S-DOC-16 "baris child virtual saat simpan") | [S] `role.js` `save_roles_on_doc`, `model/document.py:896-900` | W2: abaikan baris `active_sessions` saat simpan seperti upstream |
| J6 | Error Log berisi traceback Python (`error`), `fingerprint` (hash frame Python), `metadata`, `trace_id`: Karat tidak bisa menghasilkan isi yang sama | [S] `utils/error.py:37-97` | **DEV baru**: Karat menulis Error Log dengan `method`, `reference_doctype`, `reference_name` sama dan `error` berbentuk "Traceback (Karat)" + rantai error Rust; dbdiff memasker 4 kolom. Koordinasi dengan pemilik Error Log/FR-JOB-2 (satu DEV untuk semua `log_error`) |
| J7 | `_reset_password` menulis `reset_password_key` sebelum email gagal; kunci tetap tersimpan walau email tidak terkirim (dan `reset_password` mengembalikan jawaban generik) | [S] `user.py:528-544`, `1415-1442` | Tiru |
| J8 | `get_perm_info(role)` dan `get_all_roles()` whitelisted tanpa cek izin: semua user Desk (dan Website User yang login) bisa membaca matriks DocPerm/Custom DocPerm role apa pun | [O] `lim_l10` 200 untuk role System Manager | Kebocoran baca konfigurasi, bukan eskalasi. Usul: **tiru** (Desk RoleEditor memanggilnya; pembatasan akan mengubah perilaku terlihat) dan catat sebagai temuan keamanan untuk laporan GHSA user (tanpa DEV); keputusan user bila ingin fail-safe (P3) |
| J9 | `validate_permissions_for_doctype` memvalidasi baris **DocPerm standar**, bukan Custom DocPerm yang baru diubah, jadi aturan "Cancel tanpa Submit", "Import tanpa Create", "level 0 dulu" tidak ditegakkan untuk perubahan lewat Permission Manager; sebaliknya pelanggaran di DocPerm standar menggagalkan semua `add`/`update` DocType itu | [S] `doctype.py:1949-1958`, `1970-2104` | Tiru (tidak membuka akses selain yang admin set sendiri) |
| J10 | `update`: `value == "1" and if_owner == "1"` dibandingkan sebagai string; argumen JSON numerik (`value: 1`) melewati larangan Report + If Owner. `update_permission_property` mencari Custom DocPerm tanpa `if_owner`: dua aturan role+level (if_owner 0 dan 1) -> yang diubah baris terbaru (`ORDER BY creation DESC`, [O console]), bukan baris yang dicentang | [S] `permission_manager.py:146`, `permissions.py:689-694` | Tiru keduanya (bukan eskalasi di luar wewenang System Manager). Tipe argumen `value: str \| int \| None` lewat validasi tipe whitelist v16: int tetap int |
| J11 | `remove` tanpa aturan tersisa: throw "There must be atleast one permission rule." setelah salinan `setup_custom_perms` dan hapus; rollback membatalkan semuanya | [S] | Tiru; uji status 417 + dbdiff kosong |
| J12 | `validate_user_permission` memakai `applicable_for: cstr(applicable_for)` (`""`); dugaan awal "NULL lolos sebagai bukan duplikat" **dibatalkan**: engine v16 menerjemahkan `= ''` menjadi `IS NULL OR = ''` | [O console] | Pastikan filter `""` di `karat_db::query` menghasilkan bentuk yang sama (sudah di-port M2 untuk `get_all`; tambah uji DB duplikat) |
| J13 | `get_applicable_for_doctype_list` memotong `[start:page_len]` (halaman 2 kosong) dan mempertahankan duplikat child | [O] a13 | Tiru |
| J14 | `get_users_with_role` dan `HasRole.before_insert` tidak menyaring `parenttype`: baris Has Role milik Page/Report bernama sama dengan user ikut terhitung | [S] | Tiru (hanya daftar/validasi) |
| J15 | `throttle_user_creation`: > 60 user dibuat dalam 60 detik -> "Throttled"; uji massal harus di bawah batas | [S] | Tiru; uji unit dengan `get_creation_count` palsu |
| J16 | Email kosong saat insert User -> `AttributeError` di `autoname` (500) sebelum MandatoryError | [S][V] | Tiru (500 `AttributeError: 'NoneType' object has no attribute 'strip'`) bila oracle jendela gerbang mengonfirmasi |
| J17 | `check_roles_added` dievaluasi sebelum `set_system_user`, memakai `user_type` bawaan "System User": pesan "No Roles Specified" muncul untuk user baru tanpa role, padahal user akhirnya Website User | [S] `user.py:246-247` | Tiru |
| J18 | `validate_username` saat username bentrok untuk System User: msgprint "Username {0} already exists" dan "Suggested Username: ..." lalu username dikosongkan (bukan error) | [S] | Tiru urutan pesan |
| J19 | `has_value_changed` dokumen baru selalu True: insert User menjalankan cabang `enabled`, `user_type` (`clear_sessions` tanpa sesi), `language`; insert Role menjalankan `update_user_type_on_change` (no-op) | [S] `model/document.py:has_value_changed` | Tiru |
| J20 | Penyimpanan User oleh user terbatas atas dirinya (My Settings): field permlevel 1 (`roles`, `user_type`, `api_key`, `restrict_ip`, ...) dikembalikan ke nilai DB oleh `validate_higher_perm_levels`, lalu `validate`/`set_system_user` menghitung `user_type` dari role DB. **Keamanan**: eskalasi role lewat My Settings harus tetap mustahil; uji wajib di Karat (DB test + skenario reset) | [S] `model/document.py:1294-1322` | Tiru persis; tambah uji negatif `roles: [System Manager]` dari user terbatas |
| J21 | `active_sessions` hanya untuk `name == session.user` (komentar "sec"); bila Karat salah membandingkan (mis. dengan pemilik share), sesi user lain bocor | [S] | Uji negatif: admin membuka user lain -> `[]` [O]; user terbatas tidak bisa membuka User lain (403) |
| J22 | Urutan `linked_doctypes` = urutan set Python (seed hash per proses oracle; stabil 12x tetapi berubah saat oracle restart) | [O] probe2 | Karat urutan deterministik apa saja; difftest `unordered` |
| J23 | `api_secret` di getdoc admin tampil `"***************"` (15 bintang = panjang secret) | [O] a20 | FR-AUTH-6 (topik auth) |
| J24 | `send_welcome_email` default 1 dan `depends_on eval:doc.__islocal`: form baru mencentang; Quick Entry tidak menampilkan field itu tetapi nilai bawaan tetap 1 | [S] `user.json:185-191` | Tiru; E2E acceptance 2 melewati jalur J6/W16 |
| J25 | Password policy oracle aktif (`enable_password_policy=1`, skor min 2): password lemah di form User ditolak "Password requirements not met" dengan HTML saran zxcvbn. Port `zxcvbn` harus cocok skor dan teks saran (feedback dibangun frappe sendiri dari `sequence`) | [O] a25, [O DB] | Lihat 7.1 butir 8 |
| J27 | `Role.validate_homepage`: `home_page` terisi saat ada request -> `PathResolver(path).is_valid_path()` (resolver website) lalu throw "Path {0} it not a valid path" (salah ketik upstream "it"); `home_page` berubah -> `clear_routing_cache()` (kunci Redis `home_page` + cache fungsi) | [S] `website/path_resolver.py:247-249`, `router.py:313-323` | Tiru dengan resolver `karat-desk/src/www` (M4-D7); path yang resolver Karat jawab D-4 (S-WWW-12) tetap D-4 |
| J28 | Lewat My Settings (`frappe.client.set_value`) user terbatas bisa menulis field permlevel 0 dirinya: `enabled` (menonaktifkan diri sendiri = `logout` sesi sendiri, `clear_cookies`, `login_as_guest` di tengah save), `new_password` (setara `change_password`), child `defaults` (DefaultValue `parenttype="User"`, ikut `get_defaults_for`), dan child `social_logins` (provider selain `frappe` bebas diisi: relevan bagi social login M7) | [S] `user.json` permlevel, `user.py:394-405`, `974-998` | Tiru di M5; catat `social_logins` untuk analisis keamanan saat social login di-port (M7, `SPEC.md:81`) |
| J26 | `toggle_notifications` memakai `frappe.get_doc` yang menambah msgprint "not found" lalu `clear_last_message`; untuk user baru (Notification Settings belum ada saat `validate`) tidak ada pesan tersisa | [S] | Tiru urutan (pesan tidak boleh bocor ke `_server_messages`) |

## 7. Usulan desain Rust, difftest, E2E, unit test

### 7.1 Desain di atas crate yang ada

Graf dependensi yang ada memudahkan: `karat-doc` sudah bergantung pada `karat-auth`, `karat-perm`, `karat-meta`,
`karat-http`; `karat-desk` bergantung pada `karat-doc`. Controller di `karat-doc`, method whitelisted di
`karat-desk`, tanpa jembatan baru.

1. **Registri** (`karat-doc/src/controller.rs:ControllerRegistry::builtin`): `port("User", UserController)`,
   `port("Role", RoleController)`, `port("Has Role", HasRoleController)` (satu event `BeforeInsert`),
   `port("Custom DocPerm", CustomDocPermController)`, `port("User Permission", UserPermissionController)`,
   `port("DocShare", DocShareController)`, `port("Contact", ContactController)` (sempit). Uji
   `tests/core_controllers.rs` otomatis memeriksa event terhadap manifest; tambahkan pin `fingerprints` untuk setiap
   hook yang di-port (varian D+ butir 2) supaya naik tag yang mengubah badan fungsi menggagalkan uji.
2. **`DocFlags::ignore_save_passwords: IgnorePasswords { None, All, Fields(Vec<String>) }`** dibaca
   `validate.rs:save_passwords_doc` (padanan `model/document.py:3479-3484`); `UserController` mengisinya saat
   `DocState` User dibuat (padanan `__setup__`: perlu kait "init" di registri, mis. `DocController::init(&self, st)`
   aditif berbadan kosong bawaan, dipanggil `DocState::new_doc`/`from_values`/`load`; manifest `init: ["__setup__"]`
   membuat `has_hook` benar untuk semua event, jadi kait ini wajib ada sebelum promosi).
3. **`getdoc` onload** (`karat-desk/src/form/load.rs:145`): ganti pagar `is_plain(Use::Load)` + `run_onload` kosong
   dengan `run_onload(ctx, &mut st)` yang memasang `__onload = {}` lalu `dispatch::run_method(Event::Onload)` untuk
   `Ported` (D-4 bila manifest punya `onload` yang tidak diklaim, sudah otomatis di `controller_for`), dan
   `set_onload(key, value)` di `DocState`.
4. **Child virtual `active_sessions`** (`karat-doc/src/load.rs:116`, `serialize.rs:304`, `child.rs:215`): registri
   kecil `virtual_children: (doctype, fieldname) -> fn(ctx, &Document) -> Vec<Document>` di `karat-doc` (bukan Virtual
   DocType umum). `User.active_sessions`: kosong bila `name != ctx.user`; selain itu `SELECT user, sessiondata, sid
   FROM tabSessions WHERE user = ?` (tanpa ORDER BY, urutan fisik sama karena MariaDB sama), `hash_sid(local_sid)`
   dari `karat_auth::session`, `_init_child` (`parent`, `parentfield`, `parenttype`, `idx` mulai 1, `docstatus` 0),
   key sesuai urutan field meta. Muat dokumen: izin dicek dulu (W4); `load_children_from_db` melewati field
   virtual yang terdaftar dan mengisinya lewat registri saat `as_dict` (cached per dokumen). Simpan: baris klien
   untuk field virtual terdaftar diabaikan (`update_child_table` `df.is_virtual`), bukan D-4. Field/child virtual lain
   tetap D-4 S-DOC-16.
5. **Modul baru `karat-doc/src/user/`**: `mod.rs` (controller, event), `naming.rs` (`before_naming`, `autoname`,
   `validate_username`, `free_username`, `db_insert` dengan savepoint `user_username` dan 5 percobaan; perlu
   `DocController::storage` atau kait `db_insert` aditif), `validate.rs` (2.2 langkah 6), `on_update.rs`,
   `sessions.rs` (`active_sessions`, `check_enable_disable` -> `karat_auth::login::logout_other(user)` baru =
   `clear_session_defaults` + `clear_sessions(user, false, false)`), `password.rs` (`send_password_notification`,
   `set_new_password`, `_update_password` lewat `karat_auth::password`, `_reset_password`), `contact.rs`
   (`create_contact` + `ContactController` sempit). Ukuran User ±1.900 baris produksi.
6. **Role, Has Role, DocShare**: `karat-doc/src/role.rs` (±250), `has_role.rs` (±40), `docshare.rs` (±250, `add_docshare`
   dipakai `share_with_self`; dialog share milik topik timeline memakai fungsi yang sama).
7. **Permission administrasi**: `karat-perm` tetap baca-saja; tulisan di `karat-doc/src/perm_admin.rs`
   (`setup_custom_perms`, `copy_perms`, `add_permission`, `update_permission_property`, `reset_perms`,
   `validate_permissions_for_doctype` sempit: baca kolom header `tabDocType` + baris `tabDocPerm` sebagai `Document`
   child, jalankan `validate_permissions` (port 1:1 dengan pesan `get_txt`), `db_update` per baris, lalu
   `clear_permissions_cache`), `custom_docperm.rs`, `user_permission.rs`. `get_all_perms`/`get_linked_doctypes`
   (permissions.py) di `karat-perm` (baca). `linked_with.get_linked_doctypes` (cache Redis `linked_doctypes` dan
   `linked_doctypes_without_ignore_user_permissions_enabled`, plus `remove_excluded_doctypes`) di
   `karat-desk/src/form/linked_with.rs` yang sudah ada.
8. **Password strength**: dependency `zxcvbn` (Rust, MIT, port dropbox zxcvbn 4.4.2; entri `docs/deps.md` dan
   `THIRD_PARTY_NOTICES.md`) + port `password_strength.py:get_feedback`/`get_match_feedback` (teks saran frappe) +
   serialisasi hasil ke bentuk dict Python zxcvbn 4.5.0 (`guesses` float, `guesses_log10`, `sequence` per pola,
   `crack_times_seconds`/`crack_times_display`, `score`, `feedback`, `calc_time` dimasker). Bukti kesetaraan:
   property test baru `karat-difftest --property-password N` terhadap `test_password_strength` oracle (allow_guest,
   tanpa tulisan, aman di oracle hidup). Bila skor atau saran tidak setara untuk kelas password tertentu: D-4 untuk
   simpan password saat `enable_password_policy=1` (baris stub baru) daripada menerima password yang oracle tolak.
9. **Permission Log**: pindahkan `insert_perm_log`/`get_changes*` dari `report.rs` ke `karat-doc/src/perm_log.rs`
   dengan `PermLogOptions { for_doctype: Option<&str>, for_document: Option<Value>, fields: Option<&[&str]> }`;
   `doc_events.rs:make_perm_log` memilih opsi per DocType (User, Custom DocPerm, User Permission, Report), sisanya
   tetap D-4; daftarkan juga untuk `after_delete`.
10. **Defaults tulis**: `karat-doc/src/defaults.rs` + `set_default`/`add_default` (DefaultValue insert `ignore_permissions`,
    `SELECT ... FOR UPDATE`), memakai `karat_auth::hooks::clear_default` yang sudah ada.
11. **Cache**: `karat_auth::session::clear_user_cache_all` (padanan `clear_user_cache(None)`: hapus 17 hash
    `USER_CACHE_KEYS` utuh, semua `defaults::*`, lalu `clear_global_cache`; kunci `user:<u>*` tidak disentuh,
    sama dengan upstream), `karat_meta::cache::clear_global_cache` (publish
    `Invalidation::new(CacheKind::All)`, kunci `global_cache_keys` padanan Karat, `clear_installed_apps`),
    `karat_core::cache::SiteCache::clear_site` (padanan `frappe.clear_cache()` dengan daftar `persistent_cache_keys`),
    varian after-commit baru `Invalidate::UserCache(String)` dan `Invalidate::DoctypeCache(String)` untuk pengulangan
    setelah commit/rollback (J3, butir 4.3/4).
12. **Method** (`karat-desk/src/user_admin/`): `user.rs` (W13/W14 method), `permission_manager.rs` (8 method),
    `user_permission.rs` (perluas berkas yang ada), registri query `search::queries::QUERIES` + `role_query` dan
    `get_applicable_for_doctype_list`; `frappe.apps.get_apps` mendaftarkan `karat_auth::apps::get_apps`;
    `get_timezones` dari data terbangkit `karat-desk/data/common_timezones.txt` (generator membaca
    `pytz.common_timezones` di container oracle; uji membandingkan jumlah dan sha256).
13. **Error Log jalur `log_error`**: satu fungsi bersama dengan pemilik FR-JOB-2/Error Log (DEV baru J6); User
    hanya memanggil `log_error(ctx, title, reference_doctype, reference_name)`.
14. **Email keluar**: `email_account::find_outgoing_exists(ctx)` (Email Account `enable_outgoing=1,
    default_outgoing=1`, `mail_server` di config, `mute_emails`); bila ada -> D-4 (Email Queue M6); bila tidak -> jalur
    `OutgoingEmailError` (W16).

### 7.2 Skenario difftest

Semua jalur baca di oracle hidup `isolation: shared` (tanpa tulisan). Semua jalur tulis `isolation: reset`
(jendela eksklusif berpemulihan). `[v5]` = butuh fixture v5.

| Berkas | Isi singkat | Isolasi |
| --- | --- | --- |
| `read/user/getdoc_user_admin.yaml` | getdoc User `user_limited` dan `user_perm2` sebagai Administrator: `__onload.all_modules`, roles, social_logins, `active_sessions: []`, api_secret bertopeng, docinfo share_logs/shared | shared |
| `read/user/getdoc_user_self.yaml` | getdoc dan REST GET User diri sendiri sebagai user_limited (login sesi supaya `is_current` 1 di satu baris): permlevel 1 dibuang, `active_sessions` bentuk (unordered, masker `id`) | shared |
| `read/user/getdoc_user_forbidden.yaml` | getdoc/REST User Administrator dan user lain sebagai user_limited: 403 (bukan 501) | shared |
| `read/user/user_methods.yaml` | `get_timezones`, `get_all_roles`, `get_current_user_roles` (admin dan user_limited), `get_perm_info` (termasuk role System Manager sebagai user_limited, J8), `frappe.apps.get_apps`, `clear_session` GET sid asing | shared |
| `read/user/password_strength.yaml` | `test_password_strength` untuk 10 password (lemah, kuat, `Karat#Test1`, panjang > 128, user_data), sebagai Guest dan admin; `calc_time` dimasker | shared |
| `read/perm_manager/roles_and_doctypes.yaml` | `get_roles_and_doctypes` admin, `[v5]` user_sysmgr (tanpa AUTOMATIC_ROLES), user_limited 403 | shared |
| `read/perm_manager/get_permissions.yaml` | doctype KT Simple (DocPerm), KT Series (Custom DocPerm), role KT User, role+doctype, `[v5]` sebagai user_sysmgr (tanpa role kustom); `linked_doctypes` unordered | shared |
| `read/perm_manager/misc.yaml` | `get_standard_permissions` (KT Series, User, KT Simple), `get_users_with_role` (unordered), 403 untuk user_limited | shared |
| `read/user_permission/endpoints.yaml` | `get_user_permission_list` (allow KT Simple, txt, start/page_length), `check_applicable_doc_perm` (apply_to_all dan applicable_for), `frappe.desk.form.linked_with.get_linked_doctypes` (dua varian flag), 403 user_limited | shared |
| `read/user_permission/search_applicable_for.yaml` | `search_link` dengan query `get_applicable_for_doctype_list` (txt kosong, txt `kt`, start 5 = J13), `role_query` | shared |
| `read/user/getdoc_role_perm_docs.yaml` | getdoc Role (KT User, System Manager, All), getdoc Custom DocPerm `t6jo83rihn`, getdoc User Permission `t6j42j44d9`, getdoc DocShare fixture | shared |
| `desk/user/role_form_lists.yaml` | request tab form Role v16 (`reportview.get_list` Has Role `parent_doctype`, User `in`, Report/Page/Workspace dengan filter Has Role) | shared |
| `write/user/insert_minimal.yaml` | `frappe.client.save` User baru (Quick Entry, tanpa role): Website User, pesan "No Roles Specified" + alert email, DocShare + Comment Shared, Notification Settings, Error Log (dbdiff masker J6), reset_password_key, DefaultValue time_zone, Contact (settle job) | reset |
| `write/user/insert_with_role.yaml` | `savedocs` User baru dengan role KT User dan `send_welcome_email: 0`: System User, Permission Log Added `roles`, tanpa Error Log | reset |
| `write/user/add_role_then_login.yaml` | tambah role ke user baru, set password kuat lewat `new_password`, login user baru, `get_current_user_roles`, akses KT Simple (role cache dibuang) | reset |
| `write/user/password_weak.yaml` | `new_password` lemah -> 417 "Password requirements not met"; `change_password` admin -> sesi target terhapus (Activity Log) | reset |
| `write/user/disable_user.yaml` | user baru bersesi lalu `enabled=0`: sesi terhapus ("Logged In From Another Session"), Notification Settings `enabled=0`, field email dinolkan, login ditolak; `[v5]` opsi Session Default (J2) | reset |
| `write/user/user_type_change.yaml` | hapus semua role ber-desk_access -> Website User, `clear_sessions(force)` | reset |
| `write/user/username_collision.yaml` | dua user `first_name` sama -> `free_username` `-1`; username eksplisit bentrok -> msgprint + kosong | reset |
| `write/user/self_settings.yaml` | jalur dialog My Settings: user_limited `frappe.client.set_value` User dirinya (field tunggal dan dict profil), `savedocs` form penuh sambil mencoba `roles: [System Manager]`, `user_type`, `api_key`: dikembalikan (J20), Version, `switch_theme`, `set_session_default_values`, `change_password` diri sendiri (sesi lain dihapus, sesi sekarang bertahan) | reset |
| `write/user/generate_keys.yaml` | `generate_keys` admin (api_key baru 15 hex bila kosong, secret terenkripsi, decrypt), user_limited 403 | reset |
| `write/user/errors.yaml` | email kosong (J16), email tidak valid, `.invalid`, user Administrator disable ditolak, `throttle` tidak diuji (unit) | reset |
| `write/role/insert_and_disable.yaml` | Role baru (Quick Entry), `hdel roles Administrator`, nonaktifkan role ber-user (Has Role dihapus, `clear_cache` penuh, user kehilangan akses), Standard role tidak boleh disable | reset |
| `write/role/desk_access_change.yaml` | role `desk_access` 1 -> 0 dengan user: `update_user_type_on_change` menyimpan User (Website User), sesi dibuang | reset |
| `write/role/replicate_role.yaml` | `run_doc_method replicate_role` (Custom DocPerm salinan) dan role yang sudah ada (`errprint`) | reset |
| `write/perm_manager/add_update_remove.yaml` | `add` (salin DocPerm ke Custom DocPerm, Permission Log per baris, aturan baru), `add` ganda (alert), `update` read/write/if_owner (+report 0), `update` report dengan if_owner (string vs angka, J10), `remove`, `remove` terakhir (J11), `reset` | reset |
| `write/perm_manager/effect_immediate.yaml` | setelah `add` read untuk `KT Manager` `[v5]` di `KT Perm Target`, user ber-role itu langsung bisa `get_list`; setelah `remove`, 403 (meta cache dibuang) | reset |
| `write/perm_manager/custom_docperm_set_value.yaml` | jalur form Role: `frappe.client.set_value` Custom DocPerm (on_update, Permission Log reference) | reset |
| `write/user_permission/insert_validate.yaml` | insert UP lewat savedocs (Permission Log semua field, Version saat update), duplikat (J12), default bentrok, `on_update` membuang cache: `get_current_user_permissions` user target berubah | reset |
| `write/user_permission/list_dialog.yaml` | `add_user_permissions` (apply_to_all dan applicable_doctypes, menimpa), `clear_user_permissions` (DELETE langsung + clear_cache penuh) | reset |
| `write/user/clear_session_own.yaml` | user baru dengan dua sesi menghapus satu sesinya lewat `clear_session` POST (toast alert) | reset |

Kira-kira 31 berkas, ±110 langkah. Skenario `write/**` memakai `capture` untuk nama hash (DocShare, Comment, Permission
Log, Error Log, Contact), `settle` untuk job `create_contact` oracle, dan `db_check` terfilter nama user `${uniq}`.

### 7.3 E2E Playwright (`@M5`)

- `e2e/tests/desk-user-admin.spec.ts` (acceptance 2, dua proses): admin di proses A membuat Role lewat Quick Entry,
  membuka `/desk/permission-manager/<KT Perm Target>` dan menambah aturan read+write untuk role itu, membuat user
  lewat Quick Entry, membuka form, mencentang role, mengisi `new_password` kuat, menyimpan (alert email tampil).
  Konteks browser kedua di proses B login sebagai user baru: DocType terlihat di awesomebar/list, bisa membuat
  dokumen. Admin di A mencabut write lewat Permission Manager; user di B memuat ulang form: tombol simpan hilang /
  403 saat simpan. Admin menambah User Permission (form dari tombol "Set User Permissions"); list user di B setelah
  realtime `update_user_permissions` hanya menampilkan dokumen yang diizinkan.
- `e2e/tests/desk-my-settings.spec.ts` (K-G2-8): user terbatas membuka dialog My Settings dari sidebar, mengubah
  nama depan (Profile, `set_value` dict) dan satu switch (toast "Saved"), Change Password dengan password kuat, lalu
  "View Full Profile": tabel sesi tampil dan "Sign Out" satu sesi lain (`clear_session`); console tanpa error.
- Di oracle hidup spec ini menulis User/Role/Custom DocPerm, jadi `TARGET=oracle` hanya di jendela gerbang
  berpemulihan (seperti spec ber-seri M4); di CI `e2e-karat` berjalan biasa (DB Karat dipulihkan per run).

### 7.4 Unit test (tanpa DB) dan uji DB

- Unit: `autoname`/`before_naming` (huruf, spasi, STANDARD_USERS), `free_username` (angka terbesar, sufiks bukan
  angka), `set_full_name`, `clean_name` (HTML dibuang), `ensure_unique_roles`, `check_roles_added` vs urutan
  `set_system_user`, `validate_permissions` (setiap cabang pesan dengan `get_txt`), `get_changes_diff` (list frozenset,
  dict), `get_applicable_for_doctype_list` slicing, `active_sessions` bentuk baris dan masker `id`, `update` string
  vs angka (J10), `throttle_user_creation` batas 60/`throttle_user_limit`, feedback zxcvbn per pola.
- DB (`KARAT_TEST_SITES`): insert User penuh (urutan hook via `hook_order.rs` dibandingkan rekaman oracle jendela
  gerbang), retry username dengan savepoint, disable dengan sesi (commit tengah J1), `clear_user_cache` + pengulangan
  after-commit (proses kedua simulasi: isi Redis `roles` di sela transaksi lalu pastikan dibuang setelah commit),
  `setup_custom_perms` salinan kolom, `remove` terakhir rollback, User Permission duplikat, eskalasi role lewat
  self-save ditolak (J20), `active_sessions` user lain kosong (J21).

## 8. Perkiraan ukuran dan urutan kerja

### 8.1 Ukuran

| Tahap | Isi | Produksi | Uji (Rust) | Skenario |
| --- | --- | --- | --- | --- |
| U0 Infrastruktur | `ignore_save_passwords` + kait init, onload lewat registri, izin sebelum D-4 virtual, `active_sessions` (load/as_dict/simpan), Permission Log umum, `set_default`, helper cache + after-commit | ±800 | ±600 | 4 (getdoc user admin/self/forbidden, role/perm docs) |
| U1 Method baca | user methods, `get_apps`, 4 method baca Permission Manager, endpoint UP baca, `get_linked_doctypes`, query `role_query`/`applicable_for`, data timezones | ±1.100 (+data ±600 baris) | ±600 | 8 |
| U2 Controller kecil | Role, Has Role, Custom DocPerm, User Permission, DocShare, `perm_admin` (add/update/remove/reset, validate_permissions), UP tulis | ±1.700 | ±1.000 | 9 |
| U3 User | controller User lengkap W1, Contact sempit + job `create_contact`, jalur email W16, sesi W12 | ±2.000 | ±1.200 | 9 |
| U4 Password dan sesi | zxcvbn glue + feedback, `change_password`, `generate_keys`, `clear_session`, `reset_password`, `update_password` + `/update-password` | ±700 | ±500 | 3 + property test |
| U5 E2E | 2 spec + helper | - | ±600 baris TS | - |
| **Jumlah** | | **±6.300 (+600 data)** | **±3.900 + 600 TS** | **±33 berkas** |

Dengan laju M4 (±5,8 ribu baris produksi per H, laporan M4 bagian 3) area ini ±1,1 H produksi + ±0,4 H skenario,
verifikasi jendela gerbang ([V] di dokumen ini), dan review: **±1,5-2,2 H**. Tidak melewati 3x perkiraan selama W18
(global search) dan FR-JOB-1 dikerjakan topik jobs; bila tidak, tambah ±0,5 H.

### 8.2 Urutan kerja dan dependensi lintas topik

1. U0 lebih dulu (paling murah, membuka My Settings baca K-G2-8 dan semua getdoc User/Role/UP/Custom DocPerm).
2. U1 paralel dengan U0 bagian method (tanpa controller).
3. U2 setelah U0 (Permission Log umum). DocShare diputuskan satu pemilik dengan topik timeline sebelum U2.
4. U3 setelah U2 (DocShare, Permission Log) **dan** setelah prasyarat topik lain: global search queue (W18, topik
   jobs), FR-JOB-1 `enqueue_after_commit` (job `create_contact`, Notification Log), penulis Error Log + DEV J6
   (topik Error Log/FR-JOB-2). Sementara prasyarat belum ada, U3 bisa diuji dengan pagar D-4 yang ada (S-DOC-08) di
   jalur yang belum siap.
5. U4 setelah U3 (password lewat save User); zxcvbn property test bisa lebih awal (endpoint allow_guest).
6. U5 terakhir; jalankan `TARGET=oracle` dan skenario `reset` di satu jendela gerbang yang juga memverifikasi
   semua butir [V].

### 8.3 Pertanyaan untuk orchestrator/user (default diusulkan)

- **P1 (Q2, `SPEC.md:705`)**: tanpa pilot (default Q2), pengujian memakai DocType fixture generik (`KT Perm Target`
  v5). Default: tetap.
- **P2**: hapus dan rename User. `SPEC.md:411` mendaftar User di M5, sehingga D-4 `on_trash` butuh jangkar sah.
  Default usulan: rename tetap M7 (`SPEC.md:82`), hapus User dijadikan pengecualian biaya bernama baru (menyeret
  Workflow Action, OAuth, Dock, Note, antrean RQ `long`) sampai M6. Butuh keputusan user.
- **P3 (J8)**: `get_perm_info`/`get_all_roles` tanpa cek izin. Default: tiru dan masukkan ke draf GHSA bersama
  DEV-25/42/45/46; ubah ke fail-safe hanya bila user meminta.
- **P4**: `impersonate`. Default: port di M5 (FR-DESK-9) bila biaya < 0,1 H (Activity Log, Notification Log, sesi
  `impersonated_by` sudah dibaca boot?) selain itu pengecualian biaya bernama.
- **P5 (J6)**: satu DEV untuk isi Error Log Karat (traceback bukan Python) dipakai semua jalur `log_error` M5.
- **P6 (W14)**: dependency `zxcvbn` (crate Rust). Default: terima bila property test setara; selain itu D-4 untuk
  simpan password saat policy aktif.

### 8.4 Pembersihan riset

Proses `karat serve` 18793 sisa percobaan pertama (pid 46744, `karat_m5r3`) ternyata masih hidup dan dihentikan di awal
percobaan kedua. Di akhir riset: proses `karat serve` baru dihentikan, `DROP DATABASE karat_m5r3` dan `DROP USER
'karat_m5r3'@'%'` (sisa 0), `var/sites-karat_m5r3` dihapus, `flush_karat_redis karat_m5r3` (14 kunci), binary dan
berkas scratch (termasuk cookie jar dan keluaran probe) dihapus. Oracle: hanya request baca dan `bench console`
tanpa tulisan; setiap sesi Administrator di-logout; tidak ada dokumen `research-m5-`; counter `tabSeries` tetap
(`''` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7), User Permission 7 baris, User 8, Role 30, Custom DocPerm 2.
