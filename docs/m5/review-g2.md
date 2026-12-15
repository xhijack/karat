# Review G2 M5 (M5-D20): daftar periksa, temuan mentah, verifikasi, usulan rute

Review adversarial satu putaran per lensa sesudah gerbang G2, dijalankan 15 Des 2026 di workflow `wf_fdc86ea9-766`,
sesudah jendela `G2-wave2` ditutup (`oracle_window_end` 21.05.52 WIB) dan `ci.sh oracle-final` lulus
([plan.md](plan.md) bagian 3.3 baris G2, [handoff-wave2.md](handoff-wave2.md)). Ada lima lensa:

- **A**: antrean, worker, dan O4 (S10, S11, S3b): at-least-once, lease, dedup V1, kunci antrean vs pembersihan cache,
  serta atribusi dan urutan per sisi O4;
- **B**: DDL dan schema (S12, S13): escape, urutan statement, commit tengah, MDL;
- **C**: timeline share/assign dan DEV-46 diperluas (S14, G1-fix-b);
- **D**: izin dan invalidasi cache (S15, G1-fix): Permission Manager, pembuangan sebelum/sesudah commit, revoke;
- **E**: Error Log, global search, dan Settings (S9): `skip_error_log`, MyISAM, metadata.

Peran, waktu (WIB, dari timestamp transkrip, indikatif), HEAD, port, dan DB:

| Peran | Agen | Waktu | HEAD | Port dan DB |
| --- | --- | --- | --- | --- |
| Reviewer | `review G2 A`..`E` | 21.07–21.29 (A 21.07–21.24, B 21.08–21.27, C 21.08–21.24, D 21.08–21.29, E 21.08–21.23) | `c9ad4c9`; kode terakhir `756550f`, `crates/` terakhir `4eb86c7` | A `karat_m5r21` (dibuat lewat `karat-env.sh`, tidak dipakai); B `karat_m5r22` tanpa serve (uji di salinan `git archive` dengan `CARGO_TARGET_DIR=target/r22-copy`); C `karat_m5r23` :19623; D `karat_m5r24` :19624 dan proses kedua :19674; E `karat_m5r25` :19625 |
| Verifikator | `verifikasi G2 A`..`E` | 21.23–21.49 (E 21.23–21.30, C 21.24–21.36, A 21.24–21.37, B 21.27–21.35, D 21.29–21.49) | `d441cc4`; beda dari `c9ad4c9` hanya `docs/m5/owners.tsv`, `docs/m5/handoff-keputusan.md`, dan `scripts/commit-own-test.sh`, tidak menyentuh berkas temuan | A `karat_m5v21` :19641, Redis privat :19642 sebagai `redis_queue`, dan container `redis:7.2` sementara (`--rm`); B `karat_m5v22` tanpa serve (salinan `git archive`, `target/r22-copy` dipakai ulang); C `karat_m5v23` :19643 dan OE r73 `karat_m5r73_oe` :19773/19873/19973; D `karat_m5v24` :19644/:19694 dan OE r24 `karat_m5r24_oe` :19774/19874; E `karat_m5v25` :19645 dan OE r25 `karat_m5r25_oe` :19775/19875/19975 |
| Pencatat | `catat review G2` (commit `-s ORCH`) | mulai 21.49 | `d441cc4` | – |

Perkiraan durasi di laporan beberapa agen (misalnya "±75 menit") tidak cocok dengan timestamp transkrip. Yang dipakai di
sini transkrip.

Aturan yang berlaku (M5-D20, M5-D5, M5-D6, M5-D21, plan bagian 9):

- Daftar periksa ≤ 15 butir per lensa ditulis ORCH sebelum review (teks butir di bagian 1 sama dengan prompt
  reviewer). Reviewer bekerja ≤ 90 menit dan mengembalikan butir berstatus checked atau unchecked.
- Reviewer dan verifikator tidak menyunting repo dan tidak menulis ke oracle hidup, kecuali jejak request token yang
  diizinkan (K-M5-11, M5-D5 h; dicatat di bagian 5). Jalur tulis diverifikasi di OE (`scripts/oracle-sandbox.sh`) atau
  di Karat pribadi. Tiga verifikator (C, D, E) memakai nama OE `rNN` karena penjaga `oracle-sandbox.sh` menolak kelas
  tahap `v` (bagian 4.4).
- Setiap temuan diverifikasi skeptis oleh agen verifikasi terpisah per lensa dengan putusan CONFIRMED, PLAUSIBLE, atau
  ditolak. Pemilahan memakai aturan K32: jalur M5 atau keamanan masuk M5, masukan eksotis yang sudah fail-closed masuk
  M7.
- Hanya temuan CONFIRMED kelas blocker (acceptance atau keamanan) yang memblokir gelombang berikutnya. Sisanya
  diperbaiki `G2-fix` paralel dengan gelombang 3, atau ditulis sebagai permintaan di handoff tahap pemilik bila path-nya
  dimiliki tahap gelombang aktif (M5-D22 c). Butir unchecked dibawa sekali ke G3, lalu ke laporan.
- Repo publik (K-M5-2): bukti diringkas tanpa rahasia. Token fixture disebut dengan nama usernya (API key ada di
  `CLAUDE.md`). Path scratch disingkat `m5-review-g2/<lensa>/` (reviewer) dan `m5-verify-g2/<lensa>/` (verifikator).
  Nama DB oracle tidak ditulis.

Dokumen ini ditulis agen `catat review G2` dari data review dan verifikasi yang diserahkan orchestrator. Pencatat tidak
mengulang bukti dan tidak memutuskan rute. Bagian 4 hanya berisi usulan untuk ORCH.

## Ringkasan

- **Daftar periksa**: 75 butir (A 15, B 15, C 15, D 15, E 15). 62 checked dan 13 unchecked: A1, A6, A7; B4, B6, B12;
  C8, C14; D5, D6, D11; E11, E12. Butir unchecked dibawa ke G3 (bagian 4.3).
- **Temuan reviewer**: 13 (A 3, B 3, C 2, D 3, E 2). Verifikator memberi 12 CONFIRMED dan 1 PLAUSIBLE (G2A-2, terbukti
  dari source tetapi laten di HEAD); tidak ada yang ditolak. Verifikator A menambah satu temuan samping, **G2A-4**
  (`enqueue.lua` lolos saat Redis OOM). Temuan ini direproduksi verifikator, tetapi tidak berasal dari reviewer dan
  belum diverifikasi agen kedua.
- **Severity akhir**: 0 blocker, 2 major, 11 minor; G2A-4 belum dinilai. Kedua major:
  - **G2D-1**: revoke izin lewat Permission Manager tidak berlaku di proses Karat lain di bawah beban serentak. Meta
    basi dari read view transaksi lama tersimpan di L1 sampai TTL 600 detik; terukur 2/10 revoke.
  - **G2E-1**: pagar upstream untuk `disable_user_pass_login` dan Google indexing fail-open, karena nilai Check Single
    `'0'` dibaca sebagai teks truthy. Administrator bisa terkunci dari login password.

  Verifikator menilai keduanya major, bukan blocker. Namun keduanya kelas keamanan, dan G2D-1 juga langsung mengancam
  acceptance 2 (revoke ≤ 2 detik). M5-D20 menyebut blocker = acceptance atau keamanan, jadi apakah keduanya memblokir
  gelombang 3 diputuskan ORCH (bagian 4.5 butir 1).
- **Milestone**: semua M5. Laten di HEAD karena jalurnya belum punya pemanggil produksi dan baru terjangkau tahap
  gelombang 3: G2A-2, G2B-1, G2B-2, G2B-3.
- **Menyentuh keamanan produk**: G2D-1, G2E-1, G2D-2 dan G2D-3 (cakupan mask K-M5-6), serta G2A-1 (ringan: berkas
  publik dari dokumen File yang sudah terhapus tetap bisa diunduh bila worker terputus).
- **Kandidat GHSA**: G2D-1 sisi upstream (meta basi tersimpan di Redis tanpa TTL sesudah revoke, terbukti di OE), serta
  G2D-2 dan G2D-3 sebagai perluasan draf DEV-45.
- **Pagar harness atau uji (lulus palsu)**: G2B-2 (pemindai "tidak ada DDL di luar `sql_ddl`") dan G2C-2 (skenario
  realtime `timeline_assign_events`).
- **Koreksi penting verifikator atas reviewer**: G2D-1 basinya terbatas TTL L1 600 detik (bukan tanpa batas), dan
  upstream punya race yang sama dengan akibat lebih parah. Untuk G2A-1, `delete_bulk` ternyata tidak aman (lengan
  `AfterCommit::Job` ditunda sesudah ack). Langkah repro OOM G2A-3 tidak memicu kegagalan; yang benar replika READONLY.
  Contoh Check di G2B-1 tidak terjangkau.

## 1. Daftar periksa per lensa

Status dan catatan berasal dari reviewer dan diringkas pencatat. Kolom "Temuan" merujuk bagian 2 dan 3.

### Lensa A: antrean, worker, dan O4 (S10, S11, S3b)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| A1 | At-least-once: ack (finish bertoken) sesudah commit, urutan ack vs antrean after-commit, jendela crash/abort grace | unchecked | Ack sesudah commit benar (`execute.rs:136-152`, `finish.lua` bertoken). Tetapi `worker.rs:168-178` meng-ack **sebelum** `run_after_commit`, sehingga item after-commit dari commit terakhir job (`enqueue_after_commit` anak, invalidasi, realtime) hilang bila task di-abort (grace habis, `worker.rs:384`), proses mati, atau push gagal sesudah ack. Upstream mendorongnya di dalam commit sebelum RQ menandai finished (`database.py:1224-1244`) | G2A-1 |
| A2 | Lease dan heartbeat bertoken (`job_visibility_timeout` 60, heartbeat lease/3, token basi ditolak) | checked | `dequeue.lua` menulis `lease_token` dan skor started now+lease; `heartbeat.lua`/`finish.lua` menolak token beda, termasuk hash yang ditimpa enqueue V1. Heartbeat berjalan di `select!` yang sama dengan eksekusi (interval lease/3, minimal 100 ms). Lease yang hilang hanya WARN dan job tetap jalan, sesuai at-least-once. Uji `lease_reap_dan_token_basi` (`queue.rs:1236`) | – |
| A3 | Reaper DEV-47: antre ulang sampai `job_max_attempts`, lalu failed AbandonedJobError dengan Error Log; teks DEV-47 | checked | `reap.lua` hanya menyentuh status started: attempts < max → LPUSH, selain itu failed + `exc_info` + EXPIRE `failure_ttl`; envelope dikembalikan ke `log_abandoned` (`execute.rs:196-215`). Uji `worker_reaper_antre_ulang_dan_abandon` (`worker.rs:837`): attempts 1..3, abandoned 1, Error Log AbandonedJobError, status Failed. Teks DEV-47 (`deviations.md:63`) cocok dengan kode | (G2A-1: DEV-47 tidak menyebut pengecualian) |
| A4 | Dedup V1 dan `job_id`: `create_job_id`, dedup saat dipanggil (juga `enqueue_after_commit`), delete job selesai/gagal, `job_id` sama menimpa hash dan didorong lagi | checked | `run_enqueue` (`karat-core/src/jobs.rs:409-`) mengikuti urutan `background_jobs.py:enqueue` (dedup, `create_job_id` `':'`→`'\|'`, now, `_check_queue_size`, timeout, `at_front_when_starved`, after_commit). `enqueue.lua` menimpa hash, membuang `lease_token`, lalu RPUSH lagi; dequeue tidak memeriksa status (RQ `dequeue_any`). OE (handoff-s10 lanjutan kelima): RQ 2.6.1 juga menjalankan id ganda dua kali. Antrean per site, bukan per bench (jobs.md 6.2 butir 15) | – |
| A5 | Kunci `<db>\|karat:jobs:*` tidak terhapus `clear_cache`/`clear_doctype_cache`; hanya `flush_karat_redis` | checked | `PERSISTENT_CACHE_KEYS` dan `KARAT_RESERVED_KEYS` (`karat-core/src/cache.rs:38-55`). `clear_site` memakai `delete_pattern_keep`; `clear_doctype_cache` memakai `delete_pattern_keep('*{dt}*', KARAT_RESERVED_KEYS)` (`karat-meta/src/cache.rs:358`). Uji `clear_site_tidak_menghapus_antrean` dan `clear_global_dan_site_tidak_menghapus_antrean`. CLI `karat clear-cache`/`restore` belum ada di HEAD | – |
| A6 | After-commit vs rollback (RedisJobQueue, G1C-1/K-M5-22, gagal push sesudah commit) | unchecked | Rollback membuang `AfterCommit::Enqueue` (`tx.rs:279-291`, `after_commit.rs` `on_rollback`); `push_now` seketika seperti upstream; `_check_queue_size` dicek sebelum defer, sama dengan upstream. Namun push after-commit yang gagal hanya `tracing` (`after_commit_jobs.rs:35-37`), sedangkan upstream `run_after_transaction_callbacks` menulis Error Log deferred "Failed to run after transaction callback" (`database.py:1246-1258`, identik di container oracle) | G2A-3 |
| A7 | Timeout dan retry: timeout per job → rollback, Error Log, failed; retry deadlock/lock wait/`RetryBackgroundJobError` maks 5 dengan jeda retry+1; retry habis tanpa commit | unchecked | Klasifikasi, hitungan (6 eksekusi), jeda, dan cabang `except Exception` (rollback, log, commit) cocok dengan `execute_job` v16; timeout lewat `tokio::time::timeout` setara JobTimeoutException yang ditangkap `except Exception`. Cacat: jalur ulang (`execute.rs:154-161`) memanggil rollback lalu `drop(ctx)`, sehingga item AfterRollback (undo berkas, invalidasi) yang baru siap dibuang; upstream `rollback(chain=True)` menjalankan after_rollback seketika (`database.py:1260-1279`) | G2A-2 |
| A8 | Ctx tanpa request, user peng-enqueue, Error Log job (title method, metadata `background_job`) | checked | `jobs_bridge::job_ctx`: `RequestHead::none`, `user_type` dari DB lalu rollback, `JobInfo`. `as_job_ctx` mengosongkan form_dict/IP dan memakai lang conf; `env.user` diambil saat enqueue (sama dengan `queue_args`). Metadata `error_log.rs:176-203` cocok dengan `utils/error.py:get_error_metadata` (job_type dari kwargs method) | – |
| A9 | QueueOverloaded/`_check_queue_size`/`primary_action`, Redis antrean mati = galat | checked | Batas `max_queued_jobs` + 50 × site_count, pesan, judul, dan indikator sesuai. `primary_action` dipasang hanya bila boleh baca System Health Report (`queue.rs:enqueue_redis`), efek samping message_log dibuang. JobsError → FrappeError, jadi tidak fail-open di jalur langsung; jalur after-commit: A6 | – |
| A10 | croniter 6.0.0 port dan korpus emas | checked | Korpus 407 ekspresi (227 sah, 2.380 `get_next`) dari image oracle: DOM/DOW OR, L, #, ?, R/H, nama, alias, detik/tahun, rentang terbalik, digit Unicode, start bermikrodetik. `get_next` membuang mikrodetik (`math.floor` timestamp, `cron.rs:653-669`) | – |
| A11 | SJT `next_execution`, `maintenance_offset`, `get_next_execution` (asimetri Hourly/Daily Maintenance), `scheduled_job_type_stop` | checked | `sjt.rs:200-231` cocok dengan `scheduled_job_type.py:get_next_execution` (offset dikurangi hanya untuk Hourly Maintenance dan ditambah untuk keduanya, CRON_MAP All per panggilan, mutasi `cron_format`); offset 38/34 diuji. `scheduled_job_type_stop` sudah berpemilik di laporan G2 (handoff-wave2 bagian 9 butir 5), jadi tidak dicatat ulang | – |
| A12 | `run_scheduled_job` jalur maintenance, `execute`/`update_scheduler_log`, dedup `execute_event`, `skip_next_execution` | checked | Pemeriksaan `maintenance_mode` di luar try → InReadOnlyMode → cabang galat umum worker (Error Log, failed). Galat `execute()` ditelan. `update_scheduler_log` menulis `last_execution` per status bila `create_log`=0 dan saat Start bila `create_log`=1. `enqueue()` menilai `is_event_due` lalu `is_job_enqueued(scheduled_job\|\|name)` tanpa deduplicate (`scheduled_job_type.rs:321-345`). `execute_event`/`skip_next_execution` lulus di jendela G2 | – |
| A13 | O4: atribusi H5/H9, urutan per sisi, kegagalan satu sisi tidak menutupi sisi lain, beda yang disuntik terdeteksi | checked | `runner.rs:1948-1983`: request kedua sisi dibangun dulu lalu di-join, dan galat kedua sisi dilaporkan. Setiap langkah menunggu kedua sisi, jadi ekor log H5 per langkah tetap benar; login/teardown/reset/`dbdiff_end_pair` serentak. Uji `runner_o4.rs` (6) dan `runner::tests::o4_` (4). Probe oracle W5 juga benar: RQ 2.6.1 `Execution.create` menambah `rq:wip` di proses induk sebelum fork | – |
| A14 | `DIFFTEST_SERIAL_SIDES` jalan kembali | checked | `main.rs:130` memakai FalseyValueParser (perbaikan `5cfec00`) dengan uji biner `env_serial_sides_diterima_biner`; `difftest.sh:292-294` meneruskan env; `concurrent_sides()` salah untuk self-check, replay, dan serial_sides. W4 G2 memakai O4 bawaan dan stabil | – |
| A15 | `ROUNDTRIP_SCHEMA_BASE` (G1B-5) dan pemindahan uji DB berat ke O8 tanpa melewatkan uji | checked | `check_roundtrip_base` (`ci.sh:144-157`) menolak env kecuali `KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE=1`, dan nilainya dicatat `roundtrip_base_history` sebelum satu-satunya pemanggilan `roundtrip.sh` (`ci.sh:577`). `heavy_test_plan` menolak rencana yang tidak setara `cargo test --workspace`; `rust-db` menjalankan target berat di `karat_citest`; uji DB yang dilewati menggagalkan run full M4+ | – |

### Lensa B: DDL dan schema (S12, S13)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| B1 | `escape_default` = port `frappe.db.escape` konektor mysqlclient (karakter `escape_string`, backtick, `%` → `%%`, falsy → `''`), dan DEFAULT literal di information_schema sama dengan golden Frappe | checked | `column.rs:118-137` sama dengan `mysqlclient.py:MariaDBDatabase.escape` 273-289. Golden 15 kasus escape (`'10%'`→`'10%%'`, backtick ganda, NUL, `\x1a`, Unicode) dan fase DDL p1-p4 (DEFAULT ber-kutip dan `%` tersimpan literal, bug MODIFY berulang upstream ditiru) lulus: `cargo test -p karat-db --test schema_db` 9/9. Sesi sqlx Karat tidak menambah `NO_BACKSLASH_ESCAPES` (`sites.rs:201-211`) | – |
| B2 | `validate_column_name` dipanggil sebelum setiap DDL yang membawa fieldname baru; sejak G2 `f66dcc9` memakai predikat CPython `\w` (`py_word_char`) dengan pesan persis | checked | ADD COLUMN: `table.rs` `build_for_alter_table` memanggil `validate_column_name` sebelum `add_column` (sama dengan `schema.py:build_for_alter_table`). MODIFY/ADD INDEX/ADD UNIQUE hanya untuk kolom yang sudah ada. `rename_column` tidak memvalidasi, sama dengan upstream `mysqlclient.py:314-326`; kewajiban M5-D10 b ada di pemanggil S16 (DEV-49), dibawa ke G3. Probe di Python oracle hidup (`docker exec`, kunci bersama): huruf matematis `𝐀b` diterima, `à` dan ZWNJ ditolak dengan karakter yang sama seperti `re.findall([\W])` | – |
| B3 | `sql_ddl` = padanan `commit()` (COMMIT, after-rollback dibuang, value_cache kosong, after-commit dijalankan) lalu DDL tanpa commit sesudahnya; BEGIN lagi sesudah DDL; urutan dan commit tengah tercatat | checked | `ddl.rs:30-48`: `commit_and_chain` (`tx.rs:259-275`) → `flush_after_commit` → DDL → BEGIN (berhasil maupun gagal), sama dengan `database.py:sql_ddl` 471-478 dan `commit` 1224-1244. Uji `updatedb_kt_customize_db` memeriksa Commit,Begin sebelum setiap ALTER. G2 memindah `clear_error_logs` ke `sql_ddl` (`f66dcc9`). Catatan eksotis: bila DDL gagal di tahap parse, BEGIN Karat meng-commit tulisan callback after-commit di antara commit dan DDL, sedangkan upstream me-rollback-nya; tidak ada pemanggil yang menyusun DDL tak valid | – |
| B4 | Tidak ada DDL di luar `sql_ddl` (uji grep `tidak_ada_ddl_di_luar_sql_ddl`) dan pemindainya benar-benar menangkap DDL | unchecked | HEAD bersih menurut grep lebar (create/alter/drop/truncate/rename/optimize/lock, unique/fulltext/or replace) di `crates/*/src` tanpa karat-difftest dan schema; hanya kode uji yang cocok. Tetapi pemindai punya titik buta: berhenti di `#[cfg(test)]` pertama dan regex-nya melewatkan beberapa bentuk DDL | G2B-2 |
| B5 | MDL dan kunci: DDL tidak menunggu kunci metadata yang dipegang transaksi Karat sendiri atau koneksi pool yang menganggur dalam transaksi; batas tunggu sama dengan upstream | checked | Satu Tx per request; `sql_ddl` meng-commit dulu. sqlx-core 0.9.1 (`pool/connection.rs:308-314`) melakukan ping saat koneksi kembali ke pool, jadi ROLLBACK tertunda terkirim. `lock_wait_timeout` tidak di-set di jalur request di kedua sisi (upstream hanya `migrate.py:236`). Catatan: `commit_and_chain` mengembalikan koneksi ke pool, jadi DDL bisa berjalan di koneksi pool lain (state sesi tidak terbawa); belum terlihat dari luar | – |
| B6 | `get_definition` golden (matriks 1.480, Link UUID, `DbColumn.get_definition` 73 kasus) dan aturan default Int/Check/decimal | unchecked | Golden matriks 1.480, 12 Link, 73 kolom, dan 32 `default_changed` lulus. Tetapi default Int/Check di luar i64 diklem (`cint_str` jenuh), padahal upstream `cint()` memakai int Python tanpa batas: Karat membuat kolom yang ditolak MariaDB di upstream | G2B-1 |
| B7 | `get_column_index`: index gabungan dilewati, `Column_name` BINARY, bukan FULLTEXT; index ganda/plain di `table_columns_description` | checked | `describe.rs:column_index` memakai `information_schema.STATISTICS` dengan `COLUMN_NAME = BINARY ?`, `SEQ_IN_INDEX=1`, `INDEX_TYPE != 'FULLTEXT'`, lalu menolak index yang punya `SEQ_IN_INDEX=2`; sama dengan `mysqlclient.py:420-448` (SHOW INDEX berinterpolasi diganti binding). Golden fase p3 lulus | – |
| B8 | `MariaDBTable.alter`: urutan empat ALTER, UPDATE nullability sebelum ALTER, ADD UNIQUE dengan bentrok nama, `alter_primary_key`, drop unique kolom yang dihapus dari meta | checked | `table.rs` `alter()` mengikuti `mariadb/schema.py:78-203`. Urutan klausa dalam satu ALTER berbeda (set Python) dan sudah didokumentasikan. `ddl_fase_sama_dengan_frappe` lulus | – |
| B9 | `run_alter`: 1062 → pesan unique dari `str(e).split("'")[-2]`, 1292 → "Incompatible Values", galat lain diteruskan | checked | `run_alter` menyusun `str(e)` MySQLdb `(1062, repr(pesan))` lalu split; 1292 lewat MsgPrint raise ValidationError, indikator merah, judul "Incompatible Values". `in_migrate` tidak berlaku di request. Golden e0-e7 dan uji updatedb (pesan persis 1062) lulus | – |
| B10 | `rename_column` dan `drop_columns` setara upstream | checked | `rename_column` = `mysqlclient.py:314-326` (CHANGE COLUMN dengan `column_type` lama, NOT NULL/DEFAULT hilang; kolom tidak ada → IndexError). `drop_columns` = `database.py:1523-1526`. Validasi fieldname baru rename menjadi tanggung jawab S16 (DEV-49), dibawa ke G3 | – |
| B11 | `trim_table`: kolom yatim, `dry_run`, drop lewat `sql_ddl` | checked | Seleksi kolom sama dengan `model/meta.py:trim_table` 1015-1038 (urutan tabel vs set upstream terdokumentasi); tabel tidak ada → ProgrammingError seperti TableMissingError. Uji `trim_table_kolom_yatim_db` lulus. Invalidasi cache sesudah drop hanya lokal proses: dicatat di G2B-3 | (G2B-3) |
| B12 | `updatedb`: Wrong doctype, Single dilewati, virtual, create D-4 S-META-10 tanpa DDL/commit, commit akhir dengan after-commit, invalidasi skema lintas proses | unchecked | Wrong doctype/Single/virtual/D-4/commit akhir sesuai `mysqlclient.py:492-508` dan teruji. Tetapi `announce_schema_change` hanya dijalankan di jalur sukses: bila ALTER pertama ter-commit lalu ALTER berikutnya gagal, proses Karat lain tetap memegang daftar kolom L1 lama. Upstream membuang `table_columns` lintas proses sebelum alter | G2B-3 |
| B13 | `validate_fields`: 31 pemeriksaan upstream, urutan dan pesan/kelas/judul persis, dibandingkan dengan oracle | checked | Urutan `doctype_validate.rs:1390-1480` = `doctype.py:1898-1938` (11 per-field + 12 di luar migrate + 8 pasca-loop = 31). `cargo test -p karat-doc --lib doctype_validate` 30/30: 116 kasus vs konstanta ORACLE dan sapuan 383 DocType. Lingkungan: di salinan sumber uji butuh symlink `var` (bukan cacat repo). `interfaces.md:453` masih menulis "30 pemeriksaan" (dokumen kecil) | – |
| B14 | Predikat Unicode CPython (`py_isalpha`/`isdigit`/`isalnum`/`py_word_char`) sama dengan Python oracle hidup untuk semua code point | checked | Python oracle hidup (kunci bersama): 3.14.8 / Unicode 16.0.0 = `PY_VERSION`/`PY_UNIDATA_VERSION`. sha256 `re.fullmatch(r'\w')` atas 0x110000 code point = `SHA256_WORD` di `karat-core/data/unicode_tables.rs:229`. `cargo test -p karat-core --lib pystr` 9/9. Konsolidasi tiga tabel (K-M5-27) hanya dinilai | – |
| B15 | Manifest `dir()` per controller lengkap (tanpa `dir_error`) dan asumsi DocType fixture/kustom = Document/NestedSet | checked | `cargo test -p karat-doc --test core_controllers` 12/12; manifest 0 `dir_error` sejak `c9968f3`. Controller `karat_fixtures` di oracle hanya berisi baris class, jadi asumsi kelas Document setara `dir()` upstream | – |

### Lensa C: timeline share/assign dan DEV-46 diperluas (S14, G1-fix-b)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| C1 | `frappe.share.add`/`set_permission`/`get_users`: izin per langkah (`validate_user_access` → `check_name` DEV-46 → `check_share_permission` → `get_share_name` → `int(value)`) sesuai share.py | checked | `timeline/share.rs:add/set_permission` dan `karat-doc/src/share.rs` mengikuti urutan `share.py` (cint untuk cek izin, int sesudah `get_share_name`; TypeError "multiple values" untuk `permission_to` doctype/name/user/everyone/flags). `get_users`: load tanpa cek lalu `has_permission` read. Banding baca oracle hidup vs Karat :19623 (API key, kunci bersama): SAMA | – |
| C2 | Controller DocShare: `validate_user`, `check_share_permission` (flag `ignore_share_permission`), `check_is_submittable`, cascade, `validate_share`; after_insert/on_trash Comment Shared/Unshared (T-1, T-2); penanda flag tidak bocor | checked | `karat-doc/src/docshare.rs` cocok dengan `docshare.py` 34-93. Penanda `IgnoreSharePermission` di `ctx.ext` dipulihkan pada Ok maupun Err, jadi tidak bocor. GET DocShare oleh `user_limited` 403 di kedua sisi | – |
| C3 | `assign_to.add`/`add_multiple`/`_add`: cek read per assignee, `validate_user_access`, duplikat, deskripsi kosong (T-14), DocShare untuk assignee tanpa read, `disable_document_sharing`, `follow_assigned_documents`, msgprint (T-3) | checked | `todo.rs:add` dan `assign_to.rs` mengikuti `assign_to.py:_add` 72-161 (args dimutasi di tempat; `is_endpoint_call`). Skenario `write/timeline/assign`, `assign_share`, `assign_bulk` lulus oracle vs Karat di jendela G2 | – |
| C4 | `remove`/`remove_multiple`/`close`/`set_status`: close hanya assignee dan name str, `set_status` (T-6), `assigned_to` dikosongkan, notifikasi CLOSE, `get()` LIMIT 5 (T-13) | checked | `todo.rs:set_status/set_status_inner` dan `get()` cocok dengan `assign_to.py` 221-258 dan 27-41. Probe Karat: close dengan name 0/false/0.0 → FrappeTypeError "should be of type str" (sama dengan pydantic), tanpa perubahan DB | – |
| C5 | Controller ToDo: pesan validate, on_update `add_assign_comment` + `update_in_reference` FOR UPDATE, `_assign` "" (T-16), on_trash Communication Link; ToDo REST dengan `reference_name` bukan str | checked | `todo.rs` cocok dengan `todo.py` 40-135. Probe `user_limited`: `reference_name` 0 lolos tanpa efek (falsy, sama dengan upstream); `reference_name` 24 pada Comment dinormalkan validasi Dynamic Link ke nama nyata, satu baris `_assign` (bukan mass-write; ToDo tidak memeriksa izin dokumen rujukan, desain upstream) | – |
| C6 | Notification Log lewat antrean: `enqueue_after_commit`, dedupe users, user job, `_get_user_ids` email IN (T-12), `is_notifications_enabled`, `for_user != from_user` (T-15), gerbang email v16 | checked | `collab/notification.rs` dan `notification_log.rs` cocok dengan `notification_log.py` 133-198 dan `notification_settings.py` 41-100. JobEnvelope membawa `ctx.user` (`karat-core/src/jobs.rs:509`) | – |
| C7 | Hook izin collab: Document Follow, Tag Link PQC, Communication dan Workflow Action PQC; kebocoran list lintas user | checked | `karat-perm/src/hooks/collab.rs` cocok dengan upstream. Banding baca oracle hidup vs Karat (25 permintaan, `user_limited` dan `user_perm`): list Document Follow, Tag Link, Communication (+`get_count`), Workflow Action, Notification Log, ToDo (list, GET 403/200, `get_count`), KT Timeline: semua SAMA | – |
| C8 | Method `document_follow` (`update_follow`, `follow_document`, `unfollow_document`) dan `follow_created_documents` | unchecked | `follow.rs:follow_document` dan `lifecycle.rs:insert` cocok. Tetapi `unfollow_document` tanpa anotasi: Karat mengubah argumen JSON bukan string menjadi teks (`arg_text`), sedangkan upstream meneruskan int ke `get_all`; beda terlihat ini tidak terdaftar | G2C-1 |
| C9 | `notify_change` realtime: key_map penuh, penyaring `may_mention` (sisanya D-4), room dokumen after_commit; event notification ke room user `for_user` | checked | `comment.rs` cocok dengan `comment.py notify_change` (Comment tipe "Comment" tetap D-4 sampai S19). `notification_log.rs:after_insert` publish `notification` {} ke `for_user` AfterCommit. `desk/realtime/*` lulus 3/3 di W4/W5 | – |
| C10 | DEV-46 di `assign_to`: `remove`/`remove_multiple` (`name_comparable`), `close` (tipe str), `add`/`add_multiple` dengan name int | checked | `remove_one`/`remove_multiple` memakai `name_comparable` (name 0.0 → "KT Timeline 0 not found"). `add` tidak berpagar (`todo.rs:add` mengikat `Value::Int`), tetapi `ToDo.reference_name = str(name)` gagal validasi Dynamic Link sebelum `set_assigned_to`: 417 LinkValidationError, rollback, respons identik dengan upstream. Prinsip K1 "tanpa query" tidak harfiah, tetapi tanpa efek (bagian 4.4) | – |
| C11 | DEV-46 `remove_attach` (K-M5-23) dan `get_open_count` (S7) | checked | `file_api.rs:remove_attach` meneruskan fid int/bool/float ke `delete_doc` (`name_comparable`); `write/file/remove_attach_non_str` lulus oracle vs Karat di G2. Uji yang gagal bila pagar `get_open_count` dicabut masih belum ada (A4 sisa review G1, pemilik ditentukan ORCH): bukan temuan baru | – |
| C12 | DEV-46 `share.add`/`set_permission` (`check_name`) termasuk float/bool; `get_users` name str | checked | `check_name` sesudah `validate_user_access`; probe `set_permission` KT Owned name 1.0/0.0/true → DoesNotExistError (registry memaksa float/bool ke int seperti pydantic lax, lalu pagar DEV-46). Baris DEV-46 (`deviations.md:62`) menyebut lokasi beserta ujinya | – |
| C13 | `get_notification_info`: cache per user, invalidasi, tanpa kebocoran lintas user | checked | Field hash = user sesi. `clear_user_cache_now` kini memanggil `hdel_names` `notification_count:<grup>`; `clear_doctype_notifications` menghapus kunci tanpa melihat langganan (lebih segar, dicatat di komentar) | – |
| C14 | Cakupan skenario T-1..T-18 bagian S14 dan skenario realtime timeline | unchecked | T-1, T-2, T-3, T-6, T-12..T-16 punya langkah di `write/timeline/*`. `desk/realtime/timeline_assign_events` langkah 3 memasang `forbid: notification` di socket `user_limited` padahal notifikasi self-assign menuju room Administrator (dan T-12 membuat Administrator tidak pernah dapat Notification Log); langkah 2 `require notification` tanpa match bisa dipenuhi notifikasi ASSIGN langkah 1 yang terlambat | G2C-2 |
| C15 | Registri/dokumen: baris DEV-46 (hunk S14, K-M5-23), S-PERM-01, `interfaces.md` bagian 10, permintaan lintas tahap handoff-s14 | checked | DEV-46 memuat `remove_attach`, `share check_name`, `assign_to remove_one` beserta uji DB. S-PERM-01 menyebut kondisi Communication/Workflow Action yang di-port (`stubs.md:108`). Permintaan `clear_user_cache` dan komentar `doc_events` sudah ditangani. Celah registri `unfollow_document`: G2C-1 | – |

### Lensa D: izin dan invalidasi cache (S15, G1-fix)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| D1 | Permission Manager 8 method: gerbang only_for System Manager, tipe argumen, NOT_ALLOWED, filter `get_roles_and_doctypes`/`get_permissions` | checked | `permission_manager.rs:401-731` cocok dengan `permission_manager.py:29-201`. Oracle hidup vs Karat :19624: `user_limited` 403/403 untuk empat method PM dan method baca terkait; `user_sysmgr` SAME untuk `get_roles_and_doctypes`, `get_permissions`, `get_users_with_role`, `get_standard_permissions`, `role_query` (`get_permissions` KT Simple hanya beda urutan `linked_doctypes`, set Python). `update` tidak mengantre after_commit `clear_cache`, tetapi `clear_doctype_cache` berulang sesudah commit/rollback, jadi efeknya setara | – |
| D2 | `permissions.py`: `setup_custom_perms`, `copy_perms`, `add_permission`, `update_permission_property`, `reset_perms`, `remove_permission` | checked | `perm_admin.rs:36-265` vs `permissions.py:674-762` dan `permission_manager.py:162-183`: urutan, filter `if_owner=0`, aturan terbaru (J10), "There must be atleast one permission rule." (J11), `delete_notification_count_for`, dan cek create sama. `write/perm_manager` lulus OE vs Karat (handoff-s15, W G2) | – |
| D3 | `validate_permissions` pesan persis + J9-J11 | checked | `perm_admin.rs:310-470` vs `doctype.py:1970-2093`: teks dan urutan cek cocok, termasuk bug teks upstream. J9 ditiru. Beda teoretis `check_double` dengan cint (permlevel NULL vs 0) tidak terjangkau karena kolom NOT NULL | – |
| D4 | Custom DocPerm controller: on_update `clear_doctype_cache(parent)`, parent kosong → `clear_site_cache`, perm_log; jalur REST/set_value/delete | checked | `custom_docperm.rs:83-101` = `custom_docperm.py:37-41` dan `cache_manager.py:clear_cache` 297-339. `PERSISTENT_CACHE_KEYS` mengecualikan `karat:jobs:*`/`karat:sched:*`. DELETE langsung tanpa pembuangan meta sama dengan upstream | – |
| D5 | Invalidasi sebelum/sesudah commit dan rollback (jendela racun cache) | unchecked | Pengulangan sesudah commit (`cache.rs:275-300`, `after_commit.rs:229`) tidak menutup jendela. Proses B yang read view transaksinya mendahului commit A dan memanggil `get_meta` sesudah invalidasi tiba tetap menyimpan meta basi di L1 (stamp `lib.rs:55` baru, data `loader.rs:24` dari read view lama). Terbukti di dua proses Karat pribadi | G2D-1 |
| D6 | Revoke di proses lain (`perm_two_appstate`), `clear_permissions_cache` → cache user | unchecked | `clear_permissions_cache` (`perm_admin.rs:257-262`) = `doctype.py:1961-1967`. Kasus `perm_two_appstate.rs:470-582` hanya berurutan tanpa beban serentak, jadi race D5 tidak tertangkap. Dengan 4 thread beban di B, revoke `read` lewat `PM.update` di A tetap 200 di B selama > 70 detik (1/1, 2/10, 1/10 percobaan) | G2D-1 |
| D7 | `get_perm_info` dan metode baca User (U5 K5) | checked | `user_read.rs` vs `user.py:1075-1238`, `1619-1623`: `get_perm_info`/`get_all_roles` tanpa cek (K5 ditiru, SAME 200/200), `get_email_awaiting` dan `get_module_profile` 403/403, sort code point | – |
| D8 | User Permission baca: `get_user_permission_list`, `check_applicable_doc_perm` | checked | `misc/user_permission.rs` vs `user_permission.py:201-286`: only_for System Manager, LIMIT/OFFSET cint, LIKE empat kolom; SAME sebagai `user_sysmgr` | – |
| D9 | `linked_with.get_linked_doctypes` cache (kunci, invalidasi) | checked | `linked_doctypes` ada di `DOCTYPE_CACHE_KEYS` (`karat-meta/src/cache.rs:37`), dibuang per `clear_doctype_cache` seperti upstream; varian tanpa ignore_user_permissions hanya dibuang `clear_cache` penuh (sama). Basi karena Custom Field Link di DocType lain = paritas milik S16 | – |
| D10 | `role_query`, `get_applicable_for_doctype_list` (escape, izin, irisan) | checked | `queries.rs:341-450` vs `role.py:158-171` dan `user_permission.py:168-188`: `run_list` dengan filter list, irisan J13 lewat `py_slice_bounds`, `txt.lower() in d.lower()`, sort code point. `search_link` `role_query` SAME | – |
| D11 | R0A-2 mask di filter/or_filters/order_by/group_by/agregat dan jalur lain (`group_by_count`, `search_link`, `get_count`, `get_value`, distinct, sort default) | unchecked | Jalur eksplisit tertutup di Karat :19624 (group_by_count, aggregate count, filter `search_link`, filter/order_by huruf besar, fungsi string, child langsung, LOCATE/MAX ditolak). Dua celah: DISTINCT atas field ber-mask tetap menjadi oracle kesamaan nilai (G2D-2); sort default meta `sort_field` ber-mask tidak dicek (`order.rs:271`) sehingga urutan bocor, sedangkan `search_link` yang mengirim `sort_field` eksplisit ditolak 403 (G2D-3) | G2D-2, G2D-3 |
| D12 | DEV-45 registri dan skenario `mask_filter` | checked | `deviations.md:61` DEV-45 memuat filter, or_filters, order_by, group_by, alias, argumen fungsi; 19 langkah DEV-45 di `read/perm/mask_filter.yaml` dan 7 kontrol sesuai. Teks belum menyebut DISTINCT dan sort default | (G2D-2, G2D-3) |
| D13 | zxcvbn casing Unicode CPython (G1D-1) | checked | 18 sandi Unicode sulit (titlecase, Mtavruli, İ, sigma akhir, ligatur, ẞ, Cherokee, huruf berlingkar, fullwidth, U+0345, angka Romawi, Adlam, Ⴀ) Guest `test_password_strength` ke oracle hidup dan Karat: 18/18 SAME | – |
| D14 | Batas int orjson dan repr float satu implementasi (G1D-2, G1D-3) | checked | `py_float_repr` di `karat-zxcvbn/pyval.rs:251` dan `karat-core/pyrepr.rs:193` mendelegasi ke `karat_core::json::py_float_repr`; `rate_limiter.rs:36` ikut (`f66dcc9`); `js_number` realtime memakai `shortest_digits`. `password_strength` 48 langkah lulus di G2 | – |
| D15 | `find_by_credentials` Unicode (Karat tidak lebih longgar) | checked | `user.rs:258-286` `trim()`+`to_lowercase()` vs `user.py:1004-1034` `strip()`+`lower()`: trim Rust membuang subset dari strip CPython (beda hanya U+001C-U+001F), jadi Karat fail-closed. Isu 2 G1-fix (DEV atau M7) masih terbuka di ORCH | – |

### Lensa E: Error Log, global search, Settings (S9)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| E1 | `log_error` penulis tunggal: semua penulis tabError Log lewat `karat_doc::error_log::log_error_with` | checked | Penulis hanya `log_error_with`/`log_error` dari bulk, attach, desktop_page, desk_views, snapshot pipeline, job worker, dan scheduler. SQL langsung ke tabError Log hanya di blok uji dan `get_fingerprint_stats`/TRUNCATE. Urutan `execute_job` (rollback, `log_error`, commit; retry habis tanpa commit) sama dengan `background_jobs.py:execute_job` 285-384 | – |
| E2 | `log_error_with`: title/message tukar, method/reference_*, defer bila `flags.read_only`/`defer_insert`/transaksi read-only, nilai balik | checked | `error_log.rs:268-334` = `utils/error.py:log_error` 36-104. `in_read_only_transaction` upstream hanya dipasang `setup_read_only_mode` (S-HTTP-05) dan frappe/flow, jadi tidak ada jalur M5 yang hilang | – |
| E3 | Snapshot 5xx: selalu defer ke `insert_queue_for_Error Log`, status ≥ 500 atau developer_mode, bentuk record | checked | `pipeline.rs:1052-1062` = `app.py:handle_exception` 431-432. Karat r25: 500 menghasilkan satu record di antrean dengan urutan kunci = idx DocField Error Log oracle. Redis mati: tabError Log 0 dan 15 log "Error while inserting deferred Error Log record" (satu per key, tiruan `deferred_insert.py:insert_record`) | – |
| E4 | `skip_error_log`: AuthenticationError, CSRFTokenError, SecurityException, InReadOnlyMode + turunan | checked | `exceptions.py` 34, 84, 225, 266; turunan InvalidAuthorization*(CSRFTokenError). `karat-core error.rs:121-123` memberi induk CSRFTokenError dan `skip_error_log` memakai `is_a`. Satu-satunya kelas lain (`DiscoveryCacheUnavailable`) milik API v2 discovery yang tidak di-port | – |
| E5 | Error Log onload: seen + commit di GET, tidak bila `flags.read_only`, `update_modified=0` | checked | `error_log.rs:76-94` = `ErrorLog.onload`; getdoc v16 memeriksa izin sebelum `run_onload`. `write/jobs/error_log_seen` 10/10 OE (handoff-s09) | – |
| E6 | `clear_error_logs`: only_for System Manager lalu TRUNCATE lewat `sql_ddl` | checked | `misc/error_log.rs:31-40` = `error_log.py:clear_error_logs`; `sql_ddl` commit + flush after-commit lalu DDL dan BEGIN. `write/jobs/error_log_clear` (reset) lulus di jendela G2 | – |
| E7 | `get_fingerprint_stats`: query 30 hari, `Cache-Control` `private,max-age=300` hanya GET | checked | Query sama; `http_cache` (`utils/caching.py:212-255`) hanya GET. Karat r25: GET `private,max-age=300`, POST `no-store,...` (setdefault `process_response`) | – |
| E8 | `update_global_search`: LPUSH sebelum commit, fallback `sync_value` bila Redis tidak terjangkau, kondisi lewati | checked | `lifecycle.rs:523-524` sesudah `notify_update` dan sebelum `save_version` (= `document.py:1788-1795`). Fallback diuji di Karat r25 dengan `redis_cache` diarahkan ke port tertutup: POST ToDo 200 dan `__global_search` langsung terisi. `write/global_search/sync` lulus 3/3 di jendela G2 | – |
| E9 | `sync_global_search` (RPOP batch 1000, dedup OrderedDict) dan `rebuild_for_doctype` | checked | `global_search.rs:376-400` = `sync_global_search`/`_get_deduped_search_item_values` (serde_json `preserve_order`). `rebuild_for_doctype`: Single dilewati, child → parent, DELETE per doctype, filter, duplikasi child per table field ditiru | – |
| E10 | `delete_for_document` | checked | `delete.rs` (sejak M3) = `global_search.py:delete_for_document` dan `delete_doc.py:233` | – |
| E11 | System Settings Ported: validate dan on_update | unchecked | Urutan validate dan on_update sama dengan `system_settings.py`; `set_default`/`add_default` cocok. Tetapi `validate_user_pass_login` membaca `LDAP Settings.enabled` mentah dari tabSingles (`'0'` teks) dan memakai truthiness Python tanpa cast | G2E-1 |
| E12 | Website Settings Ported: `validate_top_bar_items`/`footer_items`, home_page (D-4), google settings, redirects subset, on_update clear_cache | unchecked | `validate_google_settings` membaca `Google Settings.enable` mentah (`'0'` teks truthy): G2E-1. `validate_items` memakai kecocokan persis, padahal upstream `Document.get(table, {'label': v})` lewat `_filter` memperlakukan nilai berawalan `^` sebagai startswith: G2E-2. home_page/redirect di luar subset D-4 tercatat S-HTTP-24 | G2E-1, G2E-2 |
| E13 | W4 MyISAM bergerbang | checked | `dbdiff.rs:384-409` `MyisamMode` bawaan Gate; `ci.sh`/`difftest.sh` tidak memasang `DIFFTEST_MYISAM`. Oracle punya tepat 3 tabel MyISAM. Aturan dbdiff tabError Log (DEV-37) membandingkan method, reference_*, seen, owner, dan sisa metadata. Run G2 0 selisih MyISAM | – |
| E14 | DEV-37 diperluas dan metadata `http_request`/`background_job` | checked | `metadata()` `error_log.rs:171-223` = `get_error_metadata`. Baris DEV-37 (`deviations.md:54`) mencantumkan event null, is_async true, job_name/queue, fingerprint md5 + judul eksplisit, perluasan S10/S11. Catatan fingerprint snapshot di bagian 4.4 | – |
| E15 | Error Log validate/`clear_old_logs` dan registri (S-HTTP-12, S-DOC-08/12/17, S-DESK-05, S-HTTP-24) | checked | validate = `str()` + pindah method > 140 code point; `clear_old_logs` DELETE creation < NOW()-INTERVAL. S-HTTP-12 dihapus (ADR 0003:205), S-DOC-08 menyebut global search nyata, S-HTTP-24 (`stubs.md:58`) mendaftar empat lokasi yang cocok dengan komentar STUB | – |

## 2. Temuan mentah per lensa

Ditulis dari laporan reviewer. Severity di sini usulan reviewer; putusan dan severity akhir ada di bagian 3. Bukti
lengkap ada di scratch reviewer (`progress.md` per lensa).

### Lensa A

**G2A-1** (butir A1; usulan minor, correctness; tanpa verifikasi tulis). Worker meng-ack job sebelum menjalankan
antrean after-commit dari commit terakhirnya, sehingga `enqueue_after_commit` anak dan invalidasi bisa hilang permanen.
Path: `crates/karat-jobs/src/worker.rs:168-178`, `:375-387`, `crates/karat-jobs/src/execute.rs:136-152`. Upstream:
`frappe/database/database.py:Database.commit` (1224-1244) menjalankan
`run_after_transaction_callbacks(self.after_commit)` di dalam `frappe.db.commit(chain=True)` milik `execute_job`, dan RQ
baru menandai job finished (`handle_job_success`) sesudah `execute_job` kembali; anak sudah didorong sebelum induk
di-ack. Bukti: `worker.rs:168` memanggil `sq.finish` (`finish.lua`: ZREM started, status finished/failed, HDEL
`lease_token`), baru `worker.rs:177-178` `jobs_bridge::run_after_commit` menjalankan item siap dari commit akhir
`execute.rs:137`; dok modul `worker.rs:8` menyatakannya sengaja. Saat shutdown hangat grace habis, `worker.rs:384`
`tasks.abort_all()` membatalkan task di await mana pun, termasuk di dalam `run_after_commit` sesudah ack. Karena job
sudah finished dan `lease_token` terhapus, reaper (`reap.lua` hanya status started) tidak menjalankannya lagi. Hal yang
sama terjadi bila proses mati atau push Redis gagal di antara ack dan push. DEV-47 (`deviations.md:63`) menjanjikan
at-least-once tanpa menyebut pengecualian ini. Reviewer menilai `delete_bulk`/`_bulk_action` aman karena flush per
commit tengah (dikoreksi verifikator, bagian 3). Saran: jalankan antrean after-commit Ctx job sebelum `finish`, di dalam
cakupan heartbeat (pindahkan `run_after_commit` ke future yang di-select bersama tick, atau perpanjang lease selama
after-commit), supaya crash sebelum ack membuat reaper mengulang induk. Bila urutan sekarang dipertahankan, tulis
pengecualiannya di DEV-47 (item after-commit commit terakhir at-most-once) dan di dok modul worker.

**G2A-2** (butir A7; usulan minor, correctness; tanpa verifikasi tulis). Jalur ulang deadlock/lock wait `execute_job`
membuang item AfterRollback (undo berkas, invalidasi cache) dari percobaan yang gagal. Path:
`crates/karat-jobs/src/execute.rs:154-161`, `crates/karat-core/src/tx.rs:279-291`,
`crates/karat-core/src/after_commit.rs:197-201`. Upstream: `frappe/utils/background_jobs.py:execute_job`, cabang
`except (InternalError, QueryDeadlockError, QueryTimeoutError, RetryBackgroundJobError)`:
`frappe.db.rollback(chain=True)` lebih dulu, dan `database.py:Database.rollback` (1260-1279) langsung menjalankan
`after_rollback` (`File.on_rollback` `file.py:143`, `cache_manager.py:144`, `document.py:2212` unlock); baru sesudahnya
`frappe.destroy()`, sleep, dan `execute_job(retry+1)`. Bukti: `execute.rs:154-161` memanggil `rollback` lalu
`drop(ctx)`; `rollback_and_chain` hanya memindah `pending_rollback` ke `ready` tanpa menjalankannya, dan jalur ulang
tidak pernah memanggil runner sebelum `drop(ctx)`. Pendaftar AfterRollback di HEAD: `karat-doc/src/file/ops.rs:751`,
`file/private.rs:53`, `karat-doc/src/single.rs:88`, `karat-meta/src/cache.rs:299`. Cabang retry habis dan galat umum
aman karena item `ready` ikut dijalankan. Laten: handler terdaftar menangkap galat per dokumen atau di `execute()`. Akan
terjangkau begitu handler job gelombang 3 (S16 `clear_doctype_cache` di jalur tulis, K-M5-24; S17; S20) meloloskan
QueryDeadlockError/QueryTimeoutError sesudah mendaftarkan AfterRollback; akibatnya berkas pindahan tertinggal di lokasi
baru sementara DB kembali, atau cache meta berisi nilai transaksi yang di-rollback. Saran: di cabang ulang jalankan item
siap sesudah rollback dan sebelum `drop(ctx)` (`jobs_bridge::run_after_commit(state, &mut ctx)` atau runner khusus
after-rollback), ditambah uji `execute` dengan `retry_unit` 1 ms.

**G2A-3** (butir A6; usulan minor, correctness; butuh verifikasi tulis). Push `enqueue_after_commit` yang gagal sesudah
commit hanya dicatat di log proses, sedangkan upstream menulis Error Log deferred "Failed to run after transaction
callback". Path: `crates/karat-http/src/after_commit_jobs.rs:24-40`, `crates/karat-http/src/after_commit.rs:111-150`.
Upstream: `frappe/database/database.py:run_after_transaction_callbacks` (1246-1258) `except Exception:
frappe.log_error("Failed to run after transaction callback", defer_insert=True)` untuk setiap callback after_commit
yang gagal, termasuk `enqueue_call` dari `enqueue(enqueue_after_commit=True)`; isi sama di container oracle (dibaca
saja). Bukti: `after_commit_jobs.rs:35-37` hanya `tracing::error!` lalu return; `grep 'Failed to run after transaction
callback'` di `crates/` dan `docs/` kosong. Jalur ini terjangkau sejak S10: `run_enqueue` memeriksa `_check_queue_size`
(LLEN) saat dipanggil, sedangkan RPUSH/EVAL `enqueue.lua` baru dijalankan sesudah commit. Redis antrean yang menolak
tulis atau putus di antaranya membuat job dibuang diam-diam; upstream juga membuangnya tetapi meninggalkan Error Log.
DEV-29 hanya menyebut callback in-process (`File._delete_file_on_disk`), bukan lengan Enqueue, dan perilaku ini
bertentangan dengan M5-D9 b ("Redis antrean tidak terjangkau = galat, bukan fail-open"). Repro yang diusulkan reviewer
memakai Redis OOM (`maxmemory` + `noeviction`; dikoreksi verifikator). Saran: di `push_after_commit`, dan sebaiknya di
runner after_commit untuk semua lengan yang gagal, panggil penulis Error Log deferred (`karat_doc::error_log::log_error`
dengan `defer_insert`, title "Failed to run after transaction callback"); bila tidak ditiru di M5, perluas teks DEV-29
ke lengan `AfterCommit::Enqueue`.

Catatan reviewer A tanpa nomor temuan: isu `scheduled_job_type_stop` (S11) sudah berpemilik di laporan G2 dan tidak
dicatat ulang. Hipotesis S10 bahwa celah fork RQ menjadi penyebab "basi tanpa galat tunggu" gugur: RQ 2.6.1
`Execution.create` menambah `rq:wip` di proses induk sebelum fork (`executions.py:70-77`), celah BLPOP→wip hanya
beberapa ms dan tertutup `JOBS_IDLE_GAP` 200 ms, sehingga penyebabnya ada di tempat lain; probe Karat atomik dan sisi
oracle basi memberi FAIL, bukan lulus palsu. Beda kecil yang tidak dilaporkan: `truncate.lua` tidak membersihkan entri
kedaluwarsa sebelum ZRANGE (RQ `get_job_ids cleanup=True`), sedangkan `finish.lua` sudah ZREMRANGEBYSCORE.

### Lensa B

**G2B-1** (butir B6; usulan minor, correctness; tanpa verifikasi tulis). Default Int/Check di luar i64 diklem ke
9223372036854775807, padahal upstream memakai int Python tanpa batas sehingga MariaDB menolak DDL-nya (1067). Path:
`crates/karat-db/src/schema/column.rs:183`, `:270`, `crates/karat-core/src/pystr.rs:182`. Upstream:
`frappe/database/schema.py:DbColumn.get_definition` (`default = cint(self.default)` lalu `f" DEFAULT {default}"`),
`DbColumn.default_changed` (`cint(cur_default) != cint(new_default)`), `frappe/utils/data.py:cint` 1166-1192. Bukti:
probe di salinan sumber HEAD (`ColumnSpec::definition(false)`): Int length 15 default `'99999999999999999999'` dan
`'1e19'` menjadi `bigint(20) NOT NULL DEFAULT 9223372036854775807`; Check default negatif besar menjadi
`-9223372036854775808`. Python oracle hidup: `cint('99999999999999999999')` = 99999999999999999999, `cint('1e19')` =
`10000000000000000000`. MariaDB 11.8 (DB pribadi `karat_m5r22`, tabel probe lalu di-DROP): `ADD COLUMN ... DEFAULT
99999999999999999999` dan `... DEFAULT 10000000000000000000` → ERROR 1067; `DEFAULT 9223372036854775807` berhasil.
Penyebab: `sql_default` lewat `cint_opt` → `cint_str` yang jenuh (`f.trunc() as i64`). `default_changed` mengklem kedua
sisi, jadi 9223372036854775808 vs DB ...807 dianggap tidak berubah. Laten untuk S16: belum ada endpoint HTTP yang
memanggil `updatedb`. Saran: pakai `cint_str_big` (PyInt) di `sql_default` dan cabang Int/Check `default_changed`, tulis
teks desimal kanonis apa adanya, dan tambah golden `get_definition` default besar dari OE.

**G2B-2** (butir B4; usulan minor, harness-false-pass; tanpa verifikasi tulis). Pemindai "tidak ada DDL di luar
`sql_ddl`" buta sesudah `#[cfg(test)]` pertama, dan regex-nya melewatkan CREATE UNIQUE/FULLTEXT INDEX, CREATE OR
REPLACE, OPTIMIZE, dan truncate tanpa backtick. Path: `crates/karat-db/src/schema/ddl.rs:71`, `:101`, `:106`, dengan
contoh kode produksi sesudah `#[cfg(test)]` di `crates/karat-desk/src/misc/notifications.rs:1164` dan
`crates/karat-desk/src/search/translate.rs:143`. Rujukan: syarat selesai S12 (plan bagian 3.2: "tidak ada DDL di luar
`sql_ddl` (uji grep)"), M5-D10 b; padanan upstream `database.py:check_implicit_commit`. Bukti: `ddl.rs:101`
`src.split("#[cfg(test)]").next()` hanya memindai teks sebelum atribut pertama di berkas;
`notifications.rs` punya `#[cfg(test)] mod` di 1058 lalu `pub fn register` produksi di 1164, dan `translate.rs` punya
`#[cfg(test)] pub fn from_pairs` di 110 lalu `async fn user_translations` di 143. Regex `ddl.rs:71-73` (diuji dengan
Python re) menolak 'CREATE UNIQUE INDEX', 'create or replace table', 'OPTIMIZE TABLE', 'truncate tabX', 'LOCK TABLES',
'create fulltext index', dan 'alter ignore table'. Seluruh `karat-db/src/schema/` juga dikecualikan, termasuk `table.rs`
yang mengeksekusi SQL sendiri. HEAD saat ini bersih. Saran: buang hanya isi blok `#[cfg(test)] mod { }` (atau rentang
item ber-`#[cfg(test)]` dengan penghitung kurung kurawal), perluas pola (`create (or replace)?
(unique|fulltext|spatial)? (temporary)? (table|index|sequence|database|view|user)`, `alter (online|ignore)? table`,
`(optimize|analyze|repair) table`, `truncate (table)?`, `lock tables`), persempit pengecualian modul ke `ddl.rs` dan
berkas yang hanya menyusun teks, dan tambah uji negatif.

**G2B-3** (butir B12; usulan minor, robustness; tanpa verifikasi tulis). Perubahan skema tidak diumumkan ke proses Karat
lain pada `trim_table` (drop sukses) dan pada `updatedb` yang gagal sesudah DDL pertama ter-commit; L1 `table_columns`
tetap basi. Path: `crates/karat-meta/src/schema.rs:138`, `:272`, `:273`, `:280`, `:340`. Upstream:
`frappe/database/schema.py:DBTable.sync` baris 52 (`frappe.client_cache.delete_value(f"table_columns::...")` sebelum
alter), `frappe/model/meta.py:trim_table` 1034-1036, `frappe/utils/redis_wrapper.py:ClientCache.delete_value` 645-649
(salinan lokal proses lain dibuang lewat client-side tracking; TTL lokal 10 menit),
`custom/doctype/customize_form/customize_form.py:trim_table` 679-689 (tanpa `clear_cache`). Bukti:
`delete_table_columns` (`:138`) hanya membuang L1 proses ini; `updatedb` `:273` `table.alter(ctx).await?` keluar lebih
dulu bila ALTER mana pun gagal, sehingga `announce_schema_change` di `:280` hanya terjadi di jalur sukses; `trim_table`
(`:340-343`) tidak mengumumkan. Kegagalan sebagian deterministik di DB pribadi: fieldname 60 karakter lolos validasi,
ADD COLUMN berhasil, lalu ADD INDEX `<60 karakter>_index` → ERROR 1059. Saran: panggil `announce_schema_change` sesudah
`drop_columns` di `trim_table` dan di jalur galat `updatedb` bila sudah ada DDL yang dijalankan, ditambah uji DB epoch
Meta naik.

Catatan reviewer B tanpa nomor temuan: ketiga temuan laten untuk S16 dan tidak ada yang blocker.
`get_not_null_defaults('Table MultiSelect')` Karat None vs upstream '' tidak terjangkau (field tabel tanpa kolom).
`interfaces.md:453` masih "30 pemeriksaan" (implementasi 31). `rename_column` tanpa `validate_column_name` sama dengan
upstream; kewajibannya di pemanggil S16 (DEV-49). Edge `sql_ddl` saat DDL gagal parse dan DDL di koneksi pool lain
(B3, B5). Sisa pembersihan di bagian 5.

### Lensa C

**G2C-1** (butir C8; usulan minor, registry-docs; butuh verifikasi tulis). `unfollow_document`: argumen tanpa anotasi
distringkan Karat, sehingga beda terlihat dari oracle (doctype/doc_name int) tidak terdaftar. Path:
`crates/karat-desk/src/timeline/follow.rs:18`, `:79`, `:101`, `docs/deviations.md:62`. Upstream:
`frappe/desk/form/document_follow.py:83-100` (`def unfollow_document(doctype, doc_name)` tanpa anotasi;
`_unfollow_document` memakai `frappe.get_all('Document Follow', filters={...}, limit=1)` lalu `delete_doc(force=True)`
dan toast "Un-following document {0}"). Bukti: Karat mendaftarkan doctype/doc_name sebagai `ParamType::Any`, lalu
`arg_text` (`follow.rs:18-25`) mengubah JSON bukan string menjadi teks; komentarnya mengira Python juga begitu. Upstream
meneruskan int ke filter `get_all` dan pypika menulis `= 0` tanpa kutip, sehingga MariaDB membandingkan varchar secara
numerik. Probe Karat pribadi (`user_follow`): `{"doctype":0,"doc_name":0}` → `{"message":false}`, tabDocument Follow
tetap 1 baris. Menurut source, oracle menemukan `kt5-follow-1`, menghapusnya, dan menjawab true. Cakupan hanya Document
Follow milik user sesi (filter user), jadi bukan kebocoran lintas user, tetapi beda respons dan DB tidak ada di DEV-46
maupun `write/timeline/follow` (yang hanya memakai nama teks). Saran: (a) daftarkan ke DEV-46 (lokasi
`timeline/follow.rs:unfollow_document`, langkah OE ber-`deviation: DEV-46`) dan perbaiki komentar `arg_text`; atau
(b) tiru tipe Python dengan `name_comparable` eksplisit dan catat pilihan fail-safe di DEV-46.

**G2C-2** (butir C14; usulan minor, harness-false-pass; tanpa verifikasi tulis). `desk/realtime/timeline_assign_events`:
langkah `forbid` self-assign dan `require` notification CLOSE tidak menguji yang diklaim. Path:
`scenarios/desk/realtime/timeline_assign_events.yaml:39`, `:53`, `crates/karat-difftest/src/sio.rs:794`, `:819`.
Upstream: `frappe/desk/form/assign_to.py:notify_assignment` (self-assign keluar), `notification_log.py:_get_user_ids`
(email IN users; "Administrator" tidak pernah cocok, T-12), `NotificationLog.after_insert` publish ke room
`user:<for_user>`. Bukti: langkah 3 (baris 53-65) memasang `forbid: [notification]` di socket `user_limited`, padahal
notifikasi self-assign Administrator, kalaupun terbit, menuju room Administrator, dan menurut T-12 Administrator tidak
pernah mendapat Notification Log. Jadi regresi T-15 tidak tertangkap. Langkah 2 (baris 39-50) `require: [notification]`
tanpa match, padahal payload selalu `{}` sehingga ASSIGN dan CLOSE tidak bisa dibedakan. Runner membuka socket baru per
langkah dan menghitung event sesudah pemicu (`sio.rs:794`); langkah 1 boleh berhenti dini begitu `docinfo_update` tiba
dan senyap (`sio.rs:819`), sehingga notifikasi ASSIGN langkah 1 dari job worker bisa baru tiba di jendela langkah 2.
Hasilnya bergantung waktu worker: lulus palsu atau flake hitungan event. Saran: langkah 3 self-assign oleh
`user_limited` di socket `user_limited` (atau buang klaim self-assign dan serahkan T-15 ke db_check
`write/timeline/assign`); langkah 1 mengonsumsi notifikasi ASSIGN; langkah 2 ditambah db_check tabNotification Log
subject `LIKE 'Your assignment%'` dengan settle.

Catatan reviewer C tanpa nomor temuan (dirutekan di bagian 4.4): K1 "tanpa query" tidak harfiah di `todo.rs:add` untuk
name int (tanpa efek di fixture); subjek Notification Log mengabaikan `assigned_user.language`;
`clear_doctype_notifications` menghapus kunci tanpa melihat langganan (lebih segar, terdokumentasi); A4 sisa dan runner
`DIFFTEST_ORACLE_SOCKETIO` tetap isu terbuka G2. Lingkungan: reviewer menjalankan `karat-env.sh` dengan `FORCE=1` untuk
DB baru (lihat bagian 4.4).

### Lensa D

**G2D-1** (butir D5, D6; usulan **major**, security; tanpa verifikasi tulis). Revoke izin (Custom DocPerm lewat
Permission Manager) tidak berlaku di proses Karat lain: L1 meta menyimpan meta basi dari read view transaksi lama
sesudah invalidasi sesudah-commit diterima. Path: `crates/karat-meta/src/lib.rs`, `loader.rs`, `cache.rs`,
`crates/karat-auth/src/authz.rs`, `crates/karat-core/src/tx.rs`, `crates/karat-http/tests/perm_two_appstate.rs`.
Upstream: `frappe/cache_manager.py:clear_doctype_cache` 128-143 (buang sebelum commit lalu after_commit/after_rollback),
`permission_manager.py:update` 121-159, ClientCache ber-TTL lokal 600 detik. Bukti: dua proses Karat pribadi atas DB
`karat_m5r24` (A :19624, B :19674). Empat thread `user_limited` GET `/api/resource/KT Series` di B, sementara A
menjalankan `permission_manager.update(KT Series, KT User, 0, read, 1 lalu 0)` sebagai `user_sysmgr`. Hasil: B tetap
200 sesudah revoke dan +2 detik sementara A 403, dan pemeriksaan sampai ±70 detik kemudian tetap B 200 tanpa
invalidasi lain. Laju: 2/10 dan 1/10 revoke basi persisten; uji berurutan tanpa beban tidak memicunya. Mekanisme dari
kode: `get_meta_uncached` mengambil stamp saat dipanggil (`lib.rs:55`), lalu `load_meta` membaca lewat transaksi
request (`loader.rs:24-28`). Transaksi request REPEATABLE READ dibuka lazy (`tx.rs:217-221`) dan auth token sudah
membaca tabUser lewat `ctx.db` (`authz.rs:215-220`), sehingga read view terbentuk sebelum `get_meta`. Bila commit A dan
pesan invalidasinya jatuh di antara bacaan auth B dan `get_meta` B, stamp B sudah baru tetapi datanya dari read view
lama, dan `set_meta` (`cache.rs:101`) menerimanya. Klaim M5-D11 (a) ("proses lain yang mengisi ulang di sela itu tidak
menyimpan nilai basi") tidak terpenuhi, dan `perm_two_appstate.rs:470-582` hanya berurutan. Reviewer menyatakan L1
tanpa TTL sampai S16 dan paritas upstream belum diverifikasi (keduanya dikoreksi verifikator, bagian 3). Saran: jangan
simpan meta ke L1 bila epoch Meta naik sejak read view transaksi request terbentuk (catat stamp epoch saat statement
pertama Tx di `tx.rs conn()` dan pakai stamp itu di `get_meta_uncached`/`get_form_meta`), atau muat meta lewat koneksi
lepas (`karat_db::detached`) bila Tx belum menulis; tambah kasus serentak ke `perm_two_appstate.rs` dan ke spec
acceptance 2.

**G2D-2** (butir D11; usulan minor, security; tanpa verifikasi tulis). K-M5-6 tidak menutup DISTINCT: SELECT DISTINCT
atas field ber-mask tetap menjadi oracle kesamaan nilai, padahal GROUP BY field yang sama ditolak. Path:
`crates/karat-db/src/query/perm.rs`, `crates/karat-db/src/query/dbutil.rs`, `docs/deviations.md`,
`scenarios/read/perm/mask_filter.yaml`. Upstream: `frappe/database/query.py:Engine._check_field_permission` (field
ber-mask boleh di select/distinct), `frappe/model/utils/mask.py:mask_dict_results`. Bukti (baca saja, kunci bersama,
token `user_limited`): `frappe.desk.reportview.get` KT Types `fields=["`tabKT Types`.`masked_note`"]` `distinct=1`:
`name in [ktt-004, ktt-006]` (nilai sama) → 1 baris `XXXXXXXX` di oracle dan Karat; `[ktt-004, ktt-003]` (nilai beda)
→ 2 baris. Kontrol Karat: `group_by` `masked_note` dengan filter yang sama → 403 "You do not have permission to access
field" (oracle 200). Jadi user tanpa izin mask bisa menguji kesamaan nilai dua baris, atau baris target dengan dokumen
miliknya yang berisi tebakan. `check_field for_filtering` (`perm.rs:146-190`) hanya untuk filter/order/group, dan flag
distinct (`dbutil.rs:124`, `230`) tidak memeriksa kolom ber-mask. Saran: bila distinct dan select memuat kolom ber-mask
bagi user tanpa izin mask, tolak dengan PermissionError yang sama dengan group_by (atau jalankan tanpa DISTINCT); tambah
langkah ber-`deviation: DEV-45` dan perluas teks DEV-45.

**G2D-3** (butir D11; usulan minor, correctness; butuh verifikasi tulis). Sort default meta `sort_field` ber-mask lolos
K-M5-6 (urutan nilai asli bocor di `reportview.get`), sedangkan `search_link` dan list view yang mengirim `sort_field`
eksplisit ditolak 403 (oracle 200). Path: `crates/karat-db/src/query/order.rs`,
`crates/karat-desk/src/search/widget.rs`, `docs/deviations.md`. Upstream:
`frappe/database/query.py:_apply_default_order_by` (tanpa cek izin), `frappe/desk/search.py:search_widget` 295-298,
`frappe/model/db_query.py:get_order_by`. Bukti: DB pribadi `karat_m5r24` dengan `tabDocType.sort_field='masked_note'`
untuk KT Types; sebagai `user_limited` `reportview.get` tanpa order_by mengurutkan baris menurut nilai asli (null, '',
'0812-…', 'catatan rahasia'), padahal `order.rs:271` berkomentar "tanpa cek permission"; `search_link` KT Types → 403.
Upstream mengizinkan field ber-mask di order_by, jadi oracle diperkirakan 200 (diturunkan dari kode). DEV-45 tidak
menyebut kedua perilaku. Konfigurasi ini jarang. Saran: satu perlakuan fail-safe yang konsisten (keputusan ORCH),
misalnya `sort_field` ber-mask bagi user sesi diganti diam-diam dengan creation/name alih-alih ditolak; catat di DEV-45
dan tambah skenario OE ber-Property Setter.

Catatan reviewer D tanpa nomor temuan: G2D-1 temuan terpenting dan sebaiknya diperbaiki sebelum spec `desk-user-role`
S18; satu `getdoctype` di B ikut menyegarkan meta sehingga pengamatan basi berakhir saat itu. Konsolidasi tabel Unicode
K-M5-27 masih terbuka (perilaku terbukti sama). Selama review ORCH memodifikasi `docs/m5/owners.tsv` dan
`scripts/commit-own-test.sh` di worktree (bukan reviewer).

### Lensa E

**G2E-1** (butir E11, E12; usulan **major**, security; butuh verifikasi tulis). System/Website Settings membaca nilai
Check Single mentah dari tabSingles: `'0'` dianggap truthy, sehingga pagar lockout `disable_user_pass_login` dan pagar
Google indexing lolos. Path: `crates/karat-doc/src/system_settings.rs:64`, `:170`, `:171`,
`crates/karat-doc/src/website_settings.rs:133`, `:140`. Upstream:
`frappe/core/doctype/system_settings/system_settings.py:SystemSettings.validate_user_pass_login`
(`frappe.db.get_single_value('LDAP Settings','enabled')` → `database.py:get_single_value` 896-946 `cast_fieldtype`
Check = cint), `frappe/website/doctype/website_settings/website_settings.py:validate_google_settings`
(`frappe.get_cached_value('Google Settings', None, 'enable')` → doc Single `_fix_numeric_types`). Bukti: fixture oracle
(SELECT baca saja, kunci bersama): `LDAP Settings.enabled` = `'0'`, `Google Settings.enable` = `'0'`, Social Login Key
aktif 0, `login_with_email_link` = 1. `system_settings.rs:64` `single_value` mengembalikan `Value::Str`, lalu `:171`
`is_some_and(pyval::truthy)` dan `website_settings.rs:140` sama; `value_truthy` menganggap Str non-kosong truthy. Karat
pribadi `karat_m5r25`: `frappe.client.set_value` System Settings
`{"disable_user_pass_login":1,"login_with_email_link":0}` sebagai Administrator → 200 dan tersimpan; sesudahnya login
password Administrator → 401 "Login with username and password is not allowed." (upstream: throw "Please enable atleast
one Social Login Key or LDAP or Login With Email Link before disabling username/password based login." 417, simpan
ditolak). Website Settings `enable_google_indexing=1` → 200 (upstream 417 "Enable Google API in Google Settings.").
Tidak ada skenario atau uji untuk kedua cabang. Saran: baca nilai Single lewat
`karat_db::query::dbutil::get_single_value` (cast menurut meta) atau minimal cint untuk field Check; tambah langkah
reset di `write/file/settings_reset` (expect_same status/exc_type/`_server_messages`) beserta langkah pemulihan.

**G2E-2** (butir E12; usulan minor, correctness; butuh verifikasi tulis). `validate_top_bar_items`/
`validate_footer_items`: `parent_label` berawalan `^` dicocokkan persis, padahal upstream memakai startswith. Path:
`crates/karat-doc/src/website_settings.rs:45`, `:48`. Upstream: `website_settings.py:validate_top_bar_items`/
`validate_footer_items` → `self.get('top_bar_items', {'label': parent_label})` → `frappe/model/document.py:_filter`
3673-3708 (str berawalan `^` menjadi `('^', v[1:])` = startswith, `utils/data.py:2290`). Bukti:
`website_settings.rs:45-48` memakai `py_eq` (komentar "kecocokan persis"). Akibat dua arah: `parent_label` `^Men` dengan
baris `Menu` → upstream lolos, Karat 417; `parent_label` `^Menu` dengan baris berlabel persis `^Menu` → upstream 417,
Karat lolos. Saran: bila `parent_label` diawali `^`, cocokkan dengan `(label or '').startswith(parent_label[1:])`,
selain itu kesetaraan persis.

Catatan reviewer E tanpa nomor temuan (dirutekan di bagian 4.4): fingerprint snapshot 5xx memasukkan judul eksplisit =
`str(exception)` sehingga "Show Similar Errors" memisah galat sejenis yang pesannya beda (teks alasan DEV-37 sedikit
terlalu kuat); dua implementasi `deferred_insert` (`karat-desk/src/deferred_insert.rs` dan `karat-doc`
`error_log::deferred_insert`) dengan perilaku Redis mati setara, `save_to_db` milik S20; DocType "DocType"
ber-`show_name_in_global_search=1` dengan `table_fields` kosong, tanpa dampak selama simpan DocType D-4.

## 3. Verifikasi

Verifikator per lensa bekerja skeptis terhadap HEAD `d441cc4` (kode sama dengan `c9ad4c9`) dan mereproduksi setiap
temuan sendiri: lewat Karat pribadi, OE (G2C-1, G2D-1 sisi upstream, G2D-3, G2E-1, G2E-2), oracle hidup baca saja
(G2D-2, di bawah `oracle_lock_shared`), salinan sumber HEAD, atau `docker exec grep` baca saja. Kolom "Usulan pemilik"
adalah usulan verifikator; usulan rute pencatat ada di bagian 4.

| Temuan | Putusan | Bukti ringkas verifikator | Severity (usulan → akhir) | Milestone | Usulan pemilik (verifikator) | Cakupan perbaikan |
| --- | --- | --- | --- | --- | --- | --- |
| G2A-1 | **CONFIRMED** | Karat pribadi `karat_m5v21` (`KARAT_JOBS_BACKEND=redis`, `job_visibility_timeout` 5): 11 berkas publik `research-m5-v21-NN.txt`, lalu `delete_items` File 11 nama → 200, job `delete_bulk` queued. Worker di bawah gdb dengan breakpoint `jobs_bridge::run_after_commit` (dipanggil `worker.rs:178` sesudah `sq.finish`): saat kena, job `finished 1` tanpa `lease_token`, ZCARD started 0, tabFile 0, berkas di disk 11; lalu SIGKILL. Worker biasa 20 detik (> 4× lease): tidak ada `delete_bulk` di log, job tetap finished, **11 berkas tetap di disk (yatim permanen)**. Kontrol tanpa kill: tabFile 0, disk 0. **Ralat atas reviewer**: `delete_bulk` tidak aman. `CommitFlush` (`after_commit.rs:233-253`) menjalankan Realtime/Invalidate/Fs/Enqueue di commit tengah, tetapi menunda `AfterCommit::Job` (`File._delete_file_on_disk`, `file/ops.rs:1141`) ke DeferredJobs yang baru dijalankan sesudah ack; anak `delete_dynamic_links` sudah didorong sebelum ack. Upstream menjalankan after_commit di setiap `frappe.db.commit()` `delete_bulk`, jadi berkas dihapus per dokumen. Interupsi di mana pun dalam `delete_bulk`, bahkan sebelum ack (DeferredJobs hilang bersama ctx), meninggalkan semua berkas dari dokumen yang sudah ter-commit; berkas publik tetap terunduh lewat `/files/`, dan reaper tidak bisa memulihkan | minor → minor (butuh interupsi; DB tetap konsisten. ORCH boleh menaikkan bila jaminan at-least-once FR-JOB-2 untuk efek samping dianggap wajib) | M5 | G2-fix (`worker.rs`, `execute.rs`, `CommitFlush` untuk Ctx job di `karat-http/src/after_commit.rs`, teks DEV-47/DEV-29); `owners.tsv` gelombang 3 tidak memberi pemilik ke `worker.rs`/`execute.rs` | sedang. After-commit sebelum ack perlu tetapi tidak cukup untuk kasus berkas: di Ctx job item Job harus dijalankan per commit seperti upstream, atau pengecualiannya ditulis di DEV-47/DEV-29 |
| G2A-2 | **PLAUSIBLE** | Source terbukti, tidak bisa direproduksi black-box di HEAD. `execute.rs:154-161` rollback (`rollback_and_chain` hanya memindah `pending_rollback` ke `ready`) lalu `drop(ctx)` tanpa runner; upstream `background_jobs.py:328` `rollback(chain=True)` → `database.py:1260-1279` seketika (identik di container oracle). **Tambahan**: `drop(ctx)` juga membuang `ctx.ext` DeferredJobs, yaitu `AfterCommit::Job` dari commit tengah yang sudah ter-commit. Laten: pendaftar AfterRollback di HEAD hanya `single.rs:88`, `karat-meta cache.rs:299`, `session.rs:267`, `file/ops.rs:751`, `file/private.rs:53`, dan tidak ada handler produksi yang mendaftar AfterRollback lalu meloloskan galat retryable. Uji unit reproduksi butuh menulis ke repo atau target dir tambahan (dilarang), jadi tidak dijalankan | minor → minor | M5 | G2-fix (`execute.rs`); harus selesai sebelum handler job gelombang 3 (S16 K-M5-24, S17, S20) bisa meloloskan galat retryable | kecil |
| G2A-3 | **CONFIRMED** | Sisi Karat direproduksi: `redis_queue` site `karat_m5v21` diarahkan ke redis-server privat :19642 (cache tetap 6320). Kontrol: DELETE ToDo → 202, `q:default` LLEN 1. Lalu `replicaof` sehingga SET → READONLY (LLEN masih bisa): DELETE ToDo → 202, baris terhapus, `q:default` tetap (job `delete_dynamic_links` dibuang), tabError Log 0 → 0, `insert_queue_for_Error Log` 0 → 0; satu-satunya jejak tracing ERROR "dorong job enqueue_after_commit gagal ... READONLY". Sisi upstream dari source (`database.py:1246-1258`, identik di container oracle; `delete_doc.py:224` `enqueue_after_commit=True`). Sisi oracle tidak dijalankan di OE karena OE memakai satu Redis untuk cache dan queue (`oracle-sandbox.sh:211-212`). **Koreksi repro reviewer**: skenario OOM tidak memicu kegagalan di Karat (Redis 6.0.16 dan 7.2.16), karena tulis pertama `enqueue.lua` adalah PERSIST (bukan denyoom); pakai replika READONLY atau ACL | minor → minor | M5 | G2-fix (`karat-http/src/after_commit_jobs.rs` dan runner `after_commit.rs`: Error Log deferred lewat jembatan error_log, atau perluas teks DEV-29 ke lengan Enqueue) | kecil |
| G2A-4 (samping) | Temuan samping verifikator A (direproduksi verifikator; bukan dari reviewer, tanpa verifikasi kedua) | `enqueue.lua` (`crates/karat-jobs/src/lua/enqueue.lua:14-15`) lolos OOM. Redis 7.2.16 (container sementara `--rm`, dimatikan `shutdown nosave`) dengan `maxmemory 1` `noeviction`: `SET` dan `RPUSH` ditolak OOM, tetapi `--eval enqueue.lua` mengembalikan 1 dan LLEN menjadi 1, `used_memory` 1.154.648 melewati batas. Penyebab: skrip tanpa shebang dicek deny-oom secara malas pada tulis pertama, dan PERSIST/HDEL bukan perintah denyoom. Akibatnya M5-D9 e ("enqueue saat Redis OOM = galat") tidak dipenuhi di jalur `push_now` maupun after-commit; upstream RQ memakai HSET/RPUSH pipeline sehingga gagal OOM | – → belum dinilai | M5 | G2-fix (kandidat; tanpa pemilik gelombang 3) | kecil: shebang `#!lua` tanpa flag no-writes (deny-oom dicek di muka di Redis 7) atau tulis pertama perintah denyoom; uji OOM |
| G2B-1 | **CONFIRMED** | Probe di salinan sumber HEAD: Int length 15 default `'99999999999999999999'`, `'1e19'`, `'10000000000000000000'` → `bigint(20) NOT NULL DEFAULT 9223372036854775807`; negatif besar → `-9223372036854775808`; `default_changed` ...808 vs ...807 → `Ok(false)`. Upstream (fungsi `cint` reference dengan `python3 -I`): nilai besar utuh, `default_changed` True. MariaDB 11.8.9 (`karat_m5v22`, sql_mode strict dan kosong): default besar → 1067, batas i64 berhasil. **Koreksi cakupan**: kasus Check tidak terjangkau (`check_illegal_default` upstream `doctype.py:1514-1525` dan Karat `doctype_validate.rs:888-896` hanya menerima '0'/'1'); Int tanpa length (int(11)) 1067 di kedua sisi. Penyimpangan hanya Int length > 11 (bigint) dengan default di luar i64, plus `default_changed` di batas i64; Karat diam-diam menyimpan default yang diklem (tidak fail-closed). Laten: tidak ada pemanggil produksi `updatedb` | minor → minor | M5 | G2-fix (`column.rs` tidak dimiliki S16); harus mendarat sebelum S16 mengekspos `updatedb` lewat Custom Field/Customize Form. Usulan verifikator: tiru kegagalan upstream (1067) | kecil |
| G2B-2 | **CONFIRMED** | Salinan sumber HEAD: injeksi delapan string DDL (CREATE UNIQUE INDEX, create or replace table, OPTIMIZE TABLE, truncate tanpa backtick, LOCK TABLES, create fulltext index, alter ignore table, alter online table) ke fungsi produksi sebelum `#[cfg(test)]` pertama `notifications.rs`, dan satu `ALTER TABLE ... ADD COLUMN` di `register` produksi sesudahnya: `cargo test -p karat-db --lib schema::ddl::tests` → `ok. 2 passed` (**lulus palsu**). Kontrol positif ALTER sebelum `#[cfg(test)]` → FAILED dengan hanya baris kontrol. HEAD bersih: grep pola lebar dengan klasifikasi rentang `#[cfg(test)]` berpenghitung kurung kurawal memberi 11 hit, 10 kode uji, 1 produksi sah (`error_log.rs:37` `sql_ddl(ctx, "truncate ...")`). Tambahan: `alter online table` juga lolos, DDL yang terpecah lintas baris lolos, dan bila pola diperluas, `LOCK TABLES` di uji `notifications.rs:1292` hanya aman bila pengecualian blok uji memakai penghitung kurung kurawal | minor → minor | M5 | G2-fix (`ddl.rs` bukan milik S16); sebaiknya mendarat sebelum atau di awal gelombang 3, karena S16 menambah jalur DDL (`customize.rs`, `karat-doc/src/custom/*`, `rename_fieldname`) | kecil |
| G2B-3 | **CONFIRMED** | Probe DB di salinan sumber HEAD (uji di `karat-meta schema::tests`, DB `karat_m5v22` dari snapshot v5): `updatedb` sukses → epoch Meta 1 → 2 (kontrol); `updatedb` gagal `(1059, "Identifier name '..._index' is too long")` dengan alters `[ADD COLUMN, ADD INDEX]` → epoch 2 → 2, kolom tetap ada (ADD COLUMN ter-commit, tanpa publish); `trim_table` non-dry → `Ok(["custom_s12_yatimv22"])`, epoch 2 → 2. Upstream (reference): `meta.py:trim_table` 1034-1036, `schema.py:DBTable.sync` 52, `redis_wrapper.py` CLIENT TRACKING 445-452 dan `delete_value` 645-649, TTL lokal 10 menit (516); `customize_form.py:trim_table` 679-689 tanpa `clear_cache`, jadi bagian `trim_table` tidak tertutup pemanggil S16. Nuansa: bagian `updatedb` gagal mungkin menyusut menjadi jendela race seperti upstream bila pemanggil S16 (Custom Field on_update: `clear_cache` lalu `updatedb`) mengantre invalidasi Meta yang di-flush di commit `sql_ddl` pertama. Laten | minor → minor | M5 | G2-fix (`karat-meta/src/schema.rs` bukan milik S16); S16 menambah kasus `trim_table`/`updatedb` gagal ke uji dua AppState kewajiban M5-D11 d (K-M5-24) sesudah perbaikan | kecil |
| G2C-1 | **CONFIRMED** | Kedua sisi direproduksi. Upstream `document_follow.py:82-100` tanpa anotasi; `database/utils.py:convert_to_value` hanya mengubah bool menjadi int. Karat pribadi (`karat_m5v23`, :19643, `user_follow`): `{KT Simple,0}`, `{KT Timeline,0}`, `{0,0}`, `{0,'kt5-timeline-1'}`, `{KT Timeline,false}` semuanya `{"message":false}`, tabDocument Follow tetap 1 baris. OE r73: `{KT Simple,0}` → false; `{KT Timeline,0}` → true dengan toast "Un-following document 0", Document Follow 0, satu Deleted Document dan Comment "Deleted"; sesudah follow ulang `{0,0}` → true dan terhapus lagi; `{KT Timeline,false}` → true dengan toast "Un-following document False", yang membuktikan Python tidak mengubah argumen menjadi teks (komentar `arg_text` `follow.rs:18` keliru). Pembanding: `update_follow` ber-anotasi str dengan doc_name 0 memberi FrappeTypeError yang sama di kedua sisi. `arg_text` hanya dipakai di `follow.rs`; tidak ada baris registri untuk beda ini. Cakupan user sesi saja (tanpa hapus lintas user) | minor → minor | M5 | G2-fix (`timeline/follow.rs`, hunk baris DEV-46, langkah OE ber-`deviation` di `write/timeline/follow.yaml`; tidak ada tahap gelombang 3 yang memiliki path ini). Menurut K-M5-1 (U5 K1 fail-safe) arah yang konsisten opsi (a), termasuk bool dan float lewat `name_comparable` eksplisit | kecil |
| G2C-2 | **CONFIRMED** | Kedua bagian direproduksi dengan runner yang sama (`--self-check --self-check-target karat`, skenario salinan di scratch, worker Karat terpisah); run dasar 5/5 PASS. (1) Eksperimen A: langkah 3 diganti Administrator assign `user_perm` (notifikasi nyata), forbid tetap di socket `user_limited` → PASS 5/5, event socket `user_limited` hanya `docinfo_update` ×2, padahal tabNotification Log mencatat notifikasi `user_perm`: forbid tidak pernah melihat notifikasi user lain. Email Administrator di snapshot tidak sama dengan string "Administrator", jadi T-12 berlaku. (2) Eksperimen B: pemicu langkah 2 diganti `frappe.auth.get_logged_user` (tanpa notifikasi), require tetap, worker Karat ditahan SIGSTOP dan dilepas saat pemicu terlihat di log: langkah PASS di kedua sisi dengan realtime `['notification']` dari ASSIGN langkah sebelumnya. Jendela bahaya ±0,9 detik (tenang 500 ms + `subscribe_gap` 400 ms + connect) dibanding latensi job RQ oracle ±0,1-3 detik; karena perbandingan realtime peka jumlah (`runner.rs:2052`), paling mungkin flake, dan lulus palsu butuh regresi CLOSE plus keterlambatan di satu sisi. **Catatan perbaikan**: saran reviewer "tambah notification ke require langkah 1" tidak jalan selama `match: ["${d}"]` ada, karena `EventFilter::keeps` (`sio.rs:272-274`) menerapkan match ke semua event dan payload notification `{}` | minor → minor | M5 | G2-fix (`timeline_assign_events.yaml` tidak dimiliki tahap gelombang 3; S19 hanya `timeline_comment_events.yaml`) | kecil: langkah tanpa match terpisah atau db_check subject `Your assignment%` dengan settle; langkah 3 self-assign oleh `user_limited` |
| G2D-1 | **CONFIRMED** | Karat pribadi `karat_m5v24` (A :19644, B :19694): 4 thread `user_limited` di B, revoke `read` KT Series di A → basi persisten 2/10 (iter 1 dan 7), B 200 dan A 403 sesudah 23 detik tanpa beban; DB `read=0`. **Koreksi (1)**: basi terbatas, bukan tanpa batas: B berubah 403 sesudah 604 detik, karena L1 meta sudah ber-TTL 600 detik sejak S7 `1306bd0` (`karat-meta/src/cache.rs:47-55`, `EpochMap::bounded`). **Koreksi (2)**: upstream punya race yang sama dan lebih parah. OE (gunicorn 2×4) 10 iterasi: basi persisten 2/10 dengan A dan B sama-sama 200 sesudah 23 detik; kunci Redis `doctype_meta::KT Series` OE ber-TTL -1 (`meta.py:85-88` `set_value` tanpa expiry; MariaDB REPEATABLE READ), jadi meta basi tersimpan global untuk semua worker tanpa batas. Mekanisme: pesan pub/sub tidak hilang (satu `PM.update` = 13 pesan, termasuk ulangan sesudah commit); penyebabnya read view lama (`tx.rs:217-221`, `authz.rs:215-220`, `lib.rs:55`). `perm_two_appstate.rs:470-582` hanya berurutan; M5-D11 (a) tidak terpenuhi | major → **major** (plan bagian 10: revoke terlambat = temuan keamanan, walau Karat lebih segar daripada upstream tanpa DEV) | M5 | G2-fix (gelombang 3), sebelum spec `desk-user-role` S18. Pendekatan perlu keputusan ORCH: stamp di Tx menyentuh `karat-core/src/tx.rs` milik S21; alternatif stamp tingkat request di karat-http/karat-meta atau muat meta lewat koneksi lepas. Kasus uji serentak di `perm_two_appstate.rs` perlu hunk (kini hunk S16/S17/S18) | sedang |
| G2D-2 | **CONFIRMED** | Oracle hidup :8020 (kunci bersama, baca saja, token `user_limited`) dan Karat :19644 identik: distinct `[ktt-004, ktt-006]` 1 baris, `[ktt-004, ktt-003]` 2 baris, `[ktt-003, ktt-005]` 1 baris, tanpa distinct `[004, 006]` 2 baris, distinct semua 5 baris. Kontrol `group_by masked_note`: Karat 403, oracle 200. Paritas dengan upstream; celahnya cakupan fail-safe K-M5-6. Varian "distinct" sebagai string dan `count(distinct)` ditolak di kedua sisi; REST `/api/resource` distinct=1 tidak terdampak | minor → minor | M5 | G2-fix (`karat-db/src/query/*` dan baris DEV-45 tanpa pemilik gelombang 3), plus langkah ber-`deviation: DEV-45` di `read/perm/mask_filter.yaml` | kecil |
| G2D-3 | **CONFIRMED** | Karat pribadi (`sort_field='masked_note'`, ASC): `reportview.get` `user_limited` tanpa order_by → 62 baris monoton menurut nilai asli (NULL 16, '' 15, '0812..' 15, 'catatan rahasia' 15, 'rahasia bersama' 1); `search_link` KT Types `user_limited` → 403, `user_sysmgr` → 200; order_by eksplisit → 403 (DEV-45). OE r24 dengan Property Setter `sort_field=masked_note` dan `sort_order=ASC` (Administrator): `search_link` `user_limited` 200 dengan urutan menurut nilai ber-mask; sort default `reportview.get` monoton (kebocoran urutan lewat sort default adalah paritas); order_by eksplisit 200. Kesimpulan: perlakuan Karat tidak konsisten. Sort default (`order.rs:271`) membuka urutan yang ditolak K-M5-6 untuk order_by eksplisit, sedangkan `search_link` (`widget.rs:541-573` mengirim `get_order_by(meta)` eksplisit) 403 padahal oracle 200, sehingga link field DocType itu mati bagi user tanpa izin mask. Tidak tercatat di DEV-45. Tidak ada di seed v5. List view Desk disimpulkan dari kontrol 403, tidak dijalankan | minor → minor | M5 | Keputusan ORCH untuk perlakuan fail-safe yang konsisten (usulan: `sort_field` ber-mask diganti diam-diam ke creation/name di sort default dan `get_order_by` `search_widget`), lalu G2-fix dengan teks DEV-45 dan skenario OE ber-Property Setter | kecil |
| G2E-1 | **CONFIRMED** | Diperiksa di HEAD `d441cc4` (binary sesudah commit crates terakhir). Baseline OE dan Karat: `LDAP enabled='0'`, `Google enable='0'`, `login_with_email_link='1'`, Social Login Key aktif 0. OE r25 vs Karat `karat_m5v25`, keduanya Administrator. (1) `set_value` System Settings `{"disable_user_pass_login":1,"login_with_email_link":0}`: OE 417 ValidationError dengan pesan upstream dan tabSingles tidak berubah; Karat 200 dan tersimpan, lalu login password → 401 AuthenticationError (sesi lama masih bisa memulihkan). Kontrol akar: `LDAP enabled=NULL` di DB Karat → set_value yang sama 417 dengan pesan upstream, jadi penyebabnya teks `'0'` truthy. (2) `enable_google_indexing=1`: OE 417 "Enable Google API in Google Settings.", Karat 200. Pembaca tabSingles mentah lain yang diperiksa (`home.rs`, `file/private.rs`, `boot/keys.rs`) membaca field teks, jadi kelas bug berhenti di dua tempat ini. Tidak ada skenario yang menyentuhnya | major → **major** (hanya System Manager/Website Manager yang bisa memicu, tetapi pagar upstream terhadap lockout login password fail-open dan beda 200 vs 417 terlihat difftest di jalur Ported S9) | M5 | G2-fix | kecil: cint nilai Check di dua tempat atau `dbutil::get_single_value`; langkah OE di `write/file/settings_reset` plus pemulihan |
| G2E-2 | **CONFIRMED** | Source: `website_settings.rs:45-48` `py_eq`; upstream `Document.get` (`document.py:2420-2426`) → `_filter` (3673-3708). OE r25 vs Karat lewat `frappe.client.get` lalu `frappe.client.save` dokumen penuh: kontrol `[Menu, Anak(parent 'Menu')]` 200 di keduanya; `[Menu, Anak(parent '^Men')]` OE 200, Karat 417 "^Men does not exist in row 2"; `['^Menu', Anak(parent '^Menu')]` OE 417, Karat 200. Dampak kecil: `Top Bar Item.parent_label` Select tanpa opsi statis (diisi JS dari label), jadi hanya label berawalan `^`. Skenario `write/www/login_footer_topbar` hanya mencakup kecocokan persis | minor → minor | M5 | G2-fix, satu batch dengan G2E-1 (berkas sama) | kecil |

Tambahan dari verifikator yang tidak berupa temuan baru:

- **Lensa A**: G2A-1 dan G2A-3 direproduksi, G2A-2 kuat dari source tetapi laten. Klaim reviewer "`delete_bulk`/
  `_bulk_action` aman karena flush per commit tengah" hanya benar untuk lengan Realtime/Invalidate/Fs/Enqueue; lengan
  `AfterCommit::Job` ditunda `CommitFlush` sampai sesudah ack. Temuan samping G2A-4 (`enqueue.lua` OOM) dicatat di
  tabel di atas.
- **Lensa B**: ketiga temuan terulang di HEAD dan laten untuk S16. Usulan urutan verifikator: G2B-2 dulu (pagar DDL
  kuat saat S16 menambah jalur DDL), lalu G2B-3 dan G2B-1 sebelum S16 mengekspos Custom Field, Customize Form, dan
  `trim_table` (DEV-48). Saran verifikator untuk G2B-1: tiru kegagalan upstream (1067) lewat `cint_str_big`, karena klem
  diam-diam tidak fail-closed.
- **Lensa C**: OE dipakai dengan stage r73 (DB `karat_m5r73_oe`) karena nama `v23` ditolak penjaga
  `oracle-sandbox.sh`. Isu `karat-env.sh` FORCE yang dicatat reviewer tidak terulang: DB baru berhasil dibuat tanpa
  `FORCE=1`.
- **Lensa D**: dua koreksi penting atas G2D-1 (TTL 600 detik; upstream lebih parah). Race serupa di cache user/role
  berbasis Redis (kasus revoke role S17) belum diverifikasi; sebaiknya dipertimbangkan bersama perbaikan G2D-1. Ketiga
  perbaikan lensa D menyentuh path tanpa pemilik gelombang 3, kecuali `tx.rs` (S21). OE dipakai dengan stage r24 karena
  `v24` ditolak; DB r24 milik reviewer sudah di-DROP sebelumnya.
- **Lensa E**: kedua temuan direproduksi OE vs Karat. OE dipakai dengan stage r25 karena `v25` ditolak; reviewer E
  tidak memakai OE.

## 4. Usulan rute untuk ORCH

Bagian ini usulan pencatat, disusun dari usulan verifikator, M5-D20, M5-D22 c, dan `docs/m5/owners.tsv` gelombang 3
(`d441cc4`). Rute diputuskan ORCH. "Tanpa pemilik" berarti path tidak ada di baris S16..S21 (selain baris `*`), sehingga
bisa diberikan ke baris `G2-fix`. Baris itu belum ada di `owners.tsv`: menurut kepalanya ORCH menambahkannya saat rute
diputuskan, tanpa path milik S16..S21, dan berkas yang juga disentuh tahap gelombang 3 hanya sebagai hunk.

Tanda: **[K]** menyentuh keamanan produk; **[GHSA]** kandidat draf GHSA upstream yang disiapkan ORCH di luar repo;
**[H]** menyentuh pagar harness atau uji (lulus palsu, pagar oracle hidup).

### 4.1 Urutan yang disarankan

Verifikator tidak menilai satu pun temuan sebagai blocker. Namun kedua major kelas keamanan, dan beberapa temuan terikat
waktu terhadap tahap gelombang 3:

1. **G2D-1 (major) [K] [GHSA]**: sebelum S18 menjalankan spec `desk-user-role` (acceptance 2: grant/revoke dengan
   `eventually(2000)`), dan sebelum S16/S17 menambah kasus invalidasi lintas proses ke `perm_two_appstate.rs`. Dengan
   laju basi 10-20% per revoke di bawah beban, spec acceptance 2 bisa flake atau lulus kebetulan. Pendekatan perlu
   keputusan ORCH, karena titik perbaikan yang diusulkan reviewer (stamp epoch saat statement pertama Tx) ada di
   `crates/karat-core/src/tx.rs` milik S21 gelombang 3. Alternatif tanpa `tx.rs`: stamp tingkat request di
   karat-http/karat-meta, atau muat meta lewat koneksi lepas bila Tx belum menulis. M5-D11 (e) (pemeriksaan epoch
   sinkron per request, biaya NFR-2 dicatat) adalah jalan cadangan yang sudah disiapkan plan, walau pemicunya di sana
   pub/sub tertunda, bukan read view. Bentuk: integrasi kecil ORCH sebelum gelombang 3 (pola K-M5-20), atau butir
   pertama G2-fix dengan hunk `tx.rs` yang disepakati dengan S21.
2. **G2E-1 (major) [K]**: tidak ada tahap gelombang 3 yang bergantung padanya, tetapi perbaikannya kecil dan pagar
   upstream fail-open di jalur Ported. Usulan: butir awal G2-fix, satu batch dengan G2E-2.
3. **G2B-2 [H], lalu G2B-3 dan G2B-1**: sebelum S16 menambah jalur DDL (`customize.rs`, `karat-doc/src/custom/*`,
   `rename_fieldname`) dan mengekspos `updatedb`/`trim_table` (DEV-48). G2B-2 lebih dulu supaya pemindai menangkap DDL
   baru S16.
4. **G2A-2, lalu G2A-1**: sebelum handler job gelombang 3 meloloskan galat retryable sesudah mendaftarkan AfterRollback
   (S16 pemanggil `clear_doctype_cache` di jalur tulis K-M5-24, S17, S20), dan sebelum S20 membangun job terjadwal,
   Submission Queue, dan uji acceptance 3 di atas jaminan at-least-once worker.
5. **G2C-2 [H]**: sebelum S19 menulis `desk/realtime/timeline_comment_events.yaml` (pola langkah yang sama mudah
   tersalin) dan sebelum jendela G3 membandingkan langkah realtime terhadap oracle hidup.
6. Sisanya (G2A-3, G2A-4, G2C-1, G2D-2, G2D-3 sesudah keputusan ORCH, G2E-2) cukup sebelum G3.

Kapasitas: plan bagian 3.1 memberi gelombang 3 tujuh agen (S16–S21 dan G2-fix), dan `G2-fix-c` (O2b, dipicu G2:
proyeksi CI ±43,6–50,9 menit, handoff-wave2 bagian 6) baru mulai sesudah G2-fix atau satu tahap selesai. Ada 13 temuan
ditambah G2A-4, tersebar di antrean/worker, schema, timeline, cache meta, query izin, dan Settings. ORCH bisa memakai
satu G2-fix dengan urutan di atas, atau memecahnya seperti K-M5-21 (misalnya keamanan dan paritas: G2D-*, G2E-*, G2C-1;
antrean, schema, dan harness: G2A-*, G2B-*, G2C-2) bila batas 7 agen mengizinkan.

### 4.2 Rute per temuan

| Temuan | Severity | Usulan rute | Path dan kepemilikan gelombang 3 | Tanda | Catatan |
| --- | --- | --- | --- | --- | --- |
| G2D-1 | major | Keputusan ORCH (pendekatan, status blocking), lalu integrasi kecil ORCH sebelum gelombang 3 atau G2-fix butir pertama | `crates/karat-meta/src/{lib,loader,cache}.rs`, `crates/karat-auth/src/authz.rs`: tanpa pemilik; `crates/karat-core/src/tx.rs`: **S21**; `crates/karat-http/tests/perm_two_appstate.rs`: hunk S16/S17/S18, kasus serentak = hunk baru | [K] [GHSA] | Bagian 4.1 butir 1. M5-D11 (a), (e); plan bagian 10 ("revoke terlambat = temuan keamanan"). GHSA: sisi upstream (meta basi di Redis TTL -1 sesudah revoke, terbukti OE 2/10). Race serupa di cache user/role (S17) belum diverifikasi |
| G2E-1 | major | G2-fix butir awal | `crates/karat-doc/src/system_settings.rs`, `website_settings.rs`, `scenarios/write/file/settings_reset.yaml`: tanpa pemilik | [K] | Bug Karat, bukan GHSA. Kelas bug berhenti di dua tempat menurut verifikator |
| G2B-2 | minor | G2-fix, sebelum S16 menambah jalur DDL | `crates/karat-db/src/schema/ddl.rs`: tanpa pemilik | [H] | Termasuk `alter online table` dan DDL lintas baris; penghitung kurung kurawal untuk blok uji |
| G2B-3 | minor | G2-fix sebelum S16 mengekspos `trim_table`/Custom Field; kasus uji dua AppState lewat permintaan ke S16 | `crates/karat-meta/src/schema.rs`: tanpa pemilik; uji: hunk S16 `perm_two_appstate.rs` atau `customize_two_appstate*` | – | Bagian `trim_table` tidak tertutup pemanggil S16 (`customize_form.py:trim_table` tanpa `clear_cache`) |
| G2B-1 | minor | G2-fix sebelum S16; keputusan ORCH tiru 1067 atau DEV | `crates/karat-db/src/schema/column.rs`: tanpa pemilik (`pystr.rs` `cint_str_big` sudah ada) | – | Cakupan dikoreksi verifikator: hanya Int length > 11 dan `default_changed` di batas i64 |
| G2A-2 | minor (PLAUSIBLE) | G2-fix sebelum handler job gelombang 3 meloloskan galat retryable | `crates/karat-jobs/src/execute.rs`: tanpa pemilik (S20 hanya `scheduler.rs`, `manifest.rs`) | – | Termasuk DeferredJobs commit tengah yang ikut dibuang `drop(ctx)` (verifikator) |
| G2A-1 | minor | G2-fix sebelum S20; keputusan ORCH soal severity dan bentuk | `crates/karat-jobs/src/{worker,execute}.rs`, `crates/karat-http/src/after_commit.rs`: tanpa pemilik; teks DEV-47/DEV-29: hunk `docs/deviations.md` (pemilik baris S10 sudah ditutup) | [K] (ringan) | Berkas publik dari dokumen File yang terhapus tetap terunduh bila worker terputus |
| G2A-3 | minor | G2-fix; keputusan ORCH tiru Error Log atau perluas DEV-29 | `crates/karat-http/src/{after_commit_jobs,after_commit}.rs`: tanpa pemilik; DEV-29: hunk | – | Uji pakai replika READONLY/ACL, bukan OOM; sisi oracle tidak bisa di OE (satu Redis) |
| G2A-4 (samping) | belum dinilai | Keputusan ORCH (terima sebagai temuan), lalu G2-fix bersama G2A-3 | `crates/karat-jobs/src/lua/enqueue.lua`: tanpa pemilik | – | M5-D9 e "enqueue saat Redis OOM = galat" |
| G2C-2 | minor | G2-fix sebelum S19 menulis skenario realtime timeline dan sebelum jendela G3 | `scenarios/desk/realtime/timeline_assign_events.yaml`: tanpa pemilik (S19 hanya `timeline_comment_events.yaml`) | [H] | `match` berlaku untuk semua event (`sio.rs:272-274`), jadi saran reviewer untuk langkah 1 tidak jalan apa adanya |
| G2C-1 | minor | G2-fix; keputusan ORCH opsi (a) DEV-46 atau (b) tiru tipe | `crates/karat-desk/src/timeline/follow.rs`, `scenarios/write/timeline/follow.yaml`: tanpa pemilik; baris DEV-46: hunk | – | Menurut verifikator, opsi (a) konsisten dengan K-M5-1 (U5 K1 fail-safe) |
| G2D-2 | minor | G2-fix | `crates/karat-db/src/query/{perm,dbutil}.rs`, `scenarios/read/perm/mask_filter.yaml`: tanpa pemilik; baris DEV-45: hunk | [K] [GHSA] | Paritas upstream; celah cakupan K-M5-6; kandidat perluasan draf DEV-45 |
| G2D-3 | minor | Keputusan ORCH (perlakuan fail-safe), lalu G2-fix | `crates/karat-db/src/query/order.rs`, `crates/karat-desk/src/search/widget.rs`: tanpa pemilik; baris DEV-45: hunk; skenario OE baru ber-Property Setter | [K] [GHSA] | Juga regresi fungsional: `search_link` 403 vs oracle 200 untuk user tanpa izin mask (konfigurasi jarang) |
| G2E-2 | minor | G2-fix bersama G2E-1 | `crates/karat-doc/src/website_settings.rs`, `scenarios/write/www/login_footer_topbar.yaml`: tanpa pemilik | – | – |

Tidak ada temuan yang diusulkan ke M6 atau M7: semuanya jalur M5 (K32). Satu-satunya path temuan yang dimiliki tahap
gelombang 3 adalah `tx.rs` (S21, hanya untuk satu opsi G2D-1), ditambah hunk `perm_two_appstate.rs` dan baris DEV di
`docs/deviations.md`.

### 4.3 Butir unchecked yang dibawa ke G3

Dibawa sekali (M5-D20). Kolom kedua adalah yang perlu diperiksa ulang di G3 sesudah perbaikan.

| Butir | Diperiksa di G3 |
| --- | --- |
| A1 | Item after-commit commit akhir job tidak hilang bila worker di-abort, mati, atau push gagal sesudah ack; berkas `delete_bulk` tidak yatim bila worker terputus; teks DEV-47 (G2A-1) |
| A6 | Push `enqueue_after_commit` yang gagal meninggalkan jejak persisten (Error Log deferred atau DEV-29 diperluas, G2A-3); `enqueue.lua` gagal saat Redis OOM (G2A-4) |
| A7 | Jalur ulang `execute_job` menjalankan item AfterRollback dan tidak membuang DeferredJobs commit tengah sebelum `drop(ctx)`, dengan uji `execute` (G2A-2) |
| B4 | Pemindai DDL memindai kode produksi sesudah `#[cfg(test)]` dan bentuk DDL yang diperluas, dengan uji negatif (G2B-2); jalur DDL baru S16 tercakup |
| B6 | Default Int besar mengikuti putusan ORCH (1067 atau DEV), dengan golden `get_definition` default besar (G2B-1) |
| B12 | `announce_schema_change` di `trim_table` dan di `updatedb` yang gagal sebagian; kasus dua AppState S16 (G2B-3) |
| C8 | `unfollow_document` dengan int/bool: DEV-46 dan langkah OE, atau tiru (G2C-1) |
| C14 | `timeline_assign_events` langkah 3 menguji socket yang benar dan notifikasi ASSIGN dikonsumsi di langkah 1 (G2C-2); pola yang sama di skenario realtime S19 |
| D5 | L1 meta tidak menyimpan meta dari read view lama sesudah invalidasi, dengan uji serentak di `perm_two_appstate.rs` (G2D-1) |
| D6 | Revoke lintas proses di bawah beban serentak ≤ 2 detik (G2D-1), termasuk cache user/role (S17) |
| D11 | DISTINCT dan sort default ber-mask (G2D-2, G2D-3) dan teks DEV-45 |
| E11 | `validate_user_pass_login` membaca nilai Check ter-cast; langkah `settings_reset` (G2E-1) |
| E12 | Google settings ter-cast (G2E-1) dan `parent_label` berawalan `^` dicocokkan startswith (G2E-2) |

Butir unchecked review G1 sudah diperiksa agen gerbang G2 (handoff-wave2 bagian 8). Hanya A4 sisa yang masih terbuka
(uji yang gagal bila pagar DEV-46 `get_open_count` dicabut; pemilik ditentukan ORCH), dan reviewer C mengonfirmasinya
(C11). Menurut M5-D20, A4 sisa masuk laporan M5 bila tidak ditutup.

### 4.4 Catatan tanpa temuan yang perlu pemilik

- **`todo.rs:add` (C10)**: prinsip U5 K1 "tanpa query" tidak harfiah untuk name int: `check_read`, query duplikat, dan
  `set_assigned_to` mengikat `Value::Int`, tetapi `ToDo.reference_name = str(name)` selalu gagal validasi Dynamic Link
  lebih dulu, jadi respons identik dengan upstream dan tanpa efek. Pengecualian hanya bila ada dokumen bernama persis
  angka itu di DocType ber-field `assigned_to` (di fixture hanya KT Timeline bernama hash, jadi tidak terjangkau). Pagar
  `name_comparable` di awal `todo.rs:add` murah, tetapi mengubah respons (404 alih-alih 403/417) dan menjadi perluasan
  DEV-46. Keputusan ORCH: tetap tiru atau tambah pagar.
- **Notification Log `subject` (C)**: subjek mengabaikan `lang=assigned_user.language`. Tidak terlihat di fixture (semua
  user en/NULL); masuk semangat S-MISC-05/SPEC M7, tetapi teks yang tersimpan di DB tidak disebut eksplisit di baris
  itu. Usulan: pemilik registri (S24) menambah kalimat di baris S-MISC-05.
- **`truncate.lua` (A)**: tidak membersihkan entri kedaluwarsa sebelum ZRANGE (RQ `get_job_ids cleanup=True`). Usulan:
  G2-fix bila menyentuh skrip Lua (G2A-4), selain itu M7.
- **DDL tepi (B3, B5)**: bila DDL gagal di tahap parse, BEGIN Karat meng-commit tulisan callback after-commit di antara
  commit dan DDL (upstream rollback); `commit_and_chain` mengembalikan koneksi ke pool sehingga DDL bisa berjalan di
  koneksi lain tanpa state sesi. Keduanya belum terlihat dari luar. Usulan: catatan untuk S16 (pemanggil DDL baru) dan
  S21 (pemilik `tx.rs`).
- **`rename_column` (B2, B10)**: kewajiban M5-D10 b (validasi fieldname baru) ada di pemanggil S16 (DEV-49); diperiksa
  di G3 lensa A.
- **Dokumen kecil**: `interfaces.md:453` masih "30 pemeriksaan" (implementasi 31; ORCH, M5-D22 d). Teks alasan DEV-37
  soal fingerprint ("tetap bekerja per jenis exception dan lokasi") terlalu kuat karena judul eksplisit snapshot 5xx
  memuat pesan exception (pemilik DEV-37; perluasan DEV-37 dari S17 lewat handoff ke gerbang menurut `owners.tsv`).
- **`deferred_insert` ganda (E)**: `karat-desk/src/deferred_insert.rs` (S20) dan `karat-doc`
  `error_log::deferred_insert` berperilaku setara saat Redis mati. Usulan: S20 menilai konsolidasi saat mem-port
  `save_to_db`.
- **K-M5-27 (B14, D)**: konsolidasi tiga tabel Unicode tetap terbuka (handoff-wave2 bagian 9 butir 3); perilaku
  terbukti sama di review ini.
- **`oracle-sandbox.sh` dan nama verifikator**: penjaga `sandbox_check_stage`/`sandbox_check_db` hanya menerima kelas
  `s|g|r`, jadi nama OE `karat_m5vNN_oe` dari prompt verifikator ditolak (C, D, E). Verifikator memakai `r73`, `r24`,
  dan `r25`. `r24` dan `r25` adalah nama reviewer lensa yang sama: aman kali ini karena DB reviewer sudah di-DROP atau
  OE tidak dipakai reviewer, tetapi bisa bentrok bila reviewer masih hidup. Usulan ORCH: tambah kelas `v` ke regex
  (skrip bersama, baca-ubah-`mv` di bawah flock, M5-D22 f), atau beri verifikator nama `rNN` yang tidak dipakai
  reviewer.
- **`karat-env.sh` FORCE (C)**: reviewer C butuh `FORCE=1` untuk DB baru (`var/assets` dan `var/apps` ikut disalin
  ulang), sedangkan verifikator C berhasil tanpa `FORCE`. Isu ORCH yang sama sudah tercatat (handoff-wave2 bagian 9
  butir 4); kejadian ini menambah satu data yang tidak konsisten.

### 4.5 Keputusan ORCH yang diminta

1. Status blocking G2D-1 dan G2E-1 terhadap gelombang 3. Keduanya major kelas keamanan, dan G2D-1 juga menyentuh
   acceptance 2. Pilihannya integrasi kecil ORCH sebelum gelombang 3 (pola K-M5-20) atau butir pertama G2-fix (bagian
   4.1).
2. Pendekatan perbaikan G2D-1: stamp epoch di Tx (`tx.rs`, S21), stamp tingkat request, muat meta lewat koneksi lepas,
   atau M5-D11 (e). Juga: apakah race serupa di cache user/role diperiksa sekarang (G2-fix) atau di S17.
3. Baris `G2-fix` di `owners.tsv`, termasuk hunk `docs/deviations.md` (DEV-29, DEV-45, DEV-46, DEV-47), hunk kasus
   serentak di `perm_two_appstate.rs`, hunk `tx.rs` bila dipilih, dan opsi pemecahan menjadi dua agen (batas 7 agen;
   `G2-fix-c` O2b juga menunggu slot).
4. Permintaan lintas tahap lewat prompt atau handoff tahap pemilik (M5-D22 c):
   - S16: kasus `trim_table` dan `updatedb` gagal di uji dua AppState (G2B-3), serta validasi fieldname `rename_column`
     (M5-D10 b);
   - S18: kasus revoke serentak di spec atau uji acceptance 2 (G2D-1);
   - S19: pola langkah realtime yang benar (G2C-2) untuk `timeline_comment_events`;
   - S20: ketergantungan job handler pada G2A-1/G2A-2, dan `deferred_insert` ganda.
5. Cakupan draf GHSA: G2D-1 sisi upstream (meta basi di Redis tanpa TTL sesudah revoke di bawah beban), serta G2D-2 dan
   G2D-3 sebagai perluasan draf DEV-45.
6. G2D-3: perlakuan fail-safe yang konsisten untuk `sort_field` ber-mask (ganti diam-diam ke creation/name atau tolak)
   dan teks DEV-45.
7. G2B-1: tiru kegagalan upstream (1067) atau catat DEV.
8. G2A-1: severity (naik bila jaminan at-least-once FR-JOB-2 untuk efek samping dianggap wajib) dan bentuk perbaikan
   (item Job per commit di Ctx job, atau pengecualian di DEV-47/DEV-29).
9. G2A-3: tiru Error Log deferred atau perluas DEV-29.
10. G2C-1: opsi (a) DEV-46 atau (b) tiru tipe Python.
11. G2A-4 (temuan samping verifikator): terima sebagai temuan, dan severity serta rutenya.
12. `todo.rs:add`: tetap tiru atau tambah pagar `name_comparable` (bagian 4.4).
13. Nama OE verifikator: kelas `v` di `oracle-sandbox.sh` atau nama `rNN` di prompt (bagian 4.4).
14. Sisa pembersihan reviewer dan verifikator lensa B (bagian 5), termasuk symlink `var` di salinan sumber reviewer B.

## 5. Lingkungan, sentuhan oracle, dan sisa pembersihan (untuk ORCH)

Sentuhan oracle hidup selama review dan verifikasi (dilaporkan agen). Tidak ada OE di oracle hidup, login sesi,
Playwright, skenario `write/`/reset, atau dokumen `e2e-`/`research-m5-` di oracle hidup:

- **Reviewer A**: hanya `docker exec grep`/`sed` atas berkas Python di container backend; tanpa HTTP.
  **Verifikator A**: `docker exec grep` saja.
- **Reviewer B**: `docker exec python` di container backend di bawah kunci bersama (versi Python/Unicode, digest
  `re \w`, nilai `cint`, `re.findall`); tanpa HTTP dan login. **Verifikator B**: tidak menyentuh oracle hidup; nilai
  `cint` upstream dihitung dari fungsi di `reference/frappe` dengan `python3 -I` lokal.
- **Reviewer C**: 25 GET ber-API key (`user_limited`, `user_perm`) di bawah kunci bersama, tanpa login. Request token
  menulis `tabUser.last_active/last_ip` (jejak K-M5-11). **Verifikator C**: tidak menyentuh oracle hidup; tulisan hanya
  ke OE r73 dan Karat pribadi.
- **Reviewer D**: GET token `user_limited` dan `user_sysmgr` (jejak `last_active/last_ip`), POST Guest
  `test_password_strength`, dan satu SELECT ke DB oracle, semuanya di bawah kunci bersama. **Verifikator D**: GET baca
  saja token `user_limited` untuk G2D-2 di bawah kunci bersama; tulisan hanya ke OE r24 (`PM.update` KT Series, dua
  Property Setter, login/logout Administrator) dan Karat pribadi.
- **Reviewer E**: hanya SELECT ke DB oracle (sesi READ ONLY, `mysql --no-defaults`) di bawah kunci bersama; tanpa HTTP.
  **Verifikator E**: tidak menyentuh oracle hidup; tulisan hanya ke OE r25 dan Karat pribadi.

Cek pencatat 15 Des ±21.52 (satu SELECT sesi READ ONLY di bawah `oracle_lock_shared`): tabSeries `'' 12`, `KT- 2`,
`KT-SER-2026- 3`, `KTS- 7`; counter Document Naming Rule tidak ada yang ≠ 0; Dashboard Settings 0; tabSessions 0;
tabError Log 0; tidak ada `/tmp/karat-oracle.lock.dirty`. Request token reviewer C dan D membuat DB oracle hidup berbeda
dari pristine di kolom `last_active/last_ip` tabUser, sehingga `reset-db --verify-only` terhadap oracle hidup gagal
sampai pemulihan berikutnya (jendela G3). Itu bukan regresi.

OE dipakai verifikator C (r73), D (r24), dan E (r25) dengan port `1977L`-`1997L` (M5-D20) dan slot `res-lock oe`;
semuanya diakhiri `oracle-sandbox.sh down --drop` (DB OE dan user-nya dibuang, slot dilepas). Verifikator A memakai
Redis privat :19642 (dimatikan `shutdown nosave`) dan container `redis:7.2` sementara (`--rm`). Logout Karat pribadi
tidak selalu sempat (verifikator C; reviewer B tanpa login), tetapi sesinya hilang bersama DROP DATABASE dan
`flush_karat_redis`.

Pemeriksaan pencatat 15 Des ±21.52: tidak ada DB atau user MariaDB `karat_m5*`, tidak ada `var/sites-karat_m5*`, tidak
ada kunci Redis `karat_m5*` di 6320, tidak ada proses `karat serve`/`worker` maupun port 19600-19999 yang listen. Disk
`/` 9,9 GB bebas, `/home` 75 GB bebas.

Sisa pembersihan yang `rm -rf`-nya ditolak izin sesi reviewer dan verifikator lensa B (masing-masing mencoba sekali;
tidak dihapus pencatat; pola K-G4-6, tabel tindakan manual [handoff-keputusan.md](handoff-keputusan.md) bagian 7):

| Sisa | Asal | Ukuran dan isi |
| --- | --- | --- |
| `target/r22-copy` | Reviewer lensa B; dipakai ulang verifikator B (target sisa yang sudah menunggu dihapus, jadi tidak ada target dir baru) | ±3,7 GB di `/home`, artefak build salinan `git archive` HEAD; tanpa rahasia. Target dir hanya dihapus gerbang atau user |
| Scratch `m5-review-g2/B/src` | Reviewer lensa B | ±29 MB di disk root, salinan `git archive` HEAD dengan **symlink `var` ke `var/` repo** (dipakai uji `doctype_validate`). `rm -rf` atas direktori tidak mengikuti symlink, tetapi alat yang mengikutinya (misalnya `rm -rf src/var/` dengan garis miring akhir atau `find -L ... -delete`) bisa menghapus isi `var/` repo. Lepas symlink lebih dulu (`unlink`) sebelum menghapus |
| Scratch `m5-verify-g2/B/src` | Verifikator lensa B | ±31 MB di disk root, salinan `git archive` HEAD dan probe uji; tanpa symlink (dicek pencatat) |

Sisa lain milik lensa tidak ada: proses Karat, DB dan user DB `karat_m5r2*`/`karat_m5v2*`, `var/sites-karat_m5*`, kunci
Redis prefix reviewer dan verifikator, OE, dan Redis privat sudah dibersihkan agen masing-masing (dilaporkan
`cleanup_done`; reviewer dan verifikator lensa B `false` hanya karena sisa di tabel ini). Sisa review G1
(`target/r13-copy`, `target/r14-copy`) masih ada dan sudah tercatat di bagian 7 handoff-keputusan.
