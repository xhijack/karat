# M2: kritik kelengkapan catatan riset dan celah

Pemeriksaan silang enam catatan riset M2 (`docs/m2/{perm,query,auth,api,meta,infra}.md`) terhadap SPEC "M2: baca
lengkap", `docs/stubs.md` (30 baris bermilestone M2), `docs/gate1.md` bagian 10 dan 12, `docs/m1/decisions.md`,
`docs/m1/interfaces.md`, kode Karat HEAD `2de37a8`, dan oracle v16.63.1 yang berjalan. Ditulis 7 Des 2026 sekitar
21.40–22.00 WIB. Rencana kerja yang dibangun dari kritik ini ada di [plan.md](plan.md); kebijakan teks error di
[ADR 0002](../adr/0002-kesetaraan-teks-error.md).

Label:

- **[O]**: dicek ulang ke oracle saat menulis catatan ini (curl ke `127.0.0.1:8020` dengan `Host: oracle.localhost`,
  `redis-cli` baca saja ke `redis-cache` oracle, `SHOW INDEX`/`EXPLAIN`/`SELECT` ke DB oracle).
- **[K]**: diamati pada binary Karat HEAD (`target/debug/karat`, build 16.29) di `127.0.0.1:18164` dengan DB pribadi
  `karat_m2syn` dari snapshot (DB, user DB, dan `var/sites-karat_m2syn` sudah dihapus, proses sudah dimatikan).
- **[S]**: dari membaca `reference/frappe` (path relatif ke `reference/frappe/frappe/`).
- **[N]**: klaim catatan lain yang tidak saya ulang.

## 0. Ringkasan

1. **Setiap FR M2 punya pemilik catatan**, tetapi acceptance butir 1 (150 skenario `read/` yang bermakna) dan butir 2
   (property test) hanya realistis dengan **fixture v2**. Tanpa fixture v2, perkiraan infra ±127 skenario bermakna;
   jalur `if_owner`, permlevel tersembunyi, Custom DocPerm, share dokumen KT, `applicable_for`, mask, nested set
   positif, `sort_field` non-`creation`, token API, dan Guest positif tidak bisa di-difftest (bagian 2).
2. **Acceptance butir 3 (login password oracle, cookie) sudah terpenuhi secara teknis** di Karat HEAD [O][K]
   (bagian 3.2 V9); tinggal diformalkan sebagai skenario.
3. **Enam konflik desain antar catatan perlu diputus sebelum kode** (bagian 3.1): proses dan port Redis (tiga usulan
   berbeda), letak klien Redis, mekanisme invalidasi (CLIENT TRACKING vs pub/sub), antarmuka mesin query (async
   `QueryEnv` vs katalog sinkron + `Need`), tata letak dan kepemilikan skenario, serta spesifikasi property test.
4. **Empat klaim catatan salah atau tidak lengkap** setelah dicek ke oracle: `fields=["*"]` di
   `frappe.client.get_list`/`/api/resource` berurutan meta, bukan `set` (perm.md jebakan 10); `EXTRACT` lewat HTTP
   menghasilkan 403, bukan 500 `TypeError` (query.md 2.3); urutan list v1 tanpa ORDER BY mengikuti index `creation`
   untuk `SELECT name` (query.md 2.1 menyebut PK); S-BOOT-15 bukan data tzdb melainkan tabel statis
   `utils/momentjs.py` (infra.md 5.4).
5. **Celah yang tidak dipegang siapa pun** (bagian 4): S-BOOT-15 `timezone_info`, karakter URI mentah ditolak hyper
   (400) padahal nginx oracle menerimanya, jalur positif Guest, kontrak antarmuka M2 tertulis, aturan kepemilikan
   file bersama untuk agen paralel, area stub untuk permission, anggaran waktu CI, dan errata SPEC.
6. **Risiko terbesar** (bagian 5): jendela fixture v2 yang menghentikan oracle saat agen lain aktif; tabrakan di
   `karat-db/src/query/*` antara pekerjaan query dan permission; urutan baris tanpa ORDER BY yang bergantung bentuk
   SQL; Redis yang salah arah ke layanan produksi; dan waktu CI yang membengkak.

## 1. Sumber yang dibaca

- Catatan M2: `docs/m2/{perm,query,auth,api,meta,infra}.md` (seluruhnya, bagian 0, 2, 5, 6, 7, 8 dibaca rinci).
- SPEC.md: keputusan D1–D14, scope dan "Ditunda ke M7", FR-META/DB/PERM/AUTH/API, M2 acceptance, Strategi
  testing, Normalisasi, Aturan suite.
- `docs/{stubs,deviations,difftest,gate1}.md`, `docs/m1/{decisions,interfaces,gaps,handoff-wave1}.md`,
  `docs/adr/0001-ci-lokal.md`.
- Kode: graf dependency `crates/*/Cargo.toml`, `crates/karat-http/src/registry.rs` (`ParamType`, `type_display`),
  `crates/karat-core/src/{site,config}.rs`, daftar modul tiap crate.

Upstream yang dibuka untuk memutus konflik [S]:

| Path: fungsi | Baris | Untuk |
| --- | --- | --- |
| `desk/reportview.py: validate_fields`, `update_wildcard_field_param` | 151–152, 304–312 | `["*"]` diganti `get_permitted_fields` (urutan meta) sebelum Engine, juga lewat `validate_args` di `frappe.client.get_list` |
| `database/mariadb/mysqlclient.py` | 19 | `TableMissingError = MySQLdb.ProgrammingError` |
| `database/database.py: get_table_columns` | 1436 | `raise self.TableMissingError("DocType", doctype)` |
| `utils/momentjs.py: update`, `data` | 1–14, 18–4795 | `timezone_info` = salinan tabel statis moment-timezone, bukan tzdb |
| `boot.py: add_timezone_info` | 475–480 | `{"zones": {}, "rules": {}, "links": {}}` + `momentjs.update(system, ...)` |
| SPEC "Ditunda ke M7" | — | 2FA, OAuth provider, Virtual DocType ditunda ke M7 |

## 2. (a) Cakupan acceptance dan FR M2

### 2.1 Acceptance M2 → catatan → celah

| Acceptance | Catatan pemegang | Celah |
| --- | --- | --- |
| Suite `read/` lulus 100%, minimal 150 skenario (operator, fields, agregat, order, paging, field child, ketiga user, Guest) | infra 7.4 (matriks 169 file baru), query 7.5 (41), perm 7.8 (19 + 10), api 7.5 (±30), meta 7.5 (9–12 + dibangkitkan), auth 7.6 (10, di `auth/`) | (1) Usulan tumpang tindih: `client_get_list`, `client_get_count`, `client_get_value`, `client_get_single_value`, `resource_list`, `v2_*` ada di query **dan** api; Guest di perm, api, dan query. (2) Tata letak beda (`read/query_*` datar, `read/api/`, `read/perm/`, `read/filter/`, `read/rest_v1/`). (3) Field child bermakna butuh seed KT Parent/KT Child (snapshot 0 baris); DocType/DocField hanya bisa dibaca Administrator. (4) Guest tidak punya DocPerm baca apa pun di snapshot, jadi "Guest" hanya teruji sebagai 403. (5) Tanpa fixture v2 ±127 file bermakna (infra 5.3). (6) Skenario `auth/` tidak dihitung ke `read/`. Putusan di plan.md M2-D14 |
| Property test 1.000 kombinasi filter valid, baris sama dengan oracle | query 7.6, infra 7.5, api 7.6 | Tiga spesifikasi berbeda: nama flag (`--proptest` vs `--property`), ambang kasus tidak sah (20% vs 5%), dataset (snapshot inti vs fixture v2 vs `QUERY /api/resource` KT Simple saja), transport. Dependency `proptest` belum di `docs/deps.md`. Putusan di plan.md M2-D15 |
| Login password buatan oracle berhasil, nama dan atribut cookie sama | auth 0, A1/A2 [O][K] | Sudah sama di Karat HEAD (V9). Belum ada skenario yang membuktikannya untuk `user_limited`/`user_perm` (`desk/login*` hanya Administrator). Efek DB (Activity Log, S-AUTH-01) masih beda |
| Stub M1 bermilestone M2 (30 baris) terhapus | infra 5.4 (tabel lengkap), perm 5.2, query 5.3, auth 5.3, api 5.4, meta 5.2 | 18 bisa dihapus penuh, 12 hanya dipersempit (bagian lain milik M3–M7). S-BOOT-15 tidak diriset siapa pun dan usulan infra keliru (C16). S-BOOT-22 dan S-HTTP-13 praktis tidak punya bagian M2 yang terjangkau: baris cukup ditulis ulang dengan milestone baru. Pemetaan per tahap di plan.md bagian 4 |
| D-1 berakhir: Redis milik Karat, terpisah dari Redis oracle | infra 7, auth 7.2, meta 7.3 | Tiga usulan topologi dan dua letak kode (C1–C3) |

### 2.2 FR M2 → catatan → celah

| FR | Catatan | Celah atau catatan kritik |
| --- | --- | --- |
| FR-META-1 meta efektif | meta 2.2 (golden 5 kustomisasi identik byte [N]) | Cabang kustomisasi hanya terbukti golden console; fixture tidak punya Property Setter/Custom Field. Cukup untuk M2 |
| FR-META-2 semua fieldtype | meta 2.1, 5.1 butir 1 | Fixture tidak punya 10 fieldtype (Rating, Signature, Barcode, Geolocation, Phone, Attachment Gallery, Fold, Heading, Vue Component, Long Int). Usulan `KT All Types` (meta) dan `KT Types` (infra) belum disatukan (C11) |
| FR-META-3 invalidasi lintas proses | meta 7.3, infra 7.1 | Konflik mekanisme (C3). Tidak ada jalur tulis M2 yang memicu invalidasi, jadi hanya uji integrasi (dua `Sites`/dua `ClientCache`), bukan difftest |
| FR-META-4 serialisasi `getdoctype` | meta 2.4, perm 2.12 | Non-Administrator: `masked_fields`, `__kanban_column_fields` (S-META-03/04). Celah valid_columns special doctype (77 vs 89 kolom) dan `added` bocor ke cache meta [O V14] harus diperbaiki sebelum v2 meta |
| FR-DB-1 Engine | query 2.2–2.6 | Lengkap. Antarmuka dengan perm belum diputus (C4) |
| FR-DB-2 fields | query 2.3, 2.7 | Koreksi C6 (`EXTRACT` lewat HTTP = 403). Label ekspresi tanpa alias perlu renderer pypika kecil |
| FR-DB-3 operator | query 2.4 | Jalur positif nested set butuh DocType tree (tidak ada di snapshot maupun frappe inti); regex/ilike sengaja error 1064 |
| FR-DB-4 binding + allowlist | query Q-4, 7.4 C10 | Keputusan allowlist vs teruskan ke MariaDB (plan M2-D8) |
| FR-DB-5 urutan default | query 2.1 | SPEC menyebut "`creation desc` kecuali `sort_field`", tetapi `frappe.client.get_list`, `/api/resource`, `/api/v2/document`, `get_value` tanpa ORDER BY sama sekali [O V15]. FR berlaku hanya untuk jalur bersentinel. `sort_field` non-`creation` hanya ada di DocType inti (Country) |
| FR-DB-6 utilitas | query 2.9 | `set_value`/`set_single_value`/`delete` tidak terjangkau HTTP di M2: hanya uji DB |
| FR-DB-7 savepoint | query 2.9 | Hanya uji DB. `rollback_to` tanpa callback before/after rollback [N] |
| FR-PERM-1 role permission, Custom DocPerm | perm 2.2–2.4 | Custom DocPerm 0 baris di snapshot: hanya uji unit/DB tanpa fixture v2 |
| FR-PERM-2 permlevel, `if_owner` | perm 2.3, 2.9 | KT User **bisa** membaca permlevel 1 di fixture; field tersembunyi dan `if_owner` pada DocType KT tidak teruji [K saja]. Communication (All `if_owner`) dan Contact bisa jadi bahan uji owner constraint tanpa fixture, tetapi hook Communication butuh `User Email` (perm 4) |
| FR-PERM-3 User Permission | perm 2.6, 2.10 | SPEC menyebut `apply_to_all_doctypes`; upstream **tidak pernah membacanya** [S, perm 2.6]. "Mendukung" berarti meniru pengabaiannya (errata SPEC, bagian 4 G8). `applicable_for`, strict, `is_default` tanpa data uji |
| FR-PERM-4 DocShare | perm 2.7 | Share dokumen KT tidak ada; hanya share dokumen User milik user uji |
| FR-PERM-5 kondisi list | perm 2.10, query 2.11 | Lengkap. Precedence filter/or_filters/UP/hook/share dengan sea-query (perm jebakan 27) |
| FR-PERM-6 hook app Rust | perm 2.8, 7.2 | `karat_fixtures` tidak punya hook: registri hanya teruji unit dan lewat port hook frappe. Daftar port M2 belum final (perm Q4, api Q6) |
| FR-PERM-7 Administrator, Guest, role otomatis | perm 2.1 | Guest positif tidak teruji (G3) |
| FR-AUTH-1 login | auth 2.2–2.6 | Sudah sama untuk tiga user [O][K]; Website User dan user nonaktif butuh fixture |
| FR-AUTH-2 sesi Redis + `tabSessions` | auth 2.13, infra 2.3 | Format key terverifikasi [O V1]. Topologi Redis (C1) |
| FR-AUTH-3 token/Basic | auth 2.10–2.11 | Jalur sukses butuh `encryption_key` dan API key di oracle (mengubah config oracle: keputusan user) |
| FR-AUTH-4 CSRF | auth 2.12 | Token CSRF hanya dibuat `/desk`, dan `/desk` non-Administrator masih D-4 (guard S-BOOT-01 sampai M4). CSRF untuk `user_limited`/`user_perm` tidak bisa di-difftest di M2; logikanya tidak bergantung user, jadi cukup Administrator (G9) |
| FR-AUTH-5 hash | auth 2.14 | `needs_update`/hash default; DEV-7 perlu diperbarui |
| FR-API-1 v1 baca | api 2.6–2.7 | Lengkap. Koreksi C5 |
| FR-API-2 v2 baca | api 2.10–2.20 | `discovery` dan `mcp` perlu keputusan cakupan (plan M2-D9) |
| FR-API-3 registry | api 2.5, 7.3 | `ParamType::Union` generik dan `MethodSpec::call` posisional; DEV-15 bagian `name` union bisa dicabut setelahnya |
| FR-API-4 path tak terdaftar | api 2.19 | v2 memakai `frappe.get_attr` tanpa shorthand `globals()` (teks "Failed to get method X with Y"); S-HTTP-02 tetap untuk method yang belum di-port |
| FR-API-5 error → status | api 2.4, query 2.10 | `ExcType` baru (`ImportError`, kelas MySQLdb, `IndexError`, `DiscoveryCacheUnavailable`), tautan v2 `None == None` [O V10], body werkzeug HTML |

## 3. (b) Klaim yang bertentangan dan pengecekan ulang

### 3.1 Konflik antar catatan

| ID | Klaim A | Klaim B | Bukti | Putusan |
| --- | --- | --- | --- | --- |
| C1 | auth 7.2: `redis-server` host 6.0.16 lewat skrip, port bebas/socket Unix | meta 7.3: `redis-server` host `--port 6391`; infra 0: container `redis:7.2` di `127.0.0.1:6320` | Port 6320/6391/6321 bebas [O env]; image `redis:7.2` sudah ada; oracle memakai Redis 7.2.16 [O]; host 6379 = Redis layanan lain | **infra.** Versi mayor sama dengan oracle, terpisah dari Redis host, tanpa unduhan. plan M2-D1 |
| C2 | auth 7.2, meta 7.3: klien di `karat-db::cache` (atau crate `karat-cache`) | infra 7.1: `karat-core::cache`, field `Site.cache` | `Site` ada di `karat-core` [kode]; `karat-core` tidak bergantung `tokio`, `karat-db` sudah | **Dipecah**: trait, fasad `SiteCache`, backend memori, epochs di `karat-core` (tanpa dependency `redis`); backend Redis dan bus pub/sub di `karat-db`. plan M2-D3 |
| C3 | meta 7.3: tiru `ClientCache` upstream (L1 + L2 + `CLIENT TRACKING REDIRECT`) | infra 5.2: tracking tidak perlu; L1 + pub/sub per DB + epochs | SPEC FR-META-3 menulis "lewat Redis pub/sub"; tracking tahan sambung ulang dengan redis-rs belum terbukti (meta risiko 1) | **infra.** Form meta per proses; selisih hanya terlihat dengan banyak proses + Kanban Board privat (catat DEV-22 bila diadopsi). plan M2-D4 |
| C4 | query 7.1: `get_query` async dengan `QueryEnv` | perm 7.3: mesin sinkron + `QueryCatalog` + `QueryError::Need` lalu ulang build | Nested set, child otomatis, join link, dan `table_columns` butuh DB di tengah build (query Q-6) | **Gabungan**: async `QueryEnv`; jawaban permission berupa data (`DocPlan`, `PermCond`) dari perm. Tanpa pola ulang. plan M2-D6 |
| C5 | perm jebakan 10: `fields=["*"]` di `frappe.client.get_list`, `/api/resource`, `/api/v2` diekspansi dari `set` (urutan acak) | api 4, query jebakan 14: v1 dan `client.get_list` lewat `update_wildcard_field_param` (urutan meta) | [O V6]: v1 dan `client.get_list` urutan meta; v2 urutan `set`, juga untuk Administrator. [S] `reportview.py:151-152` | **api/query benar.** perm.md salah untuk v1 dan `client.get_list`; DEV-14 diperluas hanya untuk v2 `*` dan `expand` |
| C6 | query 2.3: `{"EXTRACT": ["YEAR","creation"]}` → 500 `TypeError` "sequence item 0 ..." | — | [O V8]: lewat `frappe.client.get_list`, `/api/v2/document`, dan `reportview.get` (permission aktif) → **403** `PermissionError` "You do not have permission to access field: <strong>KT Simple.YEAR</strong>" | **Koreksi.** `TypeError` hanya di jalur `ignore_permissions` (pemanggil internal, `frappe.qb.get_query` default). Semua jalur HTTP M2 memeriksa argumen `YEAR` sebagai field dulu |
| C7 | query 2.1: `/api/resource/KT Simple` tanpa ORDER BY → "urutan PK `name`" | api 4: `SELECT name` memakai index `creation` (covering), kolom lain → scan PK | [O V15] `EXPLAIN`: `SELECT name` → `key=creation, Using index`; `SELECT name,title` → `ALL` | **api benar.** Karat wajib mengirim bentuk SELECT yang sama (kolom sama, tanpa prefix tabel, tanpa ORDER BY tambahan) supaya rencana MariaDB sama |
| C8 | auth 5.2: 2FA dan reset paksa → M6 | infra 5.4: 2FA M7 | SPEC "Ditunda ke M7: ... 2FA"; email keluar FR-JOB-4 = M6 | **2FA M7**; reset paksa dan notifikasi admin (email) M6; prefilled setup M5. plan M2-D18 |
| C9 | query 7.6: `--proptest`, gagal bila tidak sah > 20% | infra 7.5: `--property`, perbaiki bila valid < 95% | — | `--property`; gagal > 20%, WARN > 5%. plan M2-D15 |
| C10 | query 7.6: dataset snapshot (Currency, Country, DocType, seed KT Simple) | infra 7.5: KT Types, KT Simple `kt-%`, KT Parent, KT Tree, Language, Country; api 7.6: `QUERY /api/resource/KT Simple` | Snapshot: KT Simple 3 baris nyaris seragam [N infra 5.3] | Dataset mengikuti keputusan fixture: dengan v2 → infra; tanpa v2 → query. Transport empat endpoint (infra) |
| C11 | perm 7.7: `KT Owned`, `KT Restricted`, Custom DocPerm KT Series, DocShare, UP, seed KT Parent, `KT Tree` | meta: `KT All Types` (46 fieldtype, mask, Client Script, Print Format, Kanban, Property Setter, Custom Field, link custom, Workflow, tree); auth: `encryption_key`, API key, Website User, user nonaktif; api: KT Parent/Child, KT Submittable bertahap, KT Series; infra: `KT Types`, `KT Tree`, `KT Owned`, `KT Types Tag` | — | **Satu revisi fixture v2** (plan S2): infra + perm + auth + subset meta (fieldtype yang hilang masuk `KT Types`, kecuali `Long Int` yang tidak bisa dipilih DocField); Workflow ditunda (M6); ditambah `KT Public` untuk Guest (G3) |
| C12 | query 7.5: `read/query_*`, `read/client_*`, `read/resource_list`, `read/v2_*` (datar) | api 7.5: `read/api/*`; perm: `read/perm/*`; infra: `read/filter/`, `read/fields/`, `read/rest_v1/`, ...; meta: `read/meta_v2*`, `read/getdoctype_*` | Skenario M1 di `read/` datar (29 file) | Tata letak tunggal per subdirektori dengan pemilik tahap (plan bagian 5); M1 tetap di tempatnya |
| C13 | meta Q4: cache `masked_fields` lintas request mungkin sekarang | perm 7.6, infra 2.2: per request di M2 | Tidak terlihat dari luar tanpa jalur tulis | Per request di M2 |
| C14 | auth 5.2: S-AUTH-06 boleh dihapus di M2 | SPEC/stubs: M5 | Hanya alur OAuth yang mengisi `redirect_after_login` | Tetap M5 (bukan stub M2) |
| C15 | api 5.3: CORS (S-HTTP-13) M5 | infra 5.4: CORS M4, rate limit M5 | Tidak ada di config oracle | M5 untuk semua isi S-HTTP-13 (tidak ada FR M4 yang menyebutnya) |
| C16 | infra 5.4: S-BOOT-15 port `momentjs.update` "data zona dari tzdb `jiff`" | — | [S] `utils/momentjs.py`: `data` adalah dict statis moment-timezone (4.795 baris, format terkemas `"7 - WIB"`, aturan, link), bukan tzdb | **Koreksi.** Port = tabel data dibangkitkan dari `var/apps/.../momentjs.py` + uji drift sha256 (pola S-MISC-02), plus fungsi `update` 15 baris |
| C17 | query 5.2: DocType virtual list → M6 | api 5.3: M7 | SPEC "Ditunda ke M7: Virtual DocType" | M7 |
| C18 | infra 0: stub penuh 18, persempit 12 | infra 8 langkah 10: "hapus 19, persempit 11" | Inkonsistensi internal | Ikuti tabel 5.4 (18/12); S-QUERY-02 bersyarat |
| C19 | auth 7.1: Activity Log lewat jembatan `AuthEvents` (A) atau pindah data sesi ke core (B) | perm 7.1: `PermBridge` di `karat-http` | Graf: `karat-doc → karat-auth` hanya untuk `version.rs:145` [N] | A (pola sama dengan `PermBridge`, tanpa memindahkan crate di tengah M2). plan M2-D7 |

### 3.2 Klaim berisiko yang dicek ulang ke oracle [O]

Sesi: login JSON Administrator, `user_limited`, `user_perm` (lalu logout), dan tanpa cookie untuk Guest. `sid`,
`__frappe_exc_id`, dan traceback disamarkan.

| # | Klaim (catatan) | Hasil |
| --- | --- | --- |
| V1 | Sesi Redis: hash `<db>\|session`, field `sha256(sid)`, tanpa TTL (auth 2.13, infra 2.3) | **Cocok.** `TYPE _3e181f3821d6dfc2\|session` = `hash`, `TTL` = `-1`, `HEXISTS` field `sha256_hex(sid user_limited)` = 1 (`HSTRLEN` 293), 37 field; Redis 7.2.16 |
| V2 | `user_perm` di list hanya melihat seed-1 (perm 2.12, query 2.8) | **Cocok.** `reportview.get` seed → `{"message":{"keys":["name","title"],"values":[["kt-simple-seed-1","Alpha"]],"user_info":{}}}`; `frappe.client.get_list` → `[{"name":"kt-simple-seed-1"}]`. Karat HEAD: 501 "reportview untuk user selain Administrator" [K] |
| V3 | `user_perm` `getdoc` seed-2: 403, pesan log tanpa indicator, `_error_message` (perm 3) | **Cocok.** Key `exception, exc_type, exc, _server_messages, _error_message`; `_server_messages` `Not allowed for KT Simple: kt-simple-seed-2` (`title: Message`, tanpa indicator); `_error_message` `You need the 'read' permission on <strong>KT Simple</strong> kt-simple-seed-2 to perform this action.` |
| V4 | 403 vs 404 untuk DocType tak dikenal (perm 2.11, meta 2.4) | **Cocok.** `getdoctype?doctype=Nope DT` dan `/api/resource/Nope DT` sebagai `user_limited`: 403 `{"exc_type":"PermissionError","_server_messages":"[...does not have doctype access via role permission for document <strong>DocType</strong>...]","_error_message":"No permission for DocType"}` tanpa `exception`; Administrator 404 `DocType Nope DT not found`. Karat HEAD `user_limited`: 404 [K] |
| V5 | `getdoctype` tanpa cek permission (perm 0) | **Cocok.** `user_limited` `getdoctype?doctype=Error Log` → 200 `{"docs":[{"doctype":"DocType","name":"Error Log",...` |
| V6 | Urutan key `fields=["*"]` (perm jebakan 10 vs api/query) | v1 `/api/resource` (Administrator) dan `frappe.client.get_list` (`user_limited`): `name, owner, creation, modified, modified_by, docstatus, idx, title, qty, rate, amount, status, posting_date, user, notes, secret_note` (urutan meta). v2 (Administrator dan `user_limited`): `name, modified, title, status, docstatus, qty, posting_date, owner, user, amount, idx, rate, notes, creation, modified_by, secret_note` (urutan `set`). Lihat C5 |
| V7 | Field child di qb (query 2.3, api 4) | **Cocok.** `frappe.client.get_list` DocType `["name",{"fields":["fieldname","idx"]}]` filter `KT Child` → satu baris dengan list `fields` 4 item urut `idx`; `["name","fields.fieldname"]` → 4 baris join. `/api/v2/document/DocType` dengan kedua bentuk: hasil sama, `has_next_page: false` di depan |
| V8 | Error fungsi SQL (query 2.3, 2.10) | `["count(name)"]` → 417 `ValidationError` "SQL functions are not allowed as strings in SELECT: count(name). Use dict syntax like {'COUNT': '*'} instead." (cocok). `regex` → 500 `MySQLdb.ProgrammingError: (1064, "... near 'REGEX '^Al' LIMIT 20' at line 1")` + `_debug_messages` "Syntax error in query:\nSELECT `name` FROM `tabKT Simple` WHERE coalesce(`title`,%(param1)s) REGEX %(param2)s LIMIT 20 ..." (cocok). Label tanpa alias `{"SUM(`qty`)": 6.0, "coalesce(`posting_date`,'x')": "x"}` (cocok). `EXTRACT` → **403** (C6) |
| V9 | Cookie login user terbatas (auth A1/A2) | **Cocok** di oracle dan Karat HEAD [O][K]: 200, `Content-Length: 70`, body `{"message":"Logged In","home_page":"desk","full_name":"User Terbatas"}`, `sid=<SID>; Expires=…; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`, `system_user=yes`, `full_name=User%20Terbatas`, `user_id=user_limited%40example.com`, `user_lang=en` (semua `Path=/; SameSite=Lax`). `user_perm` sama dengan `User%20Permission` |
| V10 | Bentuk v2 (api 2.10, 2.4) | **Cocok.** `limit=0` → `{"has_next_page":true,"data":[]}`; `order_by=name` tanpa arah → DESC (seed-3 dulu); `user_limited` `/api/v2/document/Nope Doc` → 403 `{"errors":[{"type":"PermissionError","message":"User <strong>user_limited@example.com</strong> does not have doctype access via role permission for document <strong>DocType</strong>","as_table":false,"title":"Message"}]}` tanpa `messages` (tautan `None == None`) |
| V11 | Guest dan Single (perm 3, api 2.21) | **Cocok.** Guest `/api/resource/KT Simple` → 403 "Insufficient Permission for <strong>KT Simple</strong>" tanpa `exception`; Guest v2 meta → `{"errors":[{"type":"PermissionError"}]}` 403; Guest `/api/resource/KT Single` → 500 `{"exc_type":"ProgrammingError"}`; Administrator → `"exception": "MySQLdb.ProgrammingError: ('DocType', 'KT Single')"` |
| V12 | Bug yang harus ditiru (query jebakan 17, perm jebakan 5) | **Cocok.** `frappe.client.get_count?cache=1` → 500 `TypeError: DatabaseQuery.execute() got an unexpected keyword argument 'cache'`; `get_doc_permissions` dokumen tidak ada (`user_perm`) → 200 `{"message":{"permissions":{}},"_server_messages":"[...KT Simple nope-x not found...raise_exception:1...]"}` |
| V13 | `OPTIONS` + `Authorization` (auth A23) | **Cocok.** 401, `Content-Length: 34`, `{"exc_type":"AuthenticationError"}`, tanpa `Set-Cookie`. Karat HEAD: 501 [K] |
| V14 | v2 meta tanpa `added` (meta 2.5) | **Cocok.** `user_limited` `/api/v2/doctype/User/meta`: 9 baris `links` tanpa key `added`; `getdoctype?doctype=User`: 9 baris dengan `added` |
| V15 | Urutan tanpa ORDER BY (C7) | `SHOW INDEX` `tabKT Simple`: PRIMARY(`name`) dan `creation`. `EXPLAIN SELECT name ... LIMIT 20` → index `creation`; `SELECT name,title` → scan penuh. Oracle hidup berisi 40 baris KT Simple saat dicek |
| V16 | `run=0` lewat HTTP (query 2.6: "belum diamati") | `reportview.get_list?...&run=0` (query string) → 200 dengan baris, karena `"0"` string truthy. `debug=1` di `frappe.client.get_list` → `_debug_messages` `["SELECT \`name\` FROM \`tabKT Simple\` WHERE \`name\`='kt-simple-seed-1' LIMIT 20","Execution time: 0.218 ms"]`. `run: 0` lewat body JSON masih belum diamati |

### 3.3 Temuan Karat HEAD yang relevan [K]

- Karakter mentah `"` di query string: oracle 200, Karat **400 tanpa body** (`GET /api/method/ping?x=["a"]`); `[1]`
  tanpa kutip: 200 di keduanya. Penolakan terjadi di parser HTTP hyper sebelum lapisan Karat (G2).
- `/api/resource/KT Simple` 501 `NotImplementedError: Karat M1: /api/resource`; `/api/v2/document/KT Simple` 501
  format v2; `frappe.client.get_list` 501 (S-HTTP-02); filter `regex` 501 "operator filter regex" (S-QUERY-02).

## 4. (c) Celah yang belum dipegang siapa pun

| ID | Celah | Dampak | Usulan |
| --- | --- | --- | --- |
| G1 | **S-BOOT-15 `timezone_info`** bermilestone M2 tetapi tidak diriset; usulan infra keliru (C16) | Satu stub M2 tanpa pemilik dan tanpa rencana | Tahap boot/state (plan S13): bangkitkan `crates/karat-desk/data/momentjs.json` dari `var/apps/frappe/frappe/utils/momentjs.py`, uji drift sha256, port `update` (link → zone → rules). Guard S-BOOT-01 tetap berlaku untuk boot non-Administrator |
| G2 | **Karakter URI mentah** (`"`, `{`, `}`, `\|`, `^`, backtick) ditolak hyper dengan 400 kosong, nginx oracle menerimanya [O][K] | Klien yang tidak meng-encode (curl `-g`, sebagian skrip) gagal hanya di Karat. Harness dan Desk meng-encode, jadi difftest tidak melihatnya | DEV baru (transport, setara DEV-10), atau pra-proses di lapisan nginx Karat bila hyper bisa dikonfigurasi (tidak terlihat ada opsinya). plan M2-D20 |
| G3 | **Jalur positif Guest**: snapshot tidak punya DocPerm role Guest untuk baca apa pun (DocPerm `All` bukan Guest) | Acceptance "Guest" hanya teruji sebagai 403; `has_permission` untuk role Guest, `get_shared` tanpa `everyone`, field Guest tidak pernah dieksekusi positif | DocType `KT Public` (Guest read, seed 3 baris) di fixture v2 |
| G4 | **Kontrak antarmuka M2 tertulis** (padanan `docs/m1/interfaces.md`) tidak ada | Agen paralel menebak signature `QueryEnv`, `DocPlan`, `PermBridge`, `AuthEvents`, `SiteCache`, `ApiHandler` | Tahap pertama (plan S1) menulis `docs/m2/interfaces.md` dan tipe kosongnya |
| G5 | **Aturan file bersama** untuk agen paralel di satu working tree: `Cargo.lock`, `Cargo.toml` workspace, `docs/stubs.md`, `docs/deviations.md`, `CHANGELOG.md`, `crates/karat-cli/src/main.rs`, modul `lib.rs`; alokasi nomor DEV dan stub | Tabrakan nomor DEV/stub (D-5 "nomor berikutnya yang kosong") dan hunk lock asing (pengalaman `handoff-wave1.md`) | Alokasi nomor di plan bagian 4–5; dependency M2 diresolusi sekali di S3; edit `main.rs` hanya baris registrasi |
| G6 | **Area stub untuk permission**: D-5 hanya mengenal HTTP, AUTH, WWW, BOOT, META, DESK, DOC, QUERY, RT, MISC | Hook permission yang belum di-port dan Server Script Permission Query butuh baris stub | Tambah area `PERM` (plan M2-D16) |
| G7 | **Anggaran waktu CI**: tahap difftest M1 ±150–160 detik untuk 53 skenario/310 langkah; M2 menambah ±170 file (±900–1.100 langkah), ±680 langkah `getdoctype` dibangkitkan, dan 1.000 kasus × 2 sisi | Perkiraan kasar tahap difftest naik ke 8–12 menit (self-check + oracle vs Karat + property); `ci full` bisa > 20 menit | `opt-level = 3` untuk `pbkdf2`/`sha2`/`hmac` di profil dev (infra jebakan 20); property test 200 kasus di self-check, 1.000 di oracle vs Karat; ukur di S14 |
| G8 | **Errata SPEC** yang ditemukan riset: FR-DB-5 (tanpa ORDER BY di jalur API), FR-PERM-3 (`apply_to_all_doctypes` diabaikan upstream), urutan `Allow`/`*` dari `set()`, "Tipe inti" (`Value` sudah memakai `time`, gaps M1 C7) | Pembaca SPEC akan menguji perilaku yang tidak ada di oracle | Daftar errata di laporan M2; mengubah SPEC menunggu user |
| G9 | **CSRF non-Administrator** tidak bisa di-difftest di M2 (token hanya dibuat `/desk`, `/desk` non-Administrator D-4 lewat guard S-BOOT-01) | FR-AUTH-4 hanya terbukti untuk Administrator | Terima; logika CSRF tidak bergantung user. Catat di laporan M2 |
| G10 | **`run: 0` lewat JSON** (`reportview.get_list` dengan body JSON) belum diamati; query string `run=0` tetap menjalankan query (V16) | Bisa mengembalikan objek pypika ke serializer | Amati saat S6; bila hasilnya error Python yang tidak stabil, D-4 sempit |
| G11 | **Bagian M2 S-BOOT-22 dan S-HTTP-13** tidak terjangkau di M2 (boot non-Administrator tertahan S-BOOT-01; config oracle tanpa CORS/rate limit) | Baris stub tetap memuat "M2" walau tidak ada pekerjaan | Tulis ulang milestone (M4–M6 dan M5) di penutupan (plan S15) |
| G12 | **`docs/upstream-map.md`** belum punya entri untuk file upstream baru M2 (`api/v2.py`, `permissions.py`, `utils/redis_wrapper.py`, `utils/momentjs.py`, ...) | DoD milestone | Tiap tahap menambah barisnya; S15 memeriksa |

## 5. (d) Risiko terbesar

| Risiko | Dampak | Mitigasi |
| --- | --- | --- |
| Jendela fixture v2: restart container oracle, pemulihan DB oracle, rekam ulang boot (guard S-BOOT-01 sha berubah), `FORCE=1 karat-env.sh` untuk semua DB pribadi | Agen lain yang memakai oracle saat itu gagal atau salah membandingkan; skenario M1 bisa berubah | Jendela eksklusif di gelombang 1 (plan S2), diumumkan orchestrator; `ci full` di akhir jendela; seed tidak menyentuh `kt-simple-seed-1..3` |
| Tabrakan di `crates/karat-db/src/query/*`: refactor async, field, filter, dan konsumsi `PermPlan` dikerjakan bersamaan | Konflik edit, regresi skenario M1 | Pembagian file per tahap (plan S5/S6/S7), tipe `DocPlan`/`PermCond` dikunci di S1, engine side permission diuji dengan plan buatan tangan |
| Urutan baris tanpa ORDER BY bergantung rencana MariaDB (C7, V15) | Difftest flaky atau gagal bila Karat menulis SQL berbeda bentuk (prefix tabel, kolom tambahan) | Karat meniru bentuk SELECT upstream; skenario urutan default memakai himpunan kecil; property test selalu `order_by` deterministik |
| Redis salah alamat: default `redis_cache` Karat `redis://127.0.0.1:13311` (`karat-core/src/config.rs:119`) dan Redis host 6379/6380/11000/13000 milik layanan produksi | Mencemari atau mengosongkan layanan produksi; fail-open menyembunyikan Redis mati | `redis_cache` eksplisit dari `karat-env.sh`, harness menolak URL selain 6320, `PING` di CI, WARN di `karat serve`, larangan FLUSHALL |
| Urutan `set()` Python (v2 `*`, `expand`, `Allow`) berubah tiap restart oracle | Self-check merah tanpa perubahan kode setelah jendela fixture | `unordered_keys` dan `headers.allow` himpunan di harness (plan S4), DEV-14 diperluas, DEV-18 |
| Kesetaraan teks error Python (pydantic, CPython, json/orjson, MySQLdb, pypika) | Deviasi bertambah atau usaha tak sebanding | ADR 0002 bertingkat; Tier A identik, Tier B DEV-17 (kemudian DEV-23: nomor DEV-17 sudah dipakai SEC-5) |
| Ukuran: catatan menjumlah ±15–18 ribu baris produksi + ±8–9 ribu baris uji + ±170 file skenario | Melewati anggaran M2 (gate1: 1,5–2 H) | Urutan gelombang (plan), jalur Administrator dulu di API, berhenti dan bertanya bila satu FR > 3× perkiraan |
| Waktu CI (G7) | Iterasi lambat, `ci full` > 20 menit | Lihat G7 |
| Data oracle hidup berubah (40 KT Simple saat dicek, dokumen `research-*`) | Self-check list tanpa filter berbeda dari run gerbang | Semua skenario `read/` dibatasi seed (`kt-simple-seed-%`, `kt-m2-%`, `ktt-%`) atau DocType inti stabil |

## Data yang ditulis ke oracle selama kritik ini

Tidak ada dokumen yang dibuat atau diubah. Efek samping biasa: empat sesi login (Administrator dua kali,
`user_limited`, `user_perm`) beserta Activity Log Login/Logout, semuanya sudah di-logout; efek cache Redis biasa dari
request baca (entri `_user_settings` untuk `getdoctype` sebagai `user_limited`, seperti M1). Satu request `OPTIONS`
dengan `Authorization: token a:b`
(gagal 401, tidak menyentuh LoginAttemptTracker). Tidak ada login gagal. DB pribadi `karat_m2syn` dibuat dari
snapshot untuk pengamatan [K] lalu dihapus beserta user DB-nya dan `var/sites-karat_m2syn`.
