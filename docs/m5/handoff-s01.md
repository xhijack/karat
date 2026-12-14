# Serah terima M5 tahap S1 (gelombang 1): kontrak, kerangka lintas tahap, DEV-46, O2, dependency, review pembuka

S1 mengerjakan kontrak M5 dan pekerjaan fondasi gelombang 1 ([plan.md](plan.md) bagian 3.2 S1, M5-D1, M5-D4 O2,
M5-D20, M5-D22 e, K-M5-1..3): `docs/m5/decisions.md`, `docs/m5/interfaces.md`, kerangka lintas tahap (M5-D1),
DEV-46 (U5 K1), O2, dependency (U6), inventaris notice (K-GATE2-14), dan verifikasi review pembuka
([review-g0.md](review-g0.md)). Port 19301, DB `karat_m5s01`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff, anggota workspace `crates/karat-zxcvbn` (kosong, diisi S6) | selesai | `3835075` |
| Kerangka lintas tahap M5-D1 (`AfterCommit::Enqueue`, `Invalidate::{UserCache, DoctypeCache}`, `karat_core::jobs`, `Ctx::enqueue`, `JobSpec`, `MethodSpec::rate_limit`, `DocController::{init, perm_log_options, db_insert}`, `karat_doc::virtuals`, `DocFlags::ignore_save_passwords`). **S5, S7, S8 boleh mulai menyunting berkasnya** | selesai | `d71f456` |
| `docs/m5/decisions.md` (bagian 1, 2, 4.2, 6 plan; K-M5-1..3; Gate 2 yang berlaku; kontrak antar-tahap) | selesai | `8e362fd` |
| `docs/m5/interfaces.md` (M5-D1 a-g; [HEAD] kerangka dan DEV-46, [penyedia gel. 1] S2/S3/S5/S6/S7/S8, [teks gel. 2]) | selesai | `8e362fd` |
| DEV-46 `name_comparable` (delete, `delete_doc_json`, `__Auth`), uji DB, skenario. Kode, uji unit/DB, `docs/deviations.md`, skenario ditulis; **verifikasi skenario terhadap OE dan oracle vs Karat diserahkan ke G1** (S2/S3 belum commit apa pun sampai 06.40 WIB, dan swap host di atas ambang slot OE `res-lock.sh`; prosedur bagian 3). Penutupan 14 Des: self-check OE dan OE vs Karat kedua skenario lulus (bagian 3, "Diamati di OE") | selesai (penutupan 14 Des) | `7d23230` |
| Lanjutan ke-2 (06.21-06.45 WIB): review skeptis skenario DEV-46 terhadap aturan runner. Dua cacat yang akan membuat oracle vs Karat **FAIL** (bukan DEV) diperbaiki: (a) baris DEV-46 memuat penanda `` `error_shape` `` sehingga setiap langkah DEV-46 wajib `error_shape`, padahal runner tidak pernah memaafkan selisih `error_shape` (`crates/karat-difftest/src/runner.rs`, `hard_fail`; status termasuk di dalamnya) dan langkah `client.delete`/"bersihkan" berbeda status menurut desain (oracle 200/404, Karat 404/202); (b) `non_str_name` membuat dua dokumen bernilai 0 sekaligus, sehingga oracle hanya mencatat Deleted Document untuk dokumen pertama sedangkan Karat mencatat keduanya saat "bersihkan" (dbdiff skenario tidak akan pernah sama). Penanda dihapus dari baris DEV-46, langkah DEV-46 membandingkan `status`/`body` (atau `status`), dokumen `y-` dibuang, dan langkah `delete_items` (respons identik) kini tegas tanpa deviasi dengan langkah baca ber-deviasi sesudahnya. `--check` lulus; self-check Karat vs Karat lulus 22/22 termasuk dbdiff | selesai | (commit ini) |
| O2 profil dev kripto (opt-level 3: sha2, hmac, pbkdf2, digest, block-buffer, crypto-common, hybrid-array, cpufeatures, typenum; opt-level 2: karat-auth), uji hash pbkdf2 (`password::tests::pbkdf2_vektor_passlib`, `hash_default_seperti_passlib`) hijau; login debug ±300 ms -> ±65-100 ms (bagian 2) | selesai | `d188806` |
| Dependency: `rpassword` 7.5 (karat-cli), `fancy-regex` 0.21 (karat-desk), `flate2` untuk karat-cli; `docs/deps.md` baris baru dan bagian "Biner eksternal" (`mariadb-dump`/`mysqldump`, `mariadb`/`mysql`, `tar`, `gpg`); `deny.toml` tidak berubah (lisensi baru sudah di allowlist, `cargo deny check` ok); `deps_registry` hijau | selesai | `3042431` |
| Inventaris notice pihak ketiga (bagian "Notice", 20 butir dengan usulan per butir; penerapan G1) | selesai | `6123535` |
| Verifikasi review pembuka (`review-g0.md` bagian 2 "Temuan mentah" lensa A/B dan bagian 3 "Verifikasi"): R0A-1 CONFIRMED dan diperbaiki (`7d23230`); R0A-2, R0A-5, R0B-1..7 CONFIRMED (dirutekan); R0A-3, R0A-4 PLAUSIBLE (OE: S7, S14); B12, B14 unchecked -> G1 | selesai | `7a79a99` |
| `make check` hijau (1.428 lulus, 0 gagal, 2 diabaikan), `cargo deny check` ok, `KARAT_STUB_GATE=M4 stub_registry` 13/13, `karat-difftest --check` lulus | selesai | (commit ini) |
| Pembersihan: proses Karat dihentikan, DROP DATABASE `karat_m5s01` dan `karat_m5s01_pristine`, DROP USER `karat_m5s01`@`'%'` dan `@'10.0.2.1'` (IF EXISTS), `flush_karat_redis karat_m5s01` (7 kunci), `rm -rf var/sites-karat_m5s01`, log `target/difftest/karat-serve-19301.log`, salinan binary di scratch. Tanpa OE, tanpa slot `res-lock.sh`, tanpa dokumen atau sesi di oracle hidup | selesai | (commit ini) |
| Penutupan 14 Des (workflow `wf_af18f0f5-f41`, mulai 09.47 WIB): butir (1) self-check OE dan OE vs Karat kedua skenario DEV-46, butir (2) verifikasi tulis R0A-3/R0A-4 di OE. Rincian di bagian "Penutupan 14 Des". **Syarat selesai S1 (plan bagian 3.2) terpenuhi** | selesai (09.47-10.10 WIB) | `f186790`, `bc7b3d8`, `04c9c09`, (commit ini) |

## Penutupan 14 Des

Agen penutupan S1 (workflow `wf_af18f0f5-f41`, mulai 14 Des 09.47 WIB) menutup syarat selesai S1 yang tertahan semafor
swap (plan bagian 3.2 S1: "kedua skenario lulus terhadap OE ... dan oracle vs Karat pribadi"), tanpa memperluas
lingkup. OE memakai `scripts/oracle-sandbox.sh` HEAD ≥ `bcab93c` dengan prosedur `handoff-s02.md` bagian "Prosedur OE
terbukti"; env tahap `SANDBOX_STAGE=s01 SANDBOX_DB=karat_m5s01_oe SANDBOX_HTTP_PORT=19701 SANDBOX_REDIS_PORT=19801
SANDBOX_SOCKETIO_PORT=19901`, Karat pribadi 127.0.0.1:19301 DB `karat_m5s01`, pristine `karat_m5s01_pristine`.
Pemeriksaan pertama `scripts/res-lock.sh status` 09.48 WIB: `MemAvailable` 8.207 MiB, laju swap-in 0 halaman/detik,
swap terpakai 7.754 MiB (informasi): memenuhi; `df -h /` sisa 11G.

| Butir penutupan | Status | Commit |
| --- | --- | --- |
| (1) Self-check OE `write/delete/non_str_name` dan `write/bulk/delete_items_bool_name`, lalu OE vs Karat pribadi (tabel harapan bagian 3). Biner HEAD `f186790` disalin ke scratch (`cargo build` tanpa perubahan). OE `serve` pertama 72 detik, pristine `karat_m5s01_pristine` 27 detik, DB Karat pribadi `karat-env.sh` 38 detik. Run self-check pertama tanpa `worker` GAGAL di setup kedua skenario (`oracle_jobs_idle: antrean job oracle belum idle saat batas waktu habis (1 job)`; job antrean `default` dari hapus fase pertama), jadi cacat lingkungan, bukan skenario: OE untuk skenario hapus butuh `oracle-sandbox.sh worker`. Sesudah `worker`: **self-check OE lulus 2/2, 22 PASS, 0 FAIL, 0 DEV** termasuk dbdiff kedua skenario (run `1797216926`, 15,1 detik, reset 4 kali 2,2 detik). **OE vs Karat pribadi lulus 2/2, 14 PASS, 0 FAIL, 8 DEV** (run `1797216962`, 47,6 detik; diulang run kedua dengan hasil sama), dbdiff skenario PASS, log D-4 Karat 0 baris, 5xx 0. Setiap status yang diamati sama dengan tabel harapan bagian 3, jadi skenario dan baris DEV-46 tidak diubah. Rincian di bagian 3 | selesai | (commit ini) |
| (2) Verifikasi tulis review pembuka di OE (10.01-10.05 WIB; skrip scratch `verif-r0a34.sh oe\|karat <tag>`, DB OE dipulihkan `reset-db` sebelum setiap run ulang). Hasilnya: **R0A-3 CONFIRMED**. Administrator `get_open_count User name: 1` menjumlah ToDo semua User bernilai 1 (`count` 2, padahal nama str masing-masing 1); `user_perm` (User Permission KT Simple hanya `1-a-…`) mendapat 200 untuk `name: 1`/`true`, sedangkan nama str `1-b-…` 403. Sudah diperbaiki S7 `0ec7594`: Karat 404. Skenario tulis ber-DEV diusulkan untuk S14 atau G1-fix (keputusan ORCH). **R0A-4 CONFIRMED, severity dinaikkan ke major**. `user_perm` lewat `remove name: 1` dan `remove_multiple "[true]"`/`"[1]"` membatalkan ToDo `1-b-…` yang tidak boleh dibacanya (dengan Notification Log ke penerima), dan `remove` dengan `assign_to` yang tidak ada membocorkan penerima. `close` (`name: str`) 417; Karat 501, pemilik S14. **B12** (unchecked yang dibawa ke G1) diprobe di OE dan kini checked: `/me` sama di kedua sisi; `/update-password` dan `/third_party_apps` di Karat 501 (S-WWW-12, rute S18/R0B-6); tidak ada temuan baru. Catatan baru untuk draf GHSA: nama hash v16 (`_get_timestamp_prefix`) cocok dengan `name = <awalan digit>`. `review-g0.md` bagian 3 diperbarui, termasuk rute R0A-2, R0A-5, R0B-1..3 dari K-M5-6..8 | selesai | `04c9c09` |
| Cek akhir penutupan (10.07-10.08 WIB, HEAD `04c9c09`): `make check` hijau (1.567 lulus, 0 gagal, 2 diabaikan; 28,7 detik); `cargo deny check` ok (advisories, bans, licenses, sources); `KARAT_STUB_GATE=M4 stub_registry` 13/13; `karat-difftest --check` lulus. Working tree saat cek memuat perubahan belum di-commit milik tahap lain di `crates/karat-desk/src/misc/notifications.rs` (tidak disentuh S1). Penutupan S1 hanya mengubah `docs/m5/handoff-s01.md` dan `docs/m5/review-g0.md`; tidak ada kode, skenario, baris stub, atau baris DEV yang berubah | selesai | (commit ini) |
| Pembersihan penutupan: heartbeat latar dihentikan; `karat serve` :19301 dihentikan; `oracle-sandbox.sh down --drop` (container `karat-m5-s01-oe-*` 0 tersisa, DB `karat_m5s01_oe` dan user-nya dihapus, `target/oe/s01` dihapus, slot `oe` dilepas); DROP DATABASE `karat_m5s01` dan `karat_m5s01_pristine`; DROP USER IF EXISTS `karat_m5s01` dan `karat_m5s01_oe` (`@'%'`, `@'10.0.2.1'`), dicek kosong di `mysql.user`; `flush_karat_redis karat_m5s01` (15 kunci); `rm -rf var/sites-karat_m5s01`; port 19301/19701/19801/19901 bebas. Sesi Administrator OE dan Karat pribadi ikut hilang bersama DB-nya (skrip verifikasi juga logout). Oracle hidup tidak disentuh sama sekali: tanpa kunci bersama, tanpa query. Penghapusan scratch ditolak izin (bagian "Lingkungan") | selesai (sebagian ditolak izin) | (commit ini) |

## 1. Antarmuka nyata

Kerangka lintas tahap (M5-D1; tanpa perubahan perilaku: tidak ada pemanggil baru di jalur produksi):

| Antarmuka | Path | Penyedia badan |
| --- | --- | --- |
| `QueueName {Short, Default, Long}` (`as_str`, `parse`, `default_timeout`), `JobId(String)`, `EnqueueRequest` (+ `new`), `JobEnvelope` (serde), `JobInfo`, trait `JobQueue { enqueue(ctx, req) -> FrappeResult<Option<JobId>>, push(site, env) -> FrappeResult<()> }`, `queue_missing(method)` | `crates/karat-core/src/jobs.rs` | S5 (badan), S10 (Redis) |
| `Ctx::enqueue(EnqueueRequest) -> FrappeResult<Option<JobId>>` (meneruskan ke `Arc<dyn JobQueue>` di `ctx.ext`; tanpa antrean: galat komposisi `queue_missing`), `Ctx::job() -> Option<&JobInfo>` | `crates/karat-core/src/ctx.rs` | S5 |
| `AfterCommit::Enqueue(JobEnvelope)` (`AfterCommit::Job` tetap callback in-process DEV-29) | `crates/karat-core/src/after_commit.rs` | S5 |
| `Invalidate::UserCache(Option<String>)`, `Invalidate::DoctypeCache(Option<String>)` (`None` = semua) | `crates/karat-core/src/after_commit.rs` | S7 |
| Lengan runner: `Enqueue` -> `after_commit_jobs::push_after_commit(ctx, env)` (juga di flush per commit); `UserCache`/`DoctypeCache` -> `after_commit_cache::{clear_user_cache, clear_doctype_cache}(ctx, Option<&str>)` | `crates/karat-http/src/after_commit.rs`, `after_commit_jobs.rs` (S5), `after_commit_cache.rs` (S7) | S5, S7 |
| `JobHandler`, `JobSpec::new(method, handler)`, `Registry::job(JobSpec)`, `Registry::get_job(&str) -> Option<&Arc<JobSpec>>`, `RegistryError::DuplicateJob` | `crates/karat-http/src/registry.rs` | S5 |
| `RateLimit { key, limit: Limit::{Fixed(u64), Dynamic(RateLimitFn)}, seconds, methods, ip_based, user_based, endpoint }` (+ `Default` = nilai bawaan dekorator), `MethodSpec::rate_limit: Option<RateLimit>` (bawaan `None`) dan builder `MethodSpec::rate_limit(rl)` | `crates/karat-http/src/registry.rs` | S8 |
| `DocController::init(&self, &mut DocState)` (bawaan kosong), `perm_log_options(&self, &DocState, Event) -> Option<PermLogOptions>` (bawaan `None`), `db_insert(&self, ctx, st, ignore_if_duplicate)` (bawaan `db::db_insert_opts`), `PermLogOptions { for_doctype, for_document, fields }` | `crates/karat-doc/src/controller.rs` | S7 |
| `VirtualChildFn`, `VirtualFieldFn`, `VirtualRegistry { builtin, child, field, get_child, get_field }` | `crates/karat-doc/src/virtuals.rs` | S7, S11 |
| `DocFlags::ignore_save_passwords: IgnoreSavePasswords {No, All, Fields(Vec<String>)}` (bawaan `No`, belum dibaca) | `crates/karat-doc/src/flags.rs` | S8 |

Beda kecil dari teks plan: `JobQueue` bawaan tanpa antrean terpasang adalah galat komposisi bertipe
(`FrappeError::internal`, seperti `RegistryError::MissingSessionLayer`), bukan D-4, karena tidak ada perilaku upstream
yang di-stub (upstream juga tidak fail-open bila antrean tidak terjangkau) dan tidak ada pemanggil produksi sebelum S5
memasang antrean bawaan. `RequestHead::none()` tidak dibuat S1 karena `crates/karat-core/src/request.rs` milik hunk S5.

## 2. Cara uji

- DEV-46 unit: `cargo test -p karat-doc --lib naming` (`name_comparable_dev46`, `auth_name_dev46`).
- DEV-46 DB: `KARAT_TEST_SITES=$PWD/var/sites-karat_m5s01 cargo test -p karat-doc --test delete_db`
  (`dev46_nama_bukan_str`; bukti "tanpa query": baris `1-dev46-a` dikunci koneksi lain dan `delete_doc(Int(1))` tetap
  `DoesNotExistError`, bukan `LOCKED_MESSAGE`). Dibuktikan gagal tanpa pagar: dengan pagar dimatikan sementara, uji
  gagal di kasus pertama (`QueryTimeoutError`, bukan `DoesNotExistError`) tanpa menghapus apa pun.
- O2 (M5-D4): `scratchpad/m5-S1/bin/login-time.sh <binary> <label>` (karat serve debug di 127.0.0.1:19301, DB
  `karat_m5s01`, 8 login Administrator `POST /api/method/login`, logout per sesi). 14 Des 2026 06.05 WIB, host
  bersama (swap ±6,8/8 GB, informatif): sebelum O2 0,404/0,329/0,326/0,288/0,292/0,291/0,321/0,303 detik (median
  ±0,31); sesudah O2 0,168 (pertama, pemanasan)/0,070/0,062/0,066/0,082/0,080/0,101/0,073 detik (median ±0,077).
  Sasaran plan ≤ 70 ms dari 292 ms tercapai di batas bawah; angka otoritatif diukur G1 (W7) di host tanpa beban
  agen tahap. Build ulang `karat-cli` sesudah perubahan profil: 45 detik.
- Kerangka: `cargo test -p karat-core --lib` (`jobs::tests`, `after_commit::tests::enqueue_dan_invalidasi_cache_m5`),
  `cargo test -p karat-http --lib registry::tests::kerangka_job_dan_rate_limit`, `cargo test -p karat-doc --lib
  virtuals`.

## 3. Skenario

| Skenario | Isolasi | Status |
| --- | --- | --- |
| `write/delete/non_str_name` (baru, `milestone: M5`, 13 langkah) | `reset` | `--check` lulus; self-check Karat vs Karat (`DIFFTEST_RESTORE=karat`, reset dengan pristine `karat_m5s01_pristine`) **lulus** 14/14 termasuk dbdiff (06.40 WIB, sesudah perbaikan lanjutan ke-2); penutupan 14 Des: **self-check OE lulus 14/14** dan **OE vs Karat lulus (8 PASS, 6 DEV, 0 FAIL)** termasuk dbdiff. Jendela gerbang: daftar reset |
| `write/bulk/delete_items_bool_name` (langkah 5 baca dan langkah 7 "bersihkan" `deviation: DEV-46`; langkah 4 kembali tegas tanpa deviasi seperti M4, tanpa `db_check`) | `reset` | `--check` lulus; self-check Karat vs Karat **lulus** 8/8 termasuk dbdiff; penutupan 14 Des: **self-check OE lulus 8/8** dan **OE vs Karat lulus (6 PASS, 2 DEV, 0 FAIL)** termasuk dbdiff |

Perintah self-check Karat vs Karat (14 Des 2026 06.40 WIB, 5,9 detik untuk dua skenario, ditambah ±60 detik pemulihan
DB pribadi dan pembangunan pristine):
`KARAT_NO_BUILD=1 KARAT_DB_MAX_CONNECTIONS=4 DIFFTEST_PORT=19301 DIFFTEST_DB=karat_m5s01
DIFFTEST_SITES_DIR=var/sites-karat_m5s01 DIFFTEST_RESTORE=karat DIFFTEST_PRISTINE_DB=karat_m5s01_pristine
scripts/difftest.sh --self-check --self-check-target karat --only-exact write/delete/non_str_name --only-exact
write/bulk/delete_items_bool_name`.

**Sisi oracle** (semula untuk G1; dikerjakan penutupan S1 14 Des di OE, lihat paragraf "Diamati di OE" sesudah tabel):
`--self-check` kedua skenario di OE (semua langkah wajib identik antar-dua-fase oracle, termasuk langkah ber-deviasi),
lalu oracle vs Karat dengan pemulihan. Harapan per langkah oracle vs Karat (semula diturunkan dari aturan runner;
**sejak 14 Des diamati di OE dan sama persis**; `crates/karat-difftest/src/runner.rs`: `deviation` memaafkan selisih
langkah kecuali `error_shape`):

| Skenario#langkah | Oracle | Karat | Harapan |
| --- | --- | --- | --- |
| `non_str_name#3` `client.delete` `name: 0` | 200 `{}`, `x-` terhapus, Deleted Document `x-` | 404 `DoesNotExistError`, tanpa hapus | DEV (status, body, `db_check`) |
| `non_str_name#4` "bersihkan x" | 404 | 202, Deleted Document `x-` | DEV (status); `db_check` sama |
| `non_str_name#6` `delete_items "[false]"` | 200 `{}` (menghapus `z-`) | 200 `{}` | PASS (tegas, tanpa deviasi) |
| `non_str_name#7` GET `z-` | 404 | 200 | DEV (status, `db_check`) |
| `non_str_name#8` "bersihkan z" | 404 | 202 | DEV (status) |
| `non_str_name#9` `client.delete` `name: 1.0` | 200 `{}`, `1-` terhapus | 404 | DEV (status, body, `db_check`) |
| `non_str_name#10` "bersihkan 1" | 404 | 202 | DEV (status); `db_check` sama |
| `non_str_name#12-13` KT AutoInc nama int | 200 / 404 | 200 / 404 | PASS |
| `delete_items_bool_name#4` `[true]` | 200 `{}` (menghapus `1-`) | 200 `{}` | PASS (tegas) |
| `delete_items_bool_name#5` GET `1-` | 404 | 200 | DEV (status, `db_check`) |
| `delete_items_bool_name#6` `[[true]]` | 200 `{}` | 200 `{}` | PASS |
| `delete_items_bool_name#7` "bersihkan 1-" | 404 | 202 | DEV (status); `db_check` sama |
| `dbdiff (isi DB)` kedua skenario | | | PASS (satu dokumen skenario per nilai numerik, jadi Deleted Document dan Comment `Deleted` sama di kedua sisi) |

Pemeriksaan source (lanjutan ke-2, tanpa menulis ke oracle) menguatkan bahwa oracle **tidak** menolak `name: 0` lebih
awal di jalur Administrator: `frappe/client.py:delete` -> `client.py:delete_doc` -> `model/delete_doc.py:delete_doc`
(`isinstance(name, int)` -> `names = [0]`) -> `database/database.py:exists` -> `get_values` (`filters is not None`) ->
`database/query.py:Engine.apply_filters` (`isinstance(filters, FilterValue)` -> `{"name": convert_to_value(0)}`,
`database/utils.py:convert_to_value` mengubah `bool` ke `int`) -> `WHERE name = 0`; `model/document.py:load_from_db`
jalur cepat `isinstance(self.name, str | int)` -> `SELECT * ... WHERE name = %s` tanpa ORDER BY (dokumen pertama
menurut PK). `desk/reportview.py:delete_items`/`delete_bulk` tidak menyaring item falsy. `tabKT V4 Misc` oracle hidup
kosong (`select count(*)` = 0, baca saja di bawah `oracle_lock_shared`), dan seed v5 S4 tidak mengisinya. Bila OE
tetap menunjukkan perilaku lain, langkah ber-`deviation` tetap benar (Karat selalu `DoesNotExistError`/tanpa hapus),
tetapi tabel harapan dan komentar langkah perlu disesuaikan, tanpa melonggarkan perbandingan.

**Diamati di OE (penutupan 14 Des 2026, 09.52-09.59 WIB).** OE `karat-oracle:v16.63.1` (snapshot v4) di 127.0.0.1:19701,
DB `karat_m5s01_oe`, dengan `oracle-sandbox.sh worker`; Karat pribadi 127.0.0.1:19301 DB `karat_m5s01`; biner HEAD
`f186790` di scratch. Perintah (env `oe.env` dari `serve` sudah di-`eval`):

```text
DIFFTEST_RESET=all DIFFTEST_PRISTINE_DB=karat_m5s01_pristine \
  DIFFTEST_ADMIN_DB=mysql://root:karat-oracle@127.0.0.1:3320 DIFFTEST_KARAT_SITES=var/sites-karat_m5s01 \
  <scratch>/bin/karat-difftest --self-check --only-exact write/delete/non_str_name \
  --only-exact write/bulk/delete_items_bool_name
# OE vs Karat: tanpa --self-check, tambah DIFFTEST_KARAT_URL=http://127.0.0.1:19301
#   DIFFTEST_KARAT_DB=mysql://root:karat-oracle@127.0.0.1:3320/karat_m5s01 DIFFTEST_KARAT_LOG=<log karat serve>
```

- Self-check OE: 2 lulus, 22 PASS, 0 FAIL (run `1797216926`). Status oracle di kedua fase: `non_str_name` 200, 200,
  **200**, **404**, 200, 200, **404**, **404**, **200**, **404**, 200, 200, 404; `delete_items_bool_name` 200, 200, 200,
  200, **404**, 200, **404**. Jadi oracle memang menghapus `x-` lewat `name: 0`, `z-` lewat `"[false]"`, `1-` lewat
  `name: 1.0` (KT V4 Misc), dan `1-` lewat `"[true]"` (KT Simple, token `user_limited`).
- OE vs Karat: 2 lulus, 14 PASS, 8 DEV, 0 FAIL (run `1797216962`, diulang dengan hasil sama). DEV tepat di langkah yang
  tabel sebut DEV (`non_str_name#3,4,7,8,9,10`; `delete_items_bool_name#5,7`), selisih `db_check` hanya di langkah
  `#3,7,9` dan `#5` (oracle: dokumen terhapus dan Deleted Document; Karat: dokumen masih ada), langkah "bersihkan"
  menyamakan DB, dan dbdiff skenario PASS di kedua skenario.
- Syarat run: OE wajib menyalakan `scripts/oracle-sandbox.sh worker`. Tanpa worker, hapus di fase pertama meninggalkan
  satu job antrean `default`, dan reset berikutnya gagal `oracle_jobs_idle` (run pertama penutupan, kedua skenario
  GAGAL di setup tanpa langkah yang dijalankan).

## Registri

Tidak ada baris `docs/stubs.md` yang berubah di S1 (kerangka tanpa D-4 baru; `queue_missing` adalah galat komposisi,
bukan stub perilaku upstream). Baris `docs/deviations.md`: DEV-46 baru (`7d23230`); lanjutan ke-2 mengubah kalimat
respons dan skenario di baris itu (penanda `` `error_shape` `` dibuang, lihat Progres). Tidak ada baris multi-tahap
(M5-D19 b) untuk agen gerbang.

**Untuk ORCH/G1: `scripts/check-m4-docs.sh` gagal sejak `7d23230`** (dijalankan tahap `rust` `scripts/ci.sh`;
M5-D3: `check-m4-docs.sh --final` tetap jalan di M5; `make check` tidak menjalankannya, jadi tidak terlihat di
tahap). Mode final memperlakukan selisih angka registri sebagai galat: `report.md 'Angka registri': dev = 43,
hitungan mesin 44`, `devmax = 45, hitungan mesin 46`, dan `CLAUDE.md Status: tidak menyebut DEV-1..46`. Penyebab:
pemeriksa membandingkan angka laporan M4 yang sudah final dengan `docs/deviations.md`/`docs/stubs.md` saat ini,
sehingga setiap baris DEV atau stub baru M5 (DEV-46 di S1, DEV-47..50 dan perubahan stub tahap berikutnya)
menggagalkannya. Berkas itu tidak punya pemilik di `docs/m5/owners.tsv` dan perbaikannya menyangkut desain gerbang,
jadi S1 tidak mengubahnya. Usulan: sesudah laporan M4 punya bagian "## 14. Keputusan Gate 2", butir 3 pemeriksa
membaca registri pada commit stempel M4 (`git show 9f123c9:docs/deviations.md`, `docs/stubs.md`, ADR 0003) alih-alih
working tree, sehingga laporan M4 dan butir M4 `CLAUDE.md` (`DEV-1..45`) tetap sah; angka M5 diperiksa
`check-m5-docs.sh` (S24). Pemilik yang cocok: S3 (tahap `rust` `ci.sh`) atau ORCH.

## Notice

Inventaris K-GATE2-14 (ADR 0006 opsi B diperluas): pustaka yang perilakunya ditiru, atau datanya dipakai, tetapi belum
punya bagian di `THIRD_PARTY_NOTICES.md` (yang sudah ada: Frappe, allowlist html5lib/bleach-allowlist, BeautifulSoup4,
CPython, pypdf/PDFsharp, Werkzeug). Disusun dari grep `crates/**/*.rs` (14 Des 2026, HEAD `d188806`) dan pin
`reference/frappe/pyproject.toml`. **Lisensi di kolom ketiga menurut metadata paket yang umum diketahui dan wajib
diverifikasi G1 dari `*.dist-info/licenses` di container sandbox image oracle** (bukan container oracle hidup, M5-D21),
bersama versi terpasang. Penerapan oleh G1 dalam satu commit `-s G1` (M5-D22 a); S26 memeriksa.

| Pustaka (pin upstream) | Jejak di Karat | Lisensi (verifikasi G1) | Jenis | Usulan |
| --- | --- | --- | --- | --- |
| gunicorn (fork frappe `54b59ca`, basis 23.0.0) | `karat-http/src/gunicorn.rs` (halaman error `util.py:write_error`, `Worker.handle_error`), batas header/`form.rs`, `tasks.rs` | MIT | perilaku + teks halaman error | Bagian baru (teks HTML error ditiru verbatim) |
| nginx 1.26.3 (konfigurasi `frappe.conf` oracle) | `karat-http/src/nginx.rs`, `static_files.rs`, `files.rs`, `site.rs` (halaman 404/301/403 nginx, `try_files`, rewrite) | BSD-2-Clause | perilaku + teks halaman error | Bagian baru (halaman error nginx ditiru verbatim) |
| MarkupSafe ~3.0.3 | `karat-http/src/werkzeug.rs` (`markupsafe.escape`), `karat-desk/src/www/env.rs` (`escape`, `Markup`) | BSD-3-Clause | terjemahan dekat fungsi kecil | Bagian baru |
| PyPika (fork frappe `7ef6e40`) | `karat-db/src/qb.rs`, `karat-db/src/query/{engine.rs,labels.rs}` (render SQL, kutip, literal) | Apache-2.0 | perilaku keluaran SQL | Bagian baru; Apache-2.0 butir 4 (sertakan teks lisensi; NOTICE bila paket punya) |
| RQ ==2.6.1 | jobs M5 (S10: registry started/finished/failed, `AbandonedJobError`, id job), `karat-difftest/src/oracle_jobs.rs` | BSD-2-Clause | perilaku (S10) | Ditambahkan saat S10 mem-port (handoff S10 bagian "Notice"); S1 tidak menambah sekarang |
| PyMySQL ==1.1.2 | `karat-desk/src/search/pyfn.rs` (`converters.escape_string`), `karat-doc/src/delete.rs` (`escape_bool` DEV-46), `listview.rs` | MIT | terjemahan dekat fungsi kecil | Bagian baru |
| mysqlclient ==2.2.7 | `karat-db/src/lib.rs` (render literal, `max_allowed_packet`), `karat-doc/src/{load,child,db}.rs`; M5-D10 b escape `frappe.db.escape` | GPL-2.0 (perlu konfirmasi) | **hanya perilaku teramati** | **Jangan** menerjemahkan kode C `MySQLdb`/`_mysql`; rujuk aturan escape MariaDB yang terdokumentasi dan `frappe/database/mariadb/mysqlclient.py` (MIT). Tanpa notice (tidak ada kode yang diturunkan); dicatat agar S12 (escape DDL) tidak mengutip kode mysqlclient (CLAUDE.md: tanpa salinan kode GPL) |
| passlib ~1.7.4 | `karat-auth/src/password.rs` (format `$pbkdf2-sha256$`, base64 "ab64", `needs_update`) | BSD-3-Clause | terjemahan dekat format | Bagian baru |
| pydantic ~2.12.5 (pydantic-core) | `karat-http/src/registry.rs` (mode lax `transform_parameter_types`, pesan validasi), `karat-desk/src/{handler,client,client_write}.rs` | MIT | perilaku + teks pesan | Bagian baru |
| orjson ~3.11.5 | `karat-core/src/json*`, `karat-doc/src/serialize.rs`, `karat-http/src/response.rs` (bentuk float, batas kedalaman 1024, `OPT_*`) | Apache-2.0 OR MIT | perilaku keluaran | Bagian baru (pilih MIT) |
| Babel ~2.18.0 + data CLDR `en` | `karat-doc/src/format.rs` (`babel/dates.py` pola, `format_date`/`format_time`), `karat-desk/src/search/translate.rs` | BSD-3-Clause; data CLDR: Unicode-3.0 | terjemahan dekat + data | Bagian baru Babel dan bagian data Unicode CLDR (pola `en` yang disalin) |
| Jinja2 ~3.1.6 | `karat-desk/src/www/env.rs`, `karat-desk/src/misc/desk_page.rs` (filter/`escape` di atas minijinja) | BSD-3-Clause | perilaku filter | Bagian baru (minijinja sendiri crate Apache-2.0, cukup lewat `docs/deps.md`) |
| Pillow ~13.0.0 | `karat-doc/src/file/{image,ops,store}.rs` (EXIF, thumbnail, optimize; DEV-35) | MIT-CMU (HPND) | perilaku teramati | Bagian baru singkat (perilaku ukuran/orientasi ditiru, byte berbeda DEV-35) |
| filetype ~1.2.0 | `karat-doc/src/file/content.rs` (`filetype.guess`, tabel signature) | MIT | terjemahan dekat tabel | Bagian baru |
| redis-py ~7.1.0 | `karat-db/src/cache/backend.rs` (perilaku sambung ulang, `can_read`, timeout) | MIT | perilaku teramati | Bagian baru singkat atau tidak perlu (keputusan G1); tidak ada kode yang diterjemahkan |
| cryptography ~50.0.0 (Fernet) | `karat-auth/src/crypto.rs` (format token Fernet) | Apache-2.0 OR BSD-3-Clause | spesifikasi publik Fernet | Opsional; usul catat di bagian ringkas "spesifikasi" tanpa teks lisensi |
| moment-timezone (lewat `frappe/utils/momentjs.py`) | `karat-desk/data/momentjs.json` (dibangkitkan `gen_momentjs.py`) | MIT (data IANA tz domain publik) | data | Paragraf data (pola M3 `entities.tsv`) |
| sql-metadata ~3.0.1 | `karat-desk/data/sql_metadata_keywords.tsv`, `karat-desk/src/reportview.rs` | MIT | data + perilaku | Paragraf data + bagian lisensi |
| CPython 3.14.8 (tambahan) | `email.utils.getaddresses`/`email._parseaddr` (`karat-doc/src/validators.rs`), `zipfile` (`karat-doc/src/file/zip.rs`), `textwrap.dedent`/`html.escape` (`karat-http/src/gunicorn.rs`), `unicodedata` (`karat-core/src/pystr.rs`), repr float (`karat-doc/src/pyval.rs`), `str.format` (`karat-doc/src/{lifecycle,validate}.rs`) | PSF-2.0 (bagian sudah ada) | perilaku | Perluas daftar modul di bagian CPython |
| Sudah direncanakan tahap M5 | zxcvbn-python 4.5.0 dan zxcvbn Dropbox (S6), croniter 6.0.0 (S11), markdown2 2.5.x (S19), pytz `common_timezones` (S15 data), python-dateutil 2.9.0 dan sqlparse 0.6.x (S23), RQ (S10) | MIT; dateutil Apache-2.0/BSD-3; sqlparse BSD-3 | port | Lewat bagian "Notice" handoff tahap masing-masing (plan bagian 3.2) |

Tidak perlu notice terpisah (dependency crate, lisensinya lewat `cargo deny`/`docs/deps.md`): socket.io/engine.io
(socketioxide), nh3/ammonia, minijinja. Bila G1 memutuskan perluasan opsi B tidak mencakup pustaka berbasis "perilaku
teramati" saja (redis-py, cryptography, Pillow), keputusan itu dicatat di decisions.md bagian "Perubahan keputusan".

## Upstream map

Untuk digabung agen gerbang ke `docs/upstream-map.md` (M5-D22 b):

- Baris "Hapus dokumen dan link balik": tambahkan "M5 S1 (DEV-46): `model/delete_doc.py::delete_doc` nama bukan str
  pada DocType ber-`name` teks diperlakukan sebagai tidak ada sebelum `frappe.db.exists`
  (`karat-doc::naming::name_comparable`); `utils/password.py::remove_encrypted_password` mengikat teks
  (`naming::auth_name`, dipakai `validate.rs:save_passwords_doc`); `client.py::delete` (`name: str | int`) dan
  `desk/reportview.py::delete_items`/`delete_bulk` tertutup lewat `delete_doc`".
- Baris "Job dan scheduler" (`utils/background_jobs.py`): tambahkan "M5 S1 kerangka `karat_core::jobs`
  (`EnqueueRequest` = argumen `enqueue`, `JobEnvelope` = `queue_args`, `JobInfo` = `frappe.local.job`, `JobId` =
  `create_job_id`), `AfterCommit::Enqueue` = `enqueue_after_commit`, `karat_http::registry::JobSpec`; badan S5/S10".
- Baris baru atau perluasan "Auth dan session": "`rate_limiter.py::rate_limit` -> kerangka
  `karat_http::registry::RateLimit` dan `MethodSpec::rate_limit` (M5 S1; penegakan S8)".
- Baris "Siklus hidup dokumen dan controller": tambahkan "M5 S1 kerangka `DocController::init` (`__setup__` dari
  `Document.init_from_dict`/`load_from_db`), `perm_log_options`
  (`core/doctype/permission_log/permission_log.py::make_perm_log`/`get_permission_log_options`), `db_insert`
  (`Document.db_insert`), `karat_doc::virtuals` (child/field virtual `User.active_sessions`,
  `Scheduled Job Type.next_execution`), `DocFlags::ignore_save_passwords` (`Document._save_passwords`); badan S7/S8".

## Lingkungan

- Penutupan 14 Des 2026 (09.47-10.10 WIB): `res-lock.sh` memenuhi sepanjang tahap (`MemAvailable` ±8,2 GiB, laju
  swap-in 0 halaman/detik, swap terpakai ±7,75 GiB sebagai informasi), dan slot `oe` langsung didapat. `df -h /` sisa
  11G di awal dan akhir. Agen penutupan lain bekerja bersamaan; OE S7 memegang slot `oe` lain sejak 10.02 WIB.
  **Penghapusan scratch ditolak izin sesi** (`rm -rf` di `/tmp/claude-1001/s/655688306844/scratchpad/m5-s01`). Yang
  tertinggal dan perlu dihapus manual oleh user/ORCH: `bin/karat` dan `bin/karat-difftest` (salinan biner ±169 MB di
  disk root), `cj-oe.txt`, `cj-oe-r0a.txt`, `cj-karat-r0a.txt` (cookie sesi yang sudah mati karena DB OE dan
  `karat_m5s01` di-drop), serta log, pesan commit, dan skrip `verif-r0a34.sh`/`probe-b12.sh` tanpa rahasia. Sesuai
  aturan, tidak dicari jalan lain.

- Lanjutan ke-2 (14 Des 2026 06.21-06.45 WIB): S2/S3 belum punya commit, handoff, atau scratch apa pun saat
  pemeriksaan terakhir (06.40 WIB), dan swap terpakai 7.959-7.994 MiB dari 8.191 MiB, di atas ambang 6 GiB
  `res-lock.sh` (`status`: "TIDAK memenuhi"); slot OE akan ditolak walau skrip OE sudah ada. Karena itu verifikasi
  OE dan oracle vs Karat diserahkan ke G1, sesuai tugas S1. Penyiapan ulang DB pribadi `karat_m5s01` 28 detik,
  pristine `karat_m5s01_pristine` dibangun ulang oleh `difftest.sh`. Oracle hidup hanya dibaca (satu `select
  count(*)` atas `tabKT V4 Misc`, `tabDeleted Document`, `tabKT Simple`, di bawah `oracle_lock_shared`); tanpa sesi,
  tanpa dokumen. Binary yang dipakai `target/debug/karat` 06.04 WIB (memuat DEV-46; tanpa build ulang). Pembersihan
  sama dengan butir Progres terakhir.
- Akhir tahap (14 Des 2026 ±06.25 WIB): `df -h /` sisa 11G; **swap terpakai 7.999 MiB dari 8.191 MiB** (di atas ambang
  6 GiB `res-lock.sh`; proses S1 sudah tidak ada). ORCH perlu memantau sebelum agen berikutnya memakai OE/Playwright.
- Tidak ada penghapusan yang ditolak izin. Scratch S1 (`m5-S1/`) hanya berisi skrip kecil, log, dan berkas pesan commit.
- Ukuran: produksi Rust ±610 baris (kerangka lintas tahap ±530 termasuk dok komentar, DEV-46 ±75; plan bagian 8
  memperkirakan S1 150-300 baris untuk DEV-46, `name_comparable`, dan O2 tanpa menghitung kerangka), uji Rust ±410
  baris (plan 200-300), dua skenario YAML. O2 dan dependency di `Cargo.toml` (tidak dihitung).

- Sesudah commit dependency (14 Des 2026 06.08 WIB): `cargo build --workspace --all-targets` 2 menit 22 detik
  (`CARGO_BUILD_JOBS=4`); `du -sh target` = 23G; `df -h /` sisa 11G dari 103G (90% terpakai). cargo 1.100 memberi
  peringatan manifest `unused dependency` untuk `rpassword` (karat-cli) dan `fancy-regex` (karat-desk) sampai S21/S22
  dan S23 memakainya (pola M4 `image`/`zip`/`md-5`); tidak memengaruhi `clippy -D warnings`.

- 14 Des 2026 05:34 WIB, awal tahap: `df -h /` 11 GB tersedia; swap terpakai 6.868 MiB dari 8.191 MiB (di atas
  ambang 6 GiB `scripts/res-lock.sh`, jadi slot OE/Playwright akan ditahan untuk semua agen sampai swap turun).
