# Serah terima gelombang 1 M4 (gerbang G1)

Agen gerbang G1, 11 Desember 2026. Port 18510, DB `karat_m4g1` (dibersihkan di akhir). Acuan: [plan.md](plan.md)
bagian 3.3 baris G1, prosedur jendela [handoff-s02.md](handoff-s02.md) bagian 4, M4-D4 (a), dan M4-D22.

Dokumen ini merangkum gelombang 1 (S1, S2, S3, S4, S5a, S6a, S7, ditambah B0 dan spike socketioxide) dan hasil G1.
Rincian lengkap per tahap tetap ada di `handoff-<tahap>.md`. Bagian 5 hanya memuat antarmuka yang dipakai gelombang 2,
serta apa yang berubah sesudah G1. Review adversarial gelombang 1 belum dijalankan; menurut plan, review dimulai
sesudah jendela selesai dan oracle dipulihkan.

## 1. Syarat lanjut G1

| Syarat (plan 3.3) | Hasil |
| --- | --- |
| `ci.sh full` gerbang M3 lulus di v4 | **Lulus.** `KARAT_MILESTONE=M3 scripts/ci.sh full` untuk `060f712` di dalam jendela, stempel `20261211T134747Z`: semua tahap `ok` ("ci: LULUS untuk 060f712"). Run pertama `20261211T131807Z` GAGAL di `difftest` karena batas normalizer nama hash di dbdiff penuh, bukan regresi (bagian 3 dan bagian 8 butir 12) |
| Self-test harness `--repeat 2` stabil (S3/S4) | **Stabil.** `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only write/harness/ --repeat 2` di dalam jendela: 12/12 (6 skenario × 2), 40 PASS, 0 FAIL, 0 DEV, 0 5xx, 31 detik. Run pertama tanpa `DIFFTEST_RESTORE` melewati `write/harness/reset_isolation` (`isolation: reset` hanya jalan dengan pemulihan), bukan ketidakstabilan |
| `NavCtx` dan N1 S5a sudah masuk | `5308f63` (N1). Kontrak `NavCtx` di [interfaces.md](interfaces.md) bagian 4 cocok dengan HEAD (handoff-s05a.md bagian 2) |
| Uji kering S2 tercatat lulus | handoff-s02.md bagian 5 (run 2 dan 3). Diulang G1 dengan image resmi: verify-v4 `JUMLAH BEDA 0`, `files.tar` identik byte dengan uji kering |

Pemeriksaan awal (langkah 0–1):

- tree bersih;
- tidak ada proses `karat serve`/Playwright agen tahap;
- DB hanya `karat_citest`, `karat_dev`, `karat_difftest`, `karat_pristine`;
- tidak ada `var/sites-karat_m4*`, dan Redis `karat_m4*` 0 kunci;
- `make check` rc 0 (1.116 uji lulus, 2 ignored);
- `cargo deny check` ok;
- `scripts/commit-own-test.sh` 95/95.

## 2. Commit G1

Semua lewat `scripts/commit-own.sh -s G1` (baris `G1 *` di `owners.tsv`).

| Commit | Isi |
| --- | --- |
| `69a6c41` | Uji DB `misc_db.rs:getpage_desktop_dengan_translation` mengikuti render Jinja nyata (S-MISC-02 sudah dihapus S5a N6) |
| `5f5bf68` | `fixtures/snapshot.sql.gz` v4, `fixtures/files.tar`, `fixtures/files-v4.sha256`; `docs/difftest.md` dan `CLAUDE.md` status v4 |
| `1fef5e0` | `custom_icons` boot dari rekaman di bawah guard S-BOOT-01, rekaman boot Administrator v4, `can_submit` v4 (bagian 4 butir 2) |
| `a200665` | Korpus navigasi Desk direkam ulang dari oracle v4; `nav_db` menerima status non-200 korpus; SQL varian v4 |
| `6432b11` | Golden oracle uji DB (`perm`, `dbutil`, `meta_helpers`) dari v4; filter `query_db` dipersempit |
| `cde04bc` | Matrix `read-meta` 376 DocType v4, `scenarios/read/meta` dibangkitkan ulang, `counter-doctypes.txt` v4 |
| `e7090d7` | `npm run gen-data` v4; bawaan `E2E_SUBMITTABLE` = `KT Sub Hash` di `desk-user-limited.spec.ts` |
| `6d2ead2` | Registri multi-owner (M4-D22 a): S-PERM-01, S-DOC-09, S-BOOT-07; penanda `// STUB S-BOOT-07` di `nav/sidebar.rs` |
| `060f712` | Upstream map (M4-D22 b): bagian "Upstream map" handoff S1–S7 digabung ke `docs/upstream-map.md` |
| (commit ini) | `docs/m4/handoff-wave1.md` |

## 3. Jendela fixture v4

Jendela `G1-fixture-v4` dibuka 12:51:27Z (19:51 WIB). Jendela ditutup 14:17:19Z (21:17 WIB) dengan
`oracle_window_end`, sesudah langkah akhir M4-D4 (a). Lama jendela ±1 jam 26 menit, di bawah batas abort 2 jam
(handoff-s02.md 4.3) dan `ORACLE_WINDOW_MAX` 4 jam. Prosedur dijalankan sesuai handoff-s02.md 4.1 langkah 0–21.

- **Image v3** ditag `karat-oracle:v16.63.1-v3` (`sha256:f70b2772…`, fixture-hash `591cd80d4009c805`) sebagai jalan
  kembali (4.3). Snapshot v3 juga dipulihkan dan diverifikasi sebelum build (verify-v3 0). Image dan tag ini
  disimpan sampai review G1 selesai (4.1 langkah 21), lalu boleh dihapus ORCH.
- **Build dan migrate**:
  - `oracle/build.sh` rc 0, image `a5e0c81e96d6` (fixture-hash `32b8cad38f699454`, tag `karat-oracle:v16.63.1`);
  - `make oracle-up` rc 0;
  - `bench migrate` rc 0 (±15 detik, patch `seed_v4`); scheduler tetap nonaktif;
  - 3 job OK, Error Log baru 0, 376 DocType;
  - Contact `User Perm2`/`User NoSettings` dibuat job sesudah migrate.
- **verify-v4**: 92 cek, `JUMLAH BEDA 0`.
- **Snapshot** (sha256):
  - `fixtures/snapshot.sql.gz`: `876a249bb2d1e28d37948546b44a2b1a7b262214ebf381143c100b98e861eaa4`;
  - `fixtures/files.tar`: `c972d3312c392185b7abf2b9eab05056b924954c36a7f656ae60cb11fc4ff6ef` (6 berkas, identik byte
    dengan uji kering S2);
  - `fixtures/files-v4.sha256`: `dd91a9f7b60f98334b44b2d9a7f21c47186bbad9d1f0e874b97a7b4b4ec74ea2` (6 baris, isinya
    sama dengan handoff-s02.md).
- **Uji pulih sekali** (`restore_oracle`): verify-v4 0, `verify_files oracle` OK, counter tetap, DNR `kt4-dnr-*` 0.
- **DB pribadi** `karat_m4g1` (`FORCE=1 scripts/karat-env.sh`): `var/apps` dan `var/assets` tersalin ulang
  (`v16.63.1+32b8cad38f699454`), 6 berkas, verify-v4 0.
- **Perekam** (hanya baca atau rollback):
  - `scripts/record-boot.sh`: 17 key, guard `51926ef60e1c29e30906b45aaeea61b2cf07c090e1a70c65e5c54855f1338e98`;
  - `scripts/record-page-desktop.sh`: `desktop_page_jinja.json` tidak berubah;
  - `scripts/record-nav-corpus.sh`: 13 workspace per user;
  - `boot-nav-record.sh`: shell 17/15/15, home `Build`;
  - `boot-nav-variants-record.sh` (sesudah perbaikan bagian 4 butir 5).
- **Generator dan data**:
  - `karat-difftest gen` dengan matrix 376 DocType: 6 berkas `scenarios/read/meta` berubah, `gen --check` lulus;
  - `--self-check --only read/meta --repeat 2`: 22/22, 1.554 PASS, counter tetap;
  - `counter-doctypes`: 19 DocType (bertambah KT Rule Col/Comma/Err/V4), `--check scenarios` OK;
  - `npm run gen-data`: rc 0, 3 passed, counter tetap; `oracle-methods.json` tidak berubah;
  - spec `desk-user-limited` dengan bawaan `KT Sub Hash` ke oracle: 1 passed.
- **`scenarios/www/**` terhadap v4** (oracle vs Karat `karat_m4g1`, 18510): 21/21 lulus, 137 PASS, 2 DEV, 5xx 0.
  Website Route Meta `me` (W12) kini teruji di kedua sisi.
- **Uji DB** dengan `KARAT_TEST_SITES` v4: `karat-desk` penuh hijau (lib 139, `boot_db` 5, `misc_db` 4, `nav_db` 3,
  `pool_db` 2, `sidebar_db` 4, `www_render` 2), serta `perm_db` 4/4, `dbutil_db` 2/2, `meta_helpers` 1/1, `query_db`
  3/3.
- **`ci.sh full`** (`KARAT_MILESTONE=M3`, HEAD bersih `060f712`, memakai jendela G1). Dua run:
  - **Run 1, `20261211T131807Z`: GAGAL di `difftest`.**
    - Lulus: `oracle`, `rust` (1.116 uji, uji DB terhadap `karat_citest` v4), `audit`, `e2e-oracle` (11 passed),
      dan `e2e-karat`.
    - Self-check 410/410. Oracle vs Karat: 0 skenario bergerbang gagal, 11 gagal di atas gerbang.
    - P1–P4, bolak-balik `bench migrate`, dan `oracle-final` ok.
    - Satu-satunya kegagalan: dbdiff penuh segmen sebelum `write/harness/reset_isolation` (L7-04),
      `dbdiff[tabComment][30].subject: oracle="KT Owned mrihimbndg" karat="KT Owned mrihfidtaj"`. Baris ini
      adalah Comment `Deleted` (`delete_doc.py:insert_feed`). Kedua nama hash kebetulan tanpa angka dan hanya muncul
      di dalam teks.
    - Di dbdiff penuh tidak ada jendela request. `HashRule::of` juga hanya mengambil nilai utuh dari tabel yang
      sedang dibandingkan (`tabComment` diproses sebelum `tabDeleted Document`). Akibatnya token tetap literal. Ini
      batas yang sudah tercatat di `docs/m3/report.md` bagian 7 (G5-INT-2, "nama tanpa bukti komposisi …"). Bukan
      regresi G1; tindak lanjut di bagian 8 butir 12.
  - **Run 2, `20261211T134747Z`: LULUS** ("ci: LULUS untuk 060f712"). Baris `history.tsv`:
    - `oracle` ok 8s, `rust` ok 104s, `audit` ok 3s, `e2e-oracle` ok 94s;
    - `difftest:self-check` ok 512s, `difftest:oracle-vs-karat` ok 795s;
    - `parallel-p1..p4` oracle/karat ok, `difftest:roundtrip` ok 14s;
    - `difftest:m4` laporan 25/36 lulus, `difftest:d4-log` laporan 32 baris, `difftest:5xx` 501=32 khusus-karat=0
      tiruan-oracle=408;
    - `difftest:oracle-final` ok 35s, `difftest` ok 1356s;
    - `e2e-karat:m4` laporan 1 lulus 5 gagal, `e2e-karat:h9` laporan 3 isu, `e2e-karat` ok 195s.
- **Langkah akhir M4-D4 (a)**: dijalankan `ci.sh` (`difftest:oracle-final`), lalu diperiksa ulang G1 (baca saja)
  sebelum `oracle_window_end`.
  - `ci.sh`: `restore_oracle` (DB dan 6 berkas dari `fixtures/files.tar`), verify-v4 `JUMLAH BEDA 0`, `karat_pristine`
    sesuai snapshot `876a249b…`, counter oracle 15 entri sama dengan pristine, dan berkas cocok dengan
    `fixtures/files-v4.sha256`.
  - Pemeriksaan ulang G1, 14:17Z:
    - verify-v4 92 cek, `JUMLAH BEDA 0`;
    - `tabSeries` `''` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7;
    - DNR `kt-rule-naming` dan ketujuh `kt4-dnr-*` 0;
    - Dashboard Settings 0, dan Notification Settings `user_nosettings` 0;
    - `files_manifest oracle | sha256sum` = sha256 `fixtures/files-v4.sha256` (`dd91a9f7…`).
  - `oracle_window_end` rc 0 (penahan pid 1403257 berhenti, berkas jendela hilang).

## 4. Perbaikan integrasi G1

1. **`misc_db.rs:getpage_desktop_dengan_translation`** masih mengharapkan 501 guard S-MISC-02, padahal S5a N6
   (`1f9a4fe`) sudah menghapus S-MISC-02. Ini juga sebab `ci.sh rust` S3 GAGAL (handoff-s03.md bagian 7). Ujinya
   kini memeriksa render nyata: baris Translation `id` tidak mengubah apa pun, sedangkan baris `en`
   (`Search` → `Cari`) mengubah script (`utils/translations.py:_`, `translate.py:get_user_translations`).
2. **Custom Icon di boot (S-BOOT-22)**. Fixture v4 (B10) memuat dua Custom Icon, sehingga boot Administrator Karat
   jatuh ke D-4 "boot custom_icons (Custom Icon)". Akibatnya `/desk`, `boot_db`, `pool_db`, `e2e-karat`, dan skenario
   boot gerbang M3 merah.
   - Port `custom_icon.py:get_symbols`/`to_symbol` (ElementTree `fromstring`/`tostring`, `strip_namespaces`) butuh
     parser XML. Workspace hanya punya `html5ever`, dan port itu memang rencana S6b N6 (`boot/custom_icon.rs`).
   - Perbaikan sementara G1: `record-boot.sh` merekam key `custom_icons`. `boot-guard.sql` memuat baris Custom Icon
     (`name`, `icon_name`, MD5 `svg`, `modified`; guard kini 24 query), jadi Custom Icon lain tetap D-4 lewat guard.
   - `boot/mod.rs:get_bootinfo` memakai nilai rekaman bila `tabCustom Icon` berisi (komentar `// STUB S-BOOT-22`).
     Tabel kosong tetap `[]`.
   - Baris S-BOOT-01 dan S-BOOT-22 di `docs/stubs.md` diperbarui.
   - **Ini perluasan stub, bukan port.** S6b N6 wajib menghapusnya (bagian 10).
3. **`boot_db.rs` `can_submit` Administrator v4** kini memuat KT Attach, KT Sub Hash, dan KT Sub NoSubmit. Nilainya
   dicek di boot `/desk` oracle v4.
4. **`nav_db.rs:desktop_page_sama_dengan_korpus`**. Korpus `user_perm` v4 memuat 403 `PermissionError` untuk workspace
   privat milik user lain (`KT Private-user_limited@example.com`; `workspace.py:has_permission`). Uji kini menerima
   entri korpus non-200 dan mencocokkan `http_status_code` serta `exc_type`.
5. **Varian sidebar**: `seed_v4_navigation` sudah membuat Module Def `Private` (`app_name` NULL), sehingga perekam
   varian gagal "rollback tidak bersih". `boot-nav-variants.sql` kini menghapus baris itu sebelum INSERT (masih di
   dalam transaksi yang di-rollback), dan `boot-nav-variants-record.sh` memeriksa `before[:4]`.
6. **Golden DB v3 gagal di v4**:
   - direkam ulang dari oracle v4: `karat-perm/tests/data/perm.oracle.json`, `karat-meta/tests/data/dbutil.oracle.json`,
     dan `karat-meta/tests/data/meta_helpers.oracle.json` (46 DocType);
   - filter `query_db` dipersempit ke `kt-simple-seed-%`, karena `kt4-simple-tag-1` juga ber-`_assign` Administrator.
7. **Matrix `read-meta`** memuat 376 DocType v4, sehingga 21 DocType baru ikut diuji `getdoctype_all_*`.
8. **E2E**: bawaan `E2E_SUBMITTABLE` kini `KT Sub Hash` (M4-D4 c). CI tetap mengekspor `KT Submittable`.
9. **Registri dan upstream map** (M4-D22 a, b):
   - S-PERM-01, dari usulan S1 dan S5a: `hooks::core` plus daftar submodul, tujuh DocType Desk masuk "Di-port", dan
     daftar Belum serta Dihapus di dipangkas;
   - S-DOC-09: Lokasi `after_commit.rs:DiscardSink`, perilaku M4-D1;
   - S-BOOT-07: Lokasi eksplisit dengan path S-BOOT-01 ditambah `nav/sidebar.rs`. Bentuk "sama dengan S-BOOT-01; …"
     membuat `stub_registry` aturan 3 mengabaikan path tambahan. Dua cabang D-4 dicatat, dan komentar di
     `nav/sidebar.rs` diganti `// STUB S-BOOT-07`;
   - upstream map: baris S1 (Siklus request, Realtime, REST API tulis, Permission), S5a (Endpoint pendukung Desk,
     Navigasi Desk), S6a (Sidebar dan shell Desk, rujukan Sidebar v16), S7 (Halaman web, Boot Desk termasuk catatan
     Custom Icon G1, Auth), S3, S4, dan 10 baris S2.

`KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry`: 9/9. `cargo fmt --check` OK. Clippy hanya
memperingatkan dependency `image`/`md-5`/`zip` di `karat-doc` yang belum dipakai (sampai S10).

## 5. Ringkasan per tahap

### S1: kontrak, dependency, modul hook, after-commit, `__json__` ([handoff-s01.md](handoff-s01.md))

- Antarmuka:
  - Realtime: `karat-core/src/realtime.rs:RealtimeMsg`, `PublishMode`;
    `karat-http/src/bridge.rs:{RealtimeSink, realtime_sink, publish_realtime, install}`;
    `karat-http/src/registry.rs:Registry::realtime_sink`; `karat-http/src/after_commit.rs:{DiscardSink, discard_sink}`.
  - After-commit: `karat-core/src/after_commit.rs:{FsUndo, AfterCommit::Fs, AfterRollback::Fs, AfterCommitFlush}`;
    `karat-core/src/ctx.rs:Ctx::flush_after_commit`; `karat-http/src/after_commit.rs:{apply_fs, CommitFlush,
    commit_flush, run_ready}`.
  - Hook izin: `karat-perm/src/hooks/mod.rs:{Submodule, SUBMODULES, hook_paths, call_has_permission,
    call_query_conditions}`, port lama di `hooks/core.rs`.
  - Shadow: `karat-doc/src/shadow.rs:json_handler`, dipanggil `karat-desk/src/client_write.rs:copy_read_dict`.
  - Registri: `karat-cli/tests/stub_registry.rs` aturan 5 (`Permanen (SPEC.md:73|74|460)`).
- Dependency: `sha1`, `md-5`, `image` 0.25, `zip` 9.9 (`docs/deps.md`).
- Cara uji: `cargo test -p karat-core --lib -- after_commit realtime`, `cargo test -p karat-http --lib -- after_commit
  bridge`, `cargo test -p karat-perm --lib hooks`, dan `KARAT_TEST_SITES=… cargo test -p karat-doc --lib
  json_handler`.
- Skenario: `write/api/review_shadow_json_key` (M4).
- Stub/DEV: S-PERM-01 dan S-DOC-09 diterapkan G1. Tidak ada DEV; ada kandidat DEV di bagian 8 butir 2.

### S2: fixture v4, pemulihan berkas, jendela eksklusif ([handoff-s02.md](handoff-s02.md))

- Antarmuka:
  - `scripts/harness.sh:{oracle_lock_shared, oracle_lock_release, oracle_window_begin, oracle_window_end,
    oracle_window_token, inside_oracle_window, restore_oracle, kill_idle_trx, reset_oracle_files, reset_karat_files,
    files_manifest, verify_files, check_files_tar}`;
  - `crates/karat-difftest/src/fsrestore.rs:{reset_files, manifest, check_tar, oracle_lock_path,
    inside_oracle_window}`;
  - `scripts/snapshot.sh` (tar deterministik dan `files-v4.sha256`) dan `scripts/karat-env.sh` langkah 5;
  - `oracle/apps/karat_fixtures/karat_fixtures/seed.py:seed_v4` dan `patches/seed_v4.py:execute`;
  - `fixtures/verify-v4.sql` (92 cek).
- Cara uji: `cargo test -p karat-difftest --test fsrestore_local --test fsrestore_lock` dan `--lib fsrestore`.
- Skenario: tidak ada. Data v4 per tahap ada di handoff-s02.md bagian 6 dan `docs/difftest.md` "Data fixture".
- Stub/DEV: tidak ada.

### S3: harness I ([handoff-s03.md](handoff-s03.md))

- Antarmuka (`crates/karat-difftest/src/`):
  - `multipart.rs:{build, encode, boundary_for, escape_name}`;
  - `fsdiff.rs:{FsSource, read_state, check_rel_path, compare}`;
  - `logattr.rs:{KaratLog, LogTail, apply, d4_summary}`;
  - `normalize.rs:{parse_json, build_doc_checked, on_big_stack, mask_file_etag, TRACEBACK_HTML_RE}`;
  - `report.rs:{Http5xx, Summary, DirDurations}`;
  - `guard.rs:{acquire_shared, read_counters, counter_drift, build_deny, deny_check}` (subperintah `counters` dan
    `counter-doctypes`);
  - `scripts/difftest.sh` (kunci bersama, penjaga counter, `DIFFTEST_KARAT_LOG`) dan `scripts/ci.sh`
    (`run_stage` dengan `set -e` yang benar, `finalize_oracle`, `stage_oracle-final`).
- Cara uji: `cargo test -p karat-difftest` dan `cargo run -q -p karat-difftest -- --check scenarios`.
- Skenario: `write/harness/{multipart_echo,fs_check}` (M4, target integrasi S10).
- Stub/DEV: tidak ada.

### S4: harness II dan E2E ([handoff-s04.md](handoff-s04.md))

- Antarmuka:
  - `crates/karat-difftest/src/sio.rs:{run_step, run_step_with, Pacing::from_env, Socket::{connect, emit, events,
    close}}`;
  - `tests/sio_client.rs` (tiruan) dan `tests/sio_live.rs` (`DIFFTEST_SIO_LIVE_URL`);
  - `e2e/tests/helpers.ts:{login, loginApi, watchErrors, collectSocketFrames, apiAs, requireSecondProcess,
    recordMethods}` dan `e2e/tests/global-setup.ts` (penjaga counter);
  - `scripts/e2e-oracle-local.sh`, `e2e/scripts/run-tagged.sh` (tag `@M4`, `E2E_M4_REPORT`), dan
    `scripts/e2e-karat.sh` (dua proses, `E2E_KARAT_PORT_B`, ringkasan `m4-report.txt` H9);
  - `npm run gen-data`.
- Cara uji: `cargo test -p karat-difftest --lib sio::` dan `--test sio_client`.
- Skenario: `write/harness/realtime_poll` (target S12). Draf spec `@M4`: `desk-user-limited` dan `desk-user-perm`.
- Stub/DEV: tidak ada.

### S5a: hook izin Desk, `NavCtx`, workspace, halaman desktop ([handoff-s05a.md](handoff-s05a.md))

- Antarmuka:
  - `karat-perm/src/hooks/desk.rs:{has_permission_hook, query_conditions_hook, is_workspace_manager,
    blocked_modules, doctypes_with_read, user_pages_or_reports, allowed_report_names}`;
  - `karat-desk/src/nav/mod.rs:NavCtx`;
  - `nav/desk_views.rs:{DeskViews, allowed_dashboards}`;
  - `nav/workspaces.rs:{get_workspaces, is_module_visible}`;
  - `nav/desktop_page.rs:desktop_page`;
  - `nav/desktop_icons.rs:{get_desktop_icons, is_desktop_icons_page, sidebar_for_module}`;
  - `karat-desk/src/misc/desk_page.rs` (render Jinja `desktop`).
- Cara uji: `cargo test -p karat-desk --lib -- misc::desk_page nav::`, `KARAT_TEST_SITES=… cargo test -p karat-desk
  --test nav_db`, dan `cargo test -p karat-perm hooks`.
- Skenario:
  - `read/perm/desk_doctypes_{list,count,doc,admin}`;
  - `desk/desktop_page_{admin,limited,perm,errors}`, `desk/desktop_installed_apps`;
  - `desk/getpage_desktop_users`, `desk/getpage_workspace_routes`, `desk/workspace_navigation`.
- Stub/DEV: S-MISC-02 dihapus, S-MISC-03 dipecah, S-DESK-05 baru; S-PERM-01 lewat G1; DEV-23 dipakai ulang.

### S6a: fungsi murni dan sidebar ([handoff-s06a.md](handoff-s06a.md))

- Antarmuka (`crates/karat-desk/src/nav/`):
  - `keys.rs:{item_key, unlinked_key, resolve_layers, apply_layer}` (tanpa mode anchor);
  - `shells.rs:{ShellIndex, home_shell, build_canonical_shells, canonical_shells, routable_entities}`;
  - `sidebar.rs:{get_module_sidebars, build_entity_module_map, code_only_module_heirs, layer_names_for,
    SidebarContext::for_modules, visible}`.
  - Belum dipasang ke boot (S6b N5).
- Cara uji: `cargo test -p karat-desk --lib nav::` dan `KARAT_TEST_SITES=… cargo test -p karat-desk --test
  sidebar_db`.
- Skenario: tidak ada (belum ada route). Pembandingnya korpus `boot-nav_*.json` dan rekaman varian.
- Stub/DEV: S-BOOT-07 lewat G1.

### S7: website minimum, FR-API-8, `SessionBootFailed` ([handoff-s07.md](handoff-s07.md))

- Antarmuka:
  - `karat-http/src/response.rs:{Binary, Download, Raw, Redirect, respond_as_web_page, PageRequest,
    take_page_request, not_implemented_page}`;
  - `karat-http/src/pipeline.rs:{handle_exception, html_error_page}`;
  - `karat-desk/src/www/mod.rs:{get_response, handle_exception, resolve}`;
  - `www/template_page.rs` (`TemplatePage`, `not_found`, `not_permitted`, `error_page`);
  - `www/page.rs` (kontrak `Page` untuk tahap lain);
  - `www/desk.rs:session_boot` (`SessionBootFailed`);
  - `www/settings.rs:get_boot_data`;
  - `karat-auth/src/login.rs:{web_logout, send_login_link, sessions_clear, register_web_methods}`.
- Cara uji: `cargo test -p karat-desk -p karat-auth -p karat-http` (dengan `KARAT_TEST_SITES`) dan
  `karat-difftest --only www/`.
- Skenario: 13 skenario baru di `scenarios/www/`. Draf spec `www-user-limited`, `www-website-user`, dan
  `www-session-expired`.
- Stub/DEV:
  - dihapus: S-HTTP-04, S-WWW-01/07/10, S-BOOT-26;
  - baru: S-WWW-12 `Permanen (SPEC.md:74)` dan S-AUTH-15;
  - ditulis ulang: S-WWW-05/09;
  - DEV baru: DEV-31 dan DEV-32.

## 6. Spike socketioxide: keputusan G1

Hasil [handoff-spike-sio.md](handoff-spike-sio.md) dicatat dan **diterima**: S12 memakai `socketioxide` 0.19.1 apa
adanya (sudah ada di `Cargo.lock`), tanpa fork, lapisan engine sendiri, maupun draft ADR.

- Argumen variadik memakai `Args(Vec<Value>)` dengan `Deserialize` yang memanggil `deserialize_tuple` (Lampiran A).
  Koersi `String()` JS ditulis sendiri sebagai fungsi murni.
- Event yang diabaikan Node memakai `SocketRef::on_fallback`.
- Pembersihan namespace: `io.delete_ns(ns)` di middleware `authenticate`, hanya bila nama namespace bukan site yang
  ada. Jangan pernah untuk penolakan Origin atau kredensial, dan jangan pernah `delete_ns("/")`.
- Ping engine.io sebelum ack CONNECT tidak perlu ditiru (klien H4 membalasnya). Bila disamakan, masuk DEV-13.

Integrasi G1 tidak menemukan apa pun yang bertentangan. Fork tetap hanya lewat ADR dan ORCH (plan S12).

## 7. Hasil B0 ([handoff-b0.md](handoff-b0.md))

Pengukuran dasar release sebelum gelombang 1 (stempel `20261211T074915Z`, topologi a):

| Butir | Putusan |
| --- | --- |
| B8 peta Permission Type per proses | Perlu (T1 c=8 hanya 3,68×, topologi CI 2,73×) |
| B9 peta Server Script `permission_query` | Perlu |
| B7 cache info User | Perlu, sesudah B8/B9 (invalidasi `clear_document_cache`, S-DOC-09) |
| B10 `--max-inflight` | Tidak perlu untuk NFR-2 (c=32 2.970 rps, 0 error) |
| B5 batas L1 meta | Perlu diputuskan; dikerjakan sesudah B11 |
| B11 (usulan baru) amplifikasi jalur list baris besar | Perlu: T3 0,98× oracle, CPU 46,7 ms/request, RSS idle 141,7 MB |

p99 `getdoc` c=1 lulus (16,60 vs 26,88 ms). Urutan untuk S17: B11, B8+B9, B7. Keputusan lingkup B11 menunggu ORCH
(bagian 8 butir 3).

## 8. Isu terbuka

1. **Custom Icon rekaman (G1, S-BOOT-22)**:
   - S6b N6 mem-port `to_symbol` dan menghapus rekaman (bagian 10).
   - Port itu butuh parser XML yang belum ada di `docs/deps.md` (hanya `html5ever`). Pilihannya dependency baru lewat
     S1/ORCH, atau parser sempit sendiri. Keputusan ORCH sebelum S6b N6.
2. **Transaksi oracle bocor sesudah exception** (handoff-s01.md "Temuan" 1) menunggu nomor DEV, atau putusan bahwa
   ini bukan deviasi, dari ORCH. Sisi harness sudah ditangani S2 (`kill_idle_trx` di `restore_oracle`, `b19e2bb`).
3. **B11** di luar daftar plan. Perlu keputusan ORCH: masuk lingkup S17, atau dijadikan usulan E-20 (U7).
4. **S-AUTH-14 dan S-DESK-05 (e)**: `nav/desktop_icons.rs:app_entries` menandai `has_permission`
   `add_to_apps_screen` app lain sebagai `AppPermission::Unported` (D-4 S-DESK-05 e). S14 memutuskan penggabungannya
   ke S-AUTH-14.
5. **Kelas S-DOC-18**: kelasnya `diam`, tetapi cabang `queue_in_background` (`savedocs` Submit dan
   `form.save.cancel`) menjawab D-4. Untuk aturan kelas 7–9, S14 perlu memutuskan apakah baris ini dipecah atau
   diberi kelas campuran.
6. **Cookie jar harness** (handoff-s01.md "Temuan" 2): langkah ber-`Cookie: ""` menimpa jar skenario. Konvensinya
   masih "langkah token di akhir". Usulan perbaikan runner untuk pemilik harness gelombang berikut.
7. **Flake E2E `user_limited`** (`simultaneous_sessions=2`, handoff-s07.md bagian 8) perlu dikonfirmasi S16 dengan
   oracle eksklusif. *Koreksi review G1 C-5 (G1-fix): akar itu tidak berlaku. `frappe/auth.py: LoginManager.clear_active_sessions` langsung kembali bila `deny_multiple_sessions` tidak aktif (conf maupun System Settings), dan oracle `deny_multiple_sessions=0`; Administrator tercatat 4 sesi saat review (101 sesi, `user_limited` 25, pada 12 Desember 2026) walau `simultaneous_sessions=2`, dan Activity Log tanpa "Logged In From Another Session". Jadi `simultaneous_sessions` tidak pernah memangkas sesi di oracle ini, dan sesi browser tidak terusir oleh login agen lain. Kandidat untuk S16:
   pemulihan oracle atau `kill_idle_trx` yang berjalan bersamaan, lockout `LoginAttemptTracker` (10 percobaan per 60 detik), baris Activity Log "logged out", dan `get_logged_user` sebelum langkah yang gagal.*
8. **Derau oracle hidup**: `read/perm/limited_select_only` langkah 4 (`last_login`), `user_settings` Administrator,
   dan dokumen `e2e-` agen lain. Semuanya hilang di run berpemulihan; bukan regresi.
9. **Peringatan `unused dependency`** `image`/`md-5`/`zip` di `karat-doc` sampai S10 memakainya. `clippy -D warnings`
   tetap rc 0.
10. **`oracle/build.sh`** menjalankan `docker builder prune -af` (membersihkan build cache Docker seluruh server;
    perilaku lama, handoff-s02.md bagian 10).
11. **Sisa artefak yang tidak bisa dihapus agen G1** (izin ditolak, perlu pihak berizin):
    - container `karat-m4-s02-fx-redis` (`redis:7.2`, 127.0.0.1:16380, sisa uji kering S2; `docker stop` ditolak
      untuk G1 juga);
    - `/mnt/01DBBA1D2B3C1F60/karat-m4-s04-spike-target` (429 MB, bukan disk root, sisa spike S4);
    - `/tmp/commit-own-test.02292V` (`rm -rf` ditolak);
    - direktori scratch tahap (`m4-s02` ±76 MB, `m4-s7` ±74 MB, dan lainnya < 1 MB) dibiarkan untuk ORCH.
12. **Normalizer nama hash di dbdiff penuh (G1-INT-1, untuk ORCH dan pemilik harness gelombang berikut)**:
    - Kejadian: run CI pertama G1 gagal karena dua nama hash tanpa angka di teks `tabComment.subject` (bagian 3).
    - Probabilitas per dokumen terhapus kecil, tetapi tidak nol: kedua sisi harus tanpa angka, ±0,5% bila awalan
      waktunya huruf semua. Suite menghapus puluhan dokumen per segmen.
    - Usulan perbaikan: dbdiff penuh mengumpulkan nilai utuh (`whole_values`) dari **seluruh** dump sisi itu, bukan
      hanya tabel yang dibandingkan. Dengan begitu `deleted_name` di `tabDeleted Document` menjadi bukti untuk token
      yang sama di `tabComment.subject`.
    - Risikonya pelonggaran: kata biasa sepuluh huruf `a-v` yang kebetulan menjadi nilai utuh di tabel lain. Karena
      itu perbaikan ini perlu uji negatif seperti K29, dan tidak dikerjakan di gerbang.
    - G1 mengulang run sekali dan mencatat keduanya. Usulan sampai ada perbaikan (keputusan ORCH): kegagalan dbdiff
      penuh boleh diulang hanya bila kriteria ini terpenuhi:
      - satu-satunya beda adalah token 10 karakter `[a-v]` tanpa angka;
      - awalan waktu kedua token sama;
      - dbdiff per skenario lulus.

## 9. Daftar method audit S4 (G12)

`e2e/tests/data/oracle-methods.json` (20 method, tidak berubah sesudah `gen-data` v4). Method berikut dipanggil Desk
`user_limited`/`user_perm` di oracle, tetapi dijawab 501 `Karat M1: method …` di Karat:

| Method | Pemilik |
| --- | --- |
| `frappe.desk.search.search_link` | S8 (W1) |
| `frappe.desk.form.linked_with.get_submitted_linked_docs` | S8 (W11) |
| `frappe.desk.form.load.get_docinfo` | S13 |
| `upload_file` | S10 |
| `frappe.core.api.file.get_max_file_size` | S11 |
| `frappe.integrations.doctype.google_settings.google_settings.get_file_picker_settings` | S11 |

`frappe.client.validate_link_and_fetch` (S8 W3) sudah terdaftar, tetapi perilakunya belum diverifikasi spec. Uji audit
G12 wajib hijau di G4.

## 10. Untuk gelombang 2

**Semua tahap**:

- Oracle hidup kini image v4 (fixture-hash `32b8cad38f699454`) dengan snapshot v4.
- Siapkan DB pribadi dengan `FORCE=1 KARAT_DB=<db> KARAT_SITES_DIR=var/sites-<db> scripts/karat-env.sh`. Tanpa
  `FORCE`, DB lama v3 tidak dipulihkan.
- Uji DB dan golden membaca data v4. Bila golden oracle perlu direkam ulang, pakai DB oracle yang baru dipulihkan
  (jendela gerbang), bukan oracle hidup yang sudah ditulisi agen lain.
- Counter dasar oracle (dijaga `difftest.sh` lewat `karat-difftest counters` dan `global-setup.ts`):
  - `tabSeries` `''` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7;
  - DNR `kt-rule-naming` 0 dan `kt4-dnr-*` 0;
  - Dashboard Settings 0.
  - *Koreksi G1-fix (review G1 B-4)*: sampai `guard.rs` G1-fix, `difftest.sh` hanya menjaga `tabSeries`, DNR, dan
    sequence; Dashboard Settings hanya dijaga `global-setup.ts`. Sejak G1-fix `counters` juga merekam jenis `rows`:
    jumlah baris Dashboard Settings (0), Notification Settings `user_nosettings` (0), dan `MAX(last_synced_on)`
    Dashboard Chart (oracle hidup 12 Desember 2026: `2026-03-06 12:38:48.424157`).
- `user_nosettings` hanya dipakai di `isolation: reset` atau jendela gerbang (M4-D4 g).
- `fixtures/files.tar` kini ada, jadi `isolation: reset` dan `karat-env.sh` memulihkan 6 berkas site.
- Berkas sisa di oracle hidup hanya hilang saat pemulihan gerbang, dan selama itu mengubah nama berkas unggahan
  berikutnya (akhiran hash `generate_file_name`). Karena itu hapus lewat API di akhir uji.

**S5b**:

- G1 sudah merekam ulang korpus v4 `crates/karat-desk/tests/data/{desktop_page,perm_deskviews}_*.json`. Mulai
  sekarang `scripts/record-nav-corpus.sh` milik S5b.
- `nav_db` menerima entri korpus non-200 (403 workspace privat user lain).
- `desk/desktop_page_fixture_v4` dan `desk-workspace.spec.ts` belum ada (N8).
- Jangan membuka workspace ber-chart di oracle hidup (`dashboard_chart.get` menulis `last_synced_on`).

**S6b**:

- N4: ganti cabang `// STUB S-BOOT-07` di `nav/sidebar.rs:SidebarContext::for_modules` dengan `nav/layers.rs`.
  Fixture v4 punya layer situs `KT Sidebar` dan layer `user_perm2`. Karena itu
  `sidebar_db.rs:module_sidebars_sama_dengan_korpus` menerima D-4 `D4_LAYERS` untuk user yang terkena. Setelah N4,
  jadikan perbandingan penuh (handoff-s06a.md bagian 3).
- N5: urutan pemasangan ada di handoff-s06a.md bagian 7. `scripts/record-boot.sh` kini merekam 17 key, termasuk
  `custom_icons` dari G1. Saat N5 rekaman menyusut menjadi dua key dan `timezone_info` (plan S6b).
- Saat S-BOOT-07 dihapus, cabang aturan `Custom` pindah ke S-BOOT-28 (Lokasi `nav/sidebar.rs:visible`).
- N6, Custom Icon (`boot/custom_icon.rs`). Lakukan bersama-sama:
  - port `get_symbols`/`to_symbol`;
  - hapus cabang rekaman di `boot/mod.rs:get_bootinfo`;
  - hapus `custom_icons` dari daftar key `record-boot.sh` dan dari `data/boot-administrator.json`;
  - hapus baris Custom Icon di `data/boot-guard.sql`;
  - hapus pengecualian `custom_icons` di uji `boot/snapshot.rs:rekaman_lengkap`;
  - perbarui S-BOOT-22 dan catatan upstream map baris Boot Desk;
  - pembandingnya boot oracle v4: `kt4-icon-plain` dan `kt4-icon-stroke` (`<symbol …>`).
- SQL varian sidebar sudah menghapus Module Def `Private` sebelum INSERT. Pertahankan itu bila varian ditambah.
- `can_submit` Administrator v4 ada di `boot_db.rs`.

**S8**:

- Method audit `search_link` (W1) dan `get_submitted_linked_docs` (W11).
- Data `KT Link V4` (`ignore_user_permissions`, `link_filters`, `show_title_field_in_link`, `enabled`).
- `validate_link_and_fetch` (W3) belum diverifikasi spec.
- Sesudah W4, `reportview.rs:add_user_info` menjadi `pub(crate)` untuk S13; catat di handoff.

**S10**:

- `upload_file` adalah target integrasi `write/harness/{multipart_echo,fs_check}` (S3).
- `FsUndo`/`AfterRollback::Fs`/`apply_fs` (S1) dan dependency `image`/`zip`/`md-5` sudah siap.
- `kt4-attach-1` sudah penuh (`max_attachments` 3). Pakai `kt4-attach-2` atau dokumen `e2e-` baru.
- Berkas unggahan di oracle hidup wajib dihapus di akhir uji (bagian "Semua tahap").

**S12**:

- Keputusan spike di bagian 6.
- `RealtimeSink`, `publish_realtime`, dan `CommitFlush` (S1) adalah titik pasang. Lokasi S-DOC-09 kini
  `after_commit.rs:DiscardSink`.
- Target penerimaan pertama: `tests/sio_live.rs` dan `write/harness/realtime_poll`.
- KT Restricted (hanya System Manager) untuk penolakan `doctype_subscribe`.
- Spec dua proses wajib memanggil `requireSecondProcess()`.

**S13**:

- `get_docinfo` (method audit).
- Submodul `hooks/comment.rs` mengikuti kontrak `SUBMODULES` (interfaces.md bagian 3).
- Data share KT Validate `kt4-validate-1`, KT Owned `kto-admin-4`, dan KT Types `ktt-shared-1`.

**S14** (tambahan G1-fix, review G1 A-7):

- S-HTTP-23 (`response.rs:content_disposition`, escape `\N{nama}`, D-4, "M7 (hardening; jangkar diputuskan S14)")
  dibuat S7 di `ab6a83d` di luar tabel "Alokasi ID stub baru" dan tidak disebut handoff-s07 maupun handoff ini.
  Baris itu kini dicatat sebagai alokasi susulan di `decisions.md`, dan ikut daftar baris yang jangkarnya diputuskan
  S14. Hitungan ±40 baris S14 (plan.md bagian 3.2, rincian S14) dibuat sebelum baris ini ada.

## 11. Lingkungan dan pembersihan

- **Oracle**: image v4 `karat-oracle:v16.63.1` (`a5e0c81e96d6`, fixture-hash `32b8cad38f699454`). DB dipulihkan dari
  snapshot v4, dan berkas site cocok dengan manifest (bagian 3). Jendela sudah ditutup, jadi agen gelombang 2 kembali
  memakai kunci bersama (`oracle_lock_shared`).
- **Image `karat-oracle:v16.63.1-v3`** (`f70b27728024`) disimpan untuk jalan kembali sampai review G1 selesai.
- **Dihapus**: DB `karat_m4g1` dan user `karat_m4g1` (tidak ada `_pristine`), `var/sites-karat_m4g1`, 15 kunci Redis
  `karat_m4g1|*`, dan `window.env` scratch.
- **Pemeriksaan sesudahnya**:
  - tidak ada proses `karat serve` dan port 18510 bebas;
  - Redis `karat_m4*` 0 kunci;
  - `SHOW DATABASES LIKE 'karat%'` hanya `karat_citest`, `karat_dev`, `karat_difftest`, `karat_pristine`;
  - tidak ada `var/sites-karat_m4*`.
- **Sumber daya**:
  - MariaDB `Max_used_connections` 41 (< 120);
  - `df -h /`: 12 GB tersisa (89%);
  - `/home` (tempat `target/`): 86 GB tersisa. `scripts/prune-target.sh` di awal G1 memangkas `target/` dari 23 GB
    ke 4,5 GB.
- **Belum terhapus**: bagian 8 butir 11.
- **Oracle hidup sesudah jendela**: Error Log baru 0 selama migrate. Run CI memulihkan oracle di akhir, jadi jejak
  perekam G1 (login, `gen-data`, E2E, self-test) sudah hilang.
