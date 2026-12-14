# Serah terima M5 tahap S2 (gelombang 1): harness I

S2 mengerjakan harness I ([plan.md](plan.md) bagian 3.2 S2, M5-D5 k/l, M5-D18, M5-D21, K-GATE2-12 O1/W4): pagar
oracle hidup dan penanda kotor, reset sadar-skema, dbdiff skema, celah MyISAM (W4), pemulihan cepat (O1), penjaga
seed/counter, `scripts/oracle-sandbox.sh` (OE), dan `scripts/roundtrip.sh`. Port 19302 (OE 19702/19802/19902), DB
`karat_m5s02`, `karat_m5s02_pristine`, `karat_m5s02_oe`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Pagar oracle hidup M5-D18 h butir 1: `restore_oracle`, `reset_oracle_files`, `flush_oracle_cache` `return 1` (`TIDAK-DIJALANKAN`) di luar jendela (`scripts/harness.sh: require_oracle_window`); `fsrestore::{LiveOracleTarget, live_oracle_guard, guard_live_oracle}`; `reset_files` sisi `karat-oracle` dan `dbdiff::reset_db` DB oracle hidup ditolak tanpa token jendela | selesai | `a17cbc3` |
| Penanda kotor M5-D5 k: `oracle_window_begin` menulis `<kunci>.dirty`; `oracle_dirty_clear` (hanya di jendela) menghapusnya; `oracle_lock_shared` dan `guard::acquire_shared` gagal selama penanda ada; `oracle_window_end` memperingatkan tanpa menghapus. Uji `tests/fsrestore_lock.rs` (5) dan `guard::tests::kunci_bersama_dan_jendela` | selesai | `a17cbc3` |
| `SchemaDump::load` (TABLES, COLUMNS, STATISTICS, objek non-tabel; nama DB dinormalisasi), `SchemaDump::diff -> Vec<SchemaDelta>`, sidik per tabel FNV-1a 64-bit, `combined_fingerprint(prefix)`, `non_transactional()`. **S3 boleh menyambung `SchemaDiffer` ke `schema::SchemaDump::diff`** | selesai | `334411a`, `7a25c65` |
| `scripts/oracle-sandbox.sh` v0: `serve` (Redis + gunicorn 127.0.0.1 atas `application_with_statics`, site `oracle.localhost`, DB `karat_m5sNN_oe` dipakai ulang bila komentar `snapshot:<sha>`, user DB bukan root, slot `oe` `res-lock.sh hold`), `heartbeat`, `down [--drop]`, `exec`, `status`; regex DB, tabel port M5-D6, `port_in_use`, container tahap ganda ditolak, penjaga detak, cek bind `ss`. `--self-test` 37/0 (tanpa image oracle dan tanpa slot). `serve` penuh belum dijalankan: slot OE ditolak `res-lock.sh` (swap terpakai ±8,19/8,19 GiB, ambang < 6 GiB) | selesai (penutupan 14 Des: `serve` terhadap image nyata, bagian "Penutupan 14 Des" butir 1/1a) | `261d8a8`, `bcab93c` |
| Reset sadar-skema: `DbFacts`, `plan_reset` (fungsi murni: `Skip`/`Dml`/`Rebuild`/`Sequence`/`Fail`), `execute_reset` (rebuild di luar transaksi DML, `lock_wait_timeout`/`innodb_lock_wait_timeout` sesi 60 detik, verifikasi akhir checksum + sidik), `reset_db` (rencana + eksekusi), `verify_reset` (`--verify-only`), `pristine_manifest`/`manifest_drift`; `ResetError` bertipe; `SchemaDump` + foreign key | selesai | `b20f3d0` |
| Subperintah `karat-difftest reset-db --target <db> [--pristine <db>] [--verify-only] [--manifest <f>] [--write-manifest <f> --label …]` dan `karat-difftest schema --db <db> [--against <db>] [--out <f>]` (`cmd_db.rs`, baris registrasi `main.rs`/`lib.rs`); `fixtures/pristine-v4.sums` (337 tabel, 0 objek, dari `karat_m5s02_pristine` yang dibangun `ensure_pristine_db` dari snapshot v4 `876a249b…`). Diukur di snapshot v4 (DB `karat_m5s02`): ADD COLUMN `tabKT Simple`, ADD INDEX `tabKT Child`, MODIFY `tabKT Parent`, `tabSeries`, `tabError Log` (MyISAM), sequence `kt_autoinc_id_seq` dipulihkan dalam 0,77 detik, lalu `--verify-only` lulus | selesai | `6c58927` |
| W4: `Snapshot::begin` membaca isi "sebelum" tabel dasar non-InnoDB saat `begin` (seperti sequence); `MyisamMode {Report, Gate}` dari `DIFFTEST_MYISAM` (bawaan `report` sampai G2); mode laporan menaruh selisihnya di `Delta::report` dan `compare_report` memberi baris `myisam laporan: …` (tidak menggagalkan); mode `gate` ikut `Delta::tables`/`compare`. dbdiff penuh (`dbdiff::full`, juga segmen sebelum reset) membandingkan skema kedua DB (`dbdiff skema (A = …, B = …): …`) | selesai | `c8e5fa2` |
| O1 di `scripts/harness.sh`: `restore_oracle` = `kill_idle_trx` -> `restore_db_fast` (`reset-db` dari DB pristine) -> bila gagal impor penuh lama + `restore:cadangan <alasan>` (stderr dan `KARAT_RESTORE_LOG`); `restore_karat_db` sama untuk DB + config yang sudah ada (lalu `flush_karat_redis` dan `reset_karat_files`), selain itu `karat-env.sh`; `ensure_pristine_db` mengecek manifest `fixtures/pristine-v<n>.sums` terbaru (header snapshot cocok), tercemar = bangun ulang sekali; `KARAT_RESTORE_FULL=1` memaksa impor penuh; `KARAT_DIFFTEST_BIN` memakai biner salinan. Durasi `restore_karat_db` di DB `karat_m5s02` (14 Des 07.15, host bersama): **cepat 1,6 detik** (ADD COLUMN + baris), **lama 33,9 detik** (`KARAT_RESTORE_FULL=1`; ci.md 3.4: 47,8 detik); tabel ekstra -> cadangan impor penuh 75 detik dengan baris `restore:cadangan … tabResearch S2: tabel di luar pristine` | selesai | `b5d96a8` |
| Penjaga M5-D21: crc ringkasan seed memuat `_liked_by`, `_comments`, `_user_tags`, `_assign` (bila kolomnya ada); `counters` menambah jumlah Custom Field, Property Setter, User, Role, Has Role, Custom DocPerm dan `skema tabKT* (sidik)` (H-C8); nilai informatif `info` (Notification Settings `seen` dan `desk_theme` user seed, jumlah Notification Log per `for_user`, jumlah `tabSessions` per user seed) tidak menggagalkan (`counter_drift` melewatinya, `info_drift` mencetaknya). Snapshot v4 pristine: 71 entri, DB tahap = pristine | selesai | `53d54b3` |
| Sandbox v1: `worker` (`bench worker --queue short,default,long`, siap = terdaftar di `rq:workers`), `socketio` (`node -r bind127.js apps/frappe/socketio.js`, pembungkus `net.Server.listen` ke 127.0.0.1 karena `realtime/index.js` mengikat semua antarmuka; cek bind `ss`; mencetak `export DIFFTEST_ORACLE_SOCKETIO=…`), `backup`, `restore <berkas di bawah kerja/sites>` (root MariaDB; komentar DB direset). Belum dijalankan terhadap OE (slot ditolak, swap) | selesai (penutupan 14 Des: `worker`/`socketio` terhadap image nyata, butir 1) | `86f16d4`, `bcab93c` |
| `scripts/roundtrip.sh`: langkah 1 membandingkan skema DB sumber dengan skema DB oracle sesudah suite yang sama (H-C5; `ROUNDTRIP_SCHEMA_BASE=<db>|pristine`), beda terhadap pristine informatif; Redis sementara 16380-16389 dengan penjaga detak 900 detik ala sandbox (disentuh tiap 60 detik); `schema-noop` (H-C4, `rt_noop.py`: `MariaDBTable(dt).validate(); alter()` dengan `frappe.db.sql_ddl` direkam, rollback) sebelum migrate di container yang sama, gagal bila ada DDL/galat (`schema-noop.json`). Diuji sebagian: langkah 1-3, cleanup Redis dan salinan DB, jalur gagal (image tiruan); `rt_noop.py` lolos `py_compile`. **Run penuh dengan image oracle belum** (slot OE ditolak; percobaan `res-lock.sh run oe` 07.45-08.00 gagal kode 3, swap 8.188 MiB) | selesai (penutupan 14 Des: R1-R4, butir 3) | `6824dbd`, `871f8b7`, `8a20297` |
| Skenario `write/harness/ddl_reset` (Custom Field Data: ADD COLUMN), `ddl_reset_after` (reset: Custom Field/Property Setter hilang, dokumen tanpa kolom kustom, getdoctype segar), `ddl_index` (Property Setter `search_index` + Custom Field Column Break: ADD INDEX saja), `ddl_modify` (Property Setter `length` 200 dan `fieldtype` Small Text + Column Break: MODIFY bangun ulang; judul 168 karakter diterima); semua M5, `isolation: reset`, tiga `ddl: true`, DocType v4 KT V4 Misc. `karat-difftest --check` lulus (548 skenario). **Self-check OE belum** (slot OE ditolak; juga menunggu langkah `dbdiff (skema)` runner S3) | selesai (penutupan 14 Des: self-check OE 4 lulus, butir 2) | `e910ee5`, `871f8b7` |
| `dbdiff::kill_idle_trx` (padanan `harness.sh: kill_idle_trx`) dipanggil `execute_reset` sebelum DML/rebuild, jadi juga sebelum setiap skenario reset/`ddl: true`; uji `reset_kills_idle_transaction_holding_locks` | selesai | (commit ini) |
| Self-check Karat vs Karat empat skenario `ddl_*` (harness reset + `dbdiff (skema)` jalan; Karat 501 untuk tulis Custom Field/Property Setter) | selesai | `8bd18da` |
| Sandbox `smoke` (job `frappe.ping` antrean short selesai + handshake engine.io polling socket.io), bagian 4 "Permintaan" handoff | selesai; terhadap OE lulus sesudah perbaikan `bcab93c` (butir 1a i) | `c994891`, `bcab93c` |
| `ensure_pristine_db` diserialkan `flock target/locks/pristine-<db>.lock` (`PRISTINE_LOCK_WAIT`, bawaan 900): sejak O1 `restore_oracle`/`restore_karat_db` memanggilnya dari tahap paralel `ci.sh` (mis. `rust` ‖ `e2e-oracle` sesudah snapshot berganti di G1) | selesai | `f225558` |
| Cek akhir di worktree HEAD `c994891`: clippy workspace `-D warnings` hijau; `cargo test --workspace --no-fail-fast` 1.549 lulus, 2 gagal di luar S2 (`karat-cli --test deps_registry`: `serde_json`/`thiserror` karat-zxcvbn belum di `docs/deps.md` kolom "Dipakai di", S6; `karat-http --test router::rate_limit_di_config_dijawab_d4` 500 vs 501, S8), 2 diabaikan; seluruh uji `karat-difftest` (lib 257+, `dbdiff_db` 7 dengan DB tahap, `fsrestore_lock` 5) hijau; `cargo fmt --check` gagal hanya di `karat-http/src/after_commit_cache.rs` (S7); `cargo deny check` ok | selesai | (commit ini) |
| Pembersihan: Karat pribadi 19302 dihentikan; tanpa OE/container tersisa; tanpa slot `res-lock.sh` dipegang; DROP DATABASE `karat_m5s02`, `karat_m5s02_pristine` (dan `_oe` IF EXISTS), DROP USER `karat_m5s02`/`karat_m5s02_oe` @`'%'` dan @`'10.0.2.1'` IF EXISTS; `flush_karat_redis karat_m5s02` (8 kunci); `rm -rf var/sites-karat_m5s02`; worktree `target/wt-s02` dan `target/wt-s02-target` (4,2 GB) dihapus; biner salinan di scratch dihapus; tanpa dokumen/sesi di oracle hidup | selesai | (commit ini) |
| `docs/difftest.md`: reset sadar-skema, `reset-db`/`schema`, manifest, W4, dbdiff penuh skema, penanda kotor/pagar/penjaga M5-D21, bagian "Oracle efemeral (OE, M5)" | selesai | `e689f1a` |
| Lanjutan ke-2 (14 Des 08.03-): telaah statis jalur OE terhadap `reference/frappe` dan image `karat-oracle:v16.63.1` (tanpa slot OE). Cacat `smoke`: registri yang dihitung `rq:finished:short`, padahal nama antrean upstream `<bench_id>:short` (`frappe/utils/background_jobs.py: get_queue -> generate_qname`, `frappe/__init__.py: get_bench_id`), jadi smoke OE pasti gagal "job frappe.ping tidak selesai". Perbaikan `rq_finished_short` (Lua `KEYS rq:finished:*:short` di Redis OE pribadi). `write_bind127` difaktorkan dari `socketio` dan diperketat (host pemanggil diganti, bentuk `{port}` diberi host). `--self-test` 39/0 (+2: hitungan registri hanya `<bench_id>:short`; `bind127.js` mengikat 127.0.0.1 untuk `listen(0)`, `listen("0")`, `listen(0, "0.0.0.0")`, `listen({port: 0})`, dan tanpa pembungkus node host mengikat `::`/`0.0.0.0`) | selesai | (commit ini) |

## Penutupan 14 Des

Agen penutupan S2 (workflow `wf_af18f0f5-f41`, mulai 14 Des 09.22 WIB) menutup syarat selesai yang tertahan semafor
swap, tanpa memperluas lingkup. Sejak K-M5-4 `res-lock.sh` menilai laju swap-in, bukan swap terpakai. Pemeriksaan
pertama 09.22 memenuhi: `MemAvailable` 8.300 MiB, laju swap-in 2,5 halaman/detik, swap terpakai 7.662 MiB (informasi).
**Hasil: butir (1)-(5) selesai, sehingga syarat selesai S2 (plan bagian 3.2) terpenuhi.** OE terbukti terhadap image
nyata sesudah empat perbaikan (1a). Skenario `ddl_*` tidak diubah. Pembersihan ada di bagian "Lingkungan".

| Butir penutupan | Status | Commit |
| --- | --- | --- |
| (1) `oracle-sandbox.sh serve`, `worker`, `socketio`, `smoke` terhadap image oracle `karat-oracle:v16.63.1` (`a5e0c81e96d6`, fixture-hash `32b8cad38f699454`, snapshot v4 `876a249b…`). `serve` pertama (impor snapshot) 55,5 detik, `serve` ulang dengan DB dipakai ulang 7 detik, `worker` + `socketio` 2 detik. `smoke`: job `frappe.ping` antrean short selesai lewat worker (`rq:finished:*:short 0 -> 1`, log worker `home-frappe-frappe-bench:short`) dan handshake polling socket.io `0{"sid":…`. `ss -ltnH` sungguhan: `127.0.0.1:19702` (gunicorn), `127.0.0.1:19802` (Redis), `127.0.0.1:19902` (socket.io; log upstream tetap menulis `ws://0.0.0.0:19902`, tetapi soketnya 127.0.0.1 karena `bind127.js`). Penjaga detak: `serve` + `worker` + `socketio` dengan `SANDBOX_HEARTBEAT_MAX=40` tanpa `heartbeat`, keempat container keluar sendiri ±46 detik sesudah mtime `ctl/alive` (port lepas, `--rm`), `heartbeat` lalu gagal "tidak ada container … hidup", `down` melepas slot. `down` biasa 4 detik: tanpa container sisa (`docker ps -a`), port lepas, slot `oe` bebas | selesai | (commit ini) |
| (1a) Tiga cacat OE yang hanya terlihat dengan image nyata, diperbaiki (baca-ubah-`mv` di bawah `flock target/locks/oracle-sandbox.sh.lock`). (i) `smoke`: `bench execute frappe.enqueue` keluar 1 karena `execute` mencetak nilai kembali `rq.job.Job` lewat `json.dumps` (`frappe/commands/utils.py: execute`; traceback ke stdout, jadi `smoke` gagal tanpa pesan); kini `enqueue_after_commit=True` (enqueue mengembalikan `None`, job didaftarkan saat `execute` memanggil `frappe.db.commit()`, `frappe/utils/background_jobs.py: enqueue`), galat `execute` dilaporkan. (ii) `prepare_sites`: `sites/apps.txt` bawaan image hanya `frappe`, sehingga peta modul (`frappe/__init__.py: setup_module_map -> get_all_apps`) tanpa karat_fixtures dan setiap insert DocType fixture di OE 404 "Module Karat Fixtures V4 not found" (`frappe/modules/utils.py: get_module_app`); kini `ls -1 apps` seperti configurator oracle hidup (`oracle/compose.yaml`) dan serve gagal bila karat_fixtures tidak ada. (iii) `serve` mencetak pesan impor dan `reset_karat_files` ke stdout sehingga `eval "$(… serve)"` gagal; kini ke stderr. (iv) `serve` kedua di direktori kerja yang sama gagal di `chmod -R` atas log milik uid container; kini hanya berkas milik host, dan container socket.io ikut membuka izin saat keluar. `--self-test` 39/0 (`ST_HTTP=19712 ST_REDIS=19812`) | selesai | (commit ini) |
| (2) Self-check OE keempat skenario `write/harness/ddl_*` (perintah bagian 3, biner HEAD `8c34d7f` di scratch): **4 lulus, 23 PASS, 0 FAIL**, reset 8 kali 5,1 detik. Run pertama sebelum perbaikan (1a)(ii) 19 PASS 4 FAIL: insert KT V4 Misc dan Custom Field 404 "Module Karat Fixtures V4 not found" di kedua fase, jadi cacat OE, bukan skenario; skenario tidak diubah. DDL terbukti per skenario (`--only-exact`, lalu `karat-difftest schema --db karat_m5s02_oe --against karat_m5s02_pristine`): `ddl_index` hanya `index company_name_index` + `key=MUL` (checksum `tabKT V4 Misc` tetap 0 = pristine); `ddl_modify` `title varchar(200)`, `company_name text`; `ddl_reset` kolom `custom_e2e_ddl` + Custom Field `KT V4 Misc-custom_e2e_ddl`, dokumen menyimpan nilainya; `ddl_reset_after` skema = pristine. Harapan oracle di bagian 3 terkonfirmasi apa adanya. OE vs Karat pribadi (127.0.0.1:19302, DB `karat_m5s02`): `ddl_index`/`ddl_modify`/`ddl_reset` gagal (Karat 501 D-4 untuk Custom Field/Property Setter, 417 judul 168 karakter), `ddl_reset_after` lulus (5 PASS 18 FAIL). Self-check Karat vs Karat tetap 22 PASS 1 FAIL (`ddl_modify#4`, sama dengan 8bd18da) | selesai | (commit ini) |
| (3) Run penuh `scripts/roundtrip.sh` dengan image oracle (di bawah `res-lock.sh run oe`, `TMPDIR` scratch, `ROUNDTRIP_SITES=var/sites-karat_m5s02` supaya `encryption_key` tidak dibaca dari oracle hidup). R1 garis dasar H-C4 (permintaan G1 butir d): `ROUNDTRIP_SCHEMA_BASE=pristine DIFFTEST_PRISTINE_DB=karat_m5s02_pristine scripts/roundtrip.sh karat_m5s02_pristine --copy` **LULUS** 57 detik: `schema-noop: 328 DocType tanpa DDL` (`noop_checked` 328, `ddl` dan `errors` kosong), migrate 17 detik, skema sebelum = sesudah migrate (7.325 baris). Jadi `MariaDBTable.alter` upstream idempoten untuk DB yang dibangun Frappe sendiri, dan H-C4 tidak butuh garis dasar relatif. R2 DB tulisan Karat (H-C5): `karat_m5s02` sesudah run OE vs Karat dan self-check Karat `ddl_*`, `ROUNDTRIP_SCHEMA_BASE=karat_m5s02_oe` (DB OE sesudah suite yang sama) `--copy` **LULUS** 57 detik: skema sama dengan DB OE, 3 tabel berubah (`tabActivity Log`, `tabKT V4 Misc`, `tabUser`), schema-noop 328 tanpa DDL, `get_doc` 11 dokumen tanpa galat, skema tetap sesudah migrate. Uji negatif (bukti tidak melonggar): R3a DB OE sesudah `ddl_reset` saja (kolom `custom_e2e_ddl`) sebagai pembanding, Karat tanpa DDL: **GAGAL** seperti seharusnya (`skema karat_m5s02 berbeda dari skema karat_m5s02_oe`, baris kolom `custom_e2e_ddl`); R3b keadaan yang sama dengan `ROUNDTRIP_SCHEMA_BASE=pristine`: LULUS, jadi `pristine` menyembunyikan DDL oracle yang tidak dibuat Karat; R4 `karat_m5s02` dengan `title` diubah ke `varchar(100)` (pembanding dirinya sendiri): **GAGAL** di schema-noop `ALTER TABLE `tabKT V4 Misc` MODIFY `title` varchar(140)`, padahal `bench migrate` tidak mengubah skema (sync DocType hanya bila JSON berubah). Usulan G1 di bagian "Usulan `ROUNDTRIP_SCHEMA_BASE`" | selesai | (commit ini) |
| (4) DB OE `karat_m5s02_oe` sesudah `ddl_reset` (kolom `custom_e2e_ddl` + baris): `reset-db --verify-only --manifest fixtures/pristine-v4.sums` gagal kode 1 seperti seharusnya (`tabActivity Log: Dml; tabCustom Field: Dml; tabKT V4 Misc: Rebuild; tabPermission Log: Dml; tabUser: Dml`); `reset-db` memulihkan 4 DML + 1 rebuild (`tabKT V4 Misc`) dalam 0,53 detik; `--verify-only` sesudahnya kode 0 (checksum dan sidik skema = `karat_m5s02_pristine`, pristine = manifest v4). DB OE segar sesudah impor juga lulus `--verify-only`. Runner self-check (2) memakai jalur reset yang sama di OE: 8 reset termasuk rebuild sesudah ADD INDEX dan MODIFY | selesai | (commit ini) |
| (5) `scripts/ci.sh: finalize_oracle` (HEAD `8c34d7f`, diterapkan S3 di `2dd3232`): `oracle_dirty_clear` dipanggil hanya bila `rc` 0, sesudah `reset-db --verify-only` (manifest bila ada), di dalam jendela; `oracle_window_end` sesudahnya di jalur keluar `ci.sh`. Permintaan ke G1 tidak diperlukan. Penanda `/tmp/karat-oracle.lock.dirty` tidak ada saat penutupan mulai | selesai | (commit ini) |

### Usulan `ROUNDTRIP_SCHEMA_BASE` untuk G1

Usulan: **bawaan, tanpa env** (DB site oracle sesudah suite yang sama; `scripts/ci.sh` tahap difftest memanggil
`roundtrip.sh "${DIFFTEST_DB:-karat_difftest}"` tanpa `ROUNDTRIP_SCHEMA_BASE`, dan itu dipertahankan). Alasan:

- Itu satu-satunya pembanding yang menegakkan H-C5. R3a membuktikan pembanding ber-DDL menangkap DDL yang tidak dibuat
  Karat, sedangkan R3b membuktikan `pristine` meloloskan keadaan yang sama. Jadi `pristine` melonggarkan dan bukan
  bawaan.
- Untuk suite sekarang bawaan aman. Runner memuat skenario terurut path (`main.rs: load_scenarios`, `files.sort()`) dan
  mereset sisi sebelum setiap skenario `isolation: reset`. Satu-satunya skenario `ddl: true` adalah
  `write/harness/ddl_{index,modify,reset}`, dan sesudahnya masih ada `ddl_reset_after` serta skenario reset lain sampai
  `write/www/login_footer_topbar`. Jadi di akhir run skema oracle = pristine, dan skema Karat = pristine karena Karat
  belum menjalankan DDL (S12/S16).
- Penyesuaian hanya bila suatu skenario `ddl: true` kelak tidak lagi diikuti skenario reset dalam urutan run (mis. di
  bawah `www/` atau sesudah `write/www/login_footer_topbar`). Perbaikannya ada di suite: urutan, atau skenario reset
  penutup. `pristine` hanya kenop darurat sementara dengan catatan di `history.tsv`, dan keputusan ORCH/G1.
- Nama DB eksplisit dipakai untuk run tingkat tahap terhadap OE, seperti R2 (`ROUNDTRIP_SCHEMA_BASE=karat_m5sNN_oe`).
  Dengan cara itu oracle hidup tidak perlu dibaca di luar jendela.
- H-C4 (schema-noop) tidak butuh garis dasar relatif: R1 = 0 DDL untuk 328 DocType di DB yang dibangun Frappe.

### Prosedur OE terbukti (untuk S1, S7, S8 dan gelombang 2)

Dijalankan 14 Des 09.24-09.37 WIB terhadap image `karat-oracle:v16.63.1` dengan skrip HEAD sesudah commit (1a). Skrip
sebelum (1a) tidak boleh dipakai: `eval "$(… serve)"` di sana menjalankan baris pesan sebagai perintah (baris `impor
… -> DB …` membuat berkas kosong `DB` di direktori kerja), dan insert DocType fixture di OE 404.

1. Prasyarat: `scripts/res-lock.sh mem` kode 0; `var/assets` ada (`scripts/karat-env.sh` pernah jalan); MariaDB oracle
   3320 hidup. Port dan DB per tahap `NN` (M5-D6): HTTP `197NN`, Redis `198NN`, socket.io `199NN`, DB
   `karat_m5sNN_oe`; gerbang `1979N`/`karat_m5gN_oe`, reviewer `1977L`/`karat_m5rNN_oe`.
2. Shell agen tidak menyimpan env antar-panggilan, jadi setiap panggilan menyertakan env tahap:

   ```text
   export SANDBOX_STAGE=sNN SANDBOX_DB=karat_m5sNN_oe SANDBOX_HTTP_PORT=197NN SANDBOX_REDIS_PORT=198NN \
     SANDBOX_SOCKETIO_PORT=199NN
   scripts/oracle-sandbox.sh serve > <scratch>/oe.env    # baris export saja di stdout; pesan di stderr
   eval "$(grep '^export ' <scratch>/oe.env)"            # DIFFTEST_ORACLE_KIND=oe, _URL, _DB, _REDIS, _FILES
   scripts/oracle-sandbox.sh worker                      # bila skenario butuh job (bench worker short,default,long)
   scripts/oracle-sandbox.sh socketio                    # bila butuh realtime; port wajib sudah ada saat serve
   scripts/oracle-sandbox.sh smoke                       # opsional: satu job frappe.ping + handshake socket.io
   scripts/oracle-sandbox.sh heartbeat                   # setiap <= 5 menit selama dipakai (penjaga 900 detik)
   ```

   Waktu terukur di host bersama: `serve` pertama 55 detik (impor snapshot ±40 detik ke `karat_m5sNN_oe`), `serve`
   berikutnya dengan DB dipakai ulang 7 detik, `worker` 2 detik, `socketio` < 1 detik, `smoke` 1 detik. `serve`
   memegang satu slot `oe` (`res-lock.sh hold`) sampai `down`; kode 3 = slot tidak didapat (coba lagi sampai 3 kali,
   lalu lapor ORCH). Login OE sama dengan snapshot: Administrator/admin dan user fixture `Karat#Test1`, Host
   `oracle.localhost`.
3. DB pristine untuk reset runner: `bash -c 'source scripts/harness.sh; ensure_pristine_db karat_m5sNN_pristine'`
   (28 detik, dicek terhadap `fixtures/pristine-v4.sums`). Self-check OE:
   `DIFFTEST_RESET=all DIFFTEST_PRISTINE_DB=karat_m5sNN_pristine DIFFTEST_ADMIN_DB=mysql://root:karat-oracle@127.0.0.1:3320
   DIFFTEST_KARAT_SITES=var/sites-karat_m5sNN <biner salinan>/karat-difftest --self-check --only-exact <skenario>`.
   `--only` mencocokkan substring (`--only write/harness/ddl_reset` ikut memilih `ddl_reset_after`); pakai
   `--only-exact` untuk satu skenario. Oracle (OE) vs Karat pribadi: tambah `DIFFTEST_KARAT_URL=http://127.0.0.1:193NN`,
   `DIFFTEST_KARAT_DB=mysql://root:karat-oracle@127.0.0.1:3320/karat_m5sNN`, tanpa `--self-check`.
4. `serve` ulang memakai DB OE apa adanya selama komentarnya `snapshot:<sha>`, termasuk tulisan run sebelumnya.
   Skenario `isolation: reset` dipulihkan runner; untuk pemakaian manual pulihkan dulu dengan `karat-difftest reset-db
   --admin-db mysql://root:karat-oracle@127.0.0.1:3320 --target karat_m5sNN_oe --pristine karat_m5sNN_pristine`
   (±0,5 detik) dan periksa dengan `--verify-only`.
5. Selesai: `scripts/oracle-sandbox.sh down` (DB dan direktori kerja disimpan) atau `down --drop` (DROP DATABASE,
   DROP USER `@'%'`/`@'10.0.2.1'`, hapus `target/oe/sNN`). Keduanya menulis `stop` ke `ctl/alive`, menunggu container
   keluar, lalu melepas slot (±4 detik). DB pristine tahap di-DROP sendiri.
6. OE tidak menjalankan scheduler, daemon `flow serve`, atau nginx; berkas `/assets` dan `/files` dilayani
   `application_with_statics`. Agen yang terputus meninggalkan OE yang mati sendiri ≤ 15 menit (slotnya tetap dipegang
   penahan sampai `down` atau umur 4 jam: agen pengganti menjalankan `down` dulu).

## 1. Antarmuka nyata

| Antarmuka | Path | Catatan |
| --- | --- | --- |
| `LIVE_ORACLE_PROJECT = "karat-oracle"`, `KARAT_DB_PREFIX = "karat_"`, `enum LiveOracleTarget<'a> { Db(&str), Compose(&str) }` + `is_live()`, `is_live_oracle_db(db) -> bool` | `crates/karat-difftest/src/fsrestore.rs` | DB bukan `karat_…` = DB site oracle hidup (nama acak `bench new-site`); proyek compose `karat-oracle` (tanpa beda huruf besar/kecil dan spasi tepi) = oracle hidup |
| `live_oracle_guard(target, what, inside_window: bool) -> Result<(), String>`, `guard_live_oracle(target, what)` (jendela dari env, `inside_oracle_window()`) | `crates/karat-difftest/src/fsrestore.rs` | galat diawali `TIDAK-DIJALANKAN: <what>`; **S3**: panggil `guard_live_oracle(&LiveOracleTarget::Compose(project), "FLUSHALL redis-cache oracle")` di `oracle_jobs::flush_oracle_cache` dan di jalur reset runner |
| `oracle_dirty_path()`, `dirty_path_of(lock: &Path)` | `crates/karat-difftest/src/fsrestore.rs` | `<kunci>.dirty` |
| `GuardError::Dirty(String)` | `crates/karat-difftest/src/guard.rs` | `acquire_shared` sesudah kunci bersama didapat |
| `SchemaDump { tables: BTreeMap<String, TableSchema>, objects: BTreeSet<String> }`, `SchemaDump::load(conn: &mut MySqlConnection, db: &str) -> Result<SchemaDump, DbError>`, `diff(&self, other) -> Vec<SchemaDelta>` (A = `self`), `fingerprints() -> BTreeMap<String, String>`, `combined_fingerprint(prefix) -> Option<String>`, `lines()`, `non_transactional() -> BTreeSet<String>`; `TableSchema { table_type, engine, row_format, collation, create_options, comment, columns, indexes }` + `fingerprint()` (tanpa nama tabel), `non_transactional()`; `enum SchemaDelta { TableOnly, TableAttr, ColumnOnly, ColumnDef, ColumnOrder, IndexOnly, IndexDef, ObjectOnly }` + `Display` + `table()`; `enum Side { A, B }` | `crates/karat-difftest/src/schema.rs` | beda dari teks indikatif interfaces.md bagian 9 (`read(db) -> Result<_, HarnessError>`, `diff -> SchemaDelta`): bentuk plan bagian 3.2 S2 dipakai (`load(conn, db)`, `diff -> Vec<SchemaDelta>`, galat `DbError` yang sudah ada) |
| `scripts/oracle-sandbox.sh serve` mencetak `export DIFFTEST_ORACLE_KIND=oe`, `DIFFTEST_ORACLE_URL=http://127.0.0.1:<SANDBOX_HTTP_PORT>` (Host `oracle.localhost`), `DIFFTEST_ORACLE_DB=mysql://root:…@127.0.0.1:3320/<SANDBOX_DB>` (bentuk URL sama dengan `scripts/difftest.sh`), `DIFFTEST_ORACLE_REDIS=127.0.0.1:<SANDBOX_REDIS_PORT>` (satu Redis untuk cache, antrean, socketio), `DIFFTEST_ORACLE_FILES=<kerja>/sites/oracle.localhost` | `scripts/oracle-sandbox.sh` | konsumen: runner S3 (M5-D18 h butir 2), S1/S8 dan gelombang 2 untuk jalur tulis berisiko. Env wajib `SANDBOX_STAGE` (mis. `s02`), `SANDBOX_DB`, `SANDBOX_HTTP_PORT`, `SANDBOX_REDIS_PORT`; direktori kerja bawaan `target/oe/<tahap>` |
| `DbFacts { sums, schema }` + `DbFacts::load(admin, db)`, `enum TableAction { Skip, Dml, Rebuild, Sequence, Fail(String) }`, `plan_reset(now: &DbFacts, pristine: &DbFacts) -> Vec<(String, TableAction)>`, `execute_reset(admin, target, &Pristine, &plan) -> Result<ResetStats, ResetError>`, `reset_db(admin, target, &Pristine) -> Result<ResetStats, ResetError>` (dulu `DbError`; runner hanya memakai `to_string()`), `verify_reset(admin, target, &Pristine) -> Result<(), ResetError>`, `describe_plan`, `ResetStats { tables, rebuilt, sequences }`, `Pristine { db, sums, schema, seq_next }` + `facts()`, `pristine_manifest(&Pristine, snapshot) -> String`, `manifest_drift(&Pristine, manifest) -> Vec<String>`, `enum ResetError { Db, Refused, BadTarget, Plan, Verify }` | `crates/karat-difftest/src/dbdiff.rs` | beda dari teks indikatif interfaces.md bagian 9 (`TableAction { Keep, Restore, Recreate }`, `plan_reset(target, pristine, checksums)`): bentuk plan bagian 3.2 S2 / ci.md 7.2 dipakai. `Plan` = jatuh ke pemulihan penuh; `Refused` = pagar, tanpa cadangan |
| `karat-difftest reset-db` (kode 0 berhasil, 1 gagal/beda/`TIDAK-DIJALANKAN`/`Plan`, 2 salah pakai atau galat koneksi), `karat-difftest schema`; koneksi admin `--admin-db`/`DIFFTEST_ADMIN_DB`, atau `DIFFTEST_ORACLE_DB` | `crates/karat-difftest/src/cmd_db.rs` (`ResetDbArgs`, `SchemaArgs`, `run_reset_db`, `run_schema`, `check_db_name`) | **S3**: `scripts/ci.sh: finalize_oracle` menambah `reset-db --target <db oracle> --pristine <pristine> --verify-only --manifest fixtures/pristine-v4.sums` (ci.md 7.2) |
| `restore_db_fast DB`, `restore_fallback_note DB ALASAN`, `pristine_manifest_file`, `_difftest_bin` (`KARAT_DIFFTEST_BIN`), env `KARAT_RESTORE_FULL`, `KARAT_RESTORE_LOG` (TSV `restore:cadangan<TAB>db<TAB>alasan`) | `scripts/harness.sh` | **S3**: `ci.sh` mengisi `KARAT_RESTORE_LOG=$logdir/restore.tsv` dan menyalin barisnya ke `history.tsv` (plan 3.2 S2 "baris `restore:cadangan <alasan>`") |
| `enum MyisamMode { Report, Gate }` + `from_env()`/`parse()`, `Snapshot::begin_with(opts, mode)`, `Snapshot::non_transactional()`, `Delta::report: BTreeMap<String, TableDelta>`, `compare_report(deltas, cfg, norms, key, labels, tol) -> Vec<String>` (baris diawali `myisam laporan: `); `dbdiff::full` menambah baris `dbdiff skema (A = <label a>, B = <label b>): <SchemaDelta>` | `crates/karat-difftest/src/dbdiff.rs` | **S3**: runner memanggil `compare_report` sesudah `compare` dan mencatat jumlah barisnya (`difftest:myisam laporan`, plan 3.2 S3) tanpa menggagalkan; `DIFFTEST_MYISAM=gate` sesudah aturan Error Log S9 (G2) |
| `KIND_INFO`, `SEED_META_COLUMNS`, `SCHEMA_KT_KEY`, `info_drift(before, after) -> Vec<String>`; `counter_drift` melewati `KIND_INFO` | `crates/karat-difftest/src/guard.rs` | **S3**: `main.rs: run_counters --compare` dan penjaga run (`live_guard`) mencetak `info_drift` sebagai catatan (tidak menggagalkan) |
| `require_oracle_window WHAT`, `oracle_is_dirty`, `oracle_dirty_desc`, `oracle_dirty_clear` | `scripts/harness.sh` | **S3**: `scripts/ci.sh: finalize_oracle` wajib memanggil `oracle_dirty_clear` bila semua langkah akhirnya lulus (sebelum `oracle_window_end`); tanpa itu setiap `ci.sh full` meninggalkan oracle "kotor" dan semua pemakai kunci bersama ditolak sampai jendela berikutnya |

## 2. Cara uji

- `cargo test -p karat-difftest --test fsrestore_lock` (kunci sementara `KARAT_ORACLE_LOCK`, aman saat agen lain
  memegang kunci oracle sungguhan; program `docker` tiruan di `PATH` untuk pagar).
- `cargo test -p karat-difftest --lib fsrestore guard::tests::kunci_bersama_dan_jendela schema`.
- `KARAT_TEST_SITES=$PWD/var/sites-karat_m5s02 cargo test -p karat-difftest --test dbdiff_db` (DB sementara
  `<db>_s2sa`/`_s2sb`/`_s4t`/`_s4p`, dihapus sesudahnya).

- `scripts/oracle-sandbox.sh --self-test` (Redis sementara `karat-m5-st<pid>-oe-*-redis` di 127.0.0.1:19802, port
  uji `ST_HTTP`/`ST_REDIS` bawaan 19702/19802; direktori uji `target/oe-selftest.*` dihapus sendiri).
- OE: `export SANDBOX_STAGE=s02 SANDBOX_DB=karat_m5s02_oe SANDBOX_HTTP_PORT=19702 SANDBOX_REDIS_PORT=19802;
  eval "$(scripts/oracle-sandbox.sh serve)"`, `scripts/oracle-sandbox.sh heartbeat` setiap <= 5 menit,
  `scripts/oracle-sandbox.sh down [--drop]`.

## 3. Skenario

Semua di `scenarios/write/harness/`, milestone M5 (di atas gerbang M4 sampai S26b), `isolation: reset`; daftar untuk
jendela gerbang (reset/ddl): `ddl_index` (ddl), `ddl_modify` (ddl), `ddl_reset` (ddl), `ddl_reset_after` (reset).

| Skenario | Harapan oracle (self-check OE) | Harapan Karat sekarang |
| --- | --- | --- |
| `ddl_reset` | Custom Field `KT V4 Misc-custom_e2e_ddl` + `ADD COLUMN`; dokumen menyimpan kolom; getdoctype memuat field; `dbdiff (skema)`: kolom baru di kedua fase | gagal (Karat belum DDL: S12/S16) |
| `ddl_reset_after` | reset `Rebuild` `tabKT V4 Misc`; daftar Custom Field/Property Setter KT V4 Misc kosong; dokumen tanpa `custom_e2e_ddl`; getdoctype = sebelum DDL | lulus bila reset sadar-skema Karat benar |
| `ddl_index` | Property Setter `search_index` + Column Break: `ADD INDEX company_name_index` saja (checksum `tabKT V4 Misc` tetap) | gagal (tanpa DDL) |
| `ddl_modify` | `MODIFY title varchar(200)`, `MODIFY company_name text` (bangun ulang; isi "sebelum" dari pristine, tanpa ERROR 1412); judul 168 karakter diterima | gagal (panjang 140, tanpa DDL) |

Belum dijalankan terhadap oracle mana pun (lihat "Lingkungan"). Self-check Karat vs Karat (14 Des 07.44, biner HEAD
`65bd879` di scratch, Karat pribadi 127.0.0.1:19302 DB `karat_m5s02`, `DIFFTEST_RESET=karat`,
`DIFFTEST_PRISTINE_DB=karat_m5s02_pristine`): 4 skenario, 22 PASS, 1 FAIL; reset 8 kali 7,3 detik; langkah `dbdiff
(skema)` runner S3 (`SchemaDumpDiff` atas `schema.rs`) PASS di ketiga skenario `ddl: true`. Tulis Custom Field dan
Property Setter di Karat = 501 (D-4, belum diport S12/S16), jadi Karat tidak menjalankan DDL; satu FAIL =
`ddl_modify#4` (Karat menolak judul 168 karakter dengan 417 di kedua fase, sehingga `capture n` tidak ada). Itu bukti
"gagal di Karat"; harapan oracle di tabel di atas.

Perintah self-check OE untuk G1 (atau S2 bila slot tersedia):

```text
export SANDBOX_STAGE=s02 SANDBOX_DB=karat_m5s02_oe SANDBOX_HTTP_PORT=19702 SANDBOX_REDIS_PORT=19802
eval "$(scripts/oracle-sandbox.sh serve)"
DIFFTEST_RESET=all DIFFTEST_PRISTINE_DB=karat_m5s02_pristine DIFFTEST_ADMIN_DB=mysql://root:karat-oracle@127.0.0.1:3320 \
  DIFFTEST_ORACLE_HOST=oracle.localhost target/debug/karat-difftest --self-check \
  --only write/harness/ddl_index --only write/harness/ddl_modify --only write/harness/ddl_reset \
  --only write/harness/ddl_reset_after
scripts/oracle-sandbox.sh down --drop
```

## 4. Permintaan ke tahap lain dan ke gerbang

- **S3 (`scripts/ci.sh`, gel. 1)**. Status (diperiksa lanjutan ke-2 S2, 14 Des 08.05): butir 1-5 sudah diterapkan S3
  di `339b258` (`finalize_oracle` memanggil `oracle_dirty_clear` hanya bila `rc` 0 dan menjalankan `reset-db
  --verify-only`; `KARAT_RESTORE_LOG` + `restore_history`; runner `compare_report` -> `myisam_report_lines` ->
  `difftest:myisam`; `info_drift` di `counters --compare` dan penjaga run; diuji `scripts/ci-parallel-test.sh` 8h/8i).
  Butir 6 menunggu keputusan ORCH/G1.
  1. `finalize_oracle`: sesudah semua langkah akhir lulus, panggil `oracle_dirty_clear` sebelum `oracle_window_end`
     (M5-D5 k). Tanpa itu setiap `ci.sh full` meninggalkan `<kunci>.dirty`, dan semua pemakai kunci bersama
     (`difftest.sh`, Playwright `TARGET=oracle`, `karat-difftest`) ditolak "oracle kotor" sampai jendela berikutnya.
  2. `finalize_oracle`: tambah `difftest_bin reset-db --admin-db mysql://root:…@127.0.0.1:3320 --target "$db"
     --pristine "$pristine" --verify-only --manifest "$(pristine_manifest_file)"` (ci.md 7.2; langkah akhir M5-D5 a).
  3. Isi `KARAT_RESTORE_LOG=$logdir/restore.tsv` untuk tahap yang memanggil `restore_oracle`/`restore_karat_db`, lalu
     salin barisnya (`restore:cadangan<TAB>db<TAB>alasan`) ke `history.tsv`.
  4. Runner: panggil `dbdiff::compare_report` sesudah `compare` dan catat jumlah baris `myisam laporan` (baris
     `difftest:myisam laporan` di `history.tsv`, plan 3.2 S3), tanpa menggagalkan.
  5. `main.rs: run_counters --compare` dan penjaga `live_guard` mencetak `guard::info_drift` sebagai catatan.
  6. `scripts/roundtrip.sh` langkah 1 kini membandingkan dengan skema DB oracle sesudah suite yang sama (H-C5). Selama
     skenario M5 di atas gerbang M4, skenario `ddl: true` terakhir di run (tanpa skenario reset sesudahnya) bisa
     meninggalkan DDL di oracle tetapi tidak di Karat; bila itu terjadi di `ci.sh full` sebelum S26b, `ci.sh` boleh
     memanggil roundtrip dengan `ROUNDTRIP_SCHEMA_BASE=pristine` sampai skenario DDL bergerbang (keputusan ORCH/G1).
     Skenario `write/harness/ddl_*` S2 tidak meninggalkan DDL (`ddl_reset_after` me-reset sesudahnya).
- **Pemilik `e2e/tests/global-setup.ts`** (tidak ada di `owners.tsv` gelombang 1; usul S3 atau G1): penjaga counter
  Playwright `TARGET=oracle` masih memakai rumus seed lama `CRC32(name|modified)`. Selaraskan dengan M5-D21
  (`IFNULL` kolom `_liked_by`, `_comments`, `_user_tags`, `_assign` yang ada di tabel, urutan
  `guard::SEED_META_COLUMNS`) dan tambah jumlah Custom Field/Property Setter/User/Role/Has Role/Custom DocPerm; tanpa itu
  like/komentar/tag/assign atas seed dari spec Playwright tidak terdeteksi penjaga Playwright (penjaga
  `karat-difftest counters` sudah).
- **G1**: (a) self-check OE empat skenario `ddl_*` (bagian 3) dan uji asap `oracle-sandbox.sh serve`/`worker`/
  `socketio` (satu job `frappe.ping` lewat `bench --site oracle.localhost execute frappe.enqueue --kwargs
  '{"method":"frappe.ping"}'` dan satu handshake socket.io polling) bila S2 tidak sempat (slot OE ditolak);
  (b) sesudah fixture v5: `reset-db --pristine <pristine v5> --write-manifest fixtures/pristine-v5.sums --label
  snapshot:<sha256 snapshot v5>` dan commit; manifest v4 tetap untuk snapshot v4; (c) `DIFFTEST_MYISAM=gate` baru
  sesudah aturan Error Log S9 (G2); (d) sebelum memercayai `schema-noop` (H-C4) di `roundtrip.sh`, jalankan dulu garis
  dasar pada salinan pristine: `ROUNDTRIP_SCHEMA_BASE=pristine DIFFTEST_PRISTINE_DB=<pristine> scripts/roundtrip.sh
  <pristine> --copy` (di bawah `res-lock.sh run oe`). `schema-noop` harus kosong untuk DB yang dibangun Frappe sendiri.
  Bila tidak kosong, berarti `MariaDBTable.alter` upstream tidak idempoten untuk DocType itu
  (`frappe/database/mariadb/schema.py: alter`, mis. `MODIFY` berulang karena representasi default). Pemeriksaan H-C4
  lalu perlu dibandingkan relatif terhadap garis dasar itu, dan itu keputusan ORCH/G1. Jangan melonggarkannya diam-diam;
  (e) `oracle-sandbox.sh smoke` sebelum `8ae9520` selalu gagal (registri `rq:finished:short`, padahal antrean upstream
  `<bench_id>:short`), jadi pakai skrip HEAD. Backend oracle hidup juga menjalankan daemon `flow serve --uds …`
  (`frappe/flow/daemon/lifecycle.py`, dinyalakan dari hook `after_install`/`after_migrate`). Itu tidak dibuat ulang
  oleh `serve` OE (hanya gunicorn, flag sama dengan `start.sh` image). Tidak ada skenario M5 yang diketahui
  membutuhkannya. Bila skenario Flow muncul, bandingkan dulu.

## 5. Ukuran dibanding plan bagian 8

Plan: produksi 1.550-2.150 baris Rust/shell, uji 600-850, 4 skenario. Realisasi (14 Des 07.50, `git diff --numstat
481c844..HEAD` atas berkas S2; uji unit inline dipisah dengan menghitung modul `tests`):

| Bagian | Produksi | Uji |
| --- | --- | --- |
| Rust `schema.rs`, `cmd_db.rs`, tambahan `dbdiff.rs`, `guard.rs`, `fsrestore.rs`, `lib.rs` | ±1.560 | ±500 (unit inline) |
| Shell `oracle-sandbox.sh` (605 baris, termasuk self-test ±120), `harness.sh` (+±250), `roundtrip.sh` (+±90) | ±825 | ±120 (self-test) |
| `tests/dbdiff_db.rs`, `tests/fsrestore_lock.rs` | | +487 |
| Skenario | | 4 (`write/harness/ddl_*`) |

Total produksi ±2.385 (1,1× batas atas; `loc.py stages` menghitung 1.644/-73 harness Rust termasuk uji inline, shell
tidak dihitung), uji ±1.110 (1,3× batas atas). Di bawah ambang 2× plan bagian 8. Data `fixtures/pristine-v4.sums` (338
baris) dibangkitkan.

## Registri

Tidak ada baris stub atau deviasi milik S2 sejauh ini.

## Notice

Tidak ada.

## Upstream map

Tidak ada (harness).

## Lingkungan

- **Slot OE tidak pernah didapat** (14 Des 06.40-07.50): `scripts/res-lock.sh mem` terus "TIDAK memenuhi" karena swap
  terpakai 8.119-8.191 MiB dari 8.191 MiB (ambang < 6.144 MiB), walau `MemAvailable` 5,3-8,8 GiB. Akibatnya `oracle-sandbox.sh
  serve`/`worker`/`socketio`/`smoke`, self-check OE empat skenario `ddl_*`, dan run `scripts/roundtrip.sh` versi baru
  belum pernah dijalankan; semuanya diserahkan ke G1 (bagian 4) bila S2 tidak sempat. Perlu tindakan ORCH/user atas swap
  host (sama dengan laporan S1).
- Build dan uji S2 memakai worktree `target/wt-s02` (`CARGO_TARGET_DIR=target/wt-s02-target`, ±4,2 GB di `/home`),
  karena WIP tahap lain (mis. `scenario.rs` S3 pukul 06.47) membuat working tree utama tidak terkompilasi. Berkas S2
  disalin ke worktree hanya untuk build/uji; edit dan commit dari working tree utama.
- Insiden: `9fea43a` (S3) ikut membawa baris `pub mod cmd_db;` dan registrasi `Cmd::ResetDb`/`Cmd::Schema` milik S2
  yang belum di-commit (patch dari `git diff` seluruh berkas); `b61bf3b` (S3) membatalkan baris `lib.rs`-nya saja,
  sehingga biner `karat-difftest` HEAD tidak terkompilasi sampai `6c58927` (S2) meng-commit `cmd_db.rs` dan barisnya.
- `make check` di HEAD `c994891` gagal di `cargo fmt --check` karena `crates/karat-http/src/after_commit_cache.rs:14`
  (S7, `1306bd0`), bukan berkas S2; clippy dan test workspace dijalankan terpisah (hasil di "Progres"): dua uji gagal
  di luar S2 (`deps_registry` S6, `router` S8).
- Percobaan terakhir `scripts/res-lock.sh run oe --label S02-roundtrip -- scripts/roundtrip.sh karat_m5s02 --copy`
  (07.45-08.00) gagal kode 3: "memori di bawah ambang: MemAvailable 8390 MiB, swap terpakai 8188 MiB". Tidak ada
  ambang yang dilonggarkan.
- Sisa di scratch `m5-s02/` hanya log, salinan skrip, dan pesan commit (tanpa rahasia); tidak ada penghapusan yang
  ditolak izin. Satu perintah yang memanggil `restore_oracle` (untuk membuktikan pagar menolak di luar jendela)
  ditolak pengklasifikasi izin; pagar itu sudah dibuktikan `tests/fsrestore_lock.rs::pagar_oracle_hidup_tanpa_token`
  dengan `docker` tiruan, tanpa menyentuh oracle.
- `cargo deny check`: advisories, bans, licenses, sources ok (tanpa dependency baru).
- **Lanjutan ke-2 (14 Des 08.03-)**: tree bersih saat mulai, tanpa proses/container/slot S2 tersisa. `make check` di
  HEAD `fd45785` hijau (1.558 lulus, 0 gagal, 2 diabaikan; fmt S7 dan uji S6/S8 sudah diperbaiki pemiliknya). Slot OE
  tetap tidak tersedia: `res-lock.sh mem` 08.03-08.14 swap terpakai 8.159-8.181 MiB (ambang < 6.144), `MemAvailable`
  8,0-8,8 GiB. Swap dipegang layanan berumur panjang (dua `mariadbd` ±1,4 dan ±1,1 GiB, beberapa proses `node` ±1
  GiB, `gunicorn`, sesi desktop), bukan proses Karat. Swap tidak akan turun sendiri ke bawah ambang tanpa
  `swapoff -a && swapon -a` (sudo, tindakan user) atau penghentian layanan. Ambang tidak dilonggarkan. Sebagai ganti,
  jalur OE ditelaah statis (baris Progres terakhir; satu cacat `smoke` diperbaiki di `8ae9520`). Container sekali pakai
  dari image oracle hanya dipakai untuk `cat /usr/local/bin/start.sh` (`--rm`, tanpa DB/Redis/server). Satu
  percobaan `node --version` di image berhenti karena batas waktu klien 30 detik, tanpa container tersisa
  (`docker ps -a --filter ancestor=…` kosong). Versi node image tidak diketahui. Pembungkus `bind127.js` diuji dengan
  node host v22.
- **Penutupan 14 Des (09.22-09.50 WIB)**. Saat mulai tree bersih, tanpa proses/OE/slot S2 tersisa, penanda `.dirty`
  tidak ada. `res-lock.sh mem` memenuhi sepanjang penutupan (K-M5-4: `MemAvailable` ±8,3 GiB, laju swap-in 0,5-2,5
  halaman/detik, swap terpakai 7.662 MiB hanya dicetak); slot `oe` selalu langsung didapat. Oracle hidup tidak disentuh
  (tanpa request, tanpa kunci bersama); hanya `docker exec karat-oracle-backend-1 cat …/modules.txt` (baca) untuk
  membandingkan image dengan container hidup, dan `mariadb-dump` DB tahap lewat container `db` oleh `roundtrip.sh --copy`.
  - Koreksi catatan lanjutan ke-2 di atas: percobaan `node --version` itu **meninggalkan container `romantic_pasteur`**
    (image `karat-oracle:v16.63.1`, status `Created`, dibuat 08.07 WIB, `AutoRemove` true, tidak pernah start).
    `docker rm romantic_pasteur` ditolak izin sesi penutupan; perlu tindakan manual user/ORCH.
  - Insiden kecil penutupan: `source` berkas keluaran `serve` lama (sebelum (1a)(iii)) menjalankan baris `impor … -> DB
    karat_m5s02_oe` sebagai perintah dan membuat berkas kosong `DB` di akar repo (09.28). Berkas itu dihapus 09.32
    sebelum commit apa pun dan tidak pernah masuk index. Itu bukti cacat (iii), yang kini sudah diperbaiki.
  - Biner salinan untuk uji panjang: `karat` dan `karat-difftest` HEAD `8c34d7f` di scratch `m5-s02/bin`.
  - Pembersihan: Karat pribadi 19302 dihentikan; OE `down --drop` (DB `karat_m5s02_oe`, user `@'%'`/`@'10.0.2.1'`,
    `target/oe/s02` terhapus); DROP DATABASE `karat_m5s02`, `karat_m5s02_pristine`; DROP USER `karat_m5s02`
    `@'%'`/`@'10.0.2.1'`; `flush_karat_redis karat_m5s02` (8 kunci); `rm -rf var/sites-karat_m5s02`; tanpa container
    `karat-m5-s02-*`/`karat-rt-S02-*`, tanpa slot `res-lock.sh`; salinan DB roundtrip `karat_m5s02*_rt*` dihapus skrip.
    `rm` scratch `m5-s02/bin` (dua biner salinan ±168 MB di disk root `/tmp`), `m5-s02/rt` (kosong), dan `m5-s02/cj.txt`
    (cookie sesi Administrator OE 127.0.0.1:19702; OE sudah dihancurkan, jadi sesinya mati) **ditolak izin**; perlu
    dihapus manual. Sisa scratch lain hanya log dan pesan commit tanpa rahasia.
  - Cek akhir HEAD `8a20297`: `make check` hijau (1.565 lulus, 0 gagal, 2 diabaikan); `cargo deny check` advisories,
    bans, licenses, sources ok; `oracle-sandbox.sh --self-test` 39/0.
