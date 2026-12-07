# M2: infrastruktur (Redis milik Karat, harness, fixture data, suite `read/`, stub M2)

Catatan riset infrastruktur M2 (SPEC "M2: baca lengkap", "Larangan berbagi state", "Strategi testing"). Isinya:
(a) Redis milik Karat yang mengakhiri D-1, (b) kecukupan fixture data dan cara menambahnya, (c) matriks suite
difftest `read/` minimal 150 skenario dan property test 1.000 kombinasi filter, (d) daftar semua stub ber-milestone
M2. Ditulis 7 Des 2026 terhadap oracle v16.63.1 yang sedang berjalan, `reference/frappe` (tag v16.63.1), dan kode
Karat HEAD (`2de37a8`). Path source upstream relatif ke `reference/frappe/frappe/` kecuali disebut lain.

Penanda verifikasi:

- **[O]**: diamati langsung di oracle: request HTTP, atau perintah baca Redis oracle (`SCAN`, `TYPE`, `TTL`, `HLEN`,
  `LLEN`, `LINDEX`, dan `MONITOR` beberapa detik selama satu alur login `user_limited`).
- **[K]**: `bench console` oracle tanpa menulis DB (SQL dari `frappe.get_list(..., run=0)`, lalu `rollback`).
- **[DB]**: query ke salinan snapshot di DB pribadi `karat_m2infra` (dipulihkan dari `fixtures/snapshot.sql.gz`,
  sudah di-drop setelah riset).
- **[E]**: pemeriksaan lingkungan server (port, image Docker, `cargo info`, `cargo deny` pada proyek probe di
  scratchpad).
- **[S]**: hanya dari membaca source.

Jejak riset di oracle: login/logout `user_limited` satu kali (cache Redis user itu ikut dibersihkan `clear_cache`
login, seperti login biasa), login/logout Administrator satu kali untuk mengukur latensi; tidak ada dokumen yang
ditulis. Klien `MONITOR` yang tertinggal dimatikan dengan `CLIENT KILL ID` (hanya klien milik saya). File
sementara di container dihapus. Karat pribadi (port 18177) sudah dimatikan.

## 0. Ringkasan

- **State D-1 di Karat ada 10 jenis** (bagian 2.2), semuanya di `Site::ext`. Upstream membaginya menjadi tiga
  kelas yang perlu diperlakukan berbeda: (A) state yang **hidup di Redis** dan terlihat dari luar atau harus bertahan
  lintas proses: `session`, `_user_settings`, `insert_queue_for_*`, `bootinfo`, `metadata_version`,
  `unseen_notes::*`; (B) cache turunan DB yang cukup L1 in-process plus **invalidasi lintas proses** (meta, Single,
  `installed_apps`, aset/template); (C) cache yang di upstream juga lokal proses (config site TTL 60 detik lewat
  `site_cache`, bukan Redis).
- **Usulan topologi**: satu container Redis milik Karat, compose project sendiri `karat-redis`, image `redis:7.2`
  yang sudah ada di server, port **127.0.0.1:6320** (bebas [E]; 6379 dipakai Redis sistem, 6380 valkey dtamu,
  11000/13000 bench v15 produksi). Isolasi antar site dan antar instans Karat (dev, difftest, DB pribadi agen) lewat
  prefix kunci upstream `<db_name>|`. Harness **tidak pernah `FLUSHALL`** Redis Karat; yang dikosongkan hanya kunci
  `<db_name>|*` milik DB yang dipulihkan.
- **Crate**: `redis` (redis-rs) **1.8.x**, sesuai SPEC ("`redis` dengan connection manager async"). `fred` ditolak:
  rilis terakhir 10.1.0 pada 27 Feb 2025 [E]. **Kejutan**: `redis` 1.8.4 menarik `xxhash-rust` (lisensi BSL-1.0)
  secara wajib, sehingga `cargo deny check` Karat **gagal** tanpa pengecualian lisensi [E].
- **Bug upstream yang terlihat dan harus ditiru** [O]: hook `on_login` (`note._get_unseen_notes`) berjalan saat
  `frappe.session.user` masih `Guest`, jadi login menulis `unseen_notes::Guest`; logout menulis
  `unseen_notes::<user yang keluar>`. Boot membaca `unseen_notes::<user>`, sehingga catatan yang tampil di boot
  adalah hasil hitung saat logout sebelumnya, bukan saat login. Karat M1 menghitung ulang di boot (S-BOOT-23).
- **Fixture snapshot tidak cukup** untuk 150 skenario `read/` yang bermakna dan property test [DB]: KT Simple hanya 3
  baris yang nyaris seragam (status `Open`, `posting_date`/`user`/`notes` NULL), KT Parent, KT Child,
  KT Submittable, KT Series kosong, tidak ada data Date/Datetime/Time non-NULL di DocType KT, tidak ada Check yang
  bisa di-list, tidak ada pohon (nested set), tidak ada API key. Dengan data yang ada saja, perkiraan realistis
  sekitar 127 skenario.
- **Usulan fixture v2** (bagian 5.3): DocType baru `KT Types` (semua fieldtype yang bisa difilter, `sort_field`
  bukan `creation`, field permlevel tersembunyi dan `mask`), `KT Tree` (nested set tanpa controller, `lft`/`rgt`
  di-seed), `KT Owned` (`if_owner`, selaras docs/m2/perm.md 7.7), plus seed deterministik untuk semua DocType KT dan
  API key. Biayanya satu **jendela eksklusif oracle** sekitar 30–45 menit (rebuild lapis fixture saja, container
  oracle dibuat ulang, `bench migrate`, snapshot ulang, rekam ulang boot S-BOOT-01). Waktu yang aman: tepat setelah
  gelombang riset M2 selesai, sebelum gelombang implementasi paralel.
- **Suite**: target 170–200 file di `read/` (29 sudah ada), dikelompokkan per subdirektori; hanya matriks operator
  x fieldtype yang dihasilkan generator, sisanya ditulis tangan. **Property test** sebagai mode `karat-difftest
  --property` dengan `proptest` (`TestRunner` + seed ChaCha tetap), dijalankan tepat setelah pemulihan DB; biaya
  sekitar 30–60 detik (oracle menjawab `get_list` sekitar 5 ms, Karat debug sekitar 3,5 ms [O]).
- **Stub M2**: 30 baris (bagian 5.4). Pemilik utama: infra 8 (S-HTTP-13/14, S-WWW-13, S-BOOT-23/24/25,
  S-AUTH-10, S-MISC-04), perm 8, auth 7, meta/boot 3 (S-META-01 bersama infra), query 2, api 2. Delapan belas bisa
  dihapus penuh (S-QUERY-02 bersyarat); dua belas hanya bisa dipersempit karena bagian lainnya milik milestone lain.

## 1. Sumber upstream yang dibaca

| File | Fungsi (baris) | Isi |
| --- | --- | --- |
| `utils/redis_wrapper.py` | `RedisWrapper.make_key` (60) | Prefix `"<conf.db_name>|<key>"`, `user:<user>:<key>` bila `user`, tanpa prefix bila `shared=True` |
| | `set_value` (72), `get_value`/`_get_value_with_size` (92–137) | `pickle.dumps(protocol=5)`, `SET ... EX`, `frappe.local.cache` per request, `ConnectionError` ditelan |
| | `get_keys` (159), `delete_keys` (169), `delete_value` | `KEYS <prefix><key>*` lalu `UNLINK` |
| | `rpush` (199), `lpop`, `llen` | List mentah (nilai **tidak** di-pickle) |
| | `hset` (220), `hget` (264), `hdel` (291), `hdel_names` (340) | Hash, nilai di-pickle, `hdel_names` lewat pipeline (`MULTI`/`EXEC` [O]) |
| | `setup_cache` (400) | `RedisWrapper.from_url(conf.redis_cache)`; sentinel opsional |
| | `ClientCache` (483–754) | Cache lokal proses (TTL 10 menit, 1024 kunci) + `CLIENT TRACKING ... redirect` + pub/sub `__redis__:invalidate` dan `clear_persistent_cache`; FLUSHALL (`data is None`) mengosongkan cache lokal; putus koneksi lebih dari 10 kali mematikan cache (`healthy=False`) |
| `cache_manager.py` | `bench_cache_keys`, `global_cache_keys`, `user_cache_keys` (21–79) | Daftar kunci; `user_cache_keys` = 17 hash per user (`bootinfo`, `roles`, `user_permissions`, `home_page`, ...) |
| | `clear_user_cache` (92), `clear_defaults_cache` (124), `clear_doctype_cache` (132), `_clear_doctype_cache_from_redis` (147) | Invalidasi per user dan per DocType, juga setelah commit/rollback |
| | `clear_cache` (297), `reset_metadata_version` (342) | Hapus semua kunci site kecuali `persistent_cache_keys`; `metadata_version` = `generate_hash()` di `client_cache` |
| `hooks.py` | `persistent_cache_keys` (621) | `changelog-*`, `insert_queue_for_*`, `recorder-*`, `rl:*`, `concurrency:*`, ... tidak dihapus `clear_cache()` |
| `sessions.py` | `delete_session` (~95–130), `get` (157–224), `insert_session_record` (343), `get_session_data_from_cache` (403), `update` (448) | Hash `session` (field = `sid_hash`), cache `bootinfo`, `user_recent`, `metadata_version`, pesan "Redis cache server not running" |
| `auth.py` | `LoginManager.login` (150), `post_login` (175), `setup_boot_cache` (190), `make_session` (235), `run_trigger` (338), `login_as` (364), `logout` (375) | `clear_cache(user)` saat login, hook `on_login` sebelum `make_session`, logout memanggil `login_as_guest` → `post_login` |
| `desk/doctype/note/note.py` | `get_unseen_notes` (85), `reset_notes` (95), `_get_unseen_notes` (100–119), `Note.clear_cache` (44) | Kunci `unseen_notes::<frappe.session.user>` |
| `model/utils/user_settings.py` | `get_user_settings` (13), `update_user_settings` (31), `sync_user_settings` (58) | Hash `_user_settings`, field `<doctype>::<user>`, nilai string `json.dumps` (di-pickle) |
| `deferred_insert.py` | `deferred_insert` (15), `save_to_db` (27) | `RPUSH insert_queue_for_<doctype>` string `json.dumps`; fallback insert langsung saat `ConnectionError` |
| `config.py` | `_cached_get_site_config`/`_cached_get_common_site_config` (149–150) | `site_cache(ttl=60, maxsize=16)`: cache **lokal proses**, bukan Redis |
| `utils/caching.py` | `site_cache` (78), `redis_cache` (170) | TTL default `redis_cache` 3600 detik |
| `model/meta.py` | `get_meta` (68), `clear_meta_cache` (92) | `client_cache` `doctype_meta::<dt>` |
| `desk/form/meta.py` | `get_meta` (~30–41) | `client_cache` `doctype_form_meta::<dt>` |
| `model/document.py` | `get_cached_doc` (4009), `_set_document_in_cache` (4026, TTL 3600), `clear_document_cache` (4051) | `document_cache::<dt>::<name>` |
| `core/doctype/system_settings/system_settings.py` | `get_system_settings` (280), `clear_system_settings_cache` | `client_cache.get_doc("System Settings")` |
| `database/database.py` | `estimate_count` (1370) | `estimate_count::tab<dt>` TTL 3600 |
| `database/operator_map.py`, `database/utils.py`, `database/query.py` | `OPERATOR_MAP` (138), `NestedSetHierarchy` (21), nested set (712–737), `get_nested_set_hierarchy_result` (2285) | Daftar operator untuk matriks filter; nested set hanya butuh kolom `lft`/`rgt` |
| `api/v1.py`, `api/v2.py` | `url_rules` (v1 147–153, v2 289–331) | Rute baca REST untuk matriks |
| `utils/error.py` | `log_error` (43–88) | Error Log masuk `deferred_insert` bila `flags.read_only`, `defer_insert`, atau transaksi baca-saja |

Kode Karat yang dibaca: `crates/karat-core/src/{site,extensions,config}.rs`, `crates/karat-db/src/{sites,singles,
globals}.rs`, `crates/karat-auth/src/session.rs`, `crates/karat-meta/src/{cache,schema,user_settings}.rs`,
`crates/karat-desk/src/{deferred_insert.rs,boot/keys.rs,boot/snapshot.rs,www/env.rs}`, `crates/karat-http/src/
state.rs`, `crates/karat-difftest/src/{main,scenario}.rs`, `scripts/{harness,difftest,e2e-karat,ci,karat-env,
snapshot}.sh`, `oracle/{compose.yaml,up.sh,build.sh,Containerfile}`, `oracle/apps/karat_fixtures/**`.

## 2. Perilaku presisi

### 2.1 Cara upstream memakai Redis [S, O]

1. **Satu koneksi per proses** untuk `frappe.cache` (`RedisWrapper.from_url(conf.redis_cache)`), dibuat di
   `frappe.init` dari config bench (`redis_cache` di `common_site_config.json`). Semua site di bench berbagi server
   yang sama; isolasi hanya lewat prefix `"<db_name>|"` (`make_key`). Kunci `shared=True` tanpa prefix (contoh nyata
   di oracle [O]: `assets_json`, `concurrency:frappe.utils.print_format.download_pdf` dan `:capacity`).
2. **Format nilai**: `pickle.dumps(val, protocol=5)` untuk `set_value`/`hset`; list `rpush`/`lpush` menyimpan string
   mentah. Contoh [O]: elemen `insert_queue_for_Route History` adalah teks
   `[{"user": "Administrator", "route": "List/KT Simple/List", "creation": "2026-12-07 16:06:01"}]` (pemisah default
   `json.dumps`), sedangkan `metadata_version` berupa string pickle 71 byte (hash 56 hex + overhead pickle).
   Karena SPEC melarang berbagi Redis dengan Frappe, Karat **tidak perlu** kompatibel pickle; format internal bebas.
3. **Cache lokal per request** (`frappe.local.cache`): `hget` dan `get_value` kedua dalam request yang sama tidak ke
   Redis. **`client_cache`** menambah cache lokal proses lintas request (TTL 10 menit) yang diinvalidasi
   `CLIENT TRACKING` (RESP2, redirect ke koneksi pub/sub `__redis__:invalidate`). Bukti [O]: pada `/desk` pertama
   tidak ada `GET metadata_version` ke Redis (dilayani lokal), pada `/desk` kedua ada.
4. **Gagal koneksi ditelan** (`suppress(ConnectionError)`) di `set_value`, `get_value`, `hset`, `hget`, `hdel`,
   `delete_value`, `get_keys` (jatuh ke regex di `local.cache`), `hkeys`, `exists`, `expire_key`. Tidak ditelan:
   `hgetall`, `sadd`, `srem`, `sismember`, `smembers`, `lpop`, `llen`, `rpush` (deferred insert punya fallback
   sendiri). `sessions.get` melakukan `cache.ping()` dan menambah
   `bootinfo["messages"] = ["Redis cache server not running. Please contact Administrator / Tech support"]` bila
   gagal (hanya di jalur boot segar).
5. **TTL** hanya untuk `redis_cache`-decorated function (default 3600), `document_cache::*` (3600),
   `estimate_count::*` (3600), `user:<u>:has_role:Page|Report|allowed_dashboards|user_perm_can_read` (sekitar 21.500
   detik tersisa saat diamati, jadi TTL 6 jam), `rl:*` (rate limit), `website_page::*`. Kunci state penting
   (`session`, `bootinfo`, `_user_settings`, `metadata_version`, `insert_queue_for_*`) **tanpa TTL** [O].
6. **Konfigurasi Redis bench** (`~/frappe-bench/config/redis_cache.conf`, contoh v15 di server ini [E]):
   `maxmemory 797mb`, `maxmemory-policy allkeys-lru`, `appendonly no`, `save ""`. Artinya sesi dan antrean deferred
   insert di cache Redis upstream bisa dibuang LRU dan hilang saat Redis restart; jalur DB menjadi cadangan.

### 2.2 Inventaris state D-1 di Karat dan padanannya

| # | Tipe di `Site::ext` (kode) | Stub | Kunci upstream | Kelas | Usulan M2 |
| --- | --- | --- | --- | --- | --- |
| 1 | `SessionCache` (`karat-auth/src/session.rs:212`) | S-AUTH-10 | hash `<db>|session`, field `sha256(sid)`, nilai dict `sessiondata` | A | Redis (sumber cache utama), `tabSessions` tetap ditulis seperti sekarang |
| 2 | `UserSettingsCache` (`karat-meta/src/user_settings.rs:18`) | S-META-02 (M5), D-1 | hash `<db>|_user_settings`, field `<doctype>::<user>`, nilai string `json.dumps` atau None | A | Redis; sinkron ke `__UserSettings` tetap M5 (job) |
| 3 | `Queues` (`karat-desk/src/deferred_insert.rs:22`) | S-MISC-04 | list `<db>|insert_queue_for_<doctype>`, nilai string `json.dumps(records)` | A | Redis `RPUSH` teks persis `py_json_dumps`, batas 10.000 dibuang (upstream tanpa batas); `save_to_db` tetap M5 |
| 4 | `MetadataVersion` (`karat-desk/src/boot/keys.rs:97`) | S-BOOT-24 | `client_cache` `<db>|metadata_version` (string 56 hex) | A | Redis `GET`, bila kosong `reset_metadata_version` (`SET`); juga di-reset oleh `clear_cache(doctype)`/`clear_cache()` |
| 5 | (tidak ada; boot dibangun ulang) | S-BOOT-25 | hash `<db>|bootinfo` field user; hash `<db>|user_recent` (tidak pernah diisi di v16 [S]) | A | Redis; lihat kontrak urutan key 2.4 |
| 6 | (tidak ada; query di boot) | S-BOOT-23 | `<db>|unseen_notes::<user>` (list dict) | A | Redis, diisi hook `on_login` dengan user sesi saat itu (bug 2.5) |
| 7 | `MetaCache` (`karat-meta/src/cache.rs:14`), `SchemaCache` (`karat-meta/src/schema.rs:20`) | S-META-01 | `client_cache` `doctype_meta::`, `doctype_form_meta::`, `is_table`, `table_columns::`, `db_tables`; `estimate_count::` (TTL 3600) | B | L1 tetap; invalidasi lintas proses lewat pub/sub (FR-META-3); `estimate_count` boleh tetap in-process TTL 3600 |
| 8 | `SinglesCache` (`karat-db/src/singles.rs:13`), `InstalledAppsCache` (`karat-db/src/globals.rs:9`) | S-HTTP-14 | `document_cache::System Settings::System Settings` (`client_cache.get_doc`), `installed_apps` (global key) | B | L1 + invalidasi pub/sub; penyimpan Single (M3) memanggil `invalidate` + publish setelah commit |
| 9 | `WwwSlot` (`karat-desk/src/www/env.rs:411`) | S-WWW-13 | `assets_json` (`client_cache`, `shared=True`), cache Jinja (`auto_reload` Jinja2) | B | Tanpa Redis: muat ulang bila mtime `assets.json`/`assets-rtl.json`/template berubah (setara `auto_reload`), plus invalidasi pub/sub `www` |
| 10 | `GuardCache` (`karat-desk/src/boot/snapshot.rs:150`) | S-BOOT-01 (M4) | tidak ada (khusus Karat) | - | Ikut diinvalidasi pesan `all`; stubnya sendiri M4 |
| 11 | `Sites` (config dibaca sekali, `karat-db/src/sites.rs:58`) | S-HTTP-14 | `site_cache(ttl=60)` **lokal proses** | C | Baca ulang config bila umur > 60 detik; pool dibuat ulang bila parameter DB berubah |

Kunci upstream lain yang **tidak perlu** di Karat M2 karena tidak terlihat dari luar (Karat membaca DB langsung,
hasil sama selama upstream menginvalidasi dengan benar): `roles`, `user_permissions`, `user_doc`, `defaults::*`,
`home_page`, `document_cache::User::*`, `table_columns::*`, `masked_fields::*`, `notifications::*`,
`information_schema:counts`, `domain_restricted_*`, `website_redirects`. Docs/m2/perm.md 7.6 juga memutuskan tanpa
cache permission di M2. Kunci yang baru dibutuhkan di milestone lain: `login_failed_count`/`login_failed_time`
(S-AUTH-03, M5), `rl:*` dan `rate-limit-counter-*` (S-HTTP-13, M5), `changelog-update-user-set` (S-BOOT-18, M5),
`redirect_after_login` (S-AUTH-06, M5), `tmp_id` 2FA (M7).

### 2.3 Sesi (FR-AUTH-2, S-AUTH-10) [S, O]

Urutan Redis untuk satu alur `user_limited` tanpa cookie, diamati dengan `MONITOR` [O] (bagian 3.2):

1. **Login** (`POST /api/method/login`): `HGET/HDEL login_failed_*` (LoginAttemptTracker, per IP dan per user) →
   `clear_cache(user)` (`MULTI` `HDEL` 5 hash `notification_count:*`, `MULTI` `HDEL` 17 `user_cache_keys`,
   `KEYS user:<user>*`, `UNLINK defaults::<user>`, `defaults::__default`, `defaults::__global`, `KEYS` empat fungsi
   `redis_cache` website, `UNLINK home_page` utuh) → hook `on_login` (`SET unseen_notes::Guest`) → `HSET session
   <sid_hash>` (pickle dict, 480 byte) → `setup_boot_cache` (`SET information_schema:counts`,
   `domain_restricted_doctypes`, `domain_restricted_pages`) → `HSET roles|user_doc|home_page <user>` →
   `HGET redirect_after_login <user>`.
2. **Request berikutnya** (`/desk` pertama): `HGET session <sid_hash>` (hit) → ... → `HSET session <sid_hash>`
   (654 byte: `Session.update` setelah token CSRF dibuat) → `HSET bootinfo <user>` (pickle 112 KB).
3. **`/desk` kedua**: `HGET session`, `HGET bootinfo` (hit), `HGET user_recent`, `GET metadata_version`,
   `GET unseen_notes::<user>`; tidak ada `HSET session` (belum lewat ambang `Session.update`).
4. **`getdoctype`**: `HGET session`, `GET masked_fields::KT Simple::::<user>`, `HGET _user_settings KT Simple::<user>`.
5. **Logout**: `HGET session` → hook `on_logout` → `HDEL session <sid_hash>` → `login_as_guest` → `post_login` →
   hook `on_login` dengan `frappe.session.user` masih user yang keluar → `SET unseen_notes::<user>` →
   `setup_boot_cache` lagi → `HSET home_page Guest`.

Aturan yang harus dipertahankan saat state pindah ke Redis:

- Cache **mengalahkan DB** (`get_session_data`): sesi yang ada di Redis dipakai walau baris `tabSessions` sudah tidak
  ada; kedaluwarsa dihitung dari `last_updated` + `session_expiry` di data cache. Konsekuensi harness: setelah DB
  dipulihkan, kunci `<db>|session` **wajib** dikosongkan, kalau tidak cookie lama tetap sah di Karat tetapi tidak di
  oracle.
- Miss cache → baca DB (`lastupdate > threshold`), set `_update_in_cache`, sehingga `Session.update` pertama
  menulis DB dan cache. Sudah di-port (`Session.update_in_cache`), tinggal sumber cache-nya.
- `delete_session` menghapus baris DB lalu `HDEL`. Karat mempertahankan urutan.
- Kunci cache = `sha256_hex(sid)` (sudah sama dengan Karat).

### 2.4 Boot dari cache (S-BOOT-25) [S, O]

Kontrak `sessions.py:get` (157–224) yang harus ditiru persis:

1. `bootinfo = HGET bootinfo <user>` kecuali `conf.disable_session_cache`. Bila ada: tambah `from_cache = 1` (int)
   di **akhir** objek tingkat atas, lalu `bootinfo.user.recent = json.dumps(HGET user_recent <user>)`, yang selalu
   string `"null"` karena v16 tidak pernah mengisi `user_recent` [S, grep] (docs/m1/boot.md §2.3 [O]).
2. Bila tidak ada: `get_bootinfo()`, lalu **`HSET bootinfo` saat itu juga**, sebelum key berikut ditambahkan; lalu
   `ping` (pesan Redis mati), lalu `change_log` (hanya bila ada request).
3. Setelah itu, di kedua cabang, key berikut **selalu dihitung ulang** dan ditambahkan ke objek: `metadata_version`,
   `notes`, `flow_enabled`, `notification_unread_count`, `assets_json`, `ui_islands`, `read_only`, efek
   `extend_bootinfo`, `lang`, `disable_async`, `setup_complete`, `apps_data`, `desk_theme`,
   `user.impersonated_by`, `navbar_settings`, `has_app_updates`, `show_external_link_warning`,
   `show_gravatar_deletion_prompt`, `show_new_navigation_prompt`.

Jadi Karat harus menyimpan tepat bagian `get_bootinfo()` (bukan boot final), dan urutan key varian cache adalah:
key `get_bootinfo` → `from_cache` → key langkah 3; di `user`: key lama → `recent` → `impersonated_by`. Normalizer
difftest (`normalize.rs:desk_boot`) membuang `from_cache`, `change_log`, `user.recent`, sehingga urutan sisanya sama
dengan boot segar. Yang **dicache basi** di upstream (mis. `user.can_*`, `sysdefaults`) tidak ikut diperbarui sampai
`clear_cache(user)` (login) atau `clear_cache()` penuh; `clear_cache(doctype=...)` tidak menyentuh `bootinfo`.

### 2.5 `unseen_notes` dan hook `on_login` (S-BOOT-23, S-AUTH-02) [S, O]

- `hooks.py:125` `on_login = "frappe.desk.doctype.note.note._get_unseen_notes"`. `LoginManager.post_login` memanggil
  `run_trigger("on_login")` **sebelum** `make_session`, jadi saat login dari request tanpa sesi `frappe.session.user`
  = `Guest`. Bukti [O]: `SET <db>|unseen_notes::Guest` pada request login `user_limited`.
- `logout` → `login_as_guest` → `post_login` → `on_login` dengan sesi lama: `SET unseen_notes::user_limited@...` [O].
- Boot: `get_unseen_notes()` = `GET unseen_notes::<user>` atau `[]`. Oracle saat diamati punya kunci untuk keempat
  user (`Administrator`, kedua user uji, `Guest`) [O].
- Akibat: catatan di boot = hasil query saat user itu terakhir logout (atau login dari sesi user itu), bukan saat
  login. `Note.clear_cache` (`delete_keys("unseen_notes::")`) menghapus semua kunci saat Note disimpan (M3+, controller
  Note). Snapshot: `tabNote` kosong [DB], jadi selisih M1 tidak terlihat di suite sekarang.

### 2.6 `_user_settings`, deferred insert, `metadata_version`

- `_user_settings` [S]: `hget` → None → baca `__UserSettings` → `hset` (kecuali `for_update`). `hset(..., None)`
  (dari `update_user_settings_data`) bermakna "paksa baca DB". Oracle: hash berisi 362 field, `__UserSettings` di DB
  oracle 0 baris [O], karena scheduler oracle mati (`oracle/up.sh`) sehingga `sync_user_settings` tidak pernah jalan.
- Deferred insert [S, O]: `RPUSH` string JSON apa adanya; tanpa batas; `save_to_db` mengambil per 10.000 record
  (M5). Oracle: `insert_queue_for_Route History` 5 entri, `insert_queue_for_Error Log` 165 lalu 226 entri dalam
  satu jam riset, `tabError Log` dan `tabRoute History` di DB 0 baris [O]. Error Log masuk antrean bila
  `flags.read_only`/transaksi baca-saja/`defer_insert` (`utils/error.py:87`); penyebab persis 226 entri itu tidak
  saya telusuri (relevan untuk S-HTTP-12, M5).
- `metadata_version` [S]: `client_cache` tanpa TTL; di-reset oleh `clear_cache(doctype=...)` dan `clear_cache()`.
  Desk membandingkannya dengan localStorage; nilai berbeda hanya membersihkan cache meta browser [E, boot.md].

### 2.7 Invalidasi lintas proses (FR-META-3, S-META-01, S-HTTP-14) [S]

Upstream punya dua mekanisme: (1) `CLIENT TRACKING` untuk `client_cache` (kunci yang dihapus/ditimpa proses lain
dibuang dari cache lokal), (2) kanal pub/sub global `clear_persistent_cache` dengan payload
`{"doctype": ..., "site": frappe.local.site}` untuk cache controller dan `site_cache`. Invalidasi dokumen
(`clear_document_cache`) dijalankan langsung **dan** lagi di `after_commit`/`after_rollback`.

Karat tidak perlu meniru mekanismenya, hanya efeknya: perubahan DocType/Custom Field/Property Setter/Single di satu
proses terlihat di proses lain tanpa restart. Catatan: semua instans Karat di server ini menamai site-nya
`karat.localhost` (beda DB), jadi payload/kanal **harus** memakai `db_name`, bukan nama site.

### 2.8 Harness dan "Redis masing-masing dikosongkan" [S, E]

- SPEC "Cara kerja difftest" langkah 2: snapshot dipulihkan ke dua DB, "Redis masing-masing dikosongkan".
  `restore_oracle` sudah `FLUSHALL` di `redis-cache` oracle (`scripts/harness.sh`). Redis queue oracle tidak
  dikosongkan (tidak berisi state yang memengaruhi respons).
- Karat M1 di-restart setelah DB dipulihkan (D-1, G7). Dengan Redis, restart **tidak cukup**: sesi, `bootinfo`,
  `_user_settings`, `unseen_notes`, `metadata_version` bertahan di Redis. Kunci prefix DB yang dipulihkan wajib
  dihapus.
- Satu server Redis dipakai bersama `karat_dev` (e2e, `make serve`), `karat_difftest`, dan DB pribadi agen
  (`karat_m2auth`, `karat_rf*`, ... [E]). `FLUSHALL` akan menghapus sesi agen lain, jadi dilarang; hapus per prefix.

## 3. Contoh nyata dari oracle (7 Des 2026)

### 3.1 Isi Redis cache oracle [O]

`INFO keyspace`: `db0:keys=1292,expires=214`. Redis 7.2.16. Prefix site `_3e181f3821d6dfc2|` (ditulis `<db>|`).

| Kunci | TYPE | TTL | Ukuran |
| --- | --- | --- | --- |
| `<db>|session` | hash | -1 | 30 field (= 30 baris `tabSessions` di DB oracle) |
| `<db>|bootinfo` | hash | -1 | 2 field |
| `<db>|_user_settings` | hash | -1 | 362 field |
| `<db>|metadata_version` | string | -1 | 71 byte |
| `<db>|insert_queue_for_Route History` | list | -1 | 5 |
| `<db>|insert_queue_for_Error Log` | list | -1 | 165 (226 satu jam kemudian) |
| `<db>|roles`, `user_permissions`, `user_doc`, `home_page` | hash | -1 | 3, 2, 4, 1 |
| `<db>|defaults::Administrator` | string | -1 | 54 |
| `<db>|doctype_meta::KT Simple`, `doctype_form_meta::KT Simple` | string | -1 | 8.939, 9.255 |
| `<db>|unseen_notes::Administrator` | string | -1 | 5 (pickle `[]`) |
| `<db>|app_hooks`, `installed_app_modules`, `is_table`, `db_tables`, `information_schema:counts` | string | -1 | 18.872, 222, 2.610, 6.277, 5.997 |
| `<db>|estimate_count::*` (172 kunci) | string | ≤ 3600 | |
| `<db>|document_cache::*` (31 kunci, 26 ber-TTL) | string | ≤ 3600 | |
| `<db>|user:<u>:has_role:Page` dan tiga kunci sejenis | string | ~21.500 | |
| `<db>|rl:frappe.www.login.login_via_key:10.0.2.1:3600` | string | 2.374 | |
| `assets_json`, `concurrency:...download_pdf`, `concurrency:...download_pdf:capacity` | | | tanpa prefix (`shared`) |

Keluarga kunci (jumlah): `doctype_form_meta::` 341, `doctype_meta::` 339, `table_columns::` 292, `estimate_count::`
172, `document_cache::` 31, `masked_fields::` 25, `defaults::` 6, `unseen_notes::` 4, `notifications::` 4, lalu
puluhan kunci tunggal (`webhooks`, `server_script_map`, `website_redirects`, `merged_translations`, `active_domains`,
`dock_layers`, `sidebar_computed_base`, `flow_enabled`, ...).

### 3.2 Jejak `MONITOR` alur `user_limited` [O]

Disaring per penanda `ECHO`; `<sidhash>` = sha256 sid, nilai pickle disingkat. Hanya perintah yang relevan ditampilkan.

```text
== POST /api/method/login {"usr":"user_limited@example.com","pwd":"…"}  -> 200 {"message":"Logged In","home_page":"desk","full_name":"User Terbatas"}
GET  <db>|doctype_meta::System Settings
HGET <db>|login_failed_time 10.0.2.1        HGET <db>|login_failed_count 10.0.2.1
HGET <db>|login_failed_time user_limited@…  HGET <db>|login_failed_count user_limited@…
HDEL (keempatnya)
MULTI; HDEL <db>|notification_count:{Error Log,Communication,ToDo,Event,Workflow Action} user_limited@…; EXEC
MULTI; HDEL <db>|{bootinfo,user_recent,roles,user_doc,lang,defaults,user_permissions,home_page,linked_with,
       desktop_icons,portal_menu_items,user_perm_can_read,has_role:Page,has_role:Report,allowed_dashboards,
       desk_sidebar_items,contacts} user_limited@…; EXEC
KEYS <db>|user:user_limited@example.com*
UNLINK <db>|defaults::user_limited@…   UNLINK <db>|defaults::__default   UNLINK <db>|defaults::__global
UNLINK <db>|home_page
SET  <db>|unseen_notes::Guest \x80\x05]\x94.            <- hook on_login, sesi masih Guest
HSET <db>|session <sidhash> <pickle 480 B>
HSET <db>|user_permissions user_limited@… ; HSET <db>|roles … ; HSET <db>|user_doc … ; HSET <db>|home_page … "desk"
SET  <db>|information_schema:counts … ; SET <db>|domain_restricted_doctypes … ; SET <db>|domain_restricted_pages …
HGET <db>|redirect_after_login user_limited@…
== GET /desk (pertama)
HGET <db>|session <sidhash> ; HGET <db>|bootinfo user_limited@… (miss) ; … ~90 GET doctype_meta/table_columns …
SET  <db>|user:user_limited@example.com:has_role:Page … EX
HSET <db>|bootinfo user_limited@… <pickle 112.184 B>
GET  <db>|unseen_notes::user_limited@… ; GET <db>|flow_enabled ; SISMEMBER <db>|changelog-update-user-set user_limited@…
HSET <db>|session <sidhash> <pickle 654 B>               <- Session.update (token CSRF)
== GET /desk (kedua)
HGET <db>|session <sidhash> ; HGET <db>|bootinfo user_limited@… (hit) ; HGET <db>|user_recent user_limited@…
GET  <db>|metadata_version ; GET <db>|unseen_notes::user_limited@… ; GET <db>|flow_enabled
== GET getdoctype?doctype=KT Simple
HGET <db>|session ; GET <db>|document_cache::User::user_limited@… ; GET <db>|masked_fields::KT Simple::::user_limited@…
HGET <db>|_user_settings KT Simple::user_limited@…
== GET frappe.model.utils.user_settings.get?doctype=KT Simple  -> {"message":"{}"}
HGET <db>|session ; GET <db>|document_cache::User::user_limited@… ; HGET <db>|_user_settings KT Simple::user_limited@…
== POST /api/method/logout (X-Frappe-CSRF-Token)  -> {"message":"No App","home_page":"/login","full_name":"Guest"}
HGET <db>|session ; … ; HDEL <db>|session <sidhash>
SET  <db>|unseen_notes::user_limited@example.com \x80\x05]\x94.   <- on_login dari login_as_guest
SET  <db>|information_schema:counts … ; HSET <db>|home_page Guest "login" ; HGET <db>|redirect_after_login Guest
```

Catatan sampingan [O]: `POST reportview.get` setelah `/desk` tanpa header token ditolak 400 `CSRFTokenError` (sesi
sudah punya token), sesuai `auth/csrf`; tidak ada akses Redis selain `allowed_referrers`.

### 3.3 Latensi baca untuk perkiraan property test [O]

```text
GET /api/method/frappe.client.get_list?doctype=Language&fields=["name","enabled"]&filters=[["enabled","=",1]]&order_by=name asc
  -> {"message":[{"name":"ar","enabled":1},{"name":"bs","enabled":1},{"name":"de","enabled":1}]}   (limit 3)
  10 kali: 4,7–9,4 ms (median ~5,7 ms)
QUERY /api/method/frappe.desk.reportview.get doctype=Country filters=[["Country","code","like","i%"]]
  -> {"message":{"keys":["name","code"],"values":[["British Indian Ocean Territory","io"],["Iceland","is"],…],"user_info":{}}}  ~5 ms
GET /api/resource/Language?fields=["name","enabled","first_day_of_the_week"]&filters=[["enabled","=",1]]&limit_page_length=4&order_by=name asc
  -> {"data":[{"name":"ar","enabled":1,"first_day_of_the_week":""},…]}   (Select kosong = "" bukan null)
GET /api/v2/document/Language?fields=["name","enabled"]&filters=[["enabled","=",1]]&limit=3&order_by=name asc
  -> {"has_next_page":true,"data":[{"name":"ar","enabled":1},…]}
```

Karat HEAD (debug, DB pribadi): `reportview.get` Country sama byte demi byte, 3,4–5,6 ms setelah request pertama;
`frappe.client.get_list`, `/api/resource`, `/api/v2` masih 501 D-4 (`Karat M1: method frappe.client.get_list`,
`Karat M1: /api/resource`, v2 `{"errors":[{"type":"NotImplementedError",…}]}`) [O].

### 3.4 `cargo deny` untuk `redis` [E]

Proyek probe di scratchpad dengan `redis = { version = "=1.8.4", default-features = false, features =
["tokio-comp", "connection-manager"] }` dan `deny.toml` Karat:

```text
error[rejected]: failed to satisfy license requirements
42 │ license = "BSL-1.0"
   ├ xxhash-rust v0.8.21
licenses FAILED
```

Crate baru terhadap `Cargo.lock` Karat: `redis 1.8.4`, `arcstr`, `arc-swap`, `async-lock`, `backon`, `combine`,
`event-listener-strategy`, `fastrand`, `xxhash-rust`, (`sha1_smol` hanya bila fitur `script`). `url` sudah ada.
`proptest 1.12.0` (`default-features = false, features = ["std"]`) menambah `core_detect`, `rand_xorshift`,
`unarray`; `rand`/`rand_chacha`/`bit-set` sudah ada. Semua MIT/Apache/BSD kecuali `xxhash-rust`.

## 4. SQL dan perintah yang dihasilkan upstream

### 4.1 SQL list untuk property test [K]

```sql
-- frappe.get_list("Language", ...) sebagai user_perm (qb, tanpa kondisi permission karena "All" read):
SELECT `name`,`enabled`,`language_code` FROM `tabLanguage`
 WHERE `enabled`=1 AND `language_code` LIKE '%e%' AND (`name` IN ('en','de') OR `flag` IS NULL OR `flag`='')
 ORDER BY `name` ASC LIMIT 5
-- Administrator, KT Simple, between tanggal pada field Date (tidak diperluas ke akhir hari):
SELECT `name`,`qty` FROM `tabKT Simple` WHERE `name` LIKE 'kt-%'
 AND `posting_date` BETWEEN '2025-01-01' AND '2025-12-31' ORDER BY `qty` DESC,`name` ASC
-- user_perm, KT Simple: kondisi User Permission di-AND, order default creation desc:
SELECT `name` FROM `tabKT Simple` WHERE `qty`>0 AND (IFNULL(`name`,'')='' OR `name` IN ('kt-simple-seed-1'))
 ORDER BY `creation` DESC
```

Pelajaran untuk generator: `is not set` pada Data menjadi `IS NULL OR =''`; `or_filters` dibungkus satu kurung dan
di-AND; kondisi User Permission menambah `IFNULL(name,'')=''`.

### 4.2 SQL statis di jalur state (S)

- `sessions.py`: `insert into tabSessions (sessiondata, user, lastupdate, sid, status) values (...)`,
  `update tabSessions set sessiondata=..., lastupdate=... where sid=...`, `select user, sessiondata from tabSessions
  where sid=... and lastupdate > ...`, `delete from tabSessions where sid=...` (sudah di-port Karat).
- `user_settings.py`: `select data from __UserSettings where user=%s and doctype=%s`; `sync_user_settings`:
  `INSERT INTO __UserSettings(user, doctype, data) VALUES (...) ON DUPLICATE key UPDATE data=%s` (M5).
- `note.py:_get_unseen_notes`: query `tabNote` + subquery `tabNote Seen By` (sudah di-port di `boot/keys.rs`).
- `cache_manager.py:build_table_count_cache`: `SELECT table_name AS name, table_rows AS count FROM
  information_schema.tables WHERE table_schema = DATABASE()` (tidak perlu di Karat M2).

## 5. Kebutuhan M2

### 5.1 Wajib nyata di M2 (infra)

1. **Redis milik Karat**: compose `karat-redis`, config `redis_cache` di `common_site_config.json` Karat, klien
   Rust dengan prefix `<db_name>|`, fail-open seperti upstream (bagian 2.1 butir 4) termasuk pesan boot "Redis cache
   server not running".
2. **State kelas A ke Redis**: sesi (FR-AUTH-2), `_user_settings`, `insert_queue_for_*`, `metadata_version`,
   `bootinfo` (kontrak 2.4), `unseen_notes` + hook `on_login` (2.5), `clear_user_cache(user)` saat login (kunci yang
   dipakai Karat: `bootinfo`, `user_recent`, plus 15 kunci lain sebagai `HDEL` tanpa efek supaya port lengkap).
3. **Invalidasi lintas proses** (FR-META-3): kanal pub/sub per DB, pemakai: meta/form meta/`is_table`/skema
   (karat-meta), Single dan `installed_apps` (karat-db), lingkungan www (karat-desk). Penerbit di M2: fungsi
   `clear_cache(site, doctype)`/`clear_cache_all(site)` + uji integrasi dua `Sites` pada satu Redis. Tidak ada jalur
   M2 yang mengubah DocType/Single, jadi uji FR-META-3 berupa uji integrasi, bukan difftest.
4. **Config site TTL 60 detik** (kelas C, bagian S-HTTP-14).
5. **Harness**: pengosongan per prefix setelah pemulihan DB Karat, `redis_cache` di `karat-env.sh`, cek kesehatan
   Redis di `ci.sh`, mode property di `karat-difftest`, penghitung skenario `read/`.
6. **Fixture v2** (bagian 5.3) dan snapshot v2, atau keputusan eksplisit untuk menundanya.
7. **Dependency**: `redis`, `proptest` di `docs/deps.md`; pengecualian lisensi `xxhash-rust` di `deny.toml`.

### 5.2 Boleh ditunda

| Item | Milestone | Alasan |
| --- | --- | --- |
| Job `sync_user_settings`, `save_to_db`, `clear_expired_sessions` | M5 (FR-JOB) | Butuh scheduler; oracle juga tidak menjalankannya (scheduler mati) |
| Redis queue terpisah (`redis_queue`, `redis_socketio`, port 6321) | M4 (FR-RT-4) / M5 (FR-JOB) | M2 hanya butuh cache |
| Cache Redis untuk `roles`, `user_permissions`, `defaults`, `document_cache` | M3 (saat jalur tulis yang menginvalidasi ada) | Tidak terlihat dari luar; lihat perm.md 7.6 |
| `LoginAttemptTracker` (`login_failed_*`), rate limiter (`rl:*`) | M5 (FR-AUTH-7, S-HTTP-13) | Butuh Redis, tetapi bukan FR M2 |
| Client-side caching (`CLIENT TRACKING`/RESP3, fitur `cache-aio` redis-rs) | Tidak perlu | Efeknya (L1 + invalidasi) dicapai dengan pub/sub sendiri |
| Subcommand `karat clear-cache` | M5 (FR-CLI-10) | Harness tetap restart Karat setelah pemulihan |
| Persistensi Redis (`appendonly`) | Tidak | Upstream cache Redis juga tanpa persistensi |

### 5.3 Fixture data (pertanyaan b)

**Isi snapshot sekarang** [DB] (`fixtures/snapshot.sql.gz`, 317.126 byte, 298 tabel, commit `0389651`):

| Tabel | Baris | Catatan |
| --- | --- | --- |
| `tabKT Simple` | 3 | `kt-simple-seed-1..3`, title Alpha/Beta/Gamma, qty 1/2/3, rate 1000.5/2000.5/3000.5, amount 0, status `Open` semua, `posting_date`/`user`/`notes`/`secret_note` NULL, owner Administrator, creation 2026-12-07 07:49:49.08x |
| `tabKT Parent`, `tabKT Child`, `tabKT Submittable`, `tabKT Series` | 0 | |
| `tabSingles` KT Single | 12 | semua kosong/0 (`enabled` 0, `max_items` 0, `rate` 0, `company_name`/`start_date` NULL) |
| `tabUser Permission` | 1 | `user_perm` → KT Simple `kt-simple-seed-1`, `apply_to_all_doctypes` 1 |
| `tabDocShare` | 2 | dokumen User milik masing-masing user uji |
| `tabCustom DocPerm`, `tabProperty Setter` | 0 | |
| `tabCustom Field` | 3 | `impersonate` (Check) di Custom DocPerm, DocPerm, DocShare |
| `tabUser` / `tabHas Role` / `tabRole` | 4 / 57 / 30 | |
| `__Auth` | 3 | hanya `password` (pbkdf2, tidak terenkripsi); **tidak ada API key** (`tabUser.api_key` NULL semua) |
| `tabSessions`, `__UserSettings`, `tabVersion`, `tabNote`, `tabSeries`, `tabToDo`, `tabError Log`, `tabActivity Log` | 0 | |
| Referensi inti: `tabCountry` 250, `tabCurrency` 150 (`enabled` 9), `tabLanguage` 82 (`enabled` 18), `tabDocType` 339, `tabDocField` 3.834, `tabReport` 9, `tabModule Def` 18, `tabScheduled Job Type` 42 | | Language: semua Select (`first_day_of_the_week`, `date_format`) bernilai `""`, `based_on` NULL semua |

Hak baca role otomatis atas DocType inti (`tabDocPerm`) [DB]: `All` read untuk Country, Language, Gender, Salutation,
File, ToDo, Module Def; `Desk User` read untuk Report, Workspace, Number Card, Dashboard Chart, Letter Head; `Desk User`
**select saja** untuk Currency, Role, User, Print Format. DocType dengan hook `permission_query_conditions`/
`has_permission` di `hooks.py` (Workspace, Number Card, Dashboard Chart, File, ToDo, Note, User, Contact, ...) sebaiknya
dihindari sebagai bahan uji umum karena membuat skenario bergantung pada port hook.

**Cukupkah?** Tidak. Kekurangan per kebutuhan acceptance:

| Kebutuhan | Dengan snapshot sekarang | Kurang |
| --- | --- | --- |
| Operator pada Data/Int/Currency | KT Simple 3 baris, Country/Language | Variasi nilai (negatif, 0, presisi tinggi, wildcard `%`/`_`, kutip, unicode, beda huruf) |
| Date/Datetime/Time | Hanya `creation`/`modified` (Datetime) | **Tidak ada Date non-NULL** di DocType KT; tidak ada Time; `between`/`timespan` pada Date tidak teruji |
| Check | Language/Currency/DocField | Tidak ada di DocType KT yang bisa di-list |
| Select (`""` vs NULL vs nilai) | Language: semua `""`; KT Simple: semua `Open` | Campuran |
| Link (nilai, NULL, `is set`), join `link.field` | KT Simple `user` NULL semua | Nilai Link nyata, Dynamic Link |
| Field child, `[child_dt, f, op, v]`, agregat per child | DocType+DocField (Administrator saja), Report+Has Role | KT Parent/KT Child kosong |
| Agregat, `group_by` | Language/Country | Grup yang bermakna di DocType KT |
| `sort_field` bukan `creation` (FR-DB-5) | Tidak ada DocType KT | Perlu DocType dengan `sort_field` lain |
| Nested set (FR-DB-3) | File (2 baris, ber-hook) | Pohon tanpa hook |
| `docstatus` 1/2, amended | Tidak ada | KT Submittable berisi |
| `if_owner`, permlevel tersembunyi, share dokumen KT, `applicable_for`, Custom DocPerm, mask | Tidak ada (perm.md 5.4) | Lihat perm.md 7.7 |
| Token/Basic auth (FR-AUTH-3) | Tidak ada API key | API key + `encryption_key` |

Perkiraan dengan data yang ada saja: sekitar 98 skenario baru yang bermakna + 29 yang ada ≈ 127, di bawah 150 (lihat
6.3 untuk rinciannya). Menambah file "isian" pada DocType inti untuk menembus 150 bisa saja, tetapi melemahkan
tujuan suite.

**Usulan fixture v2** (satu revisi, menggabungkan kebutuhan infra dan perm.md 7.7):

- **DocType baru** (modul Karat Fixtures, controller `pass`):
  - `KT Types`: `title` Data reqd; `flag` Check; `ratio` Float; `pct` Percent; `amount` Currency; `count` Int;
    `posting_date` Date; `posting_dt` Datetime; `start_time` Time; `duration` Duration; `kind` Select
    (`"\nAlpha\nBeta\nGamma"`); `ref_simple` Link KT Simple; `ref_doctype` Link DocType + `ref_name` Dynamic Link;
    `tree_node` Link KT Tree; `email` Data (options Email); `summary` Small Text; `body` Long Text; `tags` Table
    MultiSelect (child `KT Types Tag`, satu Link KT Simple); `hidden_amount` Currency **permlevel 2**; `masked_note`
    Data `mask=1`. Meta: `sort_field = posting_dt`, `sort_order = ASC`, `title_field = title`,
    `show_title_field_in_link = 1`, `search_fields = title,kind`. DocPerm: System Manager penuh (termasuk permlevel 2 dan
    `mask`), KT User read/report/export permlevel 0 saja. (Menggantikan `KT Restricted` di perm.md 7.7; koordinasi
    dengan agen perm.)
  - `KT Tree`: `is_tree = 1` (kolom `lft`, `rgt`, `is_group`, `old_parent`, `parent_kt_tree`), **tanpa** controller
    `NestedSet`; `lft`/`rgt` diisi seed lewat `frappe.db.set_value` (nested set operator upstream hanya membaca
    kolom itu, `get_nested_set_hierarchy_result`). Dengan begitu SPEC "DocType uji tanpa controller Python" tetap
    terpenuhi.
  - `KT Owned`: KT User permlevel 0 `if_owner` read/write/create/delete (perm.md 7.7).
- **Seed deterministik** (`karat_fixtures/seed.py:seed_v2`, idempoten, dipanggil `after_install` **dan** patch
  `karat_fixtures.patches.seed_v2` di `patches.txt` supaya `make oracle-up` dari nol dan `bench migrate` memberi isi
  sama):
  - KT Simple `kt-m2-001..040` (nama **di luar** pola `kt-simple-seed-%` yang dipakai skenario M1): qty -5, 0, 1,
    2147483647; rate 0, 0.000000001, 1234567.123456789, -1; status `Open`/`Closed`/`""`/NULL (NULL lewat
    `db_set`); `posting_date` NULL, 1999-12-31, 2024-02-29, 2025-01-01, 2025-12-31, 2099-12-31; `user` NULL,
    Administrator, kedua user uji, Guest; title dengan `%`, `_`, `\`, `'`, `"`, beda huruf (`alpha`/`Alpha`/`ALPHA`),
    aksen, CJK, emoji, panjang 140; `notes` NULL/`""`/HTML; `secret_note` terisi sebagian; `creation` unik per baris
    (urutan default `creation desc` deterministik).
  - KT Types `ktt-001..060` dengan matriks nilai serupa (NULL vs `""` vs 0 per fieldtype, tanggal batas, Time
    `00:00:00`/`23:59:59.999999`, Datetime tepat tengah malam dan bermikrodetik, Check 0/1, Dynamic Link ke
    KT Simple/User, `tags` 0–3 baris).
  - KT Parent `KTP-00001..00012` (`simple` = seed-1/seed-2/`kt-m2-*`/NULL) dengan 0–4 KT Child (≈25 baris, qty
    Float 0.5, 1e-9, -2, 3.0).
  - KT Submittable 8: draft 3, submitted 3, cancelled 1, amended 1 (`KTS-00007-1` dst.).
  - KT Series 5 (`KT-SER-.YYYY.-` dan `KT-.####`); KT Single semua field terisi.
  - KT Tree 12 node, 3 tingkat; KT Owned 9 (3 per owner).
  - Permission (perm.md 7.7): DocShare dokumen KT Owned milik Administrator ke `user_limited` dan satu `everyone`;
    Custom DocPerm untuk KT Series; UP tambahan `user_perm` (seed-3 `applicable_for = KT Parent`, satu `is_default`).
  - API key/secret untuk `user_limited` dan `user_perm` (`generate_keys`). Ini membuat Frappe menulis
    `encryption_key` ke `site_config.json` oracle (dibuat saat enkripsi pertama); lebih baik set nilai tetap lewat
    `bench --site oracle.localhost set-config encryption_key ...` di prosedur, lalu `karat-env.sh` menyalinnya
    (seperti `developer_mode`). Perlu keputusan (mengubah config oracle, dan menarik dekripsi Password FR-AUTH-6 ke
    M2 untuk FR-AUTH-3).
- **Yang tidak diubah**: `kt-simple-seed-1..3` beserta nilainya, DocType KT yang ada, user uji dan password, UP
  `user_perm` yang ada. Skenario M1 yang memakai filter `kt-simple-seed-%` tetap valid.

**Prosedur aman** (jendela eksklusif, diumumkan orchestrator; tidak ada agen lain memakai oracle):

1. Commit perubahan `oracle/apps/karat_fixtures` (JSON DocType, `seed.py`, `patches.txt`, `setup.py`).
2. `restore_oracle` (snapshot v1 → DB oracle + `FLUSHALL` redis-cache oracle), supaya data agen dan antrean deferred
   insert tidak ikut (`bench migrate` menjalankan `flush_deferred_inserts`, `migrate.py:195`).
3. `make oracle-up`: `build.sh` hanya membangun ulang lapis fixture (hash isi `oracle/apps` berubah; base dipakai
   ulang, sekitar 1–2 menit, disk root aman), compose membuat ulang container (oracle restart sekitar 1 menit).
   `.karat-ready` sudah ada, jadi tidak ada `new-site` dan nama DB tetap `_3e181f3821d6dfc2` (`record-boot.sh`
   memakainya sebagai default).
4. `bench --site oracle.localhost migrate` → DocType baru dibuat, patch seed jalan. Pastikan scheduler tetap mati.
5. Verifikasi jumlah baris dan nilai (skrip SQL `fixtures/verify-v2.sql`, dibandingkan dengan tabel di atas).
6. `FORCE=1 scripts/snapshot.sh` → snapshot v2.
7. `scripts/record-boot.sh` (guard S-BOOT-01 berubah karena `tabDocType` bertambah) dan, bila guard-nya berubah,
   `scripts/record-page-desktop.sh`; rebuild Karat (data di-`include` saat kompilasi).
8. `FORCE=1 scripts/karat-env.sh` (salin ulang `var/apps` supaya JSON DocType baru dan modul controller `pass` ada;
   tanpa `FORCE` salinan tidak diperbarui karena tag upstream sama).
9. `scripts/ci.sh full` (self-check semua skenario, difftest, e2e kedua sisi).
10. Satu commit: snapshot, rekaman boot, docs (tabel fixture di `docs/difftest.md`, `CLAUDE.md`). Umumkan agar agen
    menjalankan ulang `FORCE=1 KARAT_DB=<db> ... scripts/karat-env.sh` untuk DB pribadinya.

Biaya: sekitar 30–45 menit jendela eksklusif (CI full sekitar 6–8 menit di dalamnya). Waktu yang aman: tepat setelah
gelombang riset M2 (agen riset sekarang memakai oracle) dan sebelum gelombang implementasi paralel. Efek samping yang
perlu diingat: setiap commit yang mengubah `oracle/apps` membuat `make oracle-up` berikutnya (tahap CI `oracle`)
membuat ulang container oracle, jadi perubahan fixture selalu harus lewat prosedur ini.

**Koreksi setelah pelaksanaan (S2, 8 Des 2026):**

- Langkah 3: di server ini (Docker 29, image store containerd) BuildKit membongkar ulang seluruh layer base
  (±7 GB) karena `build.sh` selalu menjalankan `docker builder prune -af`; penjaga disk `build.sh` menghentikan build
  saat sisa root < 3 GB. Lapis fixture dibangun dengan builder lama, yang memakai snapshot base yang sudah terbongkar
  (sekitar 2 menit, disk root tidak berkurang): `DOCKER_BUILDKIT=0 oracle/build.sh`, lalu `make oracle-up` (label
  `karat.fixture-hash` sudah cocok, jadi tidak membangun lagi; tahap CI `oracle` juga tidak membangun ulang).
- Sebelum langkah 4: `bench --site oracle.localhost set-config encryption_key <key tetap>`
  (`karat_fixtures.seed.ENCRYPTION_KEY`). `seed_v2` menulis key yang sama bila belum ada dan gagal bila berbeda, jadi
  `new-site` dari nol juga memakai key tetap.
- Langkah 4: patch seed memicu job latar (`create_contact` untuk user baru, indeks pencarian); tunggu antrean kosong
  (`bench --site oracle.localhost show-pending-jobs`, Contact = 4) sebelum snapshot.
- Langkah 5: `fixtures/verify-v2.sql` memuat sendiri nilai harapan (baris `JUMLAH BEDA` harus 0), termasuk sidik MD5 data
  v1 (seed KT Simple, UP v1, password, baris User, Has Role) yang dihitung dari snapshot v1.
- Isi akhir berbeda dari usulan di atas pada: API key juga untuk `user_disabled` (uji token user nonaktif), UP KT Tree
  (perm.md 7.7 opsional) ikut, KT Types memuat semua fieldtype DocField kecuali Long Int (bukan hanya yang hilang),
  `end_dt` tambahan karena `posting_dt` (sort_field) dibuat unik, Version untuk cancel `KTS-00007` dihapus (jalur
  `in_install` tidak menulisnya). Efek samping upstream yang ikut tersimpan: File + Comment `Attachment` untuk URL di
  field Attach, Comment `Shared`, DocShare user ke dirinya sendiri, Contact, Notification Settings, DefaultValue
  `time_zone` user baru, `tabSeries` kunci `""` dari autoname `format:KTP-{#####}`. Tabel lengkap: `docs/difftest.md`
  bagian "Data fixture".
- Langkah 7: guard `record-page-desktop.sh` tidak berubah (rekaman ulang identik).

**Rencana B** (tanpa restart oracle, bila jendela tidak tersedia lama): pulihkan DB oracle, seed dokumen DocType KT
yang sudah ada lewat REST sebagai Administrator, snapshot ulang. Menutup KT Simple/Parent/Child/Submittable/Series/
Single, UP, DocShare, Custom DocPerm; **tidak** menutup Check/Time/Datetime/Float di DocType induk, nested set,
`sort_field`, `if_owner`, permlevel tersembunyi, mask. Nama KT Simple dari REST tetap hash (`make_autoname("hash")`),
jadi pembatas skenario harus memakai prefix title. Tetap butuh jendela untuk pemulihan DB (sekitar 10 menit).

**Rencana C** (docs/m2/query.md Q-5): harness menyisipkan dataset tambahan lewat SQL ke kedua DB setelah pemulihan.
Tanpa jendela dan tanpa snapshot baru, tetapi: (1) data hanya ada setelah pemulihan, jadi self-check terhadap oracle
hidup tidak melihatnya (atau harness harus menulis ke DB oracle hidup, melanggar aturan "hanya KT Simple
`research-`"); (2) SQL melewati Frappe, sehingga kolom turunan (`parent`/`parentfield`/`parenttype`/`idx` child,
`lft`/`rgt`, `tabSeries`, Version, `_user_tags`) harus ditulis tangan dan bisa berbeda dari yang dibuat Frappe;
(3) tidak bisa menambah DocType. Cocok hanya sebagai tambahan kecil, bukan pengganti fixture v2.

### 5.4 Stub M2 di `docs/stubs.md` (pertanyaan d)

Semua baris yang kolom "Dihapus di"-nya memuat M2 (30 baris, sama dengan hitungan `docs/gate1.md` 3.4). "Penuh" =
baris bisa dihapus di M2; "persempit" = bagian M2 dikerjakan, baris dipecah/ditulis ulang untuk sisa milestone lain.

| Stub | Area pemilik | Yang diperlukan agar terhapus di M2 | Hasil |
| --- | --- | --- | --- |
| S-HTTP-09 `/api/v2/*` | api | Rute baca v2 (`document` list/read, `doctype/<dt>/meta`, `count`, `method/*`, format error v2), FR-API-2; tulis v2 dan `/mcp`, `/discovery` sesuai keputusan agen api | Persempit (tulis M3) |
| S-HTTP-10 `/api/resource/*` | api | GET/QUERY list dan read (FR-API-1 baca) dengan permission (perm) | Persempit (POST/PUT/DELETE/`execute_doc_method` M3) |
| S-HTTP-13 CORS, rate limit, monitor, logger, replica | infra/api | Tidak ada FR M2 yang mewajibkan; `rate_limit` butuh Redis (sudah ada) tetapi config oracle tidak memuatnya | Persempit: catat milestone per fitur (rate limit M5, CORS M4) |
| S-HTTP-14 cache Single/OAuth/`installed_apps`/config | infra | L1 + invalidasi pub/sub (5.1 butir 3), config TTL 60 detik, `singles::invalidate` + publish setelah commit untuk penyimpan Single M3 | Penuh |
| S-WWW-06 `get_apps` `add_to_apps_screen` | auth/perm | `check_app_permission` (System User + `System Manager`), bersama S-AUTH-05 | Penuh |
| S-WWW-08 `get_home_page` user login | auth/www | Rantai home page user login (role home page, Portal Settings, `default_workspace`) | Penuh |
| S-WWW-13 template dan `assets.json` per proses | infra/www | Muat ulang berbasis mtime + invalidasi `www` | Penuh |
| S-BOOT-15 `timezone_info` | meta/boot | Port `utils/momentjs.py:update` (data zona dari tzdb `jiff`) | Penuh (bukan infra; perlu riset area boot) |
| S-BOOT-20 `user.user_permissions` | perm | `karat_perm::get_user_permissions` | Penuh secara kode; verifikasi lewat uji DB karena boot non-Administrator masih guard S-BOOT-01 (perm.md 5.2) |
| S-BOOT-22 cabang boot | boot/auth | Sebagian: Notification Settings dibuat untuk user baru (J11) dan cabang user non-Administrator bila boot non-admin dibuka; sisanya M4–M6 | Persempit |
| S-BOOT-23 `notes` | infra + auth | Redis + hook `on_login` (2.5) | Penuh |
| S-BOOT-24 `metadata_version` | infra/meta | Redis + `reset_metadata_version` di `clear_cache` | Penuh |
| S-BOOT-25 cache `bootinfo` | infra/boot | Redis + kontrak 2.4 + `clear_user_cache` saat login | Penuh |
| S-META-01 cache meta | meta + infra | Invalidasi pub/sub (FR-META-3), pemanggil `karat_meta::clear_cache` dari `clear_cache(doctype)` | Penuh |
| S-META-03 `masked_fields` | perm | `get_permlevel_access("mask")` | Penuh |
| S-META-04 kanban tanpa permission | perm | `frappe.get_list("Kanban Board")` lewat jembatan perm | Penuh |
| S-QUERY-01 bypass permission query | perm/query | `PermPlan` di mesin query (perm.md 7.3) | Penuh |
| S-QUERY-02 bentuk query belum di-port | query | FR-DB-1..3: field dict, join link/child, filter bersarang, `timespan`, nested set, `regex`, `ilike`, dll. | Penuh (bila semua bentuk upstream di-port) atau persempit untuk bentuk yang terbukti di luar M2 |
| S-QUERY-03 cabang reportview | query/desk | `group_by` + agregat, link title, hook `permission_query_conditions`; DocType virtual tetap M4 | Persempit (M4) |
| S-AUTH-01 Activity Log | auth | Insert Activity Log login/logout/gagal (`feed.py`) | Penuh |
| S-AUTH-02 hook login | auth + infra | Registri hook D-12 untuk `before_login`, `on_login` (notes ke Redis), `on_session_creation`, `on_logout`, `auth_hooks` | Penuh |
| S-AUTH-04 2FA/reset paksa/`restrict_ip`/`deny_multiple_sessions` | auth | `restrict_ip`, `deny_multiple_sessions` (hapus sesi lain di DB dan Redis), `force_user_to_reset_password` nyata; 2FA tetap fail-closed sampai M7 | Persempit (2FA M7) |
| S-AUTH-05 home page login | auth | `default_app`, `default_workspace`, `is_portal_user`, Website User | Penuh |
| S-AUTH-07 header `Authorization` | auth | `token`, `Basic` (FR-AUTH-3); butuh API key di fixture dan dekripsi Password; `Bearer` (OAuth) M7 | Persempit (Bearer M7) |
| S-AUTH-08 `needs_update` | auth | Hash ulang bila `passlibctx.needs_update` (bersama keputusan argon2 DEV-7) | Penuh |
| S-AUTH-10 sesi in-process | infra/auth | Hash Redis `session` (2.3), `clear_user_cache`; scheduler `clear_expired_sessions` M5 | Persempit (scheduler M5) |
| S-MISC-01 Session Default | perm | `get_user_default`, `not_in_user_permission`; bahasa selain `en` tetap M7 | Persempit (M7) |
| S-MISC-03 cabang `getpage` | perm/http | `handle_does_not_exist_error` global (Page tidak ada untuk non-Administrator); Jinja/modul/virtual tetap M4 | Persempit (M4) |
| S-MISC-04 antrean deferred insert | infra | List Redis `insert_queue_for_<doctype>`; `save_to_db` tetap M5 | Persempit (M5) |
| S-DOC-02 bypass permission dokumen | perm | Bagian baca (`getdoc`, `docinfo.permissions`, `check_permission`); `validate_higher_perm_levels`/`savedocs` non-Administrator M3 (perm.md 5.3) | Persempit (M3) |

Ringkasan: penuh 18 (S-QUERY-02 bergantung keputusan agen query), persempit 12 (S-HTTP-09, -10, -13, S-BOOT-22,
S-QUERY-03, S-AUTH-04, -07, -10, S-MISC-01, -03, -04, S-DOC-02). Pemilik utama: infra 8 (S-HTTP-13/14, S-WWW-13,
S-BOOT-23/24/25, S-AUTH-10, S-MISC-04), perm 8 (S-BOOT-20, S-META-03/04, S-QUERY-01, S-MISC-01/03, S-DOC-02,
S-WWW-06), auth 7 (S-AUTH-01/02/04/05/07/08, S-WWW-08), meta/boot 3 (S-META-01, S-BOOT-15, S-BOOT-22), query 2
(S-QUERY-02/03), api 2 (S-HTTP-09/10). Stub non-M2 yang ikut tersentuh Redis: S-META-02 (M5) perlu ditulis ulang
("hilang saat Redis Karat dikosongkan", bukan "saat Karat restart").

## 6. Jebakan dan kasus tepi

1. **Bug `unseen_notes`** (2.5) harus ditiru: login menulis kunci `Guest`, logout menulis kunci user yang keluar; boot
   membaca kunci user. Port "yang benar" (hitung saat boot) akan berbeda begitu ada Note.
2. **Cache sesi mengalahkan DB**: tanpa pengosongan prefix setelah pemulihan DB, sesi basi di Redis Karat tetap sah.
3. **Kontrak urutan key `bootinfo`** (2.4): simpan hanya hasil `get_bootinfo()`, sebelum `change_log`; key yang
   ditambah sesudahnya selalu dihitung ulang. Menyimpan boot final akan membekukan `notes`,
   `notification_unread_count`, `navbar_settings`, dan seterusnya.
4. **`user.recent` selalu string `"null"`** pada boot dari cache; jangan dikira bug.
5. **Prefix per DB, bukan per site**: semua instans Karat bernama site `karat.localhost`. Kanal pub/sub dan
   pengosongan harus memakai `db_name`.
6. **`FLUSHALL` di Redis Karat dilarang**: dipakai bersama dev, difftest, dan DB pribadi agen. Harness hanya
   menghapus `<db>|*`. Jangan pernah mengarahkan `redis_cache` Karat ke 6379 (Redis sistem), 6380 (valkey dtamu),
   11000/13000 (bench v15 produksi); harness menolak mengosongkan URL selain `127.0.0.1:6320`.
7. **Default `redis_cache` Karat = `redis://127.0.0.1:13311`** (port bawaan Frappe, `config.py`). Instans dengan
   `var/sites-*` lama (tanpa `redis_cache`) akan fail-open diam-diam; `karat-env.sh` harus menulis ulang config dan
   `karat serve` sebaiknya mencatat WARN sekali saat Redis tidak terjangkau.
8. **Fail-open menyembunyikan Redis mati** di CI: tambahkan `PING` 6320 sebagai syarat tahap `difftest`/`e2e-karat`.
9. **Invalidasi setelah commit dan rollback**: upstream membersihkan cache dokumen saat itu juga dan lagi setelah
   commit/rollback. Karat: publish setelah commit transaksi request (D-13), dan bersihkan L1 lokal juga saat rollback.
10. **Reconnect pub/sub kehilangan pesan**: setiap kali langganan tersambung ulang, kosongkan semua L1 semua site
    (setara `_exception_handler` upstream).
11. **Nilai deferred insert adalah teks `json.dumps` default** (`", "`, `": "`), bukan `as_json` kompak; gunakan
    `py_json_dumps` (D-11) supaya isi antrean sama dengan upstream saat `save_to_db` di-port.
12. **Select kosong**: Language menyimpan `""` (bukan NULL) untuk Select tanpa nilai [O]; fixture v2 harus punya
    keduanya karena `is not set` dan `IFNULL` compat memperlakukannya berbeda di beberapa jalur.
13. **Int/Currency/Check/Float NOT NULL default 0**: `is set`/`is not set` pada kolom angka tidak pernah melihat NULL;
    `between`/`=` dengan `None` punya semantik `IFNULL`. Seed tidak bisa membuat NULL di kolom itu.
14. **Urutan default bergantung `creation` unik**: seed dengan `creation` kembar membuat urutan bergantung rencana
    eksekusi MariaDB. Seed v2 wajib `creation` unik; generator property test selalu menambah `name asc` sebagai
    pemecah seri kecuali sedang menguji urutan default.
15. **Kolasi** `utf8mb4_unicode_ci` (DB) dan koneksi `utf8mb4_uca1400_ai_ci` (oracle, ditiru Karat): `=` dan `like`
    tidak peka huruf dan sebagian aksen. Karena SQL dijalankan server yang sama, hasilnya sama selama Karat tidak
    memfilter ulang di Rust.
16. **Data agen di oracle hidup**: dokumen `research-*`/`e2e-*` KT Simple bernama hash 10 karakter (tanpa `-`), jadi
    pembatas `name like 'kt-%'` aman. Skenario `write/` dan `desk/` menulis KT Simple/Parent/Series/Submittable ke
    kedua sisi dengan nama acak; property test harus jalan sebelum skenario (setelah pemulihan) atau membatasi ke
    nama seed.
17. **`make oracle-up` membuat ulang container** setiap `oracle/apps` berubah (hash fixture), termasuk dari tahap CI
    `oracle`. Perubahan fixture di luar jendela eksklusif mengganggu agen lain.
18. **`var/apps` tidak disalin ulang tanpa `FORCE=1`** (penanda hanya tag upstream). Usul: penanda `.tag` memuat juga
    hash fixture.
19. **Lisensi `xxhash-rust` BSL-1.0** menggagalkan `cargo deny` (3.4).
20. **Login Karat debug lambat** (PBKDF2 29.000 putaran, sekitar 285 ms, gate1 §6): suite 170+ skenario dengan login
    per skenario menambah sekitar 1 menit. Override profil `[profile.dev.package.{pbkdf2,sha2,hmac}] opt-level = 3`
    memotongnya tanpa dependency baru.

## 7. Usulan desain Rust

### 7.1 Posisi kode

- **`karat-core::cache`** (modul baru; `Site` hidup di karat-core, jadi handle cache paling wajar ada di sana):
  - `CacheClient`: satu per URL Redis per proses (`redis::Client` + `redis::aio::ConnectionManager` lazy), status
    sehat (`AtomicBool`), WARN berjenjang saat gagal.
  - `SiteCache { client: Arc<CacheClient>, prefix: String }` dengan `prefix = "<db_name>|"`; method meniru
    `RedisWrapper`: `get_json`/`set_json(ttl)`, `hget_json`/`hset_json`/`hdel`/`hdel_names`, `delete`,
    `delete_pattern` (SCAN + UNLINK, padanan `delete_keys`), `rpush_raw`, `sismember`, `ping`, `user_key(u, k)` untuk
    `user:<u>:<k>`. Nilai = JSON kompak `serde_json` (tidak kompatibel pickle, sengaja). Semua fail-open
    (`Option`/no-op + WARN) kecuali bila pemanggil meminta `Result` (`try_*`).
  - Backend memori (`SiteCache::memory()`) untuk uji unit tanpa Redis.
  - `CacheEpochs`: array `AtomicU64` per jenis (`Meta`, `Singles`, `InstalledApps`, `Www`, `All`). L1 di crate lain
    menyimpan epoch saat mengisi dan mengosongkan diri bila berbeda.
  - Field baru `Site { cache: SiteCache, epochs: CacheEpochs }`.
- **`karat-db::sites`**: membuat `SiteCache` dari `redis_cache` (config common, override `FRAPPE_REDIS_CACHE`
  sudah ada), registri `CacheClient` per URL, peta `db_name → Arc<Site>` untuk dispatcher, config TTL 60 detik.
- **Bus invalidasi** (`karat-db::invalidate` atau `karat-http` saat `serve`): satu koneksi pub/sub per URL,
  `PSUBSCRIBE *|karat:invalidate`, payload `{"kind":"meta","doctype":"KT Simple"}`/`{"kind":"all"}`; dispatch ke
  `epochs` site; reconnect → bump `All` untuk semua site. Publish lewat `site.cache.publish_invalidate(kind)` yang
  dipanggil setelah commit (antrean di `ctx`, dikirim di akhir request bersama commit D-13).
- **Pemakai**:
  - `karat-auth::session`: `cache_get/set/del` → `site.cache.*("session", sid_hash)`; `clear_user_cache` di `login`;
    `post_login` menjalankan hook `on_login` dari registri D-12 (`note._get_unseen_notes` menulis
    `unseen_notes::<ctx.user saat itu>`); `logout` → `login_as_guest` → hook yang sama.
  - `karat-desk::boot`: `sessions_get` mengikuti 2.4; `metadata_version` dari Redis; `notes` dari Redis; pesan Redis
    mati.
  - `karat-meta::user_settings`: hash Redis; `MetaCache`/`SchemaCache` membaca `epochs`; `clear_cache(site, dt)`
    = clear lokal + publish + `reset_metadata_version`.
  - `karat-db::{singles, globals}`: `epochs`; `invalidate` → publish.
  - `karat-desk::deferred_insert`: `rpush_raw` (hapus batas 10.000).
  - `karat-desk::www::env`: muat ulang bila mtime berubah atau epoch `Www`/`All` berubah.

### 7.2 Dependency dan konfigurasi

```toml
# Cargo.toml workspace
redis = { version = "1.8", default-features = false, features = ["tokio-comp", "connection-manager"] }
proptest = { version = "1.12", default-features = false, features = ["std"] }   # karat-difftest saja
```

```toml
# deny.toml: pengecualian sempit, bukan menambah BSL-1.0 ke allow global
[[licenses.exceptions]]
crate = "xxhash-rust"
allow = ["BSL-1.0"]
```

(Format `[[licenses.exceptions]]` perlu dicek terhadap versi cargo-deny yang terpasang; alternatifnya `allow`
global ditambah `"BSL-1.0"`.) `redis` 1.8.4 dirilis 6 Des 2026; bila ingin versi yang lebih lama dipakai orang,
kunci ke 1.8.3 (23 Nov 2026). MSRV 1.88 ≤ toolchain 1.100.1.

### 7.3 Harness

`scripts/redis/compose.yaml` (project `karat-redis`):

```yaml
name: karat-redis
services:
  cache:
    image: redis:7.2            # sudah ada di server (dipakai oracle), tanpa unduhan
    command: [redis-server, --save, "", --appendonly, "no", --maxmemory, 256mb, --maxmemory-policy, allkeys-lru]
    ports: ["127.0.0.1:6320:6379"]
    restart: unless-stopped
```

- `Makefile`: `redis-up` (`docker compose -f scripts/redis/compose.yaml up -d --wait`), `redis-down`.
- `scripts/harness.sh`: `ensure_karat_redis`, `flush_karat_redis DB` (tolak nama DB tidak valid dan URL selain
  6320; jalankan Lua `SCAN MATCH "<db>|*"` + `UNLINK` lewat `redis-cli EVAL`), dipanggil `restore_karat_db` setelah
  DB dipulihkan. `restore_oracle` tidak berubah. Karat tetap di-restart setelah pemulihan (L1).
- `scripts/karat-env.sh`: tulis `"redis_cache": "${KARAT_REDIS_CACHE:-redis://127.0.0.1:6320}"` ke
  `common_site_config.json`; panggil `ensure_karat_redis`; salin `encryption_key` dari site_config oracle bila ada;
  penanda `var/apps/.tag` = tag + hash fixture.
- `scripts/e2e-karat.sh`: `flush_karat_redis "$db"` setelah `karat-env.sh`.
- `scripts/difftest.sh`: setelah pemulihan dan Karat siap, jalankan `karat-difftest --property` (mode self-check bila
  `--self-check`), lalu skenario.
- `scripts/ci.sh`: tahap `oracle` juga `make redis-up`; `stage_rust` mengekspor `KARAT_TEST_REDIS=redis://127.0.0.1:
  6320` (uji integrasi Redis memakai prefix acak `karat_test_<pid>_<n>|` dan menghapusnya); `PING` sebagai syarat;
  `KARAT_MILESTONE` dinaikkan ke `M2` saat penutupan M2; cek jumlah file `scenarios/read/**.yaml` ≥ 150 dan laporan
  `read/` 100% lulus; penjaga disk (gate1 §10).
- `docs/difftest.md`, `CLAUDE.md` (port 6320, Redis Karat), `docs/deps.md` diperbarui. Peta port di memori user
  (`frappe-port-map`) sebaiknya mencatat 6320 (di luar repo).

### 7.4 Suite `read/` (pertanyaan c)

**Satuan hitung**: satu skenario = satu file YAML (konvensi `docs/difftest.md`: "53 skenario, 310 langkah"). Karena
`as:` per file, setiap dimensi user menambah file. Struktur per subdirektori (nama skenario = path, didukung
`rel_name`).

| Kategori | Direktori | File baru | Pemilik | Data (A = snapshot sekarang, B = fixture v2) | Cara |
| --- | --- | --- | --- | --- | --- |
| Operator x fieldtype: `= !=`, `< > <= >= =< =>`, `in`/`not in`, `like`/`not like`/`ilike`, `is set/not set`, `between`, `timespan`, `regex`, operator aritmetika, nested set (5) | `read/filter/` | 34 | query | A sebagian (Data/Int/Currency KT Simple, Check/Select Language, Datetime `creation`), sisanya B | Generator |
| Varian user dari matriks filter (DocType yang dibaca KT User) | `read/filter/*_limited`, `*_perm` | 8 | query/perm | B | Generator |
| Bentuk filter: dict, list 3/4 elemen, bersarang and/or, `or_filters`, JSON string vs objek, `None`, operator salah, filter child 4 elemen | `read/filter_shape/` | 8 | query | A | Tangan |
| Fields: `*`, list vs string, alias, backtick, field standar, child `items.qty`, link `simple.title`, dict fungsi, fungsi SQL mentah ditolak, field tak dikenal, `_comment_count`/`_assign`, `distinct` | `read/fields/` | 12 | query | A/B | Tangan |
| Agregat dan `group_by` (count/sum/avg/min/max, `aggregate_function`, `get_group_by_count`, count distinct) | `read/agg/` | 8 | query/desk | B | Tangan |
| Order: default, `sort_field` meta, multi kolom, NULL, child, alias agregat, error | `read/order/` | 7 | query | B | Tangan |
| Paging: alias `limit`/`limit_page_length`/`limit_start`/`start`/`page_length` per endpoint, `has_next_page` v2, 0/negatif/string | `read/paging/` | 6 | query/api | A | Tangan |
| Field child: `getdoc`/v1/v2 KT Parent, list KT Child dengan `parent_doctype`, filter child di list induk, baris ganda, Table MultiSelect, permission child | `read/child/` | 8 | query/api | B | Tangan |
| Permission user terbatas (perm.md 7.8) | `read/perm/` | 19 + 10 | perm | A, +10 B | Tangan |
| Guest (reportview, form, client, v2; dua sudah di perm) | `read/guest/` | 4 | perm/api | A | Tangan |
| REST v1 baca: list default (`name` saja), param JSON, order/paging, `as_dict`, read dokumen, Single, tidak ada 404, DocType tak dikenal, nama ber-spasi/`/`/unicode, child, `QUERY` | `read/rest_v1/` | 10 | api | A/B | Tangan |
| REST v2 baca: list, param, `QUERY`, read (null ikut), 404, `count`, `meta`, `method` GET, method DocType, format error, discovery | `read/rest_v2/` | 10 | api | A/B | Tangan |
| `frappe.client` baca: `get_list` (+`parent`), `get_count`, `get`, `get_value` (str/list/dict, `as_dict`), `get_single_value`, `validate_link`, GET vs POST | `read/client/` | 8 | api | A/B | Tangan |
| reportview lanjutan: `get_list`/`get_count` varian, `get_group_by_count`, `get_stats`, view Report dengan kolom child | `read/reportview/` | 5 | desk/query | A/B | Tangan |
| Meta dan form: `getdoctype` semua DocType KT (FR-META-2 lewat KT Types), Custom Field/Property Setter, `getdoc` KT Parent/submitted/cancelled/amended/Single/Series | `read/meta/` | 8 | meta | B | Tangan |
| Token/Basic auth untuk baca (FR-AUTH-3): token sah, Basic, secret salah 401, user disabled | `read/token/` | 4 | auth | B | Tangan |
| **Jumlah baru** | | **169** | | | |
| Sudah ada di `read/` | | 29 | | | |
| **Total** | | **198** | | | |

Tanpa fixture v2 (hanya data A): sekitar 98 file baru yang bermakna → 127 total. Batas aman di atas 150 hanya
tercapai dengan fixture v2. Rata-rata 5 langkah per file → sekitar 850 langkah baru.

**Generator** (hanya untuk matriks operator): subcommand `karat-difftest gen` (Rust, memakai struct `Scenario` dan
`serde_yaml_ng` sehingga keluarannya pasti valid) yang membaca spesifikasi matriks
`crates/karat-difftest/matrix/read-filter.yaml` (operator, keluarga fieldtype, DocType/field, nilai dari tabel seed
v2, user) dan menulis `scenarios/read/filter/<op>_<fieldtype>[_<user>].yaml` berkepala `# DIHASILKAN: karat-difftest
gen; jangan diedit`. Tahap CI `rust` menjalankan `gen --check` (bandingkan dengan file yang ter-commit). Setiap file
hasil berisi langkah yang sama untuk tiga jalur mesin: `reportview.get` (compat), `frappe.client.get_list` (qb), dan
`/api/resource` (qb). Semua langkah dibatasi `name like 'kt-%'`/`'ktt-%'` supaya stabil di oracle hidup. Skenario hasil
generator tetap wajib lulus self-check sebelum commit.

### 7.5 Property test 1.000 kombinasi (pertanyaan c)

- **Letak**: `crates/karat-difftest/src/property.rs`, mode `karat-difftest --property N --seed HEX [--self-check]`,
  memakai klien HTTP, cookie jar, login, dan normalizer yang sudah ada. Spesifikasi generator yang lebih rinci (kelas
  operator per fieldtype, bentuk filter, file dataset `scenarios/proptest/filters.yaml`, flag `--proptest`) ada di
  docs/m2/query.md 7.6; bagian ini hanya menambah sisi infra (seed, kapan jalan, biaya, data). Satukan nama flag dan
  ambang kasus tidak sah (query.md: gagal bila > 20%; di sini: perbaiki generator bila > 5%) saat implementasi.
- **Mesin**: `proptest::test_runner::TestRunner::new_with_rng(Config { cases, max_shrink_iters: 128,
  failure_persistence: None, .. }, TestRng::from_seed(RngAlgorithm::ChaCha, &seed))`. Seed default konstanta di
  kode, bisa ditimpa `--seed`/`KARAT_PROPTEST_SEED`; seed selalu dicetak.
- **Katalog** (deterministik): saat mulai, baca meta (field yang bisa difilter dan tipenya) dan nilai yang ada
  (`SELECT DISTINCT <field> ... ORDER BY 1 LIMIT 50`) dari DB Karat (isinya = snapshot). Kumpulan DocType:
  KT Types, KT Simple (dibatasi `name like 'kt-%'`), KT Parent (+field child), KT Tree, Language, Country.
- **Strategi**: user (Administrator 60%, `user_limited` 20%, `user_perm` 20%) × endpoint (`frappe.client.get_list`,
  `reportview.get`, `/api/resource`, `/api/v2/document`) × 0–4 filter (field, operator yang cocok dengan
  fieldtype, nilai dari katalog atau nilai tepi: `""`, `None`, 0, negatif, wildcard, unicode, tanggal batas) ×
  0–2 `or_filters` × subset `fields` (termasuk field standar dan satu field child/link) × `order_by` (selalu ditambah
  `name asc` kecuali kasus urutan default) × `limit`/`start`.
- **Pembanding**: status dan body setelah normalisasi yang sama dengan difftest, persis (urutan key, int vs float).
  Kasus dengan status bukan 200 di oracle dihitung "tidak valid" dan tidak masuk hitungan 1.000; generator
  diperbaiki bila rasio valid < 95%. Kasus gagal dicetak sebagai langkah YAML siap ditempel menjadi skenario baru
  (aturan suite: bug jadi skenario).
- **Kapan**: tahap CI `difftest`, tepat setelah pemulihan kedua DB dan Karat siap, sebelum skenario (lihat jebakan
  16). Self-check (oracle vs oracle, `--repeat 2`) memvalidasi generator dan determinisme.
- **Biaya**: sekitar 1.000 × (oracle ≈ 5–10 ms + Karat ≈ 3–6 ms) + login 3 user per sisi ≈ 20–40 detik; dengan
  shrinking pada kegagalan maksimal 128 × 2 request tambahan.

### 7.6 Skenario difftest khusus infra

Perilaku Redis sebagian besar tidak bisa dibandingkan langsung (format oracle pickle), jadi difftest infra
sedikit:

| File | Isi |
| --- | --- |
| `www/desk_boot` (ada) | Tetap: boot segar lalu boot dari cache; kini Karat juga mengirim varian cache |
| `auth/session_reuse.yaml` (baru, M2) | Login, beberapa request baca, `Session.update` (tanpa ambang terlewati), logout, sid lama 401 `SessionExpired` + `session_expired: 1` |
| `desk/route_history` (ada) | `db_check` `tabRoute History` tetap kosong setelah antrean pindah ke Redis |
| `read/user_settings` (ada) | Tetap; sekarang lewat hash Redis |
| `read/notes_boot.yaml` (B, butuh Note di fixture) | Opsional: bila fixture v2 menambah satu Note `notify_on_login`, login lalu `/desk` → `notes` `[]` (bug 2.5), logout, login lagi → `notes` berisi Note |

### 7.7 Unit test dan uji integrasi

- Unit (`karat-core::cache`, backend memori): `make_key` (prefix, `user:`), JSON round-trip (int vs float, urutan
  key), fail-open (backend error → None, WARN satu kali), `delete_pattern`.
- Integrasi dengan Redis nyata (lewati bila `KARAT_TEST_REDIS` kosong): dua `Sites` (meniru dua proses) pada DB
  pribadi + Redis: (1) sesi dibuat di A terbaca di B; (2) `clear_cache(site, "KT Simple")` di A membuat B memuat ulang
  meta (ubah baris Property Setter di DB pribadi lalu publish); (3) reconnect pub/sub (`CLIENT KILL TYPE pubsub`
  pada prefix uji) → L1 dikosongkan; (4) `flush` per prefix tidak menyentuh prefix lain.
- `karat-auth`: login menulis `unseen_notes::Guest`, logout menulis `unseen_notes::<user>`, boot membaca kunci user
  (dengan Note di DB pribadi).
- `karat-desk::boot`: varian cache punya urutan key 2.4; pesan "Redis cache server not running" saat backend
  gagal.
- `karat-difftest`: generator `gen --check`; property runner dengan server tiruan (dua `axum` lokal yang menjawab
  sama/berbeda) untuk menguji pelaporan dan shrinking.

## 8. Perkiraan ukuran dan urutan kerja

| Bagian | Baris kode | Baris uji / data |
| --- | --- | --- |
| `karat-core::cache` (klien, `SiteCache`, backend memori, epochs) + `karat-db` (registri, bus, config TTL) | 600–800 | 300–400 |
| Port state kelas A (sesi, `clear_user_cache`, boot cache, `metadata_version`, notes + hook `on_login`, `_user_settings`, deferred insert) | 450–600 | 250–350 |
| Invalidasi kelas B (meta, Single, `installed_apps`, www mtime) | 200–300 | 150 |
| Harness (compose, `harness.sh`, `karat-env.sh`, `e2e-karat.sh`, `difftest.sh`, `ci.sh`, Makefile) | 120–180 (shell/YAML) | |
| Fixture v2 (4 JSON DocType + 1 child, `seed.py`, patch, `verify-v2.sql`) | 250–350 Python + ~700 JSON | |
| Property test (`property.rs`, katalog, strategi, laporan) | 600–800 | 150 |
| Generator matriks (`gen`) + spesifikasi | 300–400 | ~42 file YAML hasil |
| Skenario tulisan tangan | | ~127 file, ~650 langkah |

Perkiraan usaha (satu agen, laju M1): infra Redis + harness 0,3–0,4 H; fixture v2 0,15 H termasuk jendela; property
test + generator 0,25 H; skenario tersebar ke agen area. Total bagian infra sekitar 0,7–0,8 H dari anggaran M2
1,5–2 H (gate1 §9).

Urutan kerja:

1. **Keputusan** (orchestrator/user): fixture v2 dan jendela eksklusif, `encryption_key` oracle, topologi Redis
   (port 6320, pengosongan per prefix sebagai tafsir "Redis masing-masing dikosongkan"), letak klien di karat-core.
2. **Jendela eksklusif** (segera setelah gelombang riset): fixture v2 → snapshot v2 → rekam boot → `ci full`.
3. **Redis infra**: compose + `make redis-up`, `deny.toml`, `docs/deps.md`, `karat-core::cache`, harness flush,
   `karat-env.sh`. `make check` dan `ci.sh` tetap hijau (fail-open).
4. **Sesi ke Redis** (S-AUTH-10, FR-AUTH-2) dan `clear_user_cache` → semua skenario `auth/`/`desk/` tetap lulus.
5. **Boot**: `bootinfo` (S-BOOT-25), `metadata_version` (S-BOOT-24), notes + hook `on_login` (S-BOOT-23, bersama
   agen auth untuk registri hook S-AUTH-02).
6. **`_user_settings`, deferred insert** (S-MISC-04 dipersempit, S-META-02 ditulis ulang).
7. **Bus invalidasi + epochs** (S-META-01, S-HTTP-14, S-WWW-13) dengan uji integrasi dua `Sites`.
8. **Difftest**: `gen` + matriks operator, `--property`, penghitung `read/`, `KARAT_MILESTONE`.
9. Skenario area (paralel, oleh agen perm/query/api/meta/auth) mengikuti tabel 7.4.
10. Penutupan: `docs/stubs.md` (hapus 19, persempit 11), `docs/difftest.md`, `CLAUDE.md`, CHANGELOG.

## Pertanyaan terbuka

1. **Fixture v2**: setuju menambah `KT Types`, `KT Tree`, `KT Owned` (+ child `KT Types Tag`) dan seed? SPEC M0
   menyebut lima DocType uji; ini perluasan, bukan pengganti. Jendela eksklusif kapan?
2. **`encryption_key` oracle**: boleh diset nilai tetap di `site_config.json` oracle saat prosedur fixture (untuk API
   key FR-AUTH-3)? Ini juga menarik dekripsi Password (bagian FR-AUTH-6) ke M2.
3. **Tafsir "Redis masing-masing dikosongkan"**: cukup hapus `<db_name>|*` di Redis bersama Karat (usulan), atau
   difftest wajib Redis/logical DB sendiri (`redis://127.0.0.1:6320/1` + `FLUSHDB`)? Pub/sub tetap global di kedua
   opsi.
4. **Letak klien Redis**: `karat-core` (usulan, karena `Site` ada di sana) atau `karat-db` lewat `Site::ext`?
5. **Satuan "150 skenario"** = file (konvensi difftest.md). Konfirmasi.
6. **Generator**: Rust (`karat-difftest gen`, usulan) atau Python stdlib seperti `scripts/har-to-contract.py`?
7. **Property test di setiap `ci.sh difftest`** (SPEC: "tiap PR") dengan biaya sekitar 30–60 detik: setuju?
8. **`deny.toml`**: pengecualian sempit `xxhash-rust` BSL-1.0 (usulan) atau tambah BSL-1.0 ke allow global?
9. **Kunci shared tanpa prefix** (`assets_json`, `concurrency:*`): Karat tidak memakainya; bila nanti perlu (M4/M5),
   prefix per bench (`karat:<hash sites dir>|`) supaya instans Karat tidak saling tabrak.
