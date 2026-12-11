# M3: serah terima keputusan final 8 Desember 2026

Ditulis orchestrator, 8 Desember 2026, setelah user mendelegasikan semua keputusan terbuka M3 ("yang M3 pilihkan yang
terbaik") dan panel juri (9 evaluasi independen, 1 sintesis) menetapkan pilihan final. Keputusan dan alasannya ada di
[decisions.md](decisions.md) bagian "Catatan keputusan 8 Desember 2026", [ADR 0003](../adr/0003-stub-m1-melewati-m4.md),
[ADR 0004](../adr/0004-strategi-controller.md), dan [ADR 0005](../adr/0005-ammonia-advisory.md). Dokumen ini hanya
memuat tindak lanjut kode, uji, dan dokumen yang **belum dikerjakan** saat ditulis (HEAD `7918d37`, gelombang 2 dan
Gerbang 2 berjalan).

Yang sudah diterapkan orchestrator dan tidak diulang di sini: status dan isi ADR 0003/0004/0005, `docs/deps.md` baris
ammonia, DEV-21 dan DEV-27 di `docs/deviations.md`, baris U1–U6/M3-D2/M3-D7/M3-D8/M3-D16/M3-D20 di
[decisions.md](decisions.md), bagian 1/2/4/6/9 [plan.md](plan.md), dan catatan "direncanakan" di
[interfaces.md](interfaces.md) bagian 11.

Pemilik mengikuti [owners.tsv](owners.tsv). "ORCH menetapkan" berarti file itu belum punya pemilik tahap untuk
pekerjaan ini; orchestrator menambah baris `owners.tsv` lewat `-s ORCH` sebelum tahapnya mulai. Commit tetap hanya
lewat `scripts/commit-own.sh` (M3-D18), satu commit per butir K dengan ID FR dan `path:fungsi` upstream.

## Ringkasan dan urutan

| ID | Isi | Pemilik | Harus sebelum / sesudah |
| --- | --- | --- | --- |
| K1 | `html_oracle.rs`: DEV27 triple, assert versi nh3, komentar | S5 | Bebas |
| K2 | `__Auth` baris child asing tidak disentuh (`validate.rs`) | S10 | Sebelum K3 lulus dan K4 |
| K3 | Uji DB `child_db.rs` dan `move_row.yaml` konvergen | S8 | Sesudah K2 (uji `__Auth`); bagian `move_row` bebas |
| K4 | Teks DEV-25 diperluas | S8 (baris DEV-25, plan bagian 6) | Sesudah K2 dan K3 |
| K5 | Manifest controller D+ (`gen_core_controllers.py`, JSON, `CoreController`, uji) | S6 | **Sebelum S12 menulis `insert_feed`** (K6) |
| K6 | `internal_with`, `DocFlags::internal_use`, controller Comment sempit, kasus hapus di rekaman urutan hook | S12 (hunk S6/S11/ORCH) | Sesudah K5; S11 memasang `internal_use` di `save_version` |
| K7 | Sanitasi Guest lewat `spawn_blocking` + semaphore | S13 | Bersama penghapusan S-HTTP-11 (gelombang 3) |
| K8 | E-14/E-15, perubahan `docs/stubs.md`, `stub_registry.rs` + `KARAT_STUB_GATE` | S16 | Sesudah S13/S14 membuat S-HTTP-21/S-DESK-01 |
| K9 | `docs/m3/report.md`: ketertelusuran, tabel "Dihapus di", Beda dari SPEC, DEV-25 | S16 | Terakhir |
| K10 | `interfaces.md` bagian 11 menjadi "berlaku", baris `owners.tsv` | ORCH | Sebelum K5/K6/K8 mulai (owners), sesudah K5/K6 masuk (interfaces) |
| K11 | Catatan rencana M4 (bukan pekerjaan M3) | ORCH (rencana M4) | Saat menyusun rencana M4 |

## K1. `html_oracle.rs`: DEV27 bertiga, assert versi nh3, komentar (ADR 0005)

- **Pemilik**: S5 (`crates/karat-core/tests/html_oracle.rs`). S5 sudah selesai di gelombang 1; ORCH menjalankan ulang S5
  atau menetapkan tahap lain untuk baris ini.
- **File**: `crates/karat-core/tests/html_oracle.rs`, komentar modul `crates/karat-core/src/html/mod.rs`.
- **Spesifikasi**:
  - `DEV27` menjadi `&[(&str, &str, &str)]`: (masukan, fungsi, keluaran_karat_diharapkan). Nilai ketiga diisi keluaran
    Karat sekarang (ammonia 4.1.9; identik dengan ammonia 4.2.5 dari nh3 0.3.8 pada corpus menurut eksperimen
    orchestrator, keduanya dengan url 2.5.9).
  - Lengan `(false, true)` pada `(true, false) | (false, true) => {}` di `html_oracle.rs:248` (sintesis menyebut
    "sekitar 256") sekarang menerima keluaran apa pun yang berbeda dari oracle. Pisahkan lengan itu supaya
    membandingkan `got` dengan nilai ketiga dan mendorong pesan ke `diffs` bila berbeda.
  - Tambah assert `fixture()["versions"]["nh3"] == "0.3.7"` dengan pesan yang merujuk ADR 0005, mis. "nh3 oracle
    berubah: ikuti syarat keluar ADR 0005 (ammonia =4.2.5 + html5ever 0.40.1 + cssparser 0.38.0, url tetap >= 2.5.9,
    bangkitkan ulang corpus, persempit DEV-27 ke kelas url)".
  - Perbaiki komentar `html_oracle.rs:75-78`: penanganan `url()` CSS berasal dari fitur 4.1.5 (4.1.4 tidak memproses
    `url()` sama sekali), lalu perbaikan 4.1.7 (RUSTSEC-2021-0157) dan 4.1.8 (RUSTSEC-2026-0373).
  - Pembangkitan ulang corpus untuk kelas selisih di luar corpus bersifat opsional; kelasnya sudah tercatat di teks
    DEV-27.
  - Perbarui komentar modul `crates/karat-core/src/html/mod.rs:7` ("DEV-27, draft ADR 0005") menjadi "DEV-27,
    ADR 0005 diterima (B)". File itu milik S5 juga, jadi masuk commit yang sama.
  - Komentar `Cargo.toml:22` ("DEV-27 (draft ADR 0005)") juga basi, tetapi keputusan ini menyatakan `Cargo.toml` tidak
    berubah. Perapiannya diizinkan saat `Cargo.toml` disentuh berikutnya (mis. syarat keluar ADR 0005), bukan commit
    tersendiri.
- **Selesai bila**: `cargo test -p karat-core --test html_oracle` lulus; mengubah satu nilai ketiga `DEV27` membuat uji
  gagal; mengganti `"0.3.7"` di fixture (salinan sementara) membuat assert gagal dengan pesan ADR 0005.

## K2. `__Auth` baris child asing tidak disentuh (U5, DEV-25)

- **Pemilik**: S10 (`crates/karat-doc/src/validate.rs`).
- **File**: `crates/karat-doc/src/validate.rs` (jalur `save_passwords_doc` yang dipanggil `validate_child_row` di
  `validate.rs:1110`; `save_passwords_doc` di `:642`).
- **Spesifikasi**:
  - Hanya bila meta child punya field Password: sebelum `save_passwords_doc` baris child, jalankan satu query per field
    Table:
    `SELECT name FROM tab<child> WHERE name IN (..) AND NOT (parent=? AND parenttype=? AND parentfield=?)`.
    Isi `IN` adalah `name` semua baris field itu di dokumen yang disimpan, termasuk baris `__islocal` yang membawa
    `name` dari klien. Nilai lewat parameter binding (NFR-1). Query berjalan di transaksi request setelah
    `set_new_name`, jadi tidak melanggar M3-D5.
  - Baris yang cocok (milik induk lain, atau field Table lain) tidak menjalankan `DELETE`/`INSERT … ON DUPLICATE KEY`
    `__Auth` (`remove_encrypted_password`/`set_encrypted_password`), tetapi field tetap diganti `"*" * len` di memori
    supaya respons identik dengan oracle. Nilai dummy `*` tetap dilewati seperti sekarang.
  - Tanpa field Password: tidak ada query tambahan.
  - Upstream yang ditiru selain baris asing: `model/document.py:3475-3496` (`_save_passwords`), dipanggil untuk child
    di `:1095`.
- **Selesai bila**: uji DB K3 bagian `__Auth` lulus; uji perekam statement (`Tx::start_recording`) menunjukkan nol
  query tambahan untuk simpan DocType yang child-nya tanpa Password; `write/validate/password` tetap lulus oracle vs
  Karat.

## K3. Uji DB child dan `move_row` konvergen (U5)

- **Pemilik**: S8 (`crates/karat-doc/tests/child_db.rs`, `scenarios/write/child/*`). S8 sudah selesai di gelombang 2;
  ORCH menjalankan ulang S8 atau menetapkan tahap lain.
- **File**: `crates/karat-doc/tests/child_db.rs`, `scenarios/write/child/move_row.yaml`.
- **Spesifikasi uji DB** (`child_db.rs`):
  - Meta child ber-Password sintetis (mis. salinan meta `KT Ref Doc Item` dengan satu field Data diubah menjadi
    Password di memori; kolomnya sudah ada di DB). `__Auth` induk lain tidak berubah untuk: baris asing berpassword,
    baris asing dengan nilai kosong (tidak ada `DELETE`), dan baris `__islocal` yang `name`-nya bertabrakan dengan baris
    induk lain. Nilai di memori tetap `"*" * len`.
  - Induk asal `docstatus` 1: setelah induk lain disimpan dengan baris milik induk asal, baris tetap di induk asal, isi
    dan `docstatus`-nya tidak berubah.
- **Spesifikasi `move_row.yaml`**:
  - Pindahkan `db_check` dari langkah "simpan B dengan baris milik A" ke langkah "baca ulang A" yang ber-DEV-25.
  - Hapus `deviation: DEV-25` dari langkah PUT bila run oracle vs Karat menunjukkan respons identik. Bila tidak
    identik, perbaiki Karat; jangan menambah `deviation`.
  - Tambah dua langkah penutup tanpa `deviation`: `PUT /api/resource/KT Ref Doc/${a}` dan `.../${b}` dengan
    `{items: []}`. KT Ref Doc tanpa `track_changes` (`kt_ref_doc.json`), jadi isi DB kedua sisi konvergen dan dbdiff
    skenario serta dbdiff penuh tetap aktif (`runner.rs:dbdiff_on` mengaktifkan dbdiff untuk `write/**`; langkah dbdiff
    yang gagal berstatus Fail tanpa deviasi).
- **Selesai bila**: `KARAT_TEST_SITES=… cargo test -p karat-doc --test child_db` lulus;
  `DIFFTEST_RESTORE=all DIFFTEST_FULL_DBDIFF=1 make difftest ARGS="--only write/child/move_row"` lulus, termasuk langkah
  `dbdiff` skenario dan dbdiff penuh (`scripts/difftest.sh:121`); `make difftest-check` hijau.

## K4. Teks DEV-25 diperluas (U5)

- **Pemilik**: S8. Baris DEV-25 milik S8 menurut plan bagian 6 (tabel DEV, baris DEV-25), dan owners.tsv mengizinkan
  setiap tahap mengubah baris DEV miliknya di `docs/deviations.md` (`*`). Dikerjakan di commit yang sama dengan K3
  atau sesudahnya, setelah K2 (S10) masuk HEAD. S8 sudah selesai, jadi ORCH menjalankan ulang S8 untuk K3+K4 atau
  menetapkan tahap lain. Orchestrator sengaja tidak mengubah DEV-25 sekarang supaya teks dan kode masuk bersama.
- **File**: `docs/deviations.md` baris DEV-25.
- **Spesifikasi**: tambahkan
  - cakupan `__Auth`: `_save_passwords` baris child (`model/document.py:1095`, `:3475-3496`) tidak menulis atau
    menghapus `__Auth` untuk `name` yang sudah milik induk lain atau field Table lain, termasuk baris `__islocal` yang
    `name`-nya bertabrakan; bintang di memori tetap dipasang sehingga respons sama;
  - alasan keamanan konkret: `check_permission("write")` hanya untuk dokumen yang disimpan (`document.py:823`, di
    `_save`), imutabilitas `docstatus` induk asal terlewati, reset permlevel `reset_values_if_no_permlevel_access`
    keluar dini untuk baris asing (`document.py:3635-3639`), dan alasan `parentfield` ikut difilter (baris field Table
    lain di induk yang sama);
  - syarat pemicu: klien mengirim `name` baris child milik induk lain atau milik field Table lain; tanpa itu perilaku
    sama dengan upstream;
  - rujukan uji baru (K3) dan bentuk baru `move_row` (langkah konvergen).
- **Selesai bila**: `make difftest-check` hijau (rujukan DEV-25 tetap valid); teks menyebut semua butir di atas.

## K5. Manifest controller varian D+ (ADR 0004)

- **Pemilik**: S6 (`oracle/scripts/*`, `crates/karat-doc/data/*`, `crates/karat-doc/src/controller.rs`,
  `crates/karat-doc/tests/core_controllers.rs`). Bila S6 sudah selesai saat butir ini mulai, ORCH menetapkan.
- **File**: `oracle/scripts/gen_core_controllers.py`, `crates/karat-doc/data/core_controllers.v16.63.1.json`,
  `crates/karat-doc/src/controller.rs`, `crates/karat-doc/tests/core_controllers.rs`.
- **Spesifikasi**:
  - Skrip menambah kunci per DocType:
    - `init`: `__init__`/`__setup__` di kelas yang badannya tidak trivial (bukan hanya `pass`, docstring, atau
      `super().__init__(*args, **kwargs)`);
    - `class_attrs`: penugasan di badan kelas di luar blok `if TYPE_CHECKING:`, sebagai nama → `ast.unparse(nilai)`
      (mis. `"no_feed_on_delete": "True"`);
    - `properties`: method berdekorator `@property`;
    - `fingerprints`: `sha256(ast.dump(fn))[:16]` per hook, override, method whitelisted, dan fungsi modul (usul kunci:
      `"<jenis>:<nama>"`, mis. `"hook:validate"`). `ast.dump` bergantung versi Python, jadi kunci `generator` mencatat
      versi Python container.
  - Bangkitkan ulang JSON **sekali** dengan Python container oracle, hanya baca:
    `docker compose -p karat-oracle exec -T backend /home/frappe/frappe-bench/env/bin/python -I -
    /home/frappe/frappe-bench/apps/frappe < oracle/scripts/gen_core_controllers.py >
    crates/karat-doc/data/core_controllers.v16.63.1.json`.
  - `controller.rs`: field baru di `CoreController` (`init`, `class_attrs`, `properties`, `fingerprints`).
    `has_hook` bernilai benar untuk semua event bila `init` tidak kosong (selain aturan kelas dasar yang ada). Accessor
    `no_feed_on_delete(doctype) -> FrappeResult<bool>` (benar bila `class_attrs["no_feed_on_delete"] == "True"`;
    DocType tanpa entri manifest = salah) untuk dipakai `insert_feed` (K6).
  - Uji `core_controllers.rs`:
    - pin `fingerprints` untuk logika yang di-port: Activity Log `before_insert`/`validate`, Comment `validate`
      (disarankan juga Comment `after_insert`/`on_update`, karena syarat no-op K6 bergantung pada badannya);
    - assert `no_feed_on_delete` benar untuk Deleted Document, Data Import Log, dan Comment
      (`deleted_document.py:29`, `data_import_log.py:26`, `comment.py:57`);
    - tripwire: `karat_sdk::hooks::raw_app_hooks(app)` untuk setiap `KNOWN_APPS` (`karat-sdk/src/hooks/mod.rs:23`)
      tidak memuat `override_doctype_class` maupun `extend_doctype_class`. Pesan gagalnya merujuk
      `model/document.py:127-153` (`import_controller`) dan `:219` (`extend_doctype_class`), yang wajib di-port
      sebelum app pemakainya ditambahkan.
- **Selesai bila**: JSON baru memuat keempat kunci untuk semua DocType; menjalankan ulang skrip menghasilkan byte
  identik; `init` Version, Comment, Activity Log, dan Deleted Document kosong (perilaku M3 tidak berubah,
  `hook_order.rs` tetap lulus); mengubah satu fingerprint yang di-pin membuat uji gagal; `make check` hijau.

## K6. `internal_with`, `DocFlags::internal_use`, feed Comment `Deleted` (ADR 0004 D+, M3-D1)

- **Pemilik**: S12 untuk `crates/karat-doc/src/delete.rs` dan controller Comment sempit. Hunk lain milik tahap lain
  menurut owners.tsv: `controller.rs`, `dispatch.rs`, `lifecycle.rs`, `oracle/scripts/*`, dan
  `tests/data/hook_order.oracle.txt` milik S6; `version.rs` milik S11; `flags.rs` tanpa pemilik gelombang 2/3 (S1 hanya
  gelombang 1). **ORCH menetapkan**: S6 mengerjakan hunk registri/dispatcher/lifecycle bila masih aktif, atau ORCH
  menambah baris owners.tsv untuk S12. Perubahan signature lewat orchestrator (M3-D1, K10).
- **File**: `crates/karat-doc/src/controller.rs`, `dispatch.rs`, `flags.rs`, `lifecycle.rs`, `version.rs`,
  `delete.rs`, file baru controller Comment sempit (lokasi ditetapkan ORCH, mis. `crates/karat-doc/src/comment.rs`),
  `oracle/scripts/record_hook_order.py`, `crates/karat-doc/tests/data/hook_order.oracle.txt`.
- **Spesifikasi**:
  - `ControllerRegistry::internal_with(doctype, uses, Arc<dyn DocController>)`. Enum `Status` tidak berubah; registri
    menyimpan controller di peta terpisah. `dispatch.rs:controller_for` cabang `Internal` (`dispatch.rs:129-134`):
    bila ada controller internal dan `c.events()` memuat `ev`, kembalikan `Some(c)`; selain itu perilaku lama (D-4
    S-DOC-12 bila `core_hook`). `builtin()` mendaftarkan Comment lewat `internal_with` dengan pemakaian yang sama
    seperti sekarang (`INTERNAL_INSERT`, `controller.rs:239`); S12 menambah `Use::Delete` bila penghapusan Comment
    lewat registri memerlukannya.
  - `DocFlags::internal_use: Option<Use>` (bawaan `None`) menggantikan hardcode
    `st.flags.ignore_permissions && st.meta().name == "Version"` di `lifecycle.rs:663`: `insert` memakai
    `st.flags.internal_use.unwrap_or(Use::Save)`. `version.rs` (`save_version`, S11) dan pembuat feed Comment
    (S12) memasang `Some(Use::InternalInsert)` bersama `ignore_permissions`.
  - Feed Comment `Deleted` (`model/delete_doc.py:595-614` `insert_feed`) dibuat lewat `lifecycle::insert`, bukan SQL
    langsung: `comment_type` `Deleted`, `reference_doctype` = DocType yang dihapus, `subject` = `"{_(doctype)} {name}"`
    (`_` identitas, S-MISC-05), `full_name` = `get_fullname(owner)`, `ignore_permissions`. Dilewati bila
    `no_feed_on_delete(doctype)` (K5) benar.
  - Controller Comment sempit, event yang diklaim `Validate`, `AfterInsert`, `OnUpdate`:
    - `validate` di-port penuh (`core/doctype/comment/comment.py:69-74`): `comment_email` = user sesi bila kosong;
      `content` = `sanitize_html` dengan `always_sanitize` dan `disallowed_tags` form/input/button (padanan
      `karat_core::html` untuk Comment);
    - `after_insert`/`on_update` no-op **dicek saat runtime** hanya bila `comment_type` bukan `Comment` dan tidak ada
      di `key_map` (`comment.py:94-104`; `update_comment_in_doc` keluar di `:230`), dan `notify_mentions` tidak
      bertindak (tanpa `reference_name` atau `content`, `desk/notifications.py:468`). Selain itu D-4 S-DOC-12.
  - Rekaman urutan hook: tambah kasus hapus ke `record_hook_order.py` (mis. bagian `kt_simple_delete`; disarankan
    perekam juga mencatat `Comment.*` dan `Deleted Document.*` di bagian hapus supaya urutan controller sempit ikut
    terbandingkan), rekam ulang `hook_order.oracle.txt` lewat `record_hook_order.sh` (transaksi di-rollback), dan
    bandingkan di `hook_order.rs`.
- **Urutan**: K5 (accessor `no_feed_on_delete`) masuk HEAD sebelum S12 menulis `insert_feed`. `internal_with` dan
  `internal_use` masuk sebelum `delete.rs` memakainya.
- **Selesai bila**: `grep -n '== "Version"' crates/karat-doc/src/lifecycle.rs` kosong; uji unit `controller_for`:
  Comment `Validate`/`AfterInsert`/`OnUpdate` dijalankan controller sempit, `OnTrash` tetap D-4, `after_insert`
  dengan `comment_type = "Comment"` D-4; `hook_order.rs` lulus dengan bagian hapus; skenario `write/delete/*` lulus
  dengan dbdiff skenario kosong untuk `tabComment` dan `tabDeleted Document`.

## K7. Sanitasi `form_dict` Guest lewat `spawn_blocking` (ADR 0005, plan bagian 9)

- **Pemilik**: S13 (`crates/karat-http/src/pipeline.rs`, gelombang 3).
- **File**: `crates/karat-http/src/pipeline.rs` (`is_whitelisted` `:635`, stub S-HTTP-11 `:650`), uji di
  `crates/karat-http/tests/`.
- **Spesifikasi**:
  - Saat menghapus S-HTTP-11, panggil `karat_core::html::sanitize_guest_form_dict`
    (`crates/karat-core/src/html/mod.rs:287`).
  - Bila total panjang nilai string bertag HTML (`has_html_tags`) melebihi **64 KiB**, jalankan lewat
    `tokio::task::spawn_blocking` dengan semaphore global (ukuran permit ditetapkan S13, mis.
    `std::thread::available_parallelism()`, dicatat di komentar); di bawah ambang jalankan langsung. `form_dict`
    dipindah dengan `std::mem::take` lalu dikembalikan.
  - Keluaran tidak berubah, termasuk `RecursionError` pertama yang menghentikan proses (DEV-28) dan urutan upstream:
    sanitasi terjadi di dalam `is_whitelisted` (`frappe/__init__.py:is_whitelisted` 498-503), sebelum
    `is_valid_http_method`. `is_whitelisted` Karat sekarang sinkron, jadi S13 memindahkan sanitasi ke titik async
    tepat setelahnya tanpa mengubah urutan error.
  - Jalur terautentikasi (`_sanitize_content` saat simpan) tidak diubah di M3; itu item M4 (K11).
- **Selesai bila**: `write/validate/guest_sanitize` lulus oracle vs Karat; uji unit membandingkan keluaran jalur
  `spawn_blocking` dan jalur langsung untuk masukan yang sama (termasuk kasus `RecursionError`); uji `current_thread`
  menunjukkan request `/api/method/ping` paralel tetap dijawab selama satu request Guest dengan nilai HTML ±720 KB
  disanitasi.

## K8. Errata, registri stub, dan gerbang registri (S16)

- **Pemilik**: S16 (`docs/spec-errata.md`, `docs/stubs.md`, `scripts/ci.sh` bagian `KARAT_MILESTONE`).
  `crates/karat-cli/tests/stub_registry.rs` (uji M1 yang sudah ada, `568a7f5`) belum punya pemilik M3: **ORCH
  menetapkan** (usul S16).
- **File**: `docs/spec-errata.md`, `docs/stubs.md`, `crates/karat-cli/tests/stub_registry.rs`, `scripts/ci.sh`.
- **Spesifikasi `docs/spec-errata.md`**:
  - E-14 sesuai M3-D15: enkripsi Password FR-AUTH-6 sebagian di M3 (`_save_passwords` berjalan di `_validate` setiap
    simpan, `document.py:1082`/`:1095`), plus jalur tanpa `encryption_key` (DEV-21).
  - E-15 untuk `SPEC.md:542/548` dengan bunyi empat syarat [ADR 0003](../adr/0003-stub-m1-melewati-m4.md) bagian
    "Keputusan" (salin persis), merujuk tabel registri dan pengecualian biaya bernama ADR 0003.
  - Status keduanya "menunggu keputusan user", sama seperti errata E-1..E-10 yang sudah ada. E-11..E-13 juga tugas
    S16 menurut M3-D15 (belum ada di `spec-errata.md` saat dokumen ini ditulis).
- **Spesifikasi `docs/stubs.md`** (S13/S14 membuat baris ID baru saat kodenya masuk; S16 merapikan):
  - Pembukaan (baris 9-12 sekarang: "Konflik SPEC terbuka (ADR 0003, draft) … 26 baris M1 …") diganti aturan E-15:
    semua baris, apa pun asalnya, wajib menyebut jangkar SPEC `path:baris` di kolom "Dihapus di" bila milestone-nya
    > M4, atau terdaftar sebagai pengecualian biaya bernama di ADR 0003; kelas guard per baris ada di tabel ADR 0003.
  - S-AUTH-09: "Dihapus di" menjadi `M6 (Notification evaluate_alert: safe_eval Q1 SPEC.md:45; Email Queue
    SPEC.md:412)`. Guard menjadi "Notification aktif untuk User (`crates/karat-auth/src/login.rs`); snapshot punya
    2 Notification nonaktif" (Error Log dan Integration Request, `enabled` = 0, diperiksa di
    `fixtures/snapshot.sql.gz`).
  - S-DOC-13, S-DOC-15, S-DOC-20: tambah label "penundaan proyek (tepi FR-DOC-3/FR-DOC-10 M3), fail-closed".
  - S-DESK-01: "Dihapus di" `M4 (aksi list Desk; runner M3-D4/DEV-29)`.
  - S-HTTP-21: jangkar per bagian: rename M7 `SPEC.md:82`, `add_comment` M5 (Comment `SPEC.md:411`), method
    controller M6 (`SPEC.md:404-412`), `as_csv` = penundaan tepi FR-API-1.
  - S-DOC-12: "Dihapus di" ditambah `M7 (Virtual DocType SPEC.md:83)` untuk sisa jalur baca S-DOC-01 yang dipindah di
    `dbb2351` (DocType/child table virtual); kolom Perilaku sudah menyebutnya, kolom "Dihapus di" belum.
- **Spesifikasi `stub_registry.rs`** (uji ini sudah memeriksa komentar `STUB <ID>` dan kolom Lokasi; tambahan ±30
  baris, tanpa dependency baru, memakai pembaca registri yang ada (`registry()`) dan pemindai manual seperti
  `stub_ids`):
  - Kolom "Dihapus di" (kolom terakhir) wajib memuat token `M<n>` atau frasa "Saat app". Rujukan keputusan
    `M<n>-D<k>` (mis. `M3-D4`) tidak dihitung sebagai token milestone.
  - Dengan env `KARAT_STUB_GATE=M<n>`, uji gagal bila ada baris yang memuat token milestone ≤ n, dengan pesan yang
    menyebut ID baris dan E-15. Tanpa env, hanya aturan pertama.
  - `scripts/ci.sh` meneruskan `KARAT_STUB_GATE` ke tahap `rust`; usul: bawaannya sama dengan `$MILESTONE` setelah S16
    menaikkan `KARAT_MILESTONE` ke M3. Uji ini menegakkan butir 5 acceptance M3 sekarang dan syarat (1) E-15 di
    Gate 2.
- **Selesai bila**: `KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry` lulus di HEAD penutupan M3 dan
  gagal untuk registri uji yang memuat baris ber-M3; skrip hitung ADR 0003 bagian "Lampiran: skrip hitung" (disalin
  ke berkas sementara dengan perintah `awk` di bagian Konteks ADR itu) pada HEAD itu mencetak "masih memuat token M3:
  0", atau one-liner padanannya di blok yang sama mencetak 0 di kolom keempat; E-14 dan E-15 ada di `spec-errata.md`
  dengan status "menunggu keputusan user".

## K9. Laporan M3 (S16)

- **Pemilik**: S16 (`docs/m3/report.md`).
- **Spesifikasi**:
  - Tabel ketertelusuran per klausa untuk 13 baris asal ber-M3: setiap klausa menuju skenario/commit yang
    menutupnya atau ID penerus tertutup. Termasuk klausa S-DOC-01 "DocType tidak dikenal di `getdoc` → `ImportError`
    500", yang di `dbb2351` dipindah ke S-DOC-12 bersama sisa jalur baca S-DOC-01.
  - Tabel "Dihapus di" lama ke baru untuk setiap baris yang berubah, dari `git diff c3af727 -- docs/stubs.md`.
  - Bagian "Beda dari SPEC": penundaan tepi FR M3 (S-DOC-13/15/20, `as_csv`), E-14, E-15 dan pengecualian biaya
    bernama yang menunggu keputusan user di Gate 2, DEV-27 (selisih terhadap nh3 0.3.7 oracle; terhadap nh3 0.3.8
    tinggal kelas `^` menjadi `%5E` karena url 2.5.9), dan DEV-25 sebagai **deviasi keamanan** (bug upstream
    `update_child_table` tidak ditiru, termasuk `__Auth`).
  - Bagian pertanyaan memuat sisa pertanyaan user (bagian "Pertanyaan untuk user" dokumen ini); pemberitahuan di
    bagian "Catatan untuk user" masuk bagian "Beda dari SPEC", bukan sebagai pertanyaan baru.
  - Hitungan registri akhir dengan skrip lampiran ADR 0003 (`--rinci`, cara menjalankannya di bagian Konteks ADR itu)
    dan pembaruan tabel ADR 0003 bila registri bergeser.
- **Selesai bila**: keempat bagian ada dan setiap baris tabel ketertelusuran menyebut commit, skenario, atau ID.

## K10. Kontrak dan kepemilikan (ORCH)

- **Pemilik**: ORCH (`docs/m3/interfaces.md` bagian 11, `docs/m3/owners.tsv`).
- **Spesifikasi**:
  - Sebelum K5/K6/K8 mulai: baris owners.tsv untuk `crates/karat-cli/tests/stub_registry.rs` (S16), `flags.rs` dan
    hunk K6 di `controller.rs`/`dispatch.rs`/`lifecycle.rs`/`oracle/scripts/record_hook_order.py`/
    `tests/data/hook_order.oracle.txt` (S6 atau S12), serta lokasi controller Comment sempit (S12).
  - Setelah K5/K6 masuk HEAD: pindahkan baris "Direncanakan" di `interfaces.md` bagian 11 menjadi perubahan yang
    berlaku, dengan hash commit. Perubahan signature aditif yang dicatat:
    1. `ControllerRegistry::internal_with(doctype, uses, Arc<dyn DocController>)` dan accessor controller internal;
    2. `DocFlags::internal_use: Option<Use>`;
    3. field baru `CoreController` (`init`, `class_attrs`, `properties`, `fingerprints`) dan
       `controller::no_feed_on_delete(doctype)`;
    4. (M5, bukan M3) `DocFlags::ignore_save_passwords`.
- **Selesai bila**: `scripts/commit-own.sh --dry-run` menerima path setiap butir K untuk tahap pemiliknya; bagian 11
  tidak lagi memuat baris "Direncanakan" untuk butir yang sudah masuk.

## K11. Catatan untuk rencana M4 (bukan pekerjaan M3)

- **Gate 2 SPEC (penutupan M4, `SPEC.md:540`)**, syarat (4) E-15: E2E `user_limited` M4 dan difftest `desk/` nol
  5xx, termasuk 501 (`e2e/tests/helpers.ts:10` sudah mencatat respons ≥ 500), dan nol log `Karat M1:` dari
  `karat serve` selama run.
- **Pecah di batas M4**: S-BOOT-22 dan S-QUERY-03 (bagian M4 dihapus, bagian > M4 menjadi baris sendiri berjangkar).
  S-DOC-12 dan S-PERM-01 sudah berbentuk per DocType; bagian M4-nya wajib hilang.
- **Tanpa jangkar, masuk rencana M4**: S-WWW-02 dan S-WWW-04 (footer dan top bar `/login`), S-BOOT-26, ekor S-MISC-01
  (baris `Session Default` tanpa `ref_doctype`), dan S-HTTP-08 (dijadikan fail-closed bila `log_api_requests=1`,
  preseden S-HTTP-13).
- **Dinilai di rencana M4** (port, DEV, atau usul pengecualian bernama ke user di Gate 2): S-WWW-05/09/10, ditambah
  baris tanpa jangkar yang ditemukan saat menyusun tabel ADR 0003: bagian CORS/monitor/logger/replica S-HTTP-13,
  S-HTTP-19, `as_csv` S-HTTP-21, bagian setup wizard/Frappe Cloud/Pulse S-BOOT-22, S-META-09, S-QUERY-05, bagian (1)
  S-QUERY-08, dan bagian setup wizard S-AUTH-13.
- **S-DESK-01** (`delete_items` > 10) dihapus di M4: upstream hanya `frappe.enqueue(delete_bulk)`
  (`desk/reportview.py:812-814`), dikerjakan dengan runner M3-D4 (DEV-29).
- **CPU kuadratik jalur terautentikasi**: `_sanitize_content` saat simpan (Text Editor besar) dimitigasi seperti K7.
- **Pengecualian biaya bernama** S-DOC-13, S-DOC-15, S-DOC-20: laporan Gate 2 memuat tabel ADR 0003 dan meminta
  keputusan user.
- **Uji mesin kriteria promosi ADR 0004** dibuat bersama promosi pertama (File, M4). `DocFlags::ignore_save_passwords`
  wajib ada sebelum User dipromosikan (M5).

## Pertanyaan untuk user (tidak memblokir)

1. Apakah bug upstream `update_child_table` ingin dilaporkan secara bertanggung jawab ke tim keamanan Frappe (GitHub
   Security Advisory) atas nama Anda? Bug ini memindahkan baris child milik induk lain lewat `UPDATE ... WHERE name`,
   sehingga izin write dan imutabilitas `docstatus` induk asal terlewati. Melaporkannya adalah komunikasi eksternal,
   jadi hanya Anda yang bisa memutuskan.

## Catatan untuk user (keputusan menyusul, bukan pertanyaan baru)

Dua hal berikut tidak menambah pertanyaan. Keduanya pemberitahuan dari `catatan` sintesis panel, sama dengan
[decisions.md](decisions.md) bagian "Catatan keputusan 8 Desember 2026":

- E-15 (aturan registri stub melewati M4, ADR 0003 B+) dan E-14 akan berstatus "menunggu keputusan user" setelah
  ditulis S16 (K8), sama seperti errata lain. Orchestrator menerapkannya sebagai keputusan kerja M3 berdasarkan
  delegasi 8 Desember; persetujuan akhirnya tetap milik user.
- Pengecualian biaya bernama S-DOC-13, S-DOC-15, dan S-DOC-20 (ADR 0003) diajukan ke user di Gate 2 SPEC (penutupan
  M4): port, deviasi, atau tetap fail-closed sebagai pengecualian.

## Adendum orchestrator: penugasan gelombang 3 dan keputusan isu Gerbang 2 (8 Desember 2026)

Ditulis setelah [handoff-wave2.md](handoff-wave2.md) bagian 10. Semua butir di bawah adalah keputusan orchestrator atas
delegasi user ("yang M3 pilihkan yang terbaik") dan mengikat tahap gelombang 3. Baris kepemilikannya ada di
[owners.tsv](owners.tsv) blok "Gelombang 3".

### Penugasan

| Tahap | Butir | Catatan |
| --- | --- | --- |
| S6 lanjutan | K5 | Berjalan pertama di jalurnya; S12 mulai setelah K5 masuk HEAD |
| S11 | Rencana S11 + `DocFlags::internal_use` di `save_version` bila K6 sudah masuk | Bila belum, biarkan; S12 memasangnya |
| S12 | Rencana S12 + K6 + baris DEV-29 di `docs/deviations.md` (dicadangkan, belum ditulis) | Owners.tsv memberi S12 hunk K6 di file S6/S11/S1 |
| S13 | Rencana S13 + K7 | P1 Karat wajib 50/50 dengan pemanasan; keadaan dingin tidak lebih buruk dari oracle |
| S14 | Rencana S14 | Termasuk `set_local_name` baris child (`write/child/savedocs_rows`) |
| S17 (baru) | K1, K2, K3 bagian uji DB, K13 | Commit `-s S17`; port 18217, DB `karat_m3s17` |
| S18 (baru) | K12, K14 | Commit `-s S18`; port 18218, DB `karat_m3s18` |
| S15 | Rencana S15 + K3 bagian `move_row` + K4 | Setelah S13 (`move_row` memakai REST) |
| S16 | Rencana S16 + K8, K9, K10 final, K16 | Terakhir |

### K12. Urutan `os.listdir` di difftest (isu Gerbang 2 "urutan `os.listdir`")

- **Keputusan**: normalisasi di harness, bukan perubahan Karat dan bukan DEV. `AppFiles::list_dir` Karat sudah
  setara `os.listdir` pada filesystem tempat Karat membaca app; urutan `os.listdir` tidak dispesifikasikan Python dan
  bergantung pada filesystem. Oracle membaca lapisan image lewat overlayfs. Dugaan Gerbang 2: direktori yang mengalami
  copy-up (mis. `__pycache__` ditulis setelah container restart) berganti urutan baca. Akibatnya urutan oracle sendiri
  tidak stabil antar-restart, jadi merekam urutan oracle untuk ditiru Karat ditolak.
- **Langkah**:
  1. Buktikan dulu dugaan itu (hanya baca): `os.listdir` di container oracle untuk direktori terkait, isi lapisan atas
     (`docker diff`), dan urutan `read_dir` di `var/apps`. Bila dugaan salah dan urutan oracle ternyata stabil serta bisa
     diturunkan, laporkan sebelum memilih jalan lain.
  2. Tambah normalisasi sempit di `karat-difftest`: hanya untuk nilai yang urutannya berasal dari `os.listdir` (kunci
     `__templates`, urutan template di `script` halaman `print-format-builder`, dan tempat lain yang ditemukan), dalam
     bentuk opsi skenario eksplisit per path. Normalisasi tetap harus mendeteksi item hilang, item tambahan, dan isi
     berbeda (uji unit wajib).
  3. Catat kelas noise lingkungan ini di `docs/difftest.md`.
- **Selesai bila**: `read/getpage_variants` dan `read/meta/getdoctype_all_1` lulus oracle vs Karat, self-check `read/`
  tetap lulus, dan uji unit menunjukkan normalisasi gagal bila satu template hilang atau berubah.

### K13. Nilai list/dict sebagai nilai kolom (sisa S-DOC-07)

- **Keputusan**: di-port di M3; baris S-DOC-07 dihapus. Himpunan ID penerus U2 tertutup, jadi tidak ada ID baru.
- **Langkah**:
  - Teliti perilaku oracle untuk list dan dict di kolom induk, baris child, dan Single. Upstream meneruskan nilai ke
    escape MySQLdb: `db.rs:34`, `child.rs:537` (`db_param`), dan `single.rs:30`.
  - Tiru respons dan efek DB-nya persis, termasuk kelas error dan pesan.
  - Tulis skenario baru di `scenarios/write/validate/` lewat savedocs (REST tulis baru ada setelah S13) dan uji DB.
- **Bila tidak bisa di-port setia** (perilaku bergantung pada detail MySQLdb yang tidak bisa direproduksi): laporkan
  dengan opsi. Jangan membuat ID stub baru.

### K14. `tabSessions` di dbdiff penuh

- **Keputusan**: normalisasi di dbdiff penuh, setara masker skenario.
  - `sid` dipetakan ke placeholder konsisten per sisi, berurut sesuai urutan baris.
  - Di dalam `sessiondata`, timestamp dinormalisasi seperti `<TSn>` dan `session_ip` seperti `<CLIENT_IP>`.
  - Aturannya hanya berlaku untuk `tabSessions` dan tercatat di `scenarios/write/dbdiff.yaml` dan `docs/difftest.md`.
  - Kolom lain dan jumlah baris tetap dibandingkan.
- **Selesai bila**: uji unit menunjukkan sesi tambahan atau `user` berbeda tetap terdeteksi, dan dbdiff penuh tidak lagi
  gagal karena `tabSessions` saja.

### K15. Bacaan meta dingin di transaksi (isu Gerbang 2)

- **Keputusan**: tidak diubah di M3. Upstream berperilaku sama saat Redis kosong; oracle sendiri 43/50 pada P1 dingin.
- **Syarat** (diukur S13): Karat dalam keadaan dingin (`DIFFTEST_PARALLEL_WARMUP=0`) tidak lebih buruk dari oracle. Bila
  lebih buruk, S13 melapor dan orchestrator memutuskan pemindahan loader `karat-meta` ke koneksi lepas.

### K16. `interfaces.md` mengejar HEAD (isu Gerbang 2)

S16, bersama K10 final, mencatat fungsi lintas tahap yang sudah ada di HEAD:

- `shadow::path_for_action`;
- `dispatch::set_tracer`;
- `db::db_update_filtered`;
- `defaults::new_child_template`;
- tambahan `child.rs` (handoff-wave2 bagian 6);
- `karat_auth::user::get_user_info_detached`;
- antarmuka gelombang 3.

Bagian S-DOC-04 "Link ke DocType virtual" dipindah ke S-DOC-16 oleh S16 (K8).

### Adendum orchestrator 2: data seed oracle hidup (9 Desember 2026)

Saat gelombang 3 terputus batas pemakaian, oracle hidup memuat perubahan pada **seed**: KT Owned `kto-admin-4` berjudul
`e2e-179672916712253292-share-owned` dan KT Types `ktt-shared-1` berjudul `e2e-179672916712253292-share-types`
(modified 2026-12-08 18:30). Penyebabnya, salah satu tahap menjalankan langkah PUT skenario `isolation: reset`
`write/perm/share_write` terhadap oracle tanpa pemulihan. Tabel `tabSeries` juga berisi beberapa counter `E2E…`.

- Sampai Gerbang 3 memulihkan oracle (lewat `scripts/ci.sh full`), kegagalan `read/perm/if_owner`,
  `read/reportview/compress_types`, dan `read/order/sort_meta` terhadap oracle hidup adalah noise data, bukan regresi.
  Jangan mengubah skenario atau kode karena kegagalan itu.
- **Larangan yang ditegaskan:**
  - Jangan menjalankan skenario `isolation: reset`, atau langkah mana pun yang mengubah dokumen seed (nama di
    CLAUDE.md/fixture), terhadap oracle hidup tanpa pemulihan.
  - Data `e2e-`/`research-` hanya boleh berupa dokumen **baru** milik tahapmu. Tidak boleh berupa judul baru pada
    dokumen seed.
  - Uji skenario semacam itu hanya terhadap Karat-mu dengan DB pristine pribadi (handoff-wave2 bagian 3 "Catatan pakai").

## Adendum orchestrator 3: keputusan isu Gerbang 3 dan penugasan gelombang 4 (10 Desember 2026)

Ditulis setelah [handoff-wave3.md](handoff-wave3.md) bagian 9 dan 10. Semua butir di bawah adalah keputusan
orchestrator atas delegasi user 8 Desember 2026, berlaku final untuk M3.

### K17. dbdiff penuh dan skenario di atas gerbang (S15)

- **Keputusan**: opsi (a) handoff-wave3 bagian 9. Dalam run ber-`--milestone`, dbdiff penuh diambil tepat setelah
  kelompok skenario bergerbang selesai (`gating_first` sudah mengurutkannya). Skenario di atas gerbang berjalan
  sesudahnya. Langkah `dbdiff` milik skenario itu tetap dijalankan dan dilaporkan sebagai di luar gerbang.
- Tanpa `--milestone` (semua skenario bergerbang), perilaku tetap: dbdiff penuh setelah semua skenario.
- Laporan runner menyebut titik pengambilan dbdiff penuh dan jumlah skenario sesudahnya.
- Uji unit membuktikan dua hal: skenario di atas gerbang tidak memengaruhi dbdiff penuh, dan selisih skenario
  bergerbang tetap terdeteksi.

### K18. Kesetaraan konkurensi untuk difftest (S15)

- **Keputusan**: `karat serve` membaca env `KARAT_DB_MAX_CONNECTIONS`. Bila tidak di-set, bawaannya tetap
  `karat_db::DEFAULT_MAX_CONNECTIONS` = 16; nilai tidak valid ditolak dengan error bertipe saat start.
- Harness difftest (`scripts/difftest.sh` dan tahap difftest `scripts/ci.sh`) menjalankan Karat dengan nilai yang
  sama dengan jumlah request serentak oracle. Nilainya `workers × threads` gunicorn oracle, saat ini 2 × 4 = 8, dibaca
  dari proses gunicorn container bila bisa, bila tidak dari konstanta terdokumentasi.
- Ini setelan deployment yang disetarakan, bukan deviasi perilaku, sehingga tidak ada baris DEV. Dicatat di
  `docs/difftest.md` dan tabel perintah `CLAUDE.md`.
- P2/P3 tetap tanpa gerbang. Angkanya dibandingkan dengan oracle di laporan.
- **Syarat**: suite penuh (read/, desk/, auth/, write/) dan P1–P4 lulus dengan pool 8. Bila ada `acquire timeout`
  atau kebuntuan pool, kemungkinan karena satu request memegang lebih dari satu koneksi pool sekaligus. Itu bug: telusuri
  dan perbaiki, atau laporkan dengan path:fungsi bila di luar path S15.

### K19. Penutupan K15 (meta dingin) (S15, diverifikasi Gerbang 4)

- S15 mengukur P1 dingin (`DIFFTEST_PARALLEL_WARMUP=0`) terhadap Karat-nya sendiri dengan pool 8, minimal 3 run.
  Pembanding: oracle 43/50 (Gerbang 2). Gerbang 4 mengukur kedua sisi di jendela yang sama, masing-masing minimal 3 run.
- Bila Karat tidak lebih buruk dari oracle (rata-rata sukses Karat ≥ rata-rata oracle − 3), K15 ditutup tanpa
  perubahan.
- Bila lebih buruk, S15 merekam statement sebelum `getseries` pada keadaan dingin (perekam `Tx`). Rekaman itu
  dibandingkan dengan jalur upstream (`frappe.get_meta` saat cache kosong di dalam transaksi request).
  - Bila Karat membaca tabel atau baris yang tidak dibaca upstream sebelum `getseries`, itu pelanggaran M3-D5:
    perbaiki.
  - Bila bacaannya setara, K15 ditutup tanpa perubahan dan angkanya dicatat di `docs/m3/report.md`.
  - Loader meta lewat koneksi lepas **tidak** dipakai di M3, karena hasilnya akan lebih baik dari upstream dan
    menjadi deviasi tanpa alasan keamanan.

### K20. Celah jalur error per pintu masuk (S19, baru)

- Pemilik skenario: `scenarios/write/errors/` (subdirektori baru, acceptance butir 2). Nama file
  `<jalur>_<pintu>.yaml`.
- Target: semua sel "Celah" di tabel handoff-wave3 bagian 9:
  - Link tidak valid: lewat `frappe.client` insert/save/set_value, ditambah user terbatas di pintu mana pun.
  - Duplikat: lewat REST v2, ditambah user terbatas.
  - Konflik `modified`: lewat REST v2 PATCH basi, ditambah user terbatas lewat v1, v2, dan `frappe.client`.
  - `docstatus` ilegal: lewat v2 dan `frappe.client` oleh user terbatas.
- Setiap skenario `isolation: shared` dan hanya membuat dokumen baru `e2e-${uniq}-…`. Tidak memakai DocType yang
  menaikkan counter bawaan (pakai `name` eksplisit, hash, atau prompt), tidak menyentuh seed, dan lulus self-check
  oracle hidup tanpa pemulihan.
- Bila Karat gagal, S19 memperbaiki kodenya (crate `karat-desk`, `karat-doc`, `karat-perm`, `karat-http`) mengikuti
  upstream.

### K21. Anotasi `listdir_order` sisa (S15)

`scenarios/read/getpage_desktop.yaml` dan `scenarios/desk/after_desk_load.yaml` mendapat anotasi `listdir_order`
(pola K12) untuk halaman desktop dari `os.listdir`. Hanya anotasi; isi pembanding tidak dilonggarkan.

### K22. Review adversarial M3 dan perbaikan (S20, S21)

- Kode M3 (`git diff 5cca9ae HEAD -- crates/`) direview lewat beberapa lensa: lifecycle/validasi/penamaan;
  hapus/backlinks/Version/format; handler tulis; keamanan izin tulis; transaksi/konkurensi/pemetaan error; aturan
  repo; mutu skenario. Setiap temuan diverifikasi skeptis terhadap upstream/oracle.
- Temuan yang terkonfirmasi dan masuk lingkup M3 diperbaiki:
  - **S20**: `karat-doc`, `karat-perm`, `karat-meta`, `karat-core`; termasuk rapikan `ops.rs:check_if_latest`.
  - **S21**: `karat-desk`, `karat-http`, `karat-auth`, `karat-db`, `karat-jobs`, `karat-cli/src`.
- Perbaikan yang teramati dari luar dimulai dari skenario difftest baru: file baru `review_*.yaml` di subdirektori
  `scenarios/write/` yang relevan.
- Temuan di luar lingkup M3 atau di atas 3× perkiraan dicatat untuk laporan, tidak diperbaiki.
- Temuan dokumen ditangani Gerbang 4.

### K23. Penutupan (Gerbang 4 = S16 penutupan)

- S16 tahap dokumen (berjalan di gelombang 4): K8, K10/K16, dan dokumen basi handoff-wave3 bagian 10.
  - Dokumen basi: `validation.md`, `lifecycle.md`, `upstream-map.md`, `interfaces.md:379/413`.
  - Draf `CHANGELOG.md` M3.
  - Status `CLAUDE.md` "M3 sedang ditutup".
  - Pindahkan komentar `STUB S-DOC-04` di `links.rs` dan `S-AUTH-09` di `login.rs` sesuai K8.
- Gerbang 4 menjalankan sisanya sebagai satu-satunya agen:
  - `KARAT_MILESTONE=M3` di `scripts/ci.sh`;
  - `KARAT_STUB_GATE`;
  - `scripts/ci.sh full` gerbang M3 untuk HEAD akhir;
  - suite `write/` berpemulihan dua kali;
  - P1–P4 dan K19 kedua sisi;
  - roundtrip terhadap `karat_difftest`;
  - `docs/m3/report.md` (K9);
  - status akhir `CLAUDE.md`;
  - pemulihan seed oracle;
  - pembersihan, termasuk `DROP USER` `karat_m3*` yang dibuat `karat-env.sh`. Bila ditolak, laporkan.

### K24. Larangan gelombang 4 (mengikat)

- Hanya Gerbang 4 yang boleh menjalankan uji berpemulihan (`scripts/ci.sh full`, `DIFFTEST_RESTORE=all`,
  `scripts/e2e-karat.sh`), skenario `isolation: reset` terhadap oracle, dan uji paralel terhadap oracle.
- Tahap lain hanya memakai Karat pribadinya. Oracle hanya untuk baca dan dokumen baru `e2e-`/`research-`
  (Adendum 2).
- Agen review hanya membaca kode, menjalankan uji unit, dan memeriksa oracle lewat bench console yang di-rollback atau
  dokumen `research-` baru.

## Adendum orchestrator 4: ulang lensa review L1 (10 Desember 2026)

### K25. Hasil kosong L1 tidak dihitung sebagai review bersih

- Di gelombang 4, lensa K22 L1 (lifecycle, validasi, penamaan) mengembalikan 0 temuan setelah 161 pemanggilan alat.
  Agennya tidak mencatat apa yang diperiksa, jadi hasil itu tidak bisa dibedakan dari agen yang kehabisan konteks.
- Bukti bahwa wilayah L1 tidak bersih: Gerbang 4 menemukan divergensi `load_from_db` (`0e4b029`) lewat CI, bukan lewat
  review.
- Keputusan: L1 diulang di gelombang 5 dalam lima sub-lensa sempit, yang masing-masing wajib mengembalikan daftar yang
  diperiksa:
  - L1a: lifecycle dan transisi `docstatus`;
  - L1b: validasi;
  - L1c: penamaan;
  - L1d: default, koersi, dan serialisasi;
  - L1e: child table dan SQL tulis.
- Setiap sub-lensa diverifikasi skeptis.

### K26. Perbaikan dan penutupan gelombang 5

- S22 adalah satu-satunya agen penulis di fase perbaikan. Ia memperbaiki temuan L1 yang terkonfirmasi dengan alur yang
  sama dengan K22: skenario atau uji gagal dulu, perbaikan setia upstream, satu commit per temuan.
- Temuan di luar lingkup M3 atau di atas 3× perkiraan dicatat, tidak diperbaiki.
- Gerbang 5 adalah satu-satunya agen yang boleh menjalankan uji berpemulihan dan uji paralel terhadap oracle (aturan
  K24 berlaku untuk tahap lain). Tugasnya:
  - integrasi;
  - `make check`, `cargo deny check`, gerbang registri stub;
  - `scripts/ci.sh full` gerbang M3 untuk HEAD kode dan HEAD akhir;
  - suite `write/` berpemulihan dua kali bila kode berubah;
  - pemutakhiran `docs/m3/report.md` bagian 7 (baris L1 diganti hasil gelombang 5), `CHANGELOG.md` dan status
    `CLAUDE.md` (commit dan baris `history.tsv` terbaru);
  - pemulihan seed oracle dan pembersihan.

### K27. Status M3

- Status "M3 selesai" (`9f4ee45`, report `a18a5ea`) tetap berlaku: tujuh butir acceptance lulus di CI.
- Bila Gerbang 5 menemukan butir acceptance yang gagal, status `CLAUDE.md` diturunkan menjadi "sedang ditutup" sampai
  lulus lagi.

## Adendum orchestrator 5: putaran 3 review L1 dan normalizer nama hash (11 Desember 2026)

### K28. Sisa cakupan review L1 diperiksa sebelum M4

- Pertanyaan `docs/m3/report.md` bagian 12 butir 7 diputuskan orchestrator atas delegasi user 8 Desember: opsi
  pertama, putaran ketiga sebelum M4.
- Alasan: putaran 1 dan 2 gelombang 5 sama-sama menemukan cacat nyata (13 lalu 11), jadi review L1 belum konvergen.
  Sisa daftar periksa 35 butir: L1a 8, L1b 7, L1c 7, L1d 7, L1e 6.
- Putaran 3 dibatasi pada butir sisa per sub-lensa, dengan daftar `checked`/`unchecked` wajib dan verifikasi skeptis
  seperti K25. Butir yang ternyata di luar jalur tulis M3 atau sudah diperiksa sub-lensa lain dicatat beserta alasan dan
  rujukannya, tidak dilewati diam-diam.
- Putaran 4 per sub-lensa hanya dijalankan bila putaran 3 menghasilkan temuan terkonfirmasi dan masih ada butir yang
  belum diperiksa.

### K29. Nondeterminisme normalizer nama hash diperbaiki sebelum M4

- Temuan integrasi Gerbang 5 G5-INT-2 (report bagian 11) ikut menggagalkan 2 dari 5 run CI Gerbang 5 (`c6a2beb`,
  `8e7d349`). CI yang gagal acak melemahkan definition of done (CI hijau untuk HEAD) selama M4, jadi perbaikannya tidak
  ditunda ke pemilik harness M4.
- S23 mengubah `crates/karat-difftest` mengikuti usul report bagian 11: token 10 karakter base32hex tanpa huruf atau
  tanpa angka dikenali sebagai hash hanya dengan bukti struktur, bukan sekadar beda di posisi yang sama.
- Uji wajib:
  - kegagalan `c6a2beb` (`desk/savedocs_errors`) dan `8e7d349` (`write/validate/mandatory`) direproduksi sebagai uji
    regresi;
  - angka 10 digit asli (epoch, `_version_number`) dan kata biasa 10 huruf `a-v` tetap dibandingkan literal;
  - beda nyata di posisi nama hash tetap terdeteksi, dan pemetaan `<Hn>` antarlangkah tetap konsisten.
- S23 berjalan paralel dengan review putaran 3. Review hanya membaca; S23 hanya menulis `crates/karat-difftest` dan
  bagian normalisasi `docs/difftest.md`, dan tidak menjalankan uji berpemulihan.

### K30. Perbaikan putaran 3

- S24 satu-satunya agen penulis setelah S23 selesai, dengan alur K26.
- Pelajaran pelanggaran S22 (report bagian 7): skenario baru yang dijalankan terhadap oracle hidup tanpa pemulihan
  hanya boleh menyisipkan DocType yang penamaannya tidak menyentuh `tabSeries` atau sequence (hash, Prompt, `field:`,
  UUID). DocType ber-`format:` dengan `#`, `naming_series:`, atau autoincrement hanya boleh di skenario
  `isolation: reset`, yang diverifikasi Gerbang 6.

### K31. Gerbang 6

- Tugasnya sama dengan K26, dengan tambahan:
  - `scripts/ci.sh full` gerbang M3 untuk HEAD final dijalankan tiga kali berturut-turut tanpa perubahan, dan ketiganya
    wajib lulus. Kegagalan karena harness diperbaiki setia tanpa melonggarkan perbandingan, lalu ketiga run diulang.
  - `docs/m3/report.md`:
    - bagian 7: putaran 3 dan S23;
    - bagian 10: baris CI `d0b2e03` dan run baru;
    - bagian 11: G5-INT-2 ditutup bila tiga run lulus;
    - bagian 12: butir 7 ditandai diputuskan (K28).
  - `CLAUDE.md`: "sisa cakupan review L1" dihapus dari daftar yang menunggu user.
  - Pembersihan mencakup user MariaDB lama milestone sebelumnya (`karat_m2*`, `karat_r*`, `karat_s*`, `karat_fx`) yang
    tidak punya database bernama sama.
- Status "M3 selesai" tetap kecuali ada butir acceptance yang gagal (K27).

## Adendum orchestrator 6: hasil Gerbang 6 dan sisa review L1 (11 Desember 2026)

### Hasil K31

- Tiga run `scripts/ci.sh full` gerbang M3 untuk HEAD akhir gelombang 6 `774ece3`, tree bersih, berturut-turut tanpa
  perubahan: `20261211T012120Z`, `20261211T014313Z`, `20261211T020147Z`. Ketiganya **LULUS** ("ci: LULUS untuk
  774ece3"), dicek orchestrator di `target/ci/history.tsv`: 15 baris tahap per run, semuanya `ok`.
- Tidak ada run gagal sepanjang gelombang 6 (empat run: `7844168` dan tiga run `774ece3`). Syarat penutupan G5-INT-2
  (report bagian 11) terpenuhi.
- Keadaan sesudah Gerbang 6, dicek orchestrator:
  - counter oracle `''` 12, `KT-` 2, `KTS-` 7, `KT-SER-2026-` 3;
  - seed `kto-admin-4` dan `ktt-shared-1` utuh, ping 200;
  - database `karat%` tinggal `karat_citest`, `karat_dev`, `karat_difftest`, `karat_pristine`;
  - user MariaDB `karat%` tinggal `karat_citest`, `karat_dev`, `karat_difftest`;
  - tidak ada `var/sites-karat_m3*`, kunci Redis `karat_m3*`, atau proses `karat serve` yang tersisa.

### K32. Sisa cakupan review L1 setelah putaran 4

- Pertanyaan `docs/m3/report.md` bagian 12 butir 9 diputuskan orchestrator atas delegasi user 8 Desember. Putaran
  kelima tidak dijalankan sebagai gelombang tersendiri sebelum M4. Ke-22 butir sisa (L1a 5, L1b 4, L1c 5, L1d 4, L1e 4;
  report bagian 7) dibawa ke rencana M4 dan dipilah butir demi butir.
- Alasan:
  - Acceptance M3 lulus, dan CI stabil tiga kali berturut-turut (K31).
  - Putaran 1–4 menemukan 13, 11, 11, lalu 13 cacat nyata. Hampir semuanya ada di kelas masukan klien yang tidak
    dikirim Desk: key bernama method `Document`, literal NaN atau Infinity, kedalaman rekursi, batas integer, lebar
    format CPython, dan ukuran paket MariaDB. Daftar `unchecked` tiap putaran lahir dari perbaikan putaran sebelumnya,
    sehingga jumlah temuan per putaran tidak akan turun ke nol. Aturan berhenti yang menunggu putaran tanpa temuan
    tidak akan pernah terpenuhi.
  - Sebagian besar dari 22 butir terhalang batas lingkungan review baca-saja, bukan oleh kurangnya putaran: perlu
    fixture v4 (Document Naming Rule uji, DocType induk dengan field Time, DocType Attach), perlu Single di oracle
    berpemulihan, atau perlu beban yang mengganggu host bersama. Fixture dan jendela pemulihan itu disiapkan di M4.
  - SPEC menyediakan M7 (hardening, berkelanjutan) sebagai tempat ekor kesetiaan perilaku seperti ini. Gate 2 adalah
    titik user menimbang biaya, jadi menunda Gate 2 untuk ekor yang tidak berujung tidak sesuai kepentingan user.
- Aturan pemilahan, wajib dipakai rencana M4:
  - **Masuk M4**: butir yang menyentuh jalur M4 (Desk form dan list, upload File, realtime, Link search), butir yang
    butuh fixture v4, dan butir yang hanya bisa dibuktikan dengan oracle berpemulihan. Termasuk juga skenario
    end-to-end untuk temuan yang baru punya uji unit (L1c-31, L1c-41, L1c-43, L1c-44, L1d-42; dari gelombang 5
    L1a-21, L1b-03, L1b-04, L1d-21, L1e-02) dan perbaikan harness yang mem-parse body respons dengan batas rekursi
    serde_json 128.
  - **Masuk jalur hardening M7**: butir kelas masukan eksotis (batas CPython atau MariaDB, rentang memori GiB) yang
    jawabannya sekarang sudah fail-closed (D-4) atau sudah tercatat sebagai deviasi.
  - Tidak ada butir yang dibuang diam-diam. Tiap butir dicatat dengan tujuan dan alasannya di dokumen rencana M4.
- Data konvergensi (13/11/11/13, tingkat keparahan, biaya token per gelombang) dimasukkan ke laporan Gate 2 sebagai
  masukan biaya dan kualitas. User yang memutuskan di Gate 2 apakah jalur kesetiaan perilaku perlu anggaran tersendiri.
