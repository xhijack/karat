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
| Hook izin User Invitation (S-PERM-01 bagian M5, `karat_perm::hooks::users`): `user_invitation.py:get_allowed_apps` (hook dict `user_invitation` `allowed_roles` per app terpasang), `get_permission_query_conditions` (System Manager tanpa kondisi, `false` tanpa app, `app_name IN (...)`), `has_permission` (`permission_type` selalu None lewat `frappe.call`/`get_newargs`, jadi `ptype` tidak berpengaruh, ditiru); unit `hooks::users::tests` (4). Tidak terjangkau HTTP selain System Manager di fixture (DocPerm hanya System Manager, `tabUser Invitation` kosong di oracle) | selesai | `24632d8` |
| Kasus role `crates/karat-http/tests/perm_two_appstate.rs` (syarat selesai S17, M5-D2 butir 2, K-M5-31/D6): `s17_role_simpan_user_dan_role_disabled_lintas_proses` (simpan User lewat `frappe.client.save` di A mencabut/menambah Has Role KT User; role uji ber-Custom DocPerm KT Series lalu `Role.disabled` 1/0 lewat `frappe.client.set_value`; request pertama B dan A benar sesudah respons A) dan `s17_role_cabut_serentak_di_bawah_beban` (pola beban G2D-1: empat task GET sesi target di B selama A mencabut/menambah Has Role lewat simpan User; `S17_ROLE_ITER`, bawaan 6). Hasil DB `karat_m5s17`: 0 dari 12 dan 0 dari 40 (`S17_ROLE_ITER=20`, 40.646 request beban) perubahan role basi; biner penuh 6/6 lulus. Target login lewat sesi (token API menulis `last_active` tiap respons sehingga simpan User yang sama 1020, perilaku upstream yang sama) dan memegang KT Custom Role supaya `user_type` tidak berubah; job `create_contact` dibuang antrean uji (tidak ada job tertinggal di Redis) | selesai | `70f6565` |
| Race cache user/role (K-M5-31, K-M5-35, review G2 D6; pola G2D-1). Pemeriksaan: cache role dan User Permission Karat adalah hash Redis bersama `roles`/`user_permissions` tanpa L1 per proses; miss dibaca lewat koneksi lepas autocommit (`karat_perm::sql::config_rows`, read view per statement), jadi mekanisme G2D-1 (read view transaksi request yang lama + stamp epoch baru) tidak berlaku, dan uji beban `s17_role_cabut_serentak_di_bawah_beban` 0/40 basi. Sisa jendela klasik isi-sesudah-buang: pengisi yang membaca sebelum commit proses lain lalu tertahan sampai sesudah pembuangan sesudah-commit itu menulis nilai lama tanpa TTL (upstream: race yang sama dengan jendela lebih lebar, generator `frappe.cache.hget` membaca lewat transaksi request). Perbaikan fail-safe: sesudah HSET data sumber dibaca ulang; bila berubah, field dibuang dan request memakai bacaan ulang (`karat_perm::cache::{needs_recheck, refill_checked, shared_hdel}`, `roles.rs:get_roles`/`load_roles`, `user_perm.rs:get_user_permissions`/`load_rows`/`build`/`recheck_rows`; baris owners hunk dari ORCH `2ecc1f2`). Biaya: satu SELECT lepas tambahan per miss (miss hanya sesudah invalidasi). Uji DB deterministik `roles::tests::isi_redis_roles_diperiksa_ulang_db` dan `user_perm::tests::isi_redis_user_permissions_diperiksa_ulang_db` (interleaving muat sebelum commit A, HSET sesudah pembuangan A: field dibuang). Bukan perilaku teramati di luar (tanpa DEV baru; DEV-55 tetap milik meta) | selesai | `2c18e0e` |
| Urutan hook insert/simpan User dibanding rekaman OE (syarat selesai S17): perekam OE `oracle/scripts/record_hook_order_user.{sh,py}` (bungkus `Document.run_method` semua DocType kecuali Version, insert User ber-role KT User, simpan dengan tambahan KT Custom Role, simpan `enabled` 0; rollback di `bench console` OE) -> `crates/karat-doc/src/user/hook_order_user.oracle.txt`; uji DB `user::db_tests::hook_order_user_db` (tracer `dispatch::set_tracer`, operasi sama, rollback) membandingkan baris per baris. Perbaikan yang ditemukan: baris child yang sudah ada saat `autoname` User/Contact kini dinamai tepat sesudah induk (`user::validate::name_children_after_autoname`, `document.py` 970-994; sebelumnya bergeser ke `db_insert` karena `flags.name_set`, permintaan 1) | perbaikan penamaan selesai | `24f5988` |
| Rekaman OE urutan hook User (`hook_order_user.oracle.txt`, 93 baris data + 3 komentar, direkam pendahulu 18 Des ±10.00 WIB di OE `karat_m5s17_oe` lewat `record_hook_order_user.sh`) dan uji `hook_order_user_db` lulus. Dua beda ditemukan dan ditangani: (a) Karat menjalankan `run_method("autoname")` untuk Notification Settings yang sudah bernama (`create_notification_settings` mengisi `name = user`, autoname Prompt), padahal `model/naming.py:set_new_name` tidak mengosongkan nama Prompt dan hanya memanggil `autoname` bila nama kosong: diperbaiki di `lifecycle.rs:set_new_name` (syarat `named_prompt`; baris owners hunk dari ORCH `5231483`); (b) `User.validate_share` (`DocShare.validate` -> `get_doc().run_method("validate_share", self)`) tidak terlihat tracer karena Karat mengevaluasinya langsung di `docshare.rs:run_validate_share` di luar dispatch (User tanpa method/`doc_events` `validate_share`, tanpa efek): uji membuang baris method di luar `Event::ALL` dan menegaskan yang dibuang tepat tiga `User.validate_share` (`oracle_hook_lines`, unit `oracle_hook_lines_memisah_method_di_luar_event`) | selesai | `fcba1f0` |
| Bukti ulang skenario S17 di HEAD `1dd339d` + `fcba1f0` (self-check OE 10/10, OE vs Karat 9/10 dengan `replicate_role` 501 permintaan 4, baca 3/3, nol `Karat M1:` di worker), prosedur jendela G3 (bagian 3), label S-DOC-21 "disetujui user" di bagian Registri, catatan permintaan 1 dan beda kecil 7 | selesai | `b82affa` |
| Skenario `write/user/savedocs_onload` (reset; K-M5-8): self-check OE lulus 3/3; OE vs Karat gagal di langkah 1 (`__onload.all_modules` tidak ada di respons `savedocs` Karat); patch `save.rs` (permintaan 2, milik S20 menurut `owners.tsv`) diuji di worktree: skenario lulus dan 76 skenario `savedocs` lain tidak berubah. Baris owners skenario dari ORCH `22b54a3` | skenario selesai; kode menunggu permintaan 2 | `896b645` |
| Cek akhir di worktree `target/wt-s17` HEAD `896b645`: `cargo clippy --workspace --all-targets -- -D warnings` 0; `cargo deny check` ok; `cargo fmt --check` gagal hanya di `crates/karat-difftest/src/main.rs` (`myisam_line` dan ujinya, G2-fix-c `f06ef77`, bukan berkas S17); `cargo test --workspace --no-fail-fast` gagal hanya di dua uji di luar path S17: `karat-cli --test oracle_methods` `registri_sama_dengan_karat_serve` (urutan register `karat_jobs::manifest`, S20) dan `stub_registry` `registri_dan_kode_sinkron_dua_arah` (lokasi baru baris multi-tahap S-AUTH-13, S-DOC-08, S-HTTP-24 dari S17 dan S-DOC-12/S-DOC-15/S-HTTP-02 dari S19/S18, menunggu G3, bagian Registri); `KARAT_STUB_GATE=M4 stub_registry` menambah `aturan_7_8_9_registri` (baris S20 yang dihapus belum bertanda di ADR 0003). Uji DB S17 dengan `KARAT_TEST_SITES` (`karat_m5s17`): karat-doc `user::`/`contact`/`role`/`has_role`/`defaults` 33, karat-perm `hooks::users`/`diperiksa_ulang` 6, karat-desk `user_admin::impersonate` 1, karat-http `perm_two_appstate s17_` 2: lulus; `cargo test -p karat-doc` penuh lulus kecuali `tests/d4_paths.rs` `comment_bertindak`/`controller_internal_onload` (Comment Ported S19, sudah dicatat handoff-g2fix). Pembersihan lingkungan: bagian Lingkungan | selesai | (commit ini) |

### Lanjutan kedua (catatan orchestrator, 18 Des 2026 ±10.00 WIB)

Agen lanjutan sebelumnya terhenti 16 Des ±10.30 WIB karena batas pemakaian mingguan, bukan karena galat kode. Catatan
lanjutan 16 Des di prompt sudah basi untuk butir "commit terakhir" dan "perubahan belum di-commit"; pakai catatan ini.
Orchestrator sudah mematikan proses Karat dan worker yatim, loop heartbeat, serta OE s16 dan s18 (lewat
`oracle-sandbox.sh down`). Tidak ada penahan res-lock, dan oracle hidup tidak tersentuh (`verify-v5` 0). Keputusan
user K-M5-39..42 ada di `d920828`. S17: commit terakhirmu `24f5988`. Perubahan belum di-commit milik pendahulumu:
`crates/karat-doc/src/user/db_tests.rs` (diubah) dan berkas baru
`crates/karat-doc/src/user/hook_order_user.oracle.txt`, `oracle/scripts/record_hook_order_user.py`,
`oracle/scripts/record_hook_order_user.sh` (perekam urutan hook User di OE, butir terakhir Progres). Periksa, uji,
lalu commit. Lingkungan: worktree `target/wt-s17`, DB `karat_m5s17`, `karat_m5s17_oe`, `karat_m5s17_pristine`.

## Permintaan ke tahap lain dan ORCH

1. **ORCH (lifecycle.rs, tanpa pemilik bagian ini):** `run_method("autoname")` Karat dipanggil di
   `lifecycle.rs:set_new_name` sebelum `naming::document_set_new_name`, padahal upstream (`model/naming.py:set_new_name`
   141-197) memanggilnya sesudah nama dikosongkan dan sesudah Document Naming Rule, lalu `validate_name`. Controller
   yang mengklaim `autoname` (User dan Contact S17, Custom Field dan Property Setter S16) kini menjalankan langkah itu
   sendiri dan mengunci nama dengan `flags.name_set` (akibat: penamaan baris child bergeser ke `db_insert` baris,
   tidak terlihat dari luar karena nama baris tetap hash). Usul: pecah `naming::set_new_name` menjadi bagian sebelum
   dan sesudah `autoname` dan panggil `run_method(Autoname)` di antaranya; sesudah itu S16/S17 membuang `name_set`.
   Sebagian kecil sudah dikerjakan S17 (`fcba1f0`, baris owners hunk ORCH `5231483`): `autoname` dilewati untuk Prompt
   yang sudah bernama (`named_prompt`). Sisa: `autoname` sesudah Document Naming Rule dan Single (`doc.name =
   doc.doctype` membuat upstream melewati `autoname`).
2. **S20 atau ORCH (`crates/karat-desk/src/form/save.rs`, K-M5-8):** `savedocs` memanggil `run_onload_dispatch`
   sesudah simpan (`desk/form/save.py:savedocs` -> `desk/form/load.py:run_onload(doc)` -> `doc.run_method("onload")`)
   supaya `__onload.all_modules` User ikut di respons simpan. K-M5-8 menyebut hunk ini milik S17, tetapi
   `owners.tsv` memberi seluruh `save.rs` ke S20 (gel. 3) tanpa baris hunk S17, jadi S17 tidak meng-commit-nya.
   **Penting untuk acceptance 2:** tanpa ini, simpan form User yang sudah memuat editor modul (dibuka lewat `getdoc`,
   System User, user dengan akses edit User) membuat `refresh` user.js memanggil `frm.module_editor.show()`, yang
   membaca `frm.doc.__onload.all_modules.filter` sesudah `frappe.model.sync` mengganti `__onload` dengan respons
   simpan -> TypeError di console (M5-D2 menuntut nol galat console). Skenario `write/user/savedocs_onload` (S17,
   `reset`) membuktikannya: self-check OE lulus; OE vs Karat gagal di langkah 1 (`body.docs[0].__onload` oracle
   `{"all_modules": [...]}`, Karat tidak ada). Patch berikut sudah diuji di worktree S17 (18 Des 2026): skenario itu
   lulus OE vs Karat, dan 76 skenario yang memanggil `savedocs` tidak berubah dibanding biner tanpa patch (72 lulus;
   4 gagal yang sama di kedua biner karena OE: handshake socket.io `desk/limited/submit_cancel`, kedalaman rekursi
   `write/validate/review_email_recursion*`, dan satu dbdiff `write/child/errors` yang lulus dua kali saat diulang).
   `load::run_onload` lalu tidak dipakai lagi (boleh dibuang bersama komentarnya):

   ```diff
   @@ fn savedocs (crates/karat-desk/src/form/save.rs)
            shadow::reach(&st, "onload")?;
   -        load::run_onload(&mut st.doc);
   +        // `run_onload(doc)` (`desk/form/load.py` 413-415): `__onload = _dict()` lalu `doc.run_method("onload")`
   +        // (mis. `User.onload` -> `__onload.all_modules`, dibaca `module_editor.js` sesudah simpan; K-M5-8).
   +        load::run_onload_dispatch(ctx, &mut st).await?;
            send_updated_docs(ctx, &mut st).await?;
   ```

   DocType lain dengan `onload` di manifest controller inti yang belum di-port (Communication, Dashboard, Email Group,
   Email Queue, Module Profile, Notification, Permission Inspector, Print Format, Print Settings) akan menjawab D-4
   S-DOC-12 di `savedocs` seperti di `getdoc` (fail-closed); Error Log dan Version mengikuti controller Karat-nya.
3. **ORCH:** uji DB S17 ditulis di dalam modul sendiri (`crates/karat-doc/src/user/db_tests.rs`, pola
   `perm_admin.rs`), bukan di `crates/*/tests/`, jadi tidak perlu baris kepemilikan baru. Pembanding urutan hook yang
   di plan disebut `hook_order.rs` juga ada di modul itu (`hook_order_user_db`, data
   `crates/karat-doc/src/user/hook_order_user.oracle.txt`); perekamnya `oracle/scripts/record_hook_order_user.{sh,py}`
   (baris owners S17 dari ORCH `2ecc1f2`). Selesai, tidak perlu tindakan.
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
5. **ORCH (ratifikasi baris owners `5231483`):** tabel "Satu penulis per file bersama" plan bagian 9 menulis
   `crates/karat-doc/src/lifecycle.rs` "S20 (gel. 3)", sedangkan `owners.tsv` hanya memberi S20 hunk S-DOC-18 dan
   permintaan 1 menyebut bagian `set_new_name` tanpa pemilik. S17 menambah baris hunk `set_new_name` lewat `-s ORCH`
   (perubahan satu syarat, `fcba1f0`) tanpa bentrok dengan hunk S20 (S20 tidak punya perubahan belum di-commit di berkas
   itu saat commit). Mohon ORCH mengesahkan atau memindahkan hunk itu ke S20.

Status 18 Des 2026 (ORCH pra-G3, [decisions.md](decisions.md) K-M5-43..K-M5-46):

- Permintaan 1 (sisa: `autoname` sesudah Document Naming Rule dan Single): dirute **K-M5-45 (b)**, gelombang 4, pemilik
  `lifecycle.rs`; S16/S17 membuang `flags.name_set` sesudahnya.
- Permintaan 2: **masuk `1ca9353` (K-M5-43)**, patch di atas apa adanya dan `load::run_onload` dibuang.
  `write/user/savedocs_onload` lulus OE vs Karat; 78 skenario yang memanggil `savedocs` tidak berubah selain langkah 1
  skenario itu (FAIL -> PASS); dampak D-4 nihil (kesembilan DocType ber-`onload` belum di-port sudah ditolak
  `guard::check_save` sebelum lifecycle). Rincian di K-M5-43.
- Permintaan 4: dirute **K-M5-45 (a)** (G3-fix dengan review G4); `write/role/replicate_role` tetap 501 S-HTTP-21 (a)
  di Karat sampai itu masuk.
- Permintaan 5: baris owners `5231483` **disahkan apa adanya (K-M5-46)**; pekerjaan `set_new_name` berikutnya mengikuti
  K-M5-45 (b).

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

Uji crate (DB pribadi dari snapshot v5; tanpa `KARAT_TEST_SITES` uji DB lulus kosong):

```text
KARAT_DB=karat_m5s17 KARAT_SITES_DIR=var/sites-karat_m5s17 scripts/karat-env.sh
export KARAT_TEST_SITES=$PWD/var/sites-karat_m5s17 KARAT_DB_MAX_CONNECTIONS=4
cargo test -p karat-doc --lib user::        # 10 uji DB user::db_tests + unit User
cargo test -p karat-doc --lib -- contact role has_role defaults
cargo test -p karat-perm --lib -- hooks::users diperiksa_ulang
cargo test -p karat-desk --lib user_admin::impersonate
cargo test -p karat-http --test perm_two_appstate s17_   # S17_ROLE_ITER=20 untuk beban panjang (bawaan 6)
```

`user::db_tests` (`crates/karat-doc/src/user/db_tests.rs`): `insert_minimal_db`, `username_retry_db` (savepoint
`user_username`, `IntegrityError` username lalu nama berangka), `disable_user_with_sessions_db` (J1),
`self_save_role_escalation_ditolak_db` (J20), `active_sessions_user_lain_kosong_db` (J21), `create_contact_db`,
`role_disable_dan_has_role_db`, `role_desk_access_change_db`, `replicate_role_db`, `hook_order_user_db`. Uji
berjalan berurutan (`SERIAL`, gap lock indeks unik `username`) dan di-rollback; uji yang ikut commit di tengah seperti
upstream (`delete_session`, J1) memakai User buangan bernama tetap `s17-*@example.com` yang dibersihkan sebelum dan
sesudah uji (`purge_user`). Cache Redis bersama hanya dibuang, tidak pernah ditulis (A9, K-M5-9). Dua uji DB
`karat-perm` memakai user acak `s17rc<hash>`/`s17up<hash>` dan membuang field Redis-nya. `perm_two_appstate` S17 memakai
prefix site per tes, membuang Custom DocPerm/Has Role/Role/Permission Log/sesi/User buatannya sendiri di akhir
(juga saat gagal) dan memegang `G2D1_LOCK` bersama kasus G2D-1.

Urutan hook User dibandingkan rekaman OE (syarat selesai S17; uji `hook_order_user_db` membandingkan baris per baris
dengan `crates/karat-doc/src/user/hook_order_user.oracle.txt`):

```text
export SANDBOX_STAGE=s17 SANDBOX_DB=karat_m5s17_oe SANDBOX_HTTP_PORT=19717 SANDBOX_REDIS_PORT=19817 \
  SANDBOX_SOCKETIO_PORT=19917
scripts/oracle-sandbox.sh serve > oe.env            # slot oe
oracle/scripts/record_hook_order_user.sh            # tulis ulang hook_order_user.oracle.txt (rollback di OE)
cargo test -p karat-doc --lib hook_order_user_db
scripts/oracle-sandbox.sh down --drop
```

Perekam (`oracle/scripts/record_hook_order_user.py`) membungkus `Document.run_method` untuk semua DocType kecuali
Version, menjalankan insert User (`roles` KT User), simpan dengan tambahan KT Custom Role, dan simpan `enabled` 0 di
`bench console`, lalu rollback. Uji Karat memakai `karat_doc::dispatch::set_tracer` dan operasi yang sama.

Skenario `reset` (OE, prosedur [handoff-s02.md](handoff-s02.md) "Prosedur OE terbukti"; worker kedua sisi untuk job
`create_contact`):

```text
scripts/oracle-sandbox.sh serve > oe.env; eval "$(grep '^export ' oe.env)"; scripts/oracle-sandbox.sh worker
bash -c 'source scripts/harness.sh; ensure_pristine_db karat_m5s17_pristine'
KARAT_DB_MAX_CONNECTIONS=4 karat serve --bind 127.0.0.1:19317 --sites var/sites-karat_m5s17 &
KARAT_SITES=var/sites-karat_m5s17 karat worker &          # log diperiksa: nol baris `Karat M1:`
DIFFTEST_RESET=all DIFFTEST_PRISTINE_DB=karat_m5s17_pristine \
DIFFTEST_ADMIN_DB=mysql://root:karat-oracle@127.0.0.1:3320 \
DIFFTEST_KARAT_SITES=var/sites-karat_m5s17 karat-difftest --self-check \
  --only-exact write/user/insert_minimal --only-exact write/user/insert_with_role \
  --only-exact write/user/disable_user --only-exact write/user/user_type_change \
  --only-exact write/user/username_collision --only-exact write/user/errors \
  --only-exact write/role/insert_and_disable --only-exact write/role/desk_access_change \
  --only-exact write/role/replicate_role --only-exact write/perm_manager/effect_immediate
# OE vs Karat: tambah DIFFTEST_KARAT_URL=http://127.0.0.1:19317 dan
# DIFFTEST_KARAT_DB=mysql://root:karat-oracle@127.0.0.1:3320/karat_m5s17, tanpa --self-check
scripts/oracle-sandbox.sh down --drop
```

Skenario baca `read/user/getdoc_user_admin` dan `read/user/getdoc_user_self` aman di oracle hidup (`--only-exact`,
M5-D21) dan juga lulus di OE. Sesudah run `reset`, pulihkan DB (`karat-difftest reset-db --target <db> --pristine
karat_m5s17_pristine`) dan `flush_karat_redis karat_m5s17` sebelum run `read/`.

## 3. Skenario

| Skenario | Isolasi | Status |
| --- | --- | --- |
| `write/user/insert_minimal` | reset | self-check OE dan OE vs Karat lulus (dbdiff, job `create_contact` di worker kedua sisi) |
| `write/user/insert_with_role` | reset | lulus (REST PUT role, Permission Log, `bulk_add_roles`/`bulk_remove_roles`) |
| `write/user/disable_user` | reset | lulus (J1: sesi User lain dibuang, sid lama 401) |
| `write/user/user_type_change` | reset | lulus (`clear_sessions` force) |
| `write/user/username_collision` | reset | lulus |
| `write/user/errors` | reset | lulus (termasuk J20) |
| `write/role/insert_and_disable` | reset | lulus |
| `write/role/desk_access_change` | reset | lulus |
| `write/role/replicate_role` | reset | self-check OE lulus; Karat 501 S-HTTP-21 (a) sampai permintaan 4 |
| `write/perm_manager/effect_immediate` | reset | lulus |
| `write/user/savedocs_onload` | reset | self-check OE lulus; OE vs Karat gagal di langkah 1 (`__onload.all_modules`) sampai permintaan 2; lulus dengan patch permintaan 2 di worktree |
| `read/user/getdoc_user_admin` | shared | self-check OE dan OE vs Karat lulus |
| `read/user/getdoc_user_self` | shared | self-check OE dan OE vs Karat lulus |

Bagian User `scenarios/write/dbdiff.yaml` memasker `tabUser.reset_password_key`, `tabUser Social Login.userid`, dan
entri Version `reset_password_key`/`last_reset_password_key_generated_on` (nilai acak di kedua sisi).

Bukti ulang 18 Des 2026 ±14.00 WIB (biner debug HEAD `1dd339d` + `fcba1f0`, sesudah semua hunk S17 termasuk
`name_children_after_autoname` dan `named_prompt`; OE `karat_m5s17_oe` 19717 + worker OE, Karat 19317 + `karat worker`,
`DIFFTEST_RESET=all`, pristine `karat_m5s17_pristine` cocok `fixtures/pristine-v5.sums`):

- self-check OE 10 skenario `reset` di atas: 10 lulus, 67 PASS, 0 FAIL, 5xx 0 (64,9 detik);
- OE vs Karat 10 skenario `reset`: 9 lulus, 64 PASS, 3 FAIL, semuanya `write/role/replicate_role` (Karat 501
  `execute_doc_method Role.replicate_role (controller)`, S-HTTP-21 (a), permintaan 4); 33 detik;
- OE vs Karat `read/user/getdoc_user_admin`, `read/user/getdoc_user_self`, `read/perm/website_shared`: 3 lulus, 11 PASS;
- log `karat worker`: 27 `job selesai` (termasuk `create_contact`), nol baris `Karat M1:`; log `karat serve`: dua baris
  `Karat M1:`, keduanya 501 `replicate_role` di atas.

### Untuk jendela G3 (skenario S17)

Semua skenario tulis S17 ber-`isolation: reset`, jadi tidak pernah dijalankan ke oracle hidup di luar jendela. Daftar:
sebelas skenario `write/user/*` (termasuk `savedocs_onload`), `write/role/*`, `write/perm_manager/effect_immediate` di tabel atas (menulis User, Has
Role, Role, Custom DocPerm, Contact lewat job `create_contact`, Notification Settings, DocShare, DefaultValue, Permission
Log, Error Log, Activity Log, sesi). Perkiraan: self-check ±1,5 menit dan oracle vs Karat ±1 menit di OE (O1 reset 20
kali); di oracle hidup tambah waktu reset per skenario, total ±4 menit di luar pemulihan oracle gerbang.

```sh
source scripts/harness.sh
oracle_window_begin G3-wave3            # atau ambil alih: export KARAT_ORACLE_WINDOW="$(oracle_window_token)"
export KARAT_ORACLE_WINDOW="$(oracle_window_token)"
S17="--only-exact write/user/insert_minimal --only-exact write/user/insert_with_role \
  --only-exact write/user/disable_user --only-exact write/user/user_type_change \
  --only-exact write/user/username_collision --only-exact write/user/errors \
  --only-exact write/role/insert_and_disable --only-exact write/role/desk_access_change \
  --only-exact write/role/replicate_role --only-exact write/perm_manager/effect_immediate \
  --only-exact write/user/savedocs_onload"
# 1. Self-check oracle (worker oracle wajib hidup untuk create_contact):
DIFFTEST_RESET=all karat-difftest --self-check $S17
# 2. Oracle vs Karat gerbang (+ `karat worker`, KARAT_JOBS_BACKEND=redis); replicate_role 501 sampai permintaan 4:
DIFFTEST_RESET=all karat-difftest $S17
# 3. Baca (aman juga di luar jendela): --only-exact read/user/getdoc_user_admin --only-exact read/user/getdoc_user_self
# 4. Pemulihan oracle: restore_oracle + verify-v5 + counters --compare, lalu oracle_dirty_clear dan oracle_window_end.
```

Yang diharapkan: semua langkah lulus kecuali `write/role/replicate_role` langkah 1-3 di sisi Karat (501 terdaftar
S-HTTP-21 (a)) selama permintaan 4 belum dikerjakan, dan `write/user/savedocs_onload` langkah 1 selama permintaan 2
belum dikerjakan. Bila self-check oracle hidup gagal karena selisih nyata (bukan
pemulihan), skenario diperbaiki lewat `-s S17` atau G3, bukan dilonggarkan.

## Registri

- **S-DOC-21** (baris milik S17, ditambahkan langsung): hapus User D-4 sesudah `clear_cache(user)` dan penolakan
  `STANDARD_USERS`. Baris tabel ADR 0003 "Pengecualian biaya bernama" untuk S-DOC-21 ditambahkan S17 (baris hunk owners
  dari ORCH). Diputuskan user 16 Des 2026 (K-M5-42): label di `docs/stubs.md` dan ADR 0003 menjadi "disetujui user"
  (diterapkan ORCH `d920828`).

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
- **DEV-37** (perluasan S17 lewat handoff ke gerbang, plan bagian 6): Error Log "Unable to send new password
  notification" (`User.send_password_notification` menangkap `OutgoingEmailError` saat insert User ber-
  `send_welcome_email` 1 atau `set_new_password` tanpa Email Account keluar; `crates/karat-doc/src/user/update.rs`
  lewat `error_log::log_error_with`): kolom `error` gaya Karat (`OutgoingEmailError: <pesan>`), `fingerprint` md5
  (judul eksplisit), `metadata` bentuk `http_request`; `reference_doctype`/`reference_name` User dan kolom lain sama
  (skenario `write/user/insert_minimal` dbdiff, aturan `tabError Log`). Usul kalimat tambahan kolom Deviasi: "(S17)
  Error Log `Unable to send new password notification` dari `User.send_password_notification` (insert User tanpa
  Email Account keluar)".
- **S-HTTP-21** (a): `Role.replicate_role` dan `User.populate_role_profile_roles` di-port di `karat-doc`
  (`DocController::methods`), tetapi tetap D-4 dari `run_doc_method` sampai permintaan 4 selesai.

## Notice

Tidak ada pustaka atau data pihak ketiga baru. Kode S17 adalah port dari Frappe (MIT): `frappe/core/doctype/user/user.py`,
`role/role.py`, `has_role/has_role.py`, `contacts/doctype/contact/contact.py`, `user_invitation/user_invitation.py`,
`frappe/defaults.py`, `frappe/auth.py`, `frappe/sessions.py`; tidak ada perubahan `THIRD_PARTY_NOTICES.md`. Alamat email
di uji, skenario, dan perekam memakai domain `example.com`.

## Upstream map

| Upstream (frappe v16.63.1) | Karat |
| --- | --- |
| `core/doctype/user/user.py:User.before_naming` (201), `autoname` (206) | `karat_doc::user::validate::{before_naming, autoname}` (+ `name_children_after_autoname`) |
| `User.onload` (214), `get_blockable_module_names` | `karat_doc::user` `onload`, `get_blockable_module_names` |
| `User.before_insert` (224, throttle), `after_insert` (228) | `user::validate::before_insert`, `user::update::after_insert` |
| `User.validate` (233) dan pemeriksaan di dalamnya (`check_roles_added`, `set_system_user` 445, `clean_name`, `check_enable_disable` 394, `validate_username` 864, `remove_disabled_roles`, `validate_user_email_inbox` 951, `validate_allowed_modules` 330, `validate_user_image` 337, `validate_ip_addr` 1071, `set_social_login_userid`) | `user::validate::validate` dan fungsi privat bernama sama |
| `User.populate_role_profile_roles` (287) | `user::validate::populate_role_profile_roles` (+ method dokumen) |
| `User.on_update` (341), `share_with_self` (484), `send_password_notification` (492), `reset_password`, `send_welcome_mail_to_user` | `user::update::{on_update, share_with_self, send_password_notification, reset_password, send_welcome_mail_to_user}` |
| `User.db_insert` (892, savepoint `user_username`) | `UserController::db_insert` (`user/mod.rs`, `next_username`) |
| `User.on_trash` (640) | `user/mod.rs:on_trash` D-4 S-DOC-21 (sesudah `clear_cache(user)` dan penolakan `STANDARD_USERS`) |
| `User.add_roles` (826), `remove_roles` (832), `bulk_add_roles`/`bulk_remove_roles` (1792-1836), `_validate_bulk_role_args` | `user::roles::{add_roles, remove_roles, bulk_roles, run_bulk, validate_bulk_role_args}`; method HTTP di `karat_desk::user_admin::impersonate` |
| `User.get_permission_log_options` (1053) | `UserController::perm_log_options` |
| `create_contact` (1626) | `karat_doc::contact::create_contact`; job `user::update::CREATE_CONTACT` didaftarkan `karat_desk::user_admin::impersonate` |
| `impersonate` (1735) | `karat_desk::user_admin::impersonate::impersonate` |
| `auth.py:LoginManager.login_as`/`impersonate` (364-373), `logout(user=...)` | `karat_auth::login::{login_as, impersonate, logout_user}` |
| `sessions.py:Session.start` (295-345), `set_impersonated` (491-494) | `karat_auth::session::{start_with, set_impersonated}` |
| `defaults.py:set_default`, `add_default`, `clear_default`, `_clear_cache` (149-275); `cache_manager.py:clear_defaults_cache` | `karat_doc::defaults::{set_default, add_default, clear_default, clear_defaults_cache}` |
| `core/doctype/role/role.py:Role` (`after_insert`, `validate`, `disable_role`, `set_desk_properties`, `validate_homepage`, `on_update`, `update_user_type_on_change`), `remove_roles`, `get_users`, `replicate_role` | `karat_doc::role` fungsi bernama sama |
| `core/doctype/has_role/has_role.py:HasRole.before_insert` | `karat_doc::has_role` `before_insert` |
| `contacts/doctype/contact/contact.py:Contact.autoname`, `validate` (`set_primary_email`, `set_primary`, `set_user`, `set_link_title`, `deduplicate_dynamic_links`, `validate_primary_contact`), `get_full_name`, `add_email`, `add_phone`; `model/naming.py:append_number_if_name_exists` | `karat_doc::contact` fungsi bernama sama |
| `core/doctype/user_invitation/user_invitation.py:get_allowed_apps`, `get_permission_query_conditions`, `has_permission` | `karat_perm::hooks::users` |
| `frappe.cache.hget("roles"/"user_permissions", generator)` | `karat_perm::roles::get_roles`, `user_perm::get_user_permissions` (+ periksa ulang sesudah HSET, `cache::refill_checked`) |

## Beda kecil yang perlu diketahui gerbang

1. **Penamaan baris child sesudah `autoname` controller** (permintaan 1): selama `lifecycle.rs:set_new_name` memanggil
   `run_method(Autoname)` sebelum `naming::document_set_new_name`, `autoname` User dan Contact memanggil sendiri
   `before_naming`/`autoname` baris child lalu `set_new_name_in_children`
   (`user::validate::name_children_after_autoname`), supaya urutan hook sama dengan `document.py` 970-994 (baris
   child dinamai di `set_new_name`, bukan di `db_insert`). Sesudah permintaan 1 selesai, fungsi itu dibuang bersama
   `flags.name_set`.
2. **Token API dan simpan User yang sama**: setiap respons request ber-token menulis `tabUser.last_active`
   (`Session.update`), jadi simpan User yang sama dari request lain bisa `1020` (snapshot isolation). Perilaku upstream
   sama; spec dan uji yang menyimpan User sambil membebani User itu memakai sesi cookie.
3. **`_save_passwords` dengan field Password kosong** menghapus `__Auth` field itu (upstream sama). User yang dibuat
   lewat SQL dengan `api_secret` NULL di kolom kehilangan secret API sesudah `frappe.client.save` dari klien yang
   mengirim doc tanpa `api_secret`.
4. **Hapus User tetap D-4** (S-DOC-21, K-M5-42 disetujui user), jadi `karat_doc::todo::{close_all_assignments, clear}`
   tidak dipakai S17.
5. **Kelas race isi-sesudah-buang yang sama di `masked_fields`** (`karat-perm/src/fields.rs:masked_fields`, kunci
   Redis `masked_fields::<doctype>::<parenttype>::<user>` tanpa TTL, bukan berkas S17): nilai dihitung dari role/meta
   lama bisa ditulis sesudah pembuangan. Tidak diperbaiki di S17 (tanpa baris owners); kandidat G3 dengan pola
   `cache::refill_checked`.
6. **`savedocs`** belum memanggil `run_onload_dispatch` (permintaan 2 ke S20/ORCH), jadi respons simpan User dari form
   belum memuat `__onload.all_modules` (`getdoc` sudah); akibatnya galat console di form User yang memuat editor modul
   (lihat permintaan 2). Skenario `write/user/savedocs_onload` gagal di Karat sampai patch itu masuk.
7. **Tracer urutan hook hanya melihat `Event` lifecycle**: `run_method("validate_share")` yang dipanggil
   `DocShare.validate` pada dokumen yang dibagikan dievaluasi langsung di `docshare.rs:run_validate_share` (D-4 bila
   controller/`doc_events` mengklaimnya), jadi `hook_order_user_db` membuang baris itu dari rekaman OE dan menegaskan
   hanya tiga `User.validate_share` yang dibuang. Bila rekaman ulang memuat method lain di luar `Event::ALL`, uji gagal.

## Ukuran dibanding plan bagian 8

Plan S17: produksi 1.900–2.400, uji 1.100–1.300, ±12 skenario. Nyata (jumlah baris tambah commit S17 M5, sesudah
`rustfmt`): produksi ±3.450 (`user/` 1.890 tanpa uji, `contact.rs` 622, `role.rs` 331, `has_role.rs` 97,
`defaults.rs` +168, `impersonate.rs` 174, `hooks/users.rs` 133, hunk `login.rs`/`session.rs` ±125, hunk
`karat-perm` cache/roles/user_perm ±130), uji ±1.900 (`user/db_tests.rs` ±690, hunk `perm_two_appstate.rs` 536, uji
DB `karat-perm` ±200, unit di modul ±300), skenario 13 (plan ±12; tambahan `write/user/savedocs_onload` K-M5-8) + bagian User `dbdiff.yaml`, perekam OE 2 berkas
(±110 baris). Di atas plan karena `User.validate` upstream sangat bercabang (zxcvbn, role profile, modul, username,
social login, inbox), Contact sempit tetap butuh `get_full_name`/`append_number_if_name_exists`/tautan dinamis, dan
`impersonate` + `login_as` masuk S17 (U4 a).

## Lingkungan

- DB pribadi `karat_m5s17` + `var/sites-karat_m5s17` dari snapshot v5 (`scripts/karat-env.sh`), `karat serve` 19317
  dan `karat worker` untuk skenario; uji dua AppState di dalam proses (tanpa port). Pristine `karat_m5s17_pristine`
  untuk `DIFFTEST_RESET=all`.
- OE `karat_m5s17_oe` (19717/19817/19917) untuk self-check dan OE vs Karat skenario `reset` (15 Des) dan perekaman
  urutan hook (16 Des, lihat di bawah). Oracle hidup hanya dipakai skenario `read/user/*` (baca saja, `--only-exact`).
- Worktree tahap `target/wt-s17` (target dir `target/wt-s17-target`) untuk build dan uji tanpa perubahan belum
  di-commit tahap lain; dibuat ulang 16 Des ±10.15 WIB di HEAD `4482af0`, berkas S17 yang belum di-commit disalin.
- 16 Des: percobaan `serve` OE pertama (±09.35 WIB) berhenti oleh `timeout` 600 detik saat kedua slot dipegang
  `OE-s18` dan `OE-s19`; proses pemegang slot yang tertinggal dihentikan (`release` melaporkan slot sudah lepas).
  Percobaan kedua 10.02 WIB dengan `RES_LOCK_WAIT=5400` di latar.
- Pembersihan 18 Des ±14.50 WIB (agen lanjutan ketiga): Karat 19317, `karat worker`, dan loop heartbeat dimatikan; OE
  `oracle-sandbox.sh down --drop` (slot `oe` dilepas, DB `karat_m5s17_oe` dan user-nya dihapus, `target/oe/s17` hilang);
  DB `karat_m5s17` dan `karat_m5s17_pristine` beserta user-nya di-DROP, `var/sites-karat_m5s17` dihapus,
  `flush_karat_redis karat_m5s17` (16 kunci), salinan biner di scratch dihapus. Tidak ada dokumen
  `research-m5-`/`e2e-` S17 di oracle hidup (oracle hidup tidak dipakai sesi ini). **Izin ditolak:** penghapusan
  worktree `target/wt-s17` (berisi symlink `var/assets` -> `var/assets` utama, HEAD `896b645`, tanpa perubahan belum
  di-commit) dan target dir `target/wt-s17-target` (±7,8 GB) ditolak pemeriksa izin otomatis sesi ini; tidak dicari
  jalan pintas. Sisa untuk ORCH/user: `unlink target/wt-s17/var/assets && rmdir target/wt-s17/var && git worktree
  remove target/wt-s17 && rm -rf target/wt-s17-target` (symlink hanya dilepas, isi `var/assets` utama tidak
  tersentuh). Berkas kunci `target/locks/pristine-karat_m5s17_pristine.lock` (kosong, DB-nya sudah di-DROP) juga
  dibiarkan.
- 18 Des (agen lanjutan ketiga, ±13.40 WIB): pendahulu sempat menyalakan OE (09.59 WIB) dan merekam
  `hook_order_user.oracle.txt` di worktree (10.00 WIB) sebelum terputus; container OE sudah hilang, berkas state
  `target/oe/s17/state` tertinggal dan penahan slotnya sudah mati, jadi `oracle-sandbox.sh down` dijalankan dulu.
  Rekaman dipakai apa adanya (keluaran skrip perekam, header skrip). Worktree `target/wt-s17` dimajukan ke HEAD dan
  diberi symlink `var/assets` ke `var/assets` utama (uji `doctype_validate::*_db` membaca `assets.json`; tanpa itu 2 uji
  gagal "Island frappe.chart is not on this site" hanya di worktree). OE dinyalakan ulang 13.54 WIB untuk bukti ulang
  skenario (bagian 3).
