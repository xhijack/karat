# Serah terima M5 tahap S17 (gelombang 3): Users II (controller User, Role, Has Role, Contact)

S17 mengerjakan Users II M5 ([plan.md](plan.md) bagian 3.2 S17, M5-D12, M5-D11 a, M5-D13, M5-D17, K-M5-8, K-M5-31,
K-M5-35, U4 a): controller User `Ported` (`frappe/core/doctype/user/user.py`), Role, Has Role (insert berdiri sendiri),
Contact sempit dan job `create_contact`, defaults tulis (`frappe/defaults.py:set_default`, `add_default`,
`clear_default`), `impersonate` dan `LoginManager.logout(user=<lain>)`, hook izin User Invitation (S-PERM-01 bagian
M5), method `bulk_add_roles`/`bulk_remove_roles` (A3), hapus User D-4 (S-DOC-21, U4 a). Port 19317 (proses kedua
19417), DB `karat_m5s17` (OE `karat_m5s17_oe`), OE 19717/19817/19917.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `c8e3146` |
| **Controller User `Ported`: insert dan simpan User lewat `karat_doc::lifecycle` berjalan** (S18 boleh mulai memakai simpan User). `init`, `before_naming`, `autoname` (DNR lalu email, `flags.name_set`), `before_insert` (throttle), `validate` lengkap, `db_insert` dengan savepoint `user_username`, `after_insert`, `on_update`, `onload` (`all_modules`), `populate_role_profile_roles`, `perm_log_options`; `add_roles`/`remove_roles`/`bulk_*` (logika, belum didaftarkan sebagai method HTTP); hapus User D-4 S-DOC-21; defaults tulis (`set_default`, `add_default`, `clear_default`); `karat_auth::login::logout_user`; uji DB (insert minimal, username retry, nonaktifkan User bersesi J1, eskalasi role lewat simpan diri sendiri J20, `active_sessions` User lain J21). Verifikasi HTTP terhadap OE dan skenario menyusul | selesai (doc layer) | `ac3af70` |
| Contact `Ported` sempit (`autoname` dengan DNR lalu `get_full_name` + tautan pertama + `append_number_if_name_exists`, `validate`: `full_name`, email/telepon primer, `set_user`, `set_link_title`, `deduplicate_dynamic_links`, `validate_primary_contact`), job `create_contact` (`DuplicateEntryError` ditelan, `TimestampMismatchError` -> `RetryBackgroundJobError`), method `bulk_add_roles`/`bulk_remove_roles` (POST) dan job `_assign_roles`/`_unassign_roles` terdaftar di `karat_desk::user_admin::impersonate`; uji DB `create_contact_db` | selesai | (commit ini) |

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

## 1. Antarmuka nyata

- `karat_doc::user` (`crates/karat-doc/src/user/`): `UserController`, `register`, `UserSaveFlags` + `with_save_flags`
  (padanan `flags.ignore_password_policy`, `no_welcome_mail`, `skip_email_from_name` yang hanya bisa dipasang kode),
  `validate::{append_roles, populate_role_profile_roles}`, `roles::{add_roles, remove_roles, bulk_roles, run_bulk,
  validate_bulk_role_args, job_args}`, `update::{reset_password, outgoing_email_account_exists, CREATE_CONTACT}`.
- `karat_doc::defaults::{set_default, add_default, clear_default, ClearDefault, clear_defaults_cache,
  COMMON_DEFAULT_KEYS}` (`frappe/defaults.py` 149-275).
- `karat_auth::login::logout_user(ctx, user) -> FrappeResult<bool>` (`LoginManager.logout(user=...)`; `false` bila
  tidak ada login manager di `ctx.ext`). Baris owners menyebutnya hunk "logout_other".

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

- **S-AUTH-13**: Lokasi tambah `crates/karat-doc/src/user/update.rs` (`set_new_password`: email "Security Alert"
  bila Email Account keluar ada; `send_welcome_mail_to_user`: `welcome_email_template` dan email selamat datang bila
  Email Account keluar ada). Tanpa Email Account keluar jalurnya nyata: `OutgoingEmailError` ditangkap
  `send_password_notification` (alert berisi pesan galat, lalu Error Log berjudul "Unable to send new password
  notification").
- **S-DOC-08**: Lokasi tambah `crates/karat-doc/src/user/validate.rs:set_system_user` (User Type non-standar,
  `set_roles_and_modules_based_on_user_type`, dijawab D-4; oracle hanya punya User Type standar System User dan
  Website User).
- **S-DOC-12**: User `Ported` keluar dari daftar controller `Unported` M5.

## Notice

Diisi selama tahap.

## Upstream map

Diisi selama tahap.

## Ukuran dibanding plan bagian 8

Diisi selama tahap.

## Lingkungan

Diisi selama tahap.
