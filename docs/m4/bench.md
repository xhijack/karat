# M4 riset: benchmark NFR-2 dan data Gate 2

Catatan riset perencanaan M4 (bukan `docs/bench.md`). Ditulis 11 Desember 2026 terhadap HEAD `2db826c`, oracle
v16.63.1 + fixture v3, binary `target/debug/karat` HEAD itu. DB pribadi `karat_m4r6`, port 18396.

Penanda bukti:

- **[O]**: diverifikasi ke oracle hidup (HTTP, `SHOW GLOBAL STATUS` MariaDB, `/proc` container, atau bench console
  yang di-rollback).
- **[K]**: diukur pada Karat pribadi di server yang sama.
- **[S]**: hanya dari membaca source (upstream atau Karat).
- **[D]**: dari data repo (`git`, `target/ci/history.tsv`) atau transkrip workflow (hanya field `usage`/`timestamp`).

Semua angka performa di bawah adalah **pengukuran awal singkat** (3–5 detik per titik, konkurensi 1–64) pada host
bersama, dengan Karat **build debug**. Angka ini menunjukkan bentuk masalah dan risikonya, bukan hasil NFR-2.

## 1. Sumber upstream yang dibaca

| Path:fungsi (baris) | Isi yang dipakai |
| --- | --- |
| `frappe/api/v1.py:document_list` (10–30), `url_rules` (147–153) | `GET /api/resource/<DocType>`: `fields`/`expand` di-`parse_json`, `limit_page_length` bawaan 20, lalu `frappe.call(frappe.client.get_list, ...)` |
| `frappe/client.py:get_list` (27) | Diteruskan ke `frappe.get_list` |
| `frappe/app.py:application` (111–187), `init_request` (190–226), `log_request` (242), `process_response` (262) | Siklus request: `frappe.init`, `frappe.connect` (koneksi DB baru per request), `validate_auth`, `sync_database`/rollback, after-response `frappe.destroy` |
| `frappe/__init__.py:connect` (229), `destroy` (329) | Koneksi DB dibuka dan ditutup per request |
| `frappe/sessions.py:Session.update` (448–488) | Tulis `tabSessions` + `update_user_metadata` + commit hanya bila `last_updated` lebih tua dari `min(expiry/2, 600)` detik, `None`, atau `force` |
| `frappe/auth.py:LoginManager.get_user_info` (184–188), `validate_hour` (342–358), `validate_ip_address` (472–492), `validate_api_key_secret` (733–759) | Info user lewat `frappe.get_cached_value`/`get_cached_doc` (cache dokumen Redis); jalur token membaca `tabUser` + `__Auth` (dekripsi Fernet) tiap request |
| `frappe/desk/form/load.py:getdoc` (24–59) | `get_doc`, `check_permission`, `run_onload`, `add_viewed`, `get_docinfo`, `add_seen`, `set_link_titles` |
| `frappe/core/doctype/permission_type/permission_type.py:get_doctype_ptype_map` (153–163), `on_update` (64–71), `on_trash` (113–120) | `@site_cache` per proses; dibersihkan hanya di proses yang menyimpan Permission Type |
| `frappe/core/doctype/server_script/server_script_utils.py:get_server_script_map` (52–) | `frappe.client_cache.get_value("server_script_map")` |
| `frappe/utils/redis_wrapper.py:ClientCache` (490–530) | L1 per proses: TTL lokal 10 menit, maks 1024 kunci, `client_cache_max_bytes` opsional |
| `frappe/utils/caching.py:site_cache` (78–), `_SITE_CACHE` (13) | Cache per proses tanpa invalidasi lintas proses; `cache_manager.py:clear_cache` (327–329) mengosongkannya hanya untuk clear global atau DocType |
| `frappe/rate_limiter.py:apply` (15–20) | Pembatas laju hanya aktif bila `rate_limit` di config (oracle tidak punya: [O]) |
| `reference/frappe_docker/resources/core/start.sh` (1–19), `docs/02-setup/04-env-variables.md` (164–165) | Gunicorn bawaan image: `GUNICORN_WORKERS=2`, `GUNICORN_THREADS=4`, `gthread`, `--preload`; dokumen menyarankan `(2 x Cores) + 1` worker untuk CPU banyak |

Sumber Karat yang dibaca: `crates/karat-cli/src/main.rs:ServeArgs`/`serve`, `crates/karat-db/src/sites.rs`
(`DEFAULT_MAX_CONNECTIONS` 16, `ACQUIRE_TIMEOUT` 30 detik), `crates/karat-db/src/detached.rs:pool`,
`crates/karat-perm/src/rights.rs:doctype_ptype_map`, `crates/karat-perm/src/hooks.rs:permission_query_scripts`,
`crates/karat-meta/src/cache.rs:MetaCache`, `crates/karat-core/src/config.rs:apply_common_env_overrides`
(`FRAPPE_DB_HOST`/`FRAPPE_DB_PORT`/`FRAPPE_REDIS_*`), `Cargo.toml` (`[profile.dev]`).

## 2. Perilaku presisi titik benchmark

### 2.1 Topologi di server dev [O]

Host: Intel Xeon E3-1241 v3, 4 core fisik / 8 thread, RAM 15 GB, swap 7 GB (±5 GB terpakai), kernel 6.8. Dipakai
bersama Postiz, n8n, dtamu, bench Frappe v15 host (gunicorn 5 worker, mariadbd host), serta instans Karat agen lain.
Docker memakai userland proxy (`EnableUserlandProxy: true`).

| Sisi | Jalur HTTP | Jalur DB | Jalur Redis |
| --- | --- | --- | --- |
| Oracle | klien → `docker-proxy` 127.0.0.1:8020 → nginx (8 worker) → gunicorn 10.0.2.8:8000 (2 worker × 4 thread `gthread`, `--preload`) | gunicorn → MariaDB 11.8.9 10.0.2.3:3306 langsung (bridge) | langsung ke `redis-cache` 10.0.2.4 |
| Karat | klien → `karat serve` (lapisan nginx tertanam) | **lewat `docker-proxy`** 127.0.0.1:3320 → 10.0.2.3:3306 | **lewat `docker-proxy`** 127.0.0.1:6320 → `karat-redis` 10.0.4.2:6379 |

MariaDB dipakai bersama (DB berbeda): `performance_schema=0`, `general_log=0`, `innodb_flush_log_at_trx_commit=1`,
buffer pool 128 MB, `thread_handling=one-thread-per-connection`.

### 2.2 `GET /api/resource/KT Simple` (Administrator, sesi cookie) [O][K]

Request: `GET /api/resource/KT%20Simple` dengan `Cookie: sid=<sid>`, `Host` site. Respons 200
`application/json`, 430 byte, `{"data":[{"name":"kt-m2-001"},...]}` (20 baris), header `Cache-Control:
no-store,no-cache,must-revalidate,max-age=0`, lima `Set-Cookie` (`sid` diperpanjang, `system_user`, `full_name`,
`user_id`, `user_lang`) dan header keamanan nginx. Body identik di kedua sisi (md5 sama, [O][K]).

Statement MariaDB per request (selisih `SHOW GLOBAL STATUS`, 500 request, derau latar ±1–4 Questions/detik):

| | Koneksi baru | `SET` | `BEGIN` | `SELECT` | `ROLLBACK` | Questions |
| --- | --- | --- | --- | --- | --- | --- |
| Oracle [O] | **1** | 2 | 0 | **1** | 1 | 5 |
| Karat [K] | 0 (pool) | 0 | 1 | **4** (prepared) | 1 | 6 |

- Oracle membuka koneksi MariaDB baru di setiap request (`frappe.connect` di `init_request`, ditutup
  `frappe.destroy`) dan hanya menjalankan satu SELECT (`SELECT name FROM tabKT Simple ...`). Sesi, info user, role,
  meta, peta Permission Type, dan peta Server Script datang dari Redis atau cache per proses.
- Karat menjalankan tiga SELECT tambahan per request (rekaman `RUST_LOG=sqlx::query=debug`, [K]):
  1. `select name, enabled, user_type, first_name, ... from tabUser where name = ?` (upstream:
     `get_cached_value`/`get_cached_doc("User")` dari cache dokumen Redis);
  2. `SELECT perm_type, doc_type FROM tabPermission Type ORDER BY perm_type` (`rights.rs:doctype_ptype_map`,
     sengaja per request lewat koneksi lepas, M3-D5; upstream `@site_cache`);
  3. `SELECT name, reference_doctype FROM tabServer Script WHERE disabled = ? AND script_type = ?`
     (`hooks.rs:permission_query_scripts`; upstream `client_cache` `server_script_map`).
- Redis Karat per request: 3 `HGET` (INFO commandstats Redis Karat, [K]). Redis oracle tidak boleh disentuh, jadi
  jumlah perintahnya tidak diukur. CPU `redis-server` oracle ±0,14 ms per request dibanding Karat ±0,11 ms untuk 3
  HGET.
- Tanpa efek samping DB selain `Session.update` sekali per 10 menit per sesi ([S] `sessions.py:460`).

### 2.3 Varian `fields`, `limit`, dan user [O][K]

| Varian | Respons | Catatan |
| --- | --- | --- |
| `?fields=["*"]&limit=20` Administrator | 20 baris semua kolom | Oracle punya satu baris KT Simple ekstra (`jq5hugb9k2`, sisa run agen lain; 44 vs 43 baris) sehingga himpunan baris berbeda; bench resmi wajib memeriksa jumlah baris kedua sisi |
| `DocField?fields=["*"]&limit=500` Administrator | 745.707 byte | Oracle dengan `Accept-Encoding: gzip`: nginx mengompres ke 28.430 byte (chunked); Karat tidak (DEV-10) |
| `user_limited` sesi | md5 sama dengan Administrator (`4d674706`) | Oracle: 1 SELECT + 2 SET + ROLLBACK + koneksi baru; Karat: BEGIN + 4 SELECT + ROLLBACK |
| `user_perm` sesi | md5 berbeda (`c34c851a`, filter User Permission), sama di kedua sisi | |
| `user_limited` token (`Authorization: token <key>:<secret>`) | md5 sama dengan sesi | Lihat 2.4 |

### 2.4 Jalur token menulis setiap request [O][K]

Per request token (`user_limited`, 200 request):

| | Koneksi | SET | BEGIN | SELECT | UPDATE | COMMIT | ROLLBACK |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Oracle [O] | 1 | 2 | 0 | 4 | **2** | 1 | 1 |
| Karat [K] | 0 | 0 | 2 | 9 | **2** | 1 | 1 |

Rekaman Karat: `update tabSessions set sessiondata, lastupdate where sid = ?` lalu savepoint, `update tabUser set
last_ip, last_active where name = ?`, `COMMIT`. Penyebabnya sesi token selalu baru sehingga `last_updated` kosong dan
`Session.update` memaksa tulis ([S] `sessions.py:457–486`). Akibat untuk benchmark: titik token mengukur juga
`fsync` commit InnoDB (`innodb_flush_log_at_trx_commit=1`) dan kunci baris `tabUser` yang sama, serta mengubah
`last_active`/`last_ip` `user_limited` di oracle (diizinkan, dipulihkan gerbang). Karat membaca `tabUser` dua kali
dalam satu request token (duplikat yang bisa dibuang tanpa mengubah perilaku).

### 2.5 `frappe.desk.form.load.getdoc` [O][K]

`GET /api/method/frappe.desk.form.load.getdoc?doctype=KT%20Simple&name=kt-simple-seed-1`: 200, 1.019 byte
(Administrator) atau 1.062 byte (`user_limited`, `user_perm`); KT Parent `KTP-00005` 2.306 byte (Administrator),
`user_perm` 403 (oracle 2.011 byte dengan traceback, Karat 463 byte: DEV-1). Body 200 identik (md5).

- Oracle, getdoc hangat di bench console yang di-rollback ([O], `frappe.db.sql` dibungkus perekam): **10 query**: `SELECT
  * FROM tabKT Simple`, CTE Communication, `DISTINCT comment_type`, `tabFile`, `tabVersion` (10 terakhir), `tabToDo`,
  `tabDocShare`, `tabMilestone`, `tabDocument Follow`, `tabUser IN (...)`. Lewat HTTP: ±10 SELECT + 2 SET + ROLLBACK +
  koneksi baru per request.
- Karat [K]: **15 query** (14 di transaksi + user lewat koneksi lepas) + BEGIN/ROLLBACK. Tambahan dibanding
  oracle: `tabUser` (info user), `tabPermission Type`, `tabTag Link WHERE document_type = ? LIMIT 1`, `tabEmail
  Account ... enable_automatic_linking`.
- Tidak ada tulisan DB: semua DocType KT ber-`track_seen=0`, `track_views=0` ([O] `tabDocType`). Jangan memakai ToDo
  (`track_seen=1`) atau DocType ber-`track_views` sebagai titik getdoc: `add_seen`/`add_viewed` menulis.
- CPU MariaDB per getdoc ±4 ms di kedua sisi (c=8): getdoc dibatasi DB, bukan interpreter.

### 2.6 Respons Single dan DocType yang belum di-port [O][K]

`GET /api/resource/<DocType>?limit=1` sebagai Administrator untuk 229 DocType non-child: 33 Single dijawab **500
`ProgrammingError ('DocType', '<nama>')` di kedua sisi** (perilaku upstream yang ditiru). 31 DocType dijawab Karat
**501 `NotImplementedError: Karat M1: ...`**: 27 dengan oracle 200 (hook `permission_query_conditions` S-PERM-01,
termasuk `File`, `Comment`, `Communication`, `Workspace`, `Dashboard`, `Event`, `Tag Link`, `Contact`, `Address`;
DocType virtual `RQ Job`, `RQ Worker`, `Recorder`, `System Health Report`, `Permission Inspector`) dan 4 dengan oracle
500. Ini bukan titik benchmark, tetapi relevan untuk syarat E-15 (nol 5xx dan nol log `Karat M1:`) dan untuk
controller File (`File` list user mana pun masih 501).

### 2.7 Memori [O][K]

- Oracle: worker gunicorn RSS 203–231 MB **ditambah swap 34–61 MB** (HWM 301 dan 364 MB); master `--preload` RSS 8 MB +
  swap 66 MB. Worker sudah hangat; `getdoctype` untuk 229 DocType tidak menaikkan RSS-nya.
- Karat debug (satu proses melayani HTTP dan socket.io):

| Keadaan | VmRSS | RssAnon | PSS |
| --- | --- | --- | --- |
| Baru start | 25,3 MB | 2,8 MB | 7,0 MB |
| Setelah ±8.000 request list/getdoc (c≤64) | 39–48 MB | | |
| Setelah `GET /api/resource/<dt>?limit=1` 229 DocType (DocMeta semua) | 89,5 MB | 63,2 MB | 68,2 MB |
| Setelah `getdoctype` 229 DocType (FormMeta semua) | 177–191 MB | 150–164 MB | 157,6 MB |
| Enam putaran `getdoctype` + 6.000 list sesudahnya | stabil 187–191 MB | | |

Total payload `getdoctype` 229 DocType = 6,26 MB JSON; di memori ±25×. L1 meta Karat tidak berbatas dan tanpa TTL
(`karat-meta/src/cache.rs`), sedangkan `ClientCache` upstream ber-TTL 10 menit dan maks 1024 kunci. Tidak ada
kebocoran (RSS datar setelah putaran ketiga).

## 3. Contoh request dan respons nyata

Semua contoh 11 Desember 2026 09.36–09.56 WIB. Cookie dan token disamarkan.

```text
$ curl -s -D - -H 'Host: oracle.localhost' -H 'Cookie: sid=<sid>' 'http://127.0.0.1:8020/api/resource/KT%20Simple'
HTTP/1.1 200 OK
Server: nginx
Content-Type: application/json
Content-Length: 430
Vary: Accept-Encoding
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<sid>; Expires=Fri, 18 Dec 2026 04:36:59 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=yes; Path=/; SameSite=Lax
...
{"data":[{"name":"kt-m2-001"},{"name":"kt-m2-002"},...]}
```

Karat mengirim header yang sama dengan huruf kecil, tanpa `Server`/`Vary`, dan `content-length: 430`.

Penghitung MariaDB ([O], `docker exec karat-oracle-db-1 mariadb -e "SHOW GLOBAL STATUS WHERE ..."`, sebelum/sesudah):

```text
idle-5s           Com_select=2 Connections=3 Questions=6
oracle-500xlist   Com_rollback=500 Com_select=500 Com_set_option=1000 Connections=501 Questions=2502
karat-500xlist    Com_begin=500 Com_rollback=500 Com_select=2000 Com_stmt_execute=2000 Connections=1 Questions=3002
oracle-200xgetdoc Com_rollback=211 Com_select=2019 Com_set_option=424 Connections=214 Questions=2876
karat-200xgetdoc  Com_begin=200 Com_rollback=200 Com_select=2802 Com_stmt_execute=2800 Connections=3 Questions=3206
oracle-200xtoken  Com_commit=200 Com_rollback=200 Com_select=800 Com_set_option=400 Com_update=400 Connections=201
karat-200xtoken   Com_begin=400 Com_commit=200 Com_rollback=200 Com_select=1800 Com_update=400 Connections=1
```

### 3.1 Pengukuran awal throughput dan latensi [O][K]

Alat: oha 1.17.0 (`--no-tui --disable-compression --worker-threads 2 -w -z <d> -c <c> --output-format json`),
HTTP/1.1 keep-alive, sesi login sekali per user lalu cookie dipakai ulang. Karat = `target/debug/karat` (opt-level 0
untuk workspace dan sebagian besar dependency), pool 16 kecuali disebut. Rasio = Karat / oracle.

| Titik | c | Oracle rps (p50 / p99 ms) | Karat debug rps (p50 / p99 ms) | Rasio |
| --- | --- | --- | --- | --- |
| `/api/method/ping` Guest | 8 | 1.100,6 (6,9 / 14,3) | 2.606,5 (2,8 / 6,8) | 2,37 |
| list KT Simple, Administrator sesi | 1 | 254,7 (3,6 / 9,2) | 149,7 (6,2 / 11,0) | 0,59 |
| idem | 8 | 621,9 / 665,0 / 586,1 (11,9–12,8 / 23,8–29,3) | 758,3 / 835,4 / 738,2 (9,2–10,3 / 15,7–20,5) | 1,2–1,3 |
| idem | 64 | 627,2 (99,4 / 177,2) | 824,0 (74,5 / 135,8); pool 8: 908,0 (68,5 / 90,1) | 1,3–1,4 |
| idem, Karat DB langsung 10.0.2.3:3306 (tanpa `docker-proxy`) | 1 / 8 | | 164,6 (5,7 / 10,3) / 868,7 (8,7 / 16,6) | |
| idem, Karat `TOKIO_WORKER_THREADS=2` | 8 | | 495,6 (15,8 / 23,6) | 0,8 |
| idem, oracle gunicorn langsung 10.0.2.8:8000 (tanpa nginx, tanpa `docker-proxy`) | 8 | 720,7 (10,3 / 21,7) | | |
| `fields=["*"]&limit=20` Administrator | 8 | 478,6 (15,7 / 38,2) | 428,1 (16,5 / 46,8) | 0,89 |
| `DocField fields=["*"]&limit=500` (745 KB) | 4 | 112,8 (34,3 / 71,0) | 28,0 (137,8 / 226,0) | **0,25** |
| `user_limited` sesi | 8 | 521,7 (14,1 / 37,1) | 686,1 (10,9 / 22,3) | 1,32 |
| `user_limited` token | 8 | 247,5 (32,4 / 74,6) | 435,9 (17,8 / 32,0) | 1,76 |
| `user_perm` sesi | 8 | 432,0 (17,0 / 47,7) | 564,0 (13,3 / 27,3) | 1,31 |
| getdoc KT Simple Administrator | 1 | 85,9 (11,1 / **22,0**) | 84,5 (11,0 / **24,9**) | p99 1,13× lebih lambat |
| getdoc KT Simple `user_limited` | 1 | 82,0 (11,5 / **21,0**) | 76,7 (12,0 / **22,6**) | p99 1,08× lebih lambat |
| getdoc KT Parent (4 baris child) Administrator | 1 | 83,1 (11,4 / **21,9**) | 79,0 (12,1 / **22,4**) | p99 1,02× lebih lambat |
| getdoc KT Simple Administrator | 8 | 189,7 (37,3 / 117,9) | 375,8 (20,5 / 37,3) | 1,98 |
| idem, pool 8 | 64 | | 477,5 (129,9 / 166,3) | |

Semua 100% 2xx, tanpa error transport. Tidak ada respons 5xx di log Karat selama titik c=64.

CPU per request per komponen (c=8, list Administrator; detik CPU `utime+stime` dari `/proc/<pid>/task/*/stat` dibagi
jumlah request):

| Komponen | Oracle (2 run) | Karat debug via `docker-proxy` | Karat debug DB langsung |
| --- | --- | --- | --- |
| Server aplikasi | gunicorn 3,7–4,0 ms | karat 5,0 ms | karat 4,9 ms |
| nginx oracle | 0,23–0,24 ms | | |
| mariadbd | 0,46–0,63 ms | 0,78–0,90 ms | 0,78 ms |
| `docker-proxy` HTTP 8020 | 0,09–0,11 ms | | |
| `docker-proxy` DB 3320 | | **0,84–0,88 ms** | 0 |
| `docker-proxy` Redis 6320 | | 0,20 ms | 0,20 ms |
| redis-server | 0,14–0,15 ms | 0,11 ms | 0,11 ms |
| **Total tumpukan** | **4,6–5,2 ms** | **7,1 ms** | **6,0 ms** |

getdoc c=8: oracle gunicorn 10,8 ms + mariadbd 4,0 ms per request; Karat debug 6,7 ms + mariadbd 3,9 ms + `docker-proxy`
DB 1,7 ms. Respons besar Karat (DocField 500 baris): 112 ms total, query 500 baris 8,4 ms (waktu sqlx termasuk dekode
debug), sisanya ±100 ms CPU Karat (baris → `Value`, saring field, encode JSON) di build debug.

### 3.2 Data Gate 2 [D]

**Kalender dan commit** (WIB; `git log`; batas milestone dari laporan):

| Milestone | Rentang commit | Commit | Catatan |
| --- | --- | --- | --- |
| M0 | 7 Des 10.41–10.57 (`0389651`..`054696f`) | 7 | Kerja M0 dimulai sebelum commit pertama; review M0 08.30–08.47 |
| M1 | 7 Des 10.57–16.29 (`..a769d1d`) | 50 | Gate 1: H = 5,7 jam dinding |
| M2 | 7 Des 16.29 – 8 Des 08.10 (`..7720085`) | 123 | Termasuk perbaikan review M1 |
| Review M2 | 8 Des 08.10–11.05 (`..5cca9ae`) | 21 | Temuan RULE2/SEC2/QRY2/STATE |
| M3 | 8 Des 11.05 – 11 Des 09.26 (`..2db826c`) | 222 | Enam gelombang, Gerbang 1–6 |

**Ukuran kode** (`crates/**/*.rs`; produksi = baris sebelum `#[cfg(test)]` pertama di `src/`, uji = sisanya +
`tests/`; termasuk harness `karat-difftest`):

| Titik | Produksi | Uji | Skenario `scenarios/**/*.yaml` |
| --- | --- | --- | --- |
| `a769d1d` (akhir M1) | 29.432 | 10.133 | 53 |
| `7720085` (akhir M2) | 53.776 | 21.536 | 248 |
| `5cca9ae` (awal M3) | 54.498 | 22.347 | 261 |
| `2db826c` (HEAD) | 77.606 | 38.673 | 383 (read 216, write 122, desk 17, auth 19, www 8, property 1) |

Diff `crates`+`scenarios`: M1 +58.319/−264, M2 +79.332/−4.147, review M2 +2.633/−262, M3 +93.941/−2.528. Dokumen
(`docs`, SPEC, CLAUDE, CHANGELOG): M1 +10.928, M2 +9.169, M3 +12.595. Uji Rust (`#[test]`/`#[tokio::test]`) di HEAD:
985.

**CI** (`target/ci/history.tsv`, 41 run): M1 4 run (2 lulus); M2 11 (10 lulus); review M2 1 (gagal); M3 25 (19 lulus,
6 gagal). Run penuh M3: median 1.097 s, maks 1.322 s, total 24.083 s (6,7 jam mesin). Tahap `difftest`: 153 s (M1) →
485 s (M2) → 935–1.140 s (M3).

**Pemakaian model** (transkrip `subagents/workflows/*/agent-*.jsonl`, dedupe per `message.id`; harga setara API
Claude Opus 5.5 dari skill `claude-api`, cache 3 Nov 2026: input $4, output $20, cache read $0,20, cache write 5 menit
$5, cache write 1 jam $8 per MTok; semua panggilan subagen bermodel `claude-opus-5-5`):

| Milestone | Workflow | Agen | Panggilan API | Tool call | Output | Cache write | Cache read | "Token subagen" orchestrator | Jam aktif | Biaya setara API |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| M0 (review) | 1 | 25 | 486 | 513 | 0,34 jt | 2,01 jt | 50,3 jt | 2,52 jt | 0,27 | $27 |
| M1 | 3 | 19 | 2.931 | 3.139 | 3,42 jt | 9,00 jt | 947,7 jt | 9,13 jt | 5,61 | $303 |
| M2 (+ review M1) | 4 | 51 | 6.050 | 6.510 | 6,03 jt | 21,97 jt | 2.020,6 jt | 16,07 jt (+3,01 jt gelombang terputus) | 8,09 | $635 |
| M3 (+ review M2) | 9 | 171 | 16.139 | 16.688 | 13,61 jt | 62,55 jt | 3.398,0 jt | 30,54 jt | 24,17 | $1.265 |
| Orchestrator (sesi utama, 7–11 Des) | | | 618 | | 0,81 jt | 5,24 jt (1 jam) | 129,6 jt | | | $84 |
| Subagen lepas (8 Des) | | 3 | 235 | | 0,19 jt | 0,67 jt | 69,8 jt | | | $21 |
| **Total s.d. M3** | | 269 | 26.459 | | 24,4 jt | 101,4 jt | 6.616 jt | | 38,1 | **±$2.335** |

Riset M4 (workflow ini, masih berjalan saat diukur): 6 agen, $60.

- Komposisi biaya M3: cache read $680 (54%), cache write $313 (25%), output $272 (21%), input ±$0.
- **Angka "token subagen" orchestrator bukan konsumsi.** Untuk gelombang 6 M3, Σ per agen (input + cache write + cache
  read) **panggilan terakhir** = 4.940.968, praktis sama dengan angka orchestrator 4.941.275; tool call 1.958 = 1.958;
  rentang 14.016 s = 14.016 s. Token yang benar-benar diproses gelombang itu 375,6 jt (±76×).
- "Jam aktif" = gabungan interval [timestamp pertama, terakhir] tiap agen per workflow. Rentang workflow
  `wf_8480f32a-a08` (gelombang 3 M3) 41 jam tetapi aktifnya 3,8 jam; rentang workflow tidak boleh dipakai sebagai
  kecepatan.
- Laju relatif: M2 = 8,1 jam aktif (1,4 H; laporan M2 1,7–1,9 H dari waktu commit, termasuk waktu orchestrator), M3 =
  24,2 jam aktif (**4,2 H**, perkiraan Gate 1 2–2,5 H, revisi laporan M2 2,5–3 H). M3 memakan 2,9 hari kalender.

## 4. Keadaan Karat sekarang

Nyata:

- `karat serve`: runtime tokio multi-thread (`#[tokio::main]`, 8 worker di host ini; `TOKIO_WORKER_THREADS` dihormati
  [K]), pool MariaDB per site `KARAT_DB_MAX_CONNECTIONS` (bawaan 16, K18), pool lepas untuk bacaan konfigurasi
  (`detached.rs`), `ACQUIRE_TIMEOUT` 30 s, tanpa batas request serentak (K19 terbuka).
- Override `FRAPPE_DB_HOST`/`FRAPPE_DB_PORT`/`FRAPPE_REDIS_CACHE` ([K]: Karat jalan dengan DB 10.0.2.3:3306).
- Log JSON satu baris per request dengan `duration_ms` dan `queries` (NFR-4); `RUST_LOG=sqlx::query=debug` merekam
  setiap statement beserta `elapsed` dan `rows_returned` (dipakai riset ini).
- Respons titik benchmark identik dengan oracle (md5 body, status) untuk semua varian yang diukur.

Belum ada / stub / salah:

- Tidak ada `docs/bench.md`, skrip benchmark, target `make bench`, maupun alat oha di repo atau host (`which oha`
  kosong). Makefile menyebut "bench" hanya di komentar struktur SPEC.
- Satu-satunya binary adalah build debug (`[profile.dev]` tanpa `opt-level`; hanya `karat-difftest`, `regex-automata`,
  `serde_json`, `indexmap` di opt-level 2). Tidak ada `target/release`. NFR-2 tidak bermakna diukur dengan build ini.
- Tiga query per request yang di-cache upstream (bagian 2.2) dan empat di getdoc (bagian 2.5).
- L1 meta tanpa batas: 177–191 MB setelah semua form meta dimuat (bagian 2.7).
- Baris `docs/stubs.md` yang bersinggungan: tidak ada stub khusus benchmark. Yang terlihat selama riset: S-PERM-01
  (hook `permission_query_conditions`, M4) pada 27 DocType termasuk `File`; S-DOC-09 (`clear_document_cache` no-op
  karena Karat tidak meng-cache dokumen) menjadi relevan bila cache info User ditambahkan; S-BOOT-01 (fingerprint 23
  query per `/desk`) relevan bila `/desk` kelak dibenchmark.

## 5. Kebutuhan M4

### 5.1 Wajib nyata

| ID | Kebutuhan | Acuan |
| --- | --- | --- |
| B1 | Binary teroptimasi untuk benchmark: `cargo build --release -p karat-cli` (atau profile `bench`) dengan `CARGO_TARGET_DIR` di disk `/mnt/01DBBA1D2B3C1F60` (disk root tinggal ±12 GB). Butuh izin orchestrator karena aturan agen saat ini melarang target dir tambahan dan `--release` | SPEC.md:461 (NFR-2), SPEC.md:549 |
| B2 | oha 1.17.0 sebagai **alat**, bukan crate: unduh `oha-linux-amd64` rilis GitHub ke `target/tools/oha` (gitignored), dipatok sha256 `85c6eb98066b8c8bd513b2dd96fafd8f9863249ea653606bae1ca2e3a75c43d2` (cocok dengan `digest` API rilis, [K]). Tanpa sudo. Tidak masuk `docs/deps.md` (aturan itu untuk dependency Cargo); versi dan sha256 dicatat di `docs/bench.md` | SPEC.md:592 |
| B3 | `scripts/bench.sh` + `make bench`: titik ukur tetap (5.4), pemanasan, tiga ulangan berselang-seling, akuntansi CPU per komponen, memori, keluaran JSON mentah ke `target/bench/<stempel>/`, ringkasan Markdown | SPEC.md:592 ("Di M4, lalu tiap milestone") |
| B4 | `docs/bench.md`: lingkungan (CPU, RAM, kernel, versi oracle/MariaDB/Redis, commit, profil build, setelan gunicorn dan pool), metode, tabel hasil, rasio terhadap target, putusan, dan **usulan revisi angka NFR-2** | SPEC.md:456 ("target awal yang direvisi setelah benchmark pertama di M4"), SPEC.md:549 |
| B5 | Memori idle diukur dengan definisi tertulis (5.4 M1–M4); bila M4 (semua form meta) > 150 MB pada build release, putuskan: batasi L1 meta seperti `ClientCache` (1024 kunci, TTL 600 s) atau simpan bundle form meta sebagai byte JSON, bukan pohon `Value` | NFR-2, NFR-8 (SPEC.md:467) |
| B6 | Laporan Gate 2 memakai data bagian 3.2 yang diperbarui sampai penutupan M4 (kerangka 7.6) | SPEC.md:550 |

Disarankan di M4 bila hasil release di bawah 3× (diputuskan setelah B1–B3 mengukur):

| ID | Kebutuhan | Alasan |
| --- | --- | --- |
| B7 | Cache info User setara `get_cached_value("User")` di Redis Karat, dengan invalidasi `clear_document_cache` saat User disimpan (menghapus S-DOC-09 bagian cache dokumen) | −1 SELECT per request; upstream juga cache |
| B8 | Peta Permission Type per proses setara `@site_cache`, dibuang saat Permission Type disimpan/dihapus atau `clear_cache` global | −1 SELECT per request di list dan getdoc; tetap dibaca di luar transaksi (M3-D5) |
| B9 | Peta Server Script `permission_query` setara `client_cache` `server_script_map` (L1 ber-epoch, invalidasi saat Server Script disimpan) | −1 SELECT per list |
| B10 | Opsi `--max-inflight N` / `KARAT_MAX_INFLIGHT` (antre, bukan tolak) untuk deployment; bawaan mati | Jawaban K19 (bagian 6.8) |

### 5.2 Boleh ditunda

| Butir | Milestone | Jangkar | Alasan |
| --- | --- | --- | --- |
| Benchmark berkala per milestone (pakai ulang B3) | M5, M6, M7 | SPEC.md:592 | Hanya kerangka yang wajib di M4 |
| Titik tulis (`savedocs`, insert, submit) | M5 | SPEC.md:461 (NFR-2 hanya menyebut GET resource dan getdoc) | Bergantung pada seri/fsync; tidak di NFR-2 |
| Kesetaraan gzip/HTTP2 | M7 | DEV-10 (`docs/deviations.md:28`) | Lapisan transport; benchmark tanpa `Accept-Encoding` |
| Pembanding oracle yang disetel (`GUNICORN_WORKERS = 2×core+1`) | Gate 2 (keputusan user) | `reference/frappe_docker/docs/02-setup/04-env-variables.md:164` | Mengubah konfigurasi oracle dilarang bagi agen |
| Skala koneksi socket.io dan 100 site | M5–M7 | SPEC.md:467 (NFR-8) | Di luar NFR-2 |
| Port penuh `_prefetch_link_values`/`value_cache` | M5 | `docs/m3/report.md` bagian 11 | Bukan jalur benchmark |

### 5.3 Baris stub

Tidak ada baris `docs/stubs.md` yang terhapus atau terpecah oleh pekerjaan benchmark. Bila B7 dikerjakan, bagian
`clear_cache`/`clear_document_cache` no-op di S-DOC-09 menjadi nyata untuk User (koordinasi dengan pemilik FR-RT yang
menghapus sisa S-DOC-09).

### 5.4 Titik ukur yang diusulkan untuk `docs/bench.md`

| ID | Request | Auth | c | Fungsi |
| --- | --- | --- | --- | --- |
| T1 | `GET /api/resource/KT%20Simple` | Administrator sesi | 1, 8, 32 | Titik utama NFR-2 |
| T2 | `?fields=["*"]&limit=20` | Administrator sesi | 8 | Lebar kolom |
| T3 | `DocField?fields=["*"]&limit=500` | Administrator sesi | 8 | Payload besar (risiko terbesar) |
| T4 | T1 | `user_limited` sesi | 8 | Permission penuh |
| T5 | T1 | `user_perm` sesi | 8 | User Permission |
| T6 | T1 | `user_limited` token | 8 | Token (menulis 2 UPDATE + COMMIT per request) |
| T7 | `getdoc` KT Simple `kt-simple-seed-1` | Administrator sesi | 1 (n ≥ 2.000), 8 | p99 NFR-2 |
| T8 | `getdoc` KT Parent `KTP-00005` | Administrator sesi | 1, 8 | getdoc dengan child |
| T9 | `getdoc` KT Simple | `user_limited` sesi | 1, 8 | getdoc user terbatas |
| T10 | `GET /api/method/ping` | Guest | 8 | Lantai overhead kerangka |

Memori: M1 Karat baru start; M2 setelah semua titik; M3 setelah Playwright `desk-slice` + E2E `user_limited`, diam 60
detik (definisi "idle" yang diusulkan untuk target 150 MB); M4 setelah `getdoctype` semua DocType (kasus terburuk,
dilaporkan). Oracle: per worker `VmRSS + VmSwap` dan PSS (`/proc/<pid>/smaps_rollup` di container), plus master.

Varian konfigurasi yang dilaporkan: (a) resmi = oracle apa adanya (2 × 4, K18) vs Karat release pool 16 dengan DB dan
Redis langsung ke IP container (topologi setara gunicorn → db); (b) Karat lewat `docker-proxy` (setelan CI); (c) Karat
`TOKIO_WORKER_THREADS=2` (anggaran CPU setara 2 worker); (d) metrik efisiensi request per detik-CPU seluruh tumpukan.

### 5.5 Fixture v4

Tidak wajib untuk NFR-2: semua titik memakai seed yang ada. Opsional: 1.000 baris KT Simple `ktbench-*` (atau DocType
`KT Bench` sendiri) di fixture v4 agar list dan `get_count` diukur pada tabel yang tidak muat dalam satu halaman. Bila
dipilih, masuk jendela eksklusif oracle fixture v4 dan snapshot ulang; jangan dibuat di oracle hidup.

## 6. Jebakan dan kasus tepi

1. **Build debug menyesatkan.** Karat debug memakai ±5 ms CPU per list (lebih mahal dari Python 3,7–4,0 ms) dan 4×
   lebih lambat dari oracle untuk 500 baris. Tidak ada angka NFR-2 yang boleh diambil dari `target/debug`.
2. **Topologi tidak setara.** Karat ke MariaDB dan Redis lewat `docker-proxy` userland yang memakan 0,84–0,88 ms + 0,20
   ms CPU per request; oracle ke DB langsung. Resolusi IP container saat bench (`docker inspect`), karena IP berubah
   bila container dibuat ulang.
3. **Konfigurasi oracle bukan setelan produksi.** 2 worker gthread terikat GIL ±2,5 core; frappe_docker sendiri
   menyarankan `2×core+1`. "3× oracle" pada setelan ini lebih lemah daripada 3× oracle yang disetel. Laporkan juga
   metrik per detik-CPU dan varian Karat 2 thread.
4. **Host 4 core fisik dipakai bersama.** Load generator, Karat, MariaDB, docker-proxy, dan layanan produksi berebut
   CPU. Angka c=8 oracle bervariasi 586–665 rps antar run; satu run Karat terkena 2,58 detik-CPU gunicorn dari agen lain.
   Worker oracle sebagian di swap (34–66 MB) sehingga p99 oracle bisa memuat page fault.
5. **gzip.** oha mengirim `Accept-Encoding` kecuali `--disable-compression`; nginx oracle mengompres JSON (745 KB → 28
   KB), Karat tidak (DEV-10). Ukur tanpa kompresi; catat ukuran transfer.
6. **Data tidak sama.** Oracle hidup bisa memuat dokumen sisa run (KT Simple 44 vs 43 baris, File 19 vs 14). Bench resmi
   memeriksa jumlah baris tabel titik ukur di kedua DB sebelum mulai, atau jalan tepat setelah pemulihan gerbang.
7. **Jalur token menulis** (2 UPDATE + COMMIT per request) di kedua sisi; titik T6 mengukur fsync dan kunci baris, dan
   mengubah `last_active` `user_limited` oracle.
8. **K19 dari sisi benchmark.** Pada c=64 Karat (pool 16 maupun 8) tidak memberi error dan latensinya naik linear;
   pool sudah menjadi pembatas efektif kerja DB karena setiap request memegang satu koneksi selama transaksi. Antrean
   setara gunicorn tidak menaikkan throughput baca dan bisa menurunkannya. Risiko yang tersisa: beban berlebih
   berkepanjangan membuat request menunggu `ACQUIRE_TIMEOUT` 30 s lalu gagal 5xx, sedangkan oracle mengantre di
   backlog/nginx sampai `proxy_read_timeout` 120 s (504). Hasil P1 dingin K19 (21/50 vs 43/50) adalah soal kontensi
   tulis serentak, bukan throughput. Saran: B10 opsional, bawaan mati, diputuskan user.
9. **Pemanasan.** `ClientCache` oracle ber-TTL lokal 10 menit dan tiap worker punya L1 sendiri; pemanasan harus
   menyentuh kedua worker (c ≥ 8, ≥ 500 request) dan terjadi tepat sebelum tiap titik. Karat: L1 tanpa TTL; request
   pertama list DocField memuat meta dengan ±30 query (bagian 3.1).
10. **Statistik p99.** Pada c=1 selama 5 detik hanya ±420 sampel getdoc, sehingga p99 ditentukan ±4 request. Gunakan
    `-n 2000` atau lebih per titik p99 dan median dari tiga ulangan.
11. **Login paralel user yang sama 500** (Gate 1 kejutan 13): login semua user serial sebelum bench, lalu pakai cookie.
12. **Upstream `@site_cache` Permission Type basi antarproses**: `clear_cache()` di `on_update` hanya mengosongkan
    proses yang menyimpan ([S] `permission_type.py:71`, `caching.py:114`). Karat satu proses sehingga cache B8 yang
    dibuang saat simpan lebih konsisten dari upstream; perbedaan hanya terlihat di oracle multi-worker dan tidak perlu
    ditiru.
13. **Single di `/api/resource` 500 di kedua sisi** (bagian 2.6): bug upstream yang terlihat dari luar dan sudah ditiru;
    jangan dijadikan titik ukur.
14. **`--preload` dan swap mengaburkan memori oracle**: RSS master 8 MB padahal 66 MB di swap. Laporkan `VmRSS + VmSwap`
    dan PSS, bukan RSS saja.

## 7. Usulan desain

### 7.1 `scripts/bench.sh` (repo, M4)

- Prasyarat: `target/tools/oha` dengan sha256 terpatok (unduh bila belum ada), binary release dari `CARGO_TARGET_DIR`
  yang ditentukan, oracle jalan, DB Karat `karat_bench` dipulihkan dari snapshot (`scripts/karat-env.sh`), Redis prefix
  dikosongkan.
- Penjaga sopan: batal bila load 1 menit > 2,5 atau ada `karat serve`/difftest lain yang menyentuh oracle; durasi per
  titik 10 s + pemanasan 2 s; c maksimum 64 hanya 5 s; total ±12 menit.
- Login serial semua user; cookie disimpan di `target/bench/<stempel>/` (gitignored) dan dihapus di akhir.
- Urutan per titik: O, K, O, K, O, K; ambil median rps dan p99 dari run median.
- Akuntansi CPU per komponen dari `/proc` (gunicorn worker, nginx oracle, mariadbd, docker-proxy, redis, karat);
  keluaran: rps, p50/p90/p99/p99.9, status, error, ukuran body, detik-CPU per request, request per detik-CPU.
- Memori M1–M4 (5.4).
- Ringkasan Markdown siap tempel ke `docs/bench.md`; JSON mentah tetap di `target/bench`.
- Kerangka skrip scratch riset ini (dipakai ulang): `/tmp/claude-1001/s/655688306844/scratchpad/m4-plan/bench/bench.sh`
  (pemanggil oha), `cpu.py` (detik-CPU per kelompok PID), `dbstat.sh` (selisih `SHOW GLOBAL STATUS`).

### 7.2 Perubahan Rust (opsional, B7–B10)

- B8: `karat-perm/src/rights.rs`: `doctype_ptype_map` dari `site.ext` ber-epoch (`EpochMap`, `CacheKind` baru atau
  `Meta`) yang dinaikkan oleh simpan/hapus Permission Type dan `clear_cache` global; bacaan miss tetap lewat koneksi
  lepas (M3-D5).
- B9: `karat-perm/src/hooks.rs:permission_query_scripts`: pindah dari cache per request ke L1 ber-epoch, invalidasi
  di jalur simpan Server Script (Server Script sendiri masih D-4 di M4, jadi invalidasi cukup lewat `clear_cache`).
- B7: `karat-auth` info user: kunci Redis Karat setara `document_cache` User, dibuang di `clear_document_cache` User
  (jalur simpan User di karat-doc) dan logout/ganti password; L1 tidak dipakai (hindari salinan ganda, peringatan
  `ClientCache`).
- B10: `karat-http/src/lib.rs:serve`: `tower::limit::ConcurrencyLimitLayer` (fitur `limit` crate `tower` yang sudah
  ada; perubahan fitur dicatat di `docs/deps.md`), flag di `karat-cli/src/main.rs:ServeArgs` dengan validasi bertipe
  seperti `parse_pool_size`.
- B5 bila perlu: `karat-meta/src/form.rs`/`cache.rs`: batas 1024 kunci + TTL 600 s meniru `ClientCache`, atau bundle form
  meta disimpan sebagai `Arc<str>` JSON dan di-splice ke respons.

### 7.3 Skenario difftest

| File | Isi singkat |
| --- | --- |
| `read/bench/points.yaml` | Setiap request T1–T10 persis seperti dibenchmark (URL, header, user), dibandingkan status dan body: menjamin kedua sisi mengerjakan hal yang sama. `isolation: shared`, baca saja kecuali T6 (abaikan `tabUser.last_active`/`tabSessions` seperti skenario token yang ada) |
| `read/bench/payload_big.yaml` | `DocField fields=["*"] limit=500` dan `limit=0` Administrator: body sama (urutan baris ditentukan `order_by` eksplisit) |
| `read/perm/ptype_cache.yaml` (bila B8) | Hak kustom Permission Type terlihat di `getdoctype`/`has_permission` sebelum dan sesudah cache hangat; tidak menulis Permission Type (dilarang di oracle hidup), jadi invalidasi diuji di uji DB |

### 7.4 Uji E2E

Tidak ada spec baru untuk benchmark. `scripts/bench.sh` membaca memori M3 setelah run Playwright E2E `user_limited`
milik tahap Desk (pemilik E2E), sehingga definisi "idle" terikat ke alur nyata.

### 7.5 Uji unit dan DB

- `karat-perm`: cache ptype hangat tidak membaca DB; simpan Permission Type menaikkan epoch; bacaan miss lewat koneksi
  lepas (perekam `Tx` M3-D5: nol statement di transaksi sebelum `getseries`).
- `karat-perm`: peta Server Script dibuang oleh `clear_cache`.
- `karat-auth`: info User dari Redis; simpan User/ganti password membuangnya; Redis mati = baca DB (fail-open, M2-D1).
- `karat-cli`: `--max-inflight` 0/bukan angka ditolak; bawaan mati.
- `karat-http`: dengan batas N, request ke-N+1 menunggu, tidak ditolak.
- Uji jumlah query: list Administrator hangat = 1 SELECT data + BEGIN/ROLLBACK (bila B7–B9), dicek lewat log `queries`.

### 7.6 Kerangka laporan Gate 2 (`docs/gate2.md` atau `docs/m4/report.md` bagian Gate 2)

1. Ringkasan dan rekomendasi lanjut/berhenti beserta syarat.
2. Acceptance M4 (lima butir SPEC) dan DoD.
3. Kecepatan aktual: tabel per milestone (kalender, jam aktif, agen-jam, commit, baris produksi/uji, skenario, run CI,
   rasio H), perbandingan dengan perkiraan Gate 1 bagian 9 dan laporan M2/M3, revisi M5–M6.
4. Biaya: token per kategori dan biaya setara API per milestone (metode 7.7), waktu mesin CI, jam review manusia
   (diisi user), catatan bahwa tagihan langganan bisa berbeda dari harga API.
5. Performa: ringkasan `docs/bench.md`, putusan NFR-2, usulan revisi angka.
6. Deviasi dan stub: DEV per kelompok (baru di M4), errata E-1..E-n, tabel ADR 0003/E-15, keputusan pengecualian biaya
   S-DOC-13/15/20.
7. Mutu: konvergensi review (putaran L1 13/11/11/13 temuan), run CI gagal per penyebab (M3: 6 dari 25), nondeterminisme.
8. Risiko, rekomendasi, pertanyaan user.

### 7.7 Metode biaya yang bisa diulang (skrip di luar repo)

Transkrip berisi percakapan dan tidak boleh disalin ke repo; skripnya tetap di scratch atau di luar repo. Algoritma:

1. Untuk setiap `subagents/workflows/wf_*/agent-*.jsonl`, baca baris `type == "assistant"`; ambil `message.usage` sekali
   per `message.id` (satu respons ditulis ke beberapa baris dengan usage sama; tanpa dedupe hitungan naik ±2×).
2. Jumlahkan `input_tokens`, `cache_creation.ephemeral_5m_input_tokens`, `cache_creation.ephemeral_1h_input_tokens`,
   `cache_read_input_tokens`, `output_tokens`; hitung blok `tool_use` unik per `id`.
3. Jam aktif: gabungan interval [timestamp pertama, terakhir] per agen. Agen-jam: jumlah durasi agen.
4. Petakan workflow ke milestone lewat label `started` di `journal.jsonl` dan waktunya.
5. Biaya = Σ token × harga per model (`message.model`); harga diambil dari daftar harga resmi saat laporan ditulis
   (skill `claude-api`, `shared/live-sources.md` baris Pricing), bukan dari ingatan.
6. Tambahkan sesi utama orchestrator (`<session>.jsonl`) dan `subagents/agent-*.jsonl` di luar workflow.
7. Laporkan juga angka gaya orchestrator (konteks panggilan terakhir) dengan label yang jelas, supaya bisa
   dibandingkan dengan laporan sebelumnya.

Skrip riset ini: `/tmp/claude-1001/s/655688306844/scratchpad/m4-plan/bench/usage.py`, `cost.py`, `active.py`, `loc.py`
(scratch bisa terhapus; algoritma di atas cukup untuk menulis ulang ±150 baris Python).

## 8. Perkiraan ukuran dan urutan kerja

| Pekerjaan | Produksi | Uji | Skenario |
| --- | --- | --- | --- |
| B2–B3 `scripts/bench.sh` + ringkasan Python + `make bench` | 300–450 baris skrip | uji asap `--dry-run` ±30 | 0 |
| B4 `docs/bench.md` | ±200–300 baris dokumen | | |
| Skenario titik bench | | | 2 file, ±25 langkah |
| B7–B9 cache (opsional) | 150–250 baris Rust | 200–300 baris | 1 |
| B10 limiter (opsional) | 30–60 | 60–100 | 0 |
| B5 batas L1 meta (bila perlu) | 80–200 | 100–150 | 0 |
| Laporan Gate 2 + pembaruan data | ±300 baris dokumen | | |

Urutan:

1. Keputusan orchestrator: izin build release di `/mnt`, IP langsung untuk DB/Redis Karat, definisi memori idle.
2. Skenario `read/bench/*` (harus lulus sebelum mengukur).
3. B1–B3, run pertama di jendela tanpa agen lain (gerbang), lalu B4 dengan putusan dan revisi angka.
4. Bila T1/T3/T7 di bawah target: B7–B9 lalu ukur ulang; B5 bila memori M3 > 150 MB.
5. Data Gate 2 dihitung ulang saat penutupan M4 (7.7), laporan Gate 2.

Perkiraan waktu agen: 2–4 jam aktif untuk B1–B4 dan skenario (sebagian besar menunggu build release dan pengukuran),
+3–5 jam bila B7–B10 dan B5 dikerjakan. Build release workspace penuh di host ini belum diukur (perkiraan 5–15 menit,
disk beberapa GB).
