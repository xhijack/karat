# M2: rencana implementasi

Draft rencana untuk SPEC "M2: baca lengkap", disusun 7 Des 2026 dari enam catatan riset `docs/m2/*.md` dan kritik
[gaps.md](gaps.md). Status: **menunggu keputusan** (bagian 1). Setelah diputuskan, tahap S1 menyalin bagian 2 yang
diterima ke `docs/m2/decisions.md` (format `docs/m1/decisions.md`) dan menulis `docs/m2/interfaces.md`; dokumen ini
lalu menjadi acuan urutan kerja dan kepemilikan file.

Acceptance M2 yang dikejar (SPEC dan tugas orchestrator):

1. Suite `scenarios/read/` lulus 100% terhadap Karat dengan minimal 150 skenario (operator filter, fields, agregat,
   order, paging, field child, ketiga user, Guest).
2. Property test: 1.000 kombinasi filter valid menghasilkan baris yang sama dengan oracle.
3. Login dengan password buatan oracle berhasil; nama dan atribut cookie sama.
4. Tidak ada baris `docs/stubs.md` yang kolom "Dihapus di"-nya masih memuat M2 (30 baris sekarang).
5. D-1 berakhir: state sesi dan cache di Redis milik Karat.
6. DoD CLAUDE.md: `scripts/ci.sh full` lulus untuk HEAD lokal (push ditunda, gate1 bagian 12), docs mutakhir.

## 0. Ringkasan

- 15 tahap dalam 6 gelombang. Fondasi dulu (kontrak, fixture v2, Redis, harness, fondasi mesin query, inti
  permission), lalu fitur paralel (field dan filter mesin query, auth, state Redis, property test), lalu integrasi
  permission dan REST API, lalu pengisian suite dan property test 1.000 kasus, lalu penutupan.
- Jalur kritis: **S1 → S5 → S6/S7 → S9/S11 → S14 → S15**. S8 (permission) harus selesai sebelum gelombang 4.
- Perkiraan ukuran: ±15–17 ribu baris produksi, ±8–9 ribu baris uji, ±130–160 file skenario baru (bagian 7).
  Dengan laju M1 (gate1 bagian 11) ini sesuai perkiraan 1,5–2 H.
- Satu keputusan user menentukan bentuk rencana: **fixture v2** (S2). Tanpa itu, S2 menjadi rencana B
  (infra.md 5.3) dan acceptance butir 1 hanya tercapai dengan skenario di DocType inti (gaps.md 2.1).

## 1. Keputusan yang ditunggu dari user

**Diputuskan 7 Des 2026 (orchestrator, default atas arahan user "yang penting selesai dulu developmentnya" dan
"lanjutkan"; user dapat mengubah kapan saja):** U1 setuju (fixture v2, jendela eksklusif oracle di gelombang 1);
U2 setuju (`karat-redis` 127.0.0.1:6320, loopback, tanpa persistensi, `maxmemory 256mb`); U3 opsi C/4 ADR 0002
diterima sementara; U4 `/api/v2/mcp` dijawab D-4 (S-HTTP-19) dengan milestone "M7 (dinilai)"; U5 setuju; U6 errata
dicatat di laporan M2 dan `docs/spec-errata.md`, SPEC.md tidak diubah. Status dokumen ini: **diterima**; S1
menyalin bagian 2 ke `docs/m2/decisions.md`.

Temuan review M1 yang dibawa ke M2 (bukan diperbaiki batch perbaikan): QRY-1 (`valid_columns` special doctype) ke
S1; QRY-4 dan DOC-8 (kelas error MySQLdb) ke S5 (M2-D8).

Butir ini mengubah oracle, layanan di server bersama, atau aturan yang dikunci; agen tidak boleh memutuskannya sendiri.

| # | Pertanyaan | Usulan | Bila ditolak |
| --- | --- | --- | --- |
| U1 | Fixture v2: DocType baru di `karat_fixtures` (`KT Types` + child `KT Types Tag`, `KT Tree`, `KT Owned`, `KT Public`), seed deterministik, data permission, API key, Website User, user nonaktif, dan `encryption_key` tetap di `site_config.json` oracle. Butuh satu jendela eksklusif oracle ±30–45 menit (restart container, `bench migrate`, snapshot baru, rekam ulang boot) | Setuju, jendela di gelombang 1 (S2) | Rencana B: seed lewat REST ke DocType KT yang ada + snapshot ulang (tanpa restart); `if_owner`, permlevel tersembunyi, mask, nested set, `sort_field`, token API, Guest positif hanya uji unit/DB |
| U2 | Container Docker permanen `karat-redis` (`redis:7.2`, `127.0.0.1:6320`, `restart: unless-stopped`) di server dev bersama | Setuju (bind loopback, tanpa persistensi, `maxmemory 256mb`) | `redis-server` host dijalankan harness per run di port 6320 (lebih rapuh, versi 6.0.16 beda dari oracle 7.2.16) |
| U3 | [ADR 0002](../adr/0002-kesetaraan-teks-error.md) kebijakan kesetaraan teks error Python | Terima opsi C (bertingkat) | Opsi A (semua identik, port pypika/yyjson) atau B (cukup status + `exc_type`) |
| U4 | `/api/v2/mcp` (oracle `enable_mcp=1`): non-goal seperti Flow, atau M7 | Non-goal: jawab D-4 (S-HTTP-19), catat DEV saat M7 dinilai | Port MCP di M7 |
| U5 | Satuan "150 skenario" = file YAML di `scenarios/read/**`; file hasil generator dihitung tetapi minimal 100 tulisan tangan; `scenarios/auth/` wajib lulus tetapi tidak dihitung | Setuju | Ambang lain ditetapkan user |
| U6 | Errata SPEC dari riset (gaps.md G8: FR-DB-5 tanpa ORDER BY di jalur API, FR-PERM-3 `apply_to_all_doctypes` diabaikan upstream, 2FA dan Virtual DocType M7): boleh dicatat sebagai catatan kaki di SPEC.md? | Catat di laporan M2; SPEC.md diubah hanya oleh user | Tetap hanya di laporan |

## 2. Usulan keputusan M2

Format mengikuti `docs/m1/decisions.md`. Keputusan M1 D-2, D-3, D-4, D-5, D-6, D-10..D-14 tetap berlaku kecuali
diubah di sini; D-1 berakhir (M2-D1).

| ID | Keputusan |
| --- | --- |
| M2-D1 | **Redis milik Karat**: container `karat-redis` (`scripts/redis/compose.yaml`, image `redis:7.2`, `127.0.0.1:6320`, `--save "" --appendonly no --maxmemory 256mb --maxmemory-policy allkeys-lru`), `make redis-up`/`redis-down`. Satu server untuk semua instans Karat di server ini; isolasi lewat prefix upstream `<db_name>\|`. `redis_cache` wajib eksplisit di `common_site_config.json` (ditulis `scripts/karat-env.sh`); default `redis://127.0.0.1:13311` dari `karat-core/src/config.rs` tidak boleh dipakai diam-diam: `karat serve` mencatat WARN sekali bila PING gagal, harness menolak URL selain port 6320. D-1 berakhir. (gaps C1, infra.md 7.3) |
| M2-D2 | **"Redis masing-masing dikosongkan"** (SPEC Cara kerja difftest) ditafsirkan: setelah DB Karat dipulihkan, harness menghapus `<db>\|*` di Redis Karat (SCAN + UNLINK lewat Lua); `FLUSHALL`/`FLUSHDB` pada Redis Karat dilarang. Oracle tetap `FLUSHALL` pada `redis-cache` oracle (sudah). Karat tetap di-restart setelah pemulihan karena L1 per proses. Cache sesi mengalahkan DB (`get_session_data`), jadi pengosongan prefix wajib, bukan opsional |
| M2-D3 | **Letak kode cache**: `karat-core::cache` berisi trait `CacheBackend`, fasad `SiteCache` (prefix, `user:<u>:<k>`, `get/set/hget/hset/hdel/hdel_names/delete/delete_pattern/rpush_raw/ping/publish`), backend memori untuk uji, dan `CacheEpochs`; tanpa dependency `redis`. `karat-db::cache` berisi backend Redis (`ConnectionManager`, fail-open) dan bus pub/sub. `Site` mendapat `cache` dan `epochs`. Nilai JSON (bukan pickle, SPEC "Larangan berbagi state"). Hanya kegagalan koneksi yang ditelan (WARN, miss/no-op) seperti `RedisWrapper`; error protokol dan serialisasi tidak (gaps C2) |
| M2-D4 | **Invalidasi lintas proses** (FR-META-3): L1 per proses + kanal pub/sub `<db>\|karat:invalidate` (`PSUBSCRIBE *\|karat:invalidate`) + epochs per jenis (`Meta`, `Singles`, `InstalledApps`, `Www`, `All`); sambung ulang pub/sub menaikkan `All` untuk semua site. Tanpa `CLIENT TRACKING` dan tanpa L2 untuk meta/form meta. State kelas A (`session`, `_user_settings`, `bootinfo`, `metadata_version`, `unseen_notes::*`, `insert_queue_for_*`) di Redis. `roles`, `user_permissions`, `masked_fields`, `defaults`, `document_cache`: cache per request di M2, Redis di M3 bersama jalur tulis yang menginvalidasi. Pemanggil `clear_doctype_cache` dari jalur tulis dan pengulangan setelah commit/rollback = M3; M2 menyediakan API + uji integrasi (gaps C3, C13) |
| M2-D5 | **Dependency M2**: `redis` 1.8.x (`default-features = false`, `tokio-comp`, `connection-manager`) dengan pengecualian lisensi sempit `xxhash-rust` (BSL-1.0) di `deny.toml`; `proptest` (`default-features = false`, `std`) hanya di `karat-difftest`; Fernet untuk dekripsi `api_secret` (crate `fernet` fitur `rustcrypto`, atau port kecil di atas `aes`/`cbc`/`hmac`; pilih yang lolos `cargo deny` + `cargo audit`). Ketiganya diresolusi sekali di tahap S3 dalam satu commit (`Cargo.toml`, `Cargo.lock`, `deny.toml`, `docs/deps.md`); versi persis dipilih di S3 dan alasannya dicatat |
| M2-D6 | **Antarmuka mesin query**: `karat_db::query::get_query` menjadi `async` dengan `&mut dyn QueryEnv` (`meta`, `table_columns`, `tx`, `today`, `first_day_of_week`, `perm`) seperti query.md 7.1. Jawaban permission berupa data murni dari karat-perm: `DocPlan` per `(doctype, parenttype)` (ptype, permitted, filterable, permlevel_access, readable, masked) dan `PermCond` (`All`, `Any`, `OwnerEq`, `UserPerm`, `NameIn`, `Expr`) seperti perm.md 7.3. Tanpa pola "ulang bila `Need`". `karat-db` tetap tidak bergantung `karat-meta`/`karat-perm`. `Access::User` (S-QUERY-01) diganti `Access::{Ignore, Perm}`; Administrator juga lewat plan (gaps C4) |
| M2-D7 | **Jembatan antar crate**: trait `PermBridge` (`check_doctype_permission`, `list_values`) dan `AuthEvents` (`add_authentication_log`) di `karat-http`, dipasang lewat `Registry` (pola `SessionLayer`) oleh `karat-cli`, diletakkan pipeline di `ctx.ext`. `FrappeError` mendapat `doctype: Option<String>` (padanan `DoesNotExistError(doctype=...)`). `handle_does_not_exist_error` di `karat-http/src/pipeline.rs:handle_exception`. Graf crate: `core ← db ← http ← sdk ← meta ← perm ← doc ← desk`; `auth → perm` boleh; `doc → auth` tetap (gaps C19) |
| M2-D8 | **FR-DB-4**: kolom dicocokkan ke `table_columns` (allowlist) sebelum SQL dikirim; kolom tak dikenal dijawab tiruan error MariaDB 11.8 `MySQLdb.OperationalError: (1054, "Unknown column '<x>' in '<klausa>'")` dengan klausa `SELECT`, `WHERE`, `ORDER BY`, `GROUP BY`, `HAVING`. Uji DB wajib membandingkan teks tiruan dengan teks server untuk setiap klausa, termasuk kolom mana yang dilaporkan bila ada beberapa kolom tak dikenal. Tabel tidak ada: `MySQLdb.ProgrammingError: ('DocType', '<dt>')` (gaps V11). Error MariaDB lain diteruskan sebagai kelas MySQLdb dengan `(errno, repr(pesan))` |
| M2-D9 | **Cakupan v2 di M2**: routing semua rule `api/v2.py` nyata (statis dulu, `<path>` final, 404 bare untuk metode salah pada rule ber-slash, 405 HTML + `Allow` untuk rule tanpa slash, HEAD otomatis). Nyata: `document/<dt>` GET/QUERY/HEAD, `document/<dt>/<n>` GET/HEAD, `.../copy`, `doctype/<dt>/meta`, `doctype/<dt>/count`, `method/<m>`, `method/<doctype>/<m>` (resolusi modul dan error), `method/ping`, `method/login` (tanpa login), POST `method/logout`. Stub sempit: tulis v1/v2 (S-HTTP-16, M3), `run_method`/`execute_doc_method`/`run_doc_method` (S-HTTP-17: atribut tidak ada 404 HTML dan non-whitelisted 403 nyata, sisanya D-4; M3/M6), discovery (S-HTTP-18: `only_for` nyata, isi D-4; M6), mcp (S-HTTP-19; U4), `method/upload_file` (S-HTTP-20; M4) |
| M2-D10 | **Teks error**: ADR 0002 (diusulkan). Sampai diterima berlaku aturan sementara ADR 0002 bagian "Keputusan sementara": teks Tier A wajib identik; teks Tier B (decoder `json`/`orjson`, pesan MariaDB yang memuat teks SQL, teks SQL diagnostik) boleh berbeda pada langkah ber-`deviation: DEV-23`, dengan status, `exc_type`, urutan key body, kelas di `exception`, dan jumlah `_server_messages` tetap sama |
| M2-D11 | **Urutan dari `set()` Python**: Karat memakai urutan deterministik (urutan `get_permitted_fields`/meta untuk `*`, urutan rule untuk `Allow`). DEV-14 diperluas untuk v2 `fields=["*"]` dan `attach_expanded_links`; DEV-18 untuk header `Allow`. Harness: opsi `unordered_keys` untuk objek dan `headers.allow` dibandingkan sebagai himpunan (S4). Skenario tidak menghindari `*` diam-diam: memakai `unordered_keys`. v1 dan `frappe.client.get_list` dengan `["*"]` tetap urutan meta yang persis (gaps C5) |
| M2-D12 | **`debug`**: Karat mengisi `_debug_messages` (v1) dan `debug` (v2) dengan teks SQL Karat sendiri (nilai disisipkan seperti mogrify) lalu `Execution time: <ms> ms`, hanya bila traceback diizinkan. DEV-19. Harness menyamarkan angka `Execution time`; langkah yang membandingkan teks SQL memakai `deviation: DEV-19` |
| M2-D13 | **Fixture v2** (bila U1 disetujui): satu revisi `karat_fixtures` lewat prosedur 10 langkah infra.md 5.3 di satu jendela eksklusif (S2). Isi: gabungan infra.md 5.3 (`KT Types`, `KT Tree` tanpa controller NestedSet, `KT Owned`, child `KT Types Tag`, seed `kt-m2-*`, `ktt-*`, KT Parent/Child, KT Submittable draft/submitted/cancelled/amended, KT Series, KT Single terisi, KT Tree, KT Owned), perm.md 7.7 (DocShare KT Owned ke `user_limited` dan `everyone`, Custom DocPerm KT Series, UP `applicable_for = KT Parent` dan `is_default`), auth.md 5.4 (API key `user_limited`, Website User, user nonaktif, `encryption_key` tetap via `bench set-config`), meta.md (fieldtype yang hilang dimasukkan ke `KT Types` kecuali `Long Int`; satu field `mask=1`, field permlevel 2), dan `KT Public` (DocPerm Guest read, 3 seed; gaps G3). Seed tidak menyentuh `kt-simple-seed-1..3`, user uji, password, maupun UP yang ada. Workflow, Client Script, Print Format, Kanban Board tidak ditambah (M5/M6) |
| M2-D14 | **Suite**: satu skenario = satu file YAML di `scenarios/read/**` (rekursif) dengan `milestone` ≤ M2. Minimal 150 file, minimal 100 di antaranya tulisan tangan (U5). Tata letak subdirektori dan pemiliknya di bagian 5; skenario M1 di `read/` datar tetap di tempatnya. Semua langkah dibatasi data stabil (`kt-simple-seed-%`, `kt-m2-%`, `ktt-%`, DocType inti). `scenarios/auth/` wajib lulus tetapi tidak dihitung. Gerbang CI dinaikkan ke `KARAT_MILESTONE=M2` di S15 |
| M2-D15 | **Property test**: `karat-difftest --property N [--seed HEX]`, `proptest::test_runner::TestRunner` dengan RNG ChaCha dan seed tetap yang selalu dicetak; spesifikasi `scenarios/property/filters.yaml`; empat endpoint (`frappe.client.get_list`, `reportview.get`, `/api/resource` lewat `QUERY` JSON, `/api/v2/document`) × tiga user; `order_by` selalu deterministik (+ `name asc`); tanpa `NOW()`, tanpa `*` di v2; timespan dilewati di sekitar tengah malam Asia/Jakarta. Kasus non-200 di oracle = tidak sah: WARN bila > 5%, gagal bila > 20%. Jalan di tahap CI difftest tepat setelah pemulihan, sebelum skenario; self-check 200 kasus oracle vs oracle, gerbang 1.000 kasus oracle vs Karat. Kasus gagal dicetak sebagai langkah YAML siap ditempel (gaps C9, C10) |
| M2-D16 | **Hook permission M2**: port Rust untuk `has_permission`/`permission_query_conditions` User, Notification Log, Kanban Board, ToDo, Note (semantik tolak-kecuali-`true`, dipanggil terbalik, argumen disaring). Path lain di manifest hook → D-4 (stub S-PERM-01, milestone per DocType M4–M6). Server Script tipe Permission Query yang aktif untuk DocType yang di-query → D-4 (S-PERM-02), bukan diabaikan. D-5 diperluas dengan area `PERM` |
| M2-D17 | **Activity Log dan IP**: Activity Log ditulis lewat `AuthEvents` (controller kecil di `karat-doc`), aturan commit auth.md 2.4. Harness tidak memalsukan `X-Forwarded-For`; kolom IP (`sessiondata.session_ip`, `tabUser.last_ip`, Activity Log `ip_address`) dikecualikan dari `db_check` lewat `columns`; `restrict_ip` diuji di uji DB |
| M2-D18 | **Sisa S-AUTH-04 dan Authorization**: 2FA → S-AUTH-11 (M7, SPEC); Bearer dengan baris `OAuth Bearer Token` → S-AUTH-12 (M7); aksi auth ber-email (`force_user_to_reset_password` yang terpicu, `notify_admin_access_to_system_manager` dengan flag) → S-AUTH-13 (M6), `complete_prefilled_setup` saat setup belum selesai → S-AUTH-13 (M5). Semua fail-closed D-4 (gaps C8) |
| M2-D19 | **`encryption_key`**: Karat hanya membaca dari config site; bila tidak ada, dekripsi dianggap gagal (pesan seperti upstream) dan config tidak pernah ditulis (DEV-21). Enkripsi Password umum tetap FR-AUTH-6 (M5) |
| M2-D20 | **Karakter URI mentah** (`"`, `{`, `}`, `\|`, `^`, backtick) yang ditolak hyper dengan 400 tanpa body dicatat DEV-20 (transport, setara DEV-10). Harness dan generator selalu meng-encode (gaps G2) |
| M2-D21 | **Kerja paralel**: kepemilikan file per tahap (bagian 3), nomor DEV dan stub dialokasikan di bagian 4–6, aturan file bersama di bagian 8. Port dev dan DB pribadi per tahap: `181NN` dan `karat_m2sNN` (NN = nomor tahap, dua digit) |

## 3. Tahap

### 3.1 Ringkasan

Ukuran: **S** < 500 baris produksi, **M** 500–1.500, **L** 1.500–2.500, **XL** > 2.500 (uji dan YAML tidak dihitung).

| ID | Judul | Gelombang | Ukuran | Bergantung pada | Paralel dengan |
| --- | --- | --- | --- | --- | --- |
| S1 | Kontrak M2 dan model meta murni | 1 | M | keputusan bagian 1–2 | S2 |
| S2 | Fixture v2 dan snapshot v2 (jendela eksklusif oracle) | 1 | M | U1 | S1 |
| S3 | Redis milik Karat, dependency M2, harness skrip | 2 | M | S1, S2 | S4, S5, S8 |
| S4 | Fitur harness difftest | 2 | S | S1 | S3, S5, S8 |
| S5 | Mesin query: fondasi (async, AST, join, error MySQLdb, eksekusi, konsumsi plan) | 2 | L | S1 | S3, S4, S8 |
| S6 | Mesin query: fields, fungsi, agregat, ChildQuery, order/group, reportview | 3 | L | S5 | S7, S10, S12, S13 |
| S7 | Mesin query: filter, operator, tanggal, nested set, utilitas DB, savepoint | 3 | L | S5 | S6, S10, S12, S13 |
| S8 | `karat-perm` inti, hook permission, `PermBridge` | 2 | XL | S1 | S3, S4, S5 |
| S9 | Integrasi permission jalur baca (Desk, dokumen, meta) | 4 | M | S6, S7, S8, S13 | S11 |
| S10 | Property test dan generator matriks | 3 | M | S2, S3, S4 | S6, S7, S12, S13 |
| S11 | Router werkzeug, REST v1/v2, `frappe.client` baca | 4 | XL | S5, S6, S7, S8 | S9 |
| S12 | Auth lengkap dan sesi di Redis | 3 | L | S1, S3, S8 | S6, S7, S10, S13 |
| S13 | State Redis non-auth, invalidasi, boot cache, `timezone_info` | 3 | L | S1, S3 | S6, S7, S10, S12 |
| S14 | Suite `read/` ≥ 150, skenario dibangkitkan, property 1.000 kasus | 5 | M | S6, S7, S9, S10, S11, S12, S13 | — |
| S15 | Integrasi dan penutupan M2 | 6 | S | S14 | — |

Gelombang 1 butuh 2 agen (S2 memakai oracle secara eksklusif; S1 tidak menyentuh oracle). Gelombang 2: 4 agen.
Gelombang 3: 5 agen. Gelombang 4: 2 agen (S11 boleh mulai bagian router, v2 RPC, dan `ParamType::Union` di
gelombang 3 bila ada agen kosong, karena bagian itu hanya menyentuh `karat-http`). Gelombang 5–6: 1 agen.

### 3.2 Rincian tahap

Setiap tahap mengikuti alur CLAUDE.md (skenario dulu: lulus self-check oracle, gagal di Karat; lalu kode; lalu unit
test), berakhir dengan `make check` dan `cargo deny check` hijau, skenario miliknya hijau oracle vs Karat dengan DB
pribadi (`DIFFTEST_RESTORE=karat` atau `--karat-url` ke port tahap), baris stub miliknya diperbarui, dan commit per
FR yang menyebut ID FR dan `path:fungsi` upstream. "Pemilik" berarti hanya tahap itu yang mengedit path tersebut
selama gelombangnya; tahap lain yang perlu perubahan di sana meminta lewat orchestrator.

#### S1 Kontrak M2 dan model meta murni (M)

- Tulis `docs/m2/decisions.md` (keputusan bagian 2 yang diterima) dan `docs/m2/interfaces.md` (signature semua
  antarmuka baru; gaps G4).
- `karat-core`: modul `model` (konsolidasi konstanta `frappe.model`: display/numeric/float_like/datetime/attachment
  fieldtypes, `data_field_options`, `optional_fields`, `core_doctypes_list`, `log_types`, `std_fields`,
  `DEFAULT_FIELD_LABELS`; pindahkan dari `karat-core/src/meta.rs`, `karat-db/src/query/mod.rs`
  (`OPTIONAL_FIELDS`, `MODEL_CORE_DOCTYPES`), `karat-desk/src/boot/query.rs`; `QUERY_CORE_DOCTYPES` tetap terpisah);
  helper murni `DocMeta` meta.md 2.3 (`link_fields`, `dynamic_link_fields`, `select_fields`, `search_fields`,
  `title_field`, `list_fields`, `high_permlevel_fields`, `fieldnames_with_value`, `permissions_for(parent)`,
  `permlevel_access(ptype, roles, parent)` dengan `Option<i64>`, `masked_fields(access)`, `is_nested_set`,
  `label`) dan `get_default_df`; `valid_columns` special doctype dari `table_columns` tanpa `_comments` (77 → 89 untuk
  DocType); `FrappeError.doctype`; `ExcType` baru: `ImportError` (builtins), kelas MySQLdb (`OperationalError`,
  `ProgrammingError`, `IntegrityError`, `DataError` MySQLdb terpisah dari `frappe.DataError`, `InternalError`),
  `IndexError`, `DiscoveryCacheUnavailable` (503); varian error HTTP werkzeug (`NotFound` HTML dengan deskripsi).
- `karat-http`: trait `PermBridge`, `AuthEvents`, slot `Registry::{perm_bridge, auth_events}`, tipe `Endpoint` dan
  `ApiHandler` + slot `Registry::api_endpoint` (tanpa router), `MethodCaller` di `ctx.ext` (signature).
- `karat-db::query`: `env.rs` (trait `QueryEnv`, `QueryPermission`), `plan.rs` (`PermPlan`, `DocPlan`, `PermCond`,
  `MaskedField`) tanpa konsumen.
- `karat-meta`: `is_reserved` = `RESERVED_KEYWORDS` lengkap, `cast("Time", ""/None)` → `timedelta(0)`, cache meta
  menyimpan meta sebelum `load_dashboard` (tanpa `added`, gaps V14), Property Setter level DocType pada properti
  child table: port (list kosong untuk falsy, `TypeError`/`ValueError` 500 untuk lainnya) atau stub S-META-09.
- Uji: golden helper 22 DocType dan konstanta (pembangkit console 0-tulis meta.md 7.6), unit `cast`, `is_reserved`.
- Pemilik: `crates/karat-core/src/{model.rs,meta.rs,error.rs,lib.rs}`, `crates/karat-http/src/{bridge.rs,lib.rs}`
  (slot di `registry.rs` hanya penambahan field/method), `crates/karat-db/src/query/{env.rs,plan.rs}`,
  `crates/karat-meta/src/{loader.rs,cast.rs,lib.rs}`, `crates/karat-meta/tests/`, `crates/karat-core/tests/`,
  `crates/karat-desk/src/boot/query.rs` (impor konstanta saja), `docs/m2/{decisions.md,interfaces.md}`.
- Port/DB: 18101, `karat_m2s01`. Stub: S-META-09 (baru) bila tidak di-port. FR: FR-META-1/2/4.

#### S2 Fixture v2 dan snapshot v2 (M, jendela eksklusif oracle)

- Hanya setelah U1. Isi sesuai M2-D13; prosedur infra.md 5.3 langkah 1–10 (commit fixture, `restore_oracle`, `make
  oracle-up` lapis fixture, `bench migrate`, verifikasi `fixtures/verify-v2.sql`, `FORCE=1 scripts/snapshot.sh`,
  `scripts/record-boot.sh` dan bila perlu `record-page-desktop.sh`, `FORCE=1 scripts/karat-env.sh`, `scripts/ci.sh
  full`, satu commit). Seed idempoten (`after_install` + patch `seed_v2`), `creation` unik per baris, nama di luar
  pola `kt-simple-seed-%`, NULL lewat `db_set`.
- Orchestrator mengumumkan awal dan akhir jendela; tahap lain di gelombang 1 tidak memakai oracle. Setelah jendela,
  semua agen menjalankan ulang `FORCE=1 KARAT_DB=<db> KARAT_SITES_DIR=<dir> scripts/karat-env.sh`.
- Pemilik: `oracle/apps/karat_fixtures/**`, `fixtures/snapshot.sql.gz`, `fixtures/verify-v2.sql`,
  `crates/karat-desk/data/boot-*.json` dan data guard (hasil rekam), `docs/difftest.md` (tabel fixture),
  `CLAUDE.md` (baris DocType uji dan user uji).
- Bila U1 ditolak: rencana B (seed REST ke DocType KT yang ada sebagai Administrator, snapshot ulang tanpa restart
  container); tahap lain menyesuaikan skenario ke data itu.

#### S3 Redis milik Karat, dependency M2, harness skrip (M)

- M2-D1, M2-D2, M2-D3 (sisi Redis), M2-D5. `scripts/redis/compose.yaml`, `Makefile` (`redis-up`, `redis-down`),
  `scripts/harness.sh` (`ensure_karat_redis`, `flush_karat_redis DB` dengan guard nama DB dan URL 6320),
  `scripts/karat-env.sh` (`redis_cache`, salin `encryption_key` dari config oracle bila ada, penanda `var/apps/.tag` =
  tag + hash fixture), `scripts/difftest.sh` dan `scripts/e2e-karat.sh` (flush setelah pemulihan),
  `scripts/ci.sh` (`make redis-up`, `PING` sebagai syarat tahap difftest/e2e, ekspor `KARAT_TEST_REDIS`).
- `karat-core::cache` (trait, fasad, backend memori, epochs) dan `Site.{cache,epochs}`; `karat-db::cache` (backend
  Redis fail-open, registri klien per URL, bus pub/sub dengan reconnect); `karat-db/src/sites.rs` membuat `SiteCache`
  per site dan membaca ulang config bila umur > 60 detik (bagian config S-HTTP-14); WARN `karat serve` bila Redis
  tidak terjangkau.
- Dependency: `redis`, `proptest`, Fernet (M2-D5) sekaligus; `docs/deps.md`, `deny.toml`, `Cargo.lock`.
- Uji: unit backend memori (`make_key`, fail-open, `delete_pattern`), integrasi dengan `KARAT_TEST_REDIS` (prefix acak
  `karat_test_<pid>_<n>|`): flush per prefix tidak menyentuh prefix lain, reconnect pub/sub menaikkan epoch.
- Pemilik: `scripts/{redis/,harness.sh,karat-env.sh,difftest.sh,e2e-karat.sh,ci.sh}`, `Makefile`, `deny.toml`,
  `Cargo.toml` (workspace), `Cargo.lock`, `docs/deps.md`, `crates/karat-core/src/{cache.rs,site.rs}`,
  `crates/karat-db/src/{cache/,sites.rs,lib.rs}`, `crates/karat-db/Cargo.toml`, `crates/karat-cli/src/main.rs`
  (WARN Redis saja).
- Port/DB: 18103, `karat_m2s03`. Stub: bagian config S-HTTP-14. FR: FR-AUTH-2 (infrastruktur), FR-META-3
  (infrastruktur).

#### S4 Fitur harness difftest (S)

- Masker `errors[*].exception` (v2, DEV-1); normalisasi `Execution time: <MS>` di `_debug_messages` dan
  `debug[*].message`; `headers.allow` sebagai himpunan; opsi langkah `unordered_keys: [<path objek>]`; langkah `HEAD`
  (body kosong di kedua sisi); path virtual `error_shape` (ADR 0002: status, `exc_type`, kelas di `exception`, daftar
  key body, jumlah `_server_messages`/`errors`); `$keys` untuk `errors[0]`; penghitung file `read/**` per milestone di
  laporan; `--check` memeriksa rujukan `deviation` baru (DEV-18..DEV-23).
- Uji: unit `normalize.rs`/`diff.rs` untuk setiap opsi baru.
- Pemilik: `crates/karat-difftest/src/{normalize.rs,diff.rs,path.rs,scenario.rs,report.rs,runner.rs}`,
  `docs/difftest.md` (bagian format dan normalisasi).

#### S5 Mesin query: fondasi (L)

- Refactor `get_query`/`DatabaseQuery::execute` ke async `QueryEnv` tanpa perubahan perilaku (skenario M1 tetap
  hijau); `QueryEnv` untuk `Ctx` diimplementasikan di `karat-meta` (meta + `table_columns`) dengan bagian `perm`
  diisi pemanggil.
- AST (`Term`, `Criterion`, `Join`) dan registri join: `DynamicTableField::parse`, `ChildTableField`
  (dengan/tanpa `parentfield`), `LinkTableField` alias `tab_<DT>_<n>` dikunci per `(doctype, link_fieldname)`, join
  pertama menang (`is_joined`), namespace kolom hanya bila ada join.
- `mysqldb.rs`: pemetaan `DbError` → kelas MySQLdb (M2-D8), allowlist kolom + tiruan 1054 MariaDB 11.8 + uji DB
  pembanding teks; `TableMissing` → `ProgrammingError ('DocType', X)`; `IndexError`.
- `exec.rs`: `pluck` (kolom pertama), `as_list`, `update`, `run`, `with_comment_count`, `_name_field_injected` (417
  dengan distinct/group/agregat), hook label ekspresi (diisi S6), masking hasil (CORE_DOCTYPES dikecualikan).
- Konsumsi plan: `check_select_permission` dari plan (403 "Insufficient Permission for <strong>X</strong>"),
  `add_permission_conditions` (`PermCond` → satu `Condition` berkurung, `AND` setelah filters/or_filters;
  `INNER JOIN tab<parent>` untuk child dengan parent bukan Single; kondisi `ON` untuk tabel link). Diuji dengan
  `PermPlan` buatan tangan dari SQL perm.md bagian 4.
- `debug` (M2-D12): kumpulkan teks SQL Karat + waktu eksekusi.
- Pemilik: `crates/karat-db/src/query/{engine.rs,ast.rs,dynamic.rs,exec.rs,mysqldb.rs,perm.rs,list.rs,mod.rs,py.rs}`,
  `crates/karat-db/src/{lib.rs,decode.rs}`, `crates/karat-db/tests/query_db.rs`, implementasi `QueryEnv` di
  `crates/karat-meta/src/query_env.rs` (baru).
- Port/DB: 18105, `karat_m2s05`. Stub: S-QUERY-01 sisi mesin (penghapusan final di S9), bagian S-QUERY-02 untuk tabel
  tidak ada, `pluck`/`as_list`/`debug`/`update`/`run`. DEV-19. FR: FR-DB-1, FR-DB-4, FR-PERM-5 (mesin).

#### S6 Mesin query: fields, fungsi, agregat, ChildQuery, order/group, reportview (L)

- `fields.rs` semua bentuk query.md 2.3 (string berkoma, alias, backtick, digit, `*`, `a.b`); `functions.rs`
  `SQLFunctionParser` (17 fungsi, `ADD/SUB/MUL/DIV`, validasi argumen dan alias dengan pesan 417 persis; `EXTRACT`
  mengikuti urutan upstream sehingga lewat HTTP menjadi 403, gaps C6); `labels.rs` renderer label pypika subset
  (`coalesce(`, kurung aritmetika, escape mysqlclient, namespace saat join; query.md 7.3); ChildQuery +
  `execute_child_queries`; `apply_field_permissions` (select/read, child/link, `*` dari urutan `DocPlan.permitted`,
  semua terbuang → `SELECT name`); ORDER BY/GROUP BY (arah default per mode, alias fungsi, link/child, digit,
  sentinel meta, `sort_field` berkoma).
- `karat-desk/src/reportview.rs`: `setup_group_by` (`_aggregate_column`), `validate_fields` bertitik/child
  (`get_parenttype_and_fieldname` termasuk bug `AttributeError`), refactor publik `clean_params`, `validate_args`,
  `get_count_from_form` (dipakai S11), `get_count` dengan `run`/`ignore_ddl`.
- Skenario: `read/fields/`, `read/agg/`, `read/order/`, `read/child/` (bagian 5).
- Pemilik: `crates/karat-db/src/query/{fields.rs,functions.rs,labels.rs,child_query.rs,order.rs}`,
  `crates/karat-desk/src/reportview.rs`, `scenarios/read/{fields,agg,order,child}/`.
- Port/DB: 18106, `karat_m2s06`. Stub: S-QUERY-02 (field), S-QUERY-03 dipersempit. DEV-14 (bagian Engine), DEV-23.
  FR: FR-DB-1, FR-DB-2, FR-DB-5.

#### S7 Mesin query: filter, operator, tanggal, nested set, utilitas DB, savepoint (L)

- `filters.rs`: semua bentuk query.md 2.4 (skalar, dict, list 2/3/4/5, list nama, bersarang kiri-ke-kanan dengan dua
  pesan dan `repr` Python, `or_filters`), seluruh `OPERATOR_MAP` (regex/ilike dibiarkan gagal 1064 di MariaDB,
  aritmetika sebagai kondisi, quirk `between`/`in`/`not in`/`>` dengan `[]`, `is set`), IFNULL compat termasuk quirk
  backtick dan link/child, `_assign`/`_liked_by`, child otomatis kecuali CORE_DOCTYPES, filter link,
  `check_filter_field_permission` dari `DocPlan.filterable` (pesan child select-only).
- `dates.rs`: `get_timespan_date_range` (25 nilai), `get_date_range`, `get_between_date_filter` (hari ini),
  `convert_type_for_between_filters` (ISO; non-ISO → S-QUERY-05). `nested.rs`: lima operator, query `lft/rgt` lewat
  `env.tx()` saat build.
- `dbutil.rs`: `get_value`/`get_values` (cabang Single dan bugnya), `get_values_from_single` (urutan baris
  `tabSingles`), `get_singles_dict(cast)`, `get_single_value` (`cast` + 417), `exists`, `count` (`SELECT DISTINCT
  COUNT(*)`), `a_row_exists`, `set_value`, `set_single_value` (+ invalidasi Single lewat epochs S3), `delete`;
  `karat-core/src/tx.rs`: `value_cache` per transaksi, `savepoint`/`rollback_to`/`release_savepoint` (nama `^\w+$`).
- Skenario: `read/filter_shape/` (bagian 5).
- Pemilik: `crates/karat-db/src/query/{filters.rs,dates.rs,nested.rs,dbutil.rs}`, `crates/karat-core/src/tx.rs`,
  `scenarios/read/filter_shape/`.
- Port/DB: 18107, `karat_m2s07`. Stub: S-QUERY-02 (filter) dihapus bersama S6; baru S-QUERY-05, S-QUERY-06. DEV-23.
  FR: FR-DB-3, FR-DB-6, FR-DB-7.

#### S8 `karat-perm` inti, hook permission, `PermBridge` (XL)

- Modul perm.md 7.2: `roles` (dipindah dari `karat-desk/src/boot/user.rs`, Has Role otomatis diabaikan), `rights`
  (ptype map, `allow_everything`), `role` (`RolePerms` dengan `if_owner`, urutan key), `user_perm`
  (`get_user_permissions` dengan turunan nested set ber-bool, `filter_allowed_docs_for_doctype`,
  `has_user_permission` langkah 1/2, `get_user_default`, `not_in_user_permission` dengan quirk `unscrub`), `share`,
  `check` (`has_permission` semua ptype, child, Single, `get_doc_permissions` tanpa share, hook dipanggil terbalik),
  `errors` (`check_doctype_permission` dengan pengosongan `message_log` dan `disable_traceback`,
  `has_permission_or_throw`, `check_permission` + `_handle_permission_failure`, semantik `PermLog`), `fields`
  (`permlevel_access`, `permitted_fields` read/select termasuk `name` ganda, `filterable_fields`, `masked_fields`,
  `mask_field_value`, `apply_fieldlevel_read_permissions` yang membuang key dari `Document.fields`), `query`
  (pembangun `PermPlan`/`DocPlan`/`PermCond`: `requires_owner_constraint` menggantikan UP, UP strict/non-strict,
  `reference_doctype`, `ignore_user_permissions`, hook, share `OR`), `cache` per request di `ctx.ext`, `boot`
  (`build_permissions`, `PermLists`), `check_app_permission`, `only_for`.
- Registri hook di `karat-sdk` (tipe `HasPermissionHook`, `QueryConditionHook`) dan port User, Notification Log, Kanban
  Board, ToDo, Note; path manifest tanpa implementasi → D-4 (S-PERM-01); Server Script Permission Query aktif → D-4
  (S-PERM-02).
- `PermBridge` (implementasi `check_doctype_permission`, `list_values` untuk kanban).
- Uji: unit dari data [K]/[O] perm.md (S1–S10, pesan, urutan key), `crates/karat-perm/tests/perm_db.rs` (roles empat
  user, `get_user_permissions` `user_perm`, 17 list boot sebagai himpunan, rencana query dijalankan ke DB snapshot).
- Pemilik: `crates/karat-perm/**`, `crates/karat-sdk/src/{perm_hooks.rs,lib.rs}`.
- Port/DB: 18108, `karat_m2s08`. Stub baru: S-PERM-01, S-PERM-02. FR: FR-PERM-1..7.

#### S9 Integrasi permission jalur baca (M)

- `karat-desk/src/reportview.rs`: hapus guard Administrator, `validate_fields` membuang field permlevel tinggi,
  `fields *` lewat `karat_perm::fields::permitted_fields`, hapus `guard_permission_query_hook` (setelah S6).
- `karat-desk/src/form/{load.rs,docinfo.rs}`, `form_load.rs`: `getdoc` (tidak ada → `check_doctype_permission` +
  `clear_last_message` + `[]`; ada → `check_permission(read)`, `apply_fieldlevel_read_permissions`, link titles),
  `docinfo.permissions` = `get_doc_permissions`, `docinfo.shared` = `share::get_users`.
- `karat-desk/src/boot/user.rs` memakai `karat-perm` (S-BOOT-20; terverifikasi lewat uji DB karena boot
  non-Administrator masih tertahan S-BOOT-01); `misc/session_defaults.rs` (S-MISC-01 bagian UP), `misc/desk_page.rs`
  (`DoesNotExistError` ber-`doctype: "Page"`), `misc/notification_log.rs` (hook).
- `karat-doc/src/{save.rs,defaults.rs,load.rs}`: `has_permission` nyata untuk create/write, `not_in_user_permission`,
  `DoesNotExistError` ber-`doctype`; `savedocs` non-Administrator tetap stub sempit sampai M3
  (`validate_higher_perm_levels`, S-DOC-02 dipersempit).
- `karat-meta/src/form.rs` dan `get_meta_bundle`: `masked_fields` per user dengan `parenttype` induk (S-META-03),
  `__kanban_column_fields` lewat `PermBridge::list_values` (S-META-04).
- `karat-cli/src/main.rs`: registrasi `PermBridge`.
- Skenario: `read/perm/` (19 file perm.md 7.8 tanpa fixture + 10 setelah fixture), `read/meta/getdoctype_user_*`;
  `read/as_user_limited`, `read/as_user_perm` lulus.
- Pemilik: `crates/karat-desk/src/{reportview.rs,form/,form_load.rs,boot/user.rs,misc/}`,
  `crates/karat-doc/src/{save.rs,defaults.rs,load.rs}`, `crates/karat-meta/src/form.rs` (dan `get_meta_bundle` di
  `lib.rs`), `crates/karat-cli/src/main.rs` (baris registrasi), `scenarios/read/perm/`.
- Port/DB: 18109, `karat_m2s09`. Stub dihapus: S-QUERY-01, S-META-03, S-META-04, S-BOOT-20; dipersempit: S-DOC-02,
  S-MISC-01, S-QUERY-03 (bagian hook), S-DOC-10 (bagian hook `has_permission`). FR: FR-PERM-1..7 (integrasi).

#### S10 Property test dan generator matriks (M)

- M2-D15: `crates/karat-difftest/src/property.rs` (katalog meta dan nilai dari DB, strategi user × endpoint × filter ×
  `or_filters` × fields × `order_by` × paging, pembanding sama dengan difftest, shrinking, cetak YAML),
  `scenarios/property/filters.yaml`, mode `--property`.
- Generator `karat-difftest gen` dan `gen --check` (spesifikasi `crates/karat-difftest/matrix/read-filter.yaml` →
  `scenarios/read/filter/<op>_<fieldtype>[_<user>].yaml`, kepala `# DIHASILKAN: karat-difftest gen; jangan diedit`);
  tiga jalur per file (`reportview.get`, `frappe.client.get_list`, `/api/resource`).
- Self-check generator dan property (oracle vs oracle, `--repeat 2`) sebelum ada Karat yang lulus.
- Langkah CI ditambahkan ke `scripts/ci.sh` setelah S3 selesai (koordinasi pemilik).
- Pemilik: `crates/karat-difftest/src/{property.rs,gen.rs,main.rs}`, `crates/karat-difftest/matrix/`,
  `crates/karat-difftest/Cargo.toml`, `scenarios/property/`, `scenarios/read/filter/`.
- Port/DB: 18110, `karat_m2s10`.

#### S11 Router werkzeug, REST v1/v2, `frappe.client` baca (XL)

- `karat-http/src/api/` (baru): `route.rs` matcher werkzeug 3.1.9 dan tabel rule v1/v2 sebagai data (api.md 7.2),
  `v2_rpc.rs` (`frappe.get_attr` tanpa shorthand, "Failed to get method X with Y"); `pipeline.rs:api_handle` baru,
  `handle_exception` dengan `handle_does_not_exist_error` lewat `PermBridge` (S-MISC-03 bagian http);
  `response.rs` tautan v2 `None == None` (gaps V10); `werkzeug.rs` 405 + `Allow` (DEV-18) dan `NotFound` HTML dari
  endpoint; `registry.rs` `ParamType::Union(&[Atom])` dengan teks pydantic persis, `MethodSpec::call` posisional +
  kwargs (`got multiple values` setelah validasi tipe), `call_method` (`frappe.call` tanpa cek whitelist).
- `karat-desk/src/client.rs`: `get_list`, `get_count`, `get`, `get_value`, `get_single_value`, `has_permission`,
  `get_doc_permissions`, `get_time_zone`, `is_document_amended` dengan semua kuirk api.md 2.11–2.17.
  `karat-desk/src/rest/`: `v1.rs` (`document_list`, `read_doc`, `expand_links`), `v2.rs` (`document_list` mode qb,
  `has_next_page` sebelum `data`, `read_doc`, `copy_doc`, `get_meta` dengan `only_for("All")`, `count`,
  `/method/<doctype>/<m>`), `expand.rs` (`attach_expanded_links`, DEV-14). `karat-doc/src/copy.rs`
  (`copy_doc`, `get_doc_by_filters`).
- Stub baru S-HTTP-16..20; DEV-15 bagian union `name` dicabut setelah `ParamType::Union`; DEV-20 (karakter URI).
- Skenario: `read/rest_v1/`, `read/rest_v2/`, `read/client/`, `read/paging/`, `read/guest/`,
  `read/meta/v2_meta*`.
- Pemilik: `crates/karat-http/src/{api/,pipeline.rs,response.rs,registry.rs,werkzeug.rs,lib.rs}`,
  `crates/karat-desk/src/{client.rs,rest/,lib.rs}`, `crates/karat-doc/src/copy.rs`, `crates/karat-cli/src/main.rs`
  (baris registrasi), `scenarios/read/{rest_v1,rest_v2,client,paging,guest}/`, `scenarios/read/meta/v2_*`.
- Port/DB: 18111, `karat_m2s11`. Stub dihapus/dipersempit: S-HTTP-09, S-HTTP-10, S-HTTP-02 (menyempit), S-MISC-03
  (bagian http). FR: FR-API-1..5 (baca).

#### S12 Auth lengkap dan sesi di Redis (L)

- Sesi ke hash Redis `<db>|session` (field `sha256(sid)`, nilai `as_json_compact`, tanpa TTL) + `clear_user_cache`
  saat login (S-AUTH-10 dipersempit ke scheduler M5).
- `validate_auth` (auth.md 7.4; S-AUTH-07): split byte satu spasi, `Bearer` lookup (tidak ada → no-op), `token`/`Basic`
  dengan base64 gaya Python (`b64.rs`), 401/400 persis, `OPTIONS`, `set_user`, update `last_active`/`last_ip` setelah
  respons, `Frappe-Authorization-Source`; dekripsi Fernet (`crypto.rs`, DEV-21).
- Activity Log (S-AUTH-01): `AuthEvents` diimplementasikan `karat-doc/src/activity_log.rs` (controller kecil), feed
  login/logout/gagal/kedaluwarsa/sesi lain, aturan commit auth.md 2.4.
- Runner hook login (S-AUTH-02): `_get_unseen_notes` (tulis `unseen_notes::<user saat itu>`, bug upstream ditiru),
  `login_feed`, `notify_admin_access_to_system_manager`, `complete_prefilled_setup`, `clear_session_defaults`.
- `restrict_ip`, `deny_multiple_sessions`/`clear_sessions` (S-AUTH-04 dipersempit; S-AUTH-11/12/13 baru).
- `home_page` lengkap (S-AUTH-05) dengan `get_roles` dari karat-perm; `www` `get_home_page` user login (S-WWW-08);
  `get_apps` + `check_app_permission` (S-WWW-06).
- `needs_update`, `hash_default` pbkdf2 29000, `update_password` (S-AUTH-08); DEV-7 diperbarui.
- Skenario: `scenarios/auth/` (auth.md 7.6: `login_users` = acceptance butir 3, `login_user_failures`,
  `login_get_rollback`, `authorization_*`, `logout_variants`, `session_unknown_users`, `session_two_logins`,
  `session_reuse`; `api_key_valid`, `login_website_user`, `login_disabled_user` setelah fixture v2) dan
  `read/token/`. Login gagal dibatasi dan selalu diakhiri login sukses (tracker IP bersama oracle).
- Pemilik: `crates/karat-auth/**`, `crates/karat-doc/src/activity_log.rs`,
  `crates/karat-desk/src/www/{settings.rs,mod.rs,login.rs}`, `crates/karat-cli/src/main.rs` (baris registrasi
  `AuthEvents`), `scenarios/auth/`, `scenarios/read/token/`.
- Port/DB: 18112, `karat_m2s12`. FR: FR-AUTH-1..5.

#### S13 State Redis non-auth, invalidasi, boot cache, `timezone_info` (L)

- `karat-meta`: `MetaCache`/`SchemaCache` membaca epochs; `clear_doctype_cache(ctx, dt)` (pola `*{dt}*` peka huruf,
  parent DocField/Custom Field Table, `reset_metadata_version`) yang mem-publish; `metadata_version` di Redis
  (S-BOOT-24); `_user_settings` di hash Redis (S-META-02 ditulis ulang, tetap M5).
- `karat-desk/src/boot`: cache `bootinfo` per user dengan kontrak urutan key infra.md 2.4 (S-BOOT-25), pesan "Redis
  cache server not running", `notes` dari `unseen_notes::<user>` (S-BOOT-23 sisi baca), `timezone_info` dari tabel
  `utils/momentjs.py` yang dibangkitkan ke `crates/karat-desk/data/momentjs.json` + uji drift sha256 terhadap
  `var/apps` (S-BOOT-15; gaps G1).
- `karat-desk/src/deferred_insert.rs`: `RPUSH <db>|insert_queue_for_<dt>` teks `py_json_dumps`, tanpa batas 10.000
  (S-MISC-04 dipersempit ke M5).
- `karat-db/src/{singles.rs,globals.rs}`: L1 + epochs (sisa S-HTTP-14). `karat-desk/src/www/{env.rs,assets.rs}`: muat
  ulang bila mtime atau epoch `Www`/`All` berubah (S-WWW-13).
- Uji integrasi dua `Sites` pada satu Redis (meta, Single, reconnect), `crates/karat-meta/tests/cache_redis.rs`; varian
  boot dari cache di `www/desk_boot` (Karat kini mengirim varian cache).
- Pemilik: `crates/karat-meta/src/{cache.rs,schema.rs,user_settings.rs}` (dan bagian cache `lib.rs`),
  `crates/karat-desk/src/{boot/keys.rs,boot/mod.rs,boot/momentjs.rs,deferred_insert.rs,www/env.rs,www/assets.rs}`,
  `crates/karat-desk/data/momentjs.json`, `crates/karat-db/src/{singles.rs,globals.rs}`, `crates/karat-meta/tests/`
  (berkas baru), `scenarios/read/state/` (mis. `user_settings_users`).
- Port/DB: 18113, `karat_m2s13`. DEV-22. FR: FR-META-3, FR-AUTH-2 (bagian boot).

#### S14 Suite `read/` ≥ 150, skenario dibangkitkan, property 1.000 kasus (M)

- Hitung file per subdirektori (bagian 5); isi kekurangan (`read/reportview/`, `read/meta/` dibangkitkan:
  `getdoctype_all_{1..4}`, `meta_v2_all` lewat `karat-difftest gen`), pastikan minimal 100 tulisan tangan.
- Self-check seluruh suite dengan `--repeat 2`; `make difftest` (pemulihan penuh) dengan `--milestone M2`; property
  test 1.000 kasus oracle vs Karat. Setiap kegagalan menjadi skenario baru, lalu diserahkan ke pemilik kode (lewat
  orchestrator) atau diperbaiki di tahap ini bila pemilik sudah selesai.
- Ukur waktu tahap CI difftest (gaps G7) dan catat di `docs/difftest.md`.
- Pemilik: `scenarios/read/{reportview,meta}/` (kecuali file S9/S11), `scenarios/property/` (data), `docs/difftest.md`
  (bagian suite M2).

#### S15 Integrasi dan penutupan M2 (S)

- `docs/stubs.md`: tidak ada lagi "M2" di kolom "Dihapus di"; tulis ulang S-HTTP-13 (M5) dan S-BOOT-22 (M4–M6) yang
  tidak punya bagian M2 terjangkau (gaps G11); cek dua arah komentar `// STUB` ↔ tabel.
- `docs/deviations.md`, `docs/upstream-map.md` (gaps G12), `CHANGELOG.md` (tabel FR M2), `CLAUDE.md` (status, port
  6320, Redis), `docs/m2/interfaces.md` final, `scripts/ci.sh` `KARAT_MILESTONE=M2`.
- `scripts/ci.sh full` untuk HEAD, laporan M2 (`docs/m2/report.md`: selesai, beda dari SPEC termasuk errata G8,
  pertanyaan), tanpa push.
- Pemilik: `docs/{stubs.md,deviations.md,upstream-map.md}`, `CHANGELOG.md`, `CLAUDE.md`, `scripts/ci.sh`
  (`KARAT_MILESTONE`), `docs/m2/report.md`.

## 4. Pemetaan stub M2 → tahap

30 baris `docs/stubs.md` yang kolom "Dihapus di"-nya memuat M2 (infra.md 5.4, dikoreksi gaps.md).

| Stub | Tahap | Hasil | Sisa dan milestone baru |
| --- | --- | --- | --- |
| S-HTTP-09 `/api/v2/*` D-4 | S11 | Dipersempit | Diganti S-HTTP-16..20 (baris lama dihapus) |
| S-HTTP-10 `/api/resource/*` D-4 | S11 | Dipersempit | Tulis dan `execute_doc_method` → S-HTTP-16/17 (M3) |
| S-HTTP-13 CORS, rate limit, monitor, logger, replica | S15 | Ditulis ulang | M5 (tidak ada bagian M2 terjangkau; gaps C15, G11) |
| S-HTTP-14 cache Single/OAuth/`installed_apps`/config | S3 (config TTL), S13 (Single, apps) | Dihapus | — |
| S-WWW-06 `get_apps` `add_to_apps_screen` | S12 (+ `check_app_permission` S8) | Dihapus | — |
| S-WWW-08 `get_home_page` user login | S12 | Dihapus | — |
| S-WWW-13 template dan `assets.json` per proses | S13 | Dihapus | — |
| S-BOOT-15 `timezone_info` | S13 | Dihapus (port data momentjs; data dipakai bila guard S-BOOT-01 lolos) | — |
| S-BOOT-20 `user.user_permissions` | S9 | Dihapus (uji DB) | — |
| S-BOOT-22 cabang boot | S15 | Ditulis ulang | M4–M6 (boot non-Administrator masih D-4) |
| S-BOOT-23 `notes` | S12 (tulis), S13 (baca) | Dihapus | — |
| S-BOOT-24 `metadata_version` | S13 | Dihapus | — |
| S-BOOT-25 cache `bootinfo` | S13 | Dihapus | — |
| S-META-01 cache meta | S13 | Dihapus | Pemanggil dari jalur tulis M3 (bukan stub: tidak ada jalur tulis M2) |
| S-META-03 `masked_fields` | S9 | Dihapus | — |
| S-META-04 kanban tanpa permission | S9 | Dihapus | — |
| S-QUERY-01 bypass permission query | S5 (mesin), S9 (hapus) | Dihapus | — |
| S-QUERY-02 bentuk query belum di-port | S5, S6, S7 | Dihapus | S-QUERY-04 (virtual, M7), S-QUERY-05 (tanggal non-ISO, M5), S-QUERY-06 (`filters_config`, saat app di-port) |
| S-QUERY-03 cabang reportview | S6, S9 | Dipersempit | `with_link_titles`, `sql_metadata` umum (M4), virtual (S-QUERY-04) |
| S-AUTH-01 Activity Log | S12 | Dihapus | — |
| S-AUTH-02 hook login | S12 | Dihapus | Path hook tak dikenal = D-4 umum D-12 |
| S-AUTH-04 2FA, reset paksa, `restrict_ip`, `deny_multiple_sessions` | S12 | Dihapus | S-AUTH-11 (2FA, M7), S-AUTH-13 (email M6, prefilled setup M5) |
| S-AUTH-05 home page login | S12 | Dihapus | — |
| S-AUTH-07 header `Authorization` | S12 | Dihapus | S-AUTH-12 (Bearer OAuth, M7) |
| S-AUTH-08 `needs_update` | S12 | Dihapus | — |
| S-AUTH-10 sesi in-process | S12 | Dipersempit | Scheduler `clear_expired_sessions` (M5) |
| S-MISC-01 Session Default | S9 | Dipersempit | Bahasa selain `en` (M7) |
| S-MISC-03 cabang `getpage` | S11 (handler), S9 (`doctype: "Page"`) | Dipersempit | Jinja/modul/virtual (M4) |
| S-MISC-04 antrean deferred insert | S13 | Dipersempit | `save_to_db` (M5) |
| S-DOC-02 bypass permission dokumen | S9 | Dipersempit | `validate_higher_perm_levels`, `savedocs` non-Administrator, default dokumen baru dari UP (M3) |

Stub baru yang dialokasikan (nomor final tetap mengikuti D-5; dicadangkan di sini supaya agen paralel tidak
bertabrakan):

| ID | Tahap | Perilaku D-4 | Dihapus di |
| --- | --- | --- | --- |
| S-HTTP-16 | S11 | Rute tulis v1 (POST/PUT/DELETE resource) dan v2 (POST/PATCH/PUT/DELETE document), routing nyata | M3 |
| S-HTTP-17 | S11 | `run_method` v1, `execute_doc_method` v2, `run_doc_method`: atribut tidak ada 404 HTML dan non-whitelisted 403 nyata, sisanya D-4 | M3 (Document), M6 (controller) |
| S-HTTP-18 | S11 | `/api/v2/discovery*`: `only_for(System User)` nyata, isi D-4 | M6 |
| S-HTTP-19 | S11 | `/api/v2/mcp` | U4 (non-goal atau M7) |
| S-HTTP-20 | S11 | `POST /api/v2/method/upload_file` | M4 (FR-API-7) |
| S-AUTH-11 | S12 | 2FA aktif untuk user | M7 |
| S-AUTH-12 | S12 | `Bearer` dengan baris `OAuth Bearer Token` yang ada | M7 |
| S-AUTH-13 | S12 | Aksi auth ber-email (reset paksa terpicu, notifikasi admin) dan `complete_prefilled_setup` saat setup belum selesai | M6 (email), M5 (setup) |
| S-QUERY-04 | S5 | DocType virtual (`controller.get_list/get_count`, v2 controller `get_list`) | M7 |
| S-QUERY-05 | S7 | Tanggal non-ISO di `between` (dateutil) | M5 |
| S-QUERY-06 | S7 | Hook `filters_config` di manifest | Saat app yang memakainya di-port |
| S-PERM-01 | S8 | Hook `has_permission`/`permission_query_conditions` frappe yang belum di-port (File, Communication, Contact, Address, Dashboard Chart, Number Card, Workflow Action, Prepared Report, ...) | M4–M6 per DocType |
| S-PERM-02 | S8 | Server Script tipe Permission Query aktif untuk DocType yang di-query | M6 (Q1) |
| S-META-09 | S1 | Property Setter level DocType untuk properti child table (bila tidak di-port) | M5 |

## 5. Tata letak suite `read/` dan pemilik skenario

| Direktori | Isi | Pemilik | Target file (dengan fixture v2) | Tanpa fixture v2 |
| --- | --- | --- | --- | --- |
| `read/` (datar, ada) | Skenario M1 dan M2 lama (`as_user_*`, `getpage_guest_not_found`, `lifecycle_type_errors`) | — | 29 | 29 |
| `read/fields/` | Bentuk field, fungsi, aritmetika, label, error, `as_dict` | S6 | 8 | 7 |
| `read/agg/` | Agregat, `group_by`, `aggregate_function`, label tanpa alias | S6 | 6 | 3 |
| `read/order/` | Urutan default (meta, `sort_field`, tanpa ORDER BY di API), eksplisit, error | S6 | 6 | 4 |
| `read/child/` | Field child, ChildQuery, filter child, KT Child dengan `parent` | S6 | 7 | 3 (DocType/DocField, Administrator) |
| `read/filter_shape/` | Bentuk filter, bersarang, `or_filters`, nilai, `_assign`, link, error | S7 | 10 | 9 |
| `read/filter/` | Matriks operator × fieldtype, varian `user_limited`/`user_perm` (dibangkitkan) | S10 | ≤ 40 | ±20 |
| `read/perm/` | Permission per user (perm.md 7.8) | S9 | 29 | 19 |
| `read/guest/` | Guest di reportview, form, `frappe.client`, v1, v2, `KT Public` | S11 | 5 | 4 |
| `read/rest_v1/` | v1 list, limit, fields, filters, order, `as_dict`, `expand`, read, routing | S11 | 10 | 9 |
| `read/rest_v2/` | v2 list, params, read, copy, count, method, doctype method, routing, error link | S11 | 12 | 11 |
| `read/client/` | `frappe.client.*` baca | S11 | 8 | 7 |
| `read/paging/` | Alias paging per endpoint, `has_next_page` | S11 | 4 | 4 |
| `read/meta/` | `getdoctype` per user (S9), v2 meta (S11), semua DocType dibangkitkan (S14) | S9, S11, S14 | 10 | 9 |
| `read/token/` | Token/Basic untuk baca | S12 | 4 | 0 |
| `read/state/` | `user_settings` per user, state Redis yang terlihat | S13 | 2 | 2 |
| `read/reportview/` | `get_list`/`get_count` varian, `get_group_by_count` bila di-port | S14 | 4 | 3 |
| **Jumlah** | | | **±194** | **±143** |

Kolom terakhir menunjukkan bahwa tanpa fixture v2 ambang 150 hanya tercapai dengan menambah file "isian" di DocType
inti, yang melemahkan suite (infra.md 5.3). Skenario `scenarios/auth/` (S12, ±12 file) dan perubahan `www/desk_boot`
(S13) tidak dihitung.

## 6. Alokasi deviasi

| ID | Tahap | Isi |
| --- | --- | --- |
| DEV-7 (diperbarui) | S12 | argon2 non-default di-hash ulang pbkdf2 setelah login (`needs_update`) |
| DEV-14 (diperluas) | S6, S11 | Urutan kolom `fields=["*"]` v2 dan `attach_expanded_links` = urutan meta (upstream `set`) |
| DEV-15 (sebagian dicabut) | S11 | Bagian `getdoc` `name` list/dict dicabut setelah `ParamType::Union` |
| DEV-23 (semula DEV-17; nomor itu dipakai SEC-5) | S4 (aturan), S5, S6, S7, S11 | ADR 0002 Tier B: teks pesan dari decoder `json`/`orjson`, pesan MariaDB yang memuat teks SQL (1064 `near ...`), `_debug_messages` "Syntax error in query" |
| DEV-18 | S11 | Urutan header `Allow` pada 405 werkzeug |
| DEV-19 | S5, S11 | Teks SQL `debug` (`_debug_messages` v1, `debug` v2) |
| DEV-20 | S11 | Karakter URI mentah ditolak hyper (400 tanpa body) |
| DEV-21 | S12 | `encryption_key` tidak ada: Karat tidak menulis config site |
| DEV-22 | S13 | Form meta (termasuk `__kanban_column_fields`) di-cache per proses, bukan L2 bersama; `added` tidak pernah bocor ke meta biasa |

## 7. Perkiraan ukuran

| Tahap | Produksi (baris) | Uji (baris) | Skenario baru (file) |
| --- | --- | --- | --- |
| S1 | 900 | 500 + golden | 0 |
| S2 | 350 Python + ±900 JSON + 80 SQL | — | 0 |
| S3 | 800–1.000 Rust + 150 shell | 400 | 0 |
| S4 | 350 | 250 | 0 |
| S5 | 1.300 | 600 | 0 (skenario M1 tetap hijau) |
| S6 | 1.600 | 800 | 27 |
| S7 | 1.500 | 900 | 10 |
| S8 | 2.300–2.900 | 1.100–1.400 | 0 (uji unit/DB) |
| S9 | 700–900 | 300 | 31 |
| S10 | 1.100–1.300 | 300 | ≤ 40 (dibangkitkan) |
| S11 | 2.800 | 1.600 | 39 |
| S12 | 1.400–1.950 | 1.000 | 12 `auth/` + 4 |
| S13 | 1.100–1.400 | 600 | 2 |
| S14 | — | — | ±10 + dibangkitkan |
| S15 | dokumen | — | 0 |
| **Total** | **±15–17 ribu** (dikurangi tumpang tindih catatan ±1,5 ribu) | **±8–9 ribu** | **±165 `read/` + ±12 `auth/`** |

Satu FR yang ternyata lebih dari 3× perkiraan di atas: berhenti dan tulis draft ADR (CLAUDE.md). Kandidat terbesar:
S8 (lapisan permission bertingkat), S11 (kesetaraan pydantic dan werkzeug), dan S5 (refactor async tanpa regresi).

## 8. Aturan kerja paralel

- **Mulai dari tree bersih.** Saat draft ini ditulis, agen perbaikan temuan review M1 sedang mengubah 29 file kode
  (antara lain `karat-db/src/{sites,singles,globals}.rs`, `karat-http/src/pipeline.rs`, `karat-desk/src/{reportview.rs,
  www/*}`, `karat-meta/src/form.rs`). Gelombang 1 dimulai setelah perubahan itu di-commit, supaya tabel kepemilikan di
  atas berlaku terhadap HEAD yang sama.
- **Satu working tree.** `git add` hanya path milik tahap; jangan `git add -A`. Bila sebuah file bersama perlu diubah
  di luar kepemilikan, ajukan ke orchestrator; perubahan kecil (satu baris registrasi, satu baris `mod`) boleh
  langsung dengan Edit hunk kecil dan di-stage per hunk seperti M1 (`handoff-wave1.md`).
- **File bersama**: `Cargo.lock`/`Cargo.toml` workspace hanya S3 (semua dependency M2 sekaligus); crate lain hanya
  menambah baris `x.workspace = true` di manifestnya sendiri dan meng-commit hunk lock miliknya. `docs/stubs.md` dan
  `docs/deviations.md`: setiap tahap hanya mengedit baris ID miliknya (bagian 4 dan 6); S15 memeriksa keseluruhan.
  `CHANGELOG.md`: hanya S15. `crates/karat-cli/src/main.rs`: hanya baris registrasi (S3, S9, S11, S12).
  `lib.rs` crate: hanya baris `mod`/`pub use` milik tahap.
- **Oracle**: hanya baca, kecuali dokumen KT Simple berjudul `research-`/`e2e-`. Jangan restart/rebuild/down oracle
  kecuali S2 dalam jendela yang diumumkan. Login gagal hanya pada `user_limited`, paling banyak beberapa per skenario,
  selalu diakhiri login sukses (tracker IP `10.0.2.1` bersama).
- **Redis**: hanya Redis Karat di 6320; jangan pernah menyentuh 6379, 6380, 11000, 13000; jangan `FLUSHALL`.
  Hapus hanya prefix DB sendiri.
- **Port dan DB**: tahap SNN memakai port `181NN` dan DB `karat_m2sNN` (M2-D21); 8020–8022, `karat_dev`,
  `karat_difftest` hanya untuk harness CI. Matikan proses sendiri sebelum selesai.
- **Uji yang memulihkan oracle** (`scripts/ci.sh full`, `make difftest` dengan pemulihan, `scripts/e2e-karat.sh`)
  hanya oleh S2, S14, dan S15, di saat tidak ada agen lain yang memakai oracle.
- **Disk**: cek `df -h /` sebelum build; bila sisa < 3 GB hapus `target/debug/incremental`. Tidak ada target dir atau
  salinan repo tambahan.
- **Build bersamaan**: agen paralel berbagi `target/`; tunggu kunci cargo, jangan membuat `CARGO_TARGET_DIR` lain.
- **Commit**: satu commit per FR atau kelompok skenario, menyebut ID FR dan `path:fungsi` upstream; tanpa baris
  atribusi alat; tanpa push (gate1 bagian 12).

## 9. Risiko rencana

| Risiko | Tanda | Respons |
| --- | --- | --- |
| U1 ditolak atau jendela oracle tertunda | S2 tidak jalan di gelombang 1 | Rencana B; tabel bagian 5 kolom "tanpa fixture v2"; laporkan acceptance butir 1 sebagai berisiko |
| Refactor async S5 meregresi M1 | Skenario M1 merah setelah S5 | S5 tidak boleh menggabung perubahan perilaku; commit refactor terpisah, `make difftest ARGS=--only read/` sebelum lanjut |
| S8 terlambat | Gelombang 4 menunggu | S11 mengerjakan jalur Administrator dulu (api.md 8); S9 menunggu |
| Konflik hunk di file bersama | `git diff` memuat hunk tahap lain | Stage per hunk; orchestrator menengahi |
| Waktu CI membengkak | Tahap difftest > 10 menit | `opt-level` pbkdf2/sha2/hmac di profil dev, property 200 kasus di self-check, ukur di S14 |
| Self-check merah karena urutan `set()` setelah restart oracle | Langkah `*` v2, `Allow`, `expand` beda | Fitur S4 (`unordered_keys`, `allow` himpunan) wajib selesai sebelum S11 menulis skenario |
