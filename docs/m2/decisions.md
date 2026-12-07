# M2: keputusan dan kontrak implementasi

Mengikat untuk semua pekerjaan M2 ("baca lengkap": FR-META, FR-DB-1..7, FR-PERM jalur baca, FR-AUTH-1..5, FR-API
jalur baca). Disalin tahap S1 (7 Desember 2026) dari [plan.md](plan.md) bagian 2 setelah keputusan bagian 1
diterima. Catatan riset per area ada di `docs/m2/*.md` dan kritiknya di [gaps.md](gaps.md): itu acuan perilaku,
tetapi oracle dan `reference/frappe` tetap lebih tinggi (urutan sumber kebenaran di CLAUDE.md). Bila catatan
bertentangan dengan oracle, oracle yang benar; perbaiki catatannya. Signature antarmuka baru ada di
[interfaces.md](interfaces.md); urutan kerja, kepemilikan file, alokasi stub dan DEV ada di [plan.md](plan.md)
bagian 3–8.

Keputusan M1 [D-2, D-3, D-4, D-5, D-6, D-10..D-14](../m1/decisions.md) tetap berlaku kecuali diubah di sini. D-1
berakhir (M2-D1). D-7 dan D-8 tetap sampai tahap yang menggantinya (S12 untuk Activity Log, M3 untuk sanitasi
HTML).

## Keputusan user (plan.md bagian 1)

Diputuskan 7 Desember 2026 oleh orchestrator sebagai default atas arahan user ("yang penting selesai dulu
developmentnya", "lanjutkan"); user dapat mengubahnya kapan saja.

| ID | Pertanyaan | Keputusan |
| --- | --- | --- |
| U1 | Fixture v2 di `karat_fixtures` (DocType `KT Types` + child `KT Types Tag`, `KT Tree`, `KT Owned`, `KT Public`, seed deterministik, data permission, API key, Website User, user nonaktif, `encryption_key` tetap) dengan satu jendela eksklusif oracle | **Setuju.** Jendela di gelombang 1 (tahap S2). Isi: M2-D13 |
| U2 | Container Docker permanen `karat-redis` di server dev bersama | **Setuju**: `redis:7.2`, `127.0.0.1:6320` (loopback), tanpa persistensi, `maxmemory 256mb`. Isi: M2-D1 |
| U3 | [ADR 0002](../adr/0002-kesetaraan-teks-error.md) kebijakan kesetaraan teks error Python | **Opsi C/4 (bertingkat) diterima sementara.** Isi: M2-D10 |
| U4 | `/api/v2/mcp` (oracle `enable_mcp=1`) | **D-4** (stub S-HTTP-19) dengan milestone "M7 (dinilai)"; DEV dicatat saat M7 dinilai |
| U5 | Satuan "150 skenario" | **Setuju**: file YAML di `scenarios/read/**`; file hasil generator dihitung tetapi minimal 100 tulisan tangan; `scenarios/auth/` wajib lulus tetapi tidak dihitung. Isi: M2-D14 |
| U6 | Errata SPEC dari riset (gaps.md G8: FR-DB-5 tanpa ORDER BY di jalur API, FR-PERM-3 `apply_to_all_doctypes` diabaikan upstream, 2FA dan Virtual DocType M7) | **Dicatat di laporan M2 dan `docs/spec-errata.md`**; SPEC.md tidak diubah (hanya oleh user) |

Temuan review M1 yang dibawa ke M2 (`target/review-m1-carry-m2.json`), bukan diperbaiki batch perbaikan:

- **QRY-1** (`Meta.get_valid_columns` special doctype memakai kolom tabel): tahap S1. Selesai: `DocMeta::valid_columns`
  dengan `DocMeta::table_columns` yang diisi loader, skenario `scenarios/read/valid_columns_special.yaml`.
- **QRY-4** dan **DOC-8** (kelas error MySQLdb, teks error MariaDB): tahap S5 (M2-D8). Kelas `ExcType` MySQLdb sudah
  disediakan S1; pemetaan `DbError` ke kelas itu dan allowlist kolom milik S5. Selesai: errno -> kelas di
  `ExcType::from_mysql_errno` (diverifikasi ke mysqlclient oracle, juga untuk `sqlx::Error` langsung), skenario
  `scenarios/read/query_mysqldb_errors.yaml` dan `scenarios/desk/savedocs_db_errors.yaml`. Stub **S-HTTP-16 lama**
  (pemetaan kelas error MySQLdb, batch perbaikan M1 RF2-3) ditutup dan barisnya dihapus; nomor S-HTTP-16 kini bebas
  untuk rute tulis S11 sesuai alokasi plan.md bagian 4.

## Keputusan

| ID | Keputusan |
| --- | --- |
| M2-D1 | **Redis milik Karat**: container `karat-redis` (`scripts/redis/compose.yaml`, image `redis:7.2`, `127.0.0.1:6320`, `--save "" --appendonly no --maxmemory 256mb --maxmemory-policy allkeys-lru`), `make redis-up`/`redis-down`. Satu server untuk semua instans Karat di server ini; isolasi lewat prefix upstream `<db_name>\|`. `redis_cache` wajib eksplisit di `common_site_config.json` (ditulis `scripts/karat-env.sh`); default `redis://127.0.0.1:13311` dari `karat-core/src/config.rs` tidak boleh dipakai diam-diam: `karat serve` mencatat WARN sekali bila PING gagal, harness menolak URL selain port 6320. D-1 berakhir. (gaps C1, infra.md 7.3) |
| M2-D2 | **"Redis masing-masing dikosongkan"** (SPEC Cara kerja difftest) ditafsirkan: setelah DB Karat dipulihkan, harness menghapus `<db>\|*` di Redis Karat (SCAN + UNLINK lewat Lua); `FLUSHALL`/`FLUSHDB` pada Redis Karat dilarang. Oracle tetap `FLUSHALL` pada `redis-cache` oracle (sudah). Karat tetap di-restart setelah pemulihan karena L1 per proses. Cache sesi mengalahkan DB (`get_session_data`), jadi pengosongan prefix wajib, bukan opsional |
| M2-D3 | **Letak kode cache**: `karat-core::cache` berisi trait `CacheBackend`, fasad `SiteCache` (prefix, `user:<u>:<k>`, `get/set/hget/hset/hdel/hdel_names/delete/delete_pattern/rpush_raw/ping/publish`), backend memori untuk uji, dan `CacheEpochs`; tanpa dependency `redis`. `karat-db::cache` berisi backend Redis (`ConnectionManager`, fail-open) dan bus pub/sub. `Site` mendapat `cache` dan `epochs`. Nilai JSON (bukan pickle, SPEC "Larangan berbagi state"). Hanya kegagalan koneksi yang ditelan (WARN, miss/no-op) seperti `RedisWrapper`; error protokol dan serialisasi tidak (gaps C2) |
| M2-D4 | **Invalidasi lintas proses** (FR-META-3): L1 per proses + kanal pub/sub `<db>\|karat:invalidate` (`PSUBSCRIBE *\|karat:invalidate`) + epochs per jenis (`Meta`, `Singles`, `InstalledApps`, `Www`, `All`); sambung ulang pub/sub menaikkan `All` untuk semua site. Tanpa `CLIENT TRACKING` dan tanpa L2 untuk meta/form meta. State kelas A (`session`, `_user_settings`, `bootinfo`, `metadata_version`, `unseen_notes::*`, `insert_queue_for_*`) di Redis. `roles`, `user_permissions`, `masked_fields`, `defaults`, `document_cache`: cache per request di M2, Redis di M3 bersama jalur tulis yang menginvalidasi. Pemanggil `clear_doctype_cache` dari jalur tulis dan pengulangan setelah commit/rollback = M3; M2 menyediakan API + uji integrasi (gaps C3, C13) |
| M2-D5 | **Dependency M2**: `redis` 1.8.x (`default-features = false`, `tokio-comp`, `connection-manager`) dengan pengecualian lisensi sempit `xxhash-rust` (BSL-1.0) di `deny.toml`; `proptest` (`default-features = false`, `std`) hanya di `karat-difftest`; Fernet untuk dekripsi `api_secret` (crate `fernet` fitur `rustcrypto`, atau port kecil di atas `aes`/`cbc`/`hmac`; pilih yang lolos `cargo deny` + `cargo audit`). Ketiganya diresolusi sekali di tahap S3 dalam satu commit (`Cargo.toml`, `Cargo.lock`, `deny.toml`, `docs/deps.md`); versi persis dipilih di S3 dan alasannya dicatat |
| M2-D6 | **Antarmuka mesin query**: `karat_db::query::get_query` menjadi `async` dengan `&mut dyn QueryEnv` (`meta`, `table_columns`, `tx`, `today`, `first_day_of_week`, `perm`) seperti query.md 7.1. Jawaban permission berupa data murni dari karat-perm: `DocPlan` per `(doctype, parenttype)` (ptype, permitted, filterable, permlevel_access, readable, masked) dan `PermCond` (`All`, `Any`, `OwnerEq`, `UserPerm`, `NameIn`, `Expr`) seperti perm.md 7.3. Tanpa pola "ulang bila `Need`". `karat-db` tetap tidak bergantung `karat-meta`/`karat-perm`. `Access::User` (S-QUERY-01) diganti `Access::{Ignore, Perm}`; Administrator juga lewat plan (gaps C4). Tipe dikunci S1 di `karat-db/src/query/{env.rs,plan.rs}` (lihat [interfaces.md](interfaces.md)) |
| M2-D7 | **Jembatan antar crate**: trait `PermBridge` (`check_doctype_permission`, `list_values`) dan `AuthEvents` (`add_authentication_log`) di `karat-http`, dipasang lewat `Registry` (pola `SessionLayer`) oleh `karat-cli`, diletakkan pipeline di `ctx.ext`. `FrappeError` mendapat `doctype: Option<String>` (padanan `DoesNotExistError(doctype=...)`). `handle_does_not_exist_error` di `karat-http/src/pipeline.rs:handle_exception`. Graf crate: `core ← db ← http ← sdk ← meta ← perm ← doc ← desk`; `auth → perm` boleh; `doc → auth` tetap (gaps C19) |
| M2-D8 | **FR-DB-4**: kolom dicocokkan ke `table_columns` (allowlist) sebelum SQL dikirim; kolom tak dikenal dijawab tiruan error MariaDB 11.8 `MySQLdb.OperationalError: (1054, "Unknown column '<x>' in '<klausa>'")` dengan klausa `SELECT`, `WHERE`, `ORDER BY`, `GROUP BY`, `HAVING`. Uji DB wajib membandingkan teks tiruan dengan teks server untuk setiap klausa, termasuk kolom mana yang dilaporkan bila ada beberapa kolom tak dikenal. Tabel tidak ada: `MySQLdb.ProgrammingError: ('DocType', '<dt>')` (gaps V11). Error MariaDB lain diteruskan sebagai kelas MySQLdb dengan `(errno, repr(pesan))` |
| M2-D9 | **Cakupan v2 di M2**: routing semua rule `api/v2.py` nyata (statis dulu, `<path>` final, 404 bare untuk metode salah pada rule ber-slash, 405 HTML + `Allow` untuk rule tanpa slash, HEAD otomatis). Nyata: `document/<dt>` GET/QUERY/HEAD, `document/<dt>/<n>` GET/HEAD, `.../copy`, `doctype/<dt>/meta`, `doctype/<dt>/count`, `method/<m>`, `method/<doctype>/<m>` (resolusi modul dan error), `method/ping`, `method/login` (tanpa login), POST `method/logout`. Stub sempit: tulis v1/v2 (S-HTTP-16, M3), `run_method`/`execute_doc_method`/`run_doc_method` (S-HTTP-17: atribut tidak ada 404 HTML dan non-whitelisted 403 nyata, sisanya D-4; M3/M6), discovery (S-HTTP-18: `only_for` nyata, isi D-4; M6), mcp (S-HTTP-19; U4), `method/upload_file` (S-HTTP-20; M4) |
| M2-D10 | **Teks error**: [ADR 0002](../adr/0002-kesetaraan-teks-error.md) (diterima sementara, U3). Teks Tier A wajib identik; teks Tier B (decoder `json`/`orjson`, pesan MariaDB yang memuat teks SQL, teks SQL diagnostik) boleh berbeda pada langkah ber-`deviation: DEV-23` (nomor DEV-17 sudah dipakai batas waktu transport SEC-5), dengan status, `exc_type`, urutan key body, kelas di `exception`, dan jumlah `_server_messages` tetap sama |
| M2-D11 | **Urutan dari `set()` Python**: Karat memakai urutan deterministik (urutan `get_permitted_fields`/meta untuk `*`, urutan rule untuk `Allow`). DEV-14 diperluas untuk v2 `fields=["*"]` dan `attach_expanded_links`; DEV-18 untuk header `Allow`. Harness: opsi `unordered_keys` untuk objek dan `headers.allow` dibandingkan sebagai himpunan (S4). Skenario tidak menghindari `*` diam-diam: memakai `unordered_keys`. v1 dan `frappe.client.get_list` dengan `["*"]` tetap urutan meta yang persis (gaps C5) |
| M2-D12 | **`debug`**: Karat mengisi `_debug_messages` (v1) dan `debug` (v2) dengan teks SQL Karat sendiri (nilai disisipkan seperti mogrify) lalu `Execution time: <ms> ms`, hanya bila traceback diizinkan. DEV-19. Harness menyamarkan angka `Execution time`; langkah yang membandingkan teks SQL memakai `deviation: DEV-19` |
| M2-D13 | **Fixture v2** (U1 disetujui): satu revisi `karat_fixtures` lewat prosedur 10 langkah infra.md 5.3 di satu jendela eksklusif (S2). Isi: gabungan infra.md 5.3 (`KT Types`, `KT Tree` tanpa controller NestedSet, `KT Owned`, child `KT Types Tag`, seed `kt-m2-*`, `ktt-*`, KT Parent/Child, KT Submittable draft/submitted/cancelled/amended, KT Series, KT Single terisi, KT Tree, KT Owned), perm.md 7.7 (DocShare KT Owned ke `user_limited` dan `everyone`, Custom DocPerm KT Series, UP `applicable_for = KT Parent` dan `is_default`), auth.md 5.4 (API key `user_limited`, Website User, user nonaktif, `encryption_key` tetap via `bench set-config`), meta.md (fieldtype yang hilang dimasukkan ke `KT Types` kecuali `Long Int`; satu field `mask=1`, field permlevel 2), dan `KT Public` (DocPerm Guest read, 3 seed; gaps G3). Seed tidak menyentuh `kt-simple-seed-1..3`, user uji, password, maupun UP yang ada. Workflow, Client Script, Print Format, Kanban Board tidak ditambah (M5/M6) |
| M2-D14 | **Suite**: satu skenario = satu file YAML di `scenarios/read/**` (rekursif) dengan `milestone` ≤ M2. Minimal 150 file, minimal 100 di antaranya tulisan tangan (U5). Tata letak subdirektori dan pemiliknya di plan.md bagian 5; skenario M1 di `read/` datar tetap di tempatnya. Semua langkah dibatasi data stabil (`kt-simple-seed-%`, `kt-m2-%`, `ktt-%`, DocType inti). `scenarios/auth/` wajib lulus tetapi tidak dihitung. Gerbang CI dinaikkan ke `KARAT_MILESTONE=M2` di S15 |
| M2-D15 | **Property test**: `karat-difftest --property N [--seed HEX]`, `proptest::test_runner::TestRunner` dengan RNG ChaCha dan seed tetap yang selalu dicetak; spesifikasi `scenarios/property/filters.yaml`; empat endpoint (`frappe.client.get_list`, `reportview.get`, `/api/resource` lewat `QUERY` JSON, `/api/v2/document`) × tiga user; `order_by` selalu deterministik (+ `name asc`); tanpa `NOW()`, tanpa `*` di v2; timespan dilewati di sekitar tengah malam Asia/Jakarta. Kasus non-200 di oracle = tidak sah: WARN bila > 5%, gagal bila > 20%. Jalan di tahap CI difftest tepat setelah pemulihan, sebelum skenario; self-check 200 kasus oracle vs oracle, gerbang 1.000 kasus oracle vs Karat. Kasus gagal dicetak sebagai langkah YAML siap ditempel (gaps C9, C10) |
| M2-D16 | **Hook permission M2**: port Rust untuk `has_permission`/`permission_query_conditions` User, Notification Log, Kanban Board, ToDo, Note (semantik tolak-kecuali-`true`, dipanggil terbalik, argumen disaring). Path lain di manifest hook → D-4 (stub S-PERM-01, milestone per DocType M4–M6). Server Script tipe Permission Query yang aktif untuk DocType yang di-query → D-4 (S-PERM-02), bukan diabaikan. D-5 diperluas dengan area `PERM` |
| M2-D17 | **Activity Log dan IP**: Activity Log ditulis lewat `AuthEvents` (controller kecil di `karat-doc`), aturan commit auth.md 2.4. Harness tidak memalsukan `X-Forwarded-For`; kolom IP (`sessiondata.session_ip`, `tabUser.last_ip`, Activity Log `ip_address`) dikecualikan dari `db_check` lewat `columns`; `restrict_ip` diuji di uji DB |
| M2-D18 | **Sisa S-AUTH-04 dan Authorization**: 2FA → S-AUTH-11 (M7, SPEC); Bearer dengan baris `OAuth Bearer Token` → S-AUTH-12 (M7); aksi auth ber-email (`force_user_to_reset_password` yang terpicu, `notify_admin_access_to_system_manager` dengan flag) → S-AUTH-13 (M6), `complete_prefilled_setup` saat setup belum selesai → S-AUTH-13 (M5). Semua fail-closed D-4 (gaps C8) |
| M2-D19 | **`encryption_key`**: Karat hanya membaca dari config site; bila tidak ada, dekripsi dianggap gagal (pesan seperti upstream) dan config tidak pernah ditulis (DEV-21). Enkripsi Password umum tetap FR-AUTH-6 (M5) |
| M2-D20 | **Karakter URI mentah** (`"`, `{`, `}`, `\|`, `^`, backtick) yang ditolak hyper dengan 400 tanpa body dicatat DEV-20 (transport, setara DEV-10). Harness dan generator selalu meng-encode (gaps G2) |
| M2-D21 | **Kerja paralel**: kepemilikan file per tahap (plan.md bagian 3), nomor DEV dan stub dialokasikan di plan.md bagian 4–6, aturan file bersama di plan.md bagian 8. Port dev dan DB pribadi per tahap: `181NN` dan `karat_m2sNN` (NN = nomor tahap, dua digit) |

## Kontrak antar-tahap

- **Komposisi** tetap seperti M1 (`register(reg)`, `routes()`, `karat-cli` sebagai composition root). Tambahan M2:
  jembatan `reg.perm_bridge(..)` dan `reg.auth_events(..)` (didaftarkan `karat-cli`), endpoint REST
  `reg.api_endpoint(Endpoint::X, handler)` (crate fitur). Detail di [interfaces.md](interfaces.md).
- **Konstanta `frappe.model`** hanya di `karat_core::model` (nama `karat_core::meta::X` lama tetap diekspor ulang).
  `database/query.py:CORE_DOCTYPES` = `karat_core::model::QUERY_CORE_DOCTYPES`, terpisah dari `CORE_DOCTYPES`
  (`core_doctypes_list`).
- **Helper meta** tanpa DB adalah method `karat_core::DocMeta`; yang butuh user (roles, Administrator) dihitung
  pemanggil (`karat-perm`) dan diteruskan sebagai data.
- **Lingkungan**: port `181NN`, DB `karat_m2sNN` (`KARAT_DB=karat_m2sNN KARAT_SITES_DIR=var/sites-karat_m2sNN
  scripts/karat-env.sh`), Redis hanya `127.0.0.1:6320` (jangan 6379, 6380, 11000, 13000; jangan `FLUSHALL`). Uji yang
  memulihkan oracle hanya S2, S14, S15.
- **Kualitas dan commit** seperti M1: `make check` dan `cargo deny check` hijau, tanpa `unwrap()`/`expect()`/`unsafe`
  di luar test, error bertipe, dependency baru hanya lewat S3 dengan baris `docs/deps.md`, stub dengan ID yang
  dialokasikan (format D-5, area `PERM` ditambahkan), satu commit per FR atau kelompok skenario dengan ID FR dan
  `path:fungsi` upstream, hanya `git add` path sendiri (per hunk untuk file bersama), tanpa push, tanpa baris atribusi
  alat.
