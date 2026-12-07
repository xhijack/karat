# M2: permission jalur baca (FR-PERM-1..7)

Catatan riset untuk FR-PERM-1 sampai 7 jalur baca (SPEC "PERM: permission (M2 baca, M3 tulis)"), dasar penghapusan
bypass Administrator M1 (S-QUERY-01, S-DOC-02, S-META-03/04, S-BOOT-20, S-MISC-01/03) dan desain crate
`karat-perm`. Ditulis 7 Des 2026 terhadap oracle v16.63.1 yang sedang berjalan dan `reference/frappe` (tag
v16.63.1). Path source relatif ke `reference/frappe/frappe/` kecuali disebut lain.

Penanda:

- **[O]**: diverifikasi dengan request HTTP nyata ke oracle (login sebagai Administrator, `user_limited`,
  `user_perm`, atau tanpa sesi = Guest).
- **[K]**: diverifikasi di `bench console` oracle tanpa menulis DB: SQL diambil dengan
  `DatabaseQuery(dt).execute(run=0).walk()`, atau perilaku diamati dengan meta salinan (`copy.deepcopy`) yang DocPerm
  dan permlevel-nya diubah di memori proses console saja (`frappe.get_meta`, `get_user_permissions`, `get_shared`,
  `get_hooks`, `get_system_settings` di-monkeypatch, lalu `frappe.db.rollback()`). Kode yang berjalan adalah kode
  oracle asli; hanya inputnya disimulasikan.
- **[S]**: hanya dari membaca source.

Fixture oracle hanya punya satu bentuk permission per DocType KT (bagian 2.13). Perilaku `if_owner`, permlevel
yang tersembunyi, share, `applicable_for`, dan mode strict pada DocType KT karena itu diverifikasi [K], bukan [O].
Keadaan oracle selama riset: KT Simple berisi seed dan dokumen `research-*`/`e2e-*` agen lain; tidak ada data
yang saya tulis ke oracle. Sesi login riset sudah di-logout dan skrip sementara di container sudah dihapus.

## 0. Ringkasan

- Jalur list v16 **tidak lagi memakai** `model/db_query.py` (kelas `DatabaseQuery` lama deprecated). `frappe.get_list` = `model/qb_query.py:DatabaseQuery.execute` = `frappe.qb.get_query(...,
  db_query_compat=True)`, dan semua injeksi permission ada di `database/query.py:Engine` (`check_select_permission`,
  `apply_field_permissions`, `add_permission_conditions`). `build_match_conditions` lama pun kini memanggil Engine
  (`desk/reportview.py:1024`). Karat cukup mem-port versi Engine. (Kelas lama ada di `model/db_query.py:75`, dengan
  `deprecation_warning` di `__init__`.)
- Mesin permission upstream terdiri dari lima lapis yang harus di-port utuh: role (`get_roles`, role otomatis),
  role permission per DocType (`get_role_permissions` dengan `if_owner`), User Permission (`has_user_permission`
  dan kondisi list), DocShare, dan hook (`has_permission`, `permission_query_conditions`). Permlevel adalah lapis
  keenam yang hanya mengatur field.
- Banyak quirk upstream yang terlihat dari luar dan harus ditiru (bagian 6): `has_permission(doctype)` tanpa
  dokumen bernilai True untuk role yang hanya punya `if_owner`, `get_doc_permissions` mengabaikan DocShare, field
  numerik yang disembunyikan permlevel tetap keluar sebagai `0`/`0.0`, DocType tak dikenal menjadi 403 (bukan 404)
  untuk user tanpa hak baca DocType, `apply_to_all_doctypes` tidak pernah dibaca, dan seterusnya.
- `getdoctype` **tidak punya cek permission sama sekali** [O]: `user_limited` bisa mengambil meta Error Log.
- Rekomendasi desain: `karat-perm` di atas `karat-meta` dan `karat-sdk`, di bawah `karat-doc`/`karat-desk`. Mesin
  query (`karat-db`) tetap sinkron dan menerima `PermPlan` data murni; jembatan kecil (`PermBridge` lewat
  `Registry` + `ctx.ext`) untuk crate di bawah perm (`karat-http`: `handle_does_not_exist_error`; `karat-meta`:
  kanban). Hook dari frappe di-port per path bertitik dengan fail-closed D-4 untuk path yang belum di-port.

## 1. Sumber upstream yang dibaca

### 1.1 Inti permission (`permissions.py`)

| Fungsi | Baris | Isi |
| --- | --- | --- |
| `std_rights`, `GUEST_ROLE`, `ALL_USER_ROLE`, `SYSTEM_USER_ROLE`, `ADMIN_ROLE`, `AUTOMATIC_ROLES` | 13–40 | 14 hak standar; role otomatis `Guest`, `All`, `Desk User`, `Administrator` |
| `print_has_permission_check_logs` | 43–64 | Dekorator: kumpulkan log penolakan, `msgprint("<br>".join(logs))` bila ditolak |
| `has_permission` | 80–226 | Cek per DocType atau per dokumen, share, select→read |
| `get_doc_permissions` | 229–281 | Hak efektif satu dokumen (hook, role, `if_owner`, User Permission) |
| `get_role_permissions` | 284–344 | Hak role permlevel 0, algoritma `if_owner` |
| `has_user_permission` | 353–480 | Langkah 1 (dokumen sendiri) dan 2 (semua Link, termasuk baris child) |
| `has_controller_permissions` | 483–500 | Hook `has_permission`, hanya bisa menolak |
| `get_doctypes_with_read`, `get_cached_doctypes_with_read` | 503–510 | Dipakai search (M4) |
| `get_valid_perms`, `get_all_perms`, `get_perms_for`, `get_doctypes_with_custom_docperms` | 513–605 | Custom DocPerm menggantikan DocPerm per DocType (boot) |
| `get_roles` | 548–582 | Administrator semua Role; user lain `Has Role` tanpa role otomatis + `All`, `Guest`, `Desk User` |
| `get_doctype_roles` | 585–588 | Role yang punya hak tertentu (dipakai hook ToDo) |
| `can_import`, `can_export` | 654–671 | Pintas System Manager |
| `get_rights`, `allow_everything` | 784–793 | `std_rights` + hak kustom `tabPermission Type` |
| `get_allowed_docs_for_doctype`, `filter_allowed_docs_for_doctype` | 796–812 | Saring entri User Permission menurut `applicable_for` |
| `push_perm_check_log` | 815–820 | Tambah log bila flag log aktif |
| `has_child_permission` | 823–917 | Child table dicek lewat parent |
| `is_system_user` | 920–921 | `User.user_type == "System User"` |
| `check_doctype_permission` | 924–938 | `has_permission(throw=True, ignore_share_permissions=True)` dengan `message_log` dikosongkan, `disable_traceback` |
| `handle_does_not_exist_error` | 941–957 | Dekorator: `DoesNotExistError(doctype=X)` menjadi `PermissionError` bila user tidak punya read X |
| `check_app_permission` | 968–972 | System User dan System Manager (dipakai `get_apps`, S-WWW-06) |

### 1.2 Fungsi pendukung lain

| File | Fungsi | Baris |
| --- | --- | --- |
| `__init__.py` | `get_roles` | 405–411 |
| `__init__.py` | `only_for` | 561–583 |
| `__init__.py` | `only_has_select_perm` | 601–610 |
| `__init__.py` | `has_permission` (bungkus dengan `throw`) | 613–659 |
| `__init__.py` | `get_hooks` | 1006–1028 |
| `__init__.py` | `call` (argumen disaring ke signature; `get_newargs` membuang `ignore_permissions` dan `flags`) | 1154, 1201–1202 |
| `__init__.py` | `get_list`, `get_all` | 1374–1419 |
| `__init__.py` | `scrub`, `unscrub` | 853–860 |
| `share.py` | `_get_users`, `get_shared`, `get_shared_doctypes` | 170–228 |
| `core/doctype/user_permission/user_permission.py` | `send_user_permissions`, `get_current_user_permissions`, `get_user_permissions`, `get_permitted_documents` | 85–152, 191–198 |
| `core/doctype/permission_type/permission_type.py` | `get_doctype_ptype_map` (`@site_cache`) | 153–163 |
| `model/meta.py` | `get_link_fields`, `get_masked_fields`, `get_search_fields` | 183–214, 330–336 |
| `model/meta.py` | `set_custom_permissions`, `get_fieldnames_with_value`, `high_permlevel_fields`, `get_permitted_fieldnames`, `get_select_fieldnames`, `get_permlevel_access`, `get_permissions`, `is_nested_set` | 638–763, 863–864 |
| `model/__init__.py` | `default_fields`, `child_table_fields`, `optional_fields`, `core_doctypes_list`/`CORE_DOCTYPES`, `get_permitted_fields` | 86–125, 219–265 |
| `model/qb_query.py` | `DatabaseQuery.execute` (`ignore_permissions`, `user`, `reference_doctype`, `ignore_user_permissions`, `parent_doctype` diteruskan ke Engine) | 26–247 |
| `database/query.py` | `Engine.get_query` (permission di 288–316 dan 373–379) | 246–392 |
| `database/query.py` | `apply_fields` (field kosong setelah disaring menjadi `name`) | 394–404 |
| `database/query.py` | `check_select_field_permission`, `check_filter_field_permission`, `_check_field_permission`, `_get_cached_permitted_fields`, `_get_filterable_fields` | 1059–1185 |
| `database/query.py` | `check_select_permission`, `_raise_permission_error`, `apply_field_permissions`, `get_user_permission_conditions`, `get_doctype_link_fields`, `add_permission_conditions`, `get_permission_conditions`, `get_permission_query_conditions`, `get_permission_type`, `requires_owner_constraint`, `build_match_conditions` | 1499–1886 |
| `query_builder/utils.py` | `mask_fields`, `execute_query` (masking hasil query ber-permission) | 94–180 |
| `model/utils/mask.py` | `mask_field_value`, `mask_dict_results`, `mask_list_results`, `mask_pluck_results` | 6–130 |
| `model/document.py` | `load_from_db` (`DoesNotExistError(doctype=self.doctype)`) | 533–536 |
| `model/document.py` | `mask_fields` | 550–575 |
| `model/document.py` | `check_permission`, `has_permission`, `_handle_permission_failure`, `raise_no_permission_to` | 636–675 |
| `model/document.py` | `apply_fieldlevel_read_permissions`, `copy_with_fieldlevel_read_permissions`, `_has_fieldlevel_read_restrictions` | 1206–1259 |
| `model/document.py` | `validate_higher_perm_levels`, `get_permlevel_access`, `has_permlevel_access_to`, `get_permissions` | 1294–1342 |
| `model/document.py` | `__json__` (`as_dict(no_nulls=True)`), `get_valid_dict`, `as_dict` | 2337–2338, 2603–2690, 2753–2800 |
| `model/create_new.py` | `set_user_and_static_default_values`, `get_user_default_value`, `get_static_default_value`, `validate_value_via_user_permissions` | 50–130 |
| `defaults.py` | `get_user_default`, `get_user_permission_default`, `get_user_default_as_list`, `is_a_user_permission_key`, `not_in_user_permission` | 20–93 |
| `exceptions.py` | `DoesNotExistError.__init__(doctype=None)` | 45–50 |
| `app.py` | `handle_exception` dibungkus `@handle_does_not_exist_error` | 363 |
| `utils/user.py` | `UserPermissions.build_perm_map`, `build_permissions` (boot `user.can_*`) | 95–202 |
| `utils/nestedset.py` | `get_ancestors_of`, `get_descendants_of` | 405–434 |
| `database/database.py` | `get_descendants` | 1478–1486 |

### 1.3 Pemakai di jalur baca

| File | Fungsi | Baris |
| --- | --- | --- |
| `desk/form/load.py` | `getdoc`, `getdoctype`, `get_docinfo` | 23–137 |
| `desk/form/meta.py` | `FormMeta.as_dict` (`masked_fields` per user), `load_kanban_column_fields` | 70–78, 248–260 |
| `desk/reportview.py` | `DISALLOWED_PARAMS`, `get`, `get_list`, `get_count`, `get_form_params`, `validate_fields`, `update_wildcard_field_param`, `build_match_conditions` | 24–120, 127–185, 304–312, 1012–1032 |
| `desk/listview.py` | `get_group_by_count` (`ignore_permissions=False`, M4) | 35–46 |
| `client.py` | `get_list`, `get_count`, `get`, `get_value`, `get_single_value`, `has_permission`, `get_doc_permissions` | 26–181, 324–352 |
| `api/v1.py` | `document_list`, `read_doc` | 10–30, 72–86 |
| `api/v2.py` | `read_doc`, `document_list`, `count`, `get_meta` (`only_for("All")`) | 66–172, 219–221 |
| `core/doctype/session_default_settings/session_default_settings.py` | `get_session_default_values` | 25–40 |

### 1.4 Hook permission frappe yang relevan M2

| Hook | DocType | Path | Isi |
| --- | --- | --- | --- |
| `permission_query_conditions` | User | `core/doctype/user/user.py:1546` | Selain Administrator: `` (`tabUser`.name not in ('Guest', 'Administrator')) `` |
| `has_permission` | User | `core/doctype/user/user.py:1555` | Tolak dokumen user standar untuk selain Administrator |
| `permission_query_conditions` | Notification Log | `desk/doctype/notification_log/notification_log.py:105` | Administrator `None`; lain `` (`tabNotification Log`.for_user = <user>) `` |
| `has_permission` | Notification Log | `notification_log.py:115` | `user == "Administrator" or doc.for_user == user` |
| `permission_query_conditions` | Kanban Board | `desk/doctype/kanban_board/kanban_board.py:255` | Administrator `""`; lain `` (`tabKanban Board`.private=0 or `tabKanban Board`.owner=<user>) `` |
| `has_permission` | Kanban Board | `kanban_board.py:265` | `private == 0`, Administrator, atau pemilik |
| `permission_query_conditions` / `has_permission` | ToDo | `desk/doctype/todo/todo.py:149` | Pakai `get_doctype_roles("ToDo")` minus role otomatis |
| `permission_query_conditions` / `has_permission` | Note | `desk/doctype/note/note.py` | `owner = user or public = 1` |
| `permission_query_conditions` / `has_permission` | Communication | `core/doctype/communication/communication.py:499–534` | Query `User Email`; `has_permission` merujuk dokumen referensi |
| `permission_query_conditions` | File | `core/doctype/file/file.py` | Puluhan klausa `EXISTS` per DocType (lihat bagian 4) |

Daftar lengkap ada di `hooks.py` (31 `permission_query_conditions`, 29 `has_permission`) dan sudah ada di manifest
`crates/karat-sdk/src/hooks/frappe.rs` (D-12). `karat_fixtures` tidak mendefinisikan hook permission [S].

## 2. Perilaku presisi

### 2.1 Role (`get_roles`, FR-PERM-7)

1. User kosong atau `Guest` → `["Guest"]` [S][O: boot Guest]. `frappe.get_roles()` tanpa sesi juga `["Guest"]`.
2. Administrator → semua `tabRole.name` dengan urutan default `get_all` (`creation desc` meta Role), termasuk
   role yang `disabled` [S]. Karat sudah mem-port ini di `karat-desk/src/boot/user.rs:get_roles`. Cache
   `roles` Administrator dibersihkan saat Role baru dibuat (`role.py:after_insert`).
3. User lain → `SELECT role FROM tabHas Role WHERE parenttype='User' AND parent=? AND role NOT IN
   AUTOMATIC_ROLES` (urutan tabel, tanpa ORDER BY), lalu tambahkan `All`, `Guest`, dan `Desk User` bila
   `User.user_type == "System User"` (`is_system_user`, lewat `get_cached_value`). Baris `Has Role` berisi
   `Administrator`, `All`, `Guest`, atau `Desk User` **diabaikan**: user biasa tidak pernah mendapat role
   Administrator walau Has Role-nya ada [S]. `Role.disabled` tidak disaring saat baca: Role yang dinonaktifkan
   menghapus baris Has Role saat divalidasi (`core/doctype/role/role.py:validate`, `disable_role`, `remove_roles`)
   [S].
4. Hasil di-cache di Redis hash `roles` per user (dibersihkan `frappe.clear_cache(user=...)`) [S].
5. Verifikasi boot [O]: `user_limited` dan `user_perm` → `["KT User", "All", "Guest", "Desk User"]`.

`only_for(roles)`: Administrator selalu lolos; selain itu `PermissionError` tanpa pesan bila tidak ada irisan (atau
`throw` dengan pesan bila `message=True`) [S]. `GET /api/v2/doctype/KT Simple/meta` sebagai Guest
(`only_for("All")`) → 403 `{"errors":[{"type":"PermissionError"}]}` tanpa pesan [O].

### 2.2 DocPerm vs Custom DocPerm (FR-PERM-1)

- `Meta.permissions` = baris child `DocPerm` (urut `idx`). `Meta.set_custom_permissions` (`model/meta.py:638`)
  menggantinya **seluruhnya** dengan `frappe.get_all("Custom DocPerm", fields="*", filters={parent})` (urutan
  default `creation ASC`, sort meta Custom DocPerm [O DB]) bila ada minimal satu baris, kecuali untuk DocType child
  (`istable`), `DocType`, `DocField`, `DocPerm`, `Custom DocPerm`, atau saat `in_patch`/`in_install`. Karat sudah
  melakukannya di `crates/karat-meta/src/loader.rs:238`.
- `get_role_permissions` dan `get_permlevel_access` membaca `meta.permissions` (jadi Custom DocPerm otomatis
  berlaku). Tidak ada saringan `docstatus` di sini.
- Boot (`get_valid_perms` tanpa doctype): `get_perms_for(roles, "DocPerm")` + `get_perms_for(roles, "Custom DocPerm")`,
  keduanya `permlevel=0 AND docstatus=0 AND role IN roles`; baris DocPerm dibuang untuk DocType yang punya Custom
  DocPerm (untuk role mana pun). Sudah di-port di `boot/user.rs:valid_perms`.
- Snapshot: `tabCustom DocPerm` kosong [O DB]. Kolom DocPerm/Custom DocPerm v16: 14 hak standar + `if_owner`,
  `permlevel`, `mask`, `impersonate`, `match` (tidak dipakai) [O DB].

### 2.3 Hak dan `get_role_permissions` (FR-PERM-1, FR-PERM-2 `if_owner`)

`get_rights(doctype)` = `std_rights` (urutan: select, read, write, create, delete, submit, cancel, amend, print, email,
report, import, export, share) + hak kustom dari `get_doctype_ptype_map()` (`Permission Type` diurut `perm_type`,
di-cache `site_cache`). Snapshot: satu baris, `User` → `impersonate` [O DB].

`get_role_permissions(meta, user, is_owner=None)` [S][K]:

1. Administrator → `allow_everything(doctype)` = `{ptype: 1 for ptype in get_rights(doctype)}` (tanpa key
   `if_owner`/`has_if_owner_enabled`).
2. Cache per request `frappe.local.role_permissions[(doctype, user, bool(is_owner))]`.
3. `perms = {"if_owner": {}}`; `applicable` = baris `meta.permissions` dengan `role in roles` dan
   `cint(permlevel) == 0`; `perms["has_if_owner_enabled"] = any(p.if_owner)`.
4. Untuk setiap `ptype` di `get_rights`: `pvalue = any(p.get(ptype))`; `perms[ptype] = cint(pvalue)`. Bila
   `pvalue` dan `has_if_owner_enabled` dan **tidak ada** baris tanpa `if_owner` yang memberi `ptype` dan `ptype !=
   "create"`: `perms["if_owner"][ptype] = cint(pvalue and is_owner)` lalu `perms[ptype] = 1` untuk `select`/`read`,
   `0` untuk lainnya.

Urutan key hasil (terlihat di `docinfo.permissions` dan `frappe.client.get_doc_permissions`): `if_owner`,
`has_if_owner_enabled`, lalu hak dalam urutan `get_rights` [O]. Nilai int 0/1, `has_if_owner_enabled` bool.

Contoh [K] (KT User hanya punya baris permlevel 0 `if_owner=1` read/write/create/delete/report):

```text
is_owner=False -> {'if_owner': {'read': 0, 'write': 0, 'delete': 0, 'report': 0}, 'has_if_owner_enabled': True,
                   'select': 0, 'read': 1, 'write': 0, 'create': 1, 'delete': 0, ..., 'report': 0, ...}
is_owner=True  -> {'if_owner': {'read': 1, 'write': 1, 'delete': 1, 'report': 1}, ... sisanya sama}
```

Campuran (read tanpa `if_owner`, write/delete dengan `if_owner`) [K]: `{'if_owner': {'write': 0, 'delete': 0},
'has_if_owner_enabled': True, 'read': 1, 'write': 0, 'create': 1, 'delete': 0, 'report': 1, ...}`.

`only_has_select_perm(doctype, user)` = `perms.select and not perms.read` (role saja, permlevel 0).

### 2.4 `has_permission` (FR-PERM-1/2/4/6/7)

Signature upstream: `has_permission(doctype, ptype="read", doc=None, user=None, *, parent_doctype=None,
print_logs=True, debug=False, ignore_share_permissions=False)`; `frappe.has_permission` membungkusnya dengan
`throw` (`print_logs=throw`). Langkah [S], hasil di kolom kanan diverifikasi [K]/[O]:

1. `user` default `session.user`. `user == "Administrator"` → **True untuk ptype apa pun**, termasuk `submit` pada
   DocType yang tidak submittable [K] dan tanpa memanggil hook.
2. `ptype == "share"` dan System Settings `disable_document_sharing` → False (snapshot: 0).
3. Argumen pertama boleh dokumen.
4. `frappe.is_table(doctype)` → `has_child_permission` (2.4.1).
5. DocType Single (bukan virtual) tanpa `doc` → `doc = meta.name` (jadi dicek per dokumen).
6. Dengan `doc` (str/int dimuat `frappe.get_lazy_doc`; anak dimuat saat diakses):
   `perm = get_doc_permissions(doc, user, ptype).get(ptype)`. Bila falsy dan log masih kosong, log
   `"User <strong>{user}</strong> does not have access to this document"` ditambah `": {doctype}"` untuk Single
   atau `": {doctype} - {name}"` bila `has_permission(doctype, print_logs=False)` True [K].
7. Tanpa `doc`: `submit` pada DocType tidak submittable → log `"Document Type is not submittable"`, return False;
   `import` tanpa `allow_import` → log `"Document Type is not importable"`, False. Lalu
   `perm = get_role_permissions(meta, user)[ptype]`; bila falsy log `"User <strong>{user}</strong> does not have
   doctype access via role permission for document <strong>{doctype}</strong>"`.
8. Bila belum `perm` dan bukan `ignore_share_permissions`: `false_if_not_shared()`:
   - `ptype` harus di `["read","write","share","submit","email","print"] + hak kustom DocType`; selain itu False.
   - `rights = ["read"]` untuk email/print, selain itu `[ptype]`.
   - Dengan `doc`: share untuk nama itu (`get_shared(..., filters=[["share_name","=",name]], limit=1)`).
   - Tanpa `doc`: **minimal satu dokumen** DocType itu di-share dengan hak tersebut → True.
9. Bila masih falsy dan `ptype == "select"`: ulangi dengan `ptype="read"` (select tersirat oleh read).
10. Return `bool(perm)`. Dekorator: bila hasil False, user memeriksa dirinya sendiri, `print_logs`, dan ada log →
    `msgprint("<br>".join(logs))` (entri pesan: `message`, `as_table: false`, `title: "Message"`, tanpa
    `indicator`) [O].

Konsekuensi yang terlihat [K]: role yang hanya punya `if_owner` read mendapat `has_permission(dt, "read")` = True
tanpa dokumen (supaya list bisa dibuka, lalu disaring owner), tetapi `has_permission(dt, "read", doc_milik_orang_lain)`
False; `write` tanpa dokumen False.

#### 2.4.1 Child table (`has_child_permission`)

1. `child_doc` str → `get_value(child, name, (parent, parenttype, parentfield))`. Bila ada dokumen,
   `parent_doctype = child_doc.parenttype`.
2. Tanpa `parent_doctype` → log `"Please specify a valid parent DocType for <strong>{child}</strong>"`, False.
   Akibatnya `reportview.get` KT Child tanpa parent → 403 `Insufficient Permission for <strong>KT Child</strong>` [O].
3. Parent harus non-istable dan punya field Table (termasuk computed) ber-`options == child`; selain itu log
   `"{parent} is not a valid parent DocType for {child}"`, False (`frappe.client.get_list` KT Child `parent=KT
   Simple` → 403 [O]).
4. Dengan dokumen: `parentfield` wajib ada dan valid; permlevel field Table di parent harus termasuk
   `parent_meta.get_permlevel_access("read" if ptype == "select" else ptype, user)` bila > 0.
5. `has_permission(parent_doctype, ptype, doc=parent_doc, ...)` (parent_doc = nama parent).

### 2.5 `get_doc_permissions` (FR-PERM-2/3/6)

`get_doc_permissions(doc, user, ptype)` [S][K][O]:

1. `has_controller_permissions(doc, ptype, user)` gagal → log `"Not allowed via controller permission check"`,
   return `{ptype: 0}` (catatan: dari `get_docinfo` ptype `None`, jadi key `None`).
2. `permissions = deepcopy(get_role_permissions(meta, user, is_owner=(doc.owner or "").lower() == user.lower()))`.
3. `submit = 0` bila tidak submittable; `import = 0` bila tidak `allow_import`.
4. `has_if_owner_enabled` → `permissions.update(permissions["if_owner"])` (key yang sudah ada tetap di posisinya).
5. `has_user_permission(doc, user, ptype=ptype)` False → bila user pemilik: `permissions = if_owner` +
   `create = 0` (mis. `{'read': 1, 'write': 1, 'create': 0}` [K]); bila bukan pemilik: `{}`.
6. **Tidak memeriksa DocShare.** `frappe.client.get_doc_permissions(User, user_limited@example.com)` sebagai
   `user_limited` → `{"permissions": {}}` walau `has_permission` read-nya True lewat share [O].

Administrator: `allow_everything` lalu submit/import dinolkan (Karat M1 sudah, `docinfo.rs:doc_permissions`).
Hook tetap dipanggil untuk Administrator di jalur ini (berbeda dengan `has_permission`) [S].

### 2.6 User Permission (FR-PERM-3)

`get_user_permissions(user)` (`user_permission.py:95`) [S][O]:

1. Kosong, `Administrator`, `Guest` → `{}`.
2. Cache Redis hash `user_permissions` (dibersihkan `on_update`/`on_trash` User Permission dan `clear_cache`).
3. `frappe.get_all("User Permission", fields=["allow","for_value","applicable_for","is_default","hide_descendants"],
   filters={"user": user})` dengan urutan default meta (`creation DESC` [O DB]). Untuk tiap baris:
   `out[allow].append({"doc": for_value, "applicable_for": applicable_for, "is_default": is_default,
   "hide_descendants": hide_descendants})`. Bila `allow` DocType ada dan `meta.is_nested_set()` (punya field `lft`
   dan `rgt`) dan bukan `hide_descendants`: tambahkan semua turunan (`get_descendants_of(..., order_by="lft desc",
   ignore_permissions=True)`) dengan `is_default=False, hide_descendants=False` (**bool JSON**, bukan int).
4. **`apply_to_all_doctypes` tidak dibaca sama sekali.** Yang menentukan cakupan hanya `applicable_for` kosong
   (berlaku untuk semua DocType) vs terisi (hanya DocType itu). Field itu hanya dipakai validasi dan UI.

Respons nyata `user_perm` [O]: `{"KT Simple": [{"doc": "kt-simple-seed-1", "applicable_for": null, "is_default": 0,
"hide_descendants": 0}]}` (sama di boot `user.user_permissions` dan `get_current_user_permissions`).

`filter_allowed_docs_for_doctype(entries, doctype, with_default_doc)`: ambil `doc` dari entri dengan
`applicable_for` kosong atau sama dengan `doctype`; `default_doc` = entri terakhir yang `is_default`, atau entri
tunggal bila `len(entries) == 1` (dihitung dari semua entri, bukan yang lolos saring).

`has_user_permission(doc, user, ptype)` [S][K]:

1. `user_permissions` kosong → True.
2. `apply_strict` = `False` untuk Single, selain itu System Settings `apply_strict_user_permissions` (snapshot 0).
   Dimatikan juga untuk dokumen baru (`__islocal`) dengan ptype read/write yang belum ada di DB.
3. Langkah 1 (dokumen sendiri): bila `doctype in user_permissions`, `allowed = get_allowed_docs_for_doctype(
   up[doctype], doctype)`. Bila `allowed` tidak kosong: untuk DocType tree dengan `ptype == "create"`, cek parent
   (`nsm_parent_field`) dan leluhurnya ada di `allowed` dan entri itu tidak `hide_descendants`; selain itu
   ditolak bila `not docname or str(docname) not in allowed` → log `"Not allowed for {doctype}: {docname}"`, False.
   Entri dengan `applicable_for` DocType lain tidak membatasi dokumen itu sendiri [K: UP `applicable_for=KT Parent`
   tidak menolak KT Simple seed-2].
4. Langkah 2: untuk dokumen dan setiap baris child (`get_all_children(include_computed=True)`), setiap field Link
   (`meta.get_link_fields()`, `options != "[Select]"`) yang bukan `ignore_user_permissions`, yang nilainya ada
   (atau strict), dan yang `options in user_permissions`: `allowed = get_allowed_docs_for_doctype(up[options],
   doctype_induk)` (catatan: `doctype` dokumen utama, juga untuk baris child); bila `allowed` tidak kosong dan
   nilai tidak di dalamnya → log lalu False. Pesan [K]:
   `"You are not allowed to access this {meta} record because it is linked to {options} '{value}' in field {label}"`
   (`in row {idx}, field {label}` untuk baris child; `label` diterjemahkan, fallback `fieldname`; nilai kosong
   `_("empty")`).

Kondisi list untuk User Permission ada di 2.10.

### 2.7 DocShare (FR-PERM-4)

`get_shared(doctype, user=None, rights=None, *, filters=None, limit=None)` [S]: `get_all("DocShare",
fields=["share_name"], filters=[[r,"=",1] for r in rights or ["read"]] + [["share_doctype","=",doctype]] +
filters, or_filters=[["user","=",user]] + ([["everyone","=",1]] bila user != "Guest"), order_by=None,
limit_page_length=limit)` → list `share_name`.

- Guest tidak pernah mendapat share `everyone` [S].
- `get_shared_doctypes(user)`: `DISTINCT share_doctype WHERE user=? OR everyone=1` (boot).
- `_get_users(doc)` (`docinfo.shared`): `has_permission(doctype, "read", doc, print_logs=False)` lalu
  `get_all("DocShare", fields=["*"], filters={share_doctype, share_name})`, selain itu `[]`.
- Boot `build_permissions`: DocType yang di-share ikut `can_read` (`user_limited` punya `User` di `can_read` karena
  dokumen User-nya sendiri di-share [O]).
- Snapshot: dua baris DocShare, masing-masing dokumen `User` milik user uji dengan read+write untuk dirinya [O DB].

### 2.8 Hook `has_permission` dan `permission_query_conditions` (FR-PERM-6)

- `has_controller_permissions(doc, ptype, user)`: `methods = hooks["has_permission"].get(doctype, []) + .get("*",
  [])`, dipanggil **terbalik** (`reversed`) lewat `frappe.call(method, doc=doc, ptype=ptype, user=user,
  debug=debug)` (argumen yang tidak ada di signature dibuang, mis. hook User `has_permission(doc, user)`). Hasil
  falsy pertama → `return bool(hasil)` (False). Hook **hanya bisa menolak**; `None` (lupa `return`) = tolak.
  Inilah makna "harus `true` eksplisit" di SPEC [K: hook `None` → `has_permission` dokumen False; tanpa dokumen hook
  tidak dipanggil → True].
- Hook `has_permission` hanya dipanggil di jalur per dokumen (`get_doc_permissions`), tidak di jalur DocType dan
  tidak untuk Administrator di `has_permission` (tapi tetap di `get_doc_permissions` Administrator).
- `permission_query_conditions`: `hooks[doctype] + hooks["*"]` berurutan, dipanggil `frappe.call(fn, user,
  doctype=doctype)`; hasil truthy berupa string dibungkus `RawCriterion("(" + c + ")")`, term pypika dipakai
  langsung; string kosong/`None` diabaikan [K]. Dipanggil juga untuk Administrator (hook biasanya mengembalikan
  `""`/`None` untuk Administrator, tetapi tidak semua: Communication mengecek role System Manager).
- Server Script tipe Permission Query (`get_server_script_map()["permission_query"][doctype]`) ikut menambah
  kondisi. Snapshot: tidak ada Server Script [O DB]; Karat tidak mengeksekusi Server Script (DEV-4).
- Bila tabel permission punya alias (join link), kondisi hook diubah menjadi `name IN (SELECT name FROM tabX WHERE
  ...)`.

### 2.9 Permlevel (FR-PERM-2) dan field

**Akses permlevel** (`Meta.get_permlevel_access(ptype="read", parenttype=None, *, user=None)`): permlevel unik dari
setiap baris `get_permissions(parenttype)` (permission parent bila meta child dan `parenttype` diisi) dengan `role
in roles(user)` dan `perm.get(ptype)`, dalam urutan kemunculan. Baris `if_owner` ikut dihitung. Administrator hanya
mendapat permlevel yang memang ada di DocPerm (semua role) [S]. `Document.get_permlevel_access(ptype="write")`
sama tetapi selalu memakai session user [S].

**Field yang diizinkan** (`model/__init__.py:get_permitted_fields(doctype, parenttype, user, permission_type,
ignore_virtual)`) [S][K]:

1. DocType di `CORE_DOCTYPES` (`core_doctypes_list`) kecuali `User` → `valid_columns` utuh.
2. `valid_columns` hanya default fields → `valid_columns`.
3. `permission_type` None → `"select"` bila `only_has_select_perm`, selain itu `"read"`.
4. `select`: `[*meta.default_fields, *get_select_fieldnames()]` = default fields + `search_fields` (atau `name`,
   selalu ditambah `name`) + `title_field` bila `show_title_field_in_link` dan permlevel 0. **`name` bisa muncul
   dua kali** [K]: `['name','owner','creation','modified','modified_by','docstatus','idx','title','status','name']`.
5. `read`: `get_permitted_fieldnames` = `[]` untuk child tanpa parenttype; semua field bernilai bila DocType tanpa
   permission; selain itu field bernilai (non `NO_VALUE_FIELDS`, non-virtual bila `ignore_virtual`) yang permlevel-nya
   di `permlevel_access`, dengan permlevel 0 ditambahkan bila tidak punya akses 0 tetapi ada dokumen DocType itu yang
   di-share read. Hasil: `default_fields` + optional fields yang ada di tabel (`_user_tags`, `_assign`, `_liked_by`,
   `_seen`) + (bila ada field diizinkan) `child_table_fields` untuk child + field diizinkan.

Contoh [K] KT User tanpa permlevel 1 (qty dan rate dipindah ke permlevel 1): `['name', 'owner', 'creation',
'modified', 'modified_by', 'docstatus', 'idx', 'title', 'amount', 'status', 'posting_date', 'user', 'notes']`.

**Field yang boleh difilter/diurut/di-group** (`Engine._get_filterable_fields`): `select` → semua field permlevel
0 + default + optional (+ `user_type` untuk User), kosong untuk child, semua kolom untuk CORE_DOCTYPES; `read` →
field diizinkan (+ `user_type` untuk User). Field opsional dan DocType tanpa permission selalu lolos. Melanggar →
`PermissionError` 403 `"You do not have permission to access field: <strong>{dt}.{f}</strong>"` judul
`Permission Error`; field Table yang permlevel-nya terakses → `ValidationError` judul `Invalid Field` ("is a table
field..."). Child dengan izin parent hanya `select` → `"You do not have permission to access child table field:
..."`. [K][O: `User.role_profile_name` 403 sebagai `user_limited`]

**Respons baca dokumen** (`Document.apply_fieldlevel_read_permissions`) [S][K]:

1. Administrator → tidak ada apa-apa (tanpa masking).
2. Bila semua field (parent + semua child table, termasuk computed) permlevel 0 → hanya `mask_fields()`.
3. `has_access_to = self.get_permlevel_access("read")` (role session user; permission parent untuk child).
4. Setiap field parent dengan permlevel > 0 di luar `has_access_to` → `delattr`; demikian juga field child.
5. `mask_fields()`.

Efek serialisasi `delattr` (field hilang dari `__dict__`, lalu `get_valid_dict` membaca `None`) [K]:

| Fieldtype hilang | `as_dict()` (`frappe.client.get`, `/api/v2` read, `savedocs`) | `as_dict(no_nulls=True)` (`getdoc`, `/api/resource` v1 read) |
| --- | --- | --- |
| Int, Check | `0` | `0` (tetap ada) |
| Float, Currency, Percent | `0.0` | `0.0` (tetap ada) |
| Data dan teks lain | `null` | key absen |

Jadi field numerik tersembunyi **bocor sebagai nol** dan tetap ada key-nya; ini bug upstream yang terlihat dan
harus ditiru (serializer Karat `karat-doc/src/serialize.rs` sudah mengoersi None ke 0 seperti upstream, jadi
cukup membuang key dari `Document.fields`).

**reportview `validate_fields`** membuang field permlevel tinggi yang aksesnya tidak dimiliki
(`meta.get_permlevel_access(parenttype=data.doctype)`, ptype read) dari `fields` sebelum query [K:
``['`tabKT Simple`.`name`', '`tabKT Simple`.`qty`', 'secret_note', 'title']`` menjadi
``['`tabKT Simple`.`name`', 'title']`` bila qty dan secret_note permlevel 1 tanpa akses].
`fields="*"` diekspansi `get_permitted_fields(doctype, parenttype, ignore_virtual=True)` (list berurutan) [O].

**Masking** (`mask=1` pada DocField): `Meta.get_masked_fields(parenttype)` = field ber-`mask` yang permlevel-nya di
luar `get_permlevel_access("mask", parenttype)` milik **session user** (bukan argumen `user`); Administrator `[]`;
di-cache Redis `masked_fields::{dt}::{parenttype}::{user}`. Nilai: Data Phone → 3 karakter + `XXXXXX`, Data Email →
`XXXXXX@domain`, Date `XX-XX-XXXX`, Time `XX:XX`, Datetime `XX-XX-XXXX XX:XX`, lainnya `XXXXXXXX`; nilai falsy tidak
disentuh. Berlaku di respons dokumen (`mask_fields`, flag `masked_fieldnames` supaya numerik tidak di-cast) dan di
hasil query ber-permission (`query_builder/utils.py:execute_query`, kecuali CORE_DOCTYPES). `getdoctype` mengirim
`masked_fields` (daftar fieldname) per user. Snapshot: 0 field `mask=1` [O DB, S-META-03].

### 2.10 Injeksi kondisi ke query list (FR-PERM-5)

`frappe.get_list` / `reportview` / `frappe.client.get_list` / `/api/resource` list / `/api/v2/document` list →
`Engine.get_query(..., ignore_permissions=False)`. `frappe.get_all` = `ignore_permissions=True` (tanpa satu pun
langkah di bawah) dan `limit_page_length=0` bila tidak diisi. Argumen `ignore_permissions` dari klien dibuang
(`reportview.DISALLOWED_PARAMS`, `get_newargs`) [S].

Urutan dalam `Engine.get_query` [S][K]:

1. `self.user = user or session.user`; `parent_doctype` hanya dipakai bila DocType adalah child
   (`frappe.is_table`). `flags.ignore_user_permissions_for_doctype == doctype` → abaikan User Permission (search,
   M4).
2. `check_select_permission`: `frappe.has_permission(doctype, "select", user, parent_doctype)` (tanpa log); gagal →
   `frappe.throw("Insufficient Permission for <strong>{dt}</strong>", PermissionError, title="Permission Error")`
   (403, `_server_messages` ber-`indicator: red`, `raise_exception: 1`, traceback untuk System User) [O].
   `permission_doctype = parent_doctype or doctype`.
3. `apply_fields` → `apply_field_permissions` (diam-diam, tanpa error):
   - `ptype = get_permission_type(doctype)` (`select` bila hanya select).
   - Kolom biasa: lolos bila optional atau di field diizinkan; `*` diekspansi dari **`set`** field diizinkan
     (urutan acak per proses, [K] `SELECT creation,owner,name,posting_date,...`).
   - Field child (`items.item`, `tabKT Child.item`): dibuang bila ptype `select`, bila permlevel field Table di
     parent tidak terakses, atau bila field child tidak diizinkan [K].
   - Field link (`simple.title`): field link harus diizinkan, user harus punya select/read DocType target, dan
     field target diizinkan.
   - `ChildQuery` (dict field child): serupa, field di dalamnya disaring.
   - Term lain (agregat dict, literal) selalu lolos.
   - Bila semua terbuang → `SELECT name`.
4. Filter, `or_filters`, limit, offset, distinct, group by, order by: setiap field dicek
   `check_filter_field_permission` (2.9).
5. `add_permission_conditions` (di akhir, sebagai `AND` terhadap WHERE yang ada):
   - Child dengan parent: parent Single → tanpa kondisi; selain itu `INNER JOIN tab<parent> ON
     tab<child>.parent = tab<parent>.name` dan kondisi memakai kolom parent [K].
   - `get_permission_conditions(permission_doctype, table)`:
     1. `role_perms = get_role_permissions(dt, user)`; tidak punya `read`/`select` → `shared = get_shared(dt,
        user)`; kosong → `Insufficient Permission` (403); ada → `name IN (shared)` saja.
     2. `requires_owner_constraint(role_perms)` (has_if_owner_enabled, `if_owner` tidak kosong, dan baik select
        maupun read tidak tersedia tanpa `if_owner`) → `owner = user`; **selain itu** kondisi User Permission
        (bukan keduanya).
     3. Kondisi User Permission (`get_user_permission_conditions`): untuk `[{"options": dt, "fieldname": "name"}] +
        meta.get_link_fields()` yang bukan `ignore_user_permissions`, kumpulkan `doc` dari entri `up[options]` yang
        `applicable_for` kosong, atau (field `name` dan `reference_doctype` diisi) `applicable_for ==
        reference_doctype`, atau `applicable_for == dt`. Bila ada: strict → `col IN (docs)`; non-strict →
        `IFNULL(col,'') = '' OR col IN (docs)`. Antar-field digabung `AND`.
     4. Tambah kondisi hook (2.8).
     5. Tidak ada kondisi → tanpa WHERE tambahan. Ada → `AND` semua, lalu bila ada share: `(kondisi) OR name IN
        (shared)` ("shared docs trump all other restrictions").
6. Metadata masking disimpan di query untuk `execute_query`.

`reportview.get_count` memakai query yang sama sebagai subquery (`SELECT COUNT(*) FROM (...)`), jadi kondisi
permission ikut [O: `user_perm` → 1]. `frappe.client.get_value` memanggil `has_permission(doctype)` dulu lalu
`get_list(limit_page_length=1)`, sehingga dokumen yang tersaring menghasilkan `{}`/tanpa `message` [O]; untuk Single
memakai `get_values_from_single` tanpa cek field [S][O].

### 2.11 Error, pesan, dan 403 vs 404

**`check_doctype_permission(doctype, ptype)`**: simpan `message_log`, kosongkan, `frappe.has_permission(doctype,
ptype, throw=True, ignore_share_permissions=True)`. Gagal → `flags.disable_traceback = True` dan re-raise
(`message_log` tetap berisi log baru saja); lolos → `message_log` dipulihkan.

**`frappe.has_permission(..., throw=True)`** gagal → bila ada `doc`, panggil `check_doctype_permission` dulu; lalu
`flags.error_message = "No permission for {doctype}[ {name}]"` dan `raise PermissionError` (tanpa pesan) [K: `"No
permission for KT Simple kt-simple-seed-2"`].

**`Document.check_permission(ptype)`** gagal → `_handle_permission_failure`: `check_doctype_permission(parenttype
bila child, selain itu doctype, ptype)`, lalu `raise_no_permission_to`: `flags.error_message = "You need the
'{ptype}' permission on <strong>{doctype}</strong> {name} to perform this action."` (child memakai parent),
`raise PermissionError` [O].

**`handle_does_not_exist_error`** membungkus `app.py:handle_exception` (dan `website/serve.py`): exception
`DoesNotExistError` yang punya atribut `doctype` (dibuat `DoesNotExistError(doctype=...)`: `Document.load_from_db`,
termasuk meta DocType tak dikenal yang dimuat sebagai dokumen `DocType`; `get_last_doc`; `delete_doc`) →
`check_doctype_permission(doctype)`; bila PermissionError, error itu yang dijawab. Hasilnya [O]:

| Kasus | Administrator | `user_limited` / `user_perm` | Guest |
| --- | --- | --- | --- |
| `getdoctype` DocType tak dikenal | 404 `DocType Nope DT not found` | 403 doctype access `DocType` | 403 not whitelisted |
| `reportview.get` DocType tak dikenal | 404 | 403 doctype access `DocType` | 403 not whitelisted |
| `/api/resource/Nope DT` | 404 | 403 doctype access `DocType` | |
| `getdoc` Error Log tidak ada | `{"message": []}` | 403 doctype access `Error Log` | 403 not whitelisted |
| `getdoc` KT Simple tidak ada | `{"message": []}` | `{"message": []}` | |
| `getpage` Page tidak ada | 404 | 403 doctype access `Page` | 403 (skenario `read/getpage_guest_not_found`) |
| `frappe.client.has_permission` KT Simple tidak ada | | 404 `KT Simple nope-x not found` | |
| `frappe.client.has_permission` Error Log tidak ada | | 403 doctype access `Error Log` | |

Pesan `_server_messages` untuk 403 akibat konversi ini hanya log izin (pesan "not found" hilang karena
`message_log` dikosongkan), tanpa `exception`/`exc` (disable_traceback), dengan `_error_message` [O].

**Bentuk body** [O]:

- v1, System User, `raise_no_permission_to`: `exception: "frappe.exceptions.PermissionError"`, `exc_type`, `exc`,
  `_server_messages` (log izin, `title: "Message"`, tanpa indicator), `_error_message`.
- v1, `check_doctype_permission` (Guest atau user tanpa hak DocType): `exc_type`, `_server_messages`,
  `_error_message`, tanpa `exception`/`exc`.
- v1, Engine `Insufficient Permission`: `exception: "frappe.exceptions.PermissionError: Insufficient Permission for
  <strong>X</strong>"` (System User), `exc_type`, `exc`, `_server_messages` dengan `title: "Permission Error"`,
  `indicator: "red"`, `raise_exception: 1`, `__frappe_exc_id`.
- v2: `{"errors": [{"type": "PermissionError", "exception": "<traceback>" (System User), "message", "as_table",
  "title", "indicator"?}]}`; `_error_message` tidak dikirim.
- Guest: header `WWW-Authenticate: Bearer resource_metadata=...` dan cookie Guest (sudah di-port M1).

### 2.12 Perilaku per endpoint

| Endpoint | Cek permission upstream | Administrator | `user_limited` (KT User) | `user_perm` (UP KT Simple = seed-1) | Guest |
| --- | --- | --- | --- | --- | --- |
| `frappe.desk.form.load.getdoctype` | **Tidak ada** (hanya 404→403 lewat handler) | 200 | 200 untuk DocType apa pun, mis. Error Log [O] | sama | 403 not whitelisted |
| `frappe.desk.form.load.getdoc` | `get_doc`; tidak ada → `check_doctype_permission` + `[]`; `check_permission("read")`; `apply_fieldlevel_read_permissions`; `docinfo.permissions` = `get_doc_permissions` | 200, permissions `allow_everything` | seed mana pun 200; permissions `{"if_owner":{},"has_if_owner_enabled":false,"select":0,"read":1,...}`; KT Single read-only `{"if_owner":{},"has_if_owner_enabled":false,"select":0,"read":1,"write":0,...}` [O] | seed-1 200; seed-2 403 `Not allowed for KT Simple: kt-simple-seed-2` + `_error_message` [O] | 403 not whitelisted |
| `frappe.desk.reportview.get`/`get_list`/`get_count` | Engine | semua | semua seed, `secret_note` (KT User punya permlevel 1) [O] | hanya seed-1; count 1 [O] | 403 not whitelisted |
| `frappe.client.get_list` | Engine | | | hanya seed-1 [O] | 403 not whitelisted |
| `frappe.client.get` | `check_permission` + fieldlevel; `as_dict()` dengan null | | | seed-2 403, seed-1 200 dengan null [O] | |
| `frappe.client.get_value` | `has_permission(doctype)` lalu `get_list` | | Error Log 403 `No permission for Error Log` (`frappe.throw`, indicator red) [O] | seed-2 `{"message": {}}`; `as_dict=0` body `{}` [O] | |
| `frappe.client.get_single_value` | `has_permission(doctype)` | | KT Single `""` [O] | | |
| `frappe.client.has_permission` | `frappe.has_permission(dt, perm_type.lower(), docname)` | `submit` pada non-submittable True [K] | `Submit` → false; User sendiri true (share); `Administrator` false (hook) [O] | seed-2 write false [O] | |
| `frappe.client.get_doc_permissions` | `get_lazy_doc` (tidak ada → `{}` + pesan "not found" **bocor** di `_server_messages`, status 200); read 0 → `{}` | | User sendiri `{}` (share tidak dihitung) [O] | seed-2 `{}` [O] | |
| `GET /api/resource/<dt>` | `frappe.client.get_list` | | | hanya seed-1 [O] | 403 Insufficient Permission [O] |
| `GET /api/resource/<dt>/<name>` | `check_permission` + fieldlevel; `__json__` (no_nulls) | | | seed-2 403 dengan traceback [O] | 403 doctype access, tanpa traceback, `_error_message: "No permission for KT Simple"` [O] |
| `GET /api/v2/document/<dt>` | Engine mode qb (tanpa compat), `has_next_page` | | | `{"has_next_page": false, "data": [seed-1]}` [O] | 403 `errors` [O] |
| `GET /api/v2/document/<dt>/<name>` | `check_permission` + fieldlevel; `as_dict()` dengan null | | | seed-2 403 `errors` dengan `exception` traceback [O] | 403 `errors` [O] |
| `GET /api/v2/doctype/<dt>/count` | `reportview.get_count` | | Error Log 403 [O] | 1 [O] | 403 Insufficient [O] |
| `GET /api/v2/doctype/<dt>/meta` | `only_for("All")` | | 200 | | 403 tanpa pesan [O] |
| `user_permission.get_current_user_permissions` | `get_user_permissions(session.user)` | `{}` [O] | `{}` [O] | struktur 2.6 [O] | 403 not whitelisted [O] |
| `session_default_settings.get_session_default_values` | `get_user_default` + `not_in_user_permission` | | | `"[]"` (tanpa Session Default) [O] | 403 |
| Boot `/desk` `user.can_*`, `user.user_permissions` | `UserPermissions.build_permissions`, hook `send_user_permissions` | | 17 list [O] | `user_permissions` struktur 2.6 [O] | |
| `getdoctype` → `FormMeta.load_kanban_column_fields` | `frappe.get_list("Kanban Board")` sebagai user pembangun cache; PermissionError → key `__kanban_column_fields` tidak di-set | `[]` | Desk User punya read Kanban Board → query dengan hook | | |

Catatan form meta: `doctype_form_meta::{dt}` di-cache site-wide (`client_cache`); isi `__kanban_column_fields`
bergantung pada user yang pertama membangun cache (bug cache upstream), sedangkan `masked_fields` dihitung per user
saat `as_dict` [S].

### 2.13 Keadaan fixture oracle [O DB]

`tabDocPerm` DocType KT (permlevel, if_owner, select/read/write/create/delete/submit/cancel/amend, report/export/
import/share/print/email):

```text
KT Parent       System Manager 0 0  0 1 1 1 1 0 0 0  1 1 0 1 1 1
KT Parent       KT User        0 0  0 1 1 1 1 0 0 0  1 1 0 1 1 1
KT Series       System Manager / KT User sama dengan KT Parent
KT Simple       System Manager 0 0  0 1 1 1 1 0 0 0  1 1 0 1 1 1
KT Simple       System Manager 1 0  0 1 1 0 0 0 0 0  0 0 0 0 0 0
KT Simple       KT User        0 0  0 1 1 1 1 0 0 0  1 1 0 1 1 1
KT Simple       KT User        1 0  0 1 0 0 0 0 0 0  0 0 0 0 0 0
KT Single       System Manager 0 0  0 1 1 1 0 0 0 0  0 0 0 1 1 1
KT Single       KT User        0 0  0 1 0 0 0 0 0 0  0 0 0 0 0 0
KT Submittable  System Manager / KT User: read write create delete submit cancel amend report export share print email
```

- Field: KT Simple `secret_note` permlevel 1 (KT User **bisa** membacanya), `user` Link User; KT Parent `simple`
  Link KT Simple dan `items` Table KT Child; tidak ada `ignore_user_permissions=1` atau `mask=1`.
- `tabCustom DocPerm` 0 baris; `tabUser Permission` 1 baris (`user_perm`, KT Simple, `kt-simple-seed-1`,
  `applicable_for` NULL, `apply_to_all_doctypes` 1, `is_default` 0, `hide_descendants` 0); `tabDocShare` 2 baris
  (dokumen User milik masing-masing user uji, read+write, bukan everyone); `tabHas Role` user uji: KT User.
- System Settings: `apply_strict_user_permissions` 0, `disable_document_sharing` 0. Tidak ada DocPerm untuk role
  `Guest`; role `All` punya baris di 19 DocType inti (Address, Communication `if_owner`, Module Def, Notification
  Log, ToDo, File, ...).
- DocPerm inti yang berguna sebagai bahan uji tanpa mengubah fixture: User (Desk User **select** saja, System
  Manager permlevel 1), Role (Desk User select), Module Def (All select+read), Kanban Board (Desk User read + baris
  `if_owner` write/create), Note (Desk User read + `if_owner` write/create/share, permlevel 1 read), Communication
  (All `if_owner` read; permlevel 1 dan 2 hanya System Manager), Version/Error Log/DocShare/DocType/Page (tanpa
  role KT User).

Akibatnya `if_owner`, field yang tersembunyi permlevel, Custom DocPerm, share atas dokumen KT, `applicable_for`,
strict, dan masking **tidak bisa diuji difftest dengan snapshot sekarang** pada DocType KT (lihat 5.4 dan
pertanyaan terbuka).

## 3. Contoh request/response nyata (oracle, 7 Des 2026)

Semua [O]. `__frappe_exc_id` ditulis `<EXC_ID>`, traceback `exc` disingkat `<EXC>`. Header Desk: `Accept:
application/json`, `X-Requested-With: XMLHttpRequest`.

```http
GET /api/method/frappe.desk.reportview.get?doctype=KT%20Simple&fields=["name","title","secret_note"]&order_by=creation%20asc
Cookie: sid=<SID user_perm>

200
{"message":{"keys":["name","title","secret_note"],"values":[["kt-simple-seed-1","Alpha",null]],"user_info":{}}}
```

```http
GET /api/method/frappe.desk.form.load.getdoc?doctype=KT%20Simple&name=kt-simple-seed-2   (user_perm)

403
{"exception":"frappe.exceptions.PermissionError","exc_type":"PermissionError","exc":"<EXC>",
 "_server_messages":"[\"{\\\"message\\\":\\\"Not allowed for KT Simple: kt-simple-seed-2\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\"}\"]",
 "_error_message":"You need the 'read' permission on <strong>KT Simple</strong> kt-simple-seed-2 to perform this action."}
```

```http
GET /api/resource/KT%20Simple/kt-simple-seed-1   (Guest, tanpa cookie)

403 FORBIDDEN
Content-Type: application/json
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
WWW-Authenticate: Bearer resource_metadata="http://oracle.localhost/.well-known/oauth-protected-resource"
Set-Cookie: sid=Guest; ... ; system_user=no; full_name=Guest; user_id=Guest; user_lang=en

{"exc_type":"PermissionError","_server_messages":"[\"{\\\"message\\\":\\\"User <strong>Guest</strong> does not have doctype access via role permission for document <strong>KT Simple</strong>\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\"}\"]","_error_message":"No permission for KT Simple"}
```

```http
GET /api/resource/KT%20Simple   (Guest)
403 {"exc_type":"PermissionError","_server_messages":"[\"{\\\"message\\\":\\\"Insufficient Permission for <strong>KT Simple</strong>\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Permission Error\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<EXC_ID>\\\"}\"]"}

GET /api/v2/document/KT%20Simple   (Guest)
403 {"errors":[{"type":"PermissionError","message":"Insufficient Permission for <strong>KT Simple</strong>","as_table":false,"title":"Permission Error","indicator":"red"}]}

GET /api/v2/document/KT%20Simple/kt-simple-seed-2   (user_perm)
403 {"errors":[{"type":"PermissionError","exception":"Traceback (most recent call last):\n ...","message":"Not allowed for KT Simple: kt-simple-seed-2","as_table":false,"title":"Message"}]}
```

```http
GET /api/method/frappe.desk.form.load.getdoctype?doctype=Nope%20DT   (user_limited)
403 {"exc_type":"PermissionError","_server_messages":"[\"{\\\"message\\\":\\\"User <strong>user_limited@example.com</strong> does not have doctype access via role permission for document <strong>DocType</strong>\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\"}\"]","_error_message":"No permission for DocType"}

(Administrator) 404 {"exc_type":"DoesNotExistError","_server_messages":"[\"{\\\"message\\\":\\\"DocType Nope DT not found\\\",...\"]"}
```

```http
GET /api/method/frappe.desk.form.load.getdoc?doctype=Error%20Log&name=nope-x   (user_limited)
403 {"exc_type":"PermissionError","_server_messages":"[\"{\\\"message\\\":\\\"User <strong>user_limited@example.com</strong> does not have doctype access via role permission for document <strong>Error Log</strong>\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\"}\"]","_error_message":"No permission for Error Log"}

GET ...getdoc?doctype=KT%20Simple&name=nope-x   (user_perm)
200 {"message":[]}
```

```http
GET /api/method/frappe.client.get_doc_permissions?doctype=KT%20Simple&docname=kt-simple-seed-1   (user_perm)
200 {"message":{"permissions":{"if_owner":{},"has_if_owner_enabled":false,"select":0,"read":1,"write":1,"create":1,"delete":1,"submit":0,"cancel":0,"amend":0,"print":1,"email":1,"report":1,"import":0,"export":1,"share":1}}}

GET ...get_doc_permissions?doctype=KT%20Simple&docname=kt-simple-seed-2   (user_perm)
200 {"message":{"permissions":{}}}

GET ...get_doc_permissions?doctype=KT%20Simple&docname=nope-x   (user_perm)
200 {"message":{"permissions":{}},"_server_messages":"[\"{\\\"message\\\":\\\"KT Simple nope-x not found\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Message\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<EXC_ID>\\\"}\"]"}

GET ...has_permission?doctype=KT%20Simple&docname=nope-x&perm_type=write   (user_perm)
404 {"exc_type":"DoesNotExistError","_server_messages":"[\"{\\\"message\\\":\\\"KT Simple nope-x not found\\\",...}\"]"}

GET ...has_permission?doctype=User&docname=Administrator&perm_type=read   (user_limited)
200 {"message":{"has_permission":false}}
```

```http
GET /api/method/frappe.desk.reportview.get?doctype=User&fields=["name","full_name","email","user_type","roles.role"]
    &filters=[["email","like","%example.com"]]&order_by=name asc   (user_limited, User hanya select)
200 {"message":{"keys":["name","full_name"],"values":[["user_limited@example.com","User Terbatas"],["user_perm@example.com","User Permission"]],"user_info":{}}}

...filters=[["role_profile_name","=","x"]]
403 {"exception":"frappe.exceptions.PermissionError: You do not have permission to access field: <strong>User.role_profile_name</strong>","exc_type":"PermissionError","exc":"<EXC>","_server_messages":"[\"{\\\"message\\\":\\\"You do not have permission to access field: <strong>User.role_profile_name</strong>\\\",\\\"as_table\\\":false,\\\"title\\\":\\\"Permission Error\\\",\\\"indicator\\\":\\\"red\\\",\\\"raise_exception\\\":1,\\\"__frappe_exc_id\\\":\\\"<EXC_ID>\\\"}\"]"}
```

Perbedaan v1 vs v2 read untuk dokumen yang sama (`user_perm`, seed-1): v1 `{"data": {"name": ..., "title":
"Alpha", "qty": 1, "rate": 1000.5, "amount": 0.0, "status": "Open", "doctype": "KT Simple"}}` (tanpa null), v2 sama
ditambah `"posting_date": null, "user": null, "notes": null, "secret_note": null` sebelum `doctype` [O].

## 4. SQL yang dihasilkan upstream [K]

Diambil dengan `DatabaseQuery(dt).execute(run=0, ...)` lalu `.walk()` di `bench console` (tanpa general log, tanpa
mengubah konfigurasi). Parameter pypika ditulis `%(paramN)s`.

```sql
-- Administrator / user_limited, KT Simple: tanpa WHERE tambahan
SELECT `name`,`title`,`secret_note` FROM `tabKT Simple` ORDER BY `creation` DESC

-- user_perm, KT Simple (UP non-strict pada field `name`)
SELECT `name`,`title`,`secret_note` FROM `tabKT Simple`
WHERE IFNULL(`name`,'')='' OR `name` IN ('kt-simple-seed-1') ORDER BY `creation` DESC

-- user_perm, KT Parent (UP lewat Link `simple`)
SELECT `name`,`simple` FROM `tabKT Parent`
WHERE IFNULL(`simple`,'')='' OR `simple` IN ('kt-simple-seed-1') ORDER BY `creation` DESC

-- user_perm, KT Child dengan parent_doctype=KT Parent: join parent, kondisi di parent
SELECT `tabKT Child`.`name`,`tabKT Child`.`item` FROM `tabKT Child`
JOIN `tabKT Parent` ON `tabKT Child`.`parent`=`tabKT Parent`.`name`
WHERE IFNULL(`tabKT Parent`.`simple`,'')='' OR `tabKT Parent`.`simple` IN ('kt-simple-seed-1')
ORDER BY `tabKT Child`.`creation` DESC

-- user_perm, filter + or_filters + dua UP (seed-3 applicable_for KT Parent) [simulasi]
SELECT `name` FROM `tabKT Parent` WHERE `title`='a' AND (`title`='b' OR `total`=1)
AND (IFNULL(`simple`,'')='' OR `simple` IN ('kt-simple-seed-1','kt-simple-seed-3')) ORDER BY `creation` DESC

-- user_limited, User (Desk User select saja): email dan roles.role dibuang, hook + share
SELECT `name`,`full_name` FROM `tabUser`
WHERE ((((`tabUser`.name not in ('Guest', 'Administrator')))) OR (`name` IN ('user_limited@example.com')))
ORDER BY `creation` DESC

-- user_limited, User fields=["*"]: urutan dari set Python
SELECT `creation`,`modified_by`,`full_name`,`modified`,`name`,`owner`,`docstatus`,`idx` FROM `tabUser` WHERE ...

-- user_limited, Communication (All if_owner read -> owner constraint, lalu hook)
SELECT `name`,`subject` FROM `tabCommunication`
WHERE `owner`='user_limited@example.com' AND (`tabCommunication`.communication_medium!='Email') ORDER BY `creation` DESC

-- user_limited, hook lain
... FROM `tabKanban Board` WHERE ((`tabKanban Board`.private=0 or `tabKanban Board`.owner='user_limited@example.com'))
... FROM `tabToDo` WHERE ((`tabToDo`.allocated_to = 'user_limited@example.com' or `tabToDo`.assigned_by = 'user_limited@example.com' or `tabToDo`.owner = 'user_limited@example.com'))
... FROM `tabNote` WHERE ((`tabNote`.owner = 'user_limited@example.com' or `tabNote`.public = 1))
... FROM `tabNotification Log` WHERE ((`tabNotification Log`.for_user = 'user_limited@example.com'))
... FROM `tabRole` / `tabModule Def`: tanpa WHERE
... FROM `tabFile` WHERE ( ... puluhan klausa `attached_to_doctype` = X AND EXISTS (SELECT 1 FROM tabX WHERE ... owner = user) ... )

-- reference_doctype=KT Parent membuat UP applicable_for=KT Parent berlaku pada field `name` KT Simple
-- ignore_user_permissions=True: tanpa WHERE
```

Simulasi [K] dengan meta KT Simple yang DocPerm-nya diubah di memori:

```sql
-- S1: KT User hanya if_owner -> owner constraint, UP tidak dipakai
SELECT `name` FROM `tabKT Simple` WHERE `name` LIKE 'kt-%' AND `owner`='user_limited@example.com'
-- S1 + satu dokumen di-share
... WHERE `name` LIKE 'kt-%' AND (`owner`='user_limited@example.com' OR `name` IN ('kt-simple-seed-2'))
-- S2: read tanpa if_owner, write/delete if_owner -> tanpa kondisi
SELECT `name` FROM `tabKT Simple` ORDER BY `creation` DESC
-- S3: qty/rate permlevel 1 tanpa akses: field dibuang dari SELECT, filter/order/group di field itu 403
SELECT `name`,`title` FROM `tabKT Simple` ...      -- fields name,title,qty,secret_note
-- S4: select saja: SELECT hanya search fields (title,status) + default; filter qty (permlevel 0) boleh
SELECT `name`,`title`,`status` FROM `tabKT Simple` ...; ... WHERE `qty`=1 ...
-- S5: tanpa role perm, hanya share
SELECT `name` FROM `tabKT Simple` WHERE `name` LIKE 'kt-%' AND `name` IN ('kt-simple-seed-2','kt-simple-seed-3')
-- S7: strict
SELECT `name` FROM `tabKT Parent` WHERE `simple` IN ('kt-simple-seed-1')
-- S9: hook permission_query_conditions + share
... WHERE `name` LIKE 'kt-%' AND (`tabKT Simple`.owner = 'user_limited@example.com')
... WHERE (((`tabKT Simple`.owner = 'user_limited@example.com')) OR (`name` IN ('kt-simple-seed-2')))
```

Query pembantu yang dijalankan upstream per request (non-Administrator) [S]: `Has Role` (cache Redis), `User.user_type`
(cache dokumen), `User Permission` (cache Redis), `DocShare` (`get_shared`, tanpa cache), `Permission Type`
(`site_cache`), plus query hook.

## 5. Kebutuhan M2

### 5.1 Wajib nyata di M2

1. **FR-PERM-1**: `get_roles` (dipindah dari boot), `get_rights`/`allow_everything`, `get_role_permissions` lengkap
   (termasuk `if_owner`), `only_has_select_perm`, `has_permission` untuk semua ptype (doctype dan dokumen, child,
   Single), `get_doc_permissions`, `check_doctype_permission`, `frappe.has_permission(throw)`,
   `Document.check_permission` dengan pesan dan flag persis.
2. **FR-PERM-2**: `get_permlevel_access`, `get_permitted_fields` (read/select), field filterable, `apply_field_permissions`
   di mesin query, `validate_fields` reportview, `apply_fieldlevel_read_permissions` untuk `getdoc`,
   `frappe.client.get`, REST read; owner constraint list; `if_owner` per dokumen.
3. **FR-PERM-3**: `get_user_permissions` (struktur 2.6 termasuk turunan nested set), `filter_allowed_docs_for_doctype`,
   `has_user_permission` (langkah 1 dan 2, strict, `ignore_user_permissions` per field, tree create), kondisi list
   (`reference_doctype`, `ignore_user_permissions`), `get_user_default`/`not_in_user_permission` (S-MISC-01),
   `get_current_user_permissions`.
4. **FR-PERM-4**: `get_shared`, `get_shared_doctypes`, `false_if_not_shared`, share di kondisi list dan di
   `get_permitted_fieldnames`, `docinfo.shared` (`_get_users`).
5. **FR-PERM-5**: injeksi di mesin query untuk semua jalur `get_list` (reportview, `frappe.client.*`, REST v1/v2 list
   dan count, `notification_log`, kanban form meta); `get_all` tanpa permission.
6. **FR-PERM-6**: registri hook Rust (path bertitik → implementasi) untuk `has_permission` dan
   `permission_query_conditions`, semantik "tolak kecuali true", dan fail-closed D-4 untuk path manifest yang belum
   di-port. Port minimal: User, Notification Log, Kanban Board (S-META-04), ToDo, Note (semua string SQL sederhana).
7. **FR-PERM-7**: Administrator (bypass `has_permission`, `allow_everything`, semua Role, UP `{}`, tanpa
   fieldlevel/masking, hook tetap untuk query dan `get_doc_permissions`), Guest (`["Guest"]`, UP `{}`, share tanpa
   `everyone`), role otomatis (`All`, `Guest`, `Desk User`; Has Role otomatis diabaikan).
8. **`handle_does_not_exist_error`** global di `karat-http:handle_exception` (bagian 2.11), termasuk atribut
   `doctype` pada `DoesNotExistError` dari `get_doc`, meta, dan `getpage`.
9. Masking (`get_masked_fields`, `mask_field_value`, masking hasil query) untuk menghapus S-META-03; murah setelah
   `get_permlevel_access` ada, walau snapshot tidak punya field `mask`.

### 5.2 Stub M1 yang terhapus

| Stub | Cara hapus |
| --- | --- |
| S-QUERY-01 | `Access::User` diganti rencana permission dari `karat-perm` (7.3); `get_form_params` tidak lagi menolak non-Administrator; `fields *` dengan permission diekspansi (lihat jebakan 6.10); `notification_log` non-Administrator lewat hook Notification Log |
| S-DOC-02 | Bagian baca: `form/load.rs:check_read` → `check_doctype_permission` + `check_permission("read")` + `apply_fieldlevel_read_permissions`; `docinfo.rs:doc_permissions` → `get_doc_permissions`; `save.rs:check_permission` → `has_permission` nyata (create/write). Bagian yang tidak terkait permission (`get_default_based_on_another_field`, default user ganda untuk Link) dan `validate_higher_perm_levels` untuk `savedocs` non-Administrator: lihat 5.3 |
| S-META-03 | `masked_fields` dari `karat-perm` (`get_permlevel_access("mask")` session user), dioper ke `FormMeta::to_json` |
| S-META-04 | `load_kanban_column_fields` memanggil `frappe.get_list("Kanban Board", ...)` lewat `PermBridge`; `PermissionError` → key tidak di-set |
| S-BOOT-20 | `boot/user.rs:user_permissions` memakai `karat_perm::get_user_permissions`. Catatan: boot non-Administrator masih tertahan guard S-BOOT-01 sampai M4, jadi verifikasi M2 lewat `get_current_user_permissions` (difftest) dan uji DB |
| S-MISC-01 | Bagian User Permission: `get_user_default` dan `not_in_user_permission` (dengan quirk `unscrub`). Bagian bahasa selain `en` tetap stub (M7): pecah baris stub |
| S-MISC-03 | Cabang "Page tidak ada untuk non-Administrator": `DoesNotExistError(doctype="Page")` dijawab handler global. Cabang Jinja/module/virtual tetap (M4): persempit baris stub |
| S-QUERY-03 (sebagian) | Cabang "DocType ber-hook `permission_query_conditions`": hook yang di-port jalan nyata; path yang belum di-port tetap D-4 dengan baris stub baru yang lebih sempit |
| S-DOC-10 (sebagian) | Cabang "hook `has_permission` untuk DocType itu" di `docinfo`: nyata untuk hook yang di-port |
| S-WWW-06 | Dijadwalkan M2 bersama S-AUTH-05: `check_app_permission` = System User dan `System Manager` di roles |

### 5.3 Boleh ditunda

| Item | Milestone | Alasan |
| --- | --- | --- |
| `validate_higher_perm_levels` dan `savedocs`/insert oleh non-Administrator end-to-end | M3 (FR-PERM jalur tulis, FR-DOC-4) | SPEC: jalur tulis M3. Rekomendasi: `has_permission(create/write)` sudah nyata di M2, tetapi `savedocs` non-Administrator tetap stub sempit sampai reset nilai permlevel di-port (atau port sekalian di M2 karena kecil, ~40 baris) |
| Default dokumen baru dari User Permission (`create_new.set_user_and_static_default_values`) | M3 | Hanya terlihat saat insert; logikanya ikut `karat-perm` (`filter_allowed_docs_for_doctype`) |
| Hook frappe yang besar (File `get_permission_query_conditions` dengan EXISTS per DocType, Communication `User Email`, Dashboard Chart, Number Card, Workflow Action, Prepared Report, Contact/Address, Flow) | M4–M6 sesuai DocType-nya | Tidak di jalur Desk KT. Fail-closed D-4 |
| `get_doctypes_with_read`, `flags.ignore_user_permissions_for_doctype` (search_link) | M4 (FR-DESK) | Pemakai di search/link |
| Boot `user.can_*` untuk non-Administrator di `/desk` | M4 | Guard S-BOOT-01; fungsi dipindah ke `karat-perm` dan diuji DB di M2 |
| `has_website_permission`, `website/serve.py` dengan `handle_does_not_exist_error` | M4 | Renderer website (S-WWW-01) |
| Server Script Permission Query | Tidak (DEV-4) | Fail-closed: bila ada Server Script `Permission Query` aktif untuk DocType yang di-query, D-4 (bukan diabaikan, supaya tidak bocor) |
| Cache Redis `roles`, `user_permissions`, `masked_fields` | M3 (saat ada jalur tulis yang perlu invalidasi) | Lihat 7.6 |

### 5.4 Data uji yang tidak ada di snapshot

Perilaku berikut hanya bisa diuji unit/DB-test atau difftest setelah fixture diperluas (keputusan, bagian
pertanyaan terbuka): `if_owner` per dokumen dan owner constraint di DocType KT, field tersembunyi permlevel (KT
User membaca permlevel 1), Custom DocPerm, share dokumen KT dan `everyone`, `applicable_for`, `is_default`, tree
`hide_descendants`, masking, strict. Usulan fixture minimal di 7.7.

## 6. Jebakan dan kasus tepi (harus ditiru)

1. **`if_owner` dan `has_permission` tanpa dokumen** mengembalikan True untuk `read`/`select` walau user tidak
   memiliki dokumen apa pun [K]. List lalu disaring owner. Write/delete tanpa dokumen False.
2. **`create` tidak pernah masuk `if_owner`**; saat User Permission gagal tetapi user pemilik, hak menjadi isi
   `if_owner` + `create: 0` (dict pendek tanpa key lain) [K].
3. **Owner constraint menggantikan User Permission di list** (bukan `AND`): `requires_owner_constraint` → kondisi UP
   tidak dibangun sama sekali [K].
4. **Share mengalahkan semua batasan list** (`(...) OR name IN (shared)`), tetapi `get_doc_permissions` tidak
   menghitung share [O]. `docinfo.permissions` untuk dokumen yang hanya terbaca lewat share berisi `read: 0`.
5. **`get_doc_permissions` untuk dokumen yang tidak ada** (`frappe.client.get_doc_permissions`) → 200 `{"permissions":
   {}}` plus `_server_messages` "not found" dari `frappe.throw` yang tertangkap [O].
6. **DocType tak dikenal** untuk user tanpa read DocType menjadi 403 `DocType` di semua jalur yang memuat meta
   (`getdoctype`, `reportview`, `/api/resource`) [O]. Guest untuk `/api/resource/<tak dikenal>/<name>` justru 500
   `ImportError` (controller dimuat dulu, S-DOC-01) [O].
7. **`getdoctype` tanpa cek permission** [O].
8. **Field numerik tersembunyi bocor `0`/`0.0`** dan key-nya tetap ada di `getdoc`/v1 (tabel 2.9) [K].
9. **`apply_to_all_doctypes` diabaikan**; hanya `applicable_for` [S].
10. **`fields=["*"]` di Engine** (`frappe.client.get_list`, `/api/resource`, `/api/v2`, juga untuk Administrator karena
    `ignore_permissions=False`) diekspansi dari `set` → urutan kolom acak per proses [K]. reportview tidak terkena
    (ekspansi `get_permitted_fields` berurutan sebelum Engine) [O]. Karat: urutan `get_permitted_fields` dan perluas
    DEV-14; difftest perlu membandingkan key objek tanpa urutan untuk langkah ini.
11. **`name` ganda** di `get_permitted_fields` mode select bila `name` bukan bagian `search_fields` [K] (tidak
    berpengaruh pada SELECT karena Engine memakai set, tetapi terlihat di reportview `fields=*` user select-only).
12. **`not_in_user_permission` memakai `frappe.unscrub(key)`** (title-case): `kt_simple` → `Kt Simple`, sehingga
    User Permission KT Simple **tidak** cocok dan default sesi tidak disaring [S]. DocType yang namanya title-case
    biasa (mis. `Company`) cocok.
13. **Entri turunan nested set** memakai `false` (bool) untuk `is_default`/`hide_descendants`, entri asli `0`/`1` [S].
14. **Administrator `has_permission(dt, "submit")` True** untuk DocType tidak submittable, tetapi `docinfo`/
    `get_doc_permissions` menolkan `submit` [K][O].
15. **Hook `has_permission` hanya bisa menolak**; `None` = tolak; urutan dipanggil terbalik; argumen disaring sesuai
    signature [K].
16. **Hook `permission_query_conditions` tetap dipanggil untuk Administrator** [S]; string kosong/None diabaikan.
17. **Pesan log `has_permission`** hanya dikirim bila ditolak, user memeriksa dirinya sendiri, dan `print_logs`.
    Panggilan bertingkat dengan `print_logs=True` (select → read) mengganti list log milik pemanggil luar; log luar
    hilang [S]. Pesan "does not have access to this document" hanya ditambahkan bila belum ada log lain (mis. UP
    atau hook sudah menulis log) [O].
18. **`check_doctype_permission` mengosongkan `message_log`** dan tidak memulihkannya saat gagal, jadi pesan "not
    found" asli hilang dari 403 [O]; `disable_traceback` membuat `exception`/`exc` hilang walau System User [O].
19. **`get_masked_fields` memakai session user**, bukan argumen `user` Engine [S].
20. **Form meta di-cache site-wide**: `__kanban_column_fields` mengikuti user pertama yang membangun cache
    (termasuk kemungkinan key absen bila user itu tanpa hak Kanban Board) [S].
21. **`reportview.validate_fields`** memanggil `get_permlevel_access(parenttype=data.doctype)` dengan doctype utama
    sebagai parenttype (tidak berpengaruh untuk DocType non-child) [S].
22. **Langkah 2 `has_user_permission` untuk baris child** memakai `doctype` dokumen utama untuk `applicable_for`,
    bukan DocType child [S].
23. **Single**: strict tidak berlaku; `has_permission` tanpa dokumen untuk Single dicek per dokumen (nama = DocType).
    `frappe.client.get_value` untuk Single tidak memeriksa field (`get_values_from_single`) [S].
24. **`frappe.client.get_value`** `as_dict=0` dan tidak ada hasil → `None` → body `{}` tanpa key `message` [O].
25. **`apply_field_permissions` diam-diam**, sedangkan filter/order/group pada field yang sama 403 [K][O].
26. **Kondisi hook** adalah string SQL mentah upstream (Communication bahkan memakai kutip ganda tanpa escape). Di
    Rust, hook mengembalikan ekspresi bertipe dengan nilai di-bind (FR-DB-4); hasil baris harus sama, teks SQL tidak
    perlu sama.
27. **Precedence**: Engine menulis `filters AND (or_filters) AND (perm)`; kondisi UP antar-field `AND`, di dalam field
    `IFNULL(..)='' OR IN (..)` [K]. Jangan sampai `OR` bocor keluar kurung saat dibangun dengan sea-query.
28. **`get_shared` untuk `has_permission` doctype-level** mencari minimal satu share dengan hak itu (`limit=1`), jadi
    satu share write membuat `has_permission(dt, "write")` True tanpa dokumen [S].
29. **`only_for` untuk Guest** di v2 meta → 403 tanpa `message` [O].
30. **Login paralel user yang sama 500** (gate1 kejutan 13): skenario per user harus serial (harness sudah).

## 7. Usulan desain Rust

### 7.1 Posisi crate

Graf sekarang: `karat-core ← karat-db ← karat-http ← karat-sdk ← karat-meta ← karat-doc ← karat-desk`, `karat-auth`
(core, db, http), `karat-doc` juga bergantung `karat-auth`. `karat-perm` masih kosong (`crates/karat-perm/src/lib.rs`,
tanpa dependency).

Usulan:

```text
karat-core ← karat-db ← karat-http ← karat-sdk ← karat-meta ← karat-perm ← karat-doc ← karat-desk
                                                                   ↑
                                                karat-cli mendaftarkan PermBridge ke Registry
```

- `karat-perm` bergantung pada `karat-core`, `karat-db` (SQL dan tipe `PermPlan`), `karat-sdk` (manifest hook dan
  registri hook Rust), `karat-meta` (`get_meta`, `is_table`, cache meta). Tidak bergantung pada `karat-doc`: perm
  menerima `karat_core::Document` dan memuat dokumen "lazy" sendiri (SELECT baris + child bila perlu) untuk
  `has_permission(dt, ptype, docname)`.
- Crate di bawah perm yang butuh permission memakai trait `PermBridge` yang didefinisikan di `karat-http` (pola
  `SessionLayer`): `reg.perm_bridge(Arc::new(karat_perm::Bridge))`, pipeline menaruh `Arc<dyn PermBridge>` di
  `ctx.ext` (seperti `ServerPaths`). Method minimal:
  - `check_doctype_permission(ctx, doctype, ptype) -> BoxFuture<FrappeResult<()>>` untuk
    `handle_does_not_exist_error` di `karat-http:handle_exception`.
  - `list_values(ctx, doctype, fields, filters) -> BoxFuture<FrappeResult<Option<Vec<Row>>>>` (None =
    PermissionError tertangkap) untuk kanban di `karat-meta`.
- `FrappeError` mendapat field opsional `doctype: Option<String>` (padanan `DoesNotExistError(doctype=...)`); diisi
  oleh `karat-doc::load::get_doc` (`load_from_db`), `karat-meta` saat DocType tidak ada (doctype `"DocType"`),
  `getpage` (`"Page"`).

### 7.2 Modul `karat-perm`

| Modul | Isi | Upstream |
| --- | --- | --- |
| `roles` | `get_roles(ctx, user)`, `AUTOMATIC_ROLES`, `is_system_user` (dipindah dari `karat-desk/src/boot/user.rs`) | `permissions.py:548`, `920` |
| `rights` | `STD_RIGHTS`, `doctype_ptype_map` (dipindah dari boot), `get_rights`, `allow_everything` | `784–793`, `permission_type.py:154` |
| `role` | `RolePerms { if_owner: IndexMap<String,i64>, has_if_owner_enabled: bool, rights: IndexMap<String,i64> }`, `get_role_permissions(ctx, meta, user, is_owner)`, `only_has_select_perm`, `to_json` (urutan key 2.3) | `284–344`, `__init__.py:601` |
| `user_perm` | `UserPerms(IndexMap<String, Vec<UpEntry>>)`, `UpEntry { doc, applicable_for, is_default: PyNum, hide_descendants: PyNum }` (PyNum = Int atau Bool untuk turunan), `get_user_permissions`, `filter_allowed_docs_for_doctype`, `get_allowed_docs_for_doctype`, `has_user_permission`, `get_user_default`, `not_in_user_permission` | `user_permission.py:95`, `permissions.py:353–480, 796–812`, `defaults.py:20–93` |
| `share` | `get_shared`, `get_shared_doctypes`, `get_users` (docinfo) | `share.py:170–228` |
| `check` | `has_permission(ctx, HasPerm { doctype, ptype, target: Target::{None, Name, Doc}, user, parent_doctype, print_logs, ignore_share })`, `has_child_permission`, `get_doc_permissions`, `has_controller_permissions`, `PermLog` (padanan `has_permission_check_logs`) | `81–226, 229–281, 483–500, 823–917` |
| `errors` | `check_doctype_permission`, `has_permission_or_throw` (`frappe.has_permission(throw=True)`), `check_permission(ctx, doc, ptype)` (`Document.check_permission` + `_handle_permission_failure` + `raise_no_permission_to`), `handle_does_not_exist` | `924–957`, `document.py:636–675`, `__init__.py:613–659` |
| `fields` | `permlevel_access`, `permitted_fieldnames`, `permitted_fields`, `select_fieldnames`, `filterable_fields`, `masked_fields`, `mask_field_value`, `apply_fieldlevel_read_permissions(ctx, &mut Document, &Metas)`, `validate_fields_permlevel` (reportview) | `meta.py:195–214, 688–763`, `model/__init__.py:219`, `document.py:550–575, 1206–1236`, `mask.py` |
| `query` | `plan(ctx, PlanRequest) -> PermPlan` (2.10), `user_permission_conditions`, `requires_owner_constraint`, `permission_query_conditions` | `database/query.py:1499–1886` |
| `hooks` | `PermHooks` registri path → fn; `hooks::frappe::{user, notification_log, kanban_board, todo, note}` | `hooks.py`, file hook masing-masing |
| `cache` | `PermCache` per request di `ctx.ext` (roles per user, `RolePerms` per `(dt, user, is_owner)`, UP per user, ptype map, shared per `(dt, user, rights)`, masked per `(dt, parenttype)`) | `frappe.local.role_permissions`, `request_cache` |
| `boot` | `build_permissions` + `PermLists` (dipindah dari `karat-desk/src/boot/user.rs`, dipakai boot dan nanti search) | `utils/user.py:95–202` |

Tipe hook (di `karat-sdk`, supaya app Rust bisa mendaftarkan, FR-PERM-6):

```rust
pub type HasPermissionHook =
    for<'a> fn(&'a mut Ctx, &'a Document, &'a str /* ptype */, &'a str /* user */) -> BoxFuture<'a, FrappeResult<bool>>;
pub type QueryConditionHook =
    for<'a> fn(&'a mut Ctx, &'a str /* user */, &'a str /* doctype */) -> BoxFuture<'a, FrappeResult<Option<PermCond>>>;
pub struct PermHookRegistry { has_permission: HashMap<&'static str, HasPermissionHook>, query: HashMap<&'static str, QueryConditionHook> }
```

Path di manifest (`hooks.dict("has_permission")[doctype]`) dicari di registri; path tanpa implementasi →
`FrappeError::not_implemented("hook has_permission <path>")` (D-4) supaya tidak pernah diam-diam mengizinkan.
`false` dari hook = padanan semua nilai falsy Python (`None`, `0`, `""`); port hook Python yang `return` tanpa nilai
harus menulis `Ok(false)`.

### 7.3 Integrasi mesin query (`karat-db::query`)

`karat-db` tidak boleh bergantung pada `karat-perm` (siklus), jadi `PermPlan` adalah data murni di `karat-db`:

```rust
pub enum Access<'a> { Ignore, Perm(&'a PermPlan) }          // menggantikan Access::User (S-QUERY-01)
pub struct PermPlan {
    pub user: String,
    pub tables: HashMap<(String, Option<String>), DocPlan>, // (doctype, parenttype): utama, child, target link
    pub permission_doctype: String,                         // parent untuk child, selain itu doctype
    pub join_parent: bool,                                  // INNER JOIN tab<parent> (bukan Single)
    pub condition: Option<PermCond>,
}
pub struct DocPlan {
    pub ptype: PlanType,               // Select | Read
    pub has_permissions: bool,         // meta.get_permissions(parenttype) tidak kosong
    pub permitted: IndexSet<String>,   // get_permitted_fields(.., ignore_virtual=true), urutan list
    pub filterable: IndexSet<String>,
    pub permlevel_access: Vec<i64>,    // untuk field Table/child
    pub readable: bool,                // target link: has_permission select atau read
    pub masked: Vec<MaskedField>,
}
pub enum PermCond {
    All(Vec<PermCond>), Any(Vec<PermCond>),
    OwnerEq { table: String, user: String },
    UserPerm { table: String, column: String, docs: Vec<String>, strict: bool },
    NameIn { table: String, names: Vec<String> },
    Expr(sea_query::SimpleExpr),       // hasil hook Rust, nilai sudah bind
}
```

Urutan error harus sama dengan upstream (select check dulu, lalu field, filter, ...). Karena tabel child/link baru
diketahui saat parse, usulan: mesin tetap sinkron dan menerima katalog `&dyn QueryCatalog` (`meta(dt)`,
`perm(dt, parent)`); bila data belum ada, mesin mengembalikan `QueryError::Need(Need::Meta(dt) | Need::Perm(dt,
parent))`, pemanggil (`karat-perm::query::run`) memuat yang diminta lalu menjalankan ulang `get_query` dari awal.
Banyaknya ulangan dibatasi jumlah tabel. Pola ini juga menyelesaikan kebutuhan meta tabel lain untuk join S-QUERY-02
(koordinasi dengan agen DB). Alternatif: `get_query` async dengan provider; lebih dekat ke upstream tetapi
memperumit borrow `ctx`.

Perubahan di `engine.rs`/`perm.rs`/`filters.rs`/`fields.rs`:

- `perm::administrator` diganti pembacaan `DocPlan` (Administrator juga lewat plan: semua field menurut
  `get_permlevel_access` dengan semua Role; jalur cepat boleh dipertahankan).
- `apply_fields`: select-type, child/link, `*` ekspansi (urutan list, DEV-14).
- `check_filter_field`: `filterable` per tabel + pesan child select-only.
- Akhir `get_query`: `condition` di-`and_where` sebagai satu `Condition` (kurung terjaga), join parent untuk child.
- Hasil: masking (`execute_query`) untuk DocType bukan CORE_DOCTYPES bila `masked` tidak kosong.

### 7.4 Titik integrasi lain

| Lokasi | Perubahan |
| --- | --- |
| `karat-desk/src/reportview.rs:get_form_params` | Hapus guard Administrator; `validate_fields` membuang field permlevel tinggi (`permlevel_access` user); `fields *` lewat `karat_perm::fields::permitted_fields`; `guard_permission_query_hook` dihapus (hook jalan lewat plan) |
| `karat-desk/src/form/load.rs` | `getdoc`: tidak ada → `check_doctype_permission` + `clear_last_message` + `[]`; ada → `karat_perm::check_permission(ctx, &doc, "read")`, `run_onload`, `apply_fieldlevel_read_permissions`, docinfo, link titles (link titles memakai dokumen yang sudah disaring) |
| `karat-desk/src/form/docinfo.rs` | `doc_permissions` → `get_doc_permissions` (hook nyata, `{ptype: 0}` bila hook menolak); `shared` → `share::get_users` dengan cek read |
| `karat-doc/src/save.rs:check_permission` | `has_permission` nyata (create/write); `validate_higher_perm_levels` sesuai keputusan 5.3 |
| `karat-doc/src/defaults.rs` | `not_in_user_permission`/default UP memakai `karat-perm` (M3 bila insert non-Administrator ditunda) |
| `karat-meta/src/form.rs` | `masked_fields` diterima dari pemanggil (perm); kanban lewat `PermBridge` |
| `karat-desk/src/boot/user.rs` | Pakai `karat_perm::{roles, rights, boot, user_perm}` |
| `karat-desk/src/misc/session_defaults.rs` | `get_user_default` dari `karat-perm` |
| `karat-desk/src/misc/desk_page.rs` | Page tidak ada → `DoesNotExistError` ber-`doctype: "Page"`; handler global yang memutuskan 403/404 |
| `karat-desk/src/misc/notification_log.rs` | Hapus jalan buntu non-Administrator (hook Notification Log) |
| `karat-http/src/pipeline.rs:handle_exception` | `handle_does_not_exist_error`: bila `exc == DoesNotExistError` dan `doctype` ada, panggil `PermBridge::check_doctype_permission`; error baru menggantikan yang lama (beserta `message_log` dan `disable_traceback`) |
| Method baru (bersama agen API) | `frappe.client.get_list/get_count/get/get_value/get_single_value/has_permission/get_doc_permissions`, `user_permission.get_current_user_permissions`, REST v1/v2 baca |

### 7.5 Pesan dan flag

`PermLog` mengumpulkan log selama satu `has_permission` (padanan `frappe.flags.has_permission_check_logs`, dengan
semantik penggantian pada panggilan bertingkat, jebakan 17). Pesan ditulis lewat `ctx.msgprint(MsgPrint::new(
logs.join("<br>")))` (tanpa indicator). `check_doctype_permission` memakai `ctx.message_log` swap dan
`ctx.flags.disable_traceback`; `_error_message` lewat `ctx.flags.error_message` (sudah ada di `RequestFlags`).

### 7.6 Cache

M2: hanya cache per request (`PermCache` di `ctx.ext`) ditambah cache meta yang sudah ada. Alasan: upstream
menyimpan `roles` dan `user_permissions` di Redis dan membersihkannya dari jalur tulis (User, Has Role, User
Permission, DocPerm, DocShare tidak di-cache); Karat M2 belum punya jalur tulis itu, jadi cache lintas request hanya
menambah risiko basi tanpa beda yang terlihat. `get_doctype_ptype_map` (`site_cache`) boleh per site bila
diinvalidasi bersama meta (FR-META-3). Biaya: sekitar 3–5 query tambahan per request list non-Administrator. Saat
M3 menambah jalur tulis, Redis milik Karat (`roles`, `user_permissions`) bisa ditambahkan bersama invalidasinya.

### 7.7 Usulan perluasan fixture (perlu keputusan; mengubah oracle dan snapshot)

Supaya `if_owner`, permlevel tersembunyi, Custom DocPerm, share, `applicable_for`, `is_default`, tree, dan masking
bisa di-difftest:

- DocType `KT Owned` (KT User permlevel 0 `if_owner` read/write/create/delete); seed milik Administrator,
  `user_limited`, `user_perm`.
- DocType `KT Restricted`: field permlevel 0, field Data dan Int permlevel 2 (hanya System Manager), field Data
  `mask=1` dengan baris DocPerm `mask` hanya untuk System Manager, field Link KT Simple ber-`ignore_user_permissions`.
- Custom DocPerm untuk KT Series (mis. KT User hanya read).
- DocShare: satu dokumen `KT Owned` milik Administrator di-share read ke `user_limited`, satu dokumen `everyone`.
- User Permission tambahan untuk `user_perm`: KT Simple seed-3 `applicable_for = KT Parent`, satu entri `is_default`.
- Seed KT Parent dengan `simple` = seed-1, seed-2, kosong, beserta baris KT Child.
- Opsional: DocType tree `KT Tree` (nested set) + UP pada node grup dengan dan tanpa `hide_descendants`.

Strict (`apply_strict_user_permissions`) tetap hanya unit test karena itu setelan global System Settings.

### 7.8 Skenario difftest yang diusulkan

Tanpa perubahan fixture (semua `milestone: M2`, filter seed supaya tahan data agen lain):

| File | Isi |
| --- | --- |
| `read/perm/up_reportview.yaml` (`user_perm`) | `reportview.get` seed (hanya seed-1), `or_filters` `name=seed-2 OR title=Alpha`, `get_list`, `get_count` berfilter, `fields *` |
| `read/perm/up_kt_parent.yaml` (`user_perm`) | `reportview.get`/`get_count` KT Parent (kondisi Link), `frappe.client.get_list` KT Child `parent=KT Parent` |
| `read/perm/up_getdoc.yaml` (`user_perm`) | `getdoc` seed-1 (docinfo.permissions), seed-2 403, tidak ada `[]`, Error Log tidak ada 403 |
| `read/perm/up_client.yaml` (`user_perm`) | `frappe.client.get_list/get_count/get_value` (seed-2 `{}`, `as_dict=0` tanpa message)/`get` seed-1 dan seed-2/`has_permission` write seed-1, seed-2, tidak ada (404)/`get_doc_permissions` seed-1, seed-2, tidak ada (pesan bocor) |
| `read/perm/up_resource_v1.yaml` (`user_perm`) | `/api/resource` list (+`fields` `secret_note`), read seed-1 (tanpa null), seed-2 403, tidak ada 404 |
| `read/perm/up_resource_v2.yaml` (`user_perm`) | `/api/v2/document` list (`has_next_page`), read seed-1 (dengan null), seed-2 403 `errors`, `count` |
| `read/perm/up_user_permissions.yaml` (`user_perm`) | `get_current_user_permissions`, `get_session_default_values` |
| `read/perm/limited_reportview.yaml` (`user_limited`) | KT Simple seed + `secret_note`, `fields *` (urutan `get_permitted_fields`), `get_count`; Error Log, DocShare, Version 403; KT Child tanpa parent 403 |
| `read/perm/limited_select_only.yaml` (`user_limited`) | User: field email/`roles.role` dibuang, filter email dan `user_type` boleh, `role_profile_name` 403, `get_count` (hook User + share); Role dan Module Def dengan filter nama tetap |
| `read/perm/limited_hooks.yaml` (`user_limited`) | `reportview.get` Kanban Board, ToDo, Note, Notification Log (hasil kosong tetapi melewati hook dan owner constraint); Communication setelah hook-nya di-port, selain itu biarkan D-4 dan catat |
| `read/perm/limited_getdoc.yaml` (`user_limited`) | `getdoc` seed (permissions dengan `if_owner: {}`), KT Single (read-only), dokumen `research-*` milik orang lain, Error Log/Version tidak ada 403 |
| `read/perm/limited_getdoctype.yaml` (`user_limited`) | `getdoctype` Error Log 200 (tanpa cek), DocType tak dikenal 403 `DocType`, `getdoctype` KT Simple (`masked_fields: []`, `__kanban_column_fields`) |
| `read/perm/limited_client.yaml` (`user_limited`) | `has_permission` User sendiri true/Administrator false, `Submit` false; `get_doc_permissions` User sendiri `{}`; `get_value` Error Log 403; `get_single_value`/`get` KT Single |
| `read/perm/limited_not_found.yaml` (`user_limited`) | `reportview` dan `/api/resource` DocType tak dikenal 403, `getpage` tidak ada 403 `Page`, v2 `count` Error Log 403 |
| `read/perm/limited_v2.yaml` (`user_limited`) | v2 meta (`only_for("All")`), list dan read seed |
| `read/perm/guest_rest.yaml` (Guest) | `/api/resource` list dan read 403 (tanpa traceback, `_error_message`), v2 list/read/count/meta 403, `/api/resource` DocType tak dikenal 500 `ImportError` (menunggu S-DOC-01: tandai bila masih D-4) |
| `read/perm/guest_methods.yaml` (Guest) | Method baca non-guest 403 not whitelisted (`frappe.client.*`, `get_current_user_permissions`, `getdoctype`) |
| `read/perm/admin_baseline.yaml` (Administrator) | Endpoint yang sama untuk pembanding: `get_doc_permissions` (`allow_everything`, submit/import 0), `has_permission` submit true, DocType tak dikenal 404, `fields *` |
| `read/perm/property_up.yaml` atau perluasan property test | 1.000 kombinasi filter juga dijalankan sebagai `user_perm` (kondisi UP `AND` filter acak) |

Skenario yang ada `read/as_user_limited`, `read/as_user_perm`, `read/getpage_guest_not_found` harus lulus.

Setelah fixture diperluas (7.7): `read/perm/if_owner_list.yaml`, `if_owner_getdoc.yaml` (dokumen sendiri vs orang
lain, `docinfo.permissions` dengan `if_owner` terisi), `permlevel_hidden.yaml` (getdoc `0`/absen, `frappe.client.get`
null/0, v1 vs v2, reportview dibuang, filter/order/group 403), `custom_docperm.yaml`, `share_list.yaml` (`OR name IN`,
`everyone`, `docinfo.shared`), `up_applicable_for.yaml` (KT Simple vs KT Parent; `reference_doctype` hanya bisa
dikirim lewat `reportview`, karena signature `frappe.client.get_list` tidak menerimanya), `up_default.yaml`
(`get_session_default_values` dengan Session Default bila fixture menambah baris), `mask.yaml`, `tree_up.yaml`.
Perkiraan: 19 skenario tanpa perubahan fixture (~140 langkah), +10 setelah perluasan (~70 langkah).

### 7.9 Unit test dan uji DB

Unit (tanpa DB), data dari keluaran [K]/[O] di dokumen ini:

- `role`: S1 (`if_owner` saja, owner/bukan), S2 (campuran), select saja, Administrator `allow_everything` dengan hak
  kustom (`User` → `impersonate`), urutan key JSON.
- `check`: `has_permission` doctype/dokumen untuk S1, share-only, select→read, submit/import, Single, child (parent
  hilang, parent salah, permlevel field Table), Administrator, hook `None`/`false`/`true`, log dan pesan (C1–C4 di
  bagian 2.4/2.11).
- `get_doc_permissions`: UP gagal pemilik (`{'read':1,'write':1,'create':0}`) dan bukan pemilik (`{}`), hook menolak.
- `user_perm`: `filter_allowed_docs_for_doctype` (default dari entri tunggal, `is_default`), `has_user_permission`
  (applicable_for, strict, field kosong, `ignore_user_permissions`, baris child, tree create), pesan link.
- `fields`: `permitted_fields` read/select (termasuk `name` ganda), share menambah permlevel 0, filterable (User
  `user_type`), `apply_fieldlevel_read_permissions` (Int → 0, Currency → 0.0, Data hilang, child), `mask_field_value`
  per fieldtype.
- `query`: rencana → SQL untuk S1–S10 dan contoh 4 (render sea-query lalu bandingkan struktur dan bind), precedence
  filter/or_filters/perm, `requires_owner_constraint`, `reference_doctype`, `ignore_user_permissions`.
- `defaults`: `get_user_default` dan quirk `unscrub`.
- Hook port: User, Notification Log, Kanban Board, ToDo, Note (string kondisi dan keputusan dokumen).

Uji DB (`KARAT_TEST_SITES`, DB pribadi): `crates/karat-perm/tests/perm_db.rs` membandingkan `get_roles` keempat user,
`get_user_permissions` (`user_perm` = JSON 2.6), `build_permissions` `user_limited`/`user_perm` dengan 17 list boot
oracle (disimpan sebagai fixture JSON uji, dibandingkan sebagai himpunan), dan rencana query nyata dijalankan ke
DB snapshot (baris = keluaran oracle di bagian 3).

## 8. Perkiraan ukuran dan urutan kerja

| Bagian | Baris kode | Baris uji |
| --- | --- | --- |
| `karat-perm` (roles, rights, role, user_perm, share, check, errors, fields, query, cache, boot) | 1.800–2.300 | 900–1.200 |
| Hook port (5 hook frappe + registri di `karat-sdk`) | 250–350 | 150 |
| `karat-db` engine (`PermPlan`, katalog/ulang, field child/link, masking) | 350–500 | 250 |
| Integrasi (`karat-desk` reportview/form/docinfo/boot/misc, `karat-doc`, `karat-meta`, `karat-http` handler, `FrappeError.doctype`) | 400–600 | 200 |
| Skenario difftest | 19 file (~140 langkah), +10 file (~70 langkah) setelah fixture | |

Perkiraan usaha satu agen: 7–10 hari kerja untuk bagian tanpa perluasan fixture, ditambah 2–3 hari bila fixture
diperluas (termasuk rekam ulang snapshot dan pemeriksaan ulang skenario M1). Risiko terbesar adalah integrasi mesin
query yang dikerjakan paralel dengan S-QUERY-02.

Urutan kerja:

1. `karat-perm` dasar: pindahkan `get_roles`, ptype map, `valid_perms`, `build_permissions` dari boot; `RolePerms`,
   `get_user_permissions`, `get_shared` + unit test dari data [K]/[O]. Hapus S-BOOT-20; daftarkan
   `get_current_user_permissions` dengan skenario `up_user_permissions`.
2. `has_permission`, `get_doc_permissions`, `has_user_permission`, `check_doctype_permission`, `check_permission`,
   `PermLog`; `FrappeError.doctype` + `PermBridge` + `handle_does_not_exist_error` di `karat-http`. Hapus S-MISC-03
   (cabang Page), bagian baca S-DOC-02 (`getdoc`, `docinfo`). Skenario `up_getdoc`, `limited_getdoc`,
   `limited_not_found`, `read/getpage_guest_not_found`.
3. Field: permlevel, permitted/filterable/select, `apply_fieldlevel_read_permissions`, masking. Hapus S-META-03.
4. Mesin query: `PermPlan` + katalog di `karat-db` (koordinasi dengan agen DB/S-QUERY-02), `karat-perm::query::plan`,
   reportview tanpa guard. Hapus S-QUERY-01. Skenario `up_reportview`, `limited_reportview`, `limited_select_only`,
   `read/as_user_*`.
5. Registri hook + port User, Notification Log, Kanban Board, ToDo, Note; kanban form meta lewat `PermBridge`. Hapus
   S-META-04, bagian hook S-QUERY-03/S-DOC-10. Skenario `limited_hooks`, `limited_getdoctype`.
6. `get_user_default`/`not_in_user_permission` (S-MISC-01 bagian UP), `check_app_permission` (S-WWW-06).
7. Bersama agen API: `frappe.client.*` baca dan REST v1/v2 baca memakai fungsi di atas; skenario `up_client`,
   `up_resource_v1/v2`, `limited_client`, `limited_v2`, `guest_*`, `admin_baseline`, property test sebagai
   `user_perm`.
8. Bila diputuskan: perluasan fixture 7.7 dan skenario lanjutan.
9. Perbarui `docs/stubs.md` (hapus/pecah baris), `docs/deviations.md` (DEV-14 diperluas untuk `fields *` Engine),
   `docs/upstream-map.md`, CHANGELOG.

## Pertanyaan terbuka

1. Perluasan fixture (7.7): mengubah app `karat_fixtures`, rebuild oracle, dan snapshot. Tanpa itu, `if_owner`,
   permlevel tersembunyi, Custom DocPerm, share dokumen KT, `applicable_for`, dan masking hanya teruji unit/DB.
2. `fields=["*"]` di Engine (urutan `set`): perluas DEV-14 dan tambah kemampuan difftest membandingkan key objek tanpa
   urutan, atau hindari `*` di skenario non-reportview?
3. S-DOC-02 bagian tulis: port `validate_higher_perm_levels` di M2 (kecil) atau biarkan `savedocs` non-Administrator
   sebagai stub sempit sampai M3?
4. Hook frappe mana yang wajib di M2 selain User, Notification Log, Kanban Board, ToDo, Note (Communication butuh
   `User Email`; File besar)?
5. Server Script tipe Permission Query: fail-closed D-4 saat ada (usulan) atau cukup DEV-4?
6. Penempatan `PermBridge` (trait di `karat-http` vs `karat-core`) dan pola katalog-ulang di mesin query perlu
   disepakati dengan agen DB yang mengerjakan join S-QUERY-02.
