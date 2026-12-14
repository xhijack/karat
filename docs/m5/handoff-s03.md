# Serah terima M5 tahap S3 (gelombang 1): harness II (runner, CI, helper E2E)

S3 mengerjakan rincian tahap S3 di [plan.md](plan.md) bagian 3.2: pagar oracle hidup dan target OE di runner (M5-D18
h butir 1-3), field skenario `ddl` dan validasi `--check` (M5-D5 c, H-C3), hook `SchemaDiffer` untuk S2, O3 (probe
antrean oracle persisten dan memo idle), hook `KaratJobsProbe` (`jobs_karat.rs`, diisi S10), O7, O8 (kerangka), W7,
mode laporan `@M5` di `run-tagged.sh` (M5-D3), helper E2E, `scripts/report/ci-stats.py`, dan baris acceptance di
`history.tsv`. Port 19303, DB `karat_m5s03` (M5-D6).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `b9855ae` |
| Baris owners.tsv S3 untuk hunk `property.rs` (literal `Scenario`) | selesai (ORCH atas permintaan S3) | `3276594` |
| Commit pertama: `ddl`, `--check`, `SchemaDiffer`, pagar runner, target OE, `requireRestoredRun()` token jendela | selesai | `9df4dc3` |
| `SchemaDiffer` tersambung ke `schema::SchemaDump::diff` (S2 `334411a`); langkah `dbdiff (skema)` dan dbdiff isi `ddl: true` dengan "sebelum" tabel ber-DDL dari pristine (`DdlSnapshot`); pagar memakai `fsrestore::is_live_oracle_db` | selesai; uji DB nyata `DdlSnapshot` di `339b258`; skenario `ddl: true` S2 (`write/harness/ddl_*`) lulus `--check` | `65abf3f` |
| O3: `JobsProbe::Persistent` (bawaan) + memo `jobs_idle_valid`, hook `KaratJobsProbe` (`jobs_karat.rs`, `tokio::join!`), `jobs_wait_*` di ringkasan TSV | selesai (pembatalan patch `lib.rs` `b61bf3b`) | `9fea43a` |
| O7, O8, W7: `prepare_pair` tanpa FORCE, `run_pair` 1 depan + N latar, ringkasan TSV self-check, `DIFFTEST_TIMING_OUT`, baris `history.tsv` (`prepare:e2e-karat`, `difftest:restore-*`, `difftest:jobs-wait`), `oracle_dirty_clear` di `finalize_oracle`, mode OE `difftest.sh` | selesai | `2dd3232` |
| Mode laporan `@M5` (`run-tagged.sh`) dan `ci-e2e-report-test.sh` | selesai | `2dd3232` |
| Helper E2E (`secondBrowser`, `eventually`, `waitListLoaded`, `allowSocketIo404`, `dbQuery`), reporter JSON (`E2E_JSON_REPORT`), `E2E_KARAT_DB` diekspor e2e-karat.sh | selesai | `6ce20b9` |
| `scripts/report/ci-stats.py` (+ `--self-test`), `scripts/ci-acceptance-map.tsv`, baris `acceptance:<n>` dan `total` di `history.tsv` | selesai | `6ce20b9`, `4f28589` |
| W7 sisi karat-difftest: `=> LULUS (2,3 dtk)`, kunci TSV `reset_count`, `reset_seconds`, `end_pause_seconds`, `full_dbdiff_seconds`, `property_seconds`, baris `difftest:rincian` | selesai | `8adbd9f` |
| Permintaan S2: `compare_report` W4 (`difftest:myisam laporan`, `DdlSnapshot` mengikuti `MyisamMode`), `info_drift` dicetak, `finalize_oracle` `reset-db --verify-only` + manifest, `KARAT_RESTORE_LOG` -> `restore:cadangan`; uji DB `DdlSnapshot` | selesai | `339b258`, uji Redis OE `ed6c834` |
| `docs/difftest.md`: `ddl` di format skenario, bagian "Target OE dan pagar oracle hidup di runner", "Langkah berisiko dan `ddl`", "Helper E2E dan mode laporan `@M5`" | selesai | `e689f1a` |
| Pengukuran `jobs_wait_seconds`/`prepare:e2e-karat` | sebagian: DB pribadi dan oracle hidup (baca/e2e- hash); OE tertahan swap (bagian 4) | `e689f1a` |
| Pembersihan (DB, user DB, `var/sites-karat_m5s03`, Redis prefix, worktree, biner scratch) | selesai, lihat "Lingkungan" | `f998b2c` |
| Penutupan (1): pagar cakupan oracle hidup `write/`, `desk/`, `auth/` tanpa token jendela di runner (`main.rs:live_scope_fence`, `--fence-check`) dan `scripts/difftest.sh`; uji unit + `tests/live_fence.rs` (oracle tiruan); baris owners.tsv lewat ORCH `ab9feb8` | selesai | `6db279f` |
| Penutupan (2): toleransi angka per langkah `tolerance: { headers.retry-after: 5 }` (M5-D18 h; `scenario.rs:Step::tolerance`, `validate_tolerance`, `runner.rs:align_within_tolerance`); uji unit dan uji runner server tiruan; `docs/difftest.md` "Format skenario"; cara pakai untuk S8 di bagian "Penutupan 14 Des" butir 2 | selesai | `85a25e3` |
| Penutupan (3): penjaga counter Playwright `e2e/tests/global-setup.ts` diselaraskan dengan M5-D21 (rumus seed `guard.rs:read_seed_digests` dengan kolom meta, `ROW_PROBES` lengkap, sidik skema `tabKT*`); baris owners.tsv lewat ORCH `ab9feb8`; tsc strict lulus, run singkat terhadap oracle hidup 32/32 ringkasan seed sama dengan `karat-difftest counters` | selesai | `df73278` |
| Penutupan (4): pengukuran `jobs_wait_seconds` lewat OE (prosedur S2 `871f8b7`, slot `oe`, DB `karat_m5s03_oe`): `settle_job` 3 run 1,2/0,8/0,8 dtk; self-check OE `--only write/` 191 skenario 237,8 dtk, 79 tunggu 83,8 dtk, 69 memo; OE dibongkar `down --drop` | selesai (informatif; otoritatif G1) | (commit ini) |

## Penutupan 14 Des (K-M5-8, K-M5-14)

Agen penutupan S3 (workflow `wf_af18f0f5-f41`), port 19303, DB `karat_m5s03`. Lingkup: butir K-M5-8 milik S3 tanpa
memperluas tahap.

1. **Pagar cakupan oracle hidup** (K-M5-8, K-M5-14, M5-D21). `main.rs:live_scope_fence(selected, live,
   inside_window)`: sisi oracle = oracle hidup (bukan OE, bukan Karat vs Karat) dan tanpa token jendela valid
   (`fsrestore::inside_oracle_window`) -> run yang memilih skenario di bawah `write/`, `desk/`, `auth/` (termasuk tanpa
   `--only`) gagal exit 2 sebelum `oracle_lock()` dan sebelum request apa pun; galat diawali `TIDAK-DIJALANKAN: pagar
   oracle hidup (M5-D21, K-M5-8)`, menyebut jumlah dan contoh nama, `scripts/difftest.sh --self-check --only read/`,
   `--only-exact www/<nama>` (karena `--only www/` ikut memilih `write/www/*`), OE/Karat vs Karat, dan token jendela.
   `read/`/`www/` boleh; skenario reset/ddl di dalamnya dicetak di awal run dan tetap `TIDAK-DIJALANKAN` (gagal, tanpa
   request) lewat jalur lama `reset_setup`/`Runner::reset_side`. Property-only dan `--property-password` tidak
   menjalankan skenario terpilih (tidak dipagari). Flag tersembunyi `--fence-check`: menilai pilihan yang sama lalu
   keluar 0/2 tanpa kunci dan request; `scripts/difftest.sh` memanggilnya tepat sesudah build (sebelum `oracle_lock_shared`,
   `restore_*`, penjaga counter, dan `start_karat`). Bukti: `cargo test -p karat-difftest --bin karat-difftest
   pagar_cakupan` dan `cargo test -p karat-difftest --test live_fence` (biner terhadap listener TCP tiruan: tanpa token
   0 koneksi untuk run penuh, `--only-exact write/x`, dan `--fence-check`; `--only read/` dan token jendela valid
   mengirim request; token palsu tetap ditolak); `KARAT_NO_BUILD=1 scripts/difftest.sh --self-check --only-exact
   write/harness/settle_job` -> exit 2 tanpa menyentuh oracle hidup (14 Des 09.28 WIB), `--self-check --milestone M4`
   -> exit 2 (265 skenario dipagari). `ci.sh full` tidak terkena: `oracle_window_begin` mengekspor
   `KARAT_ORACLE_WINDOW` ke semua tahap.
2. **Normalisasi `Retry-After` bertoleransi** (M5-D18 h). Field langkah baru `tolerance: { <path>: <n> }`
   (`scenario.rs:Step::tolerance`, `MAX_NUM_TOLERANCE` = 60). Sesudah normalisasi, sebelum `expect_same`,
   `runner.rs:align_within_tolerance` menyamakan daun angka sisi B dengan sisi A bila jenisnya sama (angka JSON, atau
   string `-?\d+(\.\d+)?`) dan selisihnya `<= n`; array per elemen. `--check` (`validate_tolerance`) menolak path di
   luar `expect_same`, `[*]`/`$keys`/`$len`, akar `raw`/`shell`/`status`, dan `n` di luar 1..=60. Uji:
   `runner::tests::retry_after_dengan_toleransi` (server tiruan 429: 3600 vs 3599/3595 sama, 3594/60/`3599s`/`3.6e3`
   berbeda, tanpa toleransi 3599 gagal, self-check, header hanya di satu sisi gagal), `toleransi_angka_per_daun`,
   `scenario::tests::tolerance_angka_divalidasi`.
   **Cara pakai untuk S8 penutupan** (`scenarios/write/auth/send_login_link_rate.yaml`, langkah 429): tambahkan
   `headers.retry-after` ke `expect_same` dan `tolerance: { headers.retry-after: 5 }`, mis.

   ```yaml
     - name: tanpa email 6 ditolak RateLimitExceededError 429
       request:
         method: POST
         path: /api/method/frappe.www.login.send_login_link
         json: {}
       expect_same: [status, body, headers.retry-after]
       tolerance: { headers.retry-after: 5 }
   ```

   Lima detik cukup untuk jeda antar-request satu langkah; komentar skenario "normalisasi bertoleransi milik S3" bisa
   diganti rujukan field ini (docs/difftest.md "Format skenario", paragraf "Toleransi angka").
   S8 penutupan sudah memakainya (`e85efbc`: `send_login_link_rate` membandingkan `Retry-After` 429 bertoleransi, lulus
   OE).
3. **Penjaga counter Playwright** (M5-D21, laporan S2 isu terbuka). `e2e/tests/global-setup.ts` (pemilik S3 sejak
   `ab9feb8`): ringkasan seed kini memakai rumus `guard.rs:read_seed_digests` (`name`, `modified`, lalu
   `IFNULL(<kolom>, '')` untuk `_liked_by`, `_comments`, `_user_tags`, `_assign` yang ada di tabel, urutan
   `SEED_META_COLUMNS`; tabel hilang `tabel tidak ada`), baris jejak = `guard.rs:ROW_PROBES` (Dashboard Settings,
   Notification Settings `user_nosettings`, `last_synced_on` Dashboard Chart, User Permission, dan M5-D21: Custom Field,
   Property Setter, User, Role, Has Role, Custom DocPerm), ditambah sidik skema `tabKT*` (kolom dan index dari
   information_schema, crc; nilainya bukan sidik FNV Rust, cukup untuk sebelum/sesudah). Nilai informatif M5-D21 tidak
   direkam (Playwright menggagalkan setiap perubahan). Bukti 14 Des 09.40 WIB:
   - tsc strict (`typescript@5.9.3` dan `@types/node@22` dipasang di scratch, bukan di repo; `tsc --noEmit -p
     e2e/tsconfig.json --typeRoots <scratch>/node_modules/@types`) kode 0 untuk 17 berkas `e2e/tests/`, termasuk
     global-setup.ts; `npx playwright test --list` 19 test di 16 berkas; uji murni lewat `node` (type stripping):
     `seedCrcColumns`, `diffCounters`, `guardEnabled`, 32 tabel/350 dokumen seed.
   - Run singkat terhadap oracle hidup di bawah `res-lock.sh run playwright` dan `oracle_lock_shared` (baca saja,
     `node` mengimpor `globalSetup` lalu teardown): 59 nilai direkam, "tidak ada counter yang bergeser", 4,1 detik.
     Pada saat yang sama `karat-difftest counters` (Rust): 32 dari 32 ringkasan seed identik dengan nilai TS, 10 baris
     jejak identik, `tabSeries` `''` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7 (counter M5-D21 tidak bergeser).
4. **`jobs_wait_seconds` lewat OE** (S2 membuktikan OE di `871f8b7`). 14 Des 09.41-09.50 WIB: `serve` (impor
   snapshot v4 ke `karat_m5s03_oe`, 41 detik, slot `oe` 2/2), `worker` (satu `bench worker short,default,long`), tanpa
   `socketio`; biner `karat-difftest` HEAD `df73278` disalin ke scratch (M5-D24); probe antrean OE = `JobsProbe::Redis`
   (`EVAL_RO` TCP ke 127.0.0.1:19803). Hasil (informatif, host bersama; otoritatif G1):
   - `--self-check --only-exact write/harness/settle_job` tiga kali: LULUS 3/3, `jobs_wait_seconds` 1,2 / 0,8 / 0,8
     dtk (1 tunggu, 0 memo). Pembanding oracle hidup (bagian 4, probe persisten): 0,9 dtk; probe lama 1,1 dtk.
   - `--self-check --only write/` (191 skenario, tanpa `DIFFTEST_RESET`): 237,8 dtk, `jobs_wait_count` 79,
     `jobs_wait_seconds` 83,8, `jobs_memo_hits` 69, `jobs_fallback_reads` 0. 145 LULUS, 46 GAGAL: 40
     `TIDAK-DIJALANKAN` (skenario `isolation: reset` tanpa DB pristine, sesuai rancangan), 4 karena socket.io OE
     sengaja tidak dinyalakan (langkah realtime `handshake: status 404`, beserta tangkapan turunannya: `bulk/submit_cancel`,
     `file/upload_admin`, `harness/realtime_poll`, `linked/cancel_all_hash`), 2 `db_check` batas settle 5 detik habis
     karena antrean OE belum idle (`harness/settle_job` 21 job tertunda, `lifecycle/review_uas_cast` 1 job). Registri
     Redis OE sesudah run: `rq:finished:<bench>:default` 380 job, `:short` 2, jadi satu worker OE memproses ±1,6 job per
     detik dan tunggu antrean didominasi throughput worker, bukan biaya probe (probe TCP tidak tercatat sebagai
     pembacaan persisten/probe lama).
   - Catatan untuk G1: self-check OE suite `write/` penuh butuh `scripts/oracle-sandbox.sh socketio` dan
     `DIFFTEST_RESET=all` + DB pristine tahap (prosedur S2 langkah 3); antrean tertunda 21 job di `settle_job` sesudah
     ±60 skenario menunjukkan satu worker OE bisa tertinggal pada run panjang (pertimbangkan worker kedua untuk run OE
     panjang; keputusan G1/S10, bukan perubahan S3).

## 1. Antarmuka nyata

### 1.1 Skema skenario dan `--check` (`crates/karat-difftest/src/scenario.rs`)

- `Scenario::ddl: bool` (YAML `ddl: true`, bawaan `false`). Literal `Scenario` di luar berkas ini wajib mengisinya
  (`property.rs:session_scenario` sudah; **S6**: literal `Scenario` di `property_password.rs` juga).
- `pub fn step_risks(step: &Step) -> Vec<Risk>`; `pub struct Risk { pub ddl: bool, pub what: String }`. Pemeriksaan
  statis request (path dan argumen, `${var}` tidak diisi):
  - DDL: tulis Custom Field atau DocType (semua bentuk tulis), Property Setter dengan properti kolom (`fieldtype`,
    `length`, `precision`, `default`, `unique`, `search_index`, `not_nullable`) atau properti tak terbaca, method
    dokumen `save_customization`/`reset_to_defaults`/`trim_table` (`run_doc_method`, v2 `.../method/<m>`, v1
    `run_method`), `custom_field.rename_fieldname` (POST).
  - Hanya `reset` (M5-D5 c): tulis User, Role, Has Role, User Permission, Custom DocPerm, DocPerm, Scheduled Job
    Type, System/Website Settings, Tag, Customize Form, Session Default Settings, Property Setter properti lain;
    `permission_manager.{add,update,remove,reset}`, `activate_scheduler`, `execute_event`, `skip_next_execution`,
    `clear_error_logs`, `mark_all_as_read`, `notification_log.mark_as_read`, `set_seen_value`, `user.clear_session`,
    `switch_theme`, `update_password`/`change_password`/`reset_password`/`bulk_add_roles`/`bulk_remove_roles` (POST saja,
    `methods=["POST"]` upstream), `set_session_default_values`, `add_tag`/`add_tags` dengan Tag selain seed `kt*`,
    `as`/login `user_nosettings`/`user_lockout`.
  - Bentuk tulis yang dikenali: `/api/resource/<DT>[/<n>]` dan `/api/v2/document/<DT>[...]` selain GET/HEAD/OPTIONS,
    `frappe.client.{insert,insert_many,save,set_value,delete,rename_doc,submit,cancel,bulk_update}`,
    `frappe.desk.form.save.{savedocs,cancel}`, `frappe.desk.reportview.delete_items`, `run_doc_method`.
- Aturan `--check` (`validate_risks`): `ddl: true` wajib `isolation: reset` (semua milestone); langkah DDL wajib
  `ddl: true`; langkah berisiko di `shared` ditolak untuk milestone >= `RISK_FROM_MILESTONE` (M5). Skenario sebelum M5
  dicatat `pub fn risk_legacy(&[Loaded]) -> Vec<String>` (saat ini 0) dan baris `--check` "langkah berisiko ...".
  Pemeriksaan login lockout/rate limit tidak statis (penjaga runtime M5-D21 tetap).

### 1.2 Runner (`crates/karat-difftest/src/runner.rs`)

- `ResetSide::live_oracle: bool`; `pub fn live_oracle_fence(side: &ResetSide, inside_window: bool) -> Result<(),
  String>`: reset DB, `FLUSHALL`, dan pemulihan berkas sisi oracle hidup (atau sisi apa pun yang memakai
  `CacheFlush::OracleCompose`/`FilesReset::Oracle`) hanya di dalam jendela; galat diawali `TIDAK-DIJALANKAN`.
  Dipanggil di `Runner::reset_side` sebelum menunggu job, reset, dan flush. `Options::inside_window: fn() -> bool`
  (bawaan `fsrestore::inside_oracle_window`).
- Target OE: `CacheFlush::OeRedis(addr)` (semua kunci selain `rq:*`), `JobsProbe::Redis(addr)` (`EVAL_RO`),
  `FilesReset::Local { site_dir, tar }`.
- `pub trait SchemaDiffer: Send + Sync { fn delta<'a>(&'a self, admin: &'a MySqlConnectOptions, pristine: &'a str,
  target: &'a str) -> BoxFuture<'a, Result<SchemaReport, String>>; }`, `pub struct SchemaReport { lines: Vec<String>,
  tables: BTreeSet<String> }`, bawaan `SchemaDumpDiff` (`schema::SchemaDump::load` pristine dan DB sisi lewat koneksi
  admin reset, `diff`, A = pristine), `NoSchemaDiff` (uji; galat), `Options::schema`, `pub const SCHEMA_STEP =
  "dbdiff (skema)"`, `pub type BoxFuture`.
- Skenario `ddl: true` + `isolation: reset`: sesudah langkah (sebelum logout teardown, sesudah antrean job oracle
  idle) runner membaca selisih skema per sisi terhadap pristine dan menambah langkah `dbdiff (skema)` (lulus bila
  baris kedua sisi sama; self-check: kedua fase membaca DB sisi A). dbdiff isi memakai `DdlSnapshot` (pola
  `dbdiff::Snapshot`: checksum, sequence dan tabel non-InnoDB dibaca saat `begin`, sisanya snapshot konsisten), kecuali
  tabel yang skemanya berubah: "sebelum" dibaca dari DB pristine (snapshot atas tabel ber-DDL gagal ERROR 1412).
- `live_oracle_fence` juga memakai `fsrestore::is_live_oracle_db` (S2): DB tanpa awalan `karat_` = oracle hidup.
- W4 (S2): `DdlSnapshot` memakai `dbdiff::MyisamMode::from_env()` seperti `dbdiff::Snapshot` (tabel non-InnoDB ke
  `Delta::report` dalam mode laporan); `Runner::dbdiff_report` memanggil `dbdiff::compare_report` sesudah `compare`,
  barisnya (`myisam laporan: …`) ditambahkan ke langkah `dbdiff (isi DB)` tanpa mengubah status;
  `HarnessStats::{myisam_report_scenarios, myisam_report_lines}` -> kunci TSV dan baris log `difftest:myisam laporan`.

### 1.3 `main.rs` dan `oracle_jobs.rs`

- `DIFFTEST_ORACLE_KIND` (`main.rs:oracle_kind`): kosong/`live` = oracle hidup; `oe` wajib `DIFFTEST_ORACLE_DB`
  dengan DB `karat_m5<s|g|r>NN_oe`, `DIFFTEST_ORACLE_REDIS=127.0.0.1:198NN`, `DIFFTEST_ORACLE_FILES=<direktori site OE>`
  (berisi `site_config.json`, `public/files`, `private/files`), dan `DIFFTEST_ORACLE_URL` di port `197NN`. Ditolak: DB
  oracle hidup, `DIFFTEST_ORACLE_COMPOSE=karat-oracle`, Redis di luar 19800-19899, port 8020, variabel OE tanpa
  `kind=oe`. Kind `oe`: tanpa kunci oracle bersama, tanpa penjaga counter/seed, tanpa `counter_refuse`, `fs_check`
  dan pemulihan berkas lokal di `DIFFTEST_ORACLE_FILES`, `encryption_key` dari `site_config.json` OE, reset diizinkan
  dengan `DIFFTEST_RESET=all`.
- Oracle hidup: `reset_setup` menolak sisi oracle di luar jendela (pesan skenario `TIDAK-DIJALANKAN: isolation:
  reset di oracle: oracle hidup di luar jendela oracle ...`).
- `oracle_jobs::{oe_redis_addr, pending_jobs_tcp, flush_oe_cache, JOBS_LUA, OE_REDIS_PORTS}`;
  `flush_oracle_cache` menolak di luar jendela (`TIDAK-DIJALANKAN`, pagar ketiga).

### 1.4 E2E (`e2e/tests/helpers.ts`)

- `requireRestoredRun(reason?)`: Karat dan OE (`E2E_TARGET_KIND=oe`) lolos; oracle hidup (`oracle.localhost:8020`)
  wajib token jendela aktif (`insideOracleWindow()`: `KARAT_ORACLE_WINDOW` = `token=` di
  `${KARAT_ORACLE_LOCK:-/tmp/karat-oracle.lock}.window` dan `/proc/<pid>` ada); di luar jendela `test.skip`, dan
  `CI=1` tanpa token melempar galat. Juga `isLiveOracle(url?)`, `insideOracleWindow(env?)`.

### 1.5 O3 dan W5 (`oracle_jobs.rs`, `runner.rs`, `jobs_karat.rs`)

- `JobsProbe::Persistent` (bawaan; `DIFFTEST_ORACLE_JOBS=docker` = probe lama per pembacaan, `off` = tanpa tunggu):
  `oracle_jobs::QueueProbe::docker(project)` membuat sekali `docker compose -p <proyek> exec -T redis-queue
  redis-cli` (pipa), per pembacaan `EVAL_RO "<JOBS_LUA>" 0` dan satu baris angka; proses gagal dibuat, mati, macet >
  `DOCKER_TIMEOUT`, atau membalas bukan angka = jatuh ke `pending_jobs` (probe lama) sampai akhir run, dicatat
  (`QueueProbe::notes`, stderr, baris "tunggu antrean job" di log difftest). `wait_idle_on(&mut dyn Pending, deadline)`
  memakai aturan dua nol berjarak `JOBS_IDLE_GAP` (200 ms, tidak diubah).
- Pengukuran terhadap oracle hidup (14 Des 2026, di bawah `oracle_lock_shared`, baca saja): probe lama 135 ms per
  pembacaan; probe persisten 0,2-0,5 ms per pembacaan sesudah start 114 ms sekali per run.
- Memo `Runner::jobs_idle_valid`: diset sesudah tunggu sukses (oracle dan Karat), dibatalkan `Runner::touch()` di awal
  setiap langkah (request dan realtime), sebelum login dan logout teardown (skenario, fase self-check, sesi
  property), per request fase self-check berurutan, dan sesudah reset. `pub struct JobsStats { waits, memo_hits,
  seconds, persistent_reads, fallback_reads, notes }`, `Runner::jobs_stats()`; ringkasan TSV menambah
  `jobs_wait_count`, `jobs_wait_seconds`, `jobs_memo_hits`, `jobs_fallback_reads`.
- **S10**: `crates/karat-difftest/src/jobs_karat.rs`: `pub trait KaratJobsProbe: Send + Sync { fn pending<'a>(&'a
  self) -> BoxFuture<'a, Result<u64, String>>; fn label(&self) -> String; }`, `NoKaratJobs` (bawaan, 0), `pub struct
  KaratJobsTarget { db: Option<String>, redis_url: Option<String> }` (diisi `main.rs` dari DB sisi Karat dan
  `redis_cache` config site), `pub fn select(&KaratJobsTarget) -> Arc<dyn KaratJobsProbe>` (S10 mengganti badannya).
  Runner menunggu `pending` Karat dengan aturan dua nol yang sama, serentak dengan antrean oracle (`tokio::join!` di
  `Runner::wait_oracle_jobs`), di semua titik tunggu (settle, akhir dbdiff, sebelum reset, sebelum dbdiff penuh);
  keduanya wajib idle. Tidak perlu menyunting `runner.rs`.

### 1.6 Skrip CI (`scripts/ci.sh`, `scripts/difftest.sh`, `e2e/scripts/run-tagged.sh`)

- `ci.sh`: `pair_of difftest` = `e2e-karat backup-rt` (O8; backup-rt tahap S22: cukup menambah `stage_backup-rt`,
  `prepare_pair`/`pair_stage` bila perlu, dan menaruhnya sesudah `e2e-karat` di daftar `full`); `run_pair A B...`
  satu depan + N latar, status dan log per tahap; `run_stages` memasangkan tahap latar yang langsung mengikuti dengan
  urutan `pair_of` (boleh sebagian). `prepare_pair e2e-karat` memanggil `FORCE=0 karat-env.sh` (O7); baris
  `prepare:e2e-karat ok|GAGAL <n>s`. `timing_history FILE BAGIAN` dan `jobs_history SUM BAGIAN` menulis
  `difftest:restore-oracle|restore-karat <cara> <bagian> <detik>s` dan `difftest:jobs-wait <bagian> <n> tunggu, memo
  <m>, probe lama <k> <detik>s`. Self-check menulis `$logdir/difftest-self-summary.tsv` (format sama dengan ringkasan
  oracle vs Karat, termasuk `dir`). `finalize_oracle` memanggil `oracle_dirty_clear` (S2) hanya bila semua langkah
  akhir lulus (M5-D5 k, permintaan S2). `stage_e2e-karat` mencatat `e2e-karat:m5 laporan rc=<n>`.
- `difftest.sh`: `DIFFTEST_TIMING_OUT` (`<langkah><TAB><detik><TAB><cara>`; cara = `${RESTORE_METHOD:-penuh}` sesudah
  `restore_oracle`/`restore_karat_db`). **S2**: isi variabel global `RESTORE_METHOD=reset|cadangan` di kedua fungsi
  itu (O1) supaya baris W7 memuat cara pemulihan yang sebenarnya. `DIFFTEST_ORACLE_KIND=oe`: tanpa `oracle_running`,
  kunci, `oracle_db_name`, `restore_oracle`, dan penjaga counter; variabel `DIFFTEST_ORACLE_DB/_URL/_REDIS/_FILES`
  wajib dari pemanggil; pool Karat bawaan 4. `DIFFTEST_BIN` (salinan biner di scratch, M5-D24); dengan
  `KARAT_NO_BUILD=1` dan biner ada, karat-difftest tidak dibangun ulang.
- `run-tagged.sh` (M5-D3): `TARGET=karat` dan `KARAT_MILESTONE` < M5 = `--grep-invert @M5` bergerbang lalu `--grep @M5
  --pass-with-no-tests` laporan; ringkasan menambah `m5_mode` (`laporan`/`bergerbang`) dan `m5_rc`. S26b menghapus
  cabang laporan.

### 1.6a W7 sisi karat-difftest

- `report::render_timed(r, gating, elapsed)`: baris putusan `  => LULUS (2,3 dtk)` (dipakai `suite::drive`).
- `runner::HarnessStats { reset_count, reset_seconds, end_pause_seconds }`, `Runner::harness_stats()`; `main.rs`
  mencatat detik dbdiff penuh (`LiveExec::full_dbdiff_seconds`) dan property; baris log "rincian waktu (W7)" dan kunci
  ringkasan TSV `reset_count`, `reset_seconds`, `end_pause_seconds`, `full_dbdiff_seconds`, `property_seconds`
  (ci.sh: baris `difftest:rincian <bagian> reset=<n>x/<s>s end_pause=<s>s full_dbdiff=<s>s property=<s>s`).

- Permintaan S2 lain: penjaga run dan `counters --compare` mencetak `guard::info_drift` sebagai catatan
  (`catatan (informatif, M5-D21): …`); `ci.sh: finalize_oracle` menjalankan `reset-db --admin-db … --target <db
  oracle> --pristine <pristine> --verify-only [--manifest <pristine_manifest_file>]`; `KARAT_RESTORE_LOG=$logdir/
  restore.tsv` diekspor dan `restore_history` menyalin `restore:cadangan <db> <alasan>` ke `history.tsv`; baris
  `difftest:myisam laporan <bagian> <n> skenario, <m> baris`. `S2 guard_live_oracle` di `flush_oracle_cache` tidak
  dipakai karena pagar S3 di sana lebih ketat (semua proyek compose di luar jendela ditolak, bukan hanya
  `karat-oracle`).

### 1.7 Helper E2E dan data laporan

- `e2e/tests/helpers.ts`: `secondBrowser(browser, user = ADMIN, url = requireSecondProcess())` -> `{ context, page,
  close }` (konteks baru `baseURL` = `url`, login form; `close()` logout lalu tutup); `eventually(fn, { timeout = 2000,
  interval = 50, label })` (ulang sampai `fn` tidak melempar; annotation `eventually` `<label>\t<ms>` atau
  `<label>\tGAGAL><timeout>`); `waitListLoaded(page, doctype, { open = true })`; `allowSocketIo404(env?)` (pola izin
  `watchErrors` hanya `E2E_TARGET_KIND=oe`); `dbQuery(sql)` (hanya `TARGET=karat`, hanya SELECT, DB `E2E_KARAT_DB`
  yang kini diekspor `scripts/e2e-karat.sh`, MariaDB 3320). Semua spec M5 memakai `{ tag: '@M5' }`.
- `e2e/playwright.config.ts`: reporter JSON ke `E2E_JSON_REPORT` bila diisi (ci.sh mengisinya untuk e2e-oracle dan
  e2e-karat; run laporan `@M5` menulis `<nama>.m5.json`).
- `scripts/ci-acceptance-map.tsv`: `<n><TAB>spec|log<TAB><sumber><TAB><catatan>`; baris awal: 1 `desk-customize`, 2
  `desk-user-role` dan `desk-my-settings`, 3 log `scheduler_two_procs`, 4 `desk-timeline` dan `desk-timeline-two`, 5 log
  `acceptance5`. **S20/S22**: uji mencetak baris `acceptance:<n><TAB><ok|GAGAL><TAB><metrik>` ke stdout tahap (rust,
  backup-rt); S22 memanggil `ACCEPTANCE_ONLY=5 acceptance_history karat "" bergerbang "$logdir/backup-rt.log"` di
  tahapnya (tahap rust memakai `ACCEPTANCE_ONLY=3`; `ci-stats.py acceptance --only N`).
- `scripts/ci.sh`: `acceptance_history TARGET LAPORAN MODE [LOG...]` (e2e-oracle, e2e-karat bergerbang dan laporan,
  akhir `stage_rust`), baris `total ok|GAGAL <detik>s` di akhir run.
- `scripts/report/ci-stats.py` (Python stdlib, `python3 -I`): laporan Markdown (run per milestone, lulus/gagal dan
  median/maks per tahap dan bagian tahap, durasi per direktori self/ovk, total dinding run `full` vs 2700 dtk, proyeksi
  `--add`, `--json`), subperintah `acceptance`, `--self-test`. Total run lama diperkirakan dari pasangan `pair_of`;
  terhadap tiga run penutupan M4 hasilnya 2589/2509/2353 dtk, sama dengan docs/m5/ci.md 2.1.

## 2. Cara uji

- Uji unit: `cargo test -p karat-difftest --lib --bins` (scenario `langkah_berisiko_dan_ddl_di_check`; runner
  `pagar_oracle_hidup_reset_tanpa_token_tidak_dijalankan`, `pagar_oracle_hidup_mengenali_proyek_compose`; main
  `target_oe_eksplisit_dan_oracle_hidup_ditolak`; oracle_jobs `alamat_redis_oe`, `flush_oracle_hidup_di_luar_jendela_ditolak`).
- O3/W5: `oracle_jobs::tests::{probe_persisten_membaca_per_baris, probe_persisten_macet_atau_mati_jatuh_ke_probe_lama}`
  (tiruan `sh`), `runner::tests::memo_idle_dibatalkan_request_dan_job_baru_tetap_ditunggu` (pembacaan dihitung, kontrol
  tanpa memo, antrean Karat sibuk = gagal), `jobs_karat::tests::bawaan_tanpa_antrean`.
- `scripts/ci-parallel-test.sh` (90 lulus; kasus 8: tiga tahap, prepare, W7, `oracle_dirty_clear`) dan
  `scripts/ci-e2e-report-test.sh` (105 lulus; kasus 1f dan 3 mode laporan `@M5`, 1g baris acceptance).
- Uji DB `runner::tests::ddl_snapshot_dan_skema_terhadap_db_nyata`: `KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test
  -p karat-difftest --lib ddl_snapshot` (DB sementara `<db>_s3p`/`<db>_s3t`, dihapus sesudahnya; lulus terhadap
  `karat_m5s03`).
- Uji Redis OE `oracle_jobs::tests::redis_oe_tcp_probe_dan_flush`: `KARAT_TEST_OE_REDIS=127.0.0.1:198NN cargo test -p
  karat-difftest --lib redis_oe_tcp` terhadap Redis sementara KOSONG (`docker run --rm -d -p 127.0.0.1:19803:6379
  redis:7.2 timeout 300 redis-server --save '' --appendonly no`); lulus 14 Des (probe `EVAL_RO` hanya menghitung list
  `rq:queue:*` dan zset `rq:wip:*`, flush menghapus kunci selain `rq:*`).
- `python3 -I scripts/report/ci-stats.py --self-test`; `python3 -I scripts/report/ci-stats.py --milestone M4 --full-only`.
- `cd e2e && npx playwright test --list` (helper dan config termuat).
- `karat-difftest --check`: 0 langkah berisiko warisan, 0 skenario `ddl: true` (sebelum S2/S12/S16 menambah).
- Build selama WIP tahap lain merah: worktree `target/wt-s03` (HEAD) dengan `CARGO_TARGET_DIR=target/wt-s03-target`;
  berkas S3 disalin dari working tree utama ke worktree, tidak sebaliknya.

## 3. Skenario

S3 tidak menambah skenario (harness; plan bagian 3.2: cakupan lewat skenario harness S2 dan customize/jobs).
Tidak ada skenario `reset`/`ddl` milik S3 untuk jendela gerbang. Diverifikasi: `write/harness/settle_job` lulus
self-check terhadap oracle hidup dengan probe persisten (lihat bagian 4).

## 4. Pengukuran (informatif, tingkat tahap; otoritatif di G1)

| Ukuran | Sebelum | Sesudah | Cara |
| --- | --- | --- | --- |
| Probe antrean oracle per pembacaan | 135 ms (`docker compose exec … sh -c JOBS_SCRIPT`) | 0,2-0,5 ms (+114 ms start sekali per run) | 10 pembacaan `EVAL_RO` lewat `redis-cli` persisten vs 3 probe lama, oracle hidup di bawah `oracle_lock_shared`, baca saja |
| `jobs_wait_seconds` self-check `write/harness/settle_job` (1 tunggu, job `delete_dynamic_links` benar-benar berjalan) | 1,1 dtk (`DIFFTEST_ORACLE_JOBS=docker`) | 0,9 dtk (persisten, 5 pembacaan) | `scripts/difftest.sh --self-check --only-exact write/harness/settle_job`, oracle hidup, kunci bersama, counter oracle tetap |
| Tunggu antrean yang sudah idle (2 pembacaan + jeda 200 ms) | ±470 ms | ±201 ms; tunggu kedua tanpa interaksi server = 0 (memo) | dihitung dari baris di atas |
| `prepare:e2e-karat` (O7) | 37-42 dtk (`FORCE=1 karat-env.sh`, docs/m5/ci.md 2.1 dari tiga run penutupan M4) | 0,9 dtk (`karat-env.sh` tanpa FORCE, penanda cocok, DB ada) | DB pribadi `karat_m5s03`; impor pertama DB baru 46,7 dtk (sekali) |
| `jobs_wait_seconds` self-check OE `write/harness/settle_job` (penutupan 14 Des) | - | 1,2 / 0,8 / 0,8 dtk (3 run) | OE `karat_m5s03_oe` + 1 worker, `JobsProbe::Redis` TCP |
| `jobs_wait_seconds` self-check OE `--only write/` (191 skenario, penutupan 14 Des) | - | 83,8 dtk dari 237,8 dtk run (79 tunggu, 69 memo) | sama; 380 job `default` diproses satu worker |

Belum diukur di tingkat tahap gelombang 1: self-check penuh terhadap OE (slot `oe` `scripts/res-lock.sh` ditolak
sepanjang sesi: swap terpakai 7,9-8,1 dari 8,0 GiB, ambang < 6 GiB; sejak K-M5-4 kriteria laju swap-in, diukur di
penutupan 14 Des, baris di atas) dan pemulihan `karat_dev` lewat O1 S2. Angka otoritatif
`jobs_wait_seconds`, `prepare:e2e-karat`, `difftest:restore-*`, dan total `ci.sh full` diukur G1 dengan
`scripts/report/ci-stats.py`.

## Registri

Tidak ada baris `docs/stubs.md` milik S3 (harness bukan respons Karat).

## Notice

Tidak ada (S3 tidak meniru kode pustaka pihak ketiga; klien RESP minimal ditulis ulang mengikuti pola `dbdiff.rs`).

## Upstream map

Tidak ada (harness). Daftar method upstream yang dikenali `scenario.rs:step_risks` menyebut path:fungsi di komentar.

## Permintaan dan catatan untuk tahap lain

- **S6**: literal `Scenario` di luar `scenario.rs` wajib mengisi `ddl` (sudah diisi di `property.rs`; bila
  `property_password.rs` membangun `Scenario` dengan literal, tambahkan `ddl: false`). Temuan cek workspace HEAD
  (worktree S3, 14 Des): `cargo test -p karat-cli --test deps_registry` gagal, `serde_json` dan `thiserror` dipakai
  `karat-zxcvbn` tetapi kolom "Dipakai di" `docs/deps.md` belum menyebutnya (ORCH/S1 pemilik `docs/deps.md`).
- **S7**: `cargo fmt --check` HEAD gagal di `crates/karat-http/src/after_commit_cache.rs:14` (commit `1306bd0`).
- **S2**: `restore_oracle`/`restore_karat_db` mengisi variabel global `RESTORE_METHOD=reset|cadangan` supaya baris W7
  `difftest:restore-*` memuat cara pemulihan (kini bawaan `penuh`). `scripts/oracle-sandbox.sh serve` sebaiknya juga
  mencetak `E2E_TARGET_KIND=oe` dan `ORACLE_URL=http://oracle.localhost:<port>` untuk Playwright terhadap OE.
- **S10**: isi `jobs_karat::select` dan implementasi `KaratJobsProbe` (bagian 1.5); tanpa menyunting `runner.rs`.
- **S16/S12 dan penulis skenario DDL**: skenario DDL wajib `ddl: true` + `isolation: reset`; langkah `dbdiff (skema)`
  ditambahkan otomatis. Langkah M5-D5 c di skenario `shared` M5+ ditolak `--check`.
- **S18/S19/S16 (spec)**: pakai `requireRestoredRun()` untuk langkah penulis data admin, `secondBrowser`,
  `eventually` (label annotation dibaca baris acceptance), `waitListLoaded`; semua test `{ tag: '@M5' }`.
- **S20/S22**: cetak `acceptance:<n><TAB><ok|GAGAL><TAB><metrik>`; S22 menambah `stage_backup-rt` (O8 sudah memasangkan
  `difftest e2e-karat backup-rt`) dan `ACCEPTANCE_ONLY=5 acceptance_history ...`.
- **G1**: ukur `jobs_wait_seconds`, `prepare:e2e-karat`, `difftest:restore-*`, dan total dengan
  `python3 -I scripts/report/ci-stats.py --milestone M4 --full-only`; jalankan self-check OE (`DIFFTEST_ORACLE_KIND=oe`)
  yang tertahan swap di tingkat tahap.
- **ORCH**: `scripts/check-m4-docs.sh` (tahap `rust`) gagal sejak `7d23230` (temuan S1) belum diubah S3 (berkas tanpa
  pemilik, keputusan desain gerbang).

## Ukuran dibanding plan bagian 8

Plan S3: produksi 1.050-1.550, uji 450-700, skenario 0. Realisasi (commit `(S3):`, 14 Des 2026):

- Produksi Rust (bagian di atas `#[cfg(test)]`, `scenario.rs`, `runner.rs`, `main.rs`, `oracle_jobs.rs`,
  `jobs_karat.rs`, `report.rs`, `suite.rs`, `property.rs`): ±1.610 baris (tanpa hunk S2/S6 di `main.rs`).
- Produksi skrip: shell ±200 (`ci.sh`, `difftest.sh`, `run-tagged.sh`, `e2e-karat.sh`), Python `ci-stats.py` ±340
  (tanpa `--self-test`), TypeScript helper ±156, peta acceptance 17.
- Uji: Rust ±730, shell ±170 (`ci-parallel-test.sh` 90, `ci-e2e-report-test.sh` 105 cek), Python self-test ±100.
- Jumlah produksi ±2.300 (±1,5× batas atas; Rust saja ±1,04×), di bawah ambang 2×.
- Penutupan 14 Des (`6db279f`, `85a25e3`, `df73278`): produksi Rust ±170 (`main.rs:live_scope_fence` dan
  `--fence-check`, `scenario.rs:Step::tolerance`/`validate_tolerance`, `runner.rs:align_within_tolerance`), TypeScript
  ±90, shell 5; uji Rust ±420 (termasuk `tests/live_fence.rs` 174). Lingkup tidak diperluas (butir K-M5-8 S3 saja). Penyebab: target OE dan probe
  persisten dengan cadangan, `DdlSnapshot`/langkah skema, `ci-stats.py` dengan subperintah acceptance.

## Lingkungan

- Build: worktree `target/wt-s03` (HEAD) dengan `CARGO_TARGET_DIR=target/wt-s03-target` (di `/home`), karena WIP tahap
  lain di working tree utama tidak terkompilasi; berkas S3 disalin ke worktree. Dihapus di akhir (`git worktree remove
  --force`, `rm -rf target/wt-s03-target` 9,4 GB).
- Insiden: commit `9fea43a` membawa baris `pub mod cmd_db;` milik S2 yang belum di-commit (patch `lib.rs` dari `git diff`
  seluruh berkas), sehingga HEAD tidak terkompilasi ±1 menit sampai `b61bf3b` membatalkannya lewat `--patch`. Sesudahnya
  patch berkas bersama dibuat per hunk (`splitpatch.py` di scratch).
- Oracle hidup (di bawah `oracle_lock_shared`): 10+3 pembacaan `EVAL_RO` probe antrean (baca saja); tiga self-check
  `write/harness/settle_job` (skenario shared M3: KT Simple bernama hash `e2e-<uniq>-settle`, dihapus skenarionya sendiri;
  sisa per run: satu Deleted Document; counter oracle tetap di ketiga run, penjaga run dan `counters --compare` lulus).
  Satu permintaan `write/delete/link_dynamic` ditolak runner (`counter_refuse`) tanpa request. Sesi Administrator
  ditutup teardown logout skenario. Tidak ada OE yang dijalankan (slot `oe` `scripts/res-lock.sh` ditolak: swap
  terpakai 7,9-8,2 dari 8,0 GiB sepanjang sesi, ambang < 6 GiB).
- Redis: Redis Karat 6320 hanya `EVAL_RO "return 42"`/`JOBS_LUA` baca saja dan `flush_karat_redis karat_m5s03`. Redis
  sementara `karat-m5-s03-oe-test-redis` (`redis:7.2`, `--rm`, `127.0.0.1:19803`, `timeout 300 redis-server`) untuk uji
  TCP OE; `docker stop` ditolak izin, jadi container berhenti sendiri ≤ 300 detik sesudah start dan terhapus `--rm`.
- Pembersihan: `DROP DATABASE karat_m5s03` (dan `_s3p`/`_s3t` uji DB sudah dihapus ujinya), `DROP USER 'karat_m5s03'@'%'`
  dan `@'10.0.2.1'`, `rm -rf var/sites-karat_m5s03`, `flush_karat_redis karat_m5s03` (0 kunci tersisa), salinan biner
  `karat-difftest` di scratch dihapus. Tersisa di scratch `m5-s03/`: berkas pesan commit, patch, skrip edit, log uji kecil
  (tanpa rahasia). Berkas kunci `target/locks/{ci,difftest,run-tagged,e2e-karat}.sh.lock` (konvensi flock M5-D22 f)
  dibiarkan.
- Disk root 10 GB (≥ 8 GB) sepanjang sesi.
- **Penutupan 14 Des** (agen penutupan S3, 09.22-±09.58 WIB): build di working tree utama (tree bersih, tanpa worktree
  dan target tambahan). Oracle hidup hanya dibaca, di bawah `oracle_lock_shared`: run singkat `globalSetup` Playwright
  (slot `playwright`, SELECT lewat `docker compose exec db mariadb`) dan `karat-difftest counters` (SELECT); tanpa
  dokumen, sesi, atau request HTTP ke oracle hidup; bukti pagar `scripts/difftest.sh` ditolak sebelum kunci tanpa
  request. Uji `tests/live_fence.rs` memakai kunci di direktori sementara (`KARAT_ORACLE_LOCK`), bukan
  `/tmp/karat-oracle.lock`. OE `karat-m5-s03-oe-*` (slot `oe` 2/2, 127.0.0.1:19703/19803, tanpa socket.io) dibongkar
  `oracle-sandbox.sh down --drop` (DB `karat_m5s03_oe` dan user-nya di-DROP, `target/oe/s03` dihapus, slot dilepas,
  tanpa container tersisa). DB `karat_m5s03` dan `var/sites-karat_m5s03` tidak dibuat; `flush_karat_redis` untuk
  `karat_m5s03` dan `karat_m5s03_oe` (0 kunci). TypeScript `typescript@5.9.3`/`@types/node@22` hanya dipasang di scratch
  untuk tsc lalu dihapus bersama salinan biner; sisa scratch `m5-s03c/`: pesan commit, skrip edit, log (tanpa rahasia).
  Cek akhir: `make check` hijau (1.565 lulus, 0 gagal, 2 diabaikan), `cargo deny check` ok, `cargo test -p
  karat-difftest` (lib 267, bin 6, `live_fence` 1) hijau, `scripts/ci-parallel-test.sh` 90/0, `scripts/ci-e2e-report-test.sh`
  105/0, `scripts/ci.sh rust` LULUS untuk `3286e39` (run `20261214T024710Z`, 160 detik; baris `restore:cadangan
  karat_citest GAGAL` = isu terbuka ORCH tabel probe, bukan S3). Disk root 9,7 GB.
