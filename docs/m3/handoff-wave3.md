# M3: serah terima gelombang 3 (Gerbang 3)

Ditulis tahap Gerbang 3 (G3), 10 Desember 2026, setelah ketujuh tahap gelombang 3 (S6 lanjutan K5, S11, S12, S13,
S14, S17, S18) melapor `done`. Isinya hasil gerbang, antarmuka yang benar-benar ada di HEAD, cara uji, status
acceptance M3 dan butir K, serta apa yang harus diketahui S15 (suite, paralel, bolak-balik) dan S16 (penutupan).
Kontrak tetap [interfaces.md](interfaces.md) dan [decisions.md](decisions.md); kepemilikan di [owners.tsv](owners.tsv);
tindak lanjut keputusan final di [handoff-keputusan.md](handoff-keputusan.md). Gelombang sebelumnya:
[handoff-wave1.md](handoff-wave1.md), [handoff-wave2.md](handoff-wave2.md).

## 1. Hasil Gerbang 3

- **Working tree** bersih saat gerbang dimulai (percobaan pertama, 9 Desember) dan saat dilanjutkan (HEAD `c0a4c84`,
  10 Desember). Tidak ada sisa pekerjaan tahap yang belum di-commit. Penanda `// M3 G3` sudah tidak ada: S13 dan S14
  menyambung hapus ke `karat_doc::delete` (S12) sendiri setelah S12 masuk HEAD (bagian 6 dan 7), sehingga langkah
  "sambungkan delete tertunda" tidak menyisakan kerja.
- **Lingkungan.** Server di-reboot sekitar 09.54 WIB 10 Desember; container oracle berhenti (`Exited (255)`). Oracle
  dinyalakan lagi dengan `make oracle-up` (tahap pertama `scripts/ci.sh full`, idempoten, image tidak dibangun ulang).
  Redis Karat (`karat-redis-cache-1`, 127.0.0.1:6320) kosong setelah reboot.
- **Commit G3** (perbaikan integrasi):
  - `c81743b` (ORCH): baris `G3` di owners.tsv.
  - `5a80b0e` (atas nama S13, K7): `crates/karat-http/tests/router.rs:method_http_dan_guest` mengikuti sanitasi
    Guest nyata (sebelumnya mengharap 501 S-HTTP-11; patch S13 dari working tree).
  - `fa02ff4` (FR-DOC-1, FR-DOC-3, M3-D6): `docstatus.rs:cast_fieldtype` punya cabang `Time` lewat
    `validate::to_timedelta` (upstream `model/document.py:_validate_update_after_submit` →
    `Document.get_value`/`cast` → `utils/data.py:cast_fieldtype`). Tanpa itu update after submit dengan `start_time`
    teks yang sama dijawab 417 (`write/validate/sanitize` langkah 9, `write/lifecycle/uas_allowed`,
    `write/validate/set_only_once`). Uji DB `tests/doc_db.rs:update_after_submit_time_teks_klien`.
  - `d5d688c` (difftest H2): masker `<CLIENT_IP>` juga untuk skenario Guest/token dari IP sisi yang sudah dipelajari
    (`tabUser.last_ip` user_limited di `write/lifecycle/limited_token`).
  - `c0a4c84` (difftest M3-D13): dengan `--milestone`, skenario bergerbang dijalankan sebelum skenario di atas
    gerbang (`main.rs:gating_first`); tulisan `write/api/csrf_user_desk` (M4) tidak lagi menggagalkan dbdiff
    skenario M3 sesudahnya.
  - `82d70f9` (audit): serde/serde_core/serde_derive 1.0.229 → 1.0.230 di `Cargo.lock`. Versi 1.0.229 ditarik
    (yanked) dari crates.io sehingga `cargo deny check` gagal di advisories. Tidak ada dependency baru;
    `docs/deps.md` tetap.
  - `da6fc00` (difftest M3-D13, lanjutan `c0a4c84`): kelompok skenario di atas gerbang diurutkan stabil menurut
    milestone (`main.rs:gating_first`). Pada CI gerbang M2 `20261210T033613Z`, tujuh skenario M3 (`api/doc_method`,
    `api/rest_v1_create`, `api/rest_v1_update`, `api/rest_v2_crud`, `client/insert`, `client/save_submit`,
    `delete/permission`) gagal di langkah `dbdiff` (di luar gerbang, respons sama) karena berjalan sesudah
    `csrf_user_desk` (M4). Suite `write/` berpemulihan `--milestone M2` sesudahnya: 80 lulus, 2 di luar gerbang
    (`move_row`, `csrf_user_desk`).
  - Commit dokumen ini.
- **`make check`** hijau di `82d70f9` (fmt, clippy `-D warnings`, 70 binary uji, 917 lulus, 0 gagal, 1 diabaikan).
  **`cargo deny check`**: advisories ok, bans ok, licenses ok, sources ok.
- **`scripts/ci.sh full`** (gerbang bawaan M2) **LULUS** untuk `82d70f9` (stempel `20261210T033613Z`): oracle ok 9 s,
  rust ok 86 s (70 binary uji, 917 lulus, 0 gagal, 1 diabaikan; uji DB terhadap `karat_citest`), audit ok 3 s,
  e2e-oracle ok 24 s, difftest ok 751 s, e2e-karat ok 59 s.
  - Self-check 342/342 skenario, 3.422 langkah PASS.
  - Oracle vs Karat gerbang M2: 327 lulus, 0 gagal, 15 gagal di luar gerbang: enam `read/` M4/M5 (sama dengan
    Gerbang 2), `write/child/move_row`, `write/api/csrf_user_desk`, dan tujuh skenario M3 yang tercemar
    `csrf_user_desk` (diperbaiki `da6fc00`).
  - Dua kegagalan urutan `os.listdir` Gerbang 2 (`read/getpage_variants`, `read/meta/getdoctype_all_1`) sudah
    hilang oleh K12 (S18, `ef0ba78`), sejak CI `20261209T020312Z` (`5a80b0e`).
  - `scripts/ci.sh full` juga LULUS untuk `093e681` (commit pertama dokumen ini, stempel `20261210T035851Z`):
    difftest ok 757 s; oracle vs Karat gerbang M2 334 lulus, 0 gagal, 8 di luar gerbang (enam `read/` M4/M5,
    `move_row`, `csrf_user_desk`). Baris untuk HEAD akhir ada di `target/ci/history.tsv`.
- **Suite `write/**` oracle vs Karat berpemulihan, `--milestone M3`**, dbdiff penuh dan P1–P4, dua kali di `82d70f9`
  dengan hasil skenario identik. Karat :18290, DB `karat_m3g3`. Perintah sama dengan handoff-wave2 bagian 1:

  ```sh
  DIFFTEST_RESTORE=all DIFFTEST_PORT=18290 DIFFTEST_DB=karat_m3g3 DIFFTEST_SITES_DIR=var/sites-karat_m3g3 \
    DIFFTEST_FULL_DBDIFF=1 DIFFTEST_PARALLEL="p1 p2 p3 p4" DIFFTEST_PARALLEL_OUT=<file> \
    scripts/difftest.sh --only write/ --milestone M3
  ```

  | Subdirektori | File | Lulus | Gagal | Keterangan |
  | --- | --- | --- | --- | --- |
  | `write/` (datar) | 1 | 1 | 0 | |
  | `write/api/` | 10 | 9 | 1 | `csrf_user_desk`: milestone M4, di luar gerbang. `GET /desk` user non-Administrator masih D-4 (S-BOOT-01) sehingga token CSRF tidak bisa diambil; belum dikerjakan (M4) |
  | `write/child/` | 7 | 6 | 1 | `move_row`: langkah 6 `dbdiff` FAIL, langkah 3–5 DEV-25. Belum dikerjakan: K3 bagian `move_row` dan K4 milik S15 |
  | `write/client/` | 7 | 7 | 0 | |
  | `write/delete/` | 9 | 9 | 0 | |
  | `write/harness/` | 3 | 3 | 0 | |
  | `write/lifecycle/` | 6 | 6 | 0 | |
  | `write/naming/` | 13 | 13 | 0 | termasuk `delete_revert` dan `amend_names` (reset) |
  | `write/perm/` | 7 | 7 | 0 | termasuk `share_write` (DELETE 403) |
  | `write/validate/` | 15 | 15 | 0 | |
  | `write/version/` | 4 | 4 | 0 | |
  | **Jumlah** | **82** | **80** | **2** | 870 langkah PASS, 9 FAIL, 3 DEV; 1 gagal di gerbang (`move_row`), 1 di luar gerbang |

  **Tidak ada regresi.** Dibanding Gerbang 2 (51 skenario, 25 lulus), 25 dari 26 skenario yang dulu gagal karena
  501 gelombang 3 kini lulus, termasuk `write/child/savedocs_rows` (`set_local_name` baris child, S14). Yang ke-26,
  `move_row`, kini melewati REST v1 dan sampai ke selisih DEV-25 yang direncanakan; skenario ini menunggu K3/K4
  (S15). Ke-31 skenario baru gelombang 3 lulus kecuali `csrf_user_desk` (M4).
- **dbdiff penuh** (H6) GAGAL di run lengkap: 317 tabel, 12 berbeda, 0 dikecualikan. Analisis:
  - **Selisih nyata hanya dari `write/api/csrf_user_desk` (M4, di luar gerbang).** Di oracle, `GET /desk` mengisi
    `tabUser.last_known_versions` user_limited dan membuat token CSRF di sesi. Logout runner di akhir skenario lalu
    ditolak `CSRFTokenError`, sehingga sesi user_limited tertinggal (`tabSessions` 3 baris lawan 2) dan tidak ada
    Activity Log `Logout`. Di Karat `/desk` menjawab 501, logout berhasil, dan ada satu baris Activity Log
    `Logout` tambahan (38 lawan 37). Judul KT Owned `csrfd-0`/`csrfd-1` juga berbeda karena langkah POST tanpa
    token lolos di Karat.
  - **Sisanya geseran nomor placeholder.** Token `<Hn>`/`<TSn>` dbdiff penuh dinomori per sisi lintas tabel
    (`dbdiff.rs:full`, satu `SideNorm` untuk semua tabel menurut urutan nama). Satu baris tambahan di
    `tabActivity Log` menggeser semua nomor di tabel sesudahnya, sehingga KT Owned, KT Ref Doc (+Item), KT Simple,
    KT Types, KT Validate (+Row, +Tag), Sessions, User, dan Version tampak berbeda hanya di nomor (`<H81>` lawan
    `<H82>`, `<TS133>` lawan `<TS135>`).
  - **Bukti.** Run ketiga berpemulihan tanpa `csrf_user_desk` (81 skenario lain lewat `--only` per nama, perintah
    sama tanpa `DIFFTEST_PARALLEL`): 80/81 lulus (hanya `move_row`), **dbdiff penuh 317 tabel, 0 berbeda, LULUS**.
    Ini juga verifikasi K14 (`tabSessions`) terhadap oracle.
  - Catatan: dbdiff penuh hanya melihat efek skenario sesudah skenario `isolation: reset` terakhir, karena reset
    memulihkan kedua DB ke pristine. Efek `move_row` (berjalan sebelum skenario reset di `harness/`, `lifecycle/`,
    `naming/`, `perm/`) hanya tertangkap langkah `dbdiff` skenarionya sendiri.
- **Uji paralel** (M3-D13 butir 3; n = 50, dengan pemanasan):

  | Varian | Oracle run 1 | Karat run 1 | Oracle run 2 | Karat run 2 |
  | --- | --- | --- | --- | --- |
  | P1 sesi Admin `KT-.####` (gerbang) | 50/50, `current` 3 → 53 | **50/50, 3 → 53, LULUS** | 50/50 | **50/50, LULUS** |
  | P2 kunci baru (tanpa gerbang) | 43/50, 7x 500 `QueryDeadlockError` | 38/50, 12x 500 | 50/50 | 46/50, 4x 500 |
  | P3 token `user_limited` (tanpa gerbang) | 12/50, 38x 500 | 4/50, 46x 500 | 10/50 | 4/50 |
  | P4 sesi `user_limited` (tanpa gerbang) | 50/50 | 50/50 | 50/50 | 50/50 |

  Invarian (tanpa nama ganda, tanpa celah, `current` = awal + sukses) lulus di semua run kedua sisi. **Acceptance
  butir 3 lulus untuk Karat.** P2/P3 Karat lebih banyak deadlock daripada oracle; penyebabnya tingkat konkurensi,
  bukan beda logika (bagian 10, "P2/P3 dan konkurensi").
- **Bolak-balik** (`ROUNDTRIP_STAGE=G3 scripts/roundtrip.sh karat_m3g3`, DB hasil run 2 setelah Karat berhenti):
  **LULUS**.
  - 15 tabel berubah dari pristine: Activity Log, KT Owned, KT Ref Doc, KT Ref Doc Item, KT Series, KT Simple,
    KT Submittable, KT Types, KT Validate, KT Validate Row, KT Validate Tag, Series, Sessions, User, Version.
  - `bench migrate` 14 detik, rc 0.
  - `get_doc` 402 dokumen tanpa gagal (Series dan Sessions dilewati).
  - Skema sebelum = sesudah (6.989 baris).
- **Self-check `write/` berpemulihan** (`DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only write/ --repeat
  2`): 164/164 skenario (82 × 2), 1.620 langkah PASS, termasuk semua skenario `isolation: reset`.
- **Seed oracle.** Run berpemulihan dan CI memulihkan oracle dari snapshot di **awal** run, bukan di akhir. Setelah
  oracle vs Karat (termasuk tahap difftest `scripts/ci.sh full`), oracle hidup tertinggal dalam keadaan akhir suite:
  `write/perm/share_write` (reset) mengubah judul seed `kto-admin-4` dan `ktt-shared-1` menjadi `e2e-<uniq>-share-*`,
  ditambah dokumen `e2e-` skenario lain. Itu sebabnya adendum orchestrator 2 terjadi. G3 memulihkan oracle setelah CI
  terakhir (`bash -c 'source scripts/harness.sh; restore_oracle'`): `kto-admin-4` berjudul `Owned admin 4`,
  `ktt-shared-1` berjudul `Types shared 1`, counter `''` 12, `KT-` 2, `KTS-` 7. Tahap yang memakai oracle hidup tanpa
  pemulihan setelah CI atau run berpemulihan harus memeriksa dulu (atau meminta pemulihan), bukan menganggapnya
  pristine.

## 2. Status acceptance M3

| # | Butir (plan.md awal) | Status di HEAD | Sisa / pemilik |
| --- | --- | --- | --- |
| 1 | Suite `write/` lulus 100%, respons sama dan dbdiff kosong | 80/81 skenario bergerbang lulus; dbdiff penuh kosong bila skenario M4 `csrf_user_desk` tidak ikut | `move_row` (K3/K4, S15); keputusan cara dbdiff penuh memperlakukan skenario di atas gerbang (bagian 9), S15/ORCH |
| 2 | Jalur error lulus di setiap pintu masuk | Semua langkah error yang ada lulus | Celah cakupan per pintu masuk (bagian 9), S15 |
| 3 | 50 insert paralel `KT Series` tanpa nama ganda | **Lulus** (P1 Karat 50/50 dua kali, invarian lulus) | Keadaan dingin K15 (bagian 10), ORCH |
| 4 | Uji bolak-balik | **Lulus** (`karat_m3g3`, 402 dokumen) | S15 mengulang terhadap `karat_difftest` di CI M3 |
| 5 | Tidak ada stub ber-"Dihapus di" M3 | 2 baris tersisa: S-AUTH-09, S-DOC-04 (bagian 3) | S16 (K8) |
| 6 | ADR 0004 diterima | **Selesai** (final 8 Desember, varian D+; pengaman K5/K6 masuk HEAD) | – |
| 7 | `scripts/ci.sh full` lulus untuk HEAD, `docs/` mutakhir | ci full gerbang M2 lulus (bagian 1) | S16: `KARAT_MILESTONE=M3`, dokumen penutupan |

Status butir K ([handoff-keputusan.md](handoff-keputusan.md)):

| Butir | Status | Commit / sisa | Pemilik sisa |
| --- | --- | --- | --- |
| K1 `html_oracle.rs` DEV27 bertiga, assert nh3 | Selesai | `62159ea` (S17) | – |
| K2 `__Auth` baris child asing | Selesai | `a4fee90` (S17) | – |
| K3 uji DB `child_db.rs` | Selesai | `53e1c48` (S17) | – |
| K3 `move_row.yaml` konvergen | Sisa | `move_row` langkah 6 `dbdiff` FAIL, langkah 3–5 DEV-25 | S15 |
| K4 teks DEV-25 diperluas | Sisa | DEV-25 belum menyebut `__Auth`, alasan keamanan, syarat pemicu | S15 |
| K5 manifest controller D+ | Selesai | `a3afa7d` (S6) | – |
| K6 `internal_with`, `internal_use`, Comment sempit, rekaman hapus | Selesai | `296bdd1`, `0c8e460` (S12); `grep '== "Version"' lifecycle.rs` kosong | – |
| K7 sanitasi Guest `spawn_blocking` | Selesai | `2d8d021` (S13), uji router `5a80b0e` (G3) | – |
| K8 errata E-14/E-15, registri, `KARAT_STUB_GATE` | Sisa | belum dimulai | S16 |
| K9 `docs/m3/report.md` | Sisa | belum dimulai | S16 |
| K10 interfaces.md bagian 11 "berlaku", owners.tsv | Sebagian | baris owners.tsv gelombang 3 ada; blok "Direncanakan" masih ada | ORCH/S16 |
| K11 catatan rencana M4 | Bukan kerja M3 | – | ORCH (rencana M4) |
| K12 urutan `os.listdir` | Selesai | `da1d0c3` (ORCH), `ef0ba78` (S18); CI gerbang M2 hijau | – |
| K13 list/dict nilai kolom | Selesai | `b6e682e`, `f507ca3` (S17); S-DOC-07 dihapus | – |
| K14 `tabSessions` dbdiff penuh | Selesai | `f50ee94` (S18); terverifikasi terhadap oracle di G3 | – |
| K15 meta dingin di transaksi | Menunggu keputusan | P1 dingin Karat lebih buruk dari oracle (laporan S13/S14; bagian 10) | ORCH |
| K16 interfaces.md mengejar HEAD | Sisa | daftar di bagian 10 | S16 |

## 3. Stub dan deviasi gelombang 3

- **Registri** 83 baris (Gerbang 2: 87). Dihapus: S-HTTP-11, S-HTTP-16, S-HTTP-17 (S13), S-DOC-06 (S11), S-DOC-07
  (S17), S-DOC-11 (S14). Baru: S-HTTP-21 (S13; diperluas bagian (b) `as_csv` dan key dict yang menutupi method
  Document), S-DESK-01 (S14; `delete_items` > 10 item, M4, plus dua kasus D-4 ≤ 10 item). Diubah: S-DOC-04
  (S11, S12), S-DOC-12 (S12: controller Comment sempit, hapus DocType virtual/`DocType`), S-DOC-15 (S11:
  `format.rs`), S-DOC-16 (S17: baris child virtual pindahan S-DOC-07), S-DOC-17 (S12: `check_attachments`), S-DOC-18
  (S14: `check_queue_in_background`), S-HTTP-02 (S14: dipersempit), S-MISC-05 (S11: `format.rs`, Babel selain en).
- **Masih ber-"Dihapus di" M3** (acceptance butir 5, milik S16/K8, jangan dikerjakan tahap lain):
  - `S-AUTH-09` (`login.rs:guard_user_notifications`): ditulis ulang ke M6 sesuai U2/K8.
  - `S-DOC-04`: sisanya hanya "Link ke DocType virtual" di `crates/karat-doc/src/links.rs` (komentar `STUB S-DOC-04`).
    Menurut K8/K16 bagian itu dipindah ke S-DOC-16 (M7) dan baris S-DOC-04 dihapus. Teks S-DOC-16 saat ini masih
    menyebut "Link ke DocType virtual masih di S-DOC-04".
- **Deviasi**: DEV-29 baru (S12, job `enqueue_after_commit` `delete_dynamic_links` dijalankan sinkron setelah commit,
  `karat-http after_commit::run_ready`). DEV-1 diperluas (S14, `bulk_update` `failed_docs[*].exc`). DEV-26 tidak
  dipakai (syaratnya tidak terpenuhi). DEV-25 belum diperluas (K4, S15).

## 4. S6 lanjutan: K5 (manifest controller D+)

Commit: `a3afa7d`.

- `oracle/scripts/gen_core_controllers.py`: kunci `init`, `class_attrs`, `properties` (termasuk `cached_property`),
  `fingerprints` (`hook:`/`override:`/`whitelisted:`/`init:`/`method:`/`module:`; `sha256(ast.dump)[:16]`), kunci
  `generator` mencatat Python 3.14.8. JSON dibangkitkan ulang byte-identik.
- `crates/karat-doc/src/controller.rs`: field baru `CoreController::{init, class_attrs, properties, fingerprints}`,
  `has_hook` benar untuk semua event bila `init` tidak kosong (Address, File, Personal Data Deletion Request, Sidebar
  Item, User), `controller::no_feed_on_delete(doctype) -> FrappeResult<bool>` dan `CoreController::no_feed_on_delete`.
- Uji: `cargo test -p karat-doc --test core_controllers` (10 uji: pin sidik jari Activity Log, Comment, Version;
  tripwire `override_doctype_class`/`extend_doctype_class`), `cargo test -p karat-doc --lib controller::`.
- Pembangkitan ulang: perintah di handoff-keputusan K5. Bila Python container berganti, semua sidik jari berubah dan
  pin di `core_controllers.rs` dibangkitkan ulang bersama.

## 5. S12: hapus, backlinks, K6

Commit: `296bdd1` (K6), `39b216e`, `1b10670`, `0c8e460` (K6 rekaman hook), `41d623c`, `5b25221`.

- `crates/karat-doc/src/delete.rs`: `delete_doc(ctx, doctype, name, &DeleteOpts) -> FrappeResult<Deleted>`
  (`model/delete_doc.py:delete_doc`; `DeleteOpts { force, ignore_doctypes, ignore_permissions, ignore_on_trash,
  ignore_missing (bawaan true), delete_permanently }`, `Deleted::{Missing, Done}`), `delete_bulk(ctx, doctype,
  items) -> FrappeResult<Vec<String>>` (commit per item, mengembalikan item gagal; interfaces.md masih `()`, K10/K16),
  `delete_dynamic_links` + nama job `DELETE_DYNAMIC_LINKS` (DEV-29), `submitted_message`, `bulk_next`. Lock
  `FOR UPDATE NOWAIT`, Deleted Document lewat `db_insert`, feed Comment `Deleted` lewat `lifecycle::insert` Internal,
  `check_attachments` (D-4 S-DOC-17).
- `crates/karat-doc/src/backlinks.rs`: `check_no_back_links_exist` (dipanggil `lifecycle` setelah `on_cancel`),
  `get_linked_docs`, `get_dynamic_linked_docs`, `check_if_doc_is_linked`, `check_if_doc_is_dynamically_linked`,
  `raise_link_exists_exception`, `link_exists_message`, `LinkMethod::{Delete, Cancel}`.
- `crates/karat-core/src/urls.rs`: `get_url`, `get_url_to_form`, `get_link_to_form` (dipakai pesan "Amendment Not
  Allowed").
- K6: `ControllerRegistry::internal_with`, `DocFlags::internal_use`, `crates/karat-doc/src/comment.rs`
  (`CommentController` sempit, `post_insert_is_noop`). `grep '== "Version"' lifecycle.rs` kosong.
- Uji: `KARAT_TEST_SITES=… cargo test -p karat-doc --test delete_db --test hook_order` (`delete_db` satu uji
  berurutan, golden oracle 20 kasus, butuh DB pristine: counter `KT-` = 2). Skrip perekam golden tidak di-commit
  (tidak ada path pemilik); hasilnya tertanam sebagai `GOLDEN` di `delete_db.rs`.
- Skenario `write/delete/` (9): `rest_basic`, `link_static`, `link_dynamic`, `child_rows`,
  `submit_cancel_amend_delete` (ditulis `isolation: shared`, bukan reset seperti plan bagian 5: dokumen akar dibuat
  lewat v2 ber-`name`), `permission`, `items_bulk`, `cancel_linked`, `disable_message`.

## 6. S13: REST tulis, method dokumen, `run_doc_method`, K7

Commit: `73a0281`, `ffb62fb`, `1a239fc`, `c1a992b`, `2d8d021` (K7), `3f789ce`, `4939e5b`; G3 `5a80b0e`.

- `crates/karat-desk/src/rest/write.rs`: `create_v1`, `update_v1`, `delete_v1`, `create_v2`, `update_v2`, `delete_v2`,
  `get_request_form_data`, `register`. DELETE memakai `client_write::delete_doc` (non-child ke
  `karat_doc::delete::delete_doc`, `ignore_missing=false`).
- `crates/karat-desk/src/handler.rs`: `run_doc_method` v1 (`frappe/handler.py:run_doc_method`, lewat
  `MethodSpec::unchecked`) dan v2 (`frappe/api/v2.py:run_doc_method`, `v2_spec`, `run_doc_method_v2_bound`).
  `crates/karat-desk/src/rest/mod.rs`: `doc_attr`, `getattr_whitelisted`, `is_whitelisted_fn`, `controller_class_name`.
  `crates/karat-doc/src/ops.rs:run_method_on` (submit/cancel/discard; rename, `add_comment`, method controller D-4
  S-HTTP-21).
- K7: `crates/karat-http/src/pipeline.rs:sanitize_guest_form_dict(ctx, spec)` (async; interfaces.md:379 masih menulis
  bentuk sinkron) dipanggil di `call_whitelisted` setelah `is_whitelisted`; nilai HTML > 64 KiB lewat `spawn_blocking`
  dengan semaphore `available_parallelism`.
- Uji: `cargo test -p karat-http` (termasuk `router.rs:method_http_dan_guest`, uji `/ping` selama sanitasi besar),
  uji DB karat-desk/karat-http dengan `KARAT_TEST_SITES`.
- Skenario `write/api/` (10): `rest_v1_create`, `rest_v1_update`, `rest_v2_crud`, `rest_child` (KT Ref Doc, bukan KT
  Parent, supaya counter `''` tidak tersentuh), `doc_method`, `run_doc_method`, `commit_rollback`, `guest`,
  `csrf_user_cookie`, `csrf_user_desk` (M4).

## 7. S14: `frappe.client` tulis, savedocs, aksi Desk

Commit: `b5a4b1f`, `4a767e4` (ORCH), `5ec1b87`, `466d89e`, `90af77f`, `779884d`, `c7c9ea6`, `542df7a`, `e0b1429`,
`8af553f`, `4275181`, `3f8455e`, `f1cb7d0`, `1061646`, `427644b`.

- `crates/karat-desk/src/client_write.rs`: `insert_doc(ctx, Map) -> FrappeResult<DocState>` (`client.py:insert_doc`;
  baris child lewat induk), `delete_doc(ctx, &str, &Json)` (`client.py:delete_doc`), `response_dict`, `py_dict`,
  `register`; `pub(crate)` `check_controller`, `doc_from_dict`, `get_doc2`, `first_arg_error`. Method:
  `frappe.client.{insert, insert_many (batas 200), save, set_value, submit, cancel, delete, bulk_update}`.
- `crates/karat-desk/src/form/save.rs`: savedocs `Submit`/`Update`/`Cancel`, `doc` bukan objek, `set_local_name`
  baris child; `frappe.desk.form.save.{cancel, discard}`. `form/load.rs:restore_masked` menjadi `pub`.
- `crates/karat-desk/src/delete_items.rs`: ≤ 10 item ke `karat_doc::delete::delete_bulk`; > 10 item D-4 S-DESK-01.
- Uji: `KARAT_TEST_SITES=… cargo test -p karat-desk --lib client_write` (modul `tests::db`, statement pertama sebelum
  `getseries` untuk `insert_doc` dan save baru, M3-D5).
- Skenario `write/client/` (7): `insert`, `insert_many`, `set_value`, `save_submit`, `delete_bulk_update`,
  `savedocs_actions`, `desk_cancel_discard`. Langkah token sengaja di akhir (respons token mengganti cookie sesi).

## 8. S11, S17, S18

- **S11 (Version, `format_value`)**. Commit: `f61bf1b`, `eb919d6`.
  - `crates/karat-doc/src/version.rs`: `get_diff(env, old, new, &Metas, &DocFlags)` (async, publik; child `added`/
    `removed`/`row_changed`, amendment lewat `_amended_from`, judul Link), `save_version` (memuat dokumen asal
    amendment, `internal_use`).
  - `crates/karat-doc/src/format.rs`: trait `FormatEnv`, `CtxEnv::new(ctx)`, `FormatSettings::load`, `format_value`,
    `get_formatted`, `get_field_currency`, `get_field_precision`, `fmt_money`, `format_date`/`format_time`/
    `format_datetime`/`format_duration`, `time_fromisoformat`, `parse_iso_date`. Markdown Editor dan Table
    MultiSelect di `format_value` dijawab `FrappeError::internal` (tidak terjangkau dari diff Version).
  - Uji: `cargo test -p karat-doc --test format_oracle` (2.325 kasus `format_value`, 32 `get_diff`, maks 10 D-4).
  - Skenario `write/version/` (4): `child_version`, `version_format`, `version_format_types`, `amend_version`.
- **S17 (K1, K2, K3 uji DB, K13)**. Commit: `62159ea`, `a4fee90`, `472a342` (ORCH), `53e1c48`, `78d0cdf` (ORCH),
  `b6e682e`, `f507ca3`.
  - K13 di `crates/karat-doc/src/db.rs` (`Upstream`, `mysqldb_args`, `mogrify_named`, `py_bytes_repr`),
    `child.rs:check_delete_names`, `single.rs`; `db::update_sql` menerima log `Syntax error in query`.
    `karat_core::ExcType::{ArithmeticError, OverflowError}`.
  - Uji: `cargo test -p karat-core --test html_oracle` (K1), `KARAT_TEST_SITES=… cargo test -p karat-doc --test
    child_db --test list_dict_db` (K2/K3/K13).
  - Skenario `write/validate/list_dict` (18 langkah). KT Single list/dict hanya diuji DB (reset wajib untuk Single).
- **S18 (K12, K14)**. Commit: `da1d0c3` (ORCH), `ef0ba78`, `f50ee94`.
  - `crates/karat-difftest/src/listdir.rs` (opsi skenario `listdir_order: [{path, form: keys|js_templates,
    source}]`), `dbdiff.rs:{FullRule, FULL_RULE_TABLES, full_table}`, `TableRule.full` (hanya `tabSessions`, hanya
    dbdiff penuh).
  - Uji: `cargo test -p karat-difftest`, `KARAT_TEST_SITES=… cargo test -p karat-difftest --test dbdiff_db`.
  - K14 terverifikasi terhadap oracle di Gerbang 3 (bagian 1, run tanpa `csrf_user_desk`).

## 9. Untuk S15 (suite, paralel, bolak-balik)

- **Daftar kerja suite.** Semua 11 subdirektori sudah mencapai target plan bagian 5.1 (82 file; `validate/` 15
  karena `list_dict`). Sisa bergerbang hanya `write/child/move_row`: K3 bagian skenario (pindahkan `db_check`,
  hapus `deviation` langkah PUT bila respons identik, dua langkah penutup `{items: []}`) dan K4 (teks DEV-25:
  cakupan `__Auth`, alasan keamanan, syarat pemicu, rujukan uji `child_db.rs`). Saat ini langkah 3–5 DEV-25 dan
  langkah 6 `dbdiff` FAIL (oracle memindah baris `ra` ke B, Karat tidak).
- **dbdiff penuh dan skenario di atas gerbang.** Dengan `KARAT_MILESTONE=M3` (S16), tahap difftest CI menjalankan
  dbdiff penuh setelah semua skenario, termasuk `csrf_user_desk` (M4), sehingga gagal sampai `/desk` non-Administrator
  ada (bagian 1). Pilihan untuk S15 (perubahan harness, putusan bersama ORCH):
  - (a) dbdiff penuh diambil tepat setelah kelompok skenario bergerbang (`gating_first` sudah mengurutkannya), dan
    skenario di atas gerbang dijalankan sesudahnya. Konsisten dengan arti `--milestone` (skenario di atas gerbang
    tidak menentukan hasil); efek DB skenario M4 tetap terlihat di langkah `dbdiff` skenarionya.
  - (b) membiarkan dbdiff penuh gagal sampai M4 (CI M3 tidak bisa hijau).
  Rekomendasi G3: (a). Bukti bahwa tidak ada selisih lain: run tanpa `csrf_user_desk`, 0 tabel berbeda.
- **Membaca laporan dbdiff penuh.** Nomor placeholder lintas tabel (bagian 1): mulai dari tabel pertama yang berbeda
  menurut urutan nama; tabel sesudahnya yang hanya berbeda di nomor `<Hn>`/`<TSn>` adalah geseran. Penomoran ulang
  per tabel bisa dipertimbangkan, tetapi rujukan nama lintas tabel (Version `docname`, child `parent`) ikut
  dibandingkan lewat nomor bersama, jadi jangan dilonggarkan tanpa keputusan.
- **Celah jalur error per pintu masuk** (acceptance butir 2, plan bagian 5.2: setiap jalur lewat REST v1, REST v2,
  `frappe.client`, `savedocs`, sebagai Administrator dan minimal satu user terbatas). Dipetakan dari 378 langkah
  error (status oracle ≥ 400) suite G3 menurut pintu masuk, user, dan nama langkah; ditambah `desk/savedocs_errors`:

  | Jalur error | Sudah tercakup | Celah |
  | --- | --- | --- |
  | Mandatory | v1 (Admin, user_limited), v2 (Admin, user_limited), `frappe.client` (Admin, user_limited), savedocs (user_limited; Admin di `desk/`) | – |
  | Link tidak valid | v1 (`rest_v1_create`, `table_multiselect`), v2 (`rest_v2_crud`), savedocs (`select_link`, `dynamic_link`, `desk/savedocs_errors`); semuanya Administrator | `frappe.client` (insert/save/set_value) dengan Link tidak ada; user terbatas di pintu mana pun |
  | Duplikat | v1 (`harness/uniq_names` 409), `frappe.client` (`unique_duplicate` 417, amend ganda 409), savedocs (`field_autoname`, `prompt`, `unique_duplicate`); semuanya Administrator | REST v2; user terbatas |
  | Konflik `modified` | v1 (`rest_v1_update`), `frappe.client.save` (`save_submit`), `run_doc_method` v1/v2 (Admin); savedocs (`lifecycle/submit_cancel` user_limited, `lifecycle/single`, `desk/savedocs_errors`) | REST v2 (PATCH dengan `modified` basi); user terbatas lewat v1/v2/`frappe.client` |
  | Transisi `docstatus` ilegal | v1 (`docstatus_errors` user_limited, `doc_method` Admin), v2 (`doc_method` discard ulang, Admin), `frappe.client` (`save_submit`, `submit_cancel_amend_delete`, Admin), Desk/savedocs (`desk_cancel_discard` Admin, `lifecycle/*` user_limited) | v2 dan `frappe.client` oleh user terbatas |
  | Permission ditolak | v1, v2, `frappe.client`, savedocs, `run_doc_method`; user_limited, user_perm, user_website, Guest | – |

  Pemetaan ini heuristik (nama langkah dan pintu masuk, karena runner tidak menyimpan body respons); periksa ulang
  saat menulis skenario pengisi. Skrip bantu pemetaan (membaca YAML skenario dan status `[oracle/karat]` di log
  runner) tidak di-commit karena tidak ada path pemilik untuknya; jalurnya ada di laporan akhir G3.
- **Paralel.** P1 Karat lulus dengan pemanasan. P2/P3 lebih buruk dari oracle karena konkurensi (bagian 10). Untuk
  keadaan dingin (`DIFFTEST_PARALLEL_WARMUP=0`), lihat K15.
- **Bolak-balik** terhadap `karat_difftest` lewat CI M3 (`stage_difftest` langkah 7) setelah S16 menaikkan milestone.
- **Pola skenario** dari gelombang 3: langkah Guest/token di akhir skenario atau dengan header `Cookie: ""` (respons
  Guest/token mengganti cookie sesi di jar); KT Parent/KT Submittable dibuat lewat `POST /api/v2/document/<dt>`
  ber-`name` supaya counter `''`/`KTS-` tidak tersentuh di self-check tanpa pemulihan; capture dengan path ber-`[`
  ditulis sebagai block mapping YAML; `docs` parsial `run_doc_method` atas dokumen tersimpan wajib membawa
  `creation` dan `owner`.

## 10. Untuk S16 (penutupan) dan isu terbuka

- **K8** (S16): S-AUTH-09 ke M6, sisa S-DOC-04 ("Link ke DocType virtual", `links.rs`) ke S-DOC-16 lalu baris
  S-DOC-04 dihapus, label penundaan S-DOC-13/15/20, jangkar S-DESK-01/S-HTTP-21/S-DOC-12, E-14/E-15, `stub_registry.rs`
  + `KARAT_STUB_GATE`, `KARAT_MILESTONE=M3` di `scripts/ci.sh`.
- **K9** (S16): `docs/m3/report.md`.
- **K10/K16** (ORCH, S16): `interfaces.md` bagian 11 masih memuat blok "Direncanakan" (K5/K6 sudah masuk: `a3afa7d`,
  `296bdd1`). Yang perlu dicatat: `CoreController` field baru dan `CoreController::no_feed_on_delete`, jenis kunci
  fingerprint, `internal_with`, `DocFlags::internal_use`, `delete_bulk -> FrappeResult<Vec<String>>`,
  `sanitize_guest_form_dict(ctx, spec)` async (interfaces.md:379), `single::update_single` tanpa S-DOC-07
  (interfaces.md:413), dan daftar handoff-wave2 bagian 10 (`shadow::path_for_action`, `dispatch::set_tracer`,
  `db::db_update_filtered`, `defaults::new_child_template`, tambahan `child.rs`, `get_user_info_detached`), plus
  antarmuka bagian 4–8 dokumen ini.
- **Dokumen basi** (S16): `docs/m3/validation.md`, `docs/m3/interfaces.md:379`, `docs/m3/lifecycle.md` (134, 900, 916),
  `docs/upstream-map.md` baris REST API masih menyebut S-HTTP-11/16/17 sebagai stub. `CLAUDE.md` bagian Status masih
  "M3 belum dimulai", 82 baris stub (sekarang 83), DEV-1..23 (sekarang DEV-1..25, 27, 28, 29).
- **P2/P3 dan konkurensi** (tanpa gerbang; untuk S15/ORCH). Karat memakai SQL `getseries` yang sama dengan upstream
  (`model/naming.py:getseries`: `SELECT … FOR UPDATE` lalu `INSERT` bila kunci belum ada). Oracle melayani paling
  banyak 8 request serentak (`gunicorn --workers=2 --threads=4`), Karat sampai 16 transaksi (pool
  `karat_db::DEFAULT_MAX_CONNECTIONS`). Eksperimen SQL murni di DB sementara (prosedur setara `getseries`, 50
  transaksi, start serentak, `xargs -P C`): C = 8 → 7 deadlock (43/50, sama dengan P2 oracle run 1), C = 16 → 15
  deadlock (35/50), konsisten di tiga ulangan. Gelombang pertama yang mengunci gap kunci baru menghasilkan C − 1
  deadlock; tidak ada beda logika. Pilihan bila perbandingan setara diinginkan: knob ukuran pool untuk difftest
  (antarmuka baru, keputusan ORCH). Tidak ada perubahan Karat di G3.
- **K15 keadaan dingin** (ORCH, belum diputuskan). S13/S14 mengukur P1 dingin Karat 20–35/50 (oracle 43/50). Dugaan G3
  (belum diukur): faktor konkurensi yang sama ikut memperbesar jumlah 1020 per gelombang (oracle maksimal 7 = 8 − 1).
  Opsi tetap seperti K15: loader `karat-meta` lewat koneksi lepas atau single-flight per DocType.
- **Anotasi `listdir_order`** belum ada untuk `read/getpage_desktop` dan `desk/after_desk_load` (halaman desktop juga
  dari `os.listdir`); saat ini urutannya kebetulan cocok (S18). Pemilik skenario/ORCH.
- **Rapikan kecil** (tanpa perubahan perilaku): `crates/karat-doc/src/ops.rs:check_if_latest` salinan fungsi privat
  `lifecycle.rs` (S13).
- **User MariaDB** `karat_m3*@%` (dibuat `karat-env.sh`) masih ada untuk tahap yang sudah selesai; DB-nya sudah
  di-DROP. `DROP USER` belum dilakukan G3.
- **`delete_db::hapus_dan_cek_link`** mengharap DB pristine (counter `KT-` = 2); jalankan di DB segar, bukan setelah uji
  paralel.
