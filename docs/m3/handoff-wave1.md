# M3: serah terima gelombang 1 (Gerbang 1)

Ditulis tahap Gerbang 1 (G1), 8 Desember 2026, setelah keempat tahap gelombang 1 (S1, S2, S3, S5) melapor `done`.
Isinya antarmuka yang benar-benar ada di HEAD (bukan rencana), cara uji, dan apa yang harus diketahui gelombang 2
(S4, S6, S7, S8, S9, S10). Kontrak yang mengikat tetap [interfaces.md](interfaces.md) (terkunci) dan
[decisions.md](decisions.md); urutan kerja dan kepemilikan di [plan.md](plan.md) dan [owners.tsv](owners.tsv).

## 1. Hasil Gerbang 1

- **Working tree** bersih saat gerbang dimulai (HEAD `e452a60`); tidak ada sisa pekerjaan tahap yang belum di-commit.
  Commit G1: `2f0ecd0` (`commit-own.sh` menerima tahap gerbang `G<N>`, baris `G1` di owners.tsv, `-s ORCH`),
  `597811a` (rujukan dokumen basi: 344 → 355 DocType di difftest.md, "bagian 9" → "bagian 10" di decisions.md), dan
  commit dokumen ini. Tidak ada perbaikan kode yang diperlukan: keempat tahap terintegrasi tanpa konflik.
- **`make check`** hijau (fmt, clippy `-D warnings`, 60 binary uji, 705 lulus, 0 gagal); **`cargo deny check`**:
  advisories ok, bans ok, licenses ok, sources ok.
- **`scripts/ci.sh full`** LULUS untuk `2f0ecd0` (stempel `20261208T080919Z`): oracle ok 9s, rust ok 76s (uji DB
  terhadap `karat_citest`), audit ok 4s, e2e-oracle ok 25s, difftest ok 349s, e2e-karat ok 58s. Baris untuk HEAD
  akhir (setelah commit dokumen ini) ada di `target/ci/history.tsv`.
  - Self-check: 263/263 skenario, 2.621 langkah PASS.
  - Oracle vs Karat (berpemulihan, gerbang M2): 254 lulus, 0 gagal di gerbang, 9 gagal di luar gerbang. Enam `read/`
    (`read/fields/edge_keywords_irregular` M4, `read/filter_shape/between_non_ascii` M5, `read/perm/if_owner_shared`
    M5, `read/perm/website_shared` M5, `read/reportview/doctype_non_str` M4, `read/reportview/update_non_str_keys`
    M4) sama persis dengan run S2 (`fc5b082`), jadi **bukan regresi**. Tiga lainnya `write/` (di bawah).
  - Kegagalan yang dilaporkan S1/S3/S5 dari run tanpa pemulihan (`desk/form_new`, `desk/list_view`,
    `desk/savedocs`, `read/order/sort_meta`, `read/reportview/compress_types`, `auth/csrf`,
    `auth/authorization_login_combo`) **lulus** di run berpemulihan: penyebabnya memang data oracle hidup.
- **Suite `write/**` oracle vs Karat berpemulihan, `--milestone M3`** (Karat :18290, DB `karat_m3g1`):

  | Subdirektori | File | Lulus | Gagal | Sebab |
  | --- | --- | --- | --- | --- |
  | `write/` (datar) | 1 | 0 | 1 | `insert_simple_mandatory`: 501 `Karat M1: endpoint tulis V1Create` (STUB S-HTTP-16, S13) |
  | `write/harness/` | 2 | 0 | 2 | `uniq_names`, `settle_job`: 501 yang sama di langkah pertama |
  | `write/{lifecycle,naming,child,perm,validate,version,delete,api,client}/` | 0 | 0 | 0 | belum ada (tahap S6–S14) |
  | **Jumlah** | **3** | **0** | **3** | 9 langkah FAIL, 0 DEV |

  Ketiganya **belum dikerjakan** (rute tulis REST v1 milik S13), bukan regresi; ketiganya lulus self-check. dbdiff
  skenario dan `isolation: reset` belum ada (S4).

## 2. Wajib dibaca semua tahap gelombang 2

1. **Snapshot v3.** Oracle kini berjalan dengan fixture v3 (image `karat-oracle:v16.63.1` `f70b27728024`, 355
   DocType, 22 KT). DB pribadi wajib dibuat ulang dari snapshot v3 sebelum mulai:
   `FORCE=1 KARAT_DB=karat_m3sNN KARAT_SITES_DIR=var/sites-karat_m3sNN scripts/karat-env.sh`. Daftar nama fixture
   v3: [difftest.md](../difftest.md) bagian "Data fixture (snapshot v3)" dan `CLAUDE.md`. Cek isi oracle kapan saja:
   `docker compose -p karat-oracle exec -T db mariadb -uroot -pkarat-oracle -N -B _3e181f3821d6dfc2 <
   fixtures/verify-v3.sql` (baris `JUMLAH BEDA` harus 0; `verify-v2.sql` tidak berlaku lagi).
2. **Commit hanya lewat `scripts/commit-own.sh -s SNN -m <file-pesan> -- <path>...`.** Skrip menolak path di luar
   baris tahap di [owners.tsv](owners.tsv) dan pesan yang memuat baris atribusi. File bersama yang juga memuat hunk
   tahap lain yang belum di-commit (baris `mod` di `lib.rs`, baris ID di `docs/stubs.md`/`docs/deviations.md`,
   `Cargo.lock`): `git diff -- <file> > x.patch`, buang hunk tahap lain, lalu `--patch x.patch`. `--dry-run` hanya
   memeriksa. Path baru untuk suatu tahap ditambahkan lewat `-s ORCH` di owners.tsv. Uji alat:
   `scripts/commit-own-test.sh` (45/45). Sejak G1 skrip juga menerima tahap gerbang `G1..G9` (baris `G<N>`).
3. **Titik penanda.** `crates/karat-doc/src/lifecycle.rs` (milik S6) memuat komentar `// M3 <tahap>: <modul>::<fungsi>`
   di posisi upstream (daftar lengkap: interfaces.md bagian 10). Fungsi yang sudah dipanggil lifecycle sudah
   ber-signature kontrak dan berisi perilaku M1/M2: isi di modul sendiri, jangan menyentuh `lifecycle.rs` (selain
   S6). Perubahan signature hanya lewat laporan ke orchestrator (interfaces.md bagian 11).
4. **`karat-difftest --only` memvalidasi semua skenario di ROOT** (`crates/karat-difftest/src/main.rs:run`:
   `load_all` + `validate` sebelum filter `--only`). Satu YAML setengah jadi milik tahap lain di `scenarios/write/`
   menggagalkan run semua tahap. Selama gelombang 2: jangan meninggalkan YAML yang tidak lolos `--check` di working
   tree; bila terhalang YAML tahap lain, salin subdirektori yang dibutuhkan ke scratchpad dengan path relatif yang
   sama (mis. `<scratch>/root/write/<area>/`, karena `name` skenario wajib sama dengan path relatif) dan pakai
   sebagai ROOT (argumen posisi pertama `karat-difftest <ROOT>`, cara S1). Usul untuk S4 (pemilik `main.rs`):
   validasi fatal hanya untuk skenario terpilih bila `--only` dipakai (`--check` tetap global).
5. **`isolation: reset` belum dijalankan runner.** `Runner::run` (`crates/karat-difftest/src/runner.rs`) melaporkan
   setup_error `TIDAK-DIJALANKAN: isolation: reset belum didukung runner (tahap S4)`: skenario seperti itu tidak
   pernah lulus sampai S4 masuk. Tahap penulis skenario reset tetap menulisnya (M3-D12) dan membuktikan perilakunya
   lewat uji DB.
6. **Run tanpa pemulihan oracle** (semua tahap gelombang 2; oracle dipakai bersama). Self-check:
   `DIFFTEST_ORACLE_DB='mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2' target/debug/karat-difftest
   --self-check --only write/<area>/ --repeat 2`. Oracle vs Karat pribadi: `DIFFTEST_RESTORE=karat
   DIFFTEST_PORT=182NN DIFFTEST_DB=karat_m3sNN DIFFTEST_SITES_DIR=var/sites-karat_m3sNN scripts/difftest.sh --only
   write/<area>/` (atau binary langsung dengan `--karat-url http://127.0.0.1:182NN --karat-sites
   var/sites-karat_m3sNN`; set `DIFFTEST_KARAT_SITES` bila memakai `decrypt`). `DIFFTEST_VOLATILE=always`
   menerapkan `volatile` juga di oracle vs Karat (hanya dev). Kegagalan `db_check` tabel penuh dan list tanpa filter
   di run tanpa pemulihan biasanya data oracle hidup, bukan Karat: periksa dulu sebelum mengubah kode.
7. **Data di oracle hidup.** Hanya dokumen `e2e-${uniq}-…`/`research-<tahap>-…`. Jangan menulis ke counter seri
   bawaan (`KT-`, `KTS-`, `KT-SER-…`, counter kosong `''`, juga `KTR-` milik DNR `kt-rule-naming`), sequence
   `kt_autoinc_id_seq`, User Permission, Single, DocType, atau seed. Skenario KT Format/KT Rule/KT AutoInc/KT UUID
   yang mengubah counter: hanya `isolation: reset` atau terhadap DB Karat pribadi.
8. **Dependency.** S5 sudah menambah semua dependency M3: satu-satunya crate eksternal baru `ammonia =4.1.9` (pin
   `html5ever 0.39.0` dan transitifnya di `Cargo.lock`), plus `regex` dan `sha2` (dev) di karat-core. Kebutuhan
   tahap lain sudah terdaftar di [deps.md](../deps.md) bagian "Kebutuhan dependency M3": S7 menambah sendiri
   `getrandom.workspace = true` di `crates/karat-doc/Cargo.toml` untuk `uuid7` (tanpa crate `uuid`; hunk
   `Cargo.lock` lewat `--patch` bila perlu); S10 `fernet_encrypt` memakai `aes`/`cbc`/`hmac`/`sha2`/`getrandom` yang
   sudah ada di karat-auth. Crate eksternal baru di gelombang 2 hanya lewat orchestrator (laporan).
9. **Nomor stub dan DEV** hanya dari plan bagian 4 dan 6. DEV-29 (job after-commit sinkron) sudah dialokasikan ke
   S12 dan dirujuk kode S1, tetapi barisnya **belum ada** di `docs/deviations.md` (ditulis S12). Isi registri saat
   ini: DEV-1..24, DEV-27, DEV-28; DEV-25 (S8), DEV-26 (S12, bersyarat), DEV-29 (S12) dicadangkan. `CLAUDE.md` bagian
   Status masih menyebut "M3 belum dimulai" dan DEV-1..23 (milik S16).

## 3. S1: kontrak, refactor lifecycle, antrean after-commit, alat commit

Commit: `425d367`, `814f0a9`, `d49cf22`, `98d7ca3`, `dd22867`, `fe0406c`, `912a65b`, `cf263b9`.

Antarmuka nyata:

| Antarmuka | Lokasi | Catatan |
| --- | --- | --- |
| `AfterCommit {Realtime, Job, Invalidate}`, `AfterRollback`, `AfterCommitQueue`, `Job::new(method, user, run)`, `Invalidate::{Bus, Keys}` | `crates/karat-core/src/after_commit.rs` | `database/database.py` `after_commit`/`after_rollback` |
| `Tx::after_commit`, `Tx::after_rollback`, `Tx::take_ready`, `Tx::after_commit_queue` | `crates/karat-core/src/tx.rs` | signature `commit_and_chain`/`rollback_and_chain` tidak berubah |
| `TxEvent {Begin, Statement, Detached, Commit, Rollback}`, `Tx::start_recording`, `Tx::stop_recording`, `Tx::recorded`, `Tx::record_detached` | `crates/karat-core/src/tx.rs` | perekam statement untuk uji S7 (M3-D5) |
| `karat_db::detached::{pool, sql, MAX_CONNECTIONS}` | `crates/karat-db/src/detached.rs` | SELECT konfigurasi di luar transaksi request, tercatat `TxEvent::Detached` |
| `karat_http::after_commit::{run_ready, job_ctx, MAX_ITEMS}`; `run_ready_in` (crate) | `crates/karat-http/src/after_commit.rs` | dipanggil `pipeline.rs:sync_database` (juga bila commit akhir gagal) dan `pipeline.rs:rollback`; `Realtime` dibuang (S-DOC-09) |
| `karat_http::{RequestBody, request_body}` | `crates/karat-http/src/pipeline.rs` | disimpan `pipeline.rs:run` di `ctx.ext`; **bukan** `karat-core/src/ctx.rs` seperti plan (karat-core tidak bergantung pada `bytes`) |
| `DocState { action: Option<Action>, flags: DocFlags, … }`, `DocState::from_loaded` | `crates/karat-doc/src/lib.rs`, `crates/karat-doc/src/flags.rs` | `Action::as_str` = `self._action` upstream |
| `Event`, `Use {Load, Save, InternalInsert, Submit, Cancel, Delete}`, `Status`, `DocController`, `ControllerRegistry::{builtin, port, internal, plain, doc_event, status, doc_event_handler}`, `install`, `registry`, `is_plain` | `crates/karat-doc/src/controller.rs` | `install` mengembalikan `Result<(), Box<ControllerRegistry>>`; `builtin()` = perilaku M2 (Version, Activity Log `Internal`) |
| `lifecycle::{insert, save}` (+ `save.rs` re-export), `links::validate_links`, `perm_write::validate_higher_perm_levels` (async `&mut`), `validate::run_validate` (async) | `crates/karat-doc/src/{lifecycle,links,perm_write,validate}.rs` | refactor tanpa perubahan perilaku dari `save.rs` |

Uji: `cargo test -p karat-core after_commit`, `cargo test -p karat-doc controller flags`, dan uji DB
`KARAT_TEST_SITES=$PWD/var/sites-karat_m3sNN cargo test -p karat-http --test after_commit` (8) dan
`-p karat-db --test detached_db` (4).

Stub: Lokasi S-DOC-02 (`perm_write.rs`), S-DOC-04 (`lifecycle.rs` + `links.rs`), S-DOC-07 (`lifecycle.rs`), dan
S-DOC-09 (`lifecycle.rs:run_post_save_methods` + `karat-http/src/after_commit.rs:run_ready`, perilaku "item
`AfterCommit::Realtime` dibuang runner") dipindah. Tidak ada stub baru atau dihapus. DEV: tidak ada.

## 4. S2: fixture v3 dan snapshot v3

Commit: `e8c546a`, `5f9c1e5`, `9e6c4f5`, `8f863df`, `fc5b082` (sebelum S1). Jendela oracle S2 sudah selesai.

- DocType v3: KT Validate (+ KT Validate Row, KT Validate Tag), KT Titled, KT Disable, KT Ref Doc (+ KT Ref Doc Item),
  KT AutoInc, KT UUID, KT Format, KT Rule (+ DNR `kt-rule-naming`). Seed: `ktv-seed-1` (draft), `ktv-seed-2`
  (submitted, owner `user_limited`), `kt-titled-1..3`, `kt-disable-1` (aktif)/`kt-disable-2` (nonaktif), KT AutoInc 1/2
  (`nextval` berikutnya 3), KT UUID dua baris. Rincian field per DocType: [difftest.md](../difftest.md) bagian "Data
  fixture (snapshot v3)".
- Share dan default: DocShare `write` `user_limited` atas KT Owned `kto-admin-4` dan KT Types `ktt-shared-1`
  (`masked_note` 'rahasia bersama', `hidden_amount` 4321.5); DefaultValue global `kt_simple` = `kt-simple-seed-2`
  (ikut `sysdefaults` boot).
- Efek pada skenario baca v2: pembatas `ktt-%` kini juga mencakup `ktt-shared-1` (pakai `ktt-0%` untuk seed v2 saja);
  KT Owned 10 baris; `user_limited` punya hak write tingkat DocType atas KT Owned/KT Types lewat share; boot
  Administrator `can_submit` memuat KT Validate dan KT Ref Doc.
- Uji: `fixtures/verify-v3.sql` (49 cek, `JUMLAH BEDA 0`); `read/meta/getdoctype_all_*`, `meta_v2_*` dibangkitkan
  ulang (`karat-difftest gen --check`).

Pemakaian per tahap (M3-D16): S10 → KT Validate (`fetch_from`, default dinamis, `set_only_once`, `non_negative`,
`precision`, `ignore_xss_filter`, opsi Data, permlevel 1/2, mask, Table MultiSelect); S7 → KT AutoInc, KT UUID,
KT Format, KT Rule + DNR; S9 → share `kto-admin-4`/`ktt-shared-1` (PUT 200, DELETE 403, restore mask, reset
permlevel 2), `fetch_from`, default `:KT Simple`; S11 → KT Validate (Datetime/Time/Duration/Currency ber-`options`);
S12 → KT Ref Doc/KT Disable, `allow_on_submit` di `KT Validate.remarks` dan `KT Validate Row.note`.

## 5. S3: Harness I (normalisasi dan `db_check` tulis)

Commit: `e693e3e`, `b718ccc`.

Antarmuka nyata (`crates/karat-difftest/src/`):

- `db.rs`: `fetch_rows`, `finish(rows, key_mask)`, `OrderKey`, `DumpRow`, `database_name`, `encryption_key_from_site`.
  Urutan dump `ORDER BY creation, parenttype, parentfield, idx, name` lalu urut ulang stabil tanpa token hash (`<H>`).
- `normalize.rs`: `Bound`, `SideNorm::{add_sid, add_value_mask, set_volatile, mask_str}`, `mask_plain`,
  `apply_volatile`, `hashless`. Masker per sisi: `<SID_HASH>`, `<CLIENT_IP>` (dari `tabUser.last_ip`, hanya bila
  skenario punya `db_check`), `<DB>` di pesan MariaDB (M3-D9), `<UNIQ>` (self-check).
- `runner.rs`: `Options` (`Options::from_env`), `DbSource::Fake`, `JobsProbe::Fake`, `FakeDb`, `FakeJobs`,
  `uniq_base`, `Runner::with_options`, `DEFAULT_ORACLE_COMPOSE`; pembaca antrean RQ oracle `JOBS_SCRIPT` +
  `Runner::wait_oracle_jobs` + `docker_exec` (hanya baca, batas 15 detik).
- `scenario.rs`: `Isolation {Shared, Reset}` (`Scenario::isolation()`), `DbDiff`/`DbDiffMode`/`DbDiffSpec`
  (`Scenario.db_diff`), `DbCheck::settle()` (≤ `MAX_SETTLE_MS` 5000), `DbCheck::decrypt()`, `BUILTIN_VARS` (+`uniq`).
- Aturan `--check` baru: `e2e-` di `write/**` wajib memuat `${uniq}`; `settle` wajib di `write/delete/**`;
  `db_diff: {mode: off}` wajib `reason` atau `deviation` yang ada.

Skenario: `write/insert_simple_mandatory` (diperbaiki, `db_check` difilter judul), `write/harness/uniq_names`,
`write/harness/settle_job`. Ketiganya lulus self-check `--repeat 2` dan gagal terhadap Karat sampai REST tulis ada
(S13; saat ini D-4 S-HTTP-16).

Uji: `cargo test -p karat-difftest` (112 unit, runner dengan server dan DB palsu). Stub/DEV: tidak ada.

Catatan: `settle` membutuhkan `docker compose exec` ke `redis-queue` oracle; tanpa docker set
`DIFFTEST_ORACLE_JOBS=off` (settle lalu hanya mengulang dump). Kunci `decrypt` dibaca dari env
`DIFFTEST_ENCRYPTION_KEY`, lalu config site Karat (`DIFFTEST_KARAT_SITES`/`DIFFTEST_KARAT_HOST`, bukan flag
`--karat-sites`), lalu `site_config.json` oracle.

## 6. S5: sanitasi HTML dan repr Python

Commit: `2180401`, `76a182c`, `99a8067`, `cf94e76`, `3c0895c`, `0779a7d`, `ba64b2a`, `1afb015`, `52317d9`
(orchestrator), `e452a60`.

Antarmuka nyata (signature lengkap di interfaces.md bagian 9):

- `karat_core::html` (`crates/karat-core/src/html/mod.rs`, `json_py.rs`, `unescape.rs`, `allowlist.rs`):
  `clean_html`, `clean_email_html`, `sanitize_svg`, `sanitize_html`, `sanitize_html_with` + `SanitizeOpts`
  /`DisallowedTags`/`COMMENT_DISALLOWED_TAGS`, `sanitize_guest_form_dict`, `is_json_py`/`check_json_py`
  (`JsonCheck`, `JsonRecursionError` → `FrappeError` 500 `RecursionError`, `PY_JSON_MAX_DEPTH` 52145),
  `has_html_tags`, `strip_html` (dipindah dari karat-doc), `unescape_html`.
- `karat_core::pyrepr` (`crates/karat-core/src/pyrepr.rs`): `PyArg` (+`exc`, `from_json`), `py_repr`, `py_repr_args`,
  `py_str_exc_args`, `py_repr_str`, `py_float_repr`.
- `karat_core::error`: varian builtin `RuntimeError` dan `RecursionError` (500 tanpa msgprint).
- `karat_core::messages::clean_html` kini lewat ammonia (S-HTTP-15 dihapus).

Uji: `cargo test -p karat-core --test html_oracle` (corpus golden 285 masukan × 8 fungsi), `cargo test -p karat-core
--lib html::`; skenario `read/msgprint_clean_html`. Corpus dibangkitkan ulang lewat
`crates/karat-core/tests/gen_html_oracle.py` (lihat kepala file).

Stub: S-HTTP-15 dihapus; S-HTTP-11 tetap (fungsi siap, integrasi S13). DEV: DEV-27 (ammonia 4.1.9 vs nh3 0.3.7,
dijaga `tests/html_oracle.rs:DEV27`), DEV-28 (batas `json.loads` deterministik). ADR 0005 (ammonia 4.1.9 vs 4.1.4 +
ignore advisory) masih draft, menunggu user.

## 7. Untuk tahap gelombang 2

- **S4 (Harness II).** Ganti penolakan `TIDAK-DIJALANKAN` di awal `Runner::run` dengan reset H8; `JOBS_SCRIPT`,
  `wait_oracle_jobs`, dan `docker_exec` boleh dipindah ke `oracle_jobs.rs`. dbdiff memakai `db::fetch_rows` +
  `db::finish` dan `normalize::mask_plain`/`apply_volatile` supaya urutan dan masker sama dengan `db_check`. Kunci
  `decrypt` membaca env, bukan flag `--karat-sites`: teruskan flag lewat field `Options` baru bila perlu. Lihat juga
  butir 4 bagian 2 (validasi `--only`). `scripts/ci.sh` tahap `difftest` saat ini: self-check penuh + oracle vs Karat
  `--milestone $KARAT_MILESTONE` (bawaan M2); write/ ikut dijalankan tetapi tidak menentukan.
- **S6 (lifecycle).** `ControllerRegistry::builtin()` belum memuat `Deleted Document`/`Comment` dan handler
  `doc_events["*"]`; `karat-cli/src/main.rs` belum memanggil `karat_doc::controller::install` (tanpa install,
  `registry()` = `builtin()`). `Use::{Submit, Cancel, Delete}` sudah ada. Flag ada di `st.flags.*`, aksi di
  `st.action`. Antrean: `ctx.db.after_commit(AfterCommit::Realtime(..))` untuk `notify_update` (dibuang runner,
  S-DOC-09) dan `AfterCommit::Invalidate(Invalidate::Bus(Invalidation::doctype(CacheKind::Singles, dt)))` untuk Single.
  Bacaan konfigurasi sebelum penamaan lewat `karat_db::detached::sql(&ctx.site, &mut ctx.db, sql, &params)` di
  belakang cache ber-epoch (M3-D5, M3-D14).
- **S7 (penamaan).** Uji "statement pertama": `ctx.db.start_recording(); lifecycle::insert(..); let ev =
  ctx.db.stop_recording();` statement pertama setelah `TxEvent::Begin` harus `SELECT … tabSeries … FOR UPDATE`
  (contoh perekam di `crates/karat-db/tests/detached_db.rs`). Repr `DuplicateEntryError`:
  `pyrepr::py_repr_args(&["KT Parent".into(), name.into(), PyArg::exc("IntegrityError", [1062i64.into(),
  msg.into()])])`. Harness menyamarkan nama DB di pesan MariaDB (`<DB>`). Counter v3: KT AutoInc `nextval` 3, DNR
  `KTR-` counter 0, KT Format tanpa counter.
- **S8 (child).** `DocState::from_values` milik S8 di gelombang 2 (`crates/karat-doc/src/lib.rs`, bagian `DocState`).
  Urutan dump harness sudah `parenttype, parentfield, idx`, jadi `db_check` tabel child dibandingkan per urutan
  baris. DEV-25 (U5) dialokasikan ke S8.
- **S9 (perm tulis, default, Link).** `perm_write::validate_higher_perm_levels` sudah async `&mut` (STUB S-DOC-02).
  `fetch_from` dari Text Editor: bila nilai truthy, `html::unescape_html(&html::strip_html(&value))`
  (`model/document.py` 3220–3221). Fixture: share `write` `kto-admin-4`/`ktt-shared-1`, default global `kt_simple`.
- **S10 (validasi).** S-DOC-05: ganti `serde_json::from_str(..).is_ok()` di `crates/karat-doc/src/validate.rs` dengan
  `karat_core::html::sanitize_html(&v)?` (Err → 500 `RecursionError`); pengecualian `_sanitize_content`
  (`document.py` 3440–3474) tetap di pemanggil; User: `sanitize_html_with(v, SanitizeOpts { always_sanitize: true,
  disallowed_tags: Some(DisallowedTags::All) })`. Respons HTTP `RecursionError` wajib `deviation: DEV-28` atau masker
  angka kB. `fernet_encrypt` (U4) milik S10 di `crates/karat-auth/src/crypto.rs`; dekripsi harness sudah ada
  (`decrypt: [password]` pada `__Auth` dengan `where … and encrypted = 1`).
- **S12/S13/S14 (gelombang 3, dicatat lebih awal).** Job `delete_dynamic_links` lewat
  `ctx.db.after_commit(AfterCommit::Job(Job::new("frappe.model.delete_doc.delete_dynamic_links", ctx.user.clone(),
  …)))`; commit per item `delete_bulk` cukup `ctx.db.commit_and_chain()`. S13: `karat_http::request_body(ctx)` untuk
  `get_request_form_data`, dan `karat_core::html::sanitize_guest_form_dict` di `pipeline.rs:is_whitelisted` (hapus
  `has_html_tags` lokal dan baris S-HTTP-11). S12 Comment: `sanitize_html_with(.., COMMENT_DISALLOWED_TAGS)`.

## 8. Isu terbuka

- **Container sisa riset** `m3suite-eph-oracle` (image `a7a5f8856d1b`, lapis fixture v2 lama, `127.0.0.1:18478`) dan
  `m3suite-rt-redis` masih hidup (plan bagian 8, gaps G12). Izin `docker stop` ditolak untuk agen; butuh user:
  `docker stop m3suite-eph-oracle m3suite-rt-redis` (keduanya `--rm`), lalu `docker rmi a7a5f8856d1b`. Tidak dipakai
  tahap mana pun dan tidak mengganggu oracle.
- **ADR 0005** (ammonia 4.1.9 vs 4.1.4 + ignore advisory vs 4.1.10/4.2) masih draft, menunggu user. ADR 0004 diterima
  sementara (U3).
- **Validasi `--only` global** (bagian 2 butir 4): hambatan nyata bagi 5–6 agen yang menulis `scenarios/write/`
  bersamaan. Usul ke S4.
- **Dokumen milik S16** yang tertinggal: `CLAUDE.md` bagian Status (masih "M3 belum dimulai", DEV-1..23),
  `docs/upstream-map.md` (belum memetakan `utils/html_utils.py` → `karat_core::html`/`pyrepr`), baris DEV-29 di
  `docs/deviations.md` (S12), `scripts/ci.sh` `KARAT_MILESTONE` masih M2 (naik ke M3 di gerbang M3).
- **Respons HTTP `RecursionError`** (field `exception`, angka kB) belum diuji skenario difftest; tahap yang
  menghasilkannya lewat HTTP (S10/S13) wajib `deviation: DEV-28` atau masker angka kB.
- **`RequestBody`** ada di `karat-http`, bukan `karat-core/src/ctx.rs` seperti plan S1 (alasan: karat-core tidak
  bergantung pada `bytes`); nilainya tetap di `ctx.ext` (M3-D11). Crate di bawah karat-http yang butuh body mentah
  harus menerimanya sebagai argumen.
- **Kunci Redis basi** dari tahap lama (DB-nya sudah tidak ada): prefix `karat_m2s07` (9 kunci), `karat_m2s13` (8),
  `karat_rf3` (6), `karat_rf5` (3) di Redis Karat. Tidak dihapus G1 (bukan prefix tahap M3); aman dihapus orchestrator
  lewat `flush_karat_redis <db>`.
- **File sementara** S1/S2 di scratchpad `m3-S1/`, `m3-S2/` (izin `rm` ditolak saat itu); tidak berbahaya.

## Adendum orchestrator: gelombang 2 lanjutan (8 Desember 2026)

Percobaan pertama gelombang 2 terhenti karena batas pemakaian akun. **S4 dan S8 selesai** (`done`). S6, S7, S9, dan
S10 dilanjutkan dari commit dan perubahan belum di-commit milik masing-masing (lihat "LANJUTAN BILA TERPUTUS"). Permintaan
lintas tahap dari laporan S8 dan S4 yang sekarang **wajib**:

- **S6 (mendesak):** sejak `6661958`, `DocState::from_values` menerima baris child, tetapi `lifecycle.rs` belum
  memanggil `child.rs`. Akibatnya `savedocs` dengan baris child menjawab 200 sementara barisnya tidak tersimpan
  (`write/child/savedocs_rows`). Pasang pemanggilan di jalur insert dan save, urut sesuai `model/document.py`:
  - insert: `set_new_name_in_children`, `set_parent_in_children`, `set_children_defaults`,
    `set_children_user_and_timestamp`, `set_children_docstatus`, `insert_children`;
  - save: `set_name_in_children`, `update_children`, ditambah validasi child yang sudah ada.

  Semua ada di `crates/karat-doc/src/child.rs`. Pemanggilannya tidak mengubah `child.rs`.
- **S9:** default `:DocType` pada child (KT Validate Row.qty `':KT Simple'` dari `parent_doc.kt_simple`,
  `create_new.py:get_default_based_on_another_field`) masih jatuh ke D-4. Buat
  `defaults::new_child_template(ctx, child_meta, parent: &Document, parentfield) -> IndexMap`, lalu ganti isi
  `child.rs:child_template` (penanda `// M3 S9`) supaya memanggilnya. owners.tsv kini memberi S9 hunk itu saja.
- **S7 (opsional):** `child.rs` memetakan error 1406/1062 dari UPDATE DEV-25 lewat `db::db_update`. Bila waktu cukup,
  sediakan `db_update_filtered(ctx, doc, meta, extra)` di `db.rs`. Pemakaiannya di `child.rs` dikerjakan Gerbang 2.
- **Semua tahap:** loader `karat-difftest` sudah toleran (S4: dengan `--only`, hanya file terpilih yang fatal), jadi
  jalan pintas ROOT salinan di bagian isu tidak diperlukan lagi.
- **Gerbang 2:** jalankan self-check berpemulihan untuk `write/harness/reset_isolation` dan `write/naming/*`, jalur
  sukses P1–P4 (setelah REST insert ada, S13; bila belum, catat), dan `scripts/roundtrip.sh` terhadap `karat_difftest`
  sesudah suite.
