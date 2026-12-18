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
| Spec acceptance 2 `e2e/tests/desk-user-role.spec.ts` (a-f) dan `e2e/tests/desk-my-settings.spec.ts` (K-G2-8), keduanya `@M5`, proyek `desk`. Diperbaiki sesudah run 18 Des: nama unik per percobaan (bukan per muatan modul, supaya `--repeat-each`/retry tidak bertabrakan), `openMySettings` membuka list KT Simple dan hanya mencocokkan akhir path (router v16 `/desk/kt-sidebar/kt-simple`), data dialog dari respons `get_value` dialog sendiri (oracle/OE dan Karat sama: role `Desk User` hanya `select` atas User, jadi dari 25 field hanya `full_name`; panel Profile kosong dan switch mulai mati), switch diklik lewat `.switch-visual` (`controls/switch.js`), `roles` user terbatas `[]` (bukan `undefined`), pembersihan user tes 2 per percobaan. OE `s18` (DB baru dari snapshot): `--repeat-each=3` **9/9 lulus** (2,6 menit). Karat dua proses 19318/19418 + worker atas `karat_m5s18` (dipulihkan dari pristine): `desk-my-settings` **2/2 lulus** dengan biner HEAD `3ab7dd9`; `desk-user-role` dengan biner HEAD gagal **hanya** di pemeriksaan galat console A (`Cannot read properties of undefined (reading 'all_modules')`, `savedocs` tanpa `__onload`, permintaan 2 handoff-s17 ke S20/ORCH) sesudah langkah a-e lulus; dengan patch lokal permintaan 2 itu (tidak di-commit) kedua spec `--repeat-each=3` **9/9 lulus** (2,7 menit), 0 respons 5xx, 0 baris `Karat M1:` di log A, B, worker. Latensi bagian "Cara uji" | selesai (bergantung permintaan 4) | `2655311` |
| Bukti ulang skenario 18 Des (biner HEAD `3ab7dd9`, OE `s18` DB baru + worker OE, Karat 19318 + `karat worker`, `DIFFTEST_RESET=all`, pristine `karat_m5s18_pristine`): self-check OE 13/14 lulus, `write/user/add_role_then_login` gagal di dbdiff karena urutan token `<TSn>` Contact (job `create_contact` selesai sebelum atau sesudah langkah berikutnya). Tiga skenario yang menyisipkan User (`add_role_then_login`, `password_weak`, `clear_session_own`) kini punya langkah "Contact dari job create_contact" dengan `db_check` `settle` (pola `write/user/insert_minimal` S17), sehingga antrean job kedua sisi ditunggu sebelum langkah berikutnya: self-check `--repeat 2` 6/6. OE vs Karat 12/14 lulus; `www/update_password_{guest,user}` gagal hanya karena artefak OE: `window.socketio_port` 19918 (OE dinyalakan dengan `SANDBOX_SOCKETIO_PORT`, sejak G2-fix-c ditulis ke config OE; oracle hidup 9000) dan langkah 4 `/update-password.html` (OE tanpa nginx 200, Karat dan oracle hidup 301). HTML ketiga varian guest OE dan Karat identik sesudah `socketio_port` dan `sitename` disamakan | selesai | `2b900c0` |
| Handoff lengkap (bagian 1-9), prosedur jendela G3 (bagian 3), permintaan registri S-AUTH-13 ke G3, cek akhir di HEAD `b4b12a4` (unit S18 lulus, `perm_two_appstate` 8/8, clippy tiga crate bersih; `fmt` gagal di `karat-difftest/src/main.rs` dan `stub_registry` gagal termasuk satu baris S18 yang menunggu teks G3), pembersihan | selesai | `52bfa72` |
| Lanjutan ketiga (18 Des, HEAD `52bfa72`): `crates/karat-desk/src/form/save.rs:savedocs` masih memanggil `load::run_onload(&mut st.doc)` (baris 150), jadi permintaan 4 belum masuk; handoff S20 (`574830d`) ditutup tanpa butir ini. Kode yang berubah sejak biner bukti `3ab7dd9` hanya `crates/karat-cli` (S21 backup/restore), sehingga hasil Karat dua proses dengan patch lokal (9/9) tetap berlaku. Tidak ada build atau run ulang karena swap host hampir penuh (7,7 dari 8 GB). Lingkungan S18 bersih: tanpa worktree, DB, user DB, sites, kunci Redis, atau penahan res-lock. Satu-satunya syarat selesai yang tersisa: run ulang `desk-user-role` dan `desk-my-settings` `TARGET=karat` dua proses `--repeat-each=3` sesudah S20/ORCH memasukkan permintaan 4 | permintaan 4 masuk `1ca9353` (K-M5-43); **ditutup G3 langkah (2), 18 Des 21.03 WIB**: `desk-user-role` dan `desk-my-settings` `TARGET=karat` dua proses (A 19530, B 19535, `karat worker`; biner HEAD `d72d59e`, `KARAT_MILESTONE=M5`) `--repeat-each=3` **9/9 lulus**, 0 baris `Karat M1:` dan 0 respons 5xx di log A, B, worker; latensi `eventually` revoke 34-38 ms, grant 53-61, cabut role 12-15, User Permission REST 14-18, `frappe.defaults` B 72-95, nonaktifkan 9-10, realtime 0-1 (rincian handoff-wave3) | `7a808e6`, G3 |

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
   **Status 18 Des 2026 (ORCH pra-G3): masuk `1ca9353` (K-M5-43, [decisions.md](decisions.md))**, patch empat baris
   apa adanya. Bukti acceptance 2 Karat dua proses (`desk-user-role`, `desk-my-settings` `TARGET=karat`
   `--repeat-each=3`) dijalankan G3 langkah (2), bukan agen S18.

## 1. Antarmuka nyata

Tidak ada signature baru di `docs/m5/interfaces.md`; semua yang di bawah dipakai lewat registri method/controller.

- `karat_doc::user_permission` (`crates/karat-doc/src/user_permission.rs`, `user_permission.py`): `DOCTYPE`,
  `EVENTS` (`Validate`, `OnUpdate`, `OnTrash`), `REALTIME_EVENT` = `"update_user_permissions"`,
  `UserPermissionController`, `register(&mut ControllerRegistry)` (baris registrasi di `karat-doc/src/controller.rs`).
  `validate` = `validate_user_permission` (duplikat; filter `""` = `IS NULL OR ''`) + `validate_default_permission`
  (`is_default` ganda: pesan dengan tautan Desk); `on_update`/`on_trash` = `hdel user_permissions <user>` sebelum
  commit, realtime `update_user_permissions` after-commit ke user itu, dan `clear_user_cache` diulang sesudah commit
  dan sesudah rollback (M5-D11 a). Permission Log semua field lewat jalur log bersama (S15).
- `crates/karat-desk/src/misc/user_permission.rs` (S15 gel. 2, S18 gel. 3): method
  `frappe.core.doctype.user_permission.user_permission.{get_current_user_permissions, get_user_permission_list,
  check_applicable_doc_perm, clear_user_permissions, add_user_permissions, get_applicable_for_doctype_list}`.
  `clear_user_permissions` = `DELETE` langsung + `frappe.clear_cache()` (`clear_site_cache`, M5-D11 b) dan
  pengulangan `clear_user_cache` sesudah commit; `add_user_permissions` mengikuti `user_permission.py:
  add_user_permissions` (`apply_to_all_doctypes`, `applicable_doctypes`, `is_default`, `hide_descendants`).
  `get_applicable_for_doctype_list` method langsung memakai badan query kustom S15 (`search::queries::QUERIES`).
- `crates/karat-desk/src/user_admin/account.rs` (`user.py`, `session_default_settings.py`): method
  `frappe.core.doctype.user.user.{change_password, update_password, verify_password, generate_keys, reset_password
  (rate limit `get_password_reset_limit`), set_first_password (rate limit), clear_session (rate limit 10/jam POST),
  switch_theme}` dan `frappe.core.doctype.session_default_settings.session_default_settings.
  set_session_default_values`. Publik untuk tahap lain: `MAX_PASSWORD_SIZE` (512), `RESET_PASSWORD_MSG`, dan
  `login_manager_check_password(ctx, user, pwd: &Json)` (`auth.py:LoginManager.check_password`: cocok ->
  `delete_login_failed_cache`; tidak cocok -> `LoginManager.fail` 401 + Activity Log `Failed`). `update_password`
  memakai `karat_auth::login::login_as` (S17 `4a0c2a9`) dan salinan predikat `twofactor.py:should_run_2fa`
  (permintaan 3).
- `crates/karat-desk/src/www/update_password.rs`: `get_context(ctx, c)` untuk varian `Ported::UpdatePassword` di
  `www/template_page.rs` (hunk S18, `ce8da3e`); template `frappe/www/update-password.html` dirender dari source app
  (`var/apps`), tanpa template salinan di `crates/karat-desk/templates/`.

## 2. Cara uji

Uji crate (DB pribadi dari snapshot v5; worktree `target/wt-s18`, `CARGO_TARGET_DIR=target/wt-s18-target`,
`CARGO_BUILD_JOBS=2`):

```text
KARAT_DB=karat_m5s18 KARAT_SITES_DIR=var/sites-karat_m5s18 scripts/karat-env.sh
export KARAT_TEST_SITES=$PWD/var/sites-karat_m5s18 KARAT_TEST_REDIS=redis://127.0.0.1:6320 KARAT_DB_MAX_CONNECTIONS=4
cargo test -p karat-doc --lib user_permission                                       # 5 lulus
cargo test -p karat-desk --lib -- user_admin::account misc::user_permission www::update_password   # 4 lulus
cargo test -p karat-http --test perm_two_appstate      # 8/8 lulus (49,9 dtk), termasuk s18_*; S18_UP_ITER=20 beban panjang
```

Hasil 18 Des 2026 di HEAD `b4b12a4`: ketiga perintah lulus; `cargo clippy -p karat-doc -p karat-desk -p karat-http
--all-targets -- -D warnings` bersih. `cargo fmt --all --check` gagal hanya di `crates/karat-difftest/src/main.rs`
(bukan path S18). `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` gagal; satu baris milik S18
(lihat "Registri"), sisanya berkas S17/S19.

Skenario (OE, prosedur [handoff-s02.md](handoff-s02.md) "Prosedur OE terbukti"; worker kedua sisi karena job
`create_contact` dan `reset_password`):

```text
export SANDBOX_STAGE=s18 SANDBOX_DB=karat_m5s18_oe SANDBOX_HTTP_PORT=19718 SANDBOX_REDIS_PORT=19818
scripts/oracle-sandbox.sh serve > oe.env; eval "$(grep '^export ' oe.env)"; scripts/oracle-sandbox.sh worker
# heartbeat <= 5 menit selama dipakai; tanpa SANDBOX_SOCKETIO_PORT supaya window.socketio_port OE sama dengan oracle
bash -c 'source scripts/harness.sh; ensure_pristine_db karat_m5s18_pristine'
KARAT_BIND=127.0.0.1:19318 KARAT_SITES=var/sites-karat_m5s18 karat serve &   KARAT_SITES=var/sites-karat_m5s18 karat worker &
ONLY="--only-exact read/auth/update_password_guest --only-exact read/auth/verify_password \
  --only-exact write/auth/change_password --only-exact write/auth/update_password_old \
  --only-exact write/auth/rate_limit_reset_password --only-exact write/user/add_role_then_login \
  --only-exact write/user/password_weak --only-exact write/user/self_settings --only-exact write/user/generate_keys \
  --only-exact write/user/clear_session_own --only-exact write/user_permission/insert_validate \
  --only-exact write/user_permission/list_dialog --only-exact www/update_password_guest \
  --only-exact www/update_password_user"
DIFFTEST_RESET=all DIFFTEST_PRISTINE_DB=karat_m5s18_pristine DIFFTEST_ADMIN_DB=mysql://root:karat-oracle@127.0.0.1:3320 \
  DIFFTEST_KARAT_SITES=var/sites-karat_m5s18 karat-difftest --self-check $ONLY
# OE vs Karat: tambah DIFFTEST_KARAT_URL=http://127.0.0.1:19318
#   DIFFTEST_KARAT_DB=mysql://root:karat-oracle@127.0.0.1:3320/karat_m5s18, tanpa --self-check
scripts/oracle-sandbox.sh down --drop
```

Spec acceptance 2 (Playwright, slot `res-lock playwright`):

- Karat dua proses (pola `scripts/e2e-karat.sh` tanpa build/FORCE): pulihkan `karat_m5s18` dari pristine
  (`DIFFTEST_PRISTINE_DB=karat_m5s18_pristine` diekspor **sebelum** `source scripts/harness.sh`, lalu
  `restore_karat_db`), nyalakan `karat serve` A `KARAT_BIND=127.0.0.1:19318,[::1]:19318`, B `127.0.0.1:19418,[::1]:19418`
  (`karat.localhost` resolve ke `::1`, D-10) dan satu `karat worker`, lalu
  `cd e2e && TARGET=karat KARAT_URL=http://karat.localhost:19318 KARAT_URL_B=http://karat.localhost:19418
  E2E_KARAT_DB=karat_m5s18 KARAT_MILESTONE=M5 npx playwright test --project=desk tests/desk-user-role.spec.ts
  tests/desk-my-settings.spec.ts`; periksa `grep -c 'Karat M1:'` dan status 5xx di log A, B, worker.
- OE: `cd e2e && TARGET=oracle E2E_TARGET_KIND=oe ORACLE_URL=http://oracle.localhost:19718 npx playwright test
  --project=desk <spec>` (OE tanpa socket.io satu origin: langkah realtime `desk-user-role` e dilewati dengan anotasi
  `catatan`, bagian API tetap diperiksa).
- Latensi: anotasi `eventually` di laporan JSON (`E2E_JSON_REPORT`, dibaca `scripts/report/ci-stats.py acceptance`
  baris `acceptance:2`). Cap waktu sisi server (M5-D11 e) dihitung dari log JSON `karat serve`: akhir request A
  `permission_manager.update`/`savedocs` (baris span `request` dicatat sesudah respons, jadi sesudah commit) dibanding
  mulai request B berikutnya ke `/api/resource/KT%20Restricted` (`timestamp - duration_ms`). Skrip analisis kecil
  dipakai di scratch S18 (tidak di-commit); bila gerbang ingin angka otoritatif, analisis yang sama bisa ditambah ke
  `scripts/report/ci-stats.py` jenis `log` (pemilik S3/S24).

Hasil 18 Des 2026 (informatif, host bersama):

| Run | Hasil | Latensi `eventually` (ms) | Sisi server (ms) |
| --- | --- | --- | --- |
| OE `s18` `--repeat-each=3` kedua spec | 9/9 lulus (2,6 menit) | revoke 46, grant 105, cabut role 19, User Permission 13, nonaktifkan 13 (run tunggal) | - |
| Karat HEAD `3ab7dd9` `desk-my-settings` | 2/2 lulus | - | - |
| Karat HEAD `3ab7dd9` `desk-user-role` | gagal di `errorsA` (permintaan 4) sesudah a-e lulus | revoke 34, grant 53, cabut role 14, User Permission REST 18, realtime 1, `frappe.defaults` B 102 | - |
| Karat `3ab7dd9` + patch lokal permintaan 4, `--repeat-each=3` kedua spec | 9/9 lulus (2,7 menit), 0 5xx, 0 `Karat M1:` (A, B, worker) | revoke 34-79, grant 52-53, cabut role 13-14, User Permission REST 18-19, realtime 0-1, `frappe.defaults` B 64-102, nonaktifkan 11 | request B pertama sesudah commit A sudah benar di semua langkah: revoke +72..+79, grant +73..+86, cabut role (savedocs) +187..+188 (jarak ke request B berikutnya; tunda invalidasi lebih kecil dari itu) |

## 3. Skenario

| Skenario | Isolasi | Status (18 Des, biner HEAD `3ab7dd9`) |
| --- | --- | --- |
| `read/auth/update_password_guest` | shared | self-check OE dan OE vs Karat lulus; oracle hidup lulus 16 Des (`d4aba10`) |
| `read/auth/verify_password` | shared | self-check OE dan OE vs Karat lulus; oracle hidup lulus 16 Des |
| `write/auth/change_password` | reset | self-check OE dan OE vs Karat lulus |
| `write/auth/update_password_old` | reset | lulus (dua 500 tiruan oracle: tanpa `key`/`old_password` `KeyError`, password kosong `AttributeError`) |
| `write/auth/rate_limit_reset_password` | reset | lulus |
| `write/user/add_role_then_login` | reset | lulus; langkah settle Contact ditambah `2b900c0` (self-check `--repeat 2`) |
| `write/user/password_weak` | reset | lulus; langkah settle Contact ditambah `2b900c0` |
| `write/user/self_settings` | reset | lulus |
| `write/user/generate_keys` | reset | lulus |
| `write/user/clear_session_own` | reset | lulus; langkah settle Contact ditambah `2b900c0` |
| `write/user_permission/insert_validate` | reset | lulus |
| `write/user_permission/list_dialog` | reset | lulus |
| `www/update_password_guest` | shared | self-check OE lulus; OE vs Karat langkah 1-3 gagal hanya karena `window.socketio_port` OE 19918 (OE dinyalakan dengan `SANDBOX_SOCKETIO_PORT`), langkah 4 artefak OE tanpa nginx (200 vs 301); HTML OE dan Karat identik sesudah port dan `sitename` disamakan; oracle hidup lulus 16 Des |
| `www/update_password_user` | shared | sama dengan atas (artefak `socketio_port`); oracle hidup lulus 16 Des |

### Jendela G3 (oracle hidup berpemulihan)

Run oracle hidup yang menulis hanya di jendela G3 (M5-D5 c; penjaga counter Playwright menolak run yang menambah
Custom DocPerm). Agen tahap tidak menjalankan run oracle hidup sesi ini (lihat "Lingkungan").

1. Skenario `reset` (10): `write/auth/{change_password,update_password_old,rate_limit_reset_password}`,
   `write/user/{add_role_then_login,password_weak,self_settings,generate_keys,clear_session_own}`,
   `write/user_permission/{insert_validate,list_dialog}`. Self-check oracle hidup lalu oracle vs Karat gerbang
   (`DIFFTEST_RESET=all`, worker Karat menyala). Di OE: 22 reset, badan ±40 dtk; di oracle hidup perkiraan ±2-3 menit.
   `rate_limit_reset_password` menulis kunci rate limit `reset_password` di Redis cache oracle: pemulihan oracle
   (FLUSHALL redis-cache di `restore_oracle`) sesudahnya wajib.
2. Skenario shared (4): `read/auth/{update_password_guest,verify_password}`, `www/update_password_{guest,user}` (boleh
   di luar jendela lewat runner biasa; lulus oracle hidup 16 Des).
3. Spec: `scripts/e2e-oracle-local.sh --project=desk tests/desk-user-role.spec.ts tests/desk-my-settings.spec.ts` di
   dalam jendela (`KARAT_ORACLE_WINDOW` aktif, `CI=1` boleh) supaya `requireRestoredRun` tidak melewati tes; ±1,5
   menit. Tes 1 `desk-my-settings` (user_limited, tanpa tulis selain login) aman di luar jendela. `desk-user-role`
   menulis Role, User, Custom DocPerm (KT Restricted), User Permission; `finally` menghapus User Permission dan
   `permission_manager.reset` KT Restricted, Role/User dibiarkan sampai pemulihan.
4. Sesudahnya `restore_oracle` + `verify-v5` 0. Total perkiraan jendela S18: ±5-6 menit di luar pemulihan.
5. Karat di gerbang: `desk-user-role` baru lulus sesudah permintaan 4 masuk (tanpa itu gagal di galat console A).
   Permintaan 4 masuk `1ca9353` (K-M5-43); G3 membuktikan kedua spec `TARGET=karat` dua proses `--repeat-each=3` 9/9
   lulus (18 Des 21.03, handoff-wave3).

## Registri

- S-WWW-12: bagian (a) `/update-password` dihapus dari registri (`d4aba10`), sisa (b)-(d) tetap.
- **Permintaan ke G3 (teks registri S-AUTH-13, plan bagian 4.1 "S17, S18; teks G3"):** kolom Lokasi S-AUTH-13 perlu
  menyebut `crates/karat-desk/src/user_admin/account.rs` (`password_reset_mail`: dua komentar `STUB S-AUTH-13`), dan
  kolom perilaku ditambah: "`reset_password` cabang user aktif: email reset password dengan `reset_password_template`
  (Email Template) atau bila Email Account keluar ada (`User.password_reset_mail` -> `frappe.sendmail(now=True)`):
  D-4; tanpa Email Account keluar `OutgoingEmailError` nyata". Tanpa itu `KARAT_STUB_GATE=M4 cargo test -p karat-cli
  --test stub_registry` gagal dengan baris `S-AUTH-13: crates/karat-desk/src/user_admin/account.rs memuat STUB
  S-AUTH-13 tetapi tidak di kolom Lokasi` (baris S17 serupa: `impersonate.rs`, `user/update.rs`). S18 tidak mengedit
  baris itu (owners.tsv S18 hanya hunk S-WWW-12).
- S-DOC-12 (teks G3 dari handoff): controller User Permission kini `Ported` (`user_permission.py` `validate`,
  `on_update`, `on_trash`); keluarkan User Permission dari daftar controller `Unported` bila masih tercantum.
- S-HTTP-02: tidak ada method S18 yang masih 501; `update_password` terdaftar sejak `a77a5e6`.
- Tidak ada stub atau deviasi baru dari S18. Perilaku upstream yang ditiru dan perlu diketahui: `client.py:get_value`
  untuk role `Desk User` (`select` atas User) hanya memberi `full_name` dari 25 field dialog My Settings, jadi panel
  Profile kosong dan switch mati untuk user non-System Manager, juga untuk dirinya sendiri (oracle/OE dan Karat sama).

## Notice

Tidak ada dependency atau aset pihak ketiga baru. Kekuatan password memakai `karat-zxcvbn` S6 (lisensi data K-M5-41);
template `/update-password` dirender dari source Frappe (MIT, sudah di `THIRD_PARTY_NOTICES.md`).

## Upstream map

Baris untuk `docs/upstream-map.md` (penyunting G3/S24):

| Upstream | Karat |
| --- | --- |
| `frappe/core/doctype/user_permission/user_permission.py` (`UserPermission.validate`, `on_update`, `on_trash`, `validate_user_permission`, `validate_default_permission`) | `crates/karat-doc/src/user_permission.rs` |
| `user_permission.py` `add_user_permissions`, `clear_user_permissions`, `get_applicable_for_doctype_list` (S18), `get_user_permissions`, `get_user_permission_list`, `check_applicable_doc_perm` (S15) | `crates/karat-desk/src/misc/user_permission.rs` |
| `frappe/core/doctype/user/user.py` `change_password`, `update_password`, `_get_user_for_update_password`, `reset_user_data`, `verify_password`, `generate_keys`, `reset_password`, `get_password_reset_limit`, `set_first_password`, `clear_session`, `switch_theme`; `frappe/auth.py:LoginManager.check_password`; `frappe/core/doctype/session_default_settings/session_default_settings.py:set_session_default_values` | `crates/karat-desk/src/user_admin/account.rs` |
| `frappe/www/update-password.py:get_context` + `update-password.html` | `crates/karat-desk/src/www/update_password.rs`, varian `Ported::UpdatePassword` di `www/template_page.rs` |

## Ukuran dibanding plan bagian 8

Plan: kode 1.200-1.600, uji 700-900, skenario ±12 + 2 spec. Nyata (baris berkas, termasuk komentar): kode
±1.390 (`user_permission.rs` doc 214, tambahan `misc/user_permission.rs` ±340, `account.rs` 772, `update_password.rs`
51, registrasi ±10); uji ±395 (unit di modul ±121, `perm_two_appstate.rs` S18 274), di bawah rencana karena jalur
HTTP diuji lewat 14 skenario (1.178 baris YAML, rencana ±12) dan 2 spec (767 baris).

## Lingkungan

- Sesi lanjutan 18 Des 2026 14.25-15.10 WIB. Memori host ketat (swap ±8 dari 8 GB terpakai sepanjang sesi,
  MemAvailable 9-11 GB); build dengan `CARGO_BUILD_JOBS=2`, satu build/uji besar sekaligus, OE dan Karat dimatikan
  sesudah dipakai.
- **Izin ditolak (auto mode):** run Playwright `scripts/e2e-oracle-local.sh` terhadap oracle hidup (kedua spec; hanya
  tes 1 `desk-my-settings` yang akan berjalan, sisanya `requireRestoredRun`) ditolak pemeriksa otomatis. Tidak dicari
  jalan lain; run oracle hidup diserahkan ke jendela G3 (bagian 3).
- OE `s18` dinyalakan dengan DB baru dari snapshot (`DROP DATABASE karat_m5s18_oe` lalu `serve`), worker OE, penjaga
  detak; dimatikan `down --drop` (slot `oe` dilepas, DB dan user DB dihapus). Slot `playwright` lewat `res-lock run`.
- Karat hanya di 19318/19418 (+ worker) atas `karat_m5s18`/`var/sites-karat_m5s18`, biner salinan di
  `target/wt-s18-target/run/` (disk `/home`).
- Patch lokal permintaan 4 (`save.rs`) hanya pernah ada di worktree `target/wt-s18` untuk pembuktian, sudah
  dikembalikan (`git -C target/wt-s18 checkout -- crates/karat-desk/src/form/save.rs`); tidak ada di tree utama.
- **Pembersihan akhir (15.08 WIB):** tidak ada proses Karat/worker/Playwright/penjaga detak S18; tidak ada container
  `karat-m5-s18-*`; slot `res-lock` bebas semua; `flush_karat_redis karat_m5s18` (24 kunci); DB `karat_m5s18`,
  `karat_m5s18_pristine`, `karat_m5s18_oe` dan user DB `karat_m5s18`/`karat_m5s18_oe` (`@'%'`, `@'10.0.2.1'`)
  di-DROP; `var/sites-karat_m5s18` dan `target/oe/s18` dihapus; worktree `target/wt-s18` (`git worktree remove`) dan
  `target/wt-s18-target` (6,4 GB, termasuk salinan biner) dihapus. Oracle hidup tidak disentuh (tidak ada dokumen
  `e2e-`/`research-m5-` S18, tidak ada sesi login). Scratch `m5-s18/` berisi log, laporan JSON, jejak Playwright
  kegagalan, dan skrip kecil (tanpa biner, tanpa rahasia nyata); penghapusan jejak di scratch ditolak izin, dibiarkan.
  `df -h /home` 66 GB bebas, `/` 11 GB bebas.
- Agen S18 berikutnya: `KARAT_DB=karat_m5s18 KARAT_SITES_DIR=var/sites-karat_m5s18 scripts/karat-env.sh` dan
  `ensure_pristine_db karat_m5s18_pristine` membuat ulang DB dalam ±1 menit.
