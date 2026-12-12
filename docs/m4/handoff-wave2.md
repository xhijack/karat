# Serah terima gelombang 2 M4 (gerbang G2)

Agen gerbang G2, 12 Desember 2026. Port 18520 (proses kedua 18521), DB `karat_m4g2` (dibersihkan di akhir). Acuan:
[plan.md](plan.md) bagian 3.3 baris G2, M4-D3 (gerbang flake), M4-D4 (a), M4-D20, dan M4-D22. Percobaan G2 pertama
(12.15–12.52 WIB) mati karena batas pemakaian akun; agen G2 lanjutan meneruskannya di jendela oracle yang sama
(`G2-wave2`, token `w20261212T051916-4168216-958829476`, diambil alih lewat `oracle_window_token`, adendum ORCH 13.10
WIB).

Dokumen ini merangkum gelombang 2 (S5b, S6b, S8, S10, S12, S13, ditambah G1-fix) dan hasil G2. Rincian lengkap per
tahap tetap ada di `handoff-<tahap>.md`. Review adversarial gelombang 2 tidak dijalankan G2 (orchestrator yang
menjalankannya).

## 1. Syarat lanjut G2

| Syarat (plan 3.3) | Hasil |
| --- | --- |
| `KARAT_MILESTONE=M3 scripts/ci.sh full` lulus | **Lulus pada percobaan pertama**, `23909e3`, stempel `20261212T061211Z`, "ci: LULUS untuk 23909e3" (bagian 3.5). Aturan ulang K-G1-4 tidak dipakai. Commit sesudahnya hanya dokumen dan spec E2E (`c3e1f1c`, `b1f32ec`, handoff) |
| S-BOOT-01..13 hilang dari `docs/stubs.md` dan kode | **Ya.** Dihapus S6b `7ac5474`. Sisa teks hanya literal uji parser `karat-cli/tests/stub_registry.rs` (`stub_ids("// STUB S-BOOT-11, S-BOOT-12")`) dan satu komentar sejarah `karat-desk/tests/boot_db.rs:402`; komentar basi lain dibersihkan `27b543c` |
| `write/api/csrf_user_desk` lulus | **Ya**, `LULUS` di `difftest:self-check` dan `difftest:oracle-vs-karat` CI `20261212T061211Z` (skenario berlabel M4, dijalankan dalam mode laporan) |
| Tidak ada hasil berbeda antar-ulangan yang belum punya pemilik | **Ya.** Skenario M4 `--self-check --repeat 3` berpemulihan: percobaan pertama 277/282 (lima kegagalan dari dua sebab harness, diperbaiki `4c04f49`, pemilik G2), ulangan di HEAD **282/282**. Spec @M4 `--repeat-each=3`: oracle 30/30 (dua run), Karat 24/30 dengan enam kegagalan yang sama di setiap ulangan (dua spec, sebab tunggal hook izin File, pemilik S11). Bagian 3.3 |

Pemeriksaan awal (langkah 0–1), agen lanjutan:

- tree hanya memuat WIP G2 sendiri dari percobaan pertama (13 path: komentar basi S-DOC-09/S-RT-01/S-BOOT,
  `interfaces.md`, `stubs.md` S-DESK-01, `deps.md`, `difftest.md`, dua komentar YAML); diperiksa, diselesaikan, dan
  di-commit (`27b543c`, `23909e3`, `980ac67`);
- tidak ada proses `karat serve`/Playwright agen tahap; DB hanya `karat_citest`, `karat_dev`, `karat_difftest`,
  `karat_pristine`, dan `karat_m4g2`(+`_pristine`) milik G2; `var/sites-karat_m4s05` (sisa S5b) sudah tidak ada;
  Redis `karat_m4*` hanya `karat_m4g2`;
- `KARAT_STUB_GATE=M3 make check` rc 0 (78 hasil uji `ok`; termasuk `stub_registry`); `cargo deny check` ok;
  `scripts/commit-own-test.sh` 137 lulus, 0 gagal.

## 2. Commit G2

Semua lewat `scripts/commit-own.sh -s G2` (baris `G2 *` di `owners.tsv`).

| Commit | Isi |
| --- | --- |
| `b3289b7` | Registri multi-pemilik gelombang 2 (M4-D22 a): S-HTTP-02, S-DOC-12, S-PERM-01, S-DOC-08, S-DESK-07, S-DOC-15; `perm_db.rs` tanpa toleransi D-4 Comment (P2 S13) |
| `20cc5a8` | C-4: `send_login_link` tanpa `email` dijawab D-4 S-AUTH-15 (bukan 500 diam) |
| `ab8ec39` | Upstream map gelombang 2 (M4-D22 b) ke `docs/upstream-map.md` |
| `1c66a4b` | `owners.tsv`: pengecualian G1-fix untuk hunk S5b `scenarios/write/dbdiff.yaml` |
| `4c04f49` | Gerbang flake: reset `isolation: reset` menunggu antrean job oracle (`reset_jobs_settle` 60 dtk) dan nama File `generate_hash` seluruhnya angka (`normalize.rs:file_name_pair`) |
| `9ef1c19` | Verifikasi tulis C-4 dicatat di `review-g1.md` |
| `27b543c` | Rujukan basi S-DOC-09/S-RT-01/S-BOOT-01..22 di berkas tahap lain; sisa `progress`/msgprint `delete_bulk` ke S-DESK-01 (D-4+diam, S9) |
| `771ecd8` | K-G2-1: uji unit `controller.rs:status_modul_fixture_v4_plain` |
| `1446ace` | K-G2-2: spec @M4 menutup sesi login (POST logout bertoken CSRF) |
| `0b56e71` | K-G2-3: `karat-env.sh` menyalin path `node_modules` yang dirujuk Desk (ace-builds) |
| `980ac67` | K-G2-1..9 di `decisions.md`, DEV-41, S-BOOT-27..30 di ADR 0003, simpan System Settings ke M5 di S-DOC-12 |
| `23909e3` | `interfaces.md` dicocokkan dengan HEAD gelombang 2 (bagian 12 baru) |
| `c3e1f1c` | Status review G1 B-9/D-3/A-5 di `review-g1.md` |
| `a5988ff` | Draf `docs/m4/handoff-wave2.md` |
| `b1f32ec` | K-G2-2: `www-user-limited.spec.ts` menutup sesi login kedua di `afterEach` (temuan gerbang flake, bagian 3.3) |
| `5c39166` | `handoff-wave2.md`: hasil CI penuh, kerangka berjalan, proyeksi waktu CI |
| (commit ini) | `handoff-wave2.md` final: gerbang flake, langkah akhir M4-D4 (a), pembersihan |

## 3. Jendela G2 (`G2-wave2`)

Dibuka percobaan pertama 05:19:16Z (batas 14.400 detik, berakhir sendiri ±09:19Z). Semua langkah oracle eksklusif
G2 berjalan di jendela ini dengan `KARAT_ORACLE_WINDOW` yang sama.

### 3.1 Skenario `isolation: reset` gelombang 2 (langkah 2a)

Tujuh skenario (S5b 3, S6b 1, S8 2, S10 1; S12, S13, dan G1-fix tidak punya), `DIFFTEST_RESTORE=all`:

| Run | Hasil |
| --- | --- |
| Self-check oracle (`--self-check`) | 7/7 lulus, 99 PASS, 0 FAIL, 0 DEV, 0 5xx |
| Oracle vs Karat (`karat_m4g2`) | 7/7 lulus, 99 PASS, 0 FAIL, 0 DEV; log D-4 Karat 0; 5xx 0 |

Skenario: `write/desk/{dashboard_settings_create, workspace_widgets_admin, workspace_system_limited,
notification_settings_boot}`, `write/linked/cancel_all_submittable`, `desk/limited/submit_cancel`,
`write/file/orphan_shared_hash`. Tidak ada kegagalan yang dikembalikan ke pemilik.

### 3.2 Verifikasi tulis temuan review G1 (langkah 2b)

Hanya C-4 yang ditandai butuh verifikasi tulis. `POST /api/method/frappe.www.login.send_login_link` tanpa `email` 7×
dari IP yang sama ke oracle: `500 TypeError` ×5 lalu `429 RateLimitExceededError` (×2).
`frappe/rate_limiter.py:rate_limit.wrapper` menaikkan counter sebelum `frappe/www/login.py:send_login_link` melempar
`TypeError`. Putusan **CONFIRMED**; diperbaiki pilihan (a) di `20cc5a8` (`login.rs:register_web_methods`: `email`
opsional, argumen hilang dijawab D-4 S-AUTH-15 dengan log `Karat M1:`, uji unit). Dicatat di
[review-g1.md](review-g1.md) bagian 5.

### 3.3 Gerbang flake (langkah 2c, M4-D3)

Skenario M4 (94 skenario berlabel M4, `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --repeat 3`):

| Run | HEAD | Hasil | Durasi |
| --- | --- | --- | --- |
| 1 (percobaan pertama) | `1c66a4b` | 277/282 lulus; 5 gagal | 13 menit 56 detik |
| 2 (sesudah perbaikan, hanya `write/linked/` dan `write/file/`) | `4c04f49` (WIP) | 57/57 | 3 menit 10 detik |
| 3 (agen lanjutan, semua 94) | `c3e1f1c` | **282/282 lulus, 2.733 PASS, 0 FAIL, 0 DEV** | 14 menit 24 detik |

Dua sebab kegagalan run 1, keduanya di harness (tidak ada perbandingan yang dilonggarkan), diperbaiki G2 `4c04f49`:

1. Reset `isolation: reset` (`runner.rs:reset_side`) menunggu antrean RQ oracle idle paling lama 5 detik (batas settle
   dbdiff). Self-check `write/linked/cancel_all_hash` meninggalkan ±20 job `delete_dynamic_links`, sehingga reset
   `write/linked/cancel_all_submittable` sesudahnya gagal "belum idle" di ketiga ulangan. Kini
   `Options::reset_jobs_settle` 60 detik; uji `isolation_reset_waits_reset_jobs_settle`.
2. Nama File `generate_hash(10)` heksadesimal yang kebetulan seluruhnya angka (±0,9% per File) dibandingkan literal
   (`write/file/upload_limited_private#3`, `write/file/zip_unzip#4`; juga P3 handoff-s13 dan isu handoff-s10).
   `normalize.rs:file_name_pair` memasangkan nilai utuh key `name` 10 hex berhuruf dengan 10 angka; uji negatif
   `nama_file_generate_hash_negatif` dan regresi `regresi_g2_nama_file_generate_hash_seluruhnya_angka`.

Spec @M4 (`--project=www --project=desk --grep @M4 --repeat-each=3`; 10 tes × 3):

| Target | Run | Hasil |
| --- | --- | --- |
| oracle (`scripts/e2e-oracle-local.sh`) | percobaan pertama | 30/30, penjaga counter tidak bergeser |
| oracle | agen lanjutan, sesudah K-G2-2 | 30/30, penjaga counter tidak bergeser; 3 sesi `user_limited` tertinggal → `b1f32ec` (bagian 4) |
| Karat (`scripts/e2e-karat.sh`, `karat_m4g2`, 18520/18521, `KARAT_MILESTONE=M4`) | percobaan pertama | terputus di tengah (agen mati); `desk-user-perm` gagal karena ace-builds 404 (K-G2-3) |
| Karat | agen lanjutan, sesudah K-G2-3 | 24/30; gagal 3/3 `desk-attach.spec.ts` dan 3/3 `desk-user-limited.spec.ts` e–h, keduanya `upload_file` user_limited 501 (H9: 6 baris `Karat M1: hook has_permission frappe.core.doctype.file.file.has_permission`). `desk-user-perm` kini 3/3 |

Tidak ada hasil yang berbeda antar-ulangan di run terakhir mana pun. Kegagalan Karat yang konsisten bukan flake;
pemiliknya **S11** (hook izin File, PQC File, rute `/private/files`).

### 3.4 Kerangka berjalan (langkah 2d)

`desk-user-limited` langkah a–d (`desk-user-limited.spec.ts:60` "a-d: boot, awesomebar, sidebar, route tanpa izin")
dengan `TARGET=karat` dalam mode laporan: **lulus** di tahap `e2e-karat` CI `20261212T061211Z` (`e2e-karat:m4 laporan 8
lulus 2 gagal`) dan 3/3 di gerbang flake Karat (bagian 3.3). Langkah e–h gagal karena `upload_file` user_limited
dijawab 501 (`NotImplementedError: Karat M1: hook has_permission frappe.core.doctype.file.file.has_permission`,
S-PERM-01 bagian File), pemilik **S11**.

### 3.5 CI penuh (langkah 2e)

**Lulus pada percobaan pertama** (aturan ulang K-G1-4 tidak dipakai): `KARAT_MILESTONE=M3 scripts/ci.sh full` untuk
`23909e3` di dalam jendela, stempel `20261212T061211Z`, "ci: LULUS untuk 23909e3". Baris `target/ci/history.tsv`:

| Tahap | Hasil | Durasi |
| --- | --- | --- |
| `oracle` | ok | 9 dtk |
| `rust` | ok | 125 dtk |
| `audit` | ok | 3 dtk |
| `e2e-oracle` | ok (15 tes) | 128 dtk |
| `difftest:self-check` | ok (471 skenario lulus) | 674 dtk |
| `difftest:oracle-vs-karat` | ok (462 lulus, 0 gagal bergerbang, 9 gagal di luar milestone gerbang; dbdiff penuh 337 tabel beda 0; 11 segmen sebelum reset LULUS) | 954 dtk |
| `difftest:roundtrip` | ok | 16 dtk |
| `difftest:m4` | laporan 88/97 lulus | – |
| `difftest:d4-log` | laporan 30 baris | – |
| `difftest:5xx` | 501=30, khusus-karat=0, tiruan-oracle=447 | – |
| `difftest:oracle-final` | ok | 33 dtk |
| `difftest` | ok | 1.677 dtk |
| `e2e-karat:m4` | laporan 8 lulus 2 gagal | – |
| `e2e-karat:h9` | laporan 1 isu (2 baris `Karat M1:` hook `has_permission` File) | – |
| `e2e-karat` | ok | 133 dtk |

Sembilan skenario yang gagal di luar milestone gerbang (laporan, pemilik):

| Skenario | Milestone | Sebab | Pemilik |
| --- | --- | --- | --- |
| `desk/attach_sidebar` (langkah 4–7) | M4 | `upload_file` user_limited 501, hook `has_permission` File belum terdaftar (S-PERM-01) | S11 |
| `desk/limited/upload_attach` (4–11) | M4 | sama | S11 |
| `write/file/upload_limited_private` (2–12) | M4 | sama | S11 |
| `read/fields/edge_keywords_irregular` | M4 | sisa S-QUERY-03 (W14) | S9 |
| `read/reportview/doctype_non_str` | M4 | sisa S-QUERY-03 (W14) | S9 |
| `read/reportview/update_non_str_keys` | M4 | sisa S-QUERY-03 (W14) | S9 |
| `read/filter_shape/between_non_ascii` | M5 | S-QUERY-05/S-DOC-15 (`dateutil`) | M5 |
| `read/perm/if_owner_shared` langkah 3 | M5 | form User (G5) | M5 |
| `read/perm/website_shared` langkah 2 | M5 | form User (G5) | M5 |

`desk/docinfo_attachment` (K-G2-1) lulus 12/12 di self-check dan oracle vs Karat; `write/api/csrf_user_desk` lulus di
keduanya.

### 3.6 Langkah akhir M4-D4 (a) (langkah 2g)

Dijalankan G2 sesudah semua run oracle, di jendela yang sama, 07:12–07:15Z:

- `restore_oracle` (DB dari `fixtures/snapshot.sql.gz` dan 6 berkas dari `fixtures/files.tar`) 31 detik;
- `fixtures/verify-v4.sql`: 92 cek, **`JUMLAH BEDA 0`**;
- `karat-difftest counters` oracle = `karat_pristine` = rekaman sebelum jendela (18 entri): `tabSeries` `''` 12,
  `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7; DNR `kt-rule-naming` dan ketujuh `kt4-dnr-*` 0; Dashboard Settings 0;
  Notification Settings `user_nosettings` 0; `MAX(Dashboard Chart.last_synced_on)` `2026-03-06 12:38:48.424157`;
  sequence `kt_autoinc_id_seq` 3, `flow_knowledge_chunk_id_seq` 1, `web_form_list_column_id_seq` 1;
- `verify_files oracle`: cocok; `files_manifest oracle | sha256sum` = sha256 `fixtures/files-v4.sha256`
  (`dd91a9f7…`); `tabSessions` 0 baris;
- `oracle_window_end` rc 0, 07:15:18Z (penahan pid 4168227 berhenti sendiri setelah berkas `.hold` dihapus; token
  diambil alih lewat `oracle_window_token`, pid tidak dimatikan dari luar).

## 4. Perbaikan integrasi G2 dan keputusan K-G2

| Butir | Tindakan G2 |
| --- | --- |
| K-G2-1 (P1 S13) | `ControllerRegistry::status` sudah menganggap `Karat Fixtures V4` Plain sejak S10 `c25ef9f` (hunk ORCH `23fc4eb`). G2 menambah uji unit `status_modul_fixture_v4_plain` (`771ecd8`). `desk/docinfo_attachment` dan `desk/attach_sidebar`: `desk/docinfo_attachment` kini lulus 12/12 oracle vs Karat (CI `20261212T061211Z`); `desk/attach_sidebar` lulus self-check, langkah 4–7 masih gagal terhadap Karat karena `upload_file` user_limited menunggu hook izin File **S11** (bukan lagi S10) |
| K-G2-2 | `helpers.ts:logout` sudah POST bertoken CSRF sejak G1-fix `e54a92a`. G2 (`1446ace`): status selain 200 dicetak ke stderr dan dikembalikan; `afterEach` logout di `desk-user-perm.spec.ts` dan `desk-perm-nav.spec.ts`; `desk-realtime-two.spec.ts` me-logout tiga halaman yang login di `afterAll` sebelum menutup konteks. Bukti sesi: oracle baru dipulihkan (0 baris `tabSessions`), `--grep @M4 --repeat-each=3` di project `www` dan `desk` (30 lulus) menyisakan tepat 3 baris `user_limited`, satu per ulangan; sumbernya `www-user-limited.spec.ts` (berakhir dalam sesi login kedua). Diperbaiki `b1f32ec` (`afterEach` logout); ulangan spec itu 3× tidak menambah baris. Spec desk @M4 tidak meninggalkan sesi Administrator, user_perm, user_perm2, maupun user_limited |
| K-G2-3 | `karat-env.sh` langkah 1b (`0b56e71`) menyalin hanya path `node_modules` yang dirujuk `frappe/public/**` (ace-builds `src-min-noconflict` dan `src-noconflict`, frappe-gantt `dist`, html5-qrcode, js-sha256, photoswipe css, qz-tray; ±30 MB) ke `var/assets/frappe/node_modules`, dengan penanda `var/assets/.node_modules`. Uji drift daftar izin dan DEV-39 (paket lain 404) tetap milik **S11** |
| K-G2-4 | DEV-41 (`get_user_info` tanpa header tidak menyentuh Redis) di `docs/deviations.md` dan tabel alokasi |
| K-G2-5 | Tabel ADR 0003: baris S-BOOT-27..30 baru, S-BOOT-22 berstatus dihapus/dipecah, guard S-BOOT-14/16 per key |
| K-G2-6 | Daftar 37 langkah realtime tanpa asersi per sisi di bagian 8 butir 1 (untuk S15) |
| K-G2-7 | `write/file/settings_reset` ditunda ke M5; respons D-4 "simpan System Settings (controller Python)" (`guard.rs`) dicatat eksplisit di kolom "Dihapus di" S-DOC-12 ber-milestone M5 |
| K-G2-8 | `active_sessions`/My Settings (G5, S-DOC-16) dibawa ke laporan Gate 2 (S18) |
| K-G2-9 | Kunci mentah `socketio_auth_secret` di Redis Karat 6320 ada (dibuat ulang oleh run Karat sesudah percobaan pertama); G2 menghapusnya dengan `DEL` saja di akhir (07:16Z, sesudah semua proses Karat berhenti). `flush_karat_redis <db>` tidak menanganinya dan **tidak perlu**: kunci itu global untuk semua site yang memakai `redis_queue` 6320 (sama dengan upstream satu bench), dibuat ulang saat dibutuhkan oleh `methods.rs:get_socketio_secret`, dan server Socket.IO Karat tidak menyimpannya (lookup identitas in-process, `server.rs`). Menghapusnya per DB malah bisa mengganti rahasia di tengah run agen lain. Bila S15/harness ingin kebersihan, cukup `DEL` di pembersihan gerbang |

Perbaikan integrasi lain: rujukan basi stub di berkas tahap lain (`27b543c`), dan sisa perilaku S-DOC-09 yang belum
punya baris (`delete_bulk` tidak menerbitkan `progress` dan msgprint `realtime=True`) dicatat sebagai bagian diam
S-DESK-01 dengan komentar `STUB S-DESK-01` di `karat-doc/src/delete.rs:delete_bulk` (S9 menutupnya).

## 5. Ringkasan per tahap

### S5b: widget workspace dan korpus v4 ([handoff-s05b.md](handoff-s05b.md))

- Antarmuka: `karat-desk/src/nav/widgets.rs:register` (Number Card `get_result`, `get_percentage_difference`,
  Dashboard Chart `get` dengan `cache_source`/`enqueue_last_synced`, `create_dashboard_settings`);
  `karat-doc/src/desk_widgets.rs:{DOCTYPES, register, create_dashboard_settings, update_last_synced_on}`.
- Cara uji: `cargo test -p karat-desk --lib nav::widgets` (DB: `KARAT_TEST_SITES=$PWD/var/sites-<db>`),
  `cargo test -p karat-desk --test nav_db`, `cargo test -p karat-doc --test core_controllers`.
- Skenario: `desk/desktop_page_fixture_v4`; reset: `write/desk/{dashboard_settings_create, workspace_widgets_admin,
  workspace_system_limited}`; spec `desk-workspace.spec.ts` (@M4).
- Stub/DEV: S-DOC-12 (widget), S-DESK-07, S-DOC-15 (teks, diterapkan G2); DEV-29 diperluas (`update_last_synced_on`).

### S6b: boot II-b ([handoff-s06b.md](handoff-s06b.md))

- Antarmuka: boot non-Administrator nyata kecuali `__messages` (S-BOOT-14) dan `print_css` (S-BOOT-16), rekaman
  ber-guard per key `karat-desk/src/boot/snapshot.rs:{GUARDS, recorded}`; `boot/custom_icon.rs:{to_symbol,
  get_symbols, SymbolError}` (roxmltree, serializer `ElementTree.tostring` sendiri, golden 43 kasus);
  `karat_desk::boot::link_settings`; `karat-doc/src/notification_settings.rs:{create_notification_settings,
  default_email_notification_types, register}` (Notification Settings Ported); `misc/desk_page.rs:get` pub;
  `nav/{layers.rs, dock.rs, apps.rs}`.
- Cara uji: `cargo test -p karat-desk --lib boot::`, `cargo test -p karat-doc --lib notification_settings`,
  `KARAT_TEST_SITES=… cargo test -p karat-desk --test boot_db -- --test-threads=1`.
- Skenario: `desk/boot_fixture_v4_{misc,sidebar,dock}`, `desk/boot_user_limited`, `desk/boot_user_perm`; reset:
  `write/desk/notification_settings_boot`; spec `desk-perm-nav.spec.ts` (@M4).
- Stub: S-BOOT-01..13 dan S-BOOT-22 dihapus; S-BOOT-27..30 baru/dipecah; S-BOOT-14/16 guard per key.

### S8: Link dan pencarian ([handoff-s08.md](handoff-s08.md))

- Antarmuka: `karat-desk/src/search/*` (`search_link`, `search_widget`, `get_link_title`,
  `validate_link_and_fetch`, `queries.rs:QUERIES`, `translate.rs:Translator`), `search/link_title.rs`
  (`send_compressed_link_titles`), `form/linked_with.rs` (`get_submitted_linked_docs`, `cancel_all_linked_docs`
  sinkron); `reportview.rs:add_user_info` `pub(crate)`.
- Cara uji: `cargo test -p karat-desk --lib`; difftest `read/search/*`, `read/link/*`, `write/linked/*`.
- Skenario: 17 (bagian 6); reset: `write/linked/cancel_all_submittable`, `desk/limited/submit_cancel`.
- Stub: S-DESK-02 dan S-DESK-07 baru; S-QUERY-03 dipecah; S-HTTP-02 (teks, G2).

### S10: upload dan File ([handoff-s10.md](handoff-s10.md))

- Antarmuka: `karat-http/src/multipart.rs:parse`, `form.rs:{make_form_dict_with_files, splat_form_dict}`;
  `karat-doc/src/file/*` (controller File Ported kecuali rename; `ops.rs:save_file`, `get_max_file_size`,
  `check_write_permission`, `setup_folder_path`; `attach.rs`; `perm.rs:has_permission` belum terdaftar; `zip.rs`;
  `mime.rs`); `karat-desk/src/file_api.rs` (`upload_file` v1/v2, `core.api.file.*`, `client.attach_file`,
  `remove_attach`, `get_file_picker_settings`); `lifecycle.rs:insert_with`.
- Cara uji: `cargo test -p karat-http --lib multipart`, `cargo test -p karat-doc --lib file::`,
  `KARAT_TEST_SITES=… cargo test -p karat-doc --test core_controllers --test delete_db`.
- Skenario: 16 `write/file/*` dan `write/lifecycle/review_shadow_attach_submit`, `desk/limited/upload_attach`;
  reset: `write/file/orphan_shared_hash`; spec `desk-attach.spec.ts` (@M4).
- Stub/DEV: S-HTTP-20 dan S-HTTP-03 dihapus; S-DOC-17 dipecah (M5); S-DOC-12/S-HTTP-02/S-DOC-08 (teks, G2); DEV-35,
  DEV-36.

### S12: realtime ([handoff-s12.md](handoff-s12.md))

- Antarmuka: `karat-realtime/src/publish.rs` (`resolve`, `RedisSink`, `redis_sink`, `events_channel`),
  `events.rs` (bridge `*|events`), `handlers.rs` (`install`, `SocketEnv`), `methods.rs:register`
  (`frappe.realtime.has_permission`, `get_user_info`), `server.rs:Realtime::start_bridge`, `lib.rs:register`;
  `karat-db/src/cache/pubsub.rs:psubscribe`; `karat-http/src/after_commit.rs:{dedup_realtime, CommitFlush::flush,
  run_ready}`.
- Cara uji: `cargo test -p karat-realtime --lib`, `--test socketio`, `KARAT_TEST_SITES=… cargo test -p
  karat-realtime --test two_process --test socketio_db`, `cargo test -p karat-difftest --test sio_live`.
- Skenario: `desk/realtime/*` (10), `desk/limited/realtime_{list,doc}`; spec `desk-realtime-two.spec.ts` (@M4).
- Stub/DEV: S-RT-01, S-RT-02, S-DOC-09 dihapus; DEV-33, DEV-34; DEV-41 (nomor G2).

### S13: form dan docinfo ([handoff-s13.md](handoff-s13.md))

- Antarmuka: `karat-desk/src/form/docinfo.rs:{get_docinfo, add_comments, get_document_comments, log_key,
  register}`, `form/viewers.rs:{get_user_info_for_viewers, register}`, `karat-perm/src/hooks/comment.rs`.
- Cara uji: `cargo test -p karat-desk --lib form::`, `KARAT_TEST_SITES=… cargo test -p karat-perm`.
- Skenario: `desk/docinfo_{shared,user_perm,attachment}`, `desk/viewers_info`, `desk/attach_sidebar`.
- Stub: S-DOC-10 dipecah (tipe `Comment` tetap D-4, M5); S-PERM-01 Comment di-port.

### G1-fix ([handoff-g1fix.md](handoff-g1fix.md))

- 16 temuan review G1 diperbaiki (status per temuan di [review-g1.md](review-g1.md) bagian 5): bukti hash lintas
  tabel dbdiff penuh (`dbdiff.rs:full_hash_evidence`, K-G1-4), cookie jar (K-G1-5), `RealtimeStep.require` dan
  `expect_none` (B-1), penjaga counter `KIND_ROWS` (B-4), `counter_refuse` (B-5), `get_workspaces` tanpa N+1 (D-2).
- Aturan sementara K-G1-4 (ulang dbdiff penuh sekali) tidak lagi diperlukan sesudah `65e37f3`; CI G2 tidak memakainya
  (bagian 3.5).

## 6. Pemantauan ambang 3× (langkah 5)

Baris Rust per tahap dari `git log 988e013..HEAD` (tahap dari tag di judul commit), di bawah `crates/**/*.rs` tanpa
`tests/`, `data/`, dan `benches/`. "Produksi" tidak menghitung modul `#[cfg(test)]` di dalam `src/` (dihitung terpisah
sebagai "uji di src"); harness = `crates/karat-difftest` (uji di src ikut). Pembanding: plan bagian 8 kolom Produksi.

| Tahap | Produksi (+/−) | Uji di src | Harness | Plan | Rasio (+ / batas atas; / batas bawah) | Tanda |
| --- | --- | --- | --- | --- | --- | --- |
| S1 | +583 / −20 | 482 | 0 | 350–550 | 1,06× ; 1,67× | |
| S2 | 0 | 0 | +436 | 400–600 Rust/shell | ±1× | |
| S3 | 0 | – | +3.835 / −70 | 1.250–1.600 | 2,40× ; 3,07× (termasuk uji di src) | **> 2×** |
| S4 | 0 | – | +982 | 750–950 | 1,03× ; 1,31× | |
| S5a | +3.589 / −178 | 542 | 0 | 1.950–2.300 | 1,56× ; 1,84× | |
| S6a | +2.095 | 955 | 0 | 1.300–1.500 | 1,40× ; 1,61× | |
| S7 | +2.343 / −123 | 287 | 0 | 1.700–2.000 | 1,17× ; 1,38× | |
| S5b | +1.976 / −29 | 533 | 0 | 1.000–1.200 | 1,65× ; 1,98× | |
| S6b | +2.701 / −310 | 706 | 0 | 1.600–1.800 | 1,50× ; 1,69× | |
| S8 | +3.855 / −8 | 553 | 0 | 1.700–2.000 | 1,93× ; 2,27× | **> 2× batas bawah** |
| S10 | +5.416 / −224 | 727 | 0 | 2.800–3.300 | 1,64× ; 1,93× | |
| S12 | +1.374 / −49 | 487 | 0 | 1.600–1.950 | 0,70× ; 0,86× | |
| S13 | +582 / −47 | 413 | 0 | 600–900 | 0,65× ; 0,97× | |
| G1 | +27 / −19 | 3 | 0 | – | – | |
| G1-fix | +114 / −27 | 0 | +940 / −20 | – (perbaikan review) | – | |
| G2 | +29 / −23 | 52 | +190 / −6 | – | – | |

Jumlah produksi gelombang 1 dan 2 (S1, S5a, S5b, S6a, S6b, S7, S8, S10, S12, S13): **+24.514** baris, dibanding
plan 14.600–17.500: **1,40× batas atas, 1,68× batas bawah**, di dalam faktor koreksi galat M3 (1,22–1,44×) di ujung
atas. **Tidak ada tahap > 3×** terhadap batas atas; tidak ada FR yang dilaporkan tahap > 3× (S8 melapor sendiri
1,9–2,3×, S10 1,55×, S6b 1,3–1,5×, S5b ±1,4×). Tanda > 2×: S3 (harness, termasuk uji di src; gelombang 1, sudah
selesai) dan S8 terhadap batas bawah. Tidak perlu ADR. Proyeksi: sisa gelombang 3 (S9, S11, S14, S15, S17) plan
5.000–6.900 baris; dengan rasio 1,4–1,7× realisasi ±7–12 ribu.

## 7. Proyeksi waktu CI (langkah 2f)

Durasi run CI penuh (jumlah tahap di `target/ci/history.tsv`, tanpa jeda antartahap):

| Run | HEAD | oracle | rust | audit | e2e-oracle | difftest (self-check + oracle vs Karat) | e2e-karat | Total |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| G1 `20261211T134747Z` | `060f712` | 8 | 104 | 3 | 94 | 1.356 (512 + 795) | 195 | **1.760 dtk (29,3 menit)** |
| G2 `20261212T061211Z` | `23909e3` | 9 | 125 | 3 | 128 | 1.677 (674 + 954) | 133 | **2.075 dtk (34,6 menit)** |

Kenaikan +315 dtk hampir seluruhnya di `difftest` (+321 dtk). Waktu skenario per direktori (self-check + oracle vs
Karat, "Durasi per direktori"): skenario baru gelombang 2 memakan ±510 dtk, terbesar `desk/realtime` 256 dtk untuk 10
skenario (±12,8 dtk per skenario per sisi: jeda subscribe `sio.rs:DEFAULT_SUBSCRIBE_GAP_MS` 400 ms dan jendela tenang
`DEFAULT_QUIET_MS` 500 ms per langkah), `desk/limited` 84 dtk (5), `write/file` 75 dtk (15), `write/desk` 40 dtk (4),
dan `write/linked` 39 dtk (4).

Proyeksi gelombang 3 (plan bagian 8: S9 ±15, S11 ±5, S14 1–3, S15 ±17, S16 2, S17 2 skenario; spec S16): `difftest`
+250–400 dtk (rata-rata gelombang 2 ±5 dtk per skenario per run untuk skenario tulis, lebih untuk realtime/progress
S9), `e2e-oracle` dan `e2e-karat` masing-masing +30–60 dtk, `rust` +15–30 dtk. **Proyeksi G3/G4: ±2.350–2.600 dtk
(±39–43 menit), di atas anggaran 35 menit (G9, M4-D3).**

Usulan untuk ORCH (M4-D3 memberi keputusan ke orchestrator bila proyeksi G2 > 35 menit):

1. **Ya, jalankan `e2e-karat` (DB `karat_dev`, port 8021/8023) paralel dengan `difftest` (`karat_difftest`, port
   8022).** Hemat ±130–200 dtk. `e2e-karat` tidak menyentuh oracle; satu-satunya sumber bersama adalah CPU dan
   MariaDB (pool Karat 16 + `difftest` 8). Risiko: beban CPU menambah jitter langkah realtime; perlu satu run
   pembanding di G3.
2. Sendiri saja belum cukup (±36–40 menit). Tambahan yang tidak melonggarkan perbandingan: langkah realtime yang
   memakai `require` boleh berhenti menunggu begitu semua event wajib tiba (bukan jendela tenang penuh), dan jeda
   subscribe diukur ulang (H4, pemilik harness/S15). Potensi ±100–150 dtk dari `desk/realtime` dan
   `desk/limited/realtime_*`.
3. `e2e-oracle` dan kedua putaran `difftest` tidak bisa paralel satu sama lain (semuanya menulis/memulihkan oracle).

## 8. Isu terbuka

1. **37 langkah realtime tanpa asersi per sisi** (`require`/`expect_none`; K-G2-6, untuk **S15**; `--check`
   mencetaknya, belum fatal): `desk/limited/realtime_doc#2, #4, #7`; `desk/limited/realtime_list#2, #5, #6`;
   `desk/limited/submit_cancel#9`; `desk/realtime/attachment_docinfo#2, #3`; `desk/realtime/connect#2, #3, #5`;
   `desk/realtime/doc_list_update#1, #3, #4, #5, #6, #7, #8`; `desk/realtime/guest_public#2, #4, #6`;
   `desk/realtime/if_owner_share#2, #4`; `desk/realtime/internal_inserts#1, #2, #3`;
   `desk/realtime/kt_admin_only#2, #3`; `desk/realtime/no_event#2, #3, #5`; `desk/realtime/submit_cancel#2, #3, #4`;
   `write/linked/cancel_all_hash#14`; `write/linked/cancel_all_submittable#11`. (Laporan G1-fix menyebut 38;
   `write/file/upload_admin#2` sudah memakai `require` sejak S10 `8dc4a57`.) Sesudah itu ORCH menjadikan `--check`
   fatal.
2. **S11 menahan beberapa jalur user_limited**: hook `has_permission` File (`karat-doc/src/file/perm.rs` sudah ada,
   belum didaftarkan), PQC File, rute `/files` dan `/private/files`. Sampai itu D-4 S-PERM-01/S-HTTP-06 di
   `write/file/upload_limited_private`, `desk/limited/upload_attach`, spec `desk-attach.spec.ts` dan
   `desk-user-limited.spec.ts` e–h di `TARGET=karat`, serta `get_attached_images`, `get_files_in_folder`,
   `get_files_by_search_text` (S-HTTP-02).
3. **Skenario realtime yang tidak dibuat S12**: `desk/realtime/doc_viewers`, `after_logout` (butuh harness multi-socket
   atau socket lintas langkah; tercakup `two_process.rs` dan spec dua proses) dan `delete_items_progress` (menunggu
   S9 `delete_bulk`, S-DESK-01 bagian diam).
4. **U6** ditiru sebagai risiko diterima (tanpa DEV-38): `list_update` yang bocor dan room yang bertahan sesudah
   logout. Dicatat untuk laporan Gate 2.
5. **G5 `active_sessions`/My Settings** (S-DOC-16): keputusan laporan Gate 2 (K-G2-8).
6. **S8**: cabang enqueue `cancel_all_linked_docs` (docs None, > 50 dokumen, `queue_in_background`, > 500) D-4 sampai
   `process_linked_docs_in_background` di-port; `discard_side_effects` parsial (hanya `message_log`); cabang
   scheduler-inactive `is_cancelled_in_background` tidak dimodelkan; `get_image_field` memanggil `has_permission`
   tanpa `.quiet()` (catatan S6b).
7. **P4 S13**: pesan galat `parse_json` beda dari orjson (`invalid literal` vs `unexpected character`) untuk masukan
   `not json` di `get_user_info_for_viewers` (`karat-core/src/json.rs`); hanya diuji unit.
8. **Duplikasi** logika `user_translations` di `misc/desk_page.rs` dan `search/translate.rs` (S8).
9. **`--only desk/`** di `karat-difftest` cocok substring, jadi ikut memilih `write/desk/*`; pakai nama skenario
   eksplisit untuk suite desk terhadap oracle hidup.
10. **Catatan reviewer G1 bagian 6** (tanpa temuan) tetap untuk daftar periksa review gelombang 2: uji commit DB gagal
    dan `FsUndo::Move` lintas filesystem, `difftest_bin` di `finalize_oracle` dalam konteks `||`, `LogTail` per
    skenario, `files-v4.sha256` tanpa symlink, dan lainnya ([review-g1.md](review-g1.md) bagian 6).
11. **Disk**: `/` sisa 11 GB (di atas batas laporan 8 GB, tetapi di bawah 15 GB anjuran build), `/home` 82 GB.
    `prune-target.sh` tidak dijalankan agen lanjutan (percobaan pertama sudah memangkas di awal).
12. **`e2e/test-results`** berisi artefak dua spec Karat yang gagal dari tahap `e2e-karat` CI (gitignored, ditimpa run
    berikut).

## 9. Untuk gelombang 3 (S9, S11, S14, S15, S17)

**Semua tahap**:

- Oracle hidup tetap image v4 (fixture-hash `32b8cad38f699454`); counter dasar dijaga `karat-difftest counters`
  (`tabSeries` `''` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7; DNR 0; Dashboard Settings 0; Notification Settings
  `user_nosettings` 0; `MAX(Dashboard Chart.last_synced_on)`).
- DB pribadi: `KARAT_DB=<db> KARAT_SITES_DIR=var/sites-<db> scripts/karat-env.sh` (config baru memuat `redis_queue`;
  config lama tanpa key itu membuat event realtime hilang diam-diam). `karat-env.sh` kini juga menyalin path
  `node_modules` yang dirujuk Desk (K-G2-3), sekali per tag.
- Spec E2E: `logout(page)` di `afterEach` untuk setiap login form; `apiToken(user)` untuk aksi tanpa browser
  (K-G1-6). Route form Desk v16 memuat slug workspace; tombol utama dialog `.btn-modal-primary`.
- Langkah realtime baru wajib `require` (positif) atau `expect_none` (negatif).
- Reset `isolation: reset` kini menunggu antrean RQ oracle idle sampai 60 detik (`Options::reset_jobs_settle`).

**S9** (list, Report Builder, aksi massal): `delete_bulk` memanggil `ctx.flush_after_commit()` sesudah setiap
`commit_and_chain`, menerbitkan `progress` (Now, user sesi) bila ≥ 5 item dan msgprint `realtime=True` di akhir
(`desk/reportview.py:delete_bulk` 819-859); hapus bagian diam S-DESK-01 dan komentar `STUB S-DESK-01` di
`delete.rs` bersamaan; tulis `desk/realtime/delete_items_progress` (`require`). Pakai `search::translate::Translator`
dan `search/link_title.rs` untuk label dan `_link_titles`; `reportview.rs:add_user_info`/`get_field_info`
`pub(crate)`; `form/docinfo.rs:get_document_comments` untuk `_comments`.

**S11** (penyajian berkas, aset): daftarkan `karat_doc::file::perm::has_permission` ke `karat_sdk::perm_hooks` dan
pasang PQC File; port `get_attached_images`, `get_files_in_folder`, `get_files_by_search_text` di `file_api.rs`; rute
`/files` dan `/private/files` memakai `karat_doc::file::mime` dan `file/store.rs:SiteFiles`. Lalu jalankan ulang
`write/file/upload_limited_private`, `desk/limited/upload_attach`, spec `desk-attach.spec.ts` dan
`desk-user-limited.spec.ts` (e–h) `TARGET=karat`. Aset: daftar izin `node_modules` sudah disalin `karat-env.sh`
langkah 1b (K-G2-3); S11 menambah uji drift (daftar = rujukan `node_modules/<pkg>` di `public/**`) dan DEV-39 untuk
paket lain yang 404.

**S14** (registri, pipeline): aturan 7–9 akan menemui baris berkelas campuran baru: S-DESK-01 (D-4+diam), S-DOC-08
(D-4+diam). Putuskan juga S-AUTH-14 vs S-DESK-05 (e) dan kelas S-DOC-18 (K-G1-6). Titik panggil baru
`form.rs:splat_form_dict` di pipeline.

**S15** (sisa review L1 dan L5-02): asersi 37 langkah realtime (bagian 8 butir 1) lalu `--check` fatal (K-G2-6).
`flush_karat_redis` tidak menghapus kunci global `socketio_auth_secret` (K-G2-9, bagian 4).

**S17** (bench): B11, B8+B9, B7, lalu B5 (K-G1-1). `two_process.rs` dan spec dua proses memakai Redis Karat 6320;
bench realtime jangan berbagi prefix DB dengan agen lain.

## 10. Lingkungan dan pembersihan

- Proses: tidak ada `karat serve` atau Playwright yang tersisa (kedua proses e2e-karat 18520/18521 dimatikan skrip).
- DB `karat_m4g2` dan `karat_m4g2_pristine` di-DROP, user `karat_m4g2` di-DROP; `var/sites-karat_m4g2` dihapus.
  Tidak ada DB/sites `karat_m4s*`, `karat_m4r*`, atau `karat_m4g1f` sisa gelombang 2 (sudah dibersihkan tahapnya;
  `var/sites-karat_m4s05` sudah tidak ada saat agen lanjutan mulai). `karat_dev`, `karat_difftest`, `karat_citest`,
  `karat_pristine` tidak disentuh selain oleh CI.
- Redis Karat: 52 kunci `karat_m4g2|*` dihapus; tidak ada kunci `karat_m4*` lain; `socketio_auth_secret` di-`DEL`
  (K-G2-9).
- Oracle: dipulihkan ke snapshot v4 (bagian 3.6), 0 sesi; jendela ditutup.
- MariaDB `Max_used_connections` 51 (< 120; `max_connections` 151).
- Scratch: artefak Playwright, salinan biner, dan cadangan `normalize.rs` dihapus; log G2 (±1 MB) tetap di
  `/tmp/claude-1001/s/655688306844/scratchpad/m4-gate2/`.
