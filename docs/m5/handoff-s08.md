# Serah terima M5 tahap S8 (gelombang 1): auth II, tracker login, rate limit, Password field

S8 mengerjakan auth II M5 ([plan.md](plan.md) bagian 3.2 S8, M5-D1 e, M5-D14, U5 K10; [auth.md](auth.md) 2.6, 2.7,
2.1, 2.2, 7.2-7.4): `LoginAttemptTracker` (FR-AUTH-7, menghapus S-AUTH-03), perintah cache mentah dan dekorator
`rate_limit` di registri method (`call_bind` dipecah, `Retry-After`; memecah S-AUTH-15), `conf.rate_limit`
(`RateLimiter`, bagian S-HTTP-13), `DocFlags::ignore_save_passwords`, `get_decrypted_password(raise_exception=True)`,
`karat_doc::password::get_password`, `frappe.client.get_password`, dan primitif
`karat_auth::password::update_password(ctx, user, pwd, logout_all_sessions)`. Port 19308 (proses kedua 19408), DB
`karat_m5s08`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `fb99c1d` |
| Tracker login `karat-auth/src/tracker.rs` (`get_login_attempt_tracker`, `add_failure_attempt`, `add_success_attempt`, `is_user_allowed`, `delete_login_failed_cache`), urutan `login.rs:authenticate` persis auth.md 2.6, uji `FixedClock`; baris S-AUTH-03 dihapus | selesai | `225712f` |
| Perintah cache mentah (`set_nx_ex`, `incrby`, `ttl`, `expire`) di `karat_core::cache` dan backend Redis (baris owners `backend.rs` lewat ORCH `7c097a4`) | selesai | `5e3f6b8` |
| Dekorator `rate_limit` (`karat-http/src/rate_limit.rs`, `call_bind` dipecah `prepare_call`/`finish_call`, `pipeline.rs:call_whitelisted`), `send_login_link` (S-AUTH-15 dipecah) | selesai | `93ee19c` |
| `conf.rate_limit` (`karat-http/src/rate_limiter.rs`: `from_conf`, `load`, `apply`, `headers`, `update`, `respond`; `pipeline.rs:before_request`, `respond`, `html_error_page` 429; `response.rs:process_response`), S-HTTP-13 dipecah | selesai | `6a08b98` |
| ADR 0003 menandai S-AUTH-03 "baris dihapus" (aturan 7 `stub_registry`; `KARAT_STUB_GATE=M4` merah antara `225712f` dan perbaikan ini), baris owners lewat ORCH `68b78a5` | selesai | `ab5659d` |
| Uji tracker dua `Site` berbagi Redis Karat nyata (`KARAT_TEST_REDIS`), uji manual dua proses Karat 19308/19408, isi handoff (antarmuka, cara uji, registri, notice, upstream map, lingkungan) | selesai | `152308d` |
| Uji router lama `rate_limit_di_config_dijawab_d4` diperbarui (owners lewat ORCH `7f6b00d`), regresi `auth/` + `www/login` oracle vs Karat, cek HEAD di worktree bersih | selesai | `daf6e9b` |
| Uji DB pribadi `karat-auth` (dua kali berturut-turut, tracker tetap di Redis), `karat-http`, `karat-doc` hijau; pembersihan tahap; ukuran | selesai | (commit ini) |
| Password field: `ignore_save_passwords` (`validate.rs:save_passwords_doc`), `crypto::get_decrypted_password_strict` (`raise_exception=True`), `karat_doc::password::get_password`, `frappe.client.get_password`, `karat_auth::password::update_password`; skenario `read/auth/get_password` (shared): self-check oracle hidup 15/15, oracle vs Karat 15/15 (baris `pub mod perm_log;` milik S7 yang ikut terbawa di `1051386` dibuang `24f4dce`, lihat Lingkungan) | selesai | `1051386` |
| Skenario `write/auth/login_lockout`, `write/auth/send_login_link_rate` (`reset`): `--check` lulus, self-check Karat vs Karat lulus (19/19 dan 10/10 termasuk dbdiff); self-check OE belum (slot `res-lock.sh` ditolak: swap > 6 GiB), lihat bagian 3 | sebagian (OE) | `37b811b` |
| Agen lanjutan ke-2: `frappe.call` di dalam proses (`api::Dispatcher::call`) menegakkan `@rate_limit` lewat `rate_limit::call_checked` (batas yang dulu dicatat hilang); kelebihan argumen posisional kini `TypeError` fase 2 dengan urutan `ceval.c:initialize_locals` dan teks `too_many_positional` CPython (`from A to N`, `was`, keyword-only); spec ber-`@rate_limit` tidak memvalidasi tipe argumen posisional (`rate_limit.wrapper` `co_argcount` 0); baris owners `api/mod.rs` lewat ORCH `be7be71` | selesai | `5265891` |
| Agen lanjutan ke-2: regresi sesudah `5265891` (oracle vs Karat shared `read/search/`, `auth/`, `www/login`, `read/link/`, `desk/limited/link_search`, `read/list/contact_address`: 38 lulus, 367 PASS, 0 FAIL, H5 0, counter oracle tetap 73 entri), self-check Karat vs Karat dua skenario `reset` 29/29, `make check` 1.560/0, uji DB pribadi `karat-http`+`karat-auth` 235/0, `cargo deny` ok, `KARAT_STUB_GATE=M4` 13/13; OE tetap tertahan swap; pembersihan | selesai | (commit ini) |
| Penutupan 14 Des (1): `write/auth/send_login_link_rate` membandingkan `headers.retry-after` di dua langkah 429 dengan `tolerance: { headers.retry-after: 5 }` (field S3 `85a25e3`); `--check` lulus; self-check OE (`karat_m5s08_oe`, slot `oe`) 3 run 10/10, OE vs Karat pribadi 19308 2 run 10/10 termasuk dbdiff; lihat bagian "Penutupan 14 Des" | selesai | `e85efbc` |
| Penutupan 14 Des (2)-(4): gladi `write/auth/login_lockout` di OE dengan `user_lockout` buatan logika `seed_v5_users` (pristine gladi `karat_m5s08_pristine_lk`): self-check OE 2 run 19/19; OE vs Karat 2 run 16/3 FAIL (langkah 1, `db_check` 16, dbdiff) karena request pertama sesudah cache dikosongkan berjalan sebagai Administrator di upstream (`get_installed_apps` -> `connect()`); draft ADR 0008 (rekomendasi fail-safe + DEV baru; nomor "DEV-47" di teks awal bertabrakan dengan alokasi S10, dikoreksi lanjutan ke-2); prosedur jendela G1; komentar kepala skenario | sebagian (menunggu keputusan ADR 0008) | `e6e25ef` |
| Penutupan 14 Des (5): cek akhir (`make check` 1.567/0/2, `cargo deny` ok, `KARAT_STUB_GATE=M4` 13/13) dan pembersihan (OE `down --drop`, tiga DB dan user DB, Redis, `var/sites`); salinan biner scratch tertinggal (izin) | selesai | `4632eef` |
| Penutupan 14 Des lanjutan ke-2 (6): koreksi nomor DEV draft ADR 0008 (DEV-47 milik S10 di tabel alokasi `decisions.md`; usulan DEV-54); analisis penanda harness (opsi B di tempat melonggarkan langkah 16 dan dbdiff); opsi B2 (pemanasan `GET ping` di `login_lockout` + skenario khusus `write/auth/login_fail_cold_cache` ber-DEV) dibuktikan di OE dari salinan scratch: `login_lockout` B2 OE vs Karat 2 run LULUS 20/20 termasuk dbdiff, skenario khusus 3 PASS + 1 DEV persis; skenario repo tidak diubah; salinan biner scratch terhapus; pembersihan | selesai (keputusan ADR 0008 tetap menunggu ORCH) | `1f5fb0b` |
| Penutupan 14 Des lanjutan ke-2 (6.4-6.5): cek akhir sesudah `1f5fb0b` (`make check` 1.567/0/2, `cargo deny` ok, `KARAT_STUB_GATE=M4` 13/13, `--check` 551) dan sisa scratch kecil `b2/` (izin `rm` ditolak) | selesai | (commit ini) |

## Penutupan 14 Des

Agen penutupan S8 (workflow `wf_af18f0f5-f41`, 14 Des 2026 mulai 09.47 WIB), port 19308, OE 19708/19808/19908, DB
`karat_m5s08`, `karat_m5s08_pristine`, `karat_m5s08_oe`. Lingkup: syarat selesai S8 yang tertahan semafor swap, tanpa
memperluas tahap. Slot `oe` langsung didapat (kriteria K-M5-4: `res-lock.sh mem` 09.47 MemAvailable 8.237 MiB, laju
swap-in 91,5 halaman/detik, swap terpakai 7.756 MiB). Biner `karat` dan `karat-difftest` HEAD `3286e39` disalin ke
scratch (M5-D24). OE dinyalakan dengan prosedur [handoff-s02.md](handoff-s02.md) "Prosedur OE terbukti" (`serve` 35
detik, impor snapshot v4); DB pristine `karat_m5s08_pristine` cocok `fixtures/pristine-v4.sums`.

1. **`write/auth/send_login_link_rate` terhadap OE, lalu OE vs Karat** (M5-D18 h, FR-AUTH-7). Sesudah S3 penutupan
   meng-commit toleransi angka per langkah (`85a25e3`, `scenario.rs:Step::tolerance`,
   `runner.rs:align_within_tolerance`), dua langkah 429 (`tanpa email 6`, `redirect_to saja`) kini `expect_same:
   [status, body, headers.retry-after]` dengan `tolerance: { headers.retry-after: 5 }`; komentar kepala skenario
   menyebut `frappe/rate_limiter.py:rate_limit` (`Retry-After` = `str(max(frappe.cache.ttl(cache_key), 1))`). Bukti
   (env OE dari `serve`, `DIFFTEST_RESET=all DIFFTEST_PRISTINE_DB=karat_m5s08_pristine
   DIFFTEST_ADMIN_DB=mysql://root:…@127.0.0.1:3320 DIFFTEST_KARAT_SITES=var/sites-karat_m5s08`):
   - `karat-difftest --check`: 551 skenario valid.
   - Self-check OE `--self-check --only-exact write/auth/send_login_link_rate`: 3 run berturut-turut LULUS, 10 PASS / 0
     FAIL (9 langkah + dbdiff), 5xx tiruan oracle 5 (`TypeError` 500, H11), reset 2 kali per run (Redis OE dikosongkan
     selain `rq:*`, jadi counter `rl:*` mulai 0 di kedua sisi).
   - OE vs Karat pribadi 19308 (`DIFFTEST_KARAT_URL=http://127.0.0.1:19308
     DIFFTEST_KARAT_DB=mysql://root:…@127.0.0.1:3320/karat_m5s08`, tanpa `--self-check`): 2 run LULUS, 10 PASS / 0 FAIL,
     501 Karat 0, 5xx khusus Karat 0.
   - Nilai teramati sesudah run (request manual ke-10 dalam jam yang sama, kedua sisi): OE `HTTP/1.1 429 TOO MANY
     REQUESTS` + `Retry-After: 3593`, Karat `429 Too Many Requests` + `retry-after: 3593`; kunci Karat
     `karat_m5s08|rl:frappe.www.login.send_login_link:127.0.0.1:3600`. Bahwa 3600 vs 60, format lain, dan header di satu
     sisi saja tetap gagal dibuktikan uji runner S3 `runner::tests::retry_after_dengan_toleransi` (server tiruan).
2. **Gladi `write/auth/login_lockout` di OE dengan `user_lockout` buatan logika seed v5** (FR-AUTH-7, M5-D5 c). Image
   dan snapshot OE masih v4 (`seed.py` di image tidak memuat `seed_v5`), jadi `user_lockout` dibuat di DB OE dengan
   logika `oracle/apps/karat_fixtures/karat_fixtures/seed.py:seed_v5_users` baris F6 (User `User Lockout`, role `KT
   User`, `send_welcome_email` 0, `new_password` fixture, `creation`/`modified` `ts5(1, 2)` = `2026-12-02
   01:00:02.000002`, `flags.keep_user_and_timestamp`, `insert(ignore_permissions=True)`, timestamp Notification
   Settings disamakan) lewat `scripts/oracle-sandbox.sh exec env/bin/python - < mk_lockout.py` (`frappe.init(site=
   "oracle.localhost", sites_path="sites")`, `connect`, `set_user("Administrator")`, insert, commit) dengan `worker`
   hidup untuk job `create_contact`. Insert User nyata itu mengubah 12 tabel (`__Auth`, `tabComment`, `tabContact`,
   `tabContact Email`, `tabDefaultValue`, `tabDocShare`, `tabHas Role`, `tabNotification Settings`, `tabNotification
   Type Preference`, `tabPermission Log`, `tabUser`, `tabUser Social Login`; `reset-db --verify-only` terhadap pristine
   v4). DB OE itu lalu disalin menjadi pristine gladi `karat_m5s08_pristine_lk` (`CREATE DATABASE … COMMENT 'S8
   penutupan: salinan OE v4 + user_lockout (seed_v5_users), bukan snapshot'`, `mariadb-dump --single-transaction |
   mysql`, 28 detik; `--verify-only` OE = pristine_lk), sehingga runner mereset OE dan Karat pribadi dari pristine yang
   sama-sama memuat `user_lockout`. Hasil (`DIFFTEST_PRISTINE_DB=karat_m5s08_pristine_lk`, env lain sama dengan butir 1):
   - Self-check OE `--self-check --only-exact write/auth/login_lockout`: 2 run LULUS 19 PASS / 0 FAIL, 5,0 detik per run
     termasuk dua reset (langkah ke-12 jauh di bawah batas 60 detik); langkah 16 = 500 `SecurityException` di kedua
     sisi (5xx tiruan oracle 1).
   - OE vs Karat pribadi 19308: 2 run GAGAL 16 PASS / 3 FAIL, deterministik. Langkah 2-15, 17, 18 sama, dan langkah 16
     sama di `status`, `body`, `headers.set-cookie` (tracker per user Karat = oracle). Yang beda hanya:
     - langkah 1 `raw`: oracle `{"message":"Invalid login credentials","exception":"frappe.exceptions.AuthenticationError","exc_type":"AuthenticationError","exc":"<EXC>"}`
       (138 karakter), Karat `{"message":"Invalid login credentials","exc_type":"AuthenticationError"}` (72);
     - `db_check` langkah 16 `db[tabActivity Log][0].owner`: oracle `Administrator`, Karat `Guest`;
     - dbdiff `tabActivity Log.added[0].owner` dan `.modified_by`: oracle `Administrator`, Karat `Guest` (baris
       kegagalan pertama; 16 baris Activity Log lain sama).
   Penyebabnya bukan tracker S8 tetapi perilaku upstream yang belum di-port (butir 3).
3. **Temuan: request pertama tanpa `<db>|installed_app_modules` berjalan sebagai Administrator sampai `LoginManager`**.
   Rantai upstream (v16.63.1): `frappe/app.py:init_request` (188-202) memanggil `frappe.init(site, …,
   is_request=True)` sebelum `frappe.connect(set_admin_as_user=False)`; `frappe/__init__.py:init` baris 224 memanggil
   `setup_module_map(include_all_apps=False)` (1052-1081), yang saat `client_cache` `installed_app_modules` kosong
   memanggil `get_installed_apps` (937-955); karena `frappe.db` belum ada, fungsi itu memanggil `connect()` dengan
   bawaan `set_admin_as_user=True` (baris 280 `set_user("Administrator")`). `connect(set_admin_as_user=False)` di
   `init_request` tidak mengembalikan user, jadi `frappe.session.user` = Administrator sampai `LoginManager` membuat atau
   melanjutkan sesi. Request biasa langsung dikoreksi (`make_session(resume=True)`/`login_as_guest`), tetapi login yang
   gagal (`auth.py:LoginManager.fail` 330-336) menulis Activity Log dengan owner/modified_by Administrator
   (`activity_log.py:add_authentication_log`, `Document.set_user_and_timestamp`), dan `utils/response.py:report_error`
   (39-53) melampirkan `exception` dan `exc` berisi traceback Python ke klien Guest karena `is_traceback_allowed()`
   (68-78) melihat `is_system_user()` benar (System Settings fixture `allow_error_traceback` 1). Bukti manual di OE (14
   Des 09.58-10.02 WIB, request `POST /api/method/login` password salah):
   - tanpa mengosongkan apa pun: respons 72 karakter, owner Guest;
   - `DEL` semua kunci selain `rq:*`: request pertama memuat `exception` + `exc` traceback lengkap (`app.py` line 115
     `init_request` … `auth.py` line 336 `fail`), owner Administrator; request kedua normal;
   - `DEL karat_m5s08_oe|app_hooks` saja: normal; `DEL karat_m5s08_oe|installed_app_modules` saja: request pertama
     beranomali, kedua normal;
   - `DEL installed_app_modules`, lalu `GET /api/method/ping`, lalu login gagal: normal (request apa pun mengisi ulang);
   - `bench --site oracle.localhost clear-cache` (`frappe.clear_cache`, `global_cache_keys` memuat
     `installed_app_modules`): kunci hilang, login gagal berikutnya beranomali (traceback ke Guest, owner
     Administrator). Jadi perilaku ini terlihat di produksi sesudah setiap `clear_cache` atau Redis cache dikosongkan.
   Karat tidak punya padanan (sesi Guest sejak awal request; `crates/karat-auth/src/login.rs:authenticate` dan
   `karat-http/src/response.rs:report_error` tidak melihat Administrator), jadi skenario `reset` yang request
   pertamanya login gagal berbeda. Dari 3 skenario `isolation: reset` yang request pertamanya ke `/api/method/login*`
   (`write/auth/login_lockout`, `write/auth/send_login_link_rate` lewat path, `write/desk/notification_settings_boot`),
   hanya `login_lockout` yang langkah pertamanya login gagal; `send_login_link_rate` lulus OE vs Karat (bukan jalur
   login, sesi Guest dilanjutkan sebelum handler). Keputusan tiru atau deviasi di luar wewenang S8: draft ADR 0008 di
   bawah. Komentar kepala `scenarios/write/auth/login_lockout.yaml` mencatat temuan ini; ekspektasi skenario tidak
   diubah (tidak dilonggarkan).
4. **Prosedur `write/auth/login_lockout` untuk jendela G1** (sesudah fixture v5 G1, handoff-s04 bagian 4.1). Jangan
   pernah mengunci `user_lockout` di oracle hidup di luar jendela; pagar S3 (`6db279f`) menolak `write/` terhadap
   oracle hidup tanpa token, dan skenario `reset` tetap `TIDAK-DIJALANKAN` tanpa token.
   1. Prasyarat: image dan snapshot v5 terpasang, `fixtures/verify-v5.sql` `JUMLAH BEDA 0` (memuat baris
      `user_lockout`), pristine v5 G1 cocok `fixtures/pristine-v5.sums`, keputusan draft ADR 0008 diambil. Bila
      keputusan belum ada atau belum diterapkan, hasil OE vs Karat yang benar adalah 16 PASS / 3 FAIL persis seperti
      butir 2 (langkah 1, `db_check` 16, dbdiff owner/modified_by satu baris Activity Log), bukan regresi tracker.
      Bila opsi B2 sudah diterapkan (butir 6, draft ADR): `login_lockout` 20/20 termasuk dbdiff, dan
      `write/auth/login_fail_cold_cache` 3 PASS + 1 DEV (langkah 1) ikut daftar `reset`; self-check keduanya harus
      lulus tanpa DEV (24 PASS di gladi OE).
   2. OE (tanpa jendela, slot `oe`): `SANDBOX_STAGE=g1 SANDBOX_DB=karat_m5g01_oe SANDBOX_HTTP_PORT=19791
      SANDBOX_REDIS_PORT=19891 SANDBOX_SOCKETIO_PORT=19991` (regex OE menolak `karat_m5g1_oe`), `serve > oe.env`,
      `eval "$(grep '^export ' oe.env)"`, `worker`, `heartbeat` <= 5 menit. Pristine v5 lewat `ensure_pristine_db`.
      Self-check: `DIFFTEST_RESET=all DIFFTEST_PRISTINE_DB=<pristine v5> DIFFTEST_ADMIN_DB=mysql://root:…@127.0.0.1:3320
      DIFFTEST_KARAT_SITES=var/sites-karat_m5g1 karat-difftest --self-check --only-exact write/auth/login_lockout`
      (harapan 19/19, langkah 16 500 `SecurityException`, 5xx tiruan oracle 1). OE vs Karat: tambah
      `DIFFTEST_KARAT_URL=http://127.0.0.1:19510 DIFFTEST_KARAT_DB=mysql://root:…@127.0.0.1:3320/karat_m5g1`, tanpa
      `--self-check`. Akhiri `down --drop`.
   3. Oracle hidup (hanya di jendela, token `KARAT_ORACLE_WINDOW` terekspor, atau di dalam `ci.sh full`): skenario ikut
      daftar `reset` (bersama `write/auth/send_login_link_rate`); runner mereset DB oracle dari pristine v5 dan
      mem-FLUSHALL `redis-cache` oracle, jadi langkah 1 selalu kena butir 3. Syarat run: tidak ada klien host lain yang
      gagal login ke oracle selama skenario (tracker IP `10.0.2.1` dipakai bersama; skenario menambah paling banyak 6
      kegagalan IP di antara dua login Administrator, jadi lebih dari 4 kegagalan dari klien lain dalam 60 detik
      mengunci semua login host, termasuk Administrator, selama 60 detik); langkah ke-12 (request ke-16) < 60 detik
      sesudah kegagalan pertama (gladi OE: seluruh skenario 5 detik).
   4. Sesudah run: hash `login_failed_count`/`login_failed_time` Redis cache oracle memuat `user_lockout` count 11
      tanpa TTL (lepas sendiri 60 detik sesudah kegagalan pertama, hilang di FLUSHALL reset berikutnya); tracker IP
      sudah direset login Administrator terakhir; 3 sesi Administrator sudah di-logout skenario; 17 baris Activity Log
      dibuang pemulihan runner/`finalize_oracle`. Tidak ada pembersihan manual tambahan.
   5. Pengganti sebelum snapshot v5 (tahap gelombang 2 yang butuh user v5 di OE): cara butir 2 (`mk_lockout.py` dari
      logika `seed_v5_users`, salin DB OE ke pristine `<db>_pristine_<x>` dengan komentar bukan `snapshot:`, jadi
      `ensure_pristine_db` membangunnya ulang bila dipanggil atasnya). Pristine seperti itu tidak cocok manifest dan
      tidak boleh dipakai sebagai bukti gerbang.
5. **Cek akhir dan pembersihan** (14 Des 10.05-10.10 WIB). `make check` rc=0 (1.567 lulus, 0 gagal, 2 diabaikan; working
   tree juga memuat hunk tahap lain yang belum di-commit, `crates/karat-desk/src/misc/notifications.rs`), `cargo deny
   check` ok, `KARAT_STUB_GATE=M4 stub_registry` 13/13, `karat-difftest --check` 551 skenario valid. Tidak ada stub, DEV,
   atau kode Rust yang berubah di penutupan. OE `down --drop` (10.03 WIB: DB `karat_m5s08_oe` dan user-nya di-DROP,
   `target/oe/s08` dihapus, slot `oe` dilepas, tanpa container `karat-m5-s08-*`); Karat 19308 dimatikan; DB
   `karat_m5s08`, `karat_m5s08_pristine`, `karat_m5s08_pristine_lk` dan user `karat_m5s08`@`'%'` di-DROP
   (`@'10.0.2.1'` tidak ada); `flush_karat_redis karat_m5s08` (10 kunci); `var/sites-karat_m5s08` dihapus. Oracle hidup
   tidak disentuh sama sekali (tanpa request, tanpa kunci bersama). **Tindakan manual**: salinan biner
   `/tmp/claude-1001/s/655688306844/scratchpad/m5-s08/bin` (`karat`, `karat-difftest`, ±161 MB di disk root) tidak
   bisa dihapus (`rm` ditolak izin sesi); sisa scratch lain hanya log, pesan commit, `oe.env` (URL OE yang sudah
   mati), dan `mk_lockout.py`.
6. **Agen lanjutan ke-2 (14 Des ±10.12-10.30 WIB)**. Belum ada keputusan ORCH atas draft ADR 0008 (`decisions.md`,
   `handoff-keputusan.md`, `docs/adr/` diperiksa ±10.12 WIB), jadi syarat selesai `login_lockout` OE vs Karat tetap
   menunggu. Yang dikerjakan tanpa keputusan:
   1. **Koreksi nomor DEV.** Draft awal menyebut "DEV-47", padahal tabel "Alokasi deviasi dan errata"
      [decisions.md](decisions.md) sudah memberi DEV-47 ke S10 (worker at-least-once) dan DEV-48..DEV-53 ke S16, S19,
      S21, S20. Nomor DEV hanya dari tabel itu, jadi opsi B butuh nomor baru dari ORCH. Usulan: **DEV-54** (nomor
      kosong pertama sesudah tabel; `grep DEV-5[4-9]` di `docs/`, `scenarios/`, `crates/` kosong). Agen gerbang
      jangan menulis baris "DEV-47" dari draft awal.
   2. **Batas penanda harness** (`crates/karat-difftest/src/scenario.rs`: `Step::deviation`, `IgnoreSpec`,
      `DbCheckSpec`, `DbDiffSpec`; [difftest.md](../difftest.md) "Milestone gerbang dan deviasi"). `ignore` hanya untuk
      key `body` (memotong `raw` juga), `db_check` tidak punya pemaaf per kolom, `deviation` langkah memaafkan
      seluruh langkah (status, body, Set-Cookie), dan dbdiff skenario hanya `auto` atau `off`. Opsi B "di tempat"
      (B1) karena itu hanya bisa lewat `deviation` di langkah 16, padahal langkah itu asersi utama penguncian, ditambah
      `db_diff: { mode: off, deviation }` untuk seluruh skenario. Itu melonggarkan skenario, jadi B1 ditolak di draft.
   3. **Opsi B2 dibuktikan di OE** (salinan scratch `scenarios/` + salinan `docs/deviations.md` yang memuat baris
      DEV-54 usulan, `karat-difftest <root> --deviations <salinan>`; skenario dan `docs/` repo tidak diubah). Biner HEAD
      `3286e39`, sama dengan kode HEAD `4632eef` (tanpa perubahan `crates/`, `scripts/`). OE s08 (slot `oe` langsung,
      `res-lock.sh mem` MemAvailable 8.474 MiB, laju swap-in 1 halaman/detik), `serve` 32 detik, `worker`,
      `user_lockout` dari `mk_lockout.py` (job `create_contact` selesai), pristine gladi `karat_m5s08_pristine_lk`
      (salinan OE, `reset-db --verify-only` sama), Karat pribadi 19308 dari `karat-env.sh`.
      - Garis dasar skenario repo, OE vs Karat: 16 PASS / 3 FAIL, langkah dan beda sama dengan butir 2 (tereproduksi).
      - Self-check OE kedua skenario B2: 2 run LULUS, 24 PASS / 0 FAIL.
      - OE vs Karat: 2 run LULUS, 23 PASS / 0 FAIL / 1 DEV. `login_lockout` B2: 20/20 termasuk dbdiff dan `db_check`
        owner langkah 17 (dulu 16). Jadi tracker Karat sama dengan oracle di semua langkah sesudah cache app hangat.
        `login_fail_cold_cache`: langkah 1 `DEV (DEV-54)` dengan beda persis `raw` (`exception`/`exc`, 138 vs 72
        karakter), `db[tabActivity Log][0].owner` dan `.modified_by` Administrator vs Guest; langkah 2 (cache hangat,
        user lain) sama persis termasuk `db_check` owner/modified_by Guest; langkah 3-4 sama.
      - `karat-difftest --check` atas salinan: 552 skenario valid, `DEV-54: 1 langkah
        (write/auth/login_fail_cold_cache#1)`.
   4. **Pembersihan** (10.16-10.18 WIB): OE `down --drop` (DB `karat_m5s08_oe` dan user-nya, slot `oe` dilepas),
      Karat 19308 dimatikan, DB `karat_m5s08`, `karat_m5s08_pristine_lk` dan user `karat_m5s08`@`'%'` di-DROP
      (`@'10.0.2.1'` tidak ada, `karat_m5s08_pristine` tidak dibuat), `flush_karat_redis karat_m5s08` (10 kunci),
      `var/sites-karat_m5s08` dihapus. Salinan biner `/tmp/claude-1001/s/655688306844/scratchpad/m5-s08/bin` kini
      **terhapus** (`rm` berhasil di sesi ini), jadi tindakan manual butir 5 tidak berlaku lagi. Oracle hidup tidak
      disentuh. Sisa scratch: salinan `b2/` (skenario dan `deviations.md` gladi, ±3,4 MB) dan `b2-dump-1`/`b2-dump-2`
      (respons ternormalisasi, sid tersamar) di `/tmp/claude-1001/s/655688306844/scratchpad/m5-s08`; `rm -rf` ditolak
      izin sesi, tanpa rahasia dan tanpa biner (tindakan manual kecil).
   5. **Cek akhir** sesudah `1f5fb0b` (10.20 WIB): `make check` rc=0 (1.567 lulus, 0 gagal, 2 diabaikan), `cargo deny
      check` ok, `KARAT_STUB_GATE=M4 stub_registry` 13/13, `karat-difftest --check` 551 skenario valid. Tidak ada
      kode, skenario, stub, atau DEV yang berubah; tidak ada proses, container, slot, DB, atau kunci Redis S8 tersisa.

### Draft ADR 0008 (usulan; berkas `docs/adr/` bukan milik S8, ORCH memindahkannya)

Judul usulan: `docs/adr/0008-request-pertama-sesudah-clear-cache-sebagai-administrator.md`. Status: draft, menunggu
ORCH/user.

- **Konteks**: butir 3. Perilaku upstream terlihat dari luar (CLAUDE.md "Gaya port": bawaan tiru), tetapi wujudnya
  traceback Python ke klien yang belum login dan owner audit Activity Log yang salah, muncul sesudah setiap
  `clear_cache`/pengosongan Redis cache. Pola keputusan yang ada: K-M5-6 (R0A-2 fail-safe, DEV-45 diperluas), U5 (K1-K4
  fail-safe, K5-K11 tiru).
- **Opsi A, tiru**: Karat menandai "cache app dingin" dengan kunci Redis `<db>|installed_app_modules` (dihapus
  `clear_cache` Karat lewat `GLOBAL_CACHE_KEYS` `crates/karat-meta/src/cache.rs`): setiap request menjalankan `SET
  <kunci> <penanda> NX GET` (Redis >= 7.0; satu perintah, bisa dipipeline dengan baca sesi), dan bila kunci tadinya tidak
  ada, sesi dianggap Administrator sampai `LoginManager` (owner Activity Log `fail` dan `is_traceback_allowed` di
  `report_error`; `exc` tetap baris exception, DEV-1). Biaya: satu perintah Redis per request (NFR-2), hunk
  `karat-http/src/pipeline.rs` dan `karat-auth/src/login.rs`; sengaja meniru kebocoran traceback ke Guest. Padanan
  kunci Redis cukup setia: `ClientCache.get_value` upstream (`frappe/utils/redis_wrapper.py` 567-592) jatuh ke Redis
  bila cache lokal proses kosong, dan entri lokal dibatalkan lewat client tracking Redis, jadi "dingin" berarti kunci
  Redis tidak ada (diperiksa lanjutan ke-2; koreksi kalimat draft awal "padanan tidak sempurna"). Sisa beda hanya
  jendela pembatalan lokal. Skenario repo lalu lulus tanpa penanda; skenario khusus B2 di bawah tetap berguna sebagai
  uji tiruan.
- **Opsi B, fail-safe + DEV baru** (nomor dari ORCH; usulan **DEV-54**, karena DEV-47..DEV-53 sudah dialokasikan di
  [decisions.md](decisions.md) "Alokasi deviasi dan errata", DEV-47 = worker at-least-once S10). Karat tetap Guest sejak
  awal request (perilaku sekarang, tanpa kode). Teks baris usulan: "Request pertama sesudah cache Redis site
  dikosongkan (`clear_cache`, restart Redis, reset harness) tidak berjalan sebagai Administrator: login gagal tanpa
  `exception`/`exc`, owner/modified_by Activity Log kegagalan Guest. Upstream: `frappe/app.py:init_request` ->
  `frappe/__init__.py:init(is_request=True)` -> `setup_module_map` -> `get_installed_apps` -> `connect()`
  (`set_admin_as_user=True`)". Kandidat GHSA upstream (traceback ke klien tanpa login sesudah `clear_cache`, atribusi
  audit salah), draf oleh ORCH di luar repo seperti DEV-45/DEV-46. Dua bentuk penanda:
  - **B1, penanda di tempat** (ditolak): harness tidak punya pemaaf per kolom untuk `db_check` dan dbdiff (butir 6.2),
    jadi B1 harus memasang `deviation` di langkah 16 (asersi utama penguncian ikut dimaafkan) dan `db_diff: { mode:
    off, deviation }` untuk seluruh skenario. Itu melonggarkan skenario.
  - **B2, pemanasan + skenario khusus** (terbukti di OE, butir 6.3): (i) `login_lockout` mendapat langkah pertama
    `GET /api/method/ping` (Guest, `expect_same: [status, raw]`) dan sisanya tetap ketat, termasuk dbdiff dan
    `db_check` owner. Komentar kepala diperbarui: paragraf "Temuan penutupan S8" menunjuk skenario khusus. (ii) Skenario
    baru `scenarios/write/auth/login_fail_cold_cache.yaml` (`isolation: reset`, M5) menguji request pertama sesudah
    reset secara eksplisit: langkah 1 login gagal user tidak ada `cold-cache-a@example.com` dengan `deviation:
    DEV-54` dan `db_check` Activity Log `[subject, operation, status, user, owner, modified_by]`; langkah 2 login
    gagal `cold-cache-b@example.com` ketat (cache hangat); langkah 3-4 login/logout Administrator (mereset tracker IP);
    `db_diff: { mode: off, deviation: DEV-54 }` (satu-satunya tulisan skenario adalah dua baris Activity Log yang
    sudah diperiksa `db_check`). User tidak ada dipakai supaya tidak ada tracker user yang tertinggal. Teks persis
    yang diuji ada di "Teks B2 yang diuji di OE" di bawah. Butuh baris owners untuk berkas baru (ORCH) dan masuk
    daftar `reset` jendela gerbang.
- **Opsi C, urutan skenario**: sisipkan `GET /api/method/ping` sebelum langkah 1 supaya cache terisi. Sendirian ini
  menyembunyikan beda yang nyata (melonggarkan, dilarang); hanya sah bila digabung A atau B, yaitu B2.
- **Rekomendasi**: B2 (B dengan pemanasan dan skenario khusus). Alasan: meniru berarti sengaja membocorkan traceback
  ke klien Guest dan menambah satu perintah Redis per request, sedangkan B2 tanpa kode Karat, konsisten dengan K-M5-6,
  dan menjaga `login_lockout` tetap ketat (20/20 di OE). Penerapan sesudah keputusan: agen gerbang menulis baris DEV
  di `docs/deviations.md`; ORCH menambah baris owners untuk `login_fail_cold_cache.yaml`; S8 atau pemilik skenario
  berikutnya menerapkan (i) dan (ii) lalu menjalankan `--check`, self-check OE, dan OE vs Karat dengan prosedur butir
  4. Hasil yang diharapkan: `login_lockout` 20/20, `login_fail_cold_cache` 3 PASS + 1 DEV (langkah 1).

#### Teks B2 yang diuji di OE (lanjutan ke-2, 14 Des)

(i) Sisipan di `scenarios/write/auth/login_lockout.yaml`, tepat sesudah `steps:` (langkah lain tidak berubah):

```yaml
  - name: pemanasan cache app oracle sesudah reset (GET ping Guest; request pertama tanpa installed_app_modules)
    request:
      method: GET
      path: /api/method/ping
    expect_same: [status, raw]
```

(ii) `scenarios/write/auth/login_fail_cold_cache.yaml` (komentar kepala versi gladi; penerap mengganti "GLADI S8"
dan nomor DEV dengan keputusan final):

```yaml
# GLADI S8 (draft ADR 0008 opsi B2; bukan skenario resmi). Request pertama sesudah reset (cache Redis oracle dikosongkan
# FLUSHALL, tanpa `<db>|installed_app_modules`) berjalan sebagai Administrator di upstream sampai `LoginManager`:
# `frappe/app.py:init_request` -> `frappe/__init__.py:init(is_request=True)` -> `setup_module_map(include_all_apps=False)`
# -> `get_installed_apps` -> `connect()` dengan `set_admin_as_user=True` (`set_user("Administrator")`). Login gagal
# pertama memuat `exception` + `exc` traceback (`utils/response.py:report_error`, `is_traceback_allowed` ->
# `is_system_user()`), dan Activity Log `auth.py:LoginManager.fail` ber-owner/modified_by Administrator. Karat Guest
# sejak awal request (DEV-54 usulan). Langkah 2 (cache hangat) wajib sama persis. User tidak ada, jadi hanya tracker IP
# yang naik (2 kali); login Administrator langkah 3 mereset tracker IP.
name: write/auth/login_fail_cold_cache
milestone: M5
isolation: reset
db_diff: { mode: off, deviation: DEV-54 }
headers:
  Accept: application/json
steps:
  - name: login gagal pertama sesudah reset (cache app oracle dingin)
    request:
      method: POST
      path: /api/method/login
      json: { usr: cold-cache-a@example.com, pwd: "salah-cold-a" }
    expect_same: [status, raw, headers.set-cookie]
    deviation: DEV-54
    db_check:
      - table: tabActivity Log
        where: "user = 'cold-cache-a@example.com'"
        columns: [subject, operation, status, user, owner, modified_by]

  - name: login gagal kedua (cache app hangat) sama persis
    request:
      method: POST
      path: /api/method/login
      json: { usr: cold-cache-b@example.com, pwd: "salah-cold-b" }
    expect_same: [status, raw, headers.set-cookie]
    db_check:
      - table: tabActivity Log
        where: "user = 'cold-cache-b@example.com'"
        columns: [subject, operation, status, user, owner, modified_by]

  - name: login Administrator (tracker IP direset)
    request:
      method: POST
      path: /api/method/login
      json: { usr: Administrator, pwd: admin }
    expect_same: [status, raw]

  - name: logout Administrator
    request:
      method: POST
      path: /api/method/logout
    expect_same: [status, raw]
```

## 1. Antarmuka nyata

Semua signature [interfaces.md](interfaces.md) bagian 3 dan 6 milik S8 ada persis; tambahan di bawah hanya penambahan
(tidak ada signature kontrak yang berubah).

| Antarmuka | Path:fungsi | Catatan untuk pemakai |
| --- | --- | --- |
| `LoginAttemptTracker::{new(key: Option<&str>, max_failed, lock_interval_secs), for_user_and_ip(ctx, user) -> Vec<_>, is_user_allowed(&self, ctx), add_failure_attempt(&self, ctx), add_success_attempt(&self, ctx), state(&self, ctx) -> AttemptState, key(), max_failed(), lock_interval_secs()}` | `crates/karat-auth/src/tracker.rs` | `for_user_and_ip` = kontrak (tracker IP lalu user, keduanya melempar bila terkunci) |
| `get_login_attempt_tracker(ctx, key: Option<&str>, raise_locked_exception: bool) -> FrappeResult<LoginAttemptTracker>` | `crates/karat-auth/src/tracker.rs` | tambahan; `auth.py:get_login_attempt_tracker`, dipakai `login.rs:authenticate` (S17/S20 `twofactor`/`impersonate` bila perlu) |
| `delete_login_failed_cache(ctx: &Ctx, user) -> FrappeResult<()>` | `crates/karat-auth/src/tracker.rs` | tambahan; **S18**: `verify_password` dan `update_password` cabang `old_password` memanggilnya sesudah `user::check_password` benar (padanan `check_password(..., delete_tracker_cache=True)`; `user.rs:check_password` tidak diubah karena tanpa pemilik dan pemanggil M4-nya `delete_tracker_cache=False`) |
| `CacheBackend::{set_nx_ex, incrby, ttl, expire}`, `SiteCache::{raw_set_nx_ex, raw_incrby, raw_ttl, raw_expire, raw_get}` | `crates/karat-core/src/cache.rs`, `crates/karat-db/src/cache/backend.rs` | galat (termasuk Redis mati) diteruskan, tidak fail-open |
| `MethodSpec::{prepare_call(args, kwargs) -> PreparedCall, finish_call(PreparedCall) -> Args}`, `registry::PreparedCall` | `crates/karat-http/src/registry.rs` | `call_bind` = keduanya berturut-turut (perilaku lama sama) |
| `rate_limit::check(ctx, spec, rl: &RateLimit) -> FrappeResult<()>` (kontrak), `rate_limit::bind_checked(ctx, spec) -> FrappeResult<Args>`, `rate_limit::call_checked(ctx, spec, args: Vec<Json>, kwargs: &Map<String, Json>) -> FrappeResult<Args>`, `RATE_LIMIT_MESSAGE` | `crates/karat-http/src/rate_limit.rs` | `pipeline.rs:call_whitelisted` memakai `bind_checked`. **S18**: cukup `MethodSpec::new(...).rate_limit(RateLimit { .. })`: `reset_password` `limit: Limit::Dynamic(get_password_reset_limit), seconds: 3600`; `clear_session` `limit: Limit::Fixed(10), seconds: 3600, methods: Some(&["POST"])` (upstream `methods="POST"` string: `in` substring, setara untuk metode HTTP nyata); `set_first_password` `Fixed(5), 60`. `frappe.call` di dalam proses (`api::Dispatcher::call`) memakai `call_checked`, jadi fungsi ber-`@rate_limit` juga dihitung bila dipanggil lewat `search_widget` `query` atau `karat_http::call_method` selama request ada (job/CLI tanpa request tidak dihitung) |
| `RateLimiter::{from_conf(conf: &Json, now: OffsetDateTime) -> FrappeResult<Option<_>>, load(&mut self, &SiteCache), apply(&mut self), headers(&self, now) -> Vec<(HeaderName, HeaderValue)>, update(&self, &SiteCache, now), respond(&self) -> Option<Response>, rejected(), key()}` | `crates/karat-http/src/rate_limiter.rs` | kontrak `from_conf`/`apply`/`update`/`headers`; `load` (GET Redis di `__init__`) dan `respond` tambahan |
| `crypto::get_decrypted_password_strict(ctx, doctype, name: &Value, fieldname) -> FrappeResult<String>` | `crates/karat-auth/src/crypto.rs` | `raise_exception=True`; versi lama `get_decrypted_password` (`raise_exception=False`) tidak berubah perilakunya (query dan dekripsi dipindah ke helper bersama) |
| `karat_doc::password::{get_password(ctx, doc, fieldname, raise_exception) -> FrappeResult<Option<String>>, is_dummy_password(&str)}` | `crates/karat-doc/src/password.rs` | kontrak |
| `karat_auth::password::update_password(ctx, user, pwd, logout_all_sessions)` | `crates/karat-auth/src/password.rs` | kontrak; `clear_sessions(user, keep_current=true, force=true)` meng-commit per sesi (seperti upstream `delete_session`) |
| `DocFlags::ignore_save_passwords` ditegakkan | `crates/karat-doc/src/validate.rs:save_passwords_doc` | **S17**: `User.__setup__` (`DocController::init`, S7) mengisi `IgnoreSavePasswords::Fields(vec!["new_password".into()])`; baris child tidak pernah dilewati |
| `frappe.client.get_password` (method) | `crates/karat-desk/src/client.rs:get_password` | `only_for System Manager`, `rest::get_lazy_doc`, `get_password(.., true)` |
| `frappe.www.login.send_login_link` dengan `@rate_limit` | `crates/karat-auth/src/login.rs:send_login_link`, `get_login_with_email_link_ratelimit` | `email` kini `Param::required` |

## 2. Cara uji

- Unit (tanpa DB): `cargo test -p karat-auth --lib tracker login`, `cargo test -p karat-http --lib rate_limit
  rate_limiter pipeline::tests::before_request registry` (termasuk `rate_limit::tests::frappe_call_di_dalam_proses` dan
  `registry::tests::call_bind_kelebihan_posisional`, agen lanjutan ke-2), `cargo test -p karat-core --lib cache::tests`,
  `cargo test -p karat-doc --lib password`.
- Redis Karat nyata: `KARAT_TEST_REDIS=redis://127.0.0.1:6320 cargo test -p karat-auth --lib
  tracker::tests::redis_nyata_dua_site_berbagi_tracker` dan `-p karat-http --lib
  rate_limit::tests::redis_nyata_dua_ctx_berbagi_counter` (prefix `karat_test_tracker_<pid>`/`karat_test_rl_<pid>`,
  dihapus sesudahnya).
- DB pribadi (`KARAT_DB=karat_m5s08 KARAT_SITES_DIR=var/sites-karat_m5s08 scripts/karat-env.sh`):
  `KARAT_TEST_SITES=$PWD/var/sites-karat_m5s08 cargo test -p karat-doc --lib password` (get_password, InvalidToken,
  `ignore_save_passwords`) dan `-p karat-auth --lib password` (`update_password`); semuanya di-rollback.
- Dua proses (14 Des 2026, manual, binary salinan scratch): Karat A 127.0.0.1:19308 dan B 127.0.0.1:19408 atas DB
  `karat_m5s08` dan Redis Karat yang sama; 11 login gagal `user_perm2` berselang-seling A/B = 401 x 11, lalu login
  password benar di A = 500 dan di B = 500 (`SecurityException`), dan Administrator di B juga 500 karena tracker IP
  127.0.0.1 ikut 11 (perilaku upstream: IP terkunci menolak Administrator, auth.md 2.6). Kunci Redis
  `karat_m5s08|login_failed_count`/`_time` dihapus sesudahnya.
- Skenario: perintah self-check Karat vs Karat `KARAT_NO_BUILD=1 KARAT_DB_MAX_CONNECTIONS=4 DIFFTEST_PORT=19308
  DIFFTEST_DB=karat_m5s08 DIFFTEST_SITES_DIR=var/sites-karat_m5s08 DIFFTEST_RESTORE=karat
  DIFFTEST_PRISTINE_DB=karat_m5s08_pristine scripts/difftest.sh --self-check --self-check-target karat --only-exact
  write/auth/login_lockout --only-exact write/auth/send_login_link_rate`; oracle vs Karat tanpa pemulihan oracle
  untuk skenario shared: env yang sama tanpa `--self-check` dan `--only-exact read/auth/get_password`.
- Regresi M2-M4 (tracker mengubah alur login): oracle vs Karat (`DIFFTEST_RESTORE=karat`, Karat pribadi 19308,
  binary 07.25 WIB dengan tracker, `rate_limit`, Password field) `--only auth/ --only www/login`: 23 skenario shared
  lulus, 223 PASS, 0 FAIL; tiga skenario `reset` (`write/auth/login_lockout`, `write/auth/send_login_link_rate`,
  `write/www/login_footer_topbar`) ditolak runner di oracle hidup (`TIDAK-DIJALANKAN`, benar).
- HEAD `152308d` di worktree bersih (`target/wt-s08`, `CARGO_TARGET_DIR=target/s08-copy`): `cargo clippy --workspace
  --all-targets -- -D warnings` lulus; `cargo fmt --check` merah hanya karena
  `crates/karat-difftest/src/normalize.rs` (commit S6 `6165a78`, bukan berkas S8); `cargo test --workspace
  --no-fail-fast` 1.539 lulus, 3 gagal, 2 diabaikan: `karat-http/tests/router.rs:rate_limit_di_config_dijawab_d4`
  (uji lama yang menegaskan D-4 `conf.rate_limit`, diperbarui S8 di commit ini menjadi
  `rate_limit_di_config_tanpa_redis_500`, baris owners lewat ORCH), `karat-cli/tests/deps_registry.rs` (`serde_json`,
  `thiserror` dipakai `karat-zxcvbn` S6 belum di kolom "Dipakai di" `docs/deps.md`, bukan S8), dan
  `karat-cli/tests/oracle_methods.rs:registri_sama_dengan_karat_serve` (hunk S5 `lib.rs` karat-cli belum di HEAD saat
  itu, bukan S8). `cargo deny check` ok. `KARAT_STUB_GATE=M4 stub_registry` 13/13.

## 3. Skenario

| Skenario | Isolasi | Status |
| --- | --- | --- |
| `write/auth/login_lockout` (baru, `milestone: M5`, 18 langkah + dbdiff) | `reset` | `--check` lulus. Self-check Karat vs Karat (`DIFFTEST_RESTORE=karat`) lulus 19/19 termasuk dbdiff. Snapshot v4 tidak punya `user_lockout` (fixture v5 F6, G1): dengan pristine v4 murni semua login `user_lockout` menjadi "Invalid login credentials" (langkah 16 401 di kedua sisi, jalur kunci user tidak teruji); dengan `user_lockout` tiruan (salinan baris `user_limited` di `karat_m5s08_pristine`, hanya DB pribadi) langkah 16 = 500 `SecurityException`, body `{"exc_type":"SecurityException","_server_messages":"[...Your account has been locked and will resume after 60 seconds...]"}` tanpa `message`/`exc`/Set-Cookie, sama dengan bukti oracle auth.md 3.3. Self-check OE dan oracle vs Karat: jendela G1 sesudah snapshot v5 (butuh `user_lockout`). Penutupan 14 Des: gladi OE dengan `user_lockout` buatan logika seed v5 self-check 19/19, OE vs Karat 16/3 FAIL karena upstream menjalankan request pertama sesudah cache dikosongkan sebagai Administrator (bagian "Penutupan 14 Des" butir 2-4, draft ADR 0008) |
| `write/auth/send_login_link_rate` (baru, `milestone: M5`, 9 langkah + dbdiff) | `reset` | `--check` lulus; self-check Karat vs Karat lulus 10/10 termasuk dbdiff (5 x 500 `TypeError` tiruan oracle, H11). Penutupan 14 Des: dua langkah 429 membandingkan `headers.retry-after` (`tolerance` 5); self-check OE 3 run 10/10, OE vs Karat 2 run 10/10 (bagian "Penutupan 14 Des" butir 1). Oracle hidup vs Karat berpemulihan: jendela G1 |
| `read/auth/get_password` (baru, `milestone: M5`, 15 langkah) | `shared` (baca saja) | self-check oracle hidup lulus 15/15 (counter/seed tetap); oracle vs Karat (`DIFFTEST_RESTORE=karat`, Karat pribadi 19308) lulus 15/15, H5 0, 5xx 0. Langkah `kt5-badtoken` 404 di kedua sisi sampai snapshot v5; sesudah G1 harus 417 `InvalidToken` di kedua sisi (diuji juga di uji DB `karat-doc/src/password.rs`) |

Daftar `reset` untuk jendela gerbang: `write/auth/login_lockout` (sesudah snapshot v5), `write/auth/send_login_link_rate`.
Bila draft ADR 0008 opsi B2 diterapkan, daftar itu bertambah `write/auth/login_fail_cold_cache` (berkas baru, butir 6
bagian "Penutupan 14 Des").
Catatan untuk gerbang: langkah ke-12 `login_lockout` harus jatuh < 60 detik sesudah kegagalan pertama (16 request);
`Retry-After` dibandingkan di `send_login_link_rate` dengan `tolerance: { headers.retry-after: 5 }` sejak penutupan 14 Des.

## Registri

Baris milik S8 sudah disunting langsung (plan bagian 4):

- **S-AUTH-03** dihapus (`225712f`); tabel ADR 0003 "Registri yang bertahan melewati M4" diberi status "baris dihapus"
  (`ab5659d`).
- **S-AUTH-15** dipecah (`93ee19c`): sisa = cabang `login_with_email_link` hidup (`_send_login_link`, email) D-4 di
  request sesudah counter naik, "Dihapus di" M6 (`SPEC.md:370`, `:412`).
- **S-HTTP-13** dipecah: `rate_limit` keluar dari daftar key D-4; sisa `monitor`, `enable_frappe_logger`,
  `read_from_replica` (M7, pengecualian biaya bernama yang disetujui).

Untuk agen gerbang (baris multi-tahap, M5-D19 b / M5-D22 a): **S-HTTP-02** "keluar dari jalur ini" bertambah
`frappe.client.get_password` (`crates/karat-desk/src/client.rs`). `docs/deviations.md`: tidak ada DEV baru atau berubah
dari S8. `scripts/check-m4-docs.sh` (sudah merah sejak `7d23230`, temuan S1) juga akan melihat jumlah registri 66
baris (bukan 67) sesudah `225712f`.

## Notice

Tidak ada kode pihak ketiga yang diterjemahkan. Perilaku teramati yang ditiru (untuk inventaris ADR 0006 G1, pola baris
redis-py S1 "perilaku teramati"):

- Redis server (BSD-3-Clause sampai 7.2): pembulatan `TTL` `(ttl_ms + 500) / 1000` (`db.c:ttlGenericCommand`) dan teks
  galat `ERR value is not an integer or out of range`, `ERR invalid expire time in 'set' command` di
  `MemoryBackend` uji (`crates/karat-core/src/cache.rs`); usulan: cukup catatan di bagian Redis yang ada (glob
  `util.c:stringmatchlen` sudah ditiru sebelumnya) atau tidak perlu.
- CPython (sudah punya bagian notice sejak Gate 2): `round(int, -6)` setengah-ke-genap, `divmod` lantai, teks
  `str.join` `sequence item N: expected str instance` di `crates/karat-http/src/{rate_limit,rate_limiter}.rs`. Agen lanjutan ke-2 menambah teks `TypeError` binding CPython `ceval.c:too_many_positional` (`f() takes from A to N
  positional arguments but M were given`) di `crates/karat-http/src/registry.rs`; usulan sama (bagian CPython yang ada).

## Upstream map

| Upstream (v16.63.1) | Karat |
| --- | --- |
| `frappe/auth.py:LoginManager.authenticate` (268-301) | `crates/karat-auth/src/login.rs:authenticate` |
| `frappe/auth.py:get_login_attempt_tracker` (516-539), `LoginAttemptTracker` (542-638) | `crates/karat-auth/src/tracker.rs` |
| `frappe/utils/password.py:delete_login_failed_cache` (133-134) | `crates/karat-auth/src/tracker.rs:delete_login_failed_cache` |
| `frappe/utils/password.py:update_password` (137-177) | `crates/karat-auth/src/password.rs:update_password` |
| `frappe/utils/password.py:get_decrypted_password` (23-48, `raise_exception=True`), `decrypt` | `crates/karat-auth/src/crypto.rs:get_decrypted_password_strict` |
| `frappe/model/document.py:_save_passwords` (3475-3495, `flags.ignore_save_passwords`) | `crates/karat-doc/src/validate.rs:save_passwords_doc` |
| `frappe/model/document.py:get_password`, `is_dummy_password` (3497-3506) | `crates/karat-doc/src/password.rs` |
| `frappe/client.py:get_password` (356-364) | `crates/karat-desk/src/client.rs:get_password` |
| `frappe/rate_limiter.py:rate_limit` (104-191) | `crates/karat-http/src/rate_limit.rs`, `registry.rs:MethodSpec::{prepare_call, finish_call}` |
| `frappe/__init__.py:call` (1154-1161) dengan fungsi ber-`@rate_limit`; `frappe/utils/typing_validations.py:transform_parameter_types` (100-188, `co_varnames[:co_argcount]` wrapper) | `crates/karat-http/src/rate_limit.rs:call_checked`, `api/mod.rs:Dispatcher::call`, `registry.rs:MethodSpec::prepare_call` |
| CPython `ceval.c:initialize_locals`, `too_many_positional` (urutan dan teks `TypeError` binding) | `crates/karat-http/src/registry.rs:MethodSpec::finish_call`, `too_many_positional` |
| `frappe/rate_limiter.py:apply`, `update`, `respond`, `RateLimiter` (15-101) | `crates/karat-http/src/rate_limiter.rs`; titik panggil `pipeline.rs:before_request`, `respond`, `html_error_page`, `response.rs:process_response` |
| `frappe/www/login.py:send_login_link`, `get_login_with_email_link_ratelimit` (134-151) | `crates/karat-auth/src/login.rs` |
| redis-py `set(nx=True, ex=)`, `incrby`, `ttl`, `expire`, `get` (mentah) | `crates/karat-core/src/cache.rs:SiteCache::raw_*`, `crates/karat-db/src/cache/backend.rs` |

## Ukuran

`python3 -I scripts/report/loc.py stages 481c844..HEAD` (13 commit S8 sesudah `5265891`): produksi Rust +1.336/-106,
uji +1.306/-26 (agen lanjutan ke-2: produksi +99/-25, uji +149); rencana bagian 8: produksi 800-1.050, uji
900-1.100. Lebih besar karena `conf.rate_limit` (±250 baris dengan bentuk config salah dan header), split
`call_bind` beserta urutan binding CPython, dan helper strict `get_decrypted_password`.

## Lingkungan

- Pembersihan (14 Des 2026): DB `karat_m5s08` dan `karat_m5s08_pristine` di-DROP, user DB `karat_m5s08`@`'%'`
  di-DROP (`@'10.0.2.1'` tidak pernah dibuat), `flush_karat_redis karat_m5s08`, `var/sites-karat_m5s08` dan log
  `target/difftest/karat-serve-19308.log` dihapus, worktree `target/wt-s08` dan `target/s08-copy` (6,7 GB, di /home)
  dihapus, salinan binary dan log serve di scratch dihapus. Tidak ada proses S8 yang tersisa (proses `karat serve`
  19305/19307 yang terlihat milik S5/S7), tidak ada slot `res-lock.sh` atau OE yang dipegang.

- Port 19308 (Karat pribadi; proses kedua 19408 hanya untuk uji manual dua proses), DB `karat_m5s08` dan
  `karat_m5s08_pristine` (pristine dibangun harness reset). Redis Karat hanya prefix `karat_m5s08|` dan prefix uji
  `karat_test_tracker_<pid>`/`karat_test_rl_<pid>` (dihapus uji itu sendiri).
- **Insiden commit (perbaikan segera)**: patch `lib.rs` karat-doc di `1051386` dibuat dari `git diff` working tree
  yang juga memuat hunk S7 yang belum di-commit (`pub mod perm_log;`, berkasnya belum di HEAD), sehingga HEAD
  `1051386` tidak terkompilasi sampai `24f4dce` (sekitar satu menit; hanya baris itu dibuang dari HEAD, working tree
  S7 tidak disentuh). Sesudahnya patch file bersama diperiksa per baris sebelum commit.
- **Gerbang registri**: `KARAT_STUB_GATE=M4 stub_registry` merah di HEAD antara `225712f` dan `ab5659d` (aturan 7: ID
  S-AUTH-03 di tabel ADR 0003 tanpa tanda "baris dihapus"); `make check` tanpa env tidak menangkapnya.
- **OE**: tidak dijalankan. `scripts/oracle-sandbox.sh` v0 S2 sudah ada, tetapi `scripts/res-lock.sh mem` sepanjang
  tahap menunjukkan swap terpakai 8.080-8.170 MiB (ambang < 6.144 MiB), jadi slot OE akan ditolak (kode 3 sesudah 15
  menit); `RES_LOCK_WAIT` tidak diubah. Self-check OE skenario `reset` diserahkan ke jendela G1 (untuk
  `login_lockout` memang butuh snapshot v5).
- **Agen lanjutan ke-2 (14 Des 2026, 07.55-08.20 WIB)**: OE tetap tidak dijalankan. `scripts/res-lock.sh mem` 07.55
  swap terpakai 8.109 MiB, 08.12 8.190 MiB, 08.15 8.108 MiB (ambang < 6.144 MiB; MemAvailable 7,8-8,4 GiB); S2
  sendiri menunggu slot `S02-roundtrip` pada saat yang sama, dan `oracle-sandbox.sh serve` belum pernah dijalankan
  penuh oleh siapa pun. Swap terpakai tidak turun sendiri tanpa tindakan host (`swapoff`/`swapon`, di luar wewenang
  agen); `RES_LOCK_WAIT` tidak diubah. Karat pribadi 19308 + DB `karat_m5s08`/`karat_m5s08_pristine` dibuat ulang
  untuk regresi lalu dibersihkan: kedua DB dan user `karat_m5s08`@`'%'` di-DROP (`@'10.0.2.1'` tidak ada),
  `flush_karat_redis karat_m5s08` (18 kunci), `var/sites-karat_m5s08` dan `target/difftest/karat-serve-19308.log`
  dihapus; tidak ada proses, slot, atau kunci uji Redis `karat_test_*` yang tersisa. Oracle hidup hanya dibaca
  (kunci bersama, counter tetap). Run pertama `scripts/commit-own-test.sh` (sesudah baris owners baru) gagal di kasus 5
  karena balapan waktu di repo uji saat host sibuk (`git commit` biasa kalah CAS terhadap `commit-own.sh` ber-
  `COMMIT_OWN_TEST_DELAY`; tidak terkait perubahan), run kedua 267/0. **Tindakan manual**: direktori uji run pertama
  `/tmp/commit-own-test.jeM0Bg` tertinggal dan `rm -rf` ditolak izin.
- **Peringatan manifest di luar S8** (terlihat di `make check`, tidak menggagalkan): `unused dependency rpassword`
  (karat-cli) dan `unused dependency fancy-regex` (karat-desk), dependency yang disiapkan S1 untuk tahap berikutnya.
- Oracle hidup: hanya self-check dan oracle vs Karat `read/auth/get_password` (baca saja, kunci bersama; counter/seed
  tetap 51 entri) dan satu SELECT `tabSingles` System Settings (baca saja). Tidak ada dokumen `e2e-`/`research-m5-`
  yang dibuat di oracle; sesi Administrator skenario di-logout oleh skenario.
- Pristine pribadi sempat diberi `user_lockout` tiruan (salinan baris `user_limited`) untuk self-check jalur kunci user
  sebelum snapshot v5, lalu barisnya dihapus lagi; harness S2 sempat melaporkan pristine tidak cocok
  `fixtures/pristine-v4.sums` selama itu. DB pristine di-DROP di pembersihan.
