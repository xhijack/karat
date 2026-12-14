# Serah terima M5 tahap S15 (gelombang 2): Users I, Permission Manager, Custom DocPerm

S15 mengerjakan metode baca User, Role Permission Manager, controller Custom DocPerm, endpoint baca User Permission,
dan query `role_query`/`get_applicable_for_doctype_list` ([plan.md](plan.md) bagian 3.2 S15, M5-D11, M5-D12, U5 K5,
FR-DESK-9). Port 19315, DB `karat_m5s15`, OE 19715/19815/19915 (`karat_m5s15_oe`).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff; data `crates/karat-desk/data/common_timezones.txt` (433 zona, pytz 2025.2 di image `karat-oracle:v16.63.1`) dan generator `oracle/scripts/gen_common_timezones.py` | selesai | `b988c9e` |
| Metode baca User (`get_timezones`, `get_all_roles`, `get_current_user_roles`, `get_perm_info`, `get_module_profile`, `has_email_account`, `get_email_awaiting`, `frappe.apps.get_apps`; `karat-desk/src/user_admin/user_read.rs`) + skenario `read/user/user_methods` (22 langkah): self-check oracle hidup 22/22, oracle vs Karat 19315 22/22 (HEAD sebelum S15: 501 S-HTTP-02) | selesai | `92b41d4` |
| Permission Manager baca (`get_roles_and_doctypes`, `get_permissions`, `get_users_with_role`, `get_standard_permissions`; `karat-desk/src/user_admin/permission_manager.rs`) + `karat-perm/src/perm_list.rs` (`get_all_perms`, `get_linked_doctypes`, `get_doctypes_with_custom_docperms`, `get_users_with_role`) + skenario `read/perm_manager/{roles_and_doctypes,get_permissions,misc}` (4+14+11 langkah): self-check 29/29, oracle vs Karat 29/29 (`linked_doctypes` dan `get_users_with_role` `unordered`) | selesai | `92b41d4` |
| User Permission baca (`get_user_permission_list`, `check_applicable_doc_perm` di `misc/user_permission.rs`; `frappe.desk.form.linked_with.get_linked_doctypes` di `form/linked_with.rs`: `get_linked_fields`, `get_parent_doctypes`, `remove_excluded_doctypes`, `get_dynamic_linked_fields`, cache Redis `linked_doctypes`/`linked_doctypes_without_ignore_user_permissions_enabled`), query `role_query`/`get_applicable_for_doctype_list` di `search/queries.rs` (S-DESK-02 menyempit) + skenario `read/user_permission/{endpoints,search_applicable_for}` (18+10 langkah): self-check 28/28, oracle vs Karat 28/28 (urutan key `get_linked_doctypes` dan `check_applicable_doc_perm` dibandingkan ketat) | selesai | `97cd818` |
| Custom DocPerm `Ported` (`karat-doc/src/custom_docperm.rs`: `on_update` -> `clear_doctype_cache(parent)`, `perm_log_options` `for_doctype` DocType/`for_document` parent, `update_custom_docperm`, pin sidik jari manifest) + `karat-doc/src/perm_admin.rs` (`setup_custom_perms`, `copy_perms`, `add_permission`, `update_permission_property`, `remove_permission`, `reset_perms`, `clear_permissions_cache`, `validate_permissions_for_doctype` sempit + `validate_permissions` murni dengan 6 uji unit) + Permission Manager tulis (`add`, `update`, `remove`, `reset`) | kode selesai, skenario `write/perm_manager/*` di OE berjalan | (commit ini) |
| `getdoc` Role/Custom DocPerm/User Permission (`read/user/getdoc_role_perm_docs`), `desk/user/role_form_lists` | belum | |
| Kasus Custom DocPerm di `crates/karat-http/tests/perm_two_appstate.rs` (hunk) | belum | |
| Registri stub, deviasi, Upstream map, Notice, cek akhir, pembersihan | belum | |

## 1. Antarmuka nyata

(diisi saat butir selesai)

## 2. Cara uji

DB pribadi `karat_m5s15` (`KARAT_DB=karat_m5s15 KARAT_SITES_DIR=var/sites-karat_m5s15 scripts/karat-env.sh`).

## 3. Skenario

| Skenario | Isolasi | Status |
| --- | --- | --- |

## Registri

## Notice

- **pytz** 2025.2 (MIT, `pytz-2025.2.dist-info/LICENSE.txt` di image `karat-oracle:v16.63.1`; "Copyright (c)
  2003-2019 Stuart Bishop", alamat email di baris copyright asli tidak disalin ke repo, K-M5-2). Karat tidak membawa
  kode pytz; yang disalin hanya daftar nama `pytz.common_timezones` (433 nama zona, berasal dari basis data zona IANA
  yang berdomain publik) ke `crates/karat-desk/data/common_timezones.txt`. Usulan untuk agen gerbang: entri pendek di
  `THIRD_PARTY_NOTICES.md` (nama paket, versi, lisensi MIT, teks lisensi dari berkas di image) bila data turunan
  daftar nama dinilai perlu atribusi.

## Upstream map

## Ukuran dibanding plan bagian 8

## Lingkungan
