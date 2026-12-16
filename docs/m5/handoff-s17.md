# Serah terima M5 tahap S17 (gelombang 3): Users II (controller User, Role, Has Role, Contact)

S17 mengerjakan Users II M5 ([plan.md](plan.md) bagian 3.2 S17, M5-D12, M5-D11 a, M5-D13, M5-D17, K-M5-8, K-M5-31,
K-M5-35, U4 a): controller User `Ported` (`frappe/core/doctype/user/user.py`), Role, Has Role (insert berdiri sendiri),
Contact sempit dan job `create_contact`, defaults tulis (`frappe/defaults.py:set_default`, `add_default`,
`clear_default`), `impersonate` dan `LoginManager.logout(user=<lain>)`, hook izin User Invitation (S-PERM-01 bagian
M5), method `bulk_add_roles`/`bulk_remove_roles` (A3), hapus User D-4 (S-DOC-21, U4 a). Port 19317 (proses kedua
19417), DB `karat_m5s17` (OE `karat_m5s17_oe`), OE 19717/19817/19917.

## Progres

**Pengumuman untuk S18 (plan bagian 9, daftar tunggu "S18 ← S17 controller User"): simpan User lewat `karat_doc::lifecycle` berfungsi sejak `ac3af70`** (insert, simpan, Has Role, `share_with_self`, `clear_cache(user)` dan pengulangan sesudah commit, `create_contact` di antrean). `karat_auth::login::login_as` dan `impersonate` sejak `4a0c2a9`.

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `c8e3146` |
| **Controller User `Ported`: insert dan simpan User lewat `karat_doc::lifecycle` berjalan** (S18 boleh mulai memakai simpan User). `init`, `before_naming`, `autoname` (DNR lalu email, `flags.name_set`), `before_insert` (throttle), `validate` lengkap, `db_insert` dengan savepoint `user_username`, `after_insert`, `on_update`, `onload` (`all_modules`), `populate_role_profile_roles`, `perm_log_options`; `add_roles`/`remove_roles`/`bulk_*` (logika, belum didaftarkan sebagai method HTTP); hapus User D-4 S-DOC-21; defaults tulis (`set_default`, `add_default`, `clear_default`); `karat_auth::login::logout_user`; uji DB (insert minimal, username retry, nonaktifkan User bersesi J1, eskalasi role lewat simpan diri sendiri J20, `active_sessions` User lain J21). Verifikasi HTTP terhadap OE dan skenario menyusul | selesai (doc layer) | `ac3af70` |
| Contact `Ported` sempit (`autoname` dengan DNR lalu `get_full_name` + tautan pertama + `append_number_if_name_exists`, `validate`: `full_name`, email/telepon primer, `set_user`, `set_link_title`, `deduplicate_dynamic_links`, `validate_primary_contact`), job `create_contact` (`DuplicateEntryError` ditelan, `TimestampMismatchError` -> `RetryBackgroundJobError`), method `bulk_add_roles`/`bulk_remove_roles` (POST) dan job `_assign_roles`/`_unassign_roles` terdaftar di `karat_desk::user_admin::impersonate`; uji DB `create_contact_db` | selesai | `84bc1d7` |
| Role `Ported` (`after_insert` hdel `roles` Administrator + ulang sesudah commit, `validate`: `disable_role`/`remove_roles` dengan `clear_site_cache` dan ulang cache user sesudah commit, `set_desk_properties`, `validate_homepage`; `on_update` -> `update_user_type_on_change`; method dokumen `replicate_role`), Has Role `Ported` (`before_insert` berdiri sendiri); uji DB `role_disable_dan_has_role_db`, `role_desk_access_change_db`, `replicate_role_db` | selesai (doc layer; `replicate_role` dari HTTP menunggu permintaan 4) | `8065af2` |
| Skenario `write/user/insert_minimal`, `write/user/insert_with_role` (reset) dan bagian User `scenarios/write/dbdiff.yaml` (masker `tabUser.reset_password_key`, `tabUser Social Login.userid`, entri Version `reset_password_key`/`last_reset_password_key_generated_on`): self-check OE lulus, OE vs Karat 19317 lulus (termasuk dbdiff dan job `create_contact` di worker kedua sisi); `read/perm/website_shared` OE vs Karat lulus (langkah 2 getdoc User lewat share) | selesai | `f05f3e3` |
| Skenario `write/user/disable_user` (sesi User lain dibuang `logout_user`, J1), `write/user/user_type_change` (`clear_sessions` force), `write/user/username_collision` (`free_username`, saran username), `write/user/errors` (email tidak sah/ganda, Administrator, 403, eskalasi role J20): self-check OE dan OE vs Karat lulus | selesai | `1f61a8e` |
| Skenario `write/role/insert_and_disable`, `write/role/desk_access_change`, `write/perm_manager/effect_immediate` (self-check OE dan OE vs Karat lulus) dan `write/role/replicate_role` (self-check OE lulus; Karat 501 `execute_doc_method Role.replicate_role (controller)` sampai permintaan 4) | selesai (replicate_role menunggu permintaan 4) | `1013c02` |
| Skenario baca `read/user/getdoc_user_admin` (getdoc/client.get/REST v1/v2 User lain oleh Administrator; `last_login`/`last_ip`/`last_active` user_limited dikecualikan karena bergantung urutan run) dan `read/user/getdoc_user_self` (user_limited lewat share_with_self, bentuk baris `active_sessions`): self-check OE dan OE vs Karat lulus | selesai | `476a9b5` |
| `impersonate(user, reason)` POST (`karat_desk::user_admin::impersonate`): izin `impersonate` User, Activity Log `Impersonate`, Notification Log `Alert`, email Security Alert D-4 (S-AUTH-13) bila Email Account keluar ada, `karat_auth::login::impersonate` (`login_as` dengan `session_end`/`audit_user` sesi lama, `session::start_with`, `session::set_impersonated` -> `impersonated_by`). Dibandingkan manual OE vs Karat 19317 (respons, cookie, Activity Log, Notification Log, `sessiondata` termasuk `full_name` Administrator yang terbawa seperti upstream): sama. Tidak ada skenario impersonate di daftar milik S17 (G3 boleh menambah) | selesai | `4a0c2a9` |
| Hook izin User Invitation (S-PERM-01 bagian M5, `karat_perm::hooks::users`): `user_invitation.py:get_allowed_apps` (hook dict `user_invitation` `allowed_roles` per app terpasang), `get_permission_query_conditions` (System Manager tanpa kondisi, `false` tanpa app, `app_name IN (...)`), `has_permission` (`permission_type` selalu None lewat `frappe.call`/`get_newargs`, jadi `ptype` tidak berpengaruh, ditiru); unit `hooks::users::tests` (4). Tidak terjangkau HTTP selain System Manager di fixture (DocPerm hanya System Manager, `tabUser Invitation` kosong di oracle) | selesai | (commit ini) |
| Kasus role `crates/karat-http/tests/perm_two_appstate.rs` (syarat selesai S17, M5-D2 butir 2, K-M5-31/D6): `s17_role_simpan_user_dan_role_disabled_lintas_proses` (simpan User lewat `frappe.client.save` di A mencabut/menambah Has Role KT User; role uji ber-Custom DocPerm KT Series lalu `Role.disabled` 1/0 lewat `frappe.client.set_value`; request pertama B dan A benar sesudah respons A) dan `s17_role_cabut_serentak_di_bawah_beban` (pola beban G2D-1: empat task GET sesi target di B selama A mencabut/menambah Has Role lewat simpan User; `S17_ROLE_ITER`, bawaan 6). Hasil DB `karat_m5s17`: 0 dari 12 dan 0 dari 40 (`S17_ROLE_ITER=20`, 40.646 request beban) perubahan role basi; biner penuh 6/6 lulus. Target login lewat sesi (token API menulis `last_active` tiap respons sehingga simpan User yang sama 1020, perilaku upstream yang sama) dan memegang KT Custom Role supaya `user_type` tidak berubah; job `create_contact` dibuang antrean uji (tidak ada job tertinggal di Redis) | selesai | (commit ini) |
| Race cache user/role (K-M5-31, K-M5-35, review G2 D6; pola G2D-1). Pemeriksaan: cache role dan User Permission Karat adalah hash Redis bersama `roles`/`user_permissions` tanpa L1 per proses; miss dibaca lewat koneksi lepas autocommit (`karat_perm::sql::config_rows`, read view per statement), jadi mekanisme G2D-1 (read view transaksi request yang lama + stamp epoch baru) tidak berlaku, dan uji beban `s17_role_cabut_serentak_di_bawah_beban` 0/40 basi. Sisa jendela klasik isi-sesudah-buang: pengisi yang membaca sebelum commit proses lain lalu tertahan sampai sesudah pembuangan sesudah-commit itu menulis nilai lama tanpa TTL (upstream: race yang sama dengan jendela lebih lebar, generator `frappe.cache.hget` membaca lewat transaksi request). Perbaikan fail-safe: sesudah HSET data sumber dibaca ulang; bila berubah, field dibuang dan request memakai bacaan ulang (`karat_perm::cache::{needs_recheck, refill_checked, shared_hdel}`, `roles.rs:get_roles`/`load_roles`, `user_perm.rs:get_user_permissions`/`load_rows`/`build`/`recheck_rows`; baris owners hunk dari ORCH `2ecc1f2`). Biaya: satu SELECT lepas tambahan per miss (miss hanya sesudah invalidasi). Uji DB deterministik `roles::tests::isi_redis_roles_diperiksa_ulang_db` dan `user_perm::tests::isi_redis_user_permissions_diperiksa_ulang_db` (interleaving muat sebelum commit A, HSET sesudah pembuangan A: field dibuang). Bukan perilaku teramati di luar (tanpa DEV baru; DEV-55 tetap milik meta) | selesai | (commit ini) |

## Permintaan ke tahap lain dan ORCH

1. **ORCH (lifecycle.rs, tanpa pemilik bagian ini):** `run_method("autoname")` Karat dipanggil di
   `lifecycle.rs:set_new_name` sebelum `naming::document_set_new_name`, padahal upstream (`model/naming.py:set_new_name`
   141-197) memanggilnya sesudah nama dikosongkan dan sesudah Document Naming Rule, lalu `validate_name`. Controller
   yang mengklaim `autoname` (User dan Contact S17, Custom Field dan Property Setter S16) kini menjalankan langkah itu
   sendiri dan mengunci nama dengan `flags.name_set` (akibat: penamaan baris child bergeser ke `db_insert` baris,
   tidak terlihat dari luar karena nama baris tetap hash). Usul: pecah `naming::set_new_name` menjadi bagian sebelum
   dan sesudah `autoname` dan panggil `run_method(Autoname)` di antaranya; sesudah itu S16/S17 membuang `name_set`.
2. **S20 (`crates/karat-desk/src/form/save.rs`, K-M5-8):** `savedocs` memanggil `run_onload_dispatch` sesudah simpan
   (`send_updated_docs` -> `doc.run_onload()` upstream) supaya `__onload.all_modules` User ikut di respons simpan.
3. **ORCH:** uji DB S17 ditulis di dalam modul sendiri (`crates/karat-doc/src/user/db_tests.rs`, pola
   `perm_admin.rs`), bukan di `crates/*/tests/`, jadi tidak perlu baris kepemilikan baru. `hook_order.rs` (urutan hook
   insert User dibanding rekaman OE) tetap butuh baris atau dikerjakan G3.
4. **ORCH/S19 (`crates/karat-doc/src/ops.rs:run_method_on`, `crates/karat-desk/src/handler.rs`,
   `crates/karat-desk/src/rest/mod.rs:CONTROLLER_ATTRS`, S-HTTP-21 a):** `run_doc_method` belum meneruskan argumen ke
   method controller (`run_method_on` menolak kwargs apa pun, v1 memanggil dengan `Map::new()`; upstream
   `handler.py:run_doc_method` memakai `inspect.getfullargspec` lalu `doc.run_method(method, **args)`), dan
   `controller_attr` hanya mengenal File dan Customize Form, jadi `Role.replicate_role(cur_role, new_role)` dan
   `User.populate_role_profile_roles` (keduanya ada di `DocController::methods`) tetap D-4 S-HTTP-21 dari HTTP. Usul:
   `run_method_on` meneruskan kwargs ke method controller (method memeriksa argumennya sendiri, pesan `TypeError` gaya
   Python sudah ada di `role.rs:missing_args`), v1 meneruskan `args` dict seperti upstream, dan baris `CONTROLLER_ATTRS`
   untuk Role (`no_value_attr`: kelas Role tanpa properti/atribut kelas/`__init__`) dan User (perlu penentu nilai
   `active_sessions` cached_property). S19 butuh jalur argumen yang sama untuk `add_comment`. Skenario
   `write/role/replicate_role` lulus di OE dan menunggu ini untuk Karat.

## 1. Antarmuka nyata

- `karat_doc::user` (`crates/karat-doc/src/user/`): `UserController`, `register`, `UserSaveFlags` + `with_save_flags`
  (padanan `flags.ignore_password_policy`, `no_welcome_mail`, `skip_email_from_name` yang hanya bisa dipasang kode),
  `validate::{append_roles, populate_role_profile_roles}`, `roles::{add_roles, remove_roles, bulk_roles, run_bulk,
  validate_bulk_role_args, job_args}`, `update::{reset_password, outgoing_email_account_exists, CREATE_CONTACT}`.
- `karat_doc::defaults::{set_default, add_default, clear_default, ClearDefault, clear_defaults_cache,
  COMMON_DEFAULT_KEYS}` (`frappe/defaults.py` 149-275).
- `karat_auth::login::logout_user(ctx, user) -> FrappeResult<bool>` (`LoginManager.logout(user=...)`; `false` bila
  tidak ada login manager di `ctx.ext`). Baris owners menyebutnya hunk "logout_other".
- `karat_auth::login::{login_as(ctx, user, session_end, audit_user), impersonate(ctx, user)}` (`auth.py` 364-373) dan
  `post_login_with`/`make_session_with` privat (hunk login.rs kedua S17, terpisah dari hunk S-AUTH-10 S20);
  `karat_auth::session::{start_with(.., session_end, audit_user), set_impersonated(ctx, original_user)}`
  (`sessions.py` 295-345, 491-494; hunk session.rs "impersonate"). `session::start` tetap sebagai pembungkus.
- `karat_doc::role::{RoleController, register, STANDARD_ROLES, remove_roles, get_users, replicate_role}`,
  `karat_doc::has_role::{HasRoleController, register}`.

## 2. Cara uji

Diisi selama tahap.

## 3. Skenario

Diisi selama tahap.

## Registri

- **S-DOC-21** (baris milik S17, ditambahkan langsung): hapus User D-4 sesudah `clear_cache(user)` dan penolakan
  `STANDARD_USERS`, label "pengecualian biaya bernama ADR 0003, usulan M5, menunggu user (U4 a)".
  Baris tabel ADR 0003 "Pengecualian biaya bernama" untuk S-DOC-21 ditambahkan S17 (baris hunk owners dari ORCH,
  status "Usulan M5 (U4 a, M5 S17), menunggu user"; keputusan user sebelum penutupan M5).

Baris multi-tahap (agen gerbang menerapkan, M5-D22 a):

- **S-AUTH-13**: Lokasi tambah `crates/karat-desk/src/user_admin/impersonate.rs:impersonate` (email "Security Alert:
  Your account is being impersonated" bila Email Account keluar ada, D-4 sebelum `login_as`) dan
  `crates/karat-doc/src/user/update.rs` (`set_new_password`: email "Security Alert"
  bila Email Account keluar ada; `send_welcome_mail_to_user`: `welcome_email_template` dan email selamat datang bila
  Email Account keluar ada). Tanpa Email Account keluar jalurnya nyata: `OutgoingEmailError` ditangkap
  `send_password_notification` (alert berisi pesan galat, lalu Error Log berjudul "Unable to send new password
  notification").
- **S-DOC-08**: Lokasi tambah `crates/karat-doc/src/user/validate.rs:set_system_user` (User Type non-standar,
  `set_roles_and_modules_based_on_user_type`, dijawab D-4; oracle hanya punya User Type standar System User dan
  Website User).
- **S-DOC-12**: User, Contact, Role, dan Has Role `Ported` keluar dari daftar controller `Unported` M5.
- **S-HTTP-24**: Lokasi tambah `crates/karat-doc/src/role.rs:validate_homepage`; teks bagian (c) menjadi "`home_page`
  Website Settings terisi, atau `home_page` Role terisi saat request (`role.py:validate_homepage` ->
  `validate_path`)". Oracle: tidak ada Role ber-`home_page` (diperiksa 15 Des 2026).
- **S-PERM-01**: User Invitation keluar dari daftar "Belum" (port `user_invitation.py:get_permission_query_conditions` dan
  `has_permission`, `karat_perm::hooks::users`, M5 S17); kolom "Dihapus di" tidak lagi menyebut "User Invitation M5
  (`SPEC.md:357`)".
- **S-HTTP-21** (a): `Role.replicate_role` dan `User.populate_role_profile_roles` di-port di `karat-doc`
  (`DocController::methods`), tetapi tetap D-4 dari `run_doc_method` sampai permintaan 4 selesai.

## Notice

Diisi selama tahap.

## Upstream map

Diisi selama tahap.

## Ukuran dibanding plan bagian 8

Diisi selama tahap.

## Lingkungan

Diisi selama tahap.
