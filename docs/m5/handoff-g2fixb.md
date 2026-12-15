# Serah terima M5 tahap G2-fix-b (gelombang 3): schema dan antrean

G2-fix-b memperbaiki temuan review G2 kelas schema dan antrean (M5-D20, K-M5-30, K-M5-34;
[review-g2.md](review-g2.md) bagian 2-4), paralel dengan gelombang 3. Port 19522 (proses kedua 19527; OE
19796/19896/19996) menurut prompt tahap; baris komentar `owners.tsv` menulis 19332/19432, tidak dipakai. DB
`karat_m5g22` (DB OE `karat_m5g22_oe`). Path pemilik: baris `G2-fix-b` di `docs/m5/owners.tsv` (ORCH `753026a`).

Butir (urut prioritas, prompt tahap):

1. G2B-2 [harness]: pemindai `tidak_ada_ddl_di_luar_sql_ddl` memindai kode produksi sesudah `#[cfg(test)]` dan bentuk
   DDL yang diperluas, dengan uji negatif.
2. G2B-1 (K-M5-34: tiru 1067) dengan golden `get_definition` default besar; G2B-3 `announce_schema_change` di
   `trim_table` dan di `updatedb` yang gagal sebagian.
3. G2A-2 lalu G2A-1 (K-M5-34): jalur ulang `execute_job` menjalankan AfterRollback dan tidak membuang DeferredJobs commit
   tengah; item after-commit commit terakhir job dijalankan sebelum ack; teks DEV-47/DEV-29.
4. G2A-3 (Error Log deferred "Failed to run after transaction callback"), G2A-4 (`enqueue.lua` gagal saat Redis OOM),
   `truncate.lua` membersihkan entri kedaluwarsa (RQ `get_job_ids cleanup=True`).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `4cd71e9` |
| 1. G2B-2 pemindai DDL | selesai (lihat "Pengumuman untuk S16" di bawah). `crates/karat-db/src/schema/ddl.rs`: sumber dileksikal per byte (komentar `//`/`/* */` bersarang, string, raw string, char vs lifetime), setiap item `#[cfg(test)]` dibuang sampai `;`/kurung kurawal penutup (penghitung hanya di kode), bentuk `#[cfg(test)]` tak dikenal = uji gagal; pola dicocokkan atas seluruh berkas (lintas baris, `\` sambungan, `\n` di string, potongan `concat!`) dan diperluas (CREATE [OR REPLACE] [UNIQUE/FULLTEXT/SPATIAL/TEMPORARY] ..., ALTER [ONLINE/IGNORE] ..., DROP ..., RENAME ..., TRUNCATE [TABLE] tanpa backtick, OPTIMIZE/ANALYZE/REPAIR, [UN]LOCK TABLES). Pengecualian seluruh `karat-db/src/schema/` dicabut; baris teks DDL di `table.rs` diberi penanda `// ddl: lewat sql_ddl` (hunk). Uji negatif `pola_ddl_menangkap` (21 bentuk tertangkap, 7 kata biasa tidak) dan `pemindai_melihat_kode_sesudah_cfg_test` (sumber sintetis: DDL produksi sesudah `#[cfg(test)] mod`/`fn`/`use`/`const`, kurung kurawal di string/char/raw string/komentar, `sql_ddl(` dan penanda diizinkan). Sebelum perbaikan kedua uji baru gagal (bentuk baru tidak cocok regex lama, dan pemindai lama berhenti di `#[cfg(test)]` pertama, review G2B-2); `tidak_ada_ddl_di_luar_sql_ddl` di HEAD lulus (310 atribut `#[cfg(test)]` dikenali, 0 DDL di luar `sql_ddl`) | `4cd71e9` |
| 2a. G2B-1 default Int besar (K-M5-34: tiru 1067) | selesai. `column.rs` `cint_opt` kini `cint_str_big` (int Python tanpa batas): `get_definition` menulis default Int/Check di luar i64 apa adanya dan `default_changed` membandingkan nilai utuh. Golden dari Frappe v16.63.1 (bagian "Golden G2B-1"): `schema_db.rs` `golden_default_int_besar` (56 kasus `DbColumn.get_definition` x `for_modification`, termasuk `1e300` = int persis, `-1.5e19`, `inf`/`nan` = 0, `1_000`; 7 kasus `default_changed` di batas i64) dan uji DB `ddl_default_int_besar_gagal_1067` (fase berurutan atas tabel probe ber-pid: ADD COLUMN default `99999999999999999999` dan `1e19` -> `OperationalError (1067, "Invalid default value for '<kolom>'")`, default `9223372036854775807` berhasil, `9223372036854775808` -> `MODIFY` gagal 1067; DDL, galat, dan kolom sama persis dengan Frappe). Sebelum perbaikan: 68 beda di uji unit dan uji DB gagal (klem ke `9223372036854775807`, DDL berhasil). `schema_db` 11 lulus di `karat_m5g22` | `17533ab` |
| 2b. G2B-3 pengumuman skema | selesai (lihat "Pengumuman untuk S16" butir 2). `karat-meta/src/schema.rs`: `trim_table` non-`dry_run` memanggil `announce_schema_change` sesudah `drop_columns` (dulu hanya L1 proses ini); `updatedb` yang `alter()`-nya gagal sesudah DDL pertama ter-commit mengumumkan perubahan skema lalu meneruskan galat aslinya (upstream `DBTable.sync` membuang `table_columns` lintas proses sebelum alter). Uji: `trim_table_kolom_yatim_db` (epoch Meta tetap saat `dry_run`, naik sesudah drop) dan baru `updatedb_gagal_sebagian_tetap_mengumumkan_db` (fieldname 60 karakter: ADD COLUMN ter-commit, ADD INDEX 1059, epoch naik, galat 1059 diteruskan); keduanya gagal sebelum perbaikan. `karat-meta --lib schema::` 3 lulus | `17533ab` |
| 3. G2A-2 lalu G2A-1 (K-M5-34) | selesai (lihat "Pengumuman untuk S20"). G2A-2: `execute.rs` cabang ulang deadlock/lock wait menjalankan `jobs_bridge::run_after_commit` sesudah rollback dan sebelum `Ctx` dibuang (item `after_rollback` seperti `database.py:Database.rollback` 1260-1279, plus item siap commit tengah yang belum di-flush). G2A-1: `worker.rs:run_job` menjalankan antrean after-commit commit terakhir job di dalam future yang di-`select` bersama heartbeat, baru `finish` (ack); `karat-http` `CommitFlush` di `Ctx` job (`Ctx::job` terisi) menjalankan item `Job` saat commit itu juga lewat `run_ready` + `bridged_job_ctx` (baru), jadi callback `File._delete_file_on_disk` `delete_bulk` berjalan per dokumen seperti upstream. Uji (keempatnya gagal sebelum perbaikan): `worker.rs` `ulang_deadlock_menjalankan_after_rollback_dan_commit_tengah` (berkas `Job`/`Fs` commit tengah dan `after_rollback` terhapus), `worker_abort_saat_after_commit_belum_ack` (saat callback after-commit berjalan anak sudah antre dan induk masih `started` ber-lease; task diabort, reaper mengantre ulang), `worker_abort_commit_tengah_tidak_meninggalkan_berkas` (padanan `delete_bulk`: abort sesudah dua commit, dua berkas pertama terhapus, ketiga tetap), `after_commit.rs` `commit_flush_di_ctx_job_menjalankan_job_saat_commit`. Teks DEV-29 dan DEV-47 diselaraskan (hunk). `cargo test -p karat-http -p karat-jobs` lulus, `karat-doc --test delete_db --test timeline_db` (antrean Inline) lulus | `c68737b` |
| 4. G2A-3, G2A-4, `truncate.lua` | selesai. G2A-3 (tiru): `karat-http` `after_commit::callback_failed` + kait `register_callback_error_log`/`CALLBACK_ERROR_TITLE` ("Failed to run after transaction callback", `database.py:run_after_transaction_callbacks` 1246-1258); dipanggil `push_after_commit` saat push `enqueue_after_commit` gagal dan lengan `Fs` saat aksi berkas gagal (`FileNotFoundError`/`OSError`); penulis `karat_doc::error_log::log_callback_error` (`log_error_with`, `defer_insert`) didaftarkan `error_log::register` (hunk) lewat `ControllerRegistry::builtin` di komposisi `karat-cli`. Lengan `Job` tetap hanya log (DEV-29 diperjelas, hunk). G2A-4: `enqueue.lua` menulis HSET (denyoom) lebih dulu, lalu HDEL dan PERSIST (setara urutan lama); dicoba di Redis 6.0.16 dan 7.2.16 `maxmemory 1 noeviction`: skrip lama sukses dan antrean bertambah, skrip baru ditolak OOM tanpa efek. `truncate.lua`: `ZREMRANGEBYSCORE failed 0 now` per antrean sebelum `ZRANGE` (RQ 2.6.1 `get_job_ids(cleanup=True)` -> `FailedJobRegistry.cleanup`, dibaca dari image oracle); `SiteQueue::truncate_failed(limit, now_ms)` (signature baru, pemanggil `worker.rs`). Uji (ketiganya gagal sebelum perbaikan): `karat-doc` `error_log::tests::callback_after_commit_gagal_ke_error_log_deferred_db` (Redis antrean replika baca-saja pribadi lewat soket unix: record `insert_queue_for_Error Log` ber-`method` judul itu dan `error` READONLY; aksi berkas gagal record kedua `FileNotFoundError`, callback berikutnya tetap jalan), `karat-jobs` `queue::tests::enqueue_redis_oom_galat` (redis-server pribadi `maxmemory 1`: `ctx.enqueue` dan `SiteQueue::push` galat OOM, DBSIZE 0) dan `truncate_membersihkan_entri_kedaluwarsa` (tiga entri kedaluwarsa tidak memakan jatah, job gagal hidup tetap). Uji Redis pribadi dilewati bila `redis-server` tidak ada (`KARAT_TEST_REDIS_SERVER` mengganti biner) | `304ca53` |
| Pemeriksaan akhir (HEAD `304ca53`, worktree) | `cargo fmt --check` dan `cargo clippy --workspace --all-targets -D warnings` bersih; `cargo deny check` "advisories ok, bans ok, licenses ok, sources ok". `make check` gagal di tahap test oleh berkas tahap lain yang sudah di-commit, bukan G2-fix-b: `karat-cli --test stub_registry` `registri_dan_kode_sinkron_dua_arah` (juga dengan `KARAT_STUB_GATE=M4`: "S-META-02: tidak ada komentar `STUB S-META-02` di crates/*/src", "S-DESK-08: komentar STUB di {crates/karat-doc/src/custom/customize_form.rs} tanpa baris docs/stubs.md", "S-JOB-01: ... {crates/karat-jobs/src/manifest.rs, crates/karat-jobs/src/scheduler.rs} ...", "S-JOB-02: ... {crates/karat-jobs/src/manifest.rs} ...", "S-META-02: Lokasi crates/karat-meta/src/user_settings.rs tanpa komentar"; S16/S17/S20) dan `karat-doc --lib` `custom::customize_form::tests::tabel_properti_sesuai_upstream` (left 54, right 55; S16). `cargo test --workspace --no-fail-fast` dengan `KARAT_TEST_SITES` (DB `karat_m5g22`) dan `KARAT_TEST_REDIS`: 90 biner uji lulus, hanya dua kegagalan itu. Keempat commit G2-fix-b tidak menyentuh komentar `STUB` atau `docs/stubs.md`. OE vs Karat (OE `SANDBOX_STAGE=g2`, worker OE dan worker Karat; lihat "Skenario untuk jendela G3"): 24/27 + 4/4 lulus | (commit ini) |

### Pengumuman untuk S16

Pemindai `karat-db` `schema::ddl::tests::tidak_ada_ddl_di_luar_sql_ddl` kini memindai seluruh `crates/*/src/**/*.rs`
kecuali `karat-difftest`, termasuk kode sesudah `#[cfg(test)]` dan `karat-db/src/schema/`. Jalur DDL baru S16
(`customize.rs`, `karat-doc/src/custom/*`, `rename_fieldname`) harus lewat `karat_db::schema::sql_ddl`/`sql_ddl_raw`
atau fungsi schema yang memakainya. Baris yang memuat teks DDL lolos bila baris itu (baris awal cocokan) memuat
`sql_ddl(`/`sql_ddl_raw(`, atau diberi komentar penanda `// ddl: lewat sql_ddl` (teks disusun di baris ini lalu
dijalankan lewat `sql_ddl` di baris lain; rustfmt memindah komentar sesudah `{` ke baris berikutnya, jadi taruh
sesudah literal string atau sebagai `/* ddl: lewat sql_ddl */`). Atribut `#[cfg(test)]` harus diikuti item (`mod`,
`fn`, `pub`, `use`, `impl`, `struct`, `enum`, `const`, `static`, `async`, `type`, `trait`, `let`, `macro_rules!`).

Butir 2 (G2B-3, sejak commit butir 2b): `karat_meta::schema::trim_table` (non-`dry_run`) dan `updatedb` yang gagal
sesudah sebagian DDL ter-commit kini mengumumkan perubahan skema (epoch `Meta` naik di proses ini dan pesan `Meta`
ber-`doctype` ke `<db>|karat:invalidate`). Permintaan K-M5-35 untuk S16: tambah kasus `trim_table` dan `updatedb`
gagal sebagian ke uji dua AppState (kewajiban M5-D11 d), mis. ADD COLUMN `<fieldname 60 karakter>` lalu ADD INDEX
1059 seperti `updatedb_gagal_sebagian_tetap_mengumumkan_db`, lalu proses B melihat kolom baru di `table_columns`.

Butir 2 (G2B-1): `ColumnSpec::definition`/`default_changed` tidak lagi mengklem default Int/Check ke i64; Custom
Field/Property Setter S16 dengan default Int di luar i64 gagal 1067 di `updatedb` seperti upstream (Custom Field-nya
tetap ter-commit lebih dulu oleh `sql_ddl`, seperti kasus 1062 yang sudah ada).

### Pengumuman untuk S20

Sejak commit butir 3 (G2A-1/G2A-2, K-M5-34): (1) `karat worker` meng-ack job (`finish`) **sesudah** antrean
after-commit commit terakhirnya selesai (anak `enqueue_after_commit`, invalidasi, realtime, callback berkas), masih di
bawah heartbeat; job yang terputus sebelum ack tetap `started` dan diulang reaper. Spec acceptance S20 yang membaca
status job sesudah anak muncul di antrean tidak perlu toleransi "anak belum didorong padahal induk `finished`". (2) Di
`Ctx` job, `Ctx::flush_after_commit` sesudah commit tengah kini juga menjalankan item `AfterCommit::Job` saat itu
(dulu ditunda ke akhir job): handler job yang meng-commit di tengah (`delete_bulk`, `_bulk_action`) melihat efek
callback commit sebelumnya sudah terjadi. (3) Jalur ulang deadlock menjalankan `after_rollback` sebelum percobaan
berikutnya; handler job gelombang 3 boleh meloloskan `QueryDeadlockError`/`QueryTimeoutError` sesudah mendaftarkan
`after_rollback` (prasyarat review-g2 bagian 5 butir 4 terpenuhi).

## Golden G2B-1

Dibangkitkan 15 Des 2026 dari image `karat-oracle:v16.63.1` (Frappe 16.63.1) di container sekali pakai, bukan
oracle hidup (plan bagian 9 "Oracle"): direktori sites sementara (`apps.txt` frappe + karat_fixtures; site
`oracle.localhost` ber-`db_name`/`db_user`/`db_password` DB pribadi `karat_m5g22` dan `encryption_key` fixture;
`db_host` 127.0.0.1:3320) dan Redis sementara `redis-server --port 19896 --save ''` (port OE tahap, dimatikan
`shutdown nosave` sesudahnya). Tabel probe `tabKarat Schema Probe Big` dibuat lalu di-DROP di DB pribadi itu.

```text
docker run --rm --network host -w /home/frappe/frappe-bench -v "$PWD/sites:/home/frappe/frappe-bench/sites" \
  --entrypoint /home/frappe/frappe-bench/env/bin/python -i karat-oracle:v16.63.1 -I - < probe.py > golden.json
```

Isi `probe.py` (ringkas): `frappe.init(site="oracle.localhost", sites_path="sites"); frappe.connect()`; untuk
fieldtype/length `(Int, None)`, `(Int, 15)`, `(Int, 20)`, `(Check, None)` dan default `99999999999999999999`,
`1e19`, `10000000000000000000`, `-99999999999999999999`, `9223372036854775807`, `9223372036854775808`,
`-9223372036854775808`, `-9223372036854775809`, `1e300`, `-1.5e19`, `inf`, `nan`, `1_000`, `" 12 "`:
`DbColumn(table=None, fieldname="f", fieldtype=ft, length=length, default=d, ...).get_definition()` dan
`get_definition(for_modification=True)`; `DbColumn(... length=20, default=new).default_changed({"type":
"bigint(20)", "default": cur, "not_nullable": 1})` untuk tujuh pasangan di `GOLDEN_DEFAULT_CHANGED_BESAR`; lalu
tabel probe dibuat dengan DDL `MariaDBTable.create` golden S12 dan empat fase berurutan
`MariaDBTable(PROBE, FakeMeta(fields=[field])).validate(); sync(); frappe.db.commit()` (meta tiruan dan perekam
`frappe.db.sql_ddl` sama dengan `oracle/scripts/gen_get_definition.py` mode `ddl`), mencatat galat, DDL, dan kolom
`i_*` dari `information_schema.columns`. Hasilnya disalin ke konstanta `GOLDEN_DEFAULT_BESAR`,
`GOLDEN_DEFAULT_CHANGED_BESAR`, dan `GOLDEN_DDL_DEFAULT_BESAR` di `crates/karat-db/tests/schema_db.rs` (berkas data
`tests/data/` milik S12 tidak diubah).

## Antarmuka nyata

Baru atau berubah (HEAD `304ca53`); `docs/m5/interfaces.md` milik ORCH belum memuatnya (lihat "Permintaan lintas
tahap"):

| Antarmuka | Path | Catatan |
| --- | --- | --- |
| `pub fn bridged_job_ctx(parent: &Ctx, user: &str) -> Ctx` | `crates/karat-http/src/after_commit.rs` | baru: `job_ctx` + `after_commit_jobs::inherit_bridges`; sama dengan `karat_jobs::inline::job_ctx_maker` (crate lain, tidak diubah) |
| `CommitFlush` (impl `AfterCommitFlush`) | `crates/karat-http/src/after_commit.rs` | perilaku: di `Ctx` job (`Ctx::job()` terisi) menjalankan antrean siap termasuk `AfterCommit::Job` lewat `run_ready(ctx, &bridged_job_ctx)` di commit itu; `Ctx` request tetap menunda `Job` (DEV-29) |
| `pub const CALLBACK_ERROR_TITLE`, `pub type CallbackErrorLogFn`, `pub fn register_callback_error_log(CallbackErrorLogFn)`, `pub async fn callback_failed(&mut Ctx, &FrappeError)` | `crates/karat-http/src/after_commit.rs` | baru (G2A-3); pola `pipeline::register_error_snapshot`; dipanggil `push_after_commit` (push gagal) dan lengan `Fs` |
| `pub fn log_callback_error<'a>(&'a mut Ctx, &'a FrappeError) -> BoxFuture<'a, ()>` | `crates/karat-doc/src/error_log.rs` | baru; didaftarkan `karat_doc::error_log::register` (dipanggil `ControllerRegistry::builtin`, komposisi `karat-cli` `lib.rs:161`) |
| `SiteQueue::truncate_failed(&self, limit: u64, now_ms: u64) -> Result<u64, JobsError>` | `crates/karat-jobs/src/queue.rs` | signature berubah (dulu `(limit)`); `truncate.lua` ARGV kini 1 prefix, 2 limit-1, 3 sekarang (ms), 4.. antrean |
| `enqueue.lua` | `crates/karat-jobs/src/lua/enqueue.lua` | urutan tulis HSET, HDEL, PERSIST (ARGV dan hasil tetap) |
| `karat_jobs::execute::execute` / `Executed::after_commit` | `crates/karat-jobs/src/execute.rs` | semantik: cabang ulang menjalankan `jobs_bridge::run_after_commit` sebelum `Ctx` dibuang; `after_commit` dijalankan worker sebelum ack |
| `karat_jobs::worker` `run_job` (privat) | `crates/karat-jobs/src/worker.rs` | antrean after-commit di dalam future ber-heartbeat, lalu `finish` |
| `karat_meta::schema::{updatedb, trim_table}` | `crates/karat-meta/src/schema.rs` | semantik (butir 2b): mengumumkan perubahan skema saat `alter()` gagal sebagian dan sesudah `drop_columns` |
| `karat_db::schema` `DbColumn` default Int/Check | `crates/karat-db/src/schema/column.rs` | semantik (butir 2a): `cint_str_big`, tanpa klem i64 |

## Registri

- `docs/deviations.md` (hunk, baris milik tahap): **DEV-29** diperjelas: di `Ctx` job callback in-process
  `frappe.db.after_commit` dijalankan di setiap commit (`CommitFlush`), job Inline bertingkat yang di-commit di tengah
  job Inline ikut berjalan pada commit itu; callback `Job` yang gagal hanya log (upstream Error Log deferred "Failed to
  run after transaction callback"), sedangkan push `enqueue_after_commit` dan aksi berkas `File.on_rollback` yang gagal
  kini menulis Error Log itu seperti upstream; daftar uji ditambah. **DEV-47** diperjelas: ack sesudah antrean
  after-commit commit terakhir (di bawah heartbeat), callback commit tengah per commit, efek after-commit bisa berjalan
  lagi saat job diulang (at-least-once), jalur ulang deadlock menjalankan `after_rollback`; daftar uji ditambah.
  DEV-57 (cadangan) tidak dipakai.
- `docs/stubs.md`: tidak ada baris baru, berubah, atau dihapus.
- `docs/deps.md`/`Cargo.toml`: tidak ada dependency baru (uji Redis pribadi memakai biner `redis-server` host lewat
  `std::process::Command`, dilewati bila tidak ada).

## Permintaan lintas tahap

- **ORCH (gerbang G3, `interfaces.md`)**: tambahkan antarmuka tabel "Antarmuka nyata" di atas ke daftar S10/S12
  (`karat_http::after_commit::{bridged_job_ctx, CALLBACK_ERROR_TITLE, CallbackErrorLogFn, register_callback_error_log,
  callback_failed}`, `karat_doc::error_log::log_callback_error`, signature `SiteQueue::truncate_failed(limit, now_ms)`).
- **S16** (K-M5-35, sudah di "Pengumuman untuk S16"): kasus `trim_table` dan `updatedb` gagal sebagian di uji dua
  AppState; jalur DDL baru lewat `sql_ddl` atau penanda.
- **S20** (sudah di "Pengumuman untuk S20"): spec acceptance 3 boleh mengandalkan anak `enqueue_after_commit` sudah
  antre sebelum induk `finished`; nilai konsolidasi `deferred_insert` ganda kini juga mencakup penulis
  `log_callback_error` (memakai `karat_doc::error_log::deferred_insert`).
- **Pemilik `crates/karat-jobs/src/inline.rs`** (opsional, bukan perbaikan): `job_ctx_maker` sama persis dengan
  `karat_http::after_commit::bridged_job_ctx`, bisa diganti pemanggilan itu.

## Skenario untuk jendela G3

Tidak ada skenario difftest baru: keempat perilaku G2A hanya terlihat saat worker diputus di tengah job, Redis antrean
menolak tulis, atau Redis penuh, yang tidak bisa disusun lewat langkah HTTP skenario; sisi oracle G2A-3 juga tidak bisa
di OE karena OE memakai satu Redis untuk cache dan antrean (review G2 bagian 3). Untuk jendela G3:

1. Ulang repro verifikator G2A-1 (review-g2 bagian 3) dengan Karat pribadi `KARAT_JOBS_BACKEND=redis`,
   `job_visibility_timeout` 5: 11 berkas publik `research-m5-g3-NN.txt`, `delete_items` File 11 nama, worker di-SIGKILL
   di tengah `delete_bulk` (mis. breakpoint gdb di `karat_doc::file::ops` callback hapus berkas ke-k). Harapan: berkas
   dokumen yang sudah ter-commit sudah hilang dari disk, job tetap `started`, reaper mengantre ulang, ulangan selesai,
   disk 0 berkas.
2. Ulang repro G2A-3 (review-g2 bagian 3): `redis_queue` site pribadi ke replika READONLY, DELETE ToDo. Harapan:
   satu record `insert_queue_for_Error Log` ber-`method` "Failed to run after transaction callback" di Redis cache.
3. Skenario lama yang menyentuh jalur ini, dijalankan dengan worker (OE vs Karat): `write/delete/`, `write/bulk/`,
   `write/harness/settle_job_karat`, `write/bulk/submit_missing_doc_error_log`, `write/jobs/`.

Sudah dijalankan tahap ini 15 Des 23.28-23.34 WIB, OE vs Karat dengan biner HEAD `304ca53` (worker OE `oracle-sandbox.sh
worker`, worker Karat dari `difftest.sh`, `DIFFTEST_RESTORE=all DIFFTEST_RESET=all`, pristine `karat_m5g22_pristine`):
`--only write/delete/ --only write/bulk/ --only write/jobs/ --only-exact write/harness/settle_job_karat --only-exact
write/harness/settle_job --only-exact write/desk/workspace_widgets_admin` = 27 skenario, **24 lulus**, 363 PASS, 13
FAIL, 11 DEV. Tiga yang gagal sudah diketahui dan bukan dari perubahan ini: `write/bulk/submit_cancel` dan
`write/bulk/submit_error_log` (langkah realtime: "socket oracle: handshake: status 404", runner belum membaca
`DIFFTEST_ORACLE_SOCKETIO`, pekerjaan G2-fix-c; langkah sesudahnya ikut beda karena submit sisi oracle tidak terjadi) dan
`write/jobs/scheduled_job_type_stop` langkah 7-10 + dbdiff (oracle `QueryTimeoutError` 1205 menahan kunci baris,
handoff-wave2 bagian 9 butir 5, pemilik G2-fix-c). Skenario DDL `--only write/harness/ddl_` (butir 1-2): **4/4
lulus**. Ulangi di jendela G3 dengan `--repeat 3` bersama gerbang flake.

## Isu terbuka

1. Lengan `Job` runner after-commit (callback in-process `File._delete_file_on_disk`, `commit_after_response`
   `add_viewed`/`add_seen`, job antrean Inline) yang gagal tetap hanya log tracing (DEV-29). Upstream menulis Error Log
   deferred "Failed to run after transaction callback" untuk callback in-process, "Error executing commit_after_response
   callback" untuk `commit_after_response`, dan Error Log ber-judul method untuk job RQ; membedakannya butuh penanda
   jenis di `karat_core::after_commit::Job` dan perubahan di `karat-doc/src/file/ops.rs` serta
   `karat-desk/src/form/load.rs` (bukan milik tahap ini). Usul: keputusan ORCH (M6/M7 atau perluasan DEV-29 tetap).
2. Lengan `Invalidate` yang gagal hanya WARN; upstream `cache_manager` yang gagal di callback juga menulis Error Log
   deferred (yang sendiri butuh Redis cache). Tidak ditiru.
3. `log_callback_error` menelan galat penulisan Error Log (log tracing); upstream membiarkan exception `log_error`
   naik ke pemanggil `commit()`. Hanya terjadi bila Redis cache juga gagal.
4. At-least-once: efek after-commit yang sudah berjalan sebelum job terputus (anak `enqueue_after_commit`, realtime)
   bisa berjalan lagi saat job diulang (dicatat DEV-47).
5. Baris komentar `owners.tsv` menulis port 19332/19432 untuk G2-fix-b; tahap ini memakai 19522/19527 dari prompt
   (tidak ada server yang dinyalakan di port mana pun selain Redis sementara di port OE 19896 dan soket unix uji).

## Lingkungan

- Worktree build `target/wt-g2fixb` (HEAD terlepas) dengan `CARGO_TARGET_DIR=target/wt-g2fixb-target`; `var` dan
  `reference` di worktree adalah symlink ke tree utama. Edit dan commit dari tree utama lewat `commit-own.sh`.
- DB pribadi `karat_m5g22` dan `var/sites-karat_m5g22` dari `scripts/karat-env.sh` (snapshot v5, tanpa `FORCE=1`);
  pristine `karat_m5g22_pristine` lewat `ensure_pristine_db` (cocok `pristine-v5.sums`).
- OE 23.22-23.35 WIB: `SANDBOX_STAGE=g2` (regex `oracle-sandbox.sh` belum menerima nama tahap `G<n>-fix`, pekerjaan
  G2-fix-c), `SANDBOX_DB=karat_m5g22_oe`, port 19796/19896/19996, slot `oe` 2 lewat `serve` dan dilepas `down --drop`
  (DB dan user OE dihapus, direktori kerja `target/oe/g2` hilang); detak tiap 4 menit. difftest dijalankan dari
  worktree dengan symlink `target` -> `target/wt-g2fixb-target` (Karat di 19522). Tidak ada login atau tulisan ke
  oracle hidup.
- Redis pribadi: soket unix di direktori sementara (uji `queue.rs`/`error_log.rs`, dimatikan saat drop) dan
  `redis:7.2` `--rm` di port 19896 untuk mencoba `enqueue.lua` (dimatikan `shutdown nosave`).
- Pembersihan selesai 15 Des 2026: kunci Redis `karat_m5g22|*` di-flush (`flush_karat_redis`), DB `karat_m5g22` dan
  `karat_m5g22_pristine` serta user `karat_m5g22@'%'` di-DROP (user `@'10.0.2.1'` tidak ada), `var/sites-karat_m5g22`
  dihapus, worktree `target/wt-g2fixb` dilepas (`git worktree remove`, symlink dicabut dulu) dan
  `target/wt-g2fixb-target` (13 GB) dihapus. Direktori scratch sesi (`m5-g2fixb/`, ~750 KB log, pesan commit, dan
  skrip bantu; tanpa salinan biner) belum terhapus karena `rm -rf` ditolak pemeriksa izin. Tidak ada proses, port 19522/19527/197xx-199xx, slot
  `res-lock`, atau container milik tahap yang tersisa. Dokumen `e2e-` di oracle hidup tidak dibuat.
