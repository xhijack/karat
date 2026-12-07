# M2: serah terima gelombang 1-2

Laporan akhir tahap gelombang 1-2 M2 (8 Desember 2026), disalin dari laporan agen apa adanya untuk tahap berikutnya.
Kontrak antarmuka yang mengikat ada di [interfaces.md](interfaces.md); keputusan di [decisions.md](decisions.md).
Koreksi orchestrator setelah laporan ini: deviasi teks Tier B ADR 0002 = **DEV-23** (DEV-17 dipakai SEC-5);
`S-HTTP-16` bebas untuk rute tulis S11; disk dijaga `scripts/prune-target.sh`; Redis Karat `127.0.0.1:6320` sudah jalan.

## Perbaikan review M1 sisa (status done)

Ke-17 temuan review M1 yang tersisa sudah ditangani dalam 15 commit (tanpa push, tanpa atribusi). Rinciannya: 12 diperbaiki, 2 dijadikan stub terdaftar, 1 memang sudah tertutup perbaikan sebelumnya, dan 1 ditulis sebagai draft ADR.

- Diperbaiki (12): SEC-3, SEC-6, RF2-4, RF2-5, RF2-6, QRY-5, DOC-2, DOC-4, DOC-6, DOC-7, DOC-9, RULE-DOC-4, RULE-DOC-7.
- Dijadikan stub terdaftar (2): QRY-3 bagian nilai > 2^64-1 (bagian underscore dan digit Unicode sudah tertutup DOC-3), dan DOC-5 sebagai S-MISC-05.
- Sudah tertutup sebelumnya (1): RULE-SEC-1, oleh SEC-4 (99ab14b).
- Draft ADR (1): RULE-DOC-6, di docs/adr/0003.

Temuan disputed (DOC-5, RULE-DOC-7) dibuktikan dulu sebelum diubah. Setiap perbaikan diawali reproduksi yang gagal di kode lama: skenario difftest bila bisa dibandingkan dengan oracle, selain itu uji unit atau integrasi. Untuk DOC-9, urutan panggilan method direkam dari oracle lewat bench console dengan rollback, jadi tidak ada data oracle yang berubah.

Verifikasi akhir:
- `cargo fmt --check`, `clippy --workspace -D warnings`, dan `cargo test --workspace` hijau.
- `cargo deny check` hijau.
- Self-check oracle untuk ketujuh skenario baru lulus (46 langkah).
- Difftest tanpa pemulihan terhadap Karat pribadi :18190 (DB karat_fx): semua skenario yang terdampak lulus. Dari seluruh suite, 54 dari 64 skenario lulus. Skenario M1 yang gagal hanya desk/list_view, desk/savedocs, dan www/desk_boot, karena keadaan DB yang tidak dipulihkan dan pergantian tanggal (`telemetry_site_age`), bukan karena perubahan ini. Sisanya skenario M2/M3 di luar gerbang. Karat :18190 sudah dimatikan.

Tidak ada dependency crate baru. Perubahan dependency terbatas pada fitur `unbounded_depth` serde_json dan `serde` langsung di karat-core (tidak menambah crate, Cargo.lock berubah satu baris), dan sudah dicatat di docs/deps.md.

Antarmuka baru untuk tahap berikutnya:
- `karat_core::json::{loads_depth_limited, DeepError, ORJSON_MAX_DEPTH}`
- `karat_core::pystr::{PyInt, cint_big, cint_str_big, py_strip, is_py_space}`
- `karat_http::tasks::{spawn, drain, pending, DRAIN_TIMEOUT}`: pekerjaan latar yang harus selesai sebelum proses berhenti wajib memakai `tasks::spawn`.
- `karat_http::nginx::remote_addr`
- `karat_doc::shadow::{reach, path_of, Path, CONSTRUCTION, INSERT, UPDATE}`, plus field `DocState.from_client` dan `shadow_path`.
- `karat_doc::controller::check_requested_name`
- `karat_meta::modules::doctype_package`
- `karat_doc::pyval::{py_type_name, py_repr_json}`
- `ExcType::AssertionError`

Test `crates/karat-cli/tests/stub_registry.rs` kini mewajibkan, untuk semua tahap: setiap stub punya komentar `// STUB S-X-NN` per ID (rentang `..` tidak dihitung), dan setiap file yang berkomentar STUB disebut di kolom Lokasi.

Cara uji ulang:
- Skrip ada di `/tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/fx/`.
- `serve.sh` menyalakan Karat di :18190, `login.sh` login ke kedua sisi, `c.sh` mengirim request yang sama ke oracle dan Karat.
- `dt.sh self|karat <skenario>` menjalankan difftest tanpa pemulihan.
- `stage_blob.py` dan `stage_hunks.py` untuk stage per hunk di file yang juga diedit agen lain.

### Isu terbuka

- Bentrok penomoran dengan plan M2: DEV-17 sudah dipakai batch 1 untuk batas waktu transport (SEC-5), padahal plan bagian 6 mengalokasikannya untuk ADR 0002 Tier B. S-HTTP-16 juga sudah dipakai batch 1 (RF2-3, error MariaDB), padahal plan bagian 4 mengalokasikannya ke S11 untuk rute tulis. Orchestrator perlu mengalokasikan ulang, misalnya S11 memakai S-HTTP-21 dan seterusnya, Tier B memakai DEV-23.
- Saya tidak sengaja membuat target/release (sekitar 265 MB) saat mengukur stack dengan `cargo test --release`. Penghapusannya (`rm -rf target/release`) ditolak permission classifier, jadi perlu dihapus manual. Sisa disk root 3,1 GB.
- ADR 0003 (stub M1 yang dijadwalkan melewati acceptance M4) menunggu keputusan user. Rekomendasi: opsi B, ubah bunyi acceptance M4.
- QRY-3: LIMIT/OFFSET > 2^64-1 sementara D-4 (S-QUERY-02). Peniruan penuhnya (MySQLdb.ProgrammingError 1064 plus `_debug_messages` berisi teks SQL) milik S5 (M2-D8, M2-D12).
- DOC-9: urutan di karat_doc::shadow direkam untuk controller kosong (KT Simple). Saat controller di-port (M3/M6), urutan perlu direkam ulang; skrip perekam ada di scratchpad fx/doc9_order2.py.
- SEC-3: seperti nginx oracle, Karat hanya memercayai X-Forwarded-For dari peer 127.0.0.1. Proxy lain di depan Karat harus terhubung dari 127.0.0.1 dan menambahkan alamat klien di akhir header.
- Difftest berpemulihan (`make difftest`, `scripts/ci.sh full`) tidak saya jalankan karena dilarang untuk tahap ini. Skenario M1 desk/list_view, desk/savedocs, dan www/desk_boot hanya bisa dinilai setelah DB dipulihkan (oleh S14/S15).
- SiteConfig::truthy kini mengikuti bool() Python: null, {}, dan [] falsy, padahal dulu truthy. Ini berlaku untuk semua key config, termasuk maintenance_mode dan developer_mode.
- Sisa DEV-15: getdoc dengan name bilangan bulat di atas i64 masih diikat sebagai teks. Sekarang bisa memakai pengikatan BIGINT UNSIGNED dari QRY-5, untuk tahap yang memegang getdoc.
- CHANGELOG.md saya ubah sesuai perintah tugas, walau plan bagian 8 menyebut CHANGELOG hanya untuk S15. Saya juga menambahkan susulan batch 1 (DOC-8, DOC-5 home_page, DOC-2/BOOT-1, DOC-1, DOC-10) yang belum tercatat. ID-ID itu berasal dari putaran review lain dan bentrok nomor dengan temuan batch 2 yang bernomor sama.

## S1 (status done)

Tahap S1 (kontrak M2 dan model meta murni) selesai sesuai plan.md 3.2, dalam 7 commit. Commit dibuat lewat index sementara dan update-ref atomik supaya tidak ikut membawa hunk agen perbaikan yang bekerja bersamaan; index utama sudah disinkronkan dan hanya menyisakan crates/karat-doc/src/validate.rs milik agen itu.

Isi pekerjaan:
- karat_core::model berisi semua konstanta frappe.model: model/__init__.py, DEFAULT_FIELD_LABELS, special_doctypes, DOCTYPE_TABLE_FIELDS, DOCTYPES_FOR_DOCTYPE, RESERVED_KEYWORDS lengkap, QUERY_CORE_DOCTYPES yang terpisah, get_default_df. Nama lama di karat_core::meta dan karat_db::query diekspor ulang; boot/query.rs memakai is_query_core_doctype.
- Helper murni DocMeta (meta.md 2.3): link/dynamic/data/phone/select/image/code/custom fields, search_fields, select_fieldnames, title_field, list_fields, global_search_fields, high_permlevel_fields, fieldnames_with_value, set_only_once_fields, fields_to_fetch, label, naming_series_options, is_nested_set, permissions_for, permlevel_access (Option<i64>), masked_fields. Ditambah FieldRef, permlevel_of, fetch_from_link_fieldname.
- QRY-1: DocMeta.table_columns diisi loader untuk special doctype. valid_columns sekarang memakai kolom tabel tanpa _comments (DocType 89 kolom, bukan 77). Efeknya mengalir ke permitted_fields, fields=*, ORDER BY dan GROUP BY. Skenario baru read/valid_columns_special (9 langkah): lulus self-check oracle, sebelumnya gagal 8 FAIL di Karat, sekarang 9 PASS.
- FrappeError.doctype, with_doctype, http_not_found, is_http_exception. MetaError::NotFound membawa doctype "DocType".
- ExcType baru: ImportError, ModuleNotFoundError, LookupError, IndexError, kelas MySQLdb (MySQLError, Error, DatabaseError, OperationalError, ProgrammingError, IntegrityError, DataError terpisah dari frappe, InternalError), DiscoveryCacheUnavailable 503, werkzeug HTTPException/NotFound. MRO dan __module__ dicek ke oracle.
- karat-db query/env.rs (QueryEnv, QueryPermission, FixedPermission) dan plan.rs (PlanType, PlanRequest, PermPlan, PermTable, DocPlanRequest, DocPlan, MaskedField, CondRequest, CondPlan, PermCond) dikunci, belum ada konsumennya. QueryError::Frappe ditambahkan.
- karat-http bridge.rs: PermBridge, AuthEvents/AuthLog, MethodCaller/call_method, Endpoint, ApiArgs, ApiHandler, install, list_values, handle_does_not_exist_error. Registry dapat slot perm_bridge, auth_events, api_endpoint (duplikat dicatat). pipeline.rs memanggil bridge::install (satu baris).
- karat-meta:
  - is_reserved memakai RESERVED_KEYWORDS lengkap.
  - Property Setter level DocType untuk properti tabel di-port, bukan stub: nilai falsy mengosongkan tabel, teks menghasilkan 500 TypeError, nilai lain 500 ValueError.
  - cast Time None/"" menjadi timedelta(0). Date/Datetime/Time non-ISO dijawab D-4 (S-META-09). cast sekarang mengembalikan Result.
  - Cache meta disimpan sebelum form::build, jadi meta biasa tidak membawa added (gaps V14).
- docs/m2/decisions.md (M2-D1..D21, U1-U6, QRY-1 di S1, QRY-4/DOC-8 di S5), docs/m2/interfaces.md, dan koreksi docs/m1/meta.md (Meta._valid_columns).

Uji yang lulus:
- Unit: model, helper DocMeta, kelas error, loader, cast, bridge/registry.
- Golden oracle: model_oracle (konstanta), meta_helpers_oracle (30 DocType, uji DB dengan KARAT_TEST_SITES), cast_oracle (500 kasus, 42 D-4), meta_cache_added (uji DB).
- clippy -D warnings untuk seluruh workspace bersih; cargo deny check ok.
- Seluruh read/ oracle vs Karat :18101 (DB karat_m2s01, tanpa pemulihan oracle): tidak ada regresi dari S1. read/getdoctype gagal hanya karena user_settings Redis oracle hidup yang tidak dipulihkan, sama seperti sebelum perubahan.

Yang belum hijau (bukan dari kode S1, lihat open_issues): cargo fmt --check gagal di pipeline.rs:304 dan satu unit test karat-desk gagal. Jadi make check belum hijau untuk HEAD.

Oracle hanya dipakai baca: bench console nol tulis dan self-check skenario; skrip sementara di container sudah dihapus. Pemakaian oracle oleh S1 sudah selesai. Proses Karat :18101 sudah dimatikan.

### Catatan untuk tahap berikutnya

- Kontrak terkunci ada di docs/m2/interfaces.md bagian 1–6. Perubahan signature diajukan lewat orchestrator.
- S5: implementasikan QueryEnv untuk Ctx di crates/karat-meta/src/query_env.rs dengan perm() = None. Ubah get_query menjadi async (q, &mut dyn QueryEnv) dan Access menjadi {Ignore, Perm}; Perm mewajibkan env.perm() berisi. Pakai karat_db::query::FixedPermission untuk uji dengan PermPlan/DocPlan/CondPlan buatan tangan. Teks error permission tetap di mesin: PermPlan.has_select=false dan CondPlan::Denied melempar 'Insufficient Permission for <strong>X</strong>' judul 'Permission Error'. Kelas MySQLdb (OperationalError, ProgrammingError, MySqlDataError, ...) dan ExcType::IndexError sudah ada; pemetaan errno di mysqldb.rs. py::PyExc::IndexError di query/mod.rs masih D-4 dan perlu diganti ke ExcType::IndexError. table_columns di QueryEnv mengembalikan Option (None = tabel tidak ada).
- S8: implementasikan QueryEnv dan QueryPermission pada satu struct yang memegang &mut Ctx (perm() = Some(self)). DocPlanRequest.ptype None berarti get_permission_type(doctype, parenttype); apply_field_permissions untuk tabel utama memakai PermPlan.ptype dengan parenttype = parent_doctype. Helper murni yang tersedia: DocMeta::permlevel_access(ptype, &roles, parent_meta), masked_fields(&access), select_fieldnames, fieldnames_with_value, permissions_for, plus karat_core::model::CORE_DOCTYPES. Implementasikan karat_http::PermBridge (check_doctype_permission harus mengatur message_log, flags.disable_traceback, dan flags.error_message seperti permissions.py; list_values mengembalikan None bila PermissionError).
- S9: daftarkan reg.perm_bridge(Arc::new(..)) di karat-cli. Kanban form.rs dapat memakai karat_http::bridge::list_values. Isi FrappeError::with_doctype("Page") di getpage dan with_doctype(dt) di karat-doc load_from_db. MetaError::NotFound sudah membawa "DocType".
- S11: panggil karat_http::bridge::handle_does_not_exist_error di handle_exception. Jawab FrappeError::is_http_exception() dengan werkzeug::not_found(&err.message) (HTML). Pasang Arc<dyn MethodCaller> di ctx.ext dari pipeline (tidak ada slot registry untuk MethodCaller). Handler REST memakai reg.api_endpoint(Endpoint::X, h); ApiArgs berisi argumen path rule. Meta biasa kini tanpa 'added', jadi v2 doctype/<dt>/meta bisa langsung memakai DocMeta::to_json(true).
- S12: implementasikan karat_http::AuthEvents (AuthLog { subject, user, operation, status }) di karat-doc/src/activity_log.rs dan daftarkan lewat reg.auth_events(..).
- S13 (DEV-22): bagian 'added tidak pernah bocor ke meta biasa' sudah diterapkan S1 di karat-meta lib.rs:get_form_meta. Entri DEV-22 di docs/deviations.md tetap milik S13 dan perlu menyebut jendela L1 600 detik oracle.
- Golden S1 dijalankan lewat bench console tanpa menulis apa pun; cara menjalankan ada di kepala setiap skrip: crates/karat-core/tests/data/gen_model_constants.py, crates/karat-meta/tests/data/gen_meta_helpers.py, crates/karat-meta/tests/data/gen_cast_cases.py. Uji DB: KARAT_TEST_SITES=$PWD/var/sites-karat_m2s01 cargo test -p karat-meta --test meta_helpers_oracle --test meta_cache_added.
- DB pribadi karat_m2s01 dan var/sites-karat_m2s01 dibiarkan ada. Setelah jendela S2, jalankan FORCE=1 KARAT_DB=karat_m2s01 KARAT_SITES_DIR=var/sites-karat_m2s01 scripts/karat-env.sh bila masih dipakai.

### Isu terbuka

- Bukan dari S1: HEAD gagal cargo fmt --check di crates/karat-http/src/pipeline.rs:304 (return Err(ctx.not_implemented("rate_limit ...")) dari commit f6e25b9 RULE-DOC-4 agen perbaikan). make check belum hijau sampai baris itu diformat pemiliknya.
- Bukan dari S1: unit test karat-desk form::load::tests::name_dari_argumen gagal (left Some(Int(5)) vs right Some(Str("5"))), berasal dari commit 2cc807f DOC-10 agen perbaikan; file itu tidak saya sentuh.
- Disk root sempat turun ke 2,2 GB setelah cargo test --workspace; target/debug/incremental (2,5 GB) sudah dihapus sesuai aturan, sisa 4,5 GB.
- Uji DB baru (meta_helpers_oracle, meta_cache_added) hanya jalan dengan KARAT_TEST_SITES; scripts/ci.sh tidak menjalankan uji DB, jadi di CI uji ini dilewati diam-diam.
- Fixture meta_helpers.oracle.json bergantung snapshot. Bila fixture v2 (S2) mengubah DocType acuan (mis. Custom DocPerm KT Series, DocPerm baru), uji akan merah dan fixture harus dibangkitkan ulang dengan crates/karat-meta/tests/data/gen_meta_helpers.py.
- docs/upstream-map.md belum diberi baris baru S1 (model/__init__.py konstanta, Meta helper, utils/data.py:cast, api/discovery.py exception, werkzeug). File itu milik S15; perlu ditambahkan saat penutupan (gaps G12).

## S2 (status done)

Tahap S2 selesai. Fixture v2 dan snapshot v2 dikerjakan di jendela eksklusif oracle mengikuti plan.md 3.2 S2, M2-D13, dan infra.md 5.3 langkah 1–10. `scripts/ci.sh full` LULUS untuk commit terakhir 7931cd8 dengan working tree bersih. Baris history.tsv run terakhir (20261207T180835Z, 7931cd8): rust ok 8s, audit ok 3s, oracle ok 7s, e2e-oracle ok 22s, difftest ok 188s, e2e-karat ok 59s.

**Hasil difftest:**
- Self-check: 64/64 skenario, 387 langkah PASS.
- Oracle vs Karat `--milestone M1`: 58 lulus, 0 gagal di gerbang. Enam skenario di luar gerbang gagal karena belum diimplementasikan (sama dengan sebelum S2): read/as_user_limited, read/as_user_perm, read/getpage_guest_not_found, read/lifecycle_type_errors, read/reportview_parent_doctype, write/insert_simple_mandatory.
- Semua skenario M1 tetap hijau dengan data v2.

**Isi fixture v2** (`oracle/apps/karat_fixtures`; semua controller hanya `pass`):
- **DocType baru:**
  - KT Types: semua fieldtype DocField kecuali Long Int, ditambah field permlevel 2 dan field `mask=1`. `sort_field` = `posting_dt` ASC (unik per baris). `title_field`, `show_title_field_in_link`, `search_fields`, autoname Prompt.
  - KT Types Tag: child Table MultiSelect.
  - KT Tree: `is_tree`, tanpa NestedSet; lft/rgt/old_parent ditulis lewat `db.set_value`.
  - KT Owned: KT User `if_owner`.
  - KT Public: DocPerm Guest read.
- **`seed.py:seed_v2`** idempoten (dicek dengan CHECKSUM TABLE), dipanggil `after_install` dan patch `karat_fixtures.patches.seed_v2`. Isinya:
  - KT Simple `kt-m2-001..040` (40) dan KT Types `ktt-001..060` (60) + 90 baris tag.
  - KT Tree 12 node; KT Parent `KTP-00001..12` + 25 KT Child.
  - KT Submittable: 3 draft, 3 submitted, `KTS-00007` cancelled, `KTS-00007-1` amended.
  - KT Series (`KT-SER-2026-0000n`, `KT-000n`) dengan Custom DocPerm (KT User hanya read). KT Single terisi.
  - KT Owned 9 dokumen; DocShare `kto-admin-1` ke `user_limited`, `kto-admin-2` ke everyone. KT Public 3 dokumen.
  - 4 UP tambahan untuk `user_perm`: seed-3 `applicable_for` KT Parent; `kt-m2-002` `is_default`; KT Tree `tree-a`; KT Tree `tree-c` dengan `hide_descendants`.
  - User baru `user_website@example.com` (Website User) dan `user_disabled@example.com`.
  - API key untuk `user_limited`, `user_perm`, `user_disabled`; `encryption_key` tetap.
- `creation` ditetapkan dan unik per dokumen. NULL, "" dan HTML ditulis lewat db sesudah insert, karena `_sanitize_content` dilewati saat `in_install`.
- Jalur `after_install` (disimulasikan dengan `sync_for` + `seed_v2` di bawah `in_install`) dan jalur migrate menghasilkan dump identik.
- `kt-simple-seed-1..3`, password, baris user lama, dan UP lama tidak berubah (dibuktikan sidik MD5 v1 di `fixtures/verify-v2.sql`).

**Prosedur:**
1. `restore_oracle` ke v1.
2. Lapis fixture dibangun dengan `DOCKER_BUILDKIT=0 oracle/build.sh`. BuildKit gagal karena membongkar ulang base ±7 GB di disk root; dihentikan oleh penjaga disk.
3. `make oracle-up`, lalu `bench set-config encryption_key`, lalu `bench migrate`.
4. Tunggu job latar selesai, jalankan `verify-v2.sql` (53 cek ok), lalu `FORCE=1 scripts/snapshot.sh`.
5. `scripts/record-boot.sh`: guard berubah. `record-page-desktop.sh`: tidak berubah.
6. Rebuild Karat, lalu `FORCE=1 scripts/karat-env.sh`.

**Golden S1:** `meta_helpers.oracle.json` dibangkitkan ulang karena Custom DocPerm KT Series mengubahnya, dan diperluas ke 35 DocType (lima DocType KT baru). `KARAT_TEST_SITES` `meta_helpers_oracle` dan `meta_cache_added` lulus.

**Dokumen diperbarui:** docs/difftest.md (bagian "Data fixture"), CLAUDE.md (user uji, API key, DocType uji), docs/m2/infra.md 5.3 (koreksi setelah pelaksanaan), docs/m2/interfaces.md.

### Catatan untuk tahap berikutnya

- Semua tahap: jalankan `FORCE=1 KARAT_DB=karat_m2sNN KARAT_SITES_DIR=var/sites-karat_m2sNN scripts/karat-env.sh` untuk DB pribadi (snapshot v2). `karat_dev`, `karat_difftest`, dan `karat_m2s02` sudah v2. Oracle hidup = snapshot v2 + data e2e dari CI.
- Data acuan: tabel di docs/difftest.md bagian "Data fixture". Pembatas skenario: `kt-simple-seed-%`, `kt-m2-%`, `ktt-%`, `KTP-%`, `KTS-%`, `kto-%`, `ktpub-%`, `tree-%`. KT Simple tanpa filter kini 43 baris + data e2e/riset. Distribusi `kt-m2`: status Open/Closed/""/NULL masing-masing 10; user NULL/Administrator/Guest/kedua user uji masing-masing 8.
- Cek isi: `docker compose -p karat-oracle exec -T db mariadb -uroot -pkarat-oracle -N -B <db> < fixtures/verify-v2.sql`. Baris JUMLAH BEDA harus 0. Berlaku untuk oracle hidup dan DB hasil pemulihan.
- S12 (auth): `Authorization: token ktlimitedkey001:ktlimitedsec001` (user_limited), `ktpermkey000001:ktpermsec000001` (user_perm), `ktdisabledkey01:ktdisabledsec01` (user_disabled, nonaktif). Website User: `user_website@example.com`. Semua password `Karat#Test1`. `encryption_key` = `a2FyYXQtZml4dHVyZS12Mi1lbmNyeXB0aW9uLWtleSE=` (`karat_fixtures.seed.ENCRYPTION_KEY`). KT Types ktt-001/011/021/031/041/051 punya field Password terenkripsi (Rahasia#1).
- S8/S9 (perm): KT Owned (if_owner, `kto-admin-1` share ke user_limited, `kto-admin-2` everyone). KT Types: `hidden_amount` permlevel 2 hanya System Manager; `masked_note` mask=1, System Manager punya `mask`. KT Series memakai Custom DocPerm, jadi DocPerm diabaikan; KT User hanya read. UP user_perm: seed-1 semua DocType (v1), seed-3 hanya KT Parent, kt-m2-002 is_default, KT Tree tree-a (+turunan), tree-c (hide_descendants). KT Tree `parent_kt_tree` ber-`ignore_user_permissions`. KT Public dibaca Guest.
- S6/S7/S10 (query): `sort_field` KT Types = `posting_dt` ASC, unik per baris. NULL vs "" vs 0 per fieldtype; Duration dan Rating nullable, numerik lain NOT NULL. Dynamic Link `ref_doctype`/`ref_name`. Table MultiSelect `tags` 0–3 baris (masing-masing 15 dokumen). `tabSeries` kunci "" = 12 (autoname `format:KTP-{#####}`, quirk upstream). KT Types dengan URL Attach punya File + Comment Attachment (12).
- Golden S1: setiap kali snapshot berubah, bangkitkan ulang `crates/karat-meta/tests/data/gen_meta_helpers.py` (kini 35 DocType). Skrip pengumpul ada di `/tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/s2/collect_meta.py` (JSON indent 1, tanpa newline akhir).
- Mengubah fixture lagi: ikuti docs/m2/infra.md 5.3 beserta koreksinya. Gunakan `DOCKER_BUILDKIT=0 oracle/build.sh`, set `encryption_key` sebelum migrate, dan tunggu job latar sebelum snapshot.
- Skrip bantu S2 di `/tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/s2/`: `dryrun.sh` (uji coba seed di oracle; jalankan hanya di jendela eksklusif), `dump_cmp.sql` (dump pembanding), `rowcounts.py` (selisih baris per tabel antar snapshot), `snapshot-v1.sql.gz` (cadangan v1).

### Isu terbuka

- Harness difftest bisa gagal secara acak (masalah lama, bukan dari S2; pemilik `normalize.rs`: S4). `make_autoname("hash")` di v16 = 1 karakter trace + 3 karakter waktu + 7 karakter acak base32hex. Bila nama tanpa angka hanya muncul di teks pesan, nama itu tidak disamarkan karena `is_hash_like_embedded` mensyaratkan angka. Pada run difftest pertama, ini membuat `desk/savedocs_shadow_keys` dan `desk/savedocs_values` gagal dengan nomor `<Hn>` yang bergeser. Peluangnya ±7% per nama saat prefiks waktu tanpa angka. Dua run `ci.sh full` berikutnya bersih.
- Lapis fixture oracle di server ini harus dibangun dengan `DOCKER_BUILDKIT=0 oracle/build.sh`. Penyebabnya: Docker 29 dengan image store containerd, ditambah `docker builder prune -af` di `build.sh`, membuat BuildKit membongkar ulang base ±7 GB, dan penjaga disk menghentikannya di bawah 3 GB. Ini dicatat di infra.md 5.3; `build.sh` tidak saya ubah.
- Jalur `make oracle-up` dari nol (`new-site` + `after_install`) belum dijalankan ujung ke ujung. Jalur itu hanya disimulasikan (`sync_for` + `seed_v2` dengan `in_install` di DB v1), dan dump-nya sama dengan jalur migrate.
- Pesan commit 418206c menyebut verify-v2 punya "54 cek"; yang benar 53 cek + baris JUMLAH BEDA. Dokumen sudah dikoreksi di 7931cd8.
- Disk: root sempat 3,1 GB, jadi `target/debug/incremental` (1,4 GB) dihapus sebelum build. Sisa sekarang 3,9 GB. Cache build BuildKit 2,98 GB dari build saya yang dibatalkan sudah di-prune, dan image oracle lama 59f8cc7a8189 (milik Karat, tidak dipakai container) sudah dihapus. `target/release` (±265 MB) peninggalan agen sebelumnya masih ada.
- Masih ada proses yang bukan milik saya: `target/debug/karat serve --bind 127.0.0.1:18133 --sites var/sites-karat_rf3` (PID 1392300), sisa agen sebelumnya. Tidak saya matikan.
- `site_config.json` oracle kini berisi `encryption_key`, tetapi config site Karat belum. S3 perlu menyalinnya di `scripts/karat-env.sh` (M2-D5/D19) sebelum S12 menguji dekripsi `api_secret`.

## S3 (status done)

Tahap S3 selesai sesuai plan.md 3.2 (M2-D1, M2-D2, M2-D3 sisi Redis, M2-D5) dalam 4 commit. Commit dependency dibuat paling awal supaya S4, S5, dan S8 bisa langsung memakainya.

1) Dependency M2 diresolusi sekali (2846f6e): Cargo.toml workspace, Cargo.lock, deny.toml, dan docs/deps.md diubah dalam satu commit.
- redis 1.8.4 (tanpa fitur default; tokio-comp dan connection-manager) dan futures-util (sudah transitif) di karat-db.
- proptest 1.12.0 (hanya fitur std) di karat-difftest.
- Fernet berupa port kecil di atas aes 0.9.4, cbc 0.2.1, dan hmac 0.13 di karat-auth. Crate `fernet` ditolak karena lisensinya MPL-2.0. Port ini sudah dicek dengan token Fernet buatan oracle dari __Auth (KT Types ktt-001 terdekripsi jadi "Rahasia#1").
- xxhash-rust (BSL-1.0) mendapat pengecualian lisensi khusus crate itu di deny.toml.
- cargo deny check dan cargo audit bersih, tanpa duplikat versi baru.
- Baris sementara `use x as _;` di karat-auth/src/lib.rs dan karat-difftest/src/lib.rs mencegah peringatan cargo::unused_dependencies sampai S12 dan S10 memakai crate-nya.

2) Container Redis dan harness (a53aba1, dfeacab):
- scripts/redis/compose.yaml dan `make redis-up`/`redis-down`. Container karat-redis (redis:7.2, 127.0.0.1:6320, `--save "" --appendonly no --maxmemory 256mb allkeys-lru`, restart unless-stopped) sudah jalan dan healthy. Port 6320 dicek bebas lebih dulu.
- harness.sh punya fungsi baru:
  - `ensure_karat_redis`: wajib PING.
  - `check_sites_redis`: hanya menerima redis://127.0.0.1:6320.
  - `flush_karat_redis DB`: Lua SCAN MATCH `<DB>|*` lalu UNLINK lewat redis-cli di dalam container. Nama DB divalidasi; tidak pernah FLUSHALL.
- karat-env.sh:
  - menulis `redis_cache` eksplisit dan menolak URL lain;
  - menyalin `encryption_key` site oracle;
  - mengosongkan `<DB>|*` setiap kali DB dipulihkan;
  - memakai penanda var/apps/.tag = tag + label karat.fixture-hash;
  - menulis config secara atomik (file sementara lalu mv).
- difftest.sh dan e2e-karat.sh mensyaratkan PING dan `redis_cache` yang benar; pengosongan terjadi lewat karat-env.sh saat DB dipulihkan.
- ci.sh: tahap oracle juga menjalankan `make redis-up`; tahap rust mengekspor KARAT_TEST_REDIS; tahap difftest dan e2e-karat memanggil ensure_karat_redis.

3) Rust (5352b61):
- karat_core::cache (tanpa dependency redis):
  - trait CacheBackend dan fasad SiteCache (prefix `<db_name>|`, `user:<u>:<k>`, nilai JSON kompak);
  - fail-open hanya untuk error koneksi pada perintah yang upstream bungkus suppress(ConnectionError); hgetall, rpush, lrange, dan llen meneruskan error; error protokol dan serde tidak pernah ditelan;
  - MemoryBackend, glob_match, CacheEpochs, EpochMap, Invalidation, CacheKind.
- Site mendapat field `cache` dan `epochs`, plus konstruktor `Site::new` dan `Site::with_memory_cache`. Dua struct literal Site di test karat-auth dan karat-http saya ganti.
- karat_db::cache:
  - RedisBackend: ConnectionManager lazy; batas waktu sambung 1 detik dan balasan 3 detik; jeda 1 detik setelah gagal koneksi; WARN sekali per putus.
  - CacheHub per URL dengan bus PSUBSCRIBE `*|karat:invalidate`: pesan menaikkan epoch per DB; saat tersambung pertama, putus, dan tersambung ulang epoch All dinaikkan; keepalive PING.
  - `ping_url` untuk cek sekali.
- Sites membuat SiteCache dan epochs per site, dan membaca ulang config yang berumur lebih dari 60 detik (bagian config S-HTTP-14). Bila parameter DB tidak berubah, pool lama dipakai lagi.
- `karat serve` mencatat WARN sekali saat start bila PING ke `redis_cache` gagal. Sudah dicek di :18103: dengan Redis 6320 tidak ada WARN dan koneksi bus terlihat di CLIENT LIST; tanpa `redis_cache` (default 13311) WARN muncul.

Uji:
- Unit:
  - karat-core cache: 11 uji, termasuk make_key, JSON bolak-balik, fail-open, WRONGTYPE/serde, hapus per prefix, TTL, epoch, glob.
  - karat-db: bus dan config TTL.
- Integrasi crates/karat-db/tests/cache_redis.rs dengan KARAT_TEST_REDIS dan prefix acak `karat_test_<pid>_<n>|` (6 uji lulus, tanpa kunci tertinggal):
  - perintah nyata;
  - hapus per prefix tidak menyentuh DB lain, termasuk DB yang namanya diawali nama itu;
  - invalidasi lintas dua hub;
  - sambung ulang lewat CLIENT KILL ID terhadap koneksi bus milik uji sendiri (dikenali dari lib-ver) menaikkan All;
  - fail-open ke port mati;
  - URL tidak sah.
- Harness dicek ujung ke ujung tanpa memulihkan oracle: `DIFFTEST_RESTORE=karat DIFFTEST_DB=karat_m2s03 DIFFTEST_PORT=18103 scripts/difftest.sh --only read/valid_columns_special` lulus 9/9. Kunci Redis lama milik karat_m2s03 terhapus.
- Uji DB dengan site pribadi + Redis lulus: karat-db baca_kt_simple, karat-meta meta_cache_added dan meta_helpers_oracle.
- `cargo test --workspace --no-fail-fast` dengan KARAT_TEST_REDIS: semua lulus kecuali karat-cli stub_registry, yang gagal karena S-PERM-01/02 milik S8 yang belum selesai (bukan dari S3).
- clippy --workspace -D warnings bersih pada saat dicek terakhir.
- `cargo fmt --check` gagal hanya di crates/karat-db/src/query/engine.rs milik S5 yang sedang dikerjakan. Crate saya fmt-bersih.

Oracle tidak disentuh; Redis lain di server tidak disentuh. Proses Karat :18103 sudah dimatikan.

### Catatan untuk tahap berikutnya

- Semua tahap: jalankan ulang `KARAT_DB=karat_m2sNN KARAT_SITES_DIR=var/sites-karat_m2sNN scripts/karat-env.sh` (FORCE tidak perlu) supaya config berisi redis_cache=redis://127.0.0.1:6320 dan encryption_key. Uji integrasi Redis: `KARAT_TEST_REDIS=redis://127.0.0.1:6320 cargo test -p karat-db --test cache_redis`. Kosongkan Redis DB pribadi tanpa memulihkan: `bash -c 'source scripts/harness.sh; flush_karat_redis karat_m2sNN'`. Jangan FLUSHALL.
- Antarmuka lengkap ada di docs/m2/interfaces.md bagian 8. Ringkasnya: `ctx.site.cache` (SiteCache) dengan get/set(ttl)/hget/hset/hdel/hdel_names/hgetall/hkeys/exists/delete/get_keys/delete_keys/delete_pattern/rpush_raw/lrange_raw/llen/ping/publish_invalidate. Kunci per user: `SiteCache::user_key(u, k)`. Error koneksi sudah ditelan di fasad; error lain berupa CacheError yang punya From ke FrappeError (500).
- S12 (sesi):
- - Hash `session` dengan field sha256(sid): `site.cache.hget::<Map<String,Json>>("session", &sid_hash)`, `hset`, `hdel`.
- - clear_user_cache: `hdel_names(&[17 kunci user_cache_keys], user)` + `delete_keys(&format!("user:{user}"))` + delete defaults::.
- - Fernet: aes/cbc/hmac/sha2/base64 sudah tersedia. Hapus tiga baris `use aes as _; use cbc as _; use hmac as _;` di crates/karat-auth/src/lib.rs saat crypto.rs ditulis.
- - Cara dekripsi yang sudah dicek: key = urlsafe_b64decode(encryption_key), signing = key[..16], enc = key[16..]; token = 0x80|ts(8)|iv(16)|ct|hmac(32); HMAC-SHA256 atas data tanpa hmac; lalu `cbc::Decryptor::<aes::Aes128>::new_from_slices(enc, iv)?.decrypt_padded::<Pkcs7>(&mut ct)`.
- S13 (state Redis dan invalidasi):
- - Pakai `karat_core::cache::EpochMap` + `site.epochs`: ambil `stamp(kind)` sebelum memuat, simpan dengan `insert(&epochs, stamp, key, v)`, baca dengan `get(&epochs, key)`.
- - Setelah perubahan: kosongkan L1 lokal lalu `site.cache.publish_invalidate(&Invalidation::doctype(CacheKind::Meta, dt))`.
- - Deferred insert: `rpush_raw("insert_queue_for_<dt>", py_json_dumps)`. Pesan "Redis cache server not running": `!site.cache.ping().await`.
- - Uji dua proses: dua `karat_db::Sites` dengan sites dir yang sama (masing-masing punya CacheHub/bus sendiri); `Sites::cache_hub(url).stats().connects` dan `bus_tag()` (lib-ver di CLIENT LIST) untuk menunggu atau memutus bus.
- - Baris docs/stubs.md S-HTTP-14 (singles/globals) dan S-META-02 (tulis ulang) milik S13.
- S10: hapus `use proptest as _;` di crates/karat-difftest/src/lib.rs saat property.rs ditulis. Langkah CI property ditambahkan ke scripts/ci.sh (milik S3) lewat koordinasi; tahap difftest sudah memanggil ensure_karat_redis.
- S15:
- - Tambahkan `make redis-up`/`redis-down`, port 6320, dan Redis Karat ke CLAUDE.md (tabel Perintah dan Port).
- - Baris docs/upstream-map.md untuk utils/redis_wrapper.py (RedisWrapper.make_key, set_value/get_value, hset/hget/hdel/hdel_names, delete_keys), config.py:_cached_get_site_config (site_cache ttl=60), dan ClientCache (efek invalidasi).
- - scripts/ci.sh sudah siap untuk KARAT_MILESTONE=M2 (cukup ubah default).

### Isu terbuka

- make check belum hijau di working tree bersama, keduanya karena kode agen lain yang sedang dikerjakan: (1) cargo fmt --check gagal di crates/karat-db/src/query/engine.rs (S5); (2) karat-cli stub_registry gagal karena komentar STUB S-PERM-01/02 di karat-perm (S8) belum punya baris di docs/stubs.md. Semua uji lain di workspace lulus.
- Disk root kritis: sisa turun ke 1,5–2,2 GB berulang kali selama tahap ini (empat agen build bersamaan). target/debug/incremental saya hapus 4 kali sesuai aturan. Sisa terakhir 1,9 GB. target/debug/build berisi kira-kira 5,7 GB direktori hash lama (lebih dari 6 jam, layout build-dir cargo 1.100) yang tidak dibersihkan cargo. Sebaiknya orchestrator menjadwalkan cargo clean saat tidak ada agen yang build. target/release (265 MB) peninggalan agen lama juga masih ada.
- var/sites (karat_dev) dan var/sites-difftest belum punya redis_cache/encryption_key karena saya tidak menyentuh karat_dev/karat_difftest. Keduanya otomatis diperbarui saat harness menjalankan karat-env.sh (ci.sh full: difftest dan e2e-karat). Sampai itu terjadi, Karat dengan config lama memakai default 13311 (fail-open, ada WARN saat start).
- Batas waktu balasan Redis 3 detik dan sambung 1 detik adalah tambahan Karat (redis-py tanpa batas). Tidak terlihat dari luar kecuali Redis macet, jadi tidak dicatat sebagai DEV.
- Saat config site berubah, Sites membuat Site baru dengan `ext` baru. Cache in-process yang masih ada di ext (SessionCache sampai S12, antrean deferred insert sampai S13) hilang pada saat itu. Pool dipakai lagi bila parameter DB sama.
- Penanda var/apps/.tag berformat baru (v16.63.1+e3806b9b713835d6), jadi var/apps sudah disalin ulang sekali oleh run karat-env.sh saya (isinya sama).
- Di luar repo: memori user frappe-port-map sebaiknya mencatat port 6320 (karat-redis). Tidak saya ubah.

## S4 (status done)

Semua butir S4 di plan.md 3.2 selesai di crates/karat-difftest dan sudah didokumentasikan di docs/difftest.md (bagian Path, Langkah HEAD, Normalisasi, error_shape, Milestone gerbang dan deviasi).

Isi pekerjaan:
- Masker v2: `errors[*].exception` (traceback penuh, utils/response.py:report_error) diganti `<EXC>` di body dan di raw. Untuk raw dipakai pemindai JSON mentah yang hanya menyentuh `errors[*].exception` tingkat atas. `exception` v1 tetap dibandingkan.
- `Execution time: N.NNN ms` (database/database.py:Database.sql, format `{:.3f}`) diganti `Execution time: <MS>` di `_debug_messages[*]`, `debug[*].message`, dan raw. Format lain tetap terlihat.
- `headers.allow` dibandingkan sebagai himpunan: token dipisah `, ` lalu diurutkan.
- Opsi langkah `unordered_keys: [<path objek>]` dengan segmen `[*]` (juga berlaku untuk `unordered`). Tidak rekursif, hanya untuk akar body/boot/cookies, dan tidak boleh digabung dengan `raw`. Bila path menunjuk array, langkah FAIL dengan petunjuk `[*]`.
- Langkah HEAD: `--check` menolak body request dan path body/raw/boot/shell; runner memeriksa body kosong di kedua sisi.
- Path virtual `error_shape` (ADR 0002): status, exc_type (v1 atau `errors[0].type`), kelas exception (v1 dari baris exception, v2 dari baris exception di blok traceback terakhir), `$keys` body, `$keys` `errors[0]`, dan jumlah `_server_messages`/`messages`/`errors`/`_debug_messages`/`debug`. Path `body.errors[0].$keys` juga bisa dipakai langsung.
- Semantik deviasi: selisih di `error_shape`, body HEAD, dan salah tulis langkah tidak pernah dimaafkan `deviation`. Self-check kini tidak memaafkan selisih apa pun; ini sudah tertulis di docs/difftest.md tetapi sebelumnya belum diterapkan runner.
- `--check` untuk rujukan deviasi:
  - Rujukan harus berupa baris tabel `| DEV-n |` yang tidak dicabut.
  - Baris yang menyebut `` `error_shape` `` mewajibkan `error_shape` utuh di `expect_same`.
  - `error_shape` di langkah ber-deviation hanya boleh dengan deviasi seperti itu.
  - Aturan ini otomatis berlaku untuk DEV-18..23. `--check` juga mencetak daftar langkah per DEV.
- Penghitung `read/**` per milestone (plan U5) muncul di `--check` dan di ringkasan run: jumlah dibangkitkan (`# DIHASILKAN`), kumulatif ≤Mn beserta jumlah tulisan tangan, dan jumlah lulus (skenario unik; dengan `--repeat`, lulus berarti lulus di semua putaran).
- Tambahan, perbaikan kegagalan acak yang dilaporkan S2: nama hash tanpa angka yang hanya muncul di teks kini dipasangkan per posisi dengan hash berangka di sisi lain. Kasus nyata yang direproduksi: self-check desk/savedocs_strip, `kpgovjliik` vs `kpfkal5f34`. Uji unit gagal sebelum perbaikan dan lulus sesudahnya.

Uji:
- `cargo test -p karat-difftest`: 70 lulus. Termasuk uji runner ujung ke ujung dengan dua server HTTP tiruan untuk deviasi vs `error_shape`, self-check ketat, `unordered_keys`, Allow, dan HEAD.
- clippy `-D warnings` dan fmt untuk crate ini bersih; `cargo deny check` ok.
- Skenario probe di scratchpad, self-check `--repeat 2` terhadap oracle: 16/16 PASS. Isinya v1/v2 `debug=1`, v2 `fields=["*"]`, 417 bertraceback, 405 Allow, HEAD, dan 1064 v1/v2. Dump-nya memastikan kelas exception terambil benar dari traceback oracle.
- Self-check seluruh suite: 66/66 skenario, 399 langkah PASS, setelah perbaikan hash. Ini termasuk DEV-9 `www/desk_boot` yang kini harus identik saat self-check.

Yang tidak saya jalankan: perbandingan oracle vs Karat di port 18104. Penyiapannya lewat scripts/karat-env.sh versi S3 yang belum selesai akan menyalin ulang `var/apps` milik bersama, dan binary yang ada berisi kode S5/S8 yang belum selesai, jadi hasilnya tidak bisa dinilai. Sebagai gantinya, tidak ada skenario M1 yang memakai `headers.allow`, `debug`, atau `/api/v2`, jadi masker baru tidak mengubah hasil skenario yang ada. Saya tidak menyalakan proses apa pun yang perlu dimatikan.

### Catatan untuk tahap berikutnya

- Langkah Tier B (S5/S6/S7/S11): tulis `expect_same: [error_shape, body, ...]` dengan `deviation: DEV-23`. Selisih teks dilaporkan DEV, selisih `error_shape` tetap FAIL. Self-check mewajibkan langkah identik. Sertakan juga langkah kasus umum yang identik tanpa deviasi.
- DEV-19 (S5, teks SQL debug): bila langkah DEV-19 harus memastikan jumlah entri debug, sebut `` `error_shape` `` di baris DEV-19 lalu pakai `error_shape` di langkahnya. Bila baris DEV-19 tidak menyebutnya, `error_shape` tidak bisa dipakai bersama DEV-19 (ditolak `--check`). Angka `Execution time` sudah disamarkan otomatis; teks SQL tidak.
- S11 (v2):
  - `fields=["*"]` dan expand: pakai `unordered_keys: ["body.data[*]"]`. Untuk objek link hasil expand yang bersarang, sebut juga path-nya, mis. `body.data[*].<field>`. Jangan digabung dengan `raw`.
  - `headers.allow` dibandingkan otomatis sebagai himpunan.
  - `errors[*].exception` disamarkan otomatis, tetapi keberadaannya tetap dibandingkan.
  - `body.errors[0].$keys` dan `error_shape.error_keys` tersedia.
  - Langkah HEAD hanya membandingkan status, header, dan `error_shape`.
- S10: file generator wajib diawali `# DIHASILKAN` (`scenario::GENERATED_MARK`) supaya dihitung sebagai dibangkitkan. `runner::Config` punya field baru `self_check: bool`. Di main.rs (milik S10) saya menambah tiga hunk kecil: import, dua baris cetak di `--check`, dan `self_check: cli.self_check`. `report::Summary` kini punya field privat; buat dengan `Summary::default()`.
- S14: ringkasan run mencetak baris `read/**: N file, lulus M; per milestone ...; kumulatif ≤M2 X (tulisan tangan Y, lulus Z)` untuk mengecek acceptance (≥150 file ≤M2, ≥100 tulisan tangan). `--check` mencetak versi tanpa jumlah lulus. Saat ini 36 file read/** (M1 29, M2 7, termasuk skenario S5 yang belum di-commit).
- Antarmuka baru:
  - path.rs: `Root::ErrorShape`, `Root::is_body`, `Seg::All`, `ExpectPath::{has_wildcard, is_derived, covers, get_all_mut}`. `get_mut` dihapus.
  - normalize.rs: `error_shape(status, &body)`, `sort_keys_at`; `sort_unordered` kini mendukung `[*]`.
  - scenario.rs: `Step.unordered_keys`, `Loaded.generated`, `GENERATED_MARK`, `SHAPE_MARK`, `deviation_refs`.
  - report.rs: `ReadTally`, `MsTally`, `READ_PREFIX`, `Summary::read_tally`.
  - runner.rs: `ScenarioReport.generated`.
- Cara uji:
  - `cargo test -p karat-difftest` (70 uji, termasuk server tiruan di runner.rs).
  - `cargo run -q -p karat-difftest -- --check`.
  - Self-check probe: `target/debug/karat-difftest /tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/s4/scen --self-check --repeat 2 --dump <dir>`.
  - Self-check penuh: `DIFFTEST_ORACLE_DB=mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2 target/debug/karat-difftest scenarios --self-check`; log run terakhir: /tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/s4/self3.txt.

### Isu terbuka

- Bentrok nomor DEV: deviasi teks Tier B kini DEV-23, tetapi ADR 0002, docs/m2/decisions.md M2-D10, dan plan bagian 6 masih menyebut DEV-17. Orchestrator perlu mengabari S5/S6/S7/S11 dan mengoreksi dokumen itu (atau S15 saat penutupan). Bila ada yang tetap menulis `deviation: DEV-17` bersama `error_shape`, `--check` menolaknya dengan pesan yang menunjuk DEV-23. Rujukan 'dicakup DEV-23' di baris DEV-11/12/15/16 (ADR 0002 bagian Akibat) belum saya tambahkan.
- `make check` di tingkat workspace masih merah, semuanya karena kode S8 yang sedang dikerjakan: (1) crates/karat-perm/src/lib.rs mendeklarasikan `mod boot` dan `mod bridge` yang filenya belum ada, sehingga `cargo fmt --check` dan clippy gagal; (2) role.rs:211 E0283; (3) karat-cli/tests/stub_registry.rs gagal karena S-PERM-01/02 belum punya baris di docs/stubs.md. Selain itu: clippy `--workspace --exclude karat-perm` bersih, `cargo test --workspace --exclude karat-perm --no-fail-fast` lulus kecuali stub_registry, rustfmt bersih untuk semua file tracked di luar karat-perm, dan `cargo deny check` ok.
- Disk: sisa disk sempat 2,7 GB lalu 1,2 GB (setelah `cargo test --workspace`). `target/debug/incremental` saya hapus dua kali (masing-masing sekitar 1,2 GB). Sisa sekarang sekitar 2,2 GB, masih di bawah 3 GB; `target/debug` sekitar 12 GB dipakai bersama agen lain.
- Batas cek HEAD: klien hyper selalu membuang body respons HEAD, dan server hyper/axum juga tidak pernah mengirimnya. Jadi cek 'body tidak kosong' di runner hanya pengaman; server yang salah menulis body setelah HEAD tidak akan terdeteksi lewat jalur ini.
- Tidak ada perbandingan oracle vs Karat di 18104/karat_m2s04 (alasannya di ringkasan). Penilaian oracle vs Karat dengan harness baru terjadi saat S14/S15 menjalankan difftest berpemulihan.

## S5 (status done)

Tahap S5 (mesin query fondasi) selesai sesuai plan.md 3.2, dalam 6 commit. Commit refactor (d27fda4) terpisah dari commit perubahan perilaku. Pesan commit tanpa baris atribusi, tidak di-push.

**1. Kelas error MySQLdb (M2-D8, QRY-4, DOC-8).**
- `ExcType::from_mysql_errno` adalah port `MySQLdb/_mysql.c:_mysql_Exception` (mysqlclient 2.2.7 oracle). Tabelnya diverifikasi dengan `SIGNAL ... MYSQL_ERRNO` untuk 43 errno, lewat MySQLdb di container oracle, ke DB pribadi saya (bukan DB oracle).
- Ditambahkan kelas `NotSupportedError` dan `FrappeError::mysqldb`.
- `from_db_error` kini memetakan semua error server, termasuk 1792 ke InReadOnlyMode. Ini juga berlaku untuk `sqlx::Error` langsung.
- Stub S-HTTP-16 lama ditutup dan barisnya dihapus. Nomor itu kini bebas untuk rute tulis S11; dicatat di docs/m2/decisions.md.
- Saya mengedit `karat-core/src/error.rs` milik S1, hanya penambahan.

**2. Refactor async.**
- `get_query(q, &mut dyn QueryEnv)` sekarang async. `Access` menjadi `{Ignore, Perm}`.
- `DatabaseQuery { doctype }` mengambil meta, kolom, dan permission dari env.
- karat-meta `query_env.rs` berisi:
  - `CtxEnv`: newtype, karena aturan orphan melarang `impl QueryEnv for Ctx`; `perm()` = None.
  - `AdminQueryEnv`: jawaban Administrator dari meta (STUB S-QUERY-01); user lain D-4.
- reportview dan notification_log diadaptasi.
- SQL kini dibangun dari AST (`ast.rs`: Term, Criterion, Join, Select) yang dirender ke sea-query dengan aturan namespace pypika (join atau tabel asing).
- `dynamic.rs` berisi `DynamicTableField::parse`, `join_child` (join pertama menang), dan `join_link` (alias `tab_<DT>_<n>` per `(doctype, link)`, kondisi permission target di ON).

**3. Allowlist FR-DB-4.**
- `SelectQuery::check_columns` mencocokkan semua kolom ke `table_columns` sebelum SQL dikirim.
- Kolom tak dikenal dijawab tiruan 1054 MariaDB 11.8 dengan urutan pelaporan server (SELECT, WHERE, ON, ORDER BY, GROUP BY). Urutan ini diamati langsung di server.
- Uji DB `query_db::tiruan_1054_sama_dengan_server` membandingkan teks tiruan dengan error server untuk 12 kasus: tiap klausa, beberapa kolom tak dikenal, join, tabel asing, dan beda huruf. Semua sama.
- Tabel tidak ada menghasilkan `MySQLdb.ProgrammingError: ('DocType', 'X')`. `IndexError` kini nyata.

**4. Konsumsi plan.**
- `check_select_permission` dari `PermPlan.has_select` (403 berjudul "Permission Error").
- Field select/filter memakai `DocPlan`.
- `add_permission_conditions` diterapkan setelah filters/or_filters. `JoinParent` menghasilkan `JOIN tab<parent>`; `SingleParent` tanpa kondisi; `Denied` menghasilkan 403.
- `PermCond` diubah ke kriteria AST (OwnerEq, UserPerm strict/non-strict, NameIn, NameInSelect, Expr).
- Diuji dengan plan buatan tangan dari SQL perm.md bagian 4.

**5. `exec.rs`.**
- `pluck` mengambil kolom pertama.
- `as_list` menghasilkan tuple; Karat membaca hasil posisional (`decode::sql_table`) supaya kolom ganda tidak hilang.
- `update` mengikuti semantik `dict.update` Python.
- `debug` (M2-D12): `_debug_messages` berisi SQL termogrify lalu `Execution time` (DEV-19).
- Error 1064 mencatat "Syntax error in query".
- Ditambahkan port `mask_fields`/`mask_field_value`, pembuangan `name` sisipan, dan pemeriksaan 417 `_name_field_injected`.
- LIMIT/OFFSET di atas 2^64-1 dikirim sebagai literal, sehingga teks 1064 sama dengan oracle (QRY-3).
- `compress` pada baris bukan dict gagal seperti Python.

**Verifikasi:**
- Self-check oracle ketiga skenario baru lulus (23 langkah). Semuanya gagal di Karat M1 sebelum perubahan, dan lulus oracle vs Karat :18105.
- Seluruh suite tanpa pemulihan: 58 dari 67 skenario lulus.
  - Yang gagal: skenario M2/M3 yang memang masih D-4 (as_user_*, getpage_guest_not_found, lifecycle_type_errors, reportview_parent_doctype, insert_simple_mandatory).
  - Juga gagal desk/savedocs dan desk/list_view. Penyebabnya data DB yang tidak dipulihkan (oracle 135 baris KT Simple vs Karat 80), sama seperti laporan tahap sebelumnya. desk/form_new lulus bila dijalankan sendiri.
- `cargo fmt --check`, `clippy --workspace -D warnings`, `cargo test --workspace`, dan `cargo deny check` hijau. Uji DB dijalankan dengan `KARAT_TEST_SITES`.
- Proses Karat :18105 sudah dimatikan.

### Catatan untuk tahap berikutnya

- Kontrak lengkap ada di docs/m2/interfaces.md bagian 10. Ringkasnya: get_query(&GetQuery, &mut dyn QueryEnv) -> SelectQuery { ast(), statement(), check_columns(), sql(), count_statement() }; DatabaseQuery { doctype }.execute(env, &args, &mut log) -> QueryOutput {Dicts, Lists, Pluck}; execute_dicts untuk pemanggil internal; run_list(env, doctype, args) untuk frappe.get_all; exec::run(&SelectQuery, env, &RunOpts, &mut log)
- Pesan debug dan error sintaks masuk `log` lokal. Karena lingkungan memegang &mut Ctx, pola pemakaiannya: `let mut log = Vec::new(); let res = dq.execute(&mut env, &args, &mut log).await; ctx.debug_log.extend(log); res?`. Untuk v2 (S11), ubah log menjadi `debug: [{message}]`
- S9: ganti AdminQueryEnv (karat_meta::query_env) di reportview.rs:execute/get_count dan misc/notification_log.rs dengan karat_perm::PermEnv. Hapus administrator_doc_plan beserta baris S-QUERY-01 (lokasinya kini termasuk karat-meta/src/query_env.rs). Masking memakai DocPlan.masked dari doc_plan(doctype, parent_doctype, ptype)
- S6: fields.rs kini menghasilkan SelectItem; engine mengubahnya ke ast::Selected dengan Term::col(&table, name). Field link/child: pakai dynamic::parse lalu join_child/join_link (alias LinkAliases per Engine), dengan Term::col pada TableRef join. Namespace dan allowlist berjalan otomatis. Isi Engine.name_field_injected bersama ChildQuery; pemeriksaan 417 dan pembuangan name sudah ada. Label pypika untuk Func/Arith tanpa alias dipasang sebagai Selected.alias
- S7: filters.rs kini menghasilkan ast::Criterion (FilterCtx punya `table: &TableRef`). Untuk jalur ignore_permissions, kolom tidak lagi dicek saat build; allowlist dijalankan saat run (seperti MariaDB). Kolom tabel lain cukup Term::col(&TableRef::doctype(X), f); tiruan 1054 'tabX.f' di 'WHERE' otomatis
- S11: tabel tidak ada di DatabaseQuery menghasilkan mysqldb::table_missing. Untuk Engine langsung (v2 document_list), tabel yang tidak ada tidak ada di TableColumns, jadi dibiarkan sampai MariaDB menjawab 1146 (pesannya memuat nama DB). QueryOutput::to_json untuk respons
- Uji: `KARAT_TEST_SITES=$PWD/var/sites-karat_m2s05 cargo test -p karat-db --test query_db` (DB pribadi karat_m2s05 dibiarkan ada). Unit: cargo test -p karat-db --lib (testenv.rs menyediakan TestEnv dengan Admin atau FixedPermission)
- Skrip bantu di /tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/s5/: serve.sh (Karat :18105), login.sh, c.sh, dt.sh self|karat SKENARIO (memakai salinan karat-difftest di folder yang sama), errmap.py (pemetaan errno lewat SIGNAL, dijalankan di container oracle ke DB pribadi)

### Isu terbuka

- Disk root kritis. Sisa sempat turun ke 890 MB lalu 717 MB setelah build/test workspace. target/debug/incremental dihapus dua kali (988 MB, lalu sisa build berikutnya); sisa sekarang 1,7 GB. target/debug/build berukuran 12 GB (artefak bersama semua agen) dan target/release 265 MB peninggalan agen lain masih ada. Perlu keputusan orchestrator/user untuk membersihkannya; saya tidak menghapus artefak bersama
- Skenario M1 desk/savedocs dan desk/list_view (kadang desk/form_new) gagal karena data DB oracle dan karat_m2s05 tidak dipulihkan (jumlah baris KT Simple berbeda), bukan karena kode. Penilaian akhir butuh make difftest berpemulihan (S14/S15)
- run=0 lewat body JSON (false/0) pada DatabaseQuery.execute masih D-4 (S-QUERY-02). Lewat query string, '0' truthy dan sudah berjalan normal
- Label ekspresi tanpa alias (query.md 7.3) belum ada. Hook-nya: S6 mengisi Selected.alias untuk Func/Arith. Saat ini tidak ada Func dari masukan klien (field dict masih D-4)
- Field/filter/order child dan link masih D-4 (S-QUERY-02) di fields.rs/filters.rs. Infrastruktur join (dynamic::join_child/join_link) siap untuk S6/S7. ChildQuery dan pengisian name_field_injected milik S6
- Binary karat-difftest di target/debug bertanggal 7 Des 16:29, karena kode harness S4 saat itu belum bisa dikompilasi. Saya memakai salinannya di /tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/s5/karat-difftest. Fitur S4 (error_shape, Execution time) belum dipakai skenario saya
- Saya mengedit file milik tahap lain dengan hunk kecil yang tak terhindarkan: karat-core/src/error.rs (NotSupportedError, from_mysql_errno, from_db_error), karat-db/src/lib.rs (komentar From<DbError>), karat-meta/src/lib.rs (satu baris mod), karat-desk reportview.rs dan misc/notification_log.rs (adaptasi API), docs/m1/interfaces.md (teks S-HTTP-16)
- docs/upstream-map.md belum diberi baris S5: query_builder/utils.py:execute_query, mask_fields; MySQLdb/_mysql.c:_mysql_Exception; database/query.py add_permission_conditions/DynamicTableField. File itu milik S15

## S8 (status done)

Tahap S8 selesai sesuai plan.md 3.2 dan M2-D16, dalam 6 commit lokal (tanpa push, tanpa atribusi). Commit dibuat lewat index sementara dan update-ref atomik. Hunk file bersama (Cargo.lock, docs/stubs.md, docs/m2/interfaces.md) dibangun dari HEAD ditambah hunk saya saja, lalu index utama disinkronkan.

Isi `crates/karat-perm` (sekitar 2.900 baris produksi di luar uji di dalam modul; 4.150 baris termasuk uji unit):
- `roles`: get_roles (Has Role otomatis diabaikan), is_system_user/user_type, get_doctype_roles, only_for, check_app_permission.
- `rights`: STD_RIGHTS, doctype_ptype_map, get_rights.
- `role`: RolePerms dengan if_owner. Urutan key JSON: if_owner, has_if_owner_enabled, lalu hak. Juga allow_everything dan only_has_select_perm.
- `user_perm`: get_user_permissions (turunan nested set ber-bool), filter_allowed/get_allowed_docs, has_user_permission langkah 1 dan 2, get_user_default, not_in_user_permission (quirk unscrub).
  - Langkah 1 mencakup strict dan create pada DocType tree. Create tree menghasilkan AttributeError nsm_parent_field seperti oracle.
- `share`: get_shared, get_shared_doctypes, get_users.
- `check`: has_permission dengan semantik log dekorator persis, has_child_permission, get_doc_permissions (tanpa DocShare), has_controller_permissions (dipanggil terbalik), load_doc.
- `errors`: check_doctype_permission (message_log, disable_traceback, error_message), has_permission_or_throw, check_permission plus _handle_permission_failure/raise_no_permission_to.
- `fields`: permlevel_access, get_permission_type, permitted_fieldnames/permitted_fields (name ganda pada select), filterable_fields, masked_fields (session user), mask_field_value, mask_fields, apply_fieldlevel_read_permissions (mengembalikan MaskedNames).
- `query`: plan, doc_plan, conditions, requires_owner_constraint, user_permission_conditions(_for). PermEnv mengimplementasikan QueryEnv dan QueryPermission.
- `hooks`: port User, Notification Log, Kanban Board, ToDo, Note. Path manifest lain D-4 (S-PERM-01); Server Script Permission Query aktif D-4 (S-PERM-02).
- `cache` per request di ctx.ext; `boot` (build_permissions/PermLists, disalin dari karat-desk boot/user.rs); `bridge::Bridge` (impl karat_http::PermBridge).

`karat-sdk/src/perm_hooks.rs` berisi HasPermissionHook, QueryConditionHook, PermHookRegistry, dan registri proses untuk app Rust.

Verifikasi:
- Pembangkit oracle `crates/karat-perm/tests/data/gen_perm_oracle.py` dijalankan di bench console tanpa menulis apa pun (cache di-no-op, rollback; skrip sementara di container sudah dihapus). Mencakup 5 user (Administrator, user_limited, user_perm, user_website, Guest), 31 DocType, 5 pasangan child/parent, sekitar 75 dokumen, kondisi tabel ber-alias/reference_doctype/ignore_user_permissions, get_list, 17 list boot, apply_fieldlevel_read_permissions, dan get_user_default.
- `tests/perm_db.rs` terhadap DB pribadi karat_m2s08 (snapshot v2) lulus:
  - Semua keputusan, pesan log, error_message, disable_traceback, dan urutan key JSON sama dengan oracle.
  - Kondisi list dibandingkan secara semantik: SQL oracle dan kondisi Karat dijalankan pada tabel yang sama, plus baris sintetis ToDo/Note/Kanban Board/Notification Log di transaksi yang di-rollback.
  - get_list lewat mesin query S5 + PermEnv sama dengan oracle untuk kelima user.
  - Jembatan handle_does_not_exist_error dan list_values kanban teruji.
  - Satu-satunya beda yang diizinkan uji: D-4 hook Comment (S-PERM-01).
- Cek silang curl ke oracle (get_doc_permissions, has_permission, get_count untuk user_limited/user_perm) cocok dengan fixture.
- Untuk HEAD: cargo fmt --check, clippy --workspace -D warnings, cargo test --workspace, cargo deny check, dan stub_registry semuanya hijau.

### Catatan untuk tahap berikutnya

- Kontrak lengkap ada di docs/m2/interfaces.md bagian 9. Mesin query ber-permission: `let mut env = karat_perm::PermEnv::new(ctx, user_opt); DatabaseQuery { doctype }.execute(&mut env, &args, &mut log)` (atau execute_dicts). PermEnv = QueryEnv + QueryPermission; meta dan kolom tabel didelegasikan ke karat_meta::query_env::CtxEnv.
- S9: daftarkan `reg.perm_bridge(Arc::new(karat_perm::Bridge))` di karat-cli. Bridge::list_values = frappe.get_list ber-permission (PermissionError -> None, pesan throw tetap di message_log) untuk __kanban_column_fields. Ganti AdminQueryEnv (S-QUERY-01) dengan PermEnv di reportview dan notification_log.
- S9 getdoc/frappe.client.get/REST read: `karat_perm::check_permission(ctx, &doc, "read")` lalu `karat_perm::fields::apply_fieldlevel_read_permissions(ctx, &mut doc)`. Fungsi kedua mengembalikan MaskedNames; serializer tidak boleh meng-cast placeholder XXXXXXXX field numerik ke 0. Key field permlevel tinggi dibuang dari doc.fields dan doc.children (field Table), sehingga serializer menulis None lalu 0/0.0 seperti upstream.
- S9 getdoc lanjutan: docinfo.permissions = `karat_perm::get_doc_permissions(ctx, &doc, None, None).to_json()` (key `null` bila hook menolak); docinfo.shared = `karat_perm::share::get_users(ctx, &doc)` (Row, serializer milik pemanggil). Dokumen tidak ada: `check_doctype_permission` lalu `ctx.clear_last_message()` dan `[]`.
- S9 masked_fields getdoctype (S-META-03): `karat_perm::fields::masked_fields(ctx, &meta, parenttype)` (session user, Administrator kosong). Boot (S-BOOT-20): `karat_perm::get_user_permissions(ctx, user).to_json()` dan `karat_perm::boot::build_permissions`.
- S9 reportview validate_fields: `karat_perm::fields::permlevel_access(ctx, &meta, "read", Some(data.doctype), user)`. Session default (S-MISC-01): `karat_perm::user_perm::get_user_default(ctx, key, user, &get_defaults(user))`; defaults disediakan pemanggil karena get_defaults ada di karat-desk/karat-doc.
- S11 frappe.client.has_permission: `karat_perm::has_permission(ctx, HasPerm::new(dt, ptype).name(docname))` (print_logs default True; dokumen tidak ada -> DoesNotExistError ber-doctype, lalu handle_does_not_exist_error). frappe.client.get_doc_permissions: `karat_perm::check::load_doc` + `get_doc_permissions` (read 0 -> {}). v2 meta: `karat_perm::roles::only_for(ctx, &["All"], false)`.
- S12: get_apps/check_app_permission = `karat_perm::roles::check_app_permission(ctx)`; home_page memakai `karat_perm::get_roles`.
- App Rust (FR-PERM-6): `karat_sdk::perm_hooks::register_has_permission(path, f)` / `register_query_conditions(path, f)` saat komposisi. Port frappe di karat_perm::hooks selalu dicari lebih dulu.
- Uji ulang: `KARAT_TEST_SITES=$PWD/var/sites-karat_m2s08 cargo test -p karat-perm --test perm_db` (DB karat_m2s08 dibiarkan ada, snapshot v2). Bila snapshot berubah, bangkitkan ulang fixture dengan perintah di kepala crates/karat-perm/tests/data/gen_perm_oracle.py (bench console, nol tulis).
- Data oracle penting untuk skenario read/perm (S9): Guest pada `has_permission` dokumen mendapat log gabungan 'does not have doctype access ... <br>... does not have access to this document' (log print_logs=False masuk daftar luar). user_perm melihat KT Types 14 baris, KT Tree hanya tree-a-1..3 (Link old_parent ikut dibatasi), KT Owned 4 baris (kto-admin-2 lewat share everyone). user_website hanya membaca KT Owned kto-admin-2 dan dokumen User sendiri lewat share.

### Isu terbuka

- DISK: sisa root turun ke 1,6–1,7 GB (di bawah 3 GB). Sudah menghapus target/debug/incremental (hanya 135 MB; build layout cargo 1.100 tidak lagi menaruh incremental di sana). Pemakan terbesar target/debug/build (sekitar 12 GB, ratusan direktori hash basi per crate, mis. 207 untuk karat-desk) dan target/release 265 MB sisa agen lain. Saya tidak menghapus keduanya karena di luar aturan; perlu keputusan orchestrator/user (mis. cargo clean berkala) sebelum build workspace berikutnya.
- Hook frappe selain lima yang di-port tetap D-4 (S-PERM-01). Yang paling mungkin terkena di jalur Desk non-Administrator: Comment (docinfo/timeline), Workspace/Dock/Custom Sidebar (boot), File (lampiran), Communication. Boot non-Administrator masih tertahan S-BOOT-01.
- karat-desk/src/boot/user.rs masih memegang salinan M1 get_roles/build_permissions/doctype_ptype_map/user_permissions (milik S9). Plan menyebut 'dipindah'; karat-perm sudah punya versinya, penghapusan salinan dan S-BOOT-20 tugas S9.
- Mask hasil query (DocPlan.masked) diterapkan mesin query S5; mask_field_value Rust ada di karat_perm::fields untuk dokumen. karat-db tidak bisa memakai karat-perm, jadi bila S5 butuh fungsi yang sama, logikanya perlu diduplikasi kecil atau dipindah ke karat-core.
- Strict user permission (System Settings apply_strict_user_permissions) hanya diuji unit (kondisi list); jalur has_user_permission strict tidak punya data oracle (setelan global).
- docs/upstream-map.md belum diberi baris untuk file upstream S8 (milik S15, gaps G12): permissions.py, share.py, core/doctype/user_permission/user_permission.py, core/doctype/permission_type/permission_type.py, model/meta.py (permission helpers), model/__init__.py:get_permitted_fields, model/document.py (check_permission, apply_fieldlevel_read_permissions, mask_fields), model/utils/mask.py, defaults.py, utils/user.py:UserPermissions, database/query.py (bagian permission Engine), dan hook user.py, notification_log.py, kanban_board.py, todo.py, note.py.
