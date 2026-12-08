# ADR 0004: Strategi port controller Python

Status: **diterima (opsi D, varian D+)**. Diputuskan 8 Desember 2026 atas delegasi user ("yang M3 pilihkan yang
terbaik"): panel juri independen (lensa kesetaraan dan lensa biaya) sama-sama memilih D, lalu sintesis menambah
pengaman D+ yang aditif (bagian "Varian D+"; `docs/m3/decisions.md` bagian "Catatan keputusan 8 Desember 2026").
Sebelumnya diterima sementara (8 Desember 2026, orchestrator sebagai default atas arahan "lanjutkan development";
`docs/m3/plan.md` U3). Draft 8 Desember 2026. Asal: Gate 1 keputusan 4 (`docs/gate1.md` bagian 10 dan 12: "Draft ADR
ditulis sebelum M3 dimulai") dan laporan M2 pertanyaan 2.

## Konteks

SPEC mengunci tiga hal yang membatasi pilihan:

- **D2**: kompatibilitas adalah skema DB, HTTP API, dan kontrak Desk, bukan source Python.
- **D7**: "Controller adalah trait Rust, di-compile ke binary, tanpa embed Python di core".
- **D9**: Server Script tidak dieksekusi sampai Q1 diputuskan.

Bagian "Controller inti yang di-port" menjadwalkan port per milestone, "hanya untuk DocType yang dibutuhkan":

- M4: File;
- M5: User, Role, Has Role, Custom DocPerm, User Permission, DocShare, Custom Field, Property Setter, Customize Form,
  Comment, ToDo, Tag, Error Log, Scheduled Job Type;
- M6: DocType, Module Def, Workflow dan turunannya, Report, Print Format, Email Queue, Email Account, Patch Log.

Keadaan Karat sekarang (stub S-DOC-01):

- `crates/karat-doc/src/controller.rs:is_plain` menerima tiga jenis DocType:
  - modul `Karat Fixtures` (semua controller-nya `pass`);
  - DocType kustom non-tree;
  - `Version` dan `Activity Log`, hanya untuk insert internal.
- Selain itu `getdoc` dan `savedocs` dijawab D-4.
- `save.rs` berasumsi controller kosong dan tidak punya dispatcher hook.
- Gate 1 mencatat ini sebagai "batas terbesar kegunaan Desk" dan meminta strategi berisi urutan per DocType dan
  kriteria "cukup".

Upstream menjalankan logika DocType lewat beberapa jalur. Semuanya terlihat dari luar (DB, respons, efek samping):

1. **Event lifecycle** lewat `Document.run_method` (`model/document.py` 1562–1583) dan `Document.hook` (1937–1985):
   method controller, lalu `doc_events[doctype][event]`, lalu `doc_events["*"][event]`. Setelah itu
   `run_notifications`, `run_webhooks`, `run_server_script_for_doc_event`, dan `run_automations`. Nilai kembali
   dikomposisi (`dict` di-`update`, lainnya menimpa), dan commit di dalam hook menjadi no-op
   (`_disable_transaction_control`). Urutannya terverifikasi ke oracle untuk insert, update, submit, cancel, dan
   delete (`docs/m3/gaps.md` V1).
2. **Override method dasar**: `db_insert`, `db_update`, `load_from_db`, `insert`, `delete`, `as_dict`.
3. **Method whitelisted di kelas**, dipanggil lewat `run_doc_method`/`execute_doc_method`.
4. **Fungsi modul**: `has_permission`, `get_permission_query_conditions` (sudah ditangani M2-D16 dan S-PERM-01),
   `on_doctype_update`.
5. **Kelas dasar** selain `Document`: `WebsiteGenerator`, `DeskViews`, `CommunicationEmailMixin`, dan `NestedSet`
   untuk tree.

### Data

Statistik controller frappe v16.63.1, dipindai `ast` dengan Python 3.14 di container oracle tanpa import modul
(`docs/m3/suite.md` 2.7.1). Method yang isinya hanya `pass` atau docstring tidak dihitung. `docs/gate1.md` memakai
metode lain (164 dari 335); selisihnya kecil.

| Ukuran | Nilai |
| --- | --- |
| DocType inti frappe | 333 (child 121, single 34, virtual 14) |
| Dengan ≥ 1 method hook lifecycle tidak kosong | 162 (child 9, single 20, virtual 12) |
| Tanpa method hook sama sekali | 171: child 112, single 14, virtual 2, biasa 45 |
| Kelas dasar selain `Document` | `WebsiteGenerator` 5, `DeskViews` 2, `CommunicationEmailMixin` 1 |

| Hook | Jumlah DocType | Hook | Jumlah DocType |
| --- | --- | --- | --- |
| `validate` | 112 | `before_rename` | 15 |
| `on_update` | 82 | `before_save` | 13 |
| `on_trash` | 64 | `onload` | 12 |
| `autoname` | 27 | `load_from_db` (virtual) | 12 |
| `before_insert` | 25 | `after_rename` | 11 |
| `after_insert` | 20 | `db_insert`/`db_update` (override) | 9/8 |

Jalur tulis M3 pada fixture hanya menyentuh empat controller inti (`docs/m3/suite.md` 2.7.2, `docs/m3/lifecycle.md`
2.10 dan 2.16, `docs/m3/gaps.md` V1):

| DocType | Jalur M3 | Logika controller yang benar-benar berjalan |
| --- | --- | --- |
| Version | `save_version` (update, submit, cancel, amend) | Insert penuh dengan `ignore_permissions`. Kelas hanya punya `onload` dan helper diff (`core/doctype/version/version.py`) |
| Deleted Document | Hapus (`add_to_deleted_document`) | Tanpa method hook. Hanya `db_insert()`; nama hash dibuat di dalam `db_insert` |
| Comment | Feed `Deleted` saat hapus | `validate` (`comment.py` 69–74: `comment_email`, `sanitize_html(content)` untuk `content` NULL). `after_insert` keluar dini karena tanpa `reference_name`/`content`, `notify_change` keluar karena `Deleted` tidak di `key_map`, dan `on_update` keluar karena `comment_type != "Comment"` |
| Activity Log | Login/logout (M2) | `before_insert`/`validate`, sudah di-port `karat-doc/src/activity_log.rs` (M2-D17) |

DocType inti lain yang tersentuh M3 hanya disentuh lewat SQL langsung di job `delete_dynamic_links` (ToDo, DocShare,
View Log, Document Follow, Notification Log, Submission Queue, Email Unsubscribe, Communication, Communication Link),
tanpa controller. Handler `doc_events["*"]` bawaan frappe untuk DocType fixture hanya menjalankan SELECT konfigurasi
tanpa tulisan (`docs/m3/lifecycle.md` 2.2). Karat menggantinya dengan pagar fail-closed `guard.rs:GUARD_SQL` (S-DOC-08).

Pengamatan:

- **M3 butuh mesinnya, bukan port controller inti yang berarti.** Yang dibutuhkan adalah dispatcher dan registri yang
  mengganti asumsi "controller kosong", ditambah tiga pemakaian internal yang sempit.
- **"Tanpa method hook" tidak berarti aman ditulis.** Dari 45 DocType biasa tanpa hook, sebagian tetap punya fungsi
  modul `has_permission`, `doc_events` khusus, autoname dari JSON (Prompt untuk Tag), atau method whitelisted
  (`docs/m3/suite.md` 5.15).
- **Ukuran per DocType sangat timpang.** User punya 11 hook dan override `db_insert`; File punya 7 hook plus
  penyimpanan berkas. Port controller harus mengikuti kebutuhan acceptance tiap milestone, bukan jumlah.

## Opsi

1. **A. Port semua controller inti sekaligus di M3.** Ratusan hook, sebagian besar (User, File, DocType, Workspace)
   tidak dibutuhkan acceptance M3. Bertentangan dengan jadwal SPEC "Controller inti yang di-port" dan dengan aturan
   "jangan mengerjakan milestone berikutnya". Perkiraan beberapa H tambahan, dan rentang atas M3 lewat 3×.
2. **B. Jalankan controller Python asli** (PyO3, RustPython, atau proses sidecar Python). Melanggar D2/D7, acceptance M6
   "mesin tanpa Python dan Node", dan menyeret Server Script (D9/Q1). Butuh ADR yang membuka D7.
3. **C. Anggap controller inti no-op.** Murah, tetapi menghasilkan selisih DB dan respons diam-diam untuk setiap
   DocType ber-hook. Melanggar kebijakan fail-closed D-4 (`docs/m1/decisions.md`).
4. **D. Registri controller Rust, port per kebutuhan milestone, fail-closed per event berdasarkan manifest yang
   dibangkitkan, dan promosi status hanya eksplisit lewat skenario** (rekomendasi).
5. **E. Seperti D, tetapi DocType inti tanpa method hook otomatis berstatus `Plain`.** Membuka permukaan tulis yang
   belum diuji (pengamatan kedua). Hanya dipakai sebagai daftar kandidat promosi, bukan sebagai default. E terbukti
   salah: di manifest, Deleted Document dan Data Import Log punya `hooks: []`, tetapi kelasnya memasang
   `no_feed_on_delete = True` (`core/doctype/deleted_document/deleted_document.py:29`,
   `core/doctype/data_import_log/data_import_log.py:26`). Atribut kelas itu dibaca `model/delete_doc.py:600`
   (`insert_feed`), jadi `Plain` otomatis akan menambah Comment `Deleted` yang tidak ditulis oracle, dan dbdiff tidak
   kosong. Manifest lama tidak mencatat atribut kelas sama sekali.

## Keputusan

Opsi D, varian D+ (bagian "Varian D+" di bawah; pengamannya aditif terhadap butir 1–9).

1. **Letak dan bentuk.** Trait dan registri ada di `karat-doc`.
   - `karat-doc` bergantung pada `karat-sdk` (manifest hooks D-12; `crates/karat-doc/Cargo.toml:21`), jadi trait yang
     memakai `DocState` tidak bisa ditaruh di `karat-sdk` tanpa siklus.
   - App Rust (M6) bergantung pada `karat-doc`. Koreksi (8 Des 2026): `karat-sdk` **tidak bisa** me-re-export trait
     itu selama `karat-doc` bergantung pada `karat-sdk` (siklus yang sama). Bentuk ekspor untuk app Rust diputuskan
     di M6 (FR-SDK-1).
   - Registri dibangun komposisi `karat serve` di `karat-cli`, seperti `PermBridge` dan `AuthEvents` (M2-D7).

   ```rust
   // karat-doc/src/controller.rs
   pub enum Event { BeforeInsert, BeforeNaming, Autoname, BeforeValidate, Validate, BeforeSave, BeforeSubmit,
       BeforeCancel, BeforeUpdateAfterSubmit, AfterInsert, OnUpdate, OnSubmit, OnCancel, OnUpdateAfterSubmit,
       OnChange, OnTrash, AfterDelete, BeforeDiscard, OnDiscard, BeforeChange, BeforeRename, AfterRename, Onload }
   pub trait DocController: Send + Sync + 'static {
       fn events(&self) -> &'static [Event];                       // event yang diimplementasikan
       fn run<'a>(&'a self, ctx: &'a mut Ctx, st: &'a mut DocState, ev: Event)
           -> BoxFuture<'a, FrappeResult<Option<Json>>>;
       fn storage(&self) -> Option<&dyn DocStorage> { None }       // override db_insert/load_from_db (M6)
       fn methods(&self) -> &'static [(&'static str, DocMethod)] { &[] } // whitelisted (M5/M6)
   }
   pub enum Status { Plain, Ported(Arc<dyn DocController>), Internal(&'static [Use]), Unported }
   ```

   Handler `doc_events` (path bertitik dari manifest D-12) didaftarkan di `karat-doc/src/doc_events.rs` sebagai fungsi
   Rust. `DocStorage` dan `methods` hanya titik perluasan; implementasinya bukan bagian M3.
2. **Status per DocType.**
   - `Plain`: modul `Karat Fixtures` (semua controller `pass`, dicek di `oracle/apps/karat_fixtures`), DocType kustom
     non-tree, dan DocType yang dipromosikan eksplisit.
   - `Ported`: punya implementasi `DocController`.
   - `Internal(&[Use])`: hanya untuk pemakaian internal tertentu, mis. Version untuk `save_version`.
   - `Unported`: selebihnya.

   Status berasal dari kode (registri), bukan dari heuristik saat runtime.
3. **Manifest controller inti yang dibangkitkan**: `crates/karat-doc/data/core_controllers.v16.63.1.json`. Per DocType
   isinya:
   - nama hook lifecycle yang badannya tidak kosong;
   - override method dasar;
   - kelas dasar;
   - method whitelisted di kelas;
   - fungsi modul (`has_permission`, `get_permission_query_conditions`, `on_doctype_update`).

   Dibangkitkan skrip `ast` dengan Python container oracle (Python host 3.10 tidak bisa mem-parse f-string PEP 701
   upstream). Uji `karat-doc/tests/core_controllers.rs` (`registri_bawaan_hanya_mengklaim_event_manifest`) memastikan
   DocType `Internal` bawaan ada di manifest dan setiap `Ported` hanya mengklaim event yang ada di manifest; event
   tidak diperiksa untuk `Internal` (`tests/core_controllers.rs:56-58` hanya `m.get(dt).is_some()`, pemeriksaan event
   di `:59-69` hanya untuk `ported_events()`).

   Koreksi (8 Des 2026): uji itu **tidak** membandingkan manifest dengan dump baru saat naik tag;
   `manifest_valid_dan_sesuai_tag` (`tests/core_controllers.rs:9-23`) hanya mencocokkan string tag dan ukuran kasar.
   Logika upstream yang berubah di tag baru tidak terdeteksi. Pembandingnya adalah kunci `fingerprints` (varian D+
   butir 2): uji mem-pin sidik jari fungsi yang di-port, sehingga perubahan badan fungsi upstream menggagalkan uji.
4. **Dispatcher `run_method(ctx, st, ev)`**, urutan upstream:
   1. `shadow::reach` (key klien yang menutupi method);
   2. status registri;
   3. controller;
   4. `doc_events[doctype][ev]`;
   5. `doc_events["*"][ev]`;
   6. `run_notifications`, webhook, Server Script, dan automations, yang tetap di bawah pagar S-DOC-08.

   Nilai kembali dikomposisi seperti `add_to_return_value`. API controller Rust tidak mengekspos commit (padanan
   `_disable_transaction_control`). Hook tidak boleh punya efek di luar transaksi; realtime, job, dan invalidasi lewat
   antrean after-commit (M3-D4). Error hook diteruskan, dan transaksi request di-rollback.
5. **Fail-closed per event untuk `Unported`.**
   - D-4 bila manifest mencatat hook tidak kosong untuk event yang akan dijalankan, atau DocType itu punya override
     penyimpanan.
   - Di M3, jalur `Save`/`Submit`/`Cancel`/`Delete` DocType `Unported` tetap D-4 apa pun isi manifest. Tujuannya tidak
     membuka permukaan tulis yang belum diuji.
   - Jalur `Load` (`getdoc`) DocType `Unported` tetap seperti M2 sampai dipromosikan.
   - Pesan D-4: `Karat M1: controller <DocType>.<event>` (501 `NotImplementedError`), stub S-DOC-12.
6. **Handler `doc_events["*"]` frappe** didaftarkan sebagai tabel "no-op bersyarat". Setiap baris menyebut
   `path:baris` upstream dan syarat yang membuatnya no-op untuk DocType yang disimpan. Contoh dari riset:
   - `attachment_queue.unlink_deleted_document` keluar bila meta tanpa `enable_upload_first_workflow`;
   - `sqlite_search.update_doc_index`/`delete_doc_index` keluar bila DocType tidak ada di `doc_configs`;
   - `attach_files_to_document` hanya bertindak untuk field Attach yang berubah dan bernilai URL file
     (`core/doctype/file/utils.py` 339–).

   Bila syarat tidak terpenuhi, hasilnya D-4 (pagar `GUARD_SQL` atau stub baris lain), tidak pernah dilewati diam-diam.
   Handler `doc_events` app yang belum di-port juga D-4.
7. **Kriteria "cukup" untuk promosi** `Unported` → `Ported`/`Plain`. Semuanya wajib:
   - setiap hook tidak kosong di manifest punya implementasi Rust, atau catatan "no-op terbukti" dengan `path:baris`;
   - override penyimpanan dan kelas dasar di-port, atau DocType tetap `Unported`;
   - method whitelisted yang dipakai Desk/REST untuk DocType itu di-port, atau tetap D-4 dengan baris stub;
   - fungsi modul `has_permission`/`get_permission_query_conditions` di-port (S-PERM-01 menyempit);
   - ada skenario difftest yang memicu setiap hook yang di-port, dengan dbdiff skenario kosong, sebagai Administrator
     dan sebagai satu user terbatas bila permission berlaku;
   - urutan hook cocok dengan rekaman oracle (`hook_order.oracle.txt`);
   - baris `docs/upstream-map.md` diperbarui.

   Tambahan varian D+ (8 Des 2026), juga wajib:
   - "no-op terbukti" berarti pemeriksaan **saat runtime**: syarat no-op dicek ketika event berjalan, dan bila tidak
     terpenuhi jawabannya D-4 (S-DOC-12). Catatan statis `path:baris` saja tidak cukup;
   - atribut kelas (`class_attrs`, mis. `no_feed_on_delete`) dan `init` (`__init__`/`__setup__` yang tidak trivial)
     di manifest ditangani. DocType dengan `init` tidak kosong dianggap punya hook di semua event sampai di-port;
   - DocType yang memasang `flags.ignore_save_passwords` (User, `core/doctype/user/user.py:199`) tidak dipromosikan
     sebelum `DocFlags` menghormati flag itu seperti `model/document.py:3479-3484` (`True` melewati semua field
     Password, daftar melewati field yang disebut). Field `DocFlags::ignore_save_passwords` ditambahkan bersama
     promosi User (M5);
   - opsi E hanya menghasilkan daftar kandidat. Setiap kandidat tetap melewati semua kriteria di atas.

   Uji mesin untuk kriteria promosi dibuat bersama promosi pertama (M4), karena di M3 belum ada DocType `Ported`.
8. **Prioritas.** SPEC mengizinkan port "hanya untuk DocType yang dibutuhkan", jadi DocType di luar tabel SPEC boleh
   masuk bila acceptance membutuhkannya. Penambahannya dicatat di laporan milestone.

   | Milestone | DocType / handler |
   | --- | --- |
   | M3 | `Plain`: Karat Fixtures dan kustom non-tree. `Internal`: Version (`save_version`), Deleted Document (`db_insert`), Comment (feed `Deleted` lewat controller sempit `internal_with`, varian D+ butir 1; tipe lain D-4), Activity Log (auth). Tabel handler `*` no-op bersyarat. `delete_dynamic_links` sebagai SQL after-commit |
   | M4 | File (`attach_files_to_document`, `remove_all`, data URL Text Editor, lampiran amend), plus DocType yang dibuka Desk user biasa sejauh FR-DESK-1..6 (mis. Page/Workspace) |
   | M5 | Daftar SPEC M5, plus yang diseret FR-DESK-7..9 dan FR-JOB: Notification Log, Tag Link, View Log, Route History, Document Follow, List Filter, Kanban Board, Submission Queue |
   | M6 | Daftar SPEC M6, plus Notification (`evaluate_alert`; kondisi Python mengikuti Q1), Webhook, Assignment Rule, Milestone Tracker, Auto Repeat |
   | M7 | Controller DocType virtual (SPEC: Virtual DocType M7) |

9. **API untuk controller Rust** (`docs/m3/lifecycle.md` 2.17): `get_doc_before_save`, `has_value_changed`,
   `get_value_before_save`, `db_set` (`before_change`, `set_value`, `on_change`, tanpa Version, `modified` tidak naik
   saat `currently_saving`), `flags`, dan `action`. Di M3 API ini dipakai internal dan uji; bentuk publiknya
   dikunci di M6 (FR-SDK-1).

## Varian D+ (diterima 8 Desember 2026)

Celah D yang diverifikasi saat keputusan final:

- Status hanya `Plain`/`Ported`/`Internal`/`Unported` (`crates/karat-doc/src/controller.rs:173-182`), dan
  `dispatch.rs:controller_for` menjawab `Internal` dengan D-4 bila `core_hook` benar (`dispatch.rs:129-134`). Hooks
  Comment di manifest adalah `[after_insert, on_trash, on_update, validate]`, jadi feed Comment `Deleted` yang
  direncanakan S12 ("validate sempit") pasti jatuh ke D-4 tanpa API baru.
- Kunci manifest tidak memuat atribut kelas maupun sidik jari, dan `tests/core_controllers.rs:9-23` hanya mencocokkan
  string tag (koreksi butir 3).
- `lifecycle.rs:663` meng-hardcode `st.meta().name == "Version"` untuk memilih pemakaian `Internal`.
- Klaim butir 1 soal re-export lewat `karat-sdk` keliru (koreksi butir 1).

Empat pengaman, semuanya aditif (tidak mengubah signature yang ada):

1. **`Internal` boleh membawa controller sempit.** `ControllerRegistry::internal_with(doctype, uses,
   Arc<dyn DocController>)`. `controller_for` menjalankan controller itu untuk event yang diklaimnya; event inti lain
   tetap D-4. Hardcode `"Version"` di `lifecycle.rs:663` diganti flag eksplisit `DocFlags::internal_use: Option<Use>`.
   Pemakaian M3: controller Comment sempit untuk feed `Deleted` (S12). `validate` di-port penuh (`comment_email` =
   user sesi; `sanitize_html` dengan `always_sanitize` dan `disallowed_tags` form/input/button,
   `core/doctype/comment/comment.py:69-74`). `after_insert`/`on_update` no-op hanya bila `comment_type` bukan
   `Comment` dan tidak ada di `key_map` (`comment.py:94-104`, `:230`); selain itu D-4. Hook Comment memang no-op untuk
   `Deleted`: `update_comment_in_doc` keluar bila `comment_type != "Comment"` (`comment.py:230`), `key_map`
   `notify_change` tidak memuat `Deleted`, dan `notify_mentions` butuh `content`.
2. **Manifest lebih lengkap.** `oracle/scripts/gen_core_controllers.py` menambah kunci `init` (`__init__`/`__setup__`
   yang tidak trivial), `class_attrs` (penugasan di badan kelas di luar `TYPE_CHECKING`), `properties`, dan
   `fingerprints` (`sha256(ast.dump(fn))[:16]` per hook, override, method whitelisted, dan fungsi modul). Manifest
   dibangkitkan ulang sekali. `CoreController::has_hook` bernilai benar untuk semua event bila `init` tidak kosong,
   dan accessor `no_feed_on_delete(doctype)` dipakai `insert_feed`. Version, Comment, Activity Log, dan Deleted
   Document tidak punya `__init__`/`__setup__`, jadi perluasan `has_hook` tidak mengubah perilaku M3.
3. **Tripwire `override_doctype_class`/`extend_doctype_class`.** Uji memastikan hooks `KNOWN_APPS`
   (`crates/karat-sdk/src/hooks/mod.rs:23`) tidak memuat kedua hook itu. Pesan gagalnya merujuk
   `model/document.py:127-153` (`import_controller`, `override_doctype_class` di `:139`) dan `:219`
   (`extend_doctype_class`), yang wajib di-port sebelum app pemakainya ditambahkan. Kode runtime belum perlu karena
   frappe dan `karat_fixtures` tidak mendefinisikannya.
4. **Kriteria promosi diperketat** (tambahan butir 7): no-op terbukti dicek saat runtime dengan fallback D-4,
   `class_attrs` dan `init` ditangani, `ignore_save_passwords` wajib ada sebelum User dipromosikan, dan E hanya
   daftar kandidat.

Pengaman 1, 2, dan 3 dikerjakan di M3 (handoff `docs/m3/handoff-keputusan.md`). Refactor `activity_log.rs` menjadi
controller sempit bukan pekerjaan M3. Perubahan signature aditif (`internal_with`, `DocFlags::internal_use`, dan di M5
`DocFlags::ignore_save_passwords`) dicatat lewat orchestrator di `docs/m3/interfaces.md` bagian 11 (M3-D1).

## Akibat

- `docs/stubs.md`: S-DOC-01 dihapus di M3. Sisanya menjadi S-DOC-12 (controller `Unported` per event, `doc_events`
  khusus DocType tanpa implementasi, autoname "By script", `naming_series_variables`) ber-milestone M4 (File), M5
  (daftar SPEC M5), dan M6 (sisanya). Pemecahan ini disetujui (U2, 8 Desember 2026). Untuk acceptance M4 berlaku
  aturan E-15 ([ADR 0003](0003-stub-m1-melewati-m4.md)) untuk semua baris, apa pun asalnya: bagian M4 S-DOC-12
  (File) wajib hilang di M4, dan bagian M5/M6 dijangkari tabel controller `SPEC.md:410-412`.
- `karat-doc` mendapat:
  - `controller.rs` (tipe), `dispatch.rs`, `doc_events.rs`;
  - `data/core_controllers.v16.63.1.json`;
  - uji `hook_order.rs` dan `core_controllers.rs`;
  - registrasi di `karat-cli`.

  Biaya mesinnya bagian dari tahap S6 plan M3 (±0,25 H menurut `docs/m3/suite.md` 7).
- Risiko Gate 1 "membuka form DocType inti mana pun 501" tidak selesai di M3. Ia berkurang per milestone sesuai tabel
  prioritas. M4 wajib mempromosikan DocType yang dibuka alur e2e user biasa.
- Tidak ada perubahan D1–D14. D7 diwujudkan apa adanya, D9 dan DEV-4 tetap, dan Q1 tidak tersentuh. Tidak ada
  dependency baru.
- Satu DocType yang port-nya ternyata lebih dari 3× perkiraan dihentikan dan diajukan sebagai ADR (CLAUDE.md).
- Ditinjau ulang di Gate 2 (M4), dengan daftar DocType yang dipromosikan dan hitungan jawaban D-4 per DocType/event
  dari log `karat serve` selama e2e.
