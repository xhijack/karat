# M3: serah terima gelombang 2 (Gerbang 2)

Ditulis tahap Gerbang 2 (G2), 8 Desember 2026, setelah keenam tahap gelombang 2 (S4, S6, S7, S8, S9, S10) melapor.
Isinya antarmuka yang benar-benar ada di HEAD, cara uji, hasil gerbang, dan apa yang harus diketahui gelombang 3
(S11 Version, S12 hapus/backlinks, S13 REST tulis, S14 `frappe.client` tulis). Kontrak tetap
[interfaces.md](interfaces.md) dan [decisions.md](decisions.md); kepemilikan di [owners.tsv](owners.tsv). Gelombang 1:
[handoff-wave1.md](handoff-wave1.md).

## 1. Hasil Gerbang 2

- **Working tree** saat gerbang dimulai (HEAD `5fb0110`): tidak ada sisa pekerjaan tahap yang belum di-commit. Yang
  belum di-commit hanya suntingan dokumen keputusan orchestrator (sesi keputusan final 8 Desember: ADR 0003/0004/0005,
  `docs/deps.md`, `docs/deviations.md`, kemudian `docs/m3/{decisions,interfaces,plan}.md` dan
  `docs/m3/handoff-keputusan.md`). Bukan milik G2 dan tidak disentuh (bagian 10).
- **Commit G2** (perbaikan integrasi kecil):
  - `ba87710`: baris `G2` di owners.tsv (`-s ORCH`).
  - `93747ed` (FR-DOC-6, M3-D9, DEV-25): `child.rs:update_row` memanggil `db::db_update_filtered(ctx, row, meta,
    [parent, parenttype, parentfield])`. UPDATE DEV-25 dan pemetaan error 1406/1062 kini satu jalur;
    `server_errno`/`update_sql` duplikat di `child.rs` dihapus. Ini menutup permintaan adendum gelombang 1 (S7
    opsional, pemakaian oleh G2).
  - `dbb2351` (U2): sisa jalur baca S-DOC-01 dipindah ke S-DOC-12, dan baris S-DOC-01 dihapus. Sisa itu: DocType
    `DocType` (bootstrap), DocType/child virtual (`load.rs:get_doc_by`), DocType tidak dikenal, dan `onload`
    controller di `karat-desk/src/form/load.rs:getdoc`. Komentar `STUB` di kode dan
    `scenarios/read/perm/if_owner_shared.yaml` ikut diperbarui.
  - `9c68534` (FR-DOC-8, M3-D5): dua bacaan dipindah keluar transaksi. Pertama, `tabUser` sesi (`login.rs:
    login_manager` cabang resume → `user::get_user_info_detached`; upstream `LoginManager.set_user_info` →
    `get_cached_value`). Kedua, `tabPermission Type` (`rights.rs:doctype_ptype_map` lewat `sql::config_rows`; upstream
    `@site_cache`).
    - Sebelum perbaikan: 50 savedocs serentak sesi Administrator di DB pribadi menghasilkan 4x200 dan 46x500
      (1020).
    - Sesudah: 50/50, dan 50/50 untuk sesi `user_limited` ke KT Submittable.
    - Jalur token tetap membaca di transaksi seperti upstream. Uji baru `auth_db::user_info_resume_lewat_koneksi_lepas`.
  - `7918d37` (M3-D13 butir 3, H9): uji paralel mengirim satu insert pemanasan yang tidak dihitung sebelum counter
    awal dibaca (`Plan::warmup`, `Observed::warmup`; `DIFFTEST_PARALLEL_WARMUP=0` mematikannya). Alasan di bawah
    (P1).
  - Commit dokumen ini.
- **`make check`** hijau sebelum `7918d37` (fmt, clippy `-D warnings`, 67 binary uji, 821 lulus, 0 gagal, 1
  diabaikan). `cargo test -p karat-difftest` sesudah `7918d37`: 133 unit lulus. **`cargo deny check`**: advisories
  ok, bans ok, licenses ok, sources ok.
- **Self-check `write/` berpemulihan** (`DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --only write/`):
  51/51 skenario, 319 langkah PASS, termasuk semua skenario `isolation: reset` (`harness/reset_isolation`,
  `lifecycle/single`, `naming/{series_default, format_shared_counter, delete_revert, amend_names, autoinc_uuid,
  naming_rule}`, `perm/{defaults_user_perm, share_write}`).
- **Suite `write/**` oracle vs Karat berpemulihan, `--milestone M3`**, dua kali (sebelum dan sesudah `7918d37`, hasil
  skenario identik). Karat :18290, DB `karat_m3g2`. Perintah:

  ```sh
  DIFFTEST_RESTORE=all DIFFTEST_PORT=18290 DIFFTEST_DB=karat_m3g2 DIFFTEST_SITES_DIR=var/sites-karat_m3g2 \
    DIFFTEST_FULL_DBDIFF=1 DIFFTEST_PARALLEL="p1 p2 p3 p4" DIFFTEST_PARALLEL_OUT=<file> \
    scripts/difftest.sh --only write/ --milestone M3
  ```

  | Subdirektori | File | Lulus | Gagal | Gagal karena |
  | --- | --- | --- | --- | --- |
  | `write/` (datar) | 1 | 0 | 1 | `insert_simple_mandatory`: REST v1 insert (S13) |
  | `write/harness/` | 3 | 0 | 3 | REST v1 insert (S13) |
  | `write/lifecycle/` | 6 | 1 (`single`) | 5 | `docstatus_errors`, `limited_token`, `uas_allowed`: REST v1/v2 (S13); `discard`: `frappe.desk.form.save.discard` + savedocs Submit (S14); `submit_cancel`: savedocs Submit, `frappe.desk.form.save.cancel` (S14), amend dari asal belum cancelled (`get_link_to_form`, S12) |
  | `write/naming/` | 13 | 10 | 3 | `v2_name_set`: REST v2 (S13); `amend_names`: savedocs Submit (S14); `delete_revert`: `frappe.client.delete` (S12/S14) |
  | `write/child/` | 7 | 0 | 7 | `insert_rows`, `move_row`, `update_rows`, `errors`, `table_multiselect`: REST v1/v2 (S13); `client_insert_child`: REST v1 + `frappe.client.insert` (S13, S14); `savedocs_rows`: `set_local_name` baris child + savedocs Submit (S14) |
  | `write/perm/` | 7 | 5 | 2 | `share_write`: REST v1 PUT/DELETE (S13); `mask_restore`: `format_value` Datetime (S-DOC-06, S11) |
  | `write/validate/` | 14 | 9 | 5 | `guest_sanitize`: sanitasi Guest (S-HTTP-11, S13); `mandatory`: REST v2 + `frappe.client.insert` (S13, S14); `sanitize`, `unique_duplicate`: `frappe.client.insert`, savedocs Submit (S14); `set_only_once`: `format_value` Datetime (S11) |
  | **Jumlah** | **51** | **25** | **26** | 207 langkah PASS, 153 FAIL, 0 DEV |

  - **Tidak ada regresi.** Semua 26 skenario gagal di langkah pertama yang memanggil endpoint atau cabang D-4 milik
    gelombang 3 (501 `Karat M1: …`); langkah FAIL lain di skenario itu ikutan (capture hilang, counter atau nomor
    placeholder bergeser, langkah `dbdiff`).
  - Satu-satunya selisih non-501 adalah `write/child/savedocs_rows` langkah 2: baris child baru di update savedocs
    tetap bernama `new-kt-ref-doc-item-…`, sedangkan oracle memberi nama hash (`set_local_name` child, S14, bagian 9).
  - Semua skenario yang ditulis tahap gelombang 2 untuk jalur yang sudah ada lulus: `lifecycle/single`, 10
    `naming/`, 5 `perm/`, dan 9 `validate/`.
- **dbdiff penuh** (H6) GAGAL: 317 tabel, 11 berbeda, 0 dikecualikan aturan.
  - Selisihnya akibat skenario yang gagal di atas: KT Simple/Types/Validate/Ref Doc/Owned dan Version, ditambah
    nomor placeholder `<TSn>` yang bergeser di `tabUser` (`last_login`, `last_active`).
  - Ada satu temuan harness: `tabSessions` (bagian 10).
- **Uji paralel** (M3-D13 butir 3; n = 50):

  | Varian | Run 1 oracle (tanpa pemanasan) | Run 2 oracle (dengan pemanasan) | Karat (kedua run) |
  | --- | --- | --- | --- |
  | P1 sesi Admin `KT-.####` (gerbang) | 43/50, 7x 500 `QueryDeadlockError`, GAGAL | **50/50, current 3 → 53, LULUS** | 0/50, 501 REST insert (S13), GAGAL |
  | P2 kunci baru | 50/50 | 47/50, 3x 500 `QueryDeadlockError` (tanpa gerbang) | 0/50, invarian lulus |
  | P3 token `user_limited` | 12/50, 38x 500 (sesuai M3-D5) | 11/50, 39x 500 | 0/50, invarian lulus |
  | P4 sesi `user_limited` | 50/50 | 50/50 | 0/50, invarian lulus |

  **P1 oracle dan cache dingin.** Skenario `isolation: reset` meng-FLUSHALL cache oracle, sehingga request insert
  pertama memuat meta di dalam transaksi sebelum `getseries … FOR UPDATE`, dan oracle sendiri menjawab 1020
  (`innodb_snapshot_isolation`). Bukti terhadap oracle setelah `flush_oracle_cache`:

  - tanpa pemanasan 43/50 (run 1 suite dan satu ulangan manual);
  - pemanasan GET (login + `GET /api/resource/KT Series`) tetap 43/50;
  - pemanasan satu insert 50/50 (tiga ulangan manual dan run 2 suite).

  Sejak `7918d37` gerbang P1 mengukur keadaan tunak; keadaan dingin tetap bisa diukur. Invarian (tanpa nama ganda,
  tanpa celah, `current` = awal + sukses) lulus di semua run kedua sisi. Butir 3 untuk Karat menunggu S13.
- **Bolak-balik** (`ROUNDTRIP_STAGE=G2 scripts/roundtrip.sh karat_m3g2`, DB hasil run 2 setelah Karat berhenti):
  **LULUS**.
  - 10 tabel berubah dari pristine: Activity Log, KT Ref Doc, KT Ref Doc Item, KT Simple, KT Types, KT Validate,
    KT Validate Row, KT Validate Tag, Sessions, User.
  - `bench migrate` 13 detik, rc 0.
  - `get_doc` 181 dokumen tanpa gagal (Sessions dilewati).
  - Skema sebelum = sesudah (6.989 baris).
- **`scripts/ci.sh full`** untuk `7918d37` (stempel `20261208T104807Z`): **GAGAL** di tahap difftest. Dijalankan
  dengan `CI_ALLOW_DIRTY=1` sehingga rev tercatat `7918d37-dirty`; yang kotor hanya dokumen orchestrator.
  - Tahap lain ok: oracle 8 s; rust 104 s (67 binary uji, 823 lulus, 0 gagal, 1 diabaikan); audit 3 s; e2e-oracle
    24 s; e2e-karat 60 s.
  - Difftest 566 s. Self-check 311/311 skenario, 2.931 langkah PASS. Oracle vs Karat dengan gerbang M2: 277 lulus,
    2 gagal, 32 gagal di luar gerbang. Yang 32 adalah 26 skenario `write/` di atas ditambah 6 skenario `read/`
    M4/M5 yang sama dengan G1.
  - **Dua kegagalan gerbang bukan regresi kode gelombang 2.**
    - `read/getpage_variants` langkah 7 (`print-format-builder`): urutan template di `script` berbeda.
    - `read/meta/getdoctype_all_1` langkah 13 (Audit Trail): urutan key `__templates` berbeda.

    Keduanya urutan `os.listdir`. Jalur Karat tidak berubah sejak CI hijau terakhir (`8f1196d`, 15:20 WIB, kedua
    langkah PASS): `karat_core::apps::AppFiles::list_dir` (= `read_dir`), `karat-meta/src/form.rs:
    add_html_templates`, dan `karat-desk/src/misc/desk_page.rs:load_assets`. Server di-reboot pukul 16:46 WIB, dan
    run ini CI pertama sesudahnya. Rincian di bagian 10.
  - HEAD akhir (commit dokumen ini) dijalankan ulang setelah commit; barisnya di `target/ci/history.tsv`.

## 2. Wajib dibaca semua tahap gelombang 3

1. **Status suite = daftar kerja.** Tabel bagian 1 memetakan setiap skenario gagal ke tahap gelombang 3. Setelah
   tahap Anda masuk, skenario milik Anda harus lulus oracle vs Karat berpemulihan (perintah bagian 1, dengan port/DB
   pribadi `182NN`/`karat_m3sNN`) dan tetap lulus self-check. Jangan mengubah skenario gelombang 2 supaya hijau. Bila
   skenario salah terhadap oracle, laporkan.
2. **M3-D5 dalam praktik.** Sebelum `getseries`, jangan ada consistent read di transaksi request untuk data yang
   upstream ambil dari cache. Pola yang ada:
   - `karat_db::detached::sql(&ctx.site, &mut ctx.db, sql, &params)` (terekam `TxEvent::Detached`);
   - `karat_perm::sql::config_rows` (menghormati `cache::bypass`);
   - `karat_auth::user::get_user_info_detached`.

   Uji "statement pertama" di `crates/karat-doc/tests/naming_db.rs` dan `crates/karat-auth/tests/auth_db.rs`. Jalur
   baru S13/S14 (REST insert, `frappe.client.insert`) wajib lulus P1 50/50. Periksa dulu dengan savedocs/REST
   serentak di DB pribadi (contoh skrip: 50 `curl` paralel dengan satu cookie jar).
3. **Uji paralel memanaskan dulu** (bagian 1). Untuk melihat perilaku cache dingin Karat:
   `DIFFTEST_PARALLEL_WARMUP=0 target/debug/karat-difftest parallel --target karat --variant p1 --karat-url
   http://127.0.0.1:182NN --karat-sites var/sites-karat_m3sNN`. Terhadap oracle, P1/P3/P4 hanya dengan
   `DIFFTEST_RESTORE=all` (menulis counter bawaan).
4. **Stub ber-"Dihapus di" M3 yang tersisa** (acceptance butir 5, U2 final):
   - S-HTTP-11, S-HTTP-16, S-HTTP-17: S13.
   - S-DOC-11: S14.
   - S-DOC-04: S11 Version, S12 backlinks/amend.
   - S-DOC-06: S11.
   - S-DOC-07: semua pemiliknya (S6, S7, S8, S10) di gelombang 2 dan sudah selesai, tetapi barisnya masih M3
     (bagian 10).
   - S-AUTH-09: ditulis ulang ke M6 oleh S16 (U2); barisnya masih M3.

   S-DOC-01 sudah tidak ada (G2). Registri 87 baris; `crates/karat-cli/tests/stub_registry.rs` memeriksa dua arah.
5. **Keputusan final 8 Desember** (U1–U6 final, ADR 0004 varian D+, M3-D20: `delete_items` > 10 ke M4) sedang
   ditulis orchestrator di `decisions.md` dan `handoff-keputusan.md` (K1–K11; belum di-commit saat gerbang ini).
   Urutan K5 → K6 mengikat S12 (`insert_feed`, `internal_with`) dan S11 (`DocFlags::internal_use` di
   `save_version`). Signature baru hanya lewat orchestrator (M3-D1, interfaces.md bagian 11).
6. **Commit** tetap lewat `scripts/commit-own.sh -s SNN -m <file> -- <path>…` (`--patch` untuk hunk bersama). Pesan
   tanpa baris atribusi.
7. **Run berpemulihan memulihkan oracle bersama.** Hanya satu run `DIFFTEST_RESTORE=all` atau CI pada satu waktu.
   Run tanpa pemulihan (handoff-wave1 bagian 2 butir 6) tetap untuk iterasi harian.

## 3. S4: Harness II (dbdiff, isolation: reset, paralel, bolak-balik)

Commit: `5b8675f`, `46eb5ca`, `9e853b1`.

Antarmuka nyata (`crates/karat-difftest/src/` kecuali disebut lain):

- `dbdiff.rs`: `CONFIG_FILE` (`write/dbdiff.yaml`), `Config`/`TableRule`, `checksum_all`, `Snapshot`/`Delta`/
  `TableDelta`, `compare`, `apply_rule`, `full`/`full_side_norms`/`FullReport` (dbdiff penuh), `load_pristine`/
  `Pristine`, `reset_db`/`ResetStats` (DELETE + INSERT SELECT dalam satu transaksi, `FK_CHECKS=0`, sequence lewat
  `ALTER SEQUENCE … RESTART WITH`), `flush_karat_redis`, `karat_redis_addr`.
- `runner.rs`: `Options.{db_diff, dbdiff_cfg, reset, fake_delta, jobs_settle}`, `ResetSetup`/`ResetSide`/`ResetDb`/
  `CacheFlush`, `DbDiffPolicy`, `DBDIFF_STEP` (langkah `dbdiff (isi DB)`), `Runner::with_options`.
- `parallel.rs`: `Variant` (P1–P4), `Plan` (sejak G2 dengan `warmup`), `run`, `judge`, `Observed`/`Verdict`/
  `Report`; subperintah `karat-difftest parallel --target oracle|karat --variant pN --n 50`
  (`DIFFTEST_PARALLEL_WARMUP=0` tanpa insert pemanasan).
- `oracle_jobs.rs`: `pending_jobs`, `wait_idle`, `flush_oracle_cache`, `read_backend_file`, `docker_exec`,
  `JOBS_SCRIPT`.
- `main.rs`: pemuat toleran (`--only` → hanya file terpilih yang fatal; `--check` tetap global), opsi
  `--self-check-target karat`, subperintah `dbdiff` dan `parallel`.
- Shell: `scripts/harness.sh:{ensure_pristine_db, flush_oracle_cache}`, `scripts/roundtrip.sh <db> [--copy]`,
  `scripts/ci.sh:stage_difftest` (langkah 3–7 aktif bila `KARAT_MILESTONE` ≥ M3), `scripts/difftest.sh` (env
  `DIFFTEST_RESET`, `DIFFTEST_PRISTINE_DB`, `DIFFTEST_DBDIFF`, `DIFFTEST_FULL_DBDIFF`, `DIFFTEST_PARALLEL(_N/_OUT)`).

Uji: `cargo test -p karat-difftest` (133 unit sejak G2), uji DB `KARAT_TEST_SITES=… cargo test -p karat-difftest --test
dbdiff_db`. Skenario: `write/harness/reset_isolation` (reset), `scenarios/write/dbdiff.yaml` (aturan: `__Auth`,
`tabSessions`). Rincian: [difftest.md](../difftest.md) bagian "dbdiff", "isolation: reset", "Uji paralel", "Uji
bolak-balik", "Tahap CI difftest sejak M3". Stub/DEV: tidak ada.

Catatan pakai:

- Self-check tanpa pemulihan melaporkan skenario `isolation: reset` sebagai `TIDAK-DIJALANKAN` (gagal, tanpa hijau
  palsu). Uji skenario reset tanpa menyentuh oracle: `DIFFTEST_RESTORE=karat DIFFTEST_DB=karat_m3sNN
  DIFFTEST_SITES_DIR=var/sites-karat_m3sNN DIFFTEST_PORT=182NN DIFFTEST_PRISTINE_DB=karat_m3sNN_pristine
  scripts/difftest.sh --self-check --self-check-target karat --only <skenario>` (nama DB pristine wajib memuat
  `pristine`; DROP saat membersihkan).
- `scenario.rs:load_all` (API lib) masih gagal bila menemui `scenarios/write/dbdiff.yaml`; `main.rs` memakai pemuat
  sendiri yang melewatinya.
- Sequence di-reset dengan `ALTER SEQUENCE … RESTART WITH`, bukan `SETVAL` (MariaDB 11.8 tidak bisa menurunkan nilai
  lewat `SETVAL`). Container sementara tidak dihentikan lewat `docker stop/rm` (ditolak izin): Redis sementara
  berhenti sendiri saat file penjaga dihapus trap.
- User MariaDB `karat_m3s04@%` (dibuat `karat-env.sh`) masih ada; `DROP USER` ditolak izin agen.

## 4. S6: lifecycle inti, dispatcher, transisi, Single, pagar

Commit: `fe9dad2`, `ad8a48d`, `be100d1`, `55566bf`, `bd89d23`, `0f1b618`, `c4f2127`, `0a93790`.

Antarmuka nyata (`crates/karat-doc/src/`; interfaces.md bagian 8 lengkap):

- `lifecycle.rs`: `insert`, `save`, `submit`, `cancel`, `discard`, `check_permission`, `db_set` + `DbSetOpts`,
  `notify_update` (antre `AfterCommit::Realtime`, dibuang runner, S-DOC-09), `py_format_kwargs` (`set_title_field`);
  `DocState::{get_doc_before_save, get_value_before_save, has_value_changed}`. Child sudah dipasang (adendum S8):
  `child::set_children_defaults` (`set_defaults`, insert dan save), `set_children_user_and_timestamp`,
  `set_children_docstatus`, `set_new_name_in_children` (insert), `set_parent_in_children`, `insert_children`,
  `set_name_in_children`, `update_children` (save). Titik S9 dipanggil: `perm_write::restore_masked_fields_from_db`
  (`_save`) dan `perm_write::check_transition_permission`.
- `dispatch.rs`: `run_method`, `check_child_method`, `add_to_return_value`, `doc_flag`, `set_tracer` (hanya uji).
- `doc_events.rs`: `register` (tabel handler `doc_events["*"]` no-op bersyarat, `StarHandler {path, upstream,
  noop_when}`).
- `controller.rs`: `ControllerRegistry::builtin()` = `Internal(InternalInsert)` untuk Version, Activity Log, Deleted
  Document, Comment + `doc_events::register`; `install` dipanggil `crates/karat-cli/src/main.rs:50`; manifest
  `crates/karat-doc/data/core_controllers.v16.63.1.json` lewat `core_manifest`/`core_hook`; `check_requested_name`.
- `docstatus.rs`: `docstatus_from_value` (M3-D6), `transition`, `transition_is_noop`, `invalid_docstatus`,
  `validate_update_after_submit` (masih di sini, bukan `validate.rs`).
- `single.rs`: `update_single`, `single_value`. `guard.rs`: `check_save`, `check_delete`, `check_status`,
  `active_config`, `hooks` (cache + `detached`, M3-D5), `config_not_implemented`.
- `shadow.rs`: `Path::{Insert, Update, SubmitInsert, Submit, UpdateAfterSubmit, Cancel}`,
  `path_for_action(st, action)`, `path_of`, `reach`.

Uji: `KARAT_TEST_SITES=… cargo test -p karat-doc --test hook_order --test core_controllers --test doc_db`, `cargo
test -p karat-doc --lib shadow dispatch docstatus single lifecycle`. Rekam ulang dari oracle (hanya baca/rollback):
`oracle/scripts/record_hook_order.sh <out>`, `oracle/scripts/record_shadow.sh <out>`, manifest
`oracle/scripts/gen_core_controllers.py` (lihat kepala file).

Skenario `write/lifecycle/` (6): `submit_cancel`, `docstatus_errors`, `limited_token`, `discard`, `uas_allowed`,
`single` (reset).

Stub: baru S-DOC-12, S-DOC-18, S-DOC-19; S-DOC-04 tanpa transisi/`set_title_field`; S-DOC-07 tanpa Single; S-DOC-08
per event (Attach ke S-DOC-17); S-DOC-01 dipersempit (sisanya dipindah Gerbang 2 ke S-DOC-12, baris dihapus). DEV:
tidak ada.

## 5. S7: penamaan, error tulis DB, konkurensi seri

Commit: `a5632d4`, `c1670c8`, `bf06f27`, `47c97ed`, `6fb3bee`, `ee0a47e`, `d30336b`, `67fa3d0` (ORCH), `76551f4`,
`d8d30e0`.

Antarmuka nyata:

- `crates/karat-doc/src/naming/mod.rs`: `set_new_name`, `document_set_new_name` (dipanggil lifecycle),
  `set_name_from_naming_options`, `validate_name`, `validate_name_value`, `make_autoname`, `make_hash`,
  `is_autoincremented`, `get_default_naming_series`, `revert_series_if_last`, `update_naming_series` (untuk S12,
  `model/delete_doc.py:update_naming_series`).
- `naming/series.rs`: `getseries` (SQL persis), `parse_naming_series`, `NamingSeries`, `format_autoname`, `plan`
  (STUB S-DOC-12 `naming_series_variables`). `naming/rule.rs`: `set_naming_from_document_naming_rule`, `rules_for`
  (cache + `detached`). `naming/amend.rs`: `set_amended_name`, `amended_name`. `naming/uuid.rs`: `uuid7`,
  `is_valid_py_uuid`.
- `crates/karat-doc/src/db.rs` (M3-D9): `db_insert`, `db_insert_opts`, `db_update`, `db_update_filtered(ctx, doc,
  meta, extra)` (dipakai `child.rs:update_row` sejak Gerbang 2), `update_sql` (`pub(crate)`).
- `crates/karat-db/src/sequence.rs`: `get_next_val`, `set_next_val`, `sequence_name`.
- `karat_core::ExcType::{InvalidNamingSeriesError, InvalidUUIDValue}` (modul `frappe.model.naming`, 417).

Uji: `KARAT_TEST_SITES=… cargo test -p karat-doc --test naming_db` (13 + 1 `#[ignore]`
`statement_pertama_getseries_meta_dingin`; `-- --include-ignored` memperlihatkan bacaan meta dingin). Uji
"statement pertama": `ctx.db.start_recording(); lifecycle::insert(..); ctx.db.stop_recording()`.

Skenario `write/naming/` (13): `series_explicit`, `series_custom`, `series_rollback`, `series_perm`,
`field_autoname`, `prompt`, `v2_name_set`, dan reset: `series_default`, `format_shared_counter`, `delete_revert`,
`amend_names`, `autoinc_uuid`, `naming_rule`.

Stub: S-DOC-03 dihapus (sisa "By script" dan `naming_series_variables` ke S-DOC-12); S-DOC-07 tanpa bagian nama
ganda. DEV: DEV-2 diperluas (`uuid7` KT UUID per sisi, `capture` secret).

## 6. S8: child table

Commit: `7b30892`, `6661958`, `45007f1`, `eb41fa4`, `cddddff`.

Antarmuka nyata (`crates/karat-doc/src/child.rs`; kontrak interfaces.md bagian 9 + tambahan): `append`, `extend`,
`remove`, `set_parent_in_children`, `set_name_in_children`, `set_children_defaults`, `update_children`, dan tambahan
`is_new`, `init_child`, `adopt`, `push_row`, `set_table`, `update_values` (= `Document.update(d)`),
`set_new_name_in_children`, `set_children_user_and_timestamp`, `set_children_docstatus`, `insert_children`,
`ParentRef`, `delete_sql`. `load.rs:get_doc_by` (child `ORDER BY idx`, `FOR UPDATE` per Table). `lib.rs`:
`DocState::from_values` memuat baris child, `DocState::from_dict` dengan `doctype` bukan string, `non_str_doctype`.

Uji: `KARAT_TEST_SITES=… cargo test -p karat-doc --test child_db`, `cargo test -p karat-doc --lib child`.

Skenario `write/child/` (7): `insert_rows`, `update_rows`, `move_row` (DEV-25), `client_insert_child`,
`savedocs_rows`, `table_multiselect`, `errors`.

Stub: S-DOC-07 tanpa bagian child biasa dan `doctype` bukan string (sisa: child virtual/Table computed di
`child.rs:update_values`, list/dict di `child.rs:db_param`). DEV: DEV-25 (baru).

## 7. S9: permission tulis, default, Link, cache sisi tulis

Commit: `ce2b0bf`, `34babe8`, `85ec471`, `83ca1c9`, `4387ae3`, `ab85211`, `50a2637` (ORCH), `c87b5c5`, `c587af4`,
`e73c3ed`, `13583f8`, `97dae6a`. Laporan `partial`: bagian S9 lengkap, tiga skenario menunggu tahap lain.

Antarmuka nyata (`crates/karat-doc/src/`):

- `perm_write.rs`: `validate_higher_perm_levels`, `restore_masked_fields_from_db`, `check_transition_permission`,
  `has_fieldlevel_read_restrictions`, `copy_with_fieldlevel_read_permissions` (respons v1, S13),
  `copy_with_fieldlevel_read_permissions_masked` (serializer).
- `defaults.rs`: `new_doc_template`, `new_doc_template_for`, `new_child_template(ctx, child_meta, parent,
  parentfield)` (dipakai `child.rs:child_template`), `get_defaults_for`, `get_defaults`, `get_default`,
  `get_global_default` (cache Redis `defaults::<parent>`, miss lewat `detached`, menghormati
  `karat_perm::cache::bypass`), `now_str`.
- `links.rs`: `validate_links` (induk lalu child `Row #N:`, Single, Dynamic Link, `CancelledLinkError`,
  `fetch_from`), `get_invalid_links`.
- `karat-perm`: `cache::{clear, bypass, bypassed}` + cache Redis roles/user_permissions/`masked_fields`,
  `sql::config_rows` (bacaan lepas), `rights::doctype_ptype_map` (sejak Gerbang 2 lewat `config_rows`);
  `crates/karat-auth/src/hooks.rs:clear_default` → `cache::bypass`.

Uji: `KARAT_TEST_SITES=… cargo test -p karat-perm --test perm_write_db` (golden konsol oracle, 11.898 perbandingan,
tiga mode cache; jangan jalan bersamaan dengan `karat serve` di DB yang sama), `cargo test -p karat-doc --lib
defaults`. Pembangkit golden: kepala `crates/karat-perm/tests/data/gen_perm_write_oracle.py`.

Skenario `write/perm/` (7): `perm_create`, `perm_write`, `permlevel`, `permlevel_no_read`, `mask_restore`,
`defaults_user_perm` (reset), `share_write` (reset, lewat REST v1 GET/PUT); `write/validate/{select_link,
dynamic_link, fetch_from, defaults_dynamic}`.

Stub: S-DOC-02 dihapus; S-DOC-04 tanpa `fetch_from`/repr `AssertionError` Link (sisa Link ke DocType virtual di
`links.rs`). DEV: tidak ada.

## 8. S10: validasi data, sanitasi konten, Password, koersi

Commit: `e5b4433` (ORCH), `8e20a02`, `29f6085`, `f2dd676`, `b041bbc`, `87b76f5`, `d50d093`, `c058eba`, `9eccf87`,
`5fb0110`.

Antarmuka nyata:

- `crates/karat-doc/src/validate.rs`: `run_validate` (urutan `document.py:_validate`, induk lalu child),
  `sanitize_content`, `save_passwords` (async), `validate_set_only_once`, `validate_data_fields_doc`,
  `validate_selects_doc`, `validate_mandatory`, `validate_non_negative`, `validate_code_fields`, `validate_length`,
  `cast_fieldtype`, `get_datetime`/`parse_iso_datetime`/`PyDatetime`, `is_no_value`.
- `validators.rs`: `split_emails`, `validate_email_address`, `getaddresses`, `validate_name`,
  `validate_phone_number`, `urlparse`/`UrlParts`, `validate_url`, `is_valid_iban`, `validate_iban`.
- `serialize.rs`: `get_valid_dict`/`ValidDict`, `as_dict`/`AsDict`, `cast_valid`, `json_dumps_compact`.
- `crates/karat-auth/src/crypto.rs`: `fernet_encrypt(data, key, ts)`, `fernet_encrypt_from_parts` (uji vektor).

Uji: `cargo test -p karat-doc --test validators` (corpus golden interpreter oracle), `cargo test -p karat-doc --lib
validate::`, `cargo test -p karat-auth crypto`.

Skenario `write/validate/` (10 milik S10): `mandatory`, `length`, `unique_duplicate`, `sanitize`, `coercion`,
`password`, `email`, `set_only_once`, `guest_sanitize`, `data_options`.

Stub: S-DOC-05 dihapus (sisa data URL Text Editor → S-DOC-17); S-DOC-04 tanpa opsi Data/Password/`set_only_once`
child; S-DOC-07 tanpa JSON dict/Read Only/list; baru S-DOC-13, -14, -15, -16, -17 (bagian data URL), -20. DEV: DEV-2
diperluas (token Fernet `__Auth.password` per sisi; `write/validate/password` dibandingkan sesudah dekripsi).

Pola skenario: update `savedocs` wajib mengirim `owner`, `creation`, `modified` (`standard_set_once_fields`,
`check_if_latest`); langkah token API (Authorization + Cookie kosong) di akhir skenario; path ber-`[]` di
`expect_same` memakai list blok YAML.

## 9. Untuk tahap gelombang 3

- **S11 (Version).** Sisa di `crates/karat-doc/src/version.rs`: komentar `STUB S-DOC-04` baris 35 (judul Link
  `show_title_field_in_link` di diff), 67 (diff child `added`/`removed`/`row_changed`), 168 (Version dokumen
  amendment). `format_value` untuk diff (`crates/karat-doc/src/format.rs`, `STUB S-DOC-06` baris 40, 298, 327, 370,
  403, 451, 462): Datetime/Time/Duration/Markdown (baris 403) yang menggagalkan `write/perm/mask_restore` langkah 3
  dan `write/validate/set_only_once` langkah 16 (501 `format_value`). Keputusan final 8 Des (K6, ADR 0004 D+):
  `save_version` memasang `DocFlags::internal_use = Some(Use::InternalInsert)` setelah K6 masuk; sampai itu
  `lifecycle.rs` masih memakai hardcode `st.meta().name == "Version"`.
- **S12 (hapus, backlinks).** Penanda di `crates/karat-doc/src/lifecycle.rs`: `check_no_back_links_exist`
  (baris 500–508, setelah `on_cancel`, masih D-4 `STUB S-DOC-04`) dan `get_link_to_form` untuk "Amendment Not
  Allowed" (baris 544–545). Penamaan sudah menyediakan `naming::update_naming_series` dan `revert_series_if_last`
  (`model/delete_doc.py:update_naming_series`). `write/naming/delete_revert` langkah 3, 4, 6 menunggu
  `frappe.client.delete` (501); langkah 5 dan 7 gagal ikutan (counter `KT-` dan nomor placeholder timestamp bergeser
  karena oracle sudah menulis Deleted Document). Baris DEV-29 (job after-commit sinkron) **belum ada** di
  `docs/deviations.md`. Controller Comment sempit dan `ControllerRegistry::internal_with` mengikuti urutan K5 → K6
  `handoff-keputusan.md` (dokumen orchestrator). `delete_items` > 10 sekarang M4 (S-DESK-01, M3-D20 final).
- **S13 (REST tulis).** Titik masuk `crates/karat-http/src/pipeline.rs`: baris 466 `STUB S-HTTP-16` (rute tulis v1/v2),
  470 `STUB S-HTTP-17` (`run_doc_method`), 650 `STUB S-HTTP-11` (sanitasi Guest: `karat_core::html::
  sanitize_guest_form_dict`, lewat `spawn_blocking` + semaphore menurut K7). Body mentah `karat_http::request_body`.
  Respons v1 memakai `perm_write::copy_with_fieldlevel_read_permissions` (S9), PUT memakai `child::update_values`
  (= `Document.update`). 17 skenario menunggu S13, dua di antaranya bersama S14 (bagian 1). **P1 Karat** masih
  501 sampai `POST /api/resource` ada; setelah itu P1 wajib 50/50 (dengan pemanasan). Ukur juga keadaan dingin
  (`DIFFTEST_PARALLEL_WARMUP=0`): oracle 43/50; Karat sebaiknya tidak lebih buruk (isu terbuka "meta dingin").
- **S14 (`frappe.client` tulis, savedocs).** `crates/karat-desk/src/form/save.rs`: `set_local_name` (baris 44) baru
  untuk induk; upstream (`desk/form/save.py:set_local_name` 106–118) juga mengosongkan `name` baris child bila induk
  atau baris `__islocal`. Akibatnya `write/child/savedocs_rows` langkah 2: Karat menyimpan baris child bernama
  `new-kt-ref-doc-item-…`, oracle nama hash. `STUB S-DOC-11` baris 17 (`doc` bukan objek), 24 (Cancel), 59
  (Submit/Update): `shadow::path_for_action(st, action)` sudah memetakan aksi ke jalur bayangan. `frappe.client.
  insert`/`insert_many`/`save`/`submit`/`cancel`/`delete` dan `frappe.desk.form.save.cancel`/`discard` masih
  `Karat M1: method …` 501.

## 10. Isu terbuka

- **Bacaan meta dingin di transaksi.** Miss cache meta (`karat-meta` loader) masih dibaca di transaksi request
  sebelum `getseries`, sama seperti upstream saat Redis kosong (uji `crates/karat-doc/tests/naming_db.rs:
  statement_pertama_getseries_meta_dingin`, `#[ignore]`). Oracle sendiri gagal 7/50 P1 dalam keadaan itu; uji paralel
  kini memanaskan dulu (`7918d37`). Memindah loader meta ke koneksi lepas menyentuh `karat-meta` (bukan pemilik
  gelombang 3): keputusan orchestrator.
- **`interfaces.md` belum mencatat** fungsi lintas tahap yang benar-benar ada di HEAD: `shadow::path_for_action`,
  `dispatch::set_tracer`, `db::db_update_filtered`, `defaults::new_child_template`, tambahan `child.rs` (bagian 6),
  `karat_auth::user::get_user_info_detached`. Semuanya aditif; dokumen itu milik orchestrator (M3-D1).
- **`CLAUDE.md` bagian Status** (milik S16) masih "M3 belum dimulai", 82 baris stub (sekarang 87), DEV-1..23
  (sekarang DEV-1..25, 27, 28).
- **Suntingan orchestrator belum di-commit** selama gerbang ini: ADR 0003/0004/0005, `docs/deps.md`,
  `docs/deviations.md`, `docs/m3/{decisions,interfaces,plan}.md`, `docs/m3/handoff-keputusan.md` (baru). Tidak
  disentuh G2. Akibatnya `scripts/ci.sh full` hanya bisa dijalankan dengan `CI_ALLOW_DIRTY=1` (rev `-dirty`);
  isinya hanya dokumen, tidak dibaca uji mana pun yang gagal.
- **Urutan `os.listdir` oracle dan Karat berbeda sejak reboot server 16:46 WIB** (gerbang M2 CI gagal; bagian 1).
  Karat membaca urutan direktori `var/apps` di `/home` (ext4). Di sana urutannya urutan hash `dir_index`: uji G2
  dengan file yang dibuat dalam dua urutan berbeda, dan ekstraksi ulang tar dari container oracle, memberi urutan
  yang sama. Oracle membaca lapisan image di `/` (ext4 lain) lewat overlayfs.
  - Hasil saat ini: oracle mengirim `['audit_trail', 'audit_trail_rows_added_removed']` dan template
    print-format-builder berawal `column_selector`; Karat :18290 mengirim urutan sebaliknya dan berawal `section`.
  - Direktori `audit_trail` di container sudah di-copy-up ke lapisan atas (`docker diff`: `__pycache__`), sedangkan
    `print_format_builder` tidak.
  - Mengapa keduanya sama sebelum reboot **belum terbukti**.

  Perbaikannya keputusan orchestrator (FR-META/FR-DESK milik M2, bukan pekerjaan gelombang 3). Pilihannya:
  - `karat-env.sh` merekam urutan `os.listdir` oracle, lalu `AppFiles::list_dir` memakainya;
  - normalisasi urutan dengan deviasi tercatat.

  G2 tidak melonggarkan skenario.
- **S-DOC-07 masih ber-"Dihapus di" M3.** Plan bagian 4 menyebut baris ini dihapus oleh S6/S7/S8/S10 (gelombang 2),
  dengan field dan child table virtual pindah ke S-DOC-16. Di HEAD masih tersisa dua bagian:
  - list/dict sebagai nilai kolom: `db.rs:34`, `child.rs:537` (`db_param`), `single.rs:30`. Upstream meneruskannya
    ke escape MySQLdb. Bagian ini tidak punya ID penerus di plan.
  - baris child virtual atau Table computed: `child.rs:214` (`update_values`), bagian yang menurut plan menjadi
    S-DOC-16.

  G2 tidak memindahkannya karena bagian list/dict butuh keputusan orchestrator: port di gelombang 3 atau ID penerus
  baru di himpunan tertutup U2. Hal serupa untuk S-DOC-04: bagian "Link ke DocType virtual" (`links.rs`) menurut
  plan pindah ke S-DOC-16, tetapi baris S-DOC-16 masih menyebutnya "masih di S-DOC-04". Merapikannya pekerjaan
  S16/K8 setelah S11/S12.
- **dbdiff penuh dan `tabSessions`.** Di akhir suite tersisa dua sesi Administrator per sisi. Selisihnya:
  - `sid` acak. Masker `<SID>` hanya dibuat dari cookie yang dilihat runner skenario, sedangkan
    `karat-difftest dbdiff` berjalan sebagai proses terpisah.
  - `sessiondata`: timestamp di dalam string JSON tidak dinormalisasi, dan `session_ip` mentah berbeda (`10.0.2.1`
    lawan `127.0.0.1`).

  Karena itu dbdiff penuh tidak bisa hijau walaupun semua skenario lulus. Ini keputusan S4/orchestrator: normalisasi
  `sid`/`sessiondata` di dbdiff penuh (setara `<SID>`/`<CLIENT_IP>`/`<TSn>` db_check), atau skenario yang logout.
  G2 tidak menambah aturan di `scenarios/write/dbdiff.yaml` supaya perbandingan tidak longgar tanpa keputusan.
- **User MariaDB `karat_m3s04@%`** (dibuat `karat-env.sh` tahap S4) masih ada; `DROP USER` di luar izin agen.
- **Counter oracle hidup** sempat bergeser oleh percobaan P1 G2 (`KT-` sampai 334); CI `20261208T104807Z` sudah
  memulihkan oracle dari snapshot.
- **Rekomendasi suite untuk gelombang 3:** 26 skenario gagal hampir semuanya 501 dari pekerjaan S11–S14. Setelah
  ketiga tahap masuk, jalankan ulang perintah bagian 1 dan periksa sisa non-501 lebih dulu (`savedocs_rows`, dbdiff
  penuh).
