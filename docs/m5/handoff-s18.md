# Serah terima M5 tahap S18 (gelombang 3): Users III (User Permission, akun dan password, `/update-password`, My Settings, acceptance 2)

S18 mengerjakan Users III M5 ([plan.md](plan.md) bagian 3.2 S18, M5-D2 butir 2, M5-D11, M5-D12, K-M5-31, K-M5-35,
K-GATE2-9/K-G2-8): controller User Permission `Ported`
(`frappe/core/doctype/user_permission/user_permission.py`), endpoint tulis dialog User Permission
(`add_user_permissions`, `clear_user_permissions`, `get_applicable_for_doctype_list`), endpoint akun dan password
modul `frappe/core/doctype/user/user.py` (`change_password`, `update_password`, `verify_password`, `generate_keys`,
`reset_password`, `set_first_password`, `clear_session`, `switch_theme`) dan `set_session_default_values`
(`frappe/core/doctype/session_default_settings/session_default_settings.py`), halaman `/update-password` (S-WWW-12 a,
`frappe/www/update-password.{py,html}`), spec acceptance 2 `e2e/tests/desk-user-role.spec.ts` dan
`e2e/tests/desk-my-settings.spec.ts` (K-G2-8), serta kasus User Permission di
`crates/karat-http/tests/perm_two_appstate.rs`. Port 19318 (proses kedua 19418), DB `karat_m5s18` (OE
`karat_m5s18_oe`), OE 19718/19818/19918.

Ketergantungan (plan bagian 9 "Tahap yang menunggu commit tahap lain"): controller User S17 (`ac3af70`, handoff-s17
"Progres": simpan User berfungsi) dan G2D-1 G2-fix (`c9b90c1`, `e0f57ec`; kasus revoke serentak `g2d1_*` sudah ada di
`perm_two_appstate.rs`).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `b5ad09d` |
| Controller User Permission `Ported` (`validate` duplikat/default, `on_update`/`on_trash` `hdel user_permissions` + realtime `update_user_permissions` after-commit + pengulangan `clear_user_cache` M5-D11 a, Permission Log semua field); endpoint `add_user_permissions`, `clear_user_permissions`; endpoint akun `change_password`, `verify_password`, `generate_keys`, `reset_password` (rate limit), `set_first_password`, `clear_session` (rate limit POST), `switch_theme`, `set_session_default_values`. Verifikasi HTTP terhadap OE dan skenario menyusul. `update_password` belum didaftarkan (butuh `login_as`, permintaan 1) | selesai (kode, unit) | `8dcd834` |
| Halaman `/update-password` (S-WWW-12 bagian (a)): `www/update_password.rs` (`get_context`: `no_breadcrumbs`, `parents` My Account, `logo` = `get_app_logo`), varian `Ported::UpdatePassword` di `template_page.rs` (baris owners ORCH `ce8da3e`); template frappe dirender dari source app. Bandingan HTML terhadap OE menyusul | selesai (kode, unit) | `e5743cb` |
| Endpoint `update_password` (`user.py:update_password` 1128-1182, `_get_user_for_update_password` 1254-1280, `reset_user_data` 1306-1313): `MAX_PASSWORD_SIZE`, `test_password_strength` + `handle_password_test_fail`, cabang `key` (`sha256_hash`, kedaluwarsa `reset_password_link_expiry_duration` -> 410 dengan pesan) dan `old_password` (`check_password`), tanpa keduanya `KeyError` 500, `_update_password`, dua `set_value`, `key` + `should_run_2fa` -> `"/login"` (predikat `twofactor.py:should_run_2fa` disalin, permintaan 3), `redirect_after_login`, `karat_auth::login::login_as` (S17 `4a0c2a9`), path Desk/`redirect_url`/`get_default_path`/`get_home_page`. Skenario `write/auth/update_password_old` menyusul | selesai (kode, unit) | `a77a5e6` |
| Skenario S18 (14 file, semua milestone M5): `read/auth/{update_password_guest,verify_password}`, `write/auth/{change_password,update_password_old,rate_limit_reset_password}`, `write/user/{add_role_then_login,password_weak,self_settings,generate_keys,clear_session_own}`, `write/user_permission/{insert_validate,list_dialog}`, `www/update_password_{guest,user}`. Self-check OE `s18` lulus semua; OE vs Karat 19318 lulus semua kecuali `www/update_password_guest` langkah 4 (`/update-password.html`: OE tanpa nginx 200, Karat dan oracle hidup 301, artefak OE); `www/update_password_*` dan `read/auth/verify_password` juga lulus terhadap oracle hidup (penjaga counter/seed 95 entri tetap). `get_applicable_for_doctype_list` kini juga method langsung (`misc/user_permission.rs`, badan query kustom S15 `search::queries::QUERIES`; dulu 501 lewat `/api/method`). S-WWW-12 bagian (a) dihapus dari registri | selesai | `d4aba10` |
| Kasus User Permission `crates/karat-http/tests/perm_two_appstate.rs` (syarat selesai S18, plan 2c, K-M5-31/K-M5-35): `s18_user_permission_controller_lintas_proses` (System Manager uji di A: `frappe.client.insert` User Permission, `add_user_permissions`, `frappe.client.delete`, `clear_user_permissions`; request pertama B dan A lewat sesi target sudah memakai daftar KT Simple yang benar) dan `s18_user_permission_serentak_di_bawah_beban` (pola beban G2D-1: empat task GET sesi target di B selama A menyisipkan/menghapus User Permission; `S18_UP_ITER`, bawaan 6). Memakai `S17Env`/`G2D1_LOCK`; jejak Version dan Deleted Document User Permission dibuang `s18_cleanup`. DB `karat_m5s18`: 0 dari 12 dan 0 dari 40 (`S18_UP_ITER=20`, 29.763 request beban) perubahan basi; biner penuh 8/8 lulus (55,7 detik) | selesai | `9b2a5f6` |

| Spec acceptance 2 `e2e/tests/desk-user-role.spec.ts` (a-f) dan `e2e/tests/desk-my-settings.spec.ts` (K-G2-8), keduanya `@M5`, proyek `desk`. Diperbaiki sesudah run 18 Des: nama unik per percobaan (bukan per muatan modul, supaya `--repeat-each`/retry tidak bertabrakan), `openMySettings` membuka list KT Simple dan hanya mencocokkan akhir path (router v16 `/desk/kt-sidebar/kt-simple`), data dialog dari respons `get_value` dialog sendiri (oracle/OE dan Karat sama: role `Desk User` hanya `select` atas User, jadi dari 25 field hanya `full_name`; panel Profile kosong dan switch mulai mati), switch diklik lewat `.switch-visual` (`controls/switch.js`), `roles` user terbatas `[]` (bukan `undefined`), pembersihan user tes 2 per percobaan. OE `s18` (DB baru dari snapshot): `--repeat-each=3` **9/9 lulus** (2,6 menit). Karat dua proses 19318/19418 + worker atas `karat_m5s18` (dipulihkan dari pristine): `desk-my-settings` **2/2 lulus** dengan biner HEAD `3ab7dd9`; `desk-user-role` dengan biner HEAD gagal **hanya** di pemeriksaan galat console A (`Cannot read properties of undefined (reading 'all_modules')`, `savedocs` tanpa `__onload`, permintaan 2 handoff-s17 ke S20/ORCH) sesudah langkah a-e lulus; dengan patch lokal permintaan 2 itu (tidak di-commit) kedua spec `--repeat-each=3` **9/9 lulus** (2,7 menit), 0 respons 5xx, 0 baris `Karat M1:` di log A, B, worker. Latensi bagian "Cara uji" | selesai (bergantung permintaan 4) | (commit ini) |
| Bukti ulang skenario 18 Des (biner HEAD `3ab7dd9`, OE `s18` DB baru + worker OE, Karat 19318 + `karat worker`, `DIFFTEST_RESET=all`, pristine `karat_m5s18_pristine`): self-check OE 13/14 lulus, `write/user/add_role_then_login` gagal di dbdiff karena urutan token `<TSn>` Contact (job `create_contact` selesai sebelum atau sesudah langkah berikutnya). Tiga skenario yang menyisipkan User (`add_role_then_login`, `password_weak`, `clear_session_own`) kini punya langkah "Contact dari job create_contact" dengan `db_check` `settle` (pola `write/user/insert_minimal` S17), sehingga antrean job kedua sisi ditunggu sebelum langkah berikutnya: self-check `--repeat 2` 6/6. OE vs Karat 12/14 lulus; `www/update_password_{guest,user}` gagal hanya karena artefak OE: `window.socketio_port` 19918 (OE dinyalakan dengan `SANDBOX_SOCKETIO_PORT`, sejak G2-fix-c ditulis ke config OE; oracle hidup 9000) dan langkah 4 `/update-password.html` (OE tanpa nginx 200, Karat dan oracle hidup 301). HTML ketiga varian guest OE dan Karat identik sesudah `socketio_port` dan `sitename` disamakan | selesai | (commit ini) |

### Lanjutan kedua (catatan orchestrator, 18 Des 2026 ±10.00 WIB)

Agen lanjutan sebelumnya terhenti 16 Des ±10.30 WIB karena batas pemakaian mingguan, bukan karena galat kode. Catatan
lanjutan 16 Des di prompt sudah basi untuk butir "commit terakhir" dan "perubahan belum di-commit"; pakai catatan ini.
Orchestrator sudah mematikan proses Karat dan worker yatim, loop heartbeat, serta OE s16 dan s18 (lewat
`oracle-sandbox.sh down`). Tidak ada penahan res-lock, dan oracle hidup tidak tersentuh (`verify-v5` 0). Keputusan
user K-M5-39..42 ada di `d920828`. S18: commit terakhirmu `9b2a5f6`. Perubahan belum di-commit milik pendahulumu: spec
baru `e2e/tests/desk-user-role.spec.ts` dan `e2e/tests/desk-my-settings.spec.ts`. Periksa, uji, lalu commit.
Lingkungan: worktree `target/wt-s18`, DB `karat_m5s18`, `karat_m5s18_oe`, `karat_m5s18_pristine`, direktori OE
`target/oe/s18` (OE sudah berhenti).

## Permintaan ke tahap lain dan ORCH

1. **S17 (`crates/karat-auth/src/login.rs`, hunk S17/S20):** `frappe.local.login_manager.login_as(user)`
   (`frappe/auth.py:LoginManager.login_as` 364-366 -> `post_login`) belum punya fungsi publik. Endpoint
   `update_password` (cabang `key` dan `old_password`, `user.py:update_password` 1129-1182) memanggilnya sesudah
   password diganti; `impersonate` S17 butuh bentuk yang sama (`login_as(user, session_end, audit_user)`). Usul
   signature: `pub async fn login_as(ctx: &mut Ctx, user: &str) -> FrappeResult<()>` (atau dengan `session_end`/
   `audit_user` opsional) yang memakai `LoginManager` di `ctx.ext` (atau bawaan) lalu `post_login`. Sampai fungsi itu
   ada, `update_password` tetap tidak terdaftar (S-HTTP-02) dan skenario `write/auth/update_password_old` serta
   `www/update_password_*` cabang sukses menunggu. **Terjawab** S17 `4a0c2a9`: `karat_auth::login::login_as(ctx, user,
   session_end, audit_user)`.
2. **ORCH (selesai, `ce8da3e`):** baris owners hunk `crates/karat-desk/src/www/template_page.rs` untuk varian
   `Ported::UpdatePassword`.
3. **S17 (`crates/karat-auth/src/login.rs`):** jadikan `should_run_2fa(ctx, user)` publik (mis. `pub async fn
   should_run_2fa`). `account.rs:update_password` memakai salinan predikat yang sama (`twofactor.py:should_run_2fa`
   45-68, 110-125) karena `login.rs` bukan path S18; sesudah fungsi itu publik, salinan dihapus (tidak mendesak,
   perilaku sama).
4. **S20 atau ORCH (`crates/karat-desk/src/form/save.rs`), menguatkan permintaan 2 handoff-s17 (K-M5-8):**
   `savedocs` memanggil `load::run_onload_dispatch(ctx, &mut st)` sebagai ganti `load::run_onload(&mut st.doc)`
   (`frappe/desk/form/save.py:savedocs` -> `frappe/desk/form/load.py:run_onload`). **Acceptance 2 di Karat terhalang
   ini**: `desk-user-role` langkah c dan d menyimpan form User yang sudah memuat editor modul, `refresh` user.js lalu
   memanggil `frm.module_editor.show()` (`public/js/frappe/module_editor.js`) yang membaca
   `frm.doc.__onload.all_modules` -> galat console di A dan spec gagal di pemeriksaan `errorsA` (M5-D2: nol galat
   console). Langkah a-e sendiri lulus. Dengan patch empat baris handoff-s17 diterapkan lokal di worktree S18 (biner
   `3ab7dd9` + patch), kedua spec `--repeat-each=3` 9/9 lulus. Tidak ada perubahan spec yang diperlukan sesudah patch
   masuk.

## 1. Antarmuka nyata

Diisi selama tahap.

## 2. Cara uji

Diisi selama tahap.

## 3. Skenario

Diisi selama tahap.

## Registri

Diisi selama tahap.

## Notice

Diisi selama tahap.

## Upstream map

Diisi selama tahap.

## Ukuran dibanding plan bagian 8

Diisi selama tahap.

## Lingkungan

Diisi selama tahap.
