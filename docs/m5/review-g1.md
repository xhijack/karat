# Review G1 M5 (M5-D20): daftar periksa, temuan mentah, verifikasi, usulan rute

Review adversarial satu putaran per lensa sesudah gerbang G1 (fixture v5), dijalankan 14 Des 2026 di workflow
`wf_af18f0f5-f41`, sesudah jendela kedua `G1-fixture-v5-2` ditutup (`oracle_window_end` 19.01 WIB) dan oracle
dipulihkan ([plan.md](plan.md) bagian 3.3 baris G1, [handoff-wave1.md](handoff-wave1.md)). Ada lima lensa:

- **A**: kontrak dan infrastruktur dokumen/cache (S1, S7);
- **B**: harness dan CI (S2, S3), termasuk bukti "tidak melonggarkan", pagar oracle hidup, `.dirty`, serta bind dan
  detak OE;
- **C**: antrean dan kerangka CLI (S5);
- **D**: auth (S6, S8), termasuk paritas zxcvbn;
- **E**: fixture v5 (S4).

Peran, waktu (WIB, dari timestamp transkrip, indikatif), HEAD, port, dan DB:

| Peran | Agen | Waktu | HEAD | Port dan DB |
| --- | --- | --- | --- | --- |
| Reviewer | `review G1 A`..`E` | 19.05–19.28 (A sampai 19.21, B 19.19, C 19.17, D 19.28, E 19.24) | `906cabc`; kode `crates/` terakhir `d702512` | A `karat_m5r11` :19611; B `karat_m5r12_pristine` tanpa serve; C tanpa DB (uji di salinan `git archive` dengan `CARGO_TARGET_DIR=target/r13-copy`); D `karat_m5r14` :19614; E `karat_m5r15` :19615 |
| Verifikator | `verifikasi G1 A`..`E` | 19.17–19.34 (C 19.17–19.23, B 19.19–19.24, A 19.21–19.30, E 19.24–19.29, D 19.28–19.34) | `0fbf922`; beda dari `906cabc` hanya `docs/m5/owners.tsv`, `docs/m5/handoff-keputusan.md`, `scripts/commit-own-test.sh`, tidak menyentuh berkas temuan | A `karat_m5r21` :19621 dan OE `karat_m5r21_oe` :19761/19861 (slot `res-lock oe`); B DB sekali pakai `karat_m5r22_probe`; C tanpa DB; D `karat_m5r24` :19624; E `karat_m5r25` :19625 |
| Pencatat | `catat review G1` (commit `-s ORCH`) | mulai 19.34 | `0fbf922` | – |

Aturan yang berlaku (M5-D20, M5-D5, M5-D6, M5-D21, plan bagian 9):

- Daftar periksa ≤ 15 butir per lensa ditulis ORCH sebelum review (teks butir di bagian 1 sama dengan prompt
  reviewer). Reviewer bekerja ≤ 90 menit dan mengembalikan butir berstatus checked atau unchecked.
- Reviewer dan verifikator tidak menyunting repo dan tidak menulis ke oracle hidup, kecuali jejak login dan request
  token yang diizinkan (K-M5-11, M5-D5 h; dicatat di bagian 5). Jalur tulis diverifikasi di OE
  (`scripts/oracle-sandbox.sh`) atau di Karat pribadi.
- Setiap temuan diverifikasi skeptis oleh agen verifikasi terpisah per lensa dengan putusan CONFIRMED, PLAUSIBLE, atau
  ditolak. Pemilahan memakai aturan K32: jalur M5 atau keamanan masuk M5, masukan eksotis yang sudah fail-closed masuk
  M7.
- Hanya temuan CONFIRMED kelas blocker (acceptance atau keamanan) yang memblokir gelombang berikutnya. Sisanya
  diperbaiki `G1-fix` paralel dengan gelombang 2, atau ditulis sebagai permintaan di handoff tahap pemilik bila path-nya
  dimiliki tahap gelombang aktif (M5-D22 c). Butir unchecked dibawa sekali ke G2, lalu ke laporan.
- Repo publik (K-M5-2): bukti diringkas tanpa rahasia. Token fixture disebut dengan nama usernya (API key ada di
  `CLAUDE.md`). Path scratch disingkat `m5-review-g1/<lensa>/` (reviewer) dan `m5-verify-g1/<lensa>/` (verifikator).

Dokumen ini ditulis agen `catat review G1` dari data review dan verifikasi yang diserahkan orchestrator. Pencatat tidak
mengulang bukti dan tidak memutuskan rute. Bagian 4 hanya berisi usulan untuk ORCH.

## Ringkasan

- **Daftar periksa**: 75 butir (A 15, B 15, C 15, D 15, E 15). 58 checked dan 17 unchecked: A1, A4, A15; B3, B5, B7,
  B8; C7, C11, C15; D1, D2, D3, D15; E5, E11, E13. Butir unchecked dibawa ke G2 (bagian 4.3).
- **Temuan**: 19 (A 3, B 5, C 3, D 5, E 3). Semuanya CONFIRMED oleh verifikator; tidak ada PLAUSIBLE atau yang ditolak.
- **Severity akhir**: 0 blocker, 2 major, 17 minor. Kedua major adalah G1E-1 (DocType fixture v5 berstatus `Unported`
  di Karat) dan G1B-2 (`requireRestoredRun` bisa lolos ke oracle hidup). Severity G1B-2 dinaikkan verifikator dari
  minor. Menurut M5-D20 gelombang 2 tidak terblokir, tetapi kedua major disarankan selesai sebelum tahap yang terdampak
  mulai (bagian 4.1).
- **Milestone**: semua M5.
- **Menyentuh keamanan produk**: G1A-2 (`remove_attach` dengan `fid` bukan str; Karat sudah fail-safe, kandidat
  perluasan draf GHSA upstream) dan G1D-1 (kebijakan password menerima password yang ditolak upstream sesudah S17
  memasangnya di `User.validate`).
- **Menyentuh pagar oracle hidup atau sumber daya host** (keamanan harness, bukan produk): G1B-2, G1B-4, G1B-3.

## 1. Daftar periksa per lensa

Status dan catatan berasal dari reviewer dan diringkas pencatat. Kolom "Temuan" merujuk bagian 2 dan 3.

### Lensa A: kontrak dan infrastruktur dokumen/cache (S1, S7)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| A1 | `interfaces.md` bagian 2, 4, 5, 7, 11 vs HEAD (signature, visibilitas, klaim pemakaian) | unchecked | Signature yang terkunci di bagian 2/4/5/7 cocok dengan HEAD: `AfterCommit::Enqueue`, `Invalidate::{UserCache,DoctypeCache}`, `push_after_commit`, `after_commit_cache::clear_{user,doctype}_cache`, `DocController::{init,perm_log_options,db_insert}`, `VirtualRegistry`, `insert_perm_log`, `clear_user_cache_all`, `clear_global_cache`, `SiteCache::clear_site`, `PERSISTENT_CACHE_KEYS`, `name_comparable`, `auth_name`. Ada tiga ketidakcocokan: nama privat di bagian 11, klaim C14 yang basi di bagian 5, dan petunjuk antre ganda di bagian 2 | G1A-3 |
| A2 | Kerangka `AfterCommit::{Enqueue, Invalidate::UserCache/DoctypeCache}` di kedua runner (`run_ready` akhir request dan `CommitFlush` per commit) | checked | `karat-http/src/after_commit.rs:101-115` `run_item` menangani Enqueue dan Invalidate. `CommitFlush` (:233-256) menjalankan semua item selain Job pada commit itu juga, dan `apply_invalidate` (:295-321) meneruskan ke `after_commit_cache`. Runner lain memakai `run_ready` yang sama: `pipeline.rs:1149/1160`, `karat-cli sites.rs:159`, `karat-jobs inline.rs:244`, `testing.rs:45`. `AfterCommitQueue::on_commit` membuang antrean rollback dan `on_rollback` membuang antrean commit, sama dengan `database.py` commit/rollback | – |
| A3 | DEV-46 di `delete_doc`, `delete_items`/`delete_bulk` (`delete_doc_json`) dan `__Auth` (`save_passwords_doc`) | checked | `delete.rs:96-113` memeriksa `name_comparable` per nama sebelum `exists` (Missing bila `ignore_missing`, selain itu `DoesNotExistError` tanpa pesan). `delete_doc_json` (:600-622) mengubah bool menjadi Int dan elemen list/dict lewat `delete_doc`. `auth_name` dipakai di `validate.rs:700`. Registry `StrOrInt` (`registry.rs:732-738`) mengubah bool menjadi int seperti pydantic. Ada uji `naming::tests` dan `delete_db.rs:dev46_nama_bukan_str`; skenario `non_str_name` dan `delete_items_bool_name` lulus di OE dan OE vs Karat (handoff-s01 Penutupan) | – |
| A4 | DEV-46 di jalur nama lain (`client.*`, `assign_to`, `get_open_count`, `remove_attach`, `getdoc`/`get`/`set_value`) | unchecked | `client.get`, `getdoc`, `set_value`, `cancel`, `get_password`, dan `has_permission` dengan int memuat dokumen pertama yang cocok dan mengecek izin atas dokumen itu (tiru, di luar K1; review-g0 A1). Cabang child `client.delete` aman karena `row_name_is` meniru `row.name == name`. `assign_to.remove`/`remove_multiple` masih 501 (S14). Pagar `get_open_count` (`notifications.rs:99`) belum punya uji yang gagal bila pagar dicabut; ini sudah tercatat (review-g0 R0A-3 "Sisa", handoff-wave1 bagian 8 butir 9). `frappe.desk.form.utils.remove_attach` (`fid` int/bool) ikut terlindungi pagar `delete_doc`, tetapi tidak tercatat di DEV-46 maupun U5 K1 | G1A-2 |
| A5 | `clear_user_cache(user)` dan pengulangan after-commit/after-rollback (M5-D11 a) | checked | `session.rs:240-301`: `hdel_names` atas `USER_CACHE_KEYS` (17 kunci = `cache_manager.py:user_cache_keys`), `delete_keys user:<u>*`, `defaults::<u>`/`__default`/`__global`, lalu `queue_repeat` lewat after_commit dan after_rollback. Upstream tidak mengulang; pengulangan adalah keputusan M5-D11 a (bukan DEV). Uji `clear_user_cache_diulang_dan_semua_user` memakai prefix terisolasi (A9). Informatif: login (`login.rs:161`) kini menjalankan dua SCAN `user:<u>*` atas Redis 6320 | – |
| A6 | `clear_doctype_cache(doctype)` dan `clear_doctype_cache_all`: isi Redis, L1, pengulangan sesudah commit dan rollback | checked | `karat-meta cache.rs:275-300` dan `317-421` sesuai `cache_manager.py:132-195`: parent DocField/Custom Field Table, `*{dt}*` tanpa `karat:jobs`/`sched`, hdel `doctype_cache_keys`, `doctype_meta::<dt>`, `notification_count:<dt>`, `notifications::*`, `is_table`/`doctype_modules`, epoch Meta/Singles, dan publish. Bedanya, Karat menjalankan query parent sebelum menghapus Redis, sedangkan upstream `clear_single(doctype)` lebih dulu; dampaknya kecil. Belum ada pemanggil di jalur tulis produksi | G1A-3 (b) |
| A7 | `clear_user_cache_all` (`clear_user_cache()` tanpa user) | checked | Hash utuh dan `defaults::*` dihapus, lalu `clear_global_cache` lewat jembatan `register_global_cache`; jembatan tanpa penyedia memberi galat komposisi bertipe. Urutan sama dengan `cache_manager.py:101-104`. `clear_notifications` tidak relevan karena Karat tidak menyimpan hitungan di Redis | – |
| A8 | `clear_global_cache` dan `clear_site_cache` (pola persisten, tanpa FLUSHALL, hanya prefix site) | checked | `GLOBAL_CACHE_KEYS` (29) = `global_cache_keys` upstream ditambah dua kunci website; ditambah `clear_user_cache('Guest')`, `website_page::*`, epoch All, dan publish. `clear_site` memanggil `delete_pattern_keep('*', PERSISTENT_CACHE_KEYS)` dengan `make_key '<db>\|'` (`cache.rs:233, 371-390`); pola `karat_x\|` tidak cocok dengan `karat_x_pristine\|`. Daftar persisten = `hooks.py:persistent_cache_keys` ditambah `karat:jobs:*`/`karat:sched:*` | – |
| A9 | L1 berbatas (TTL 600 detik, 1.024 kunci FIFO) dan subscriber yang tersambung ulang membuang L1 | checked | `EpochMap::bounded` (`cache.rs:604-735`) hanya dipakai meta dan form meta (`karat-meta cache.rs:53-54`), sesuai M5-D11 c. Entri kedaluwarsa tidak dikembalikan dan FIFO membatasi jumlah. `bus.rs:138-145` memanggil `bump_all(All)` saat tersambung dan saat putus. Ada uji `epoch_map_berbatas_ttl_dan_fifo` | – |
| A10 | Uji dua AppState `perm_two_appstate.rs` (registri produksi, request pertama B benar, aturan A9) | checked | Memakai `karat_cli::registry()` dan dua `AppState` pada site yang sama. Request pertama B sesudah commit benar untuk role dan User Permission; meta B diperiksa dengan polling. Uji ini satu-satunya tes di binernya dan biner berjalan berurutan, jadi syarat serial A9 terpenuhi. Catatan: dok kepala mengklaim hanya field user itu yang disentuh, padahal uji juga menghapus `defaults::__default/__global` dan kunci `*KT Simple*`, serta meng-commit perubahan `tabDocType.description` KT Simple selama ±10 detik. Interleaving yang menjadi alasan pengulangan sesudah commit dibuktikan uji unit antrean, bukan uji ini | – |
| A11 | `add_seen`/`add_viewed` dan padanan `commit_after_response` | checked | `load.rs:208-292` cocok dengan `document.py:2089-2132` (`track_seen`, `read_only`, `issingle`, `parse_json`, View Log dengan `ignore_permissions`). Beda waktu dan perilaku saat gagal tercatat di DEV-29 (K-M5-13). Risiko: `ctx.flags.commit=true` meng-commit seluruh transaksi GET getdoc, sedangkan upstream `sync_database` me-rollback GET lalu menjalankan callback di transaksi sendiri. Di HEAD tidak ada tulisan lain di getdoc; port onload yang menulis (S17) perlu memperhatikannya | – |
| A12 | Dispatch onload lewat registri di getdoc; `after_hooks` tanpa cek konfigurasi untuk onload | checked | `run_onload_dispatch` (`load.rs:40-45`) memanggil `dispatch::run_method(Onload)`; internal tanpa `Use::Load` tetap D-4 dan izin dicek sebelum `virtual_stub`. Klaim `d03c7b1` diverifikasi di upstream: `document.py:1589-1592` `run_notifications` keluar untuk onload; `webhook` `supported_events`, `server_script_utils` EVENT_MAP, dan `automation_engine` METHOD_TRIGGER tidak memuat onload. `savedocs` masih memakai `run_onload` lama (S17, K-M5-8) | – |
| A13 | Pagar `doc_events` DocType M5 (ToDo notification count, Google Contacts, Flow Session) | checked | Cocok dengan `hooks.py:266-276` (Contact after_insert/on_update, DocShare on_trash). Syarat no-op sama dengan `google_contacts.py:213-260` dan `flow_session.py:466-469`; selain itu D-4 berjangkar S-DOC-12/S-DOC-08. Teks S-DOC-08/10/12/16 dan S-HTTP-02 sudah diterapkan di `docs/stubs.md` | – |
| A14 | Virtuals (`User.active_sessions`) dan Permission Log umum (`perm_log.rs`) | checked | `active_sessions` (`virtuals.rs:98-154`) sama dengan `user.py:160-195`: user lain mendapat `[]`, query tanpa ORDER BY, mask 4+10, `is_current` lewat `sid_hash`, AttributeError untuk sessiondata bukan dict. `make_perm_log`/`insert_perm_log` cocok dengan `permission_log.py:34-71`. Risiko desain: kontrak "None = tanpa log" berbeda dengan upstream `get_permission_log_options(...) or {}`, dan `perm_log.rs:33-35` menjawab `Ok(true)` untuk controller Rust apa pun sehingga pagar manifest `doc_events.rs:312-325` dilewati. Port gelombang 2 yang lupa override akan kehilangan log diam-diam; belum ada uji pagar. Di HEAD satu-satunya controller ber-perm_log adalah Report, dan Report meng-override | – |
| A15 | `get_open_count`: K11 tiru, timeout (`{"count": []}` dan `"?"`), kesetaraan bentuk galat | unchecked | K11 benar: `get_doc_count` memakai `run_list` tanpa izin, `get_list` berizin hanya di child tables. Timeout: `max_statement_time` selalu dipulihkan, handler berjalan di task tokio yang tidak dibatalkan bila klien pergi (`pipeline.rs:84`), `is_statement_timeout` hanya menerima `OperationalError '(1969, '`, dan hitungan yang timeout menjadi `"?"`. Satu cabang berbeda dari oracle: item tanpa fieldname dashboard | G1A-1 |

### Lensa B: harness dan CI (S2, S3)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| B1 | Tidak melonggarkan: diff skenario M1-M4 dan `dbdiff.yaml`/normalize sejak `9f123c9` | checked | `git diff --name-status 9f123c9..HEAD -- scenarios/`: 14 A, 9 M. Enam skenario `read/meta` M2 hanya dipartisi ulang: himpunan langkah 376 sebelum dan 383 sesudah, `comm -23` kosong (tidak ada DocType hilang), tanpa duplikat, dan semua 766 langkah tetap `expect_same: [status, body, raw]`. `delete_items_bool_name` (M4) hanya menambah dua langkah DEV-46; langkah 4 tetap tegas. `review_items_int_join` (K-M5-16): asersi `[status, error_shape, body.exc_type, body.exception, body._server_messages]` dan db_check Deleted Document dipindah utuh ke KT AutoInc; tiga langkah KT Simple ber-DEV-46 diikuti langkah baca DB tegas, dan baris DEV-46 menyebut ketiga skenario. `dbdiff.yaml` hanya menambah `decrypt_invalid` satu token literal; `normalize.rs` hanya menambah `mask_calc_time`. Jangkar awesomebar `desk-user-limited` sesuai upstream (`awesome_bar.js` maxItems 99 di baris 111, index 100 di baris 415) | – |
| B2 | Pagar reset/FLUSHALL/berkas oracle hidup (`fsrestore`, runner, `harness.sh`, `oracle_jobs`) dan validasi token | checked | `dbdiff.rs:check_target` (`guard_live_oracle` sebelum query) dipanggil `reset_db` dan `execute_reset`; `runner.rs:139 live_oracle_fence` dipanggil `reset_side_inner` sebelum menunggu job, reset, dan flush; `oracle_jobs.rs:301 flush_oracle_cache` menolak di luar jendela untuk proyek apa pun; `fsrestore.rs:109` untuk compose `karat-oracle`; `harness.sh` `require_oracle_window` di `flush_oracle_cache`, `restore_oracle`, dan `reset_oracle_files`. Token dicocokkan dengan berkas `.window` dan pid penahan wajib hidup (`/proc` di Rust, `kill -0` di bash). Token palsu ditolak (B3) | – |
| B3 | Pagar cakupan write/desk/auth K-M5-8 (`live_scope_fence`, `--fence-check`, `difftest.sh`, helper E2E) | unchecked | Biner HEAD di scratch: `--fence-check --self-check --only-exact write/harness/settle_job` rc 2, `--only read/meta/getdoctype_all_1` rc 0, `--self-check` tanpa `--only` rc 2 (266 dipagari), `KARAT_ORACLE_WINDOW=wfake` rc 2. Pagar menilai `scenario.name`, dan `--check` menegakkan name sama dengan path relatif. `difftest.sh` memanggil `--fence-check` sebelum `oracle_lock_shared` dan restore. Celahnya di sisi E2E | G1B-2, G1B-4 |
| B4 | `.dirty` dan `finalize_oracle` (clear hanya rc 0 sesudah verify), konsumen kunci bersama | checked | `oracle_window_begin` menulis `.dirty` segera sesudah jendela didapat (`harness.sh` 177-230). `_oracle_shared_clean` dan `guard::acquire_shared` menolak selama penanda ada. `finalize_oracle` (`ci.sh` 322-357) menjalankan `restore_oracle`, `verify-v*.sql`, `counters --compare`, `verify_files`, lalu `reset-db --verify-only --manifest`; `oracle_dirty_clear` hanya bila rc 0, dan `oracle_window_end` tidak menghapus penanda. Saat review hanya ada `/tmp/karat-oracle.lock`, tanpa `.dirty`/`.window`. Konsumen kunci bersama (`difftest.sh`, `e2e-oracle-local.sh`, `bench.sh`, `record-*`) memakai `oracle_lock_shared`. Catatan: bila snapshot berganti tanpa manifest baru, `pristine_manifest_file` hanya memperingatkan (terdokumentasi) | – |
| B5 | OE: bind 127.0.0.1, penjaga detak, regex DB, user DB, pembersihan | unchecked | Semua container `--network host`; gunicorn `--bind=127.0.0.1:$HPORT`, redis `--bind 127.0.0.1`, socket.io lewat `bind127.js`; `sandbox_bind_ok` menolak baris LISTEN selain `127.0.0.1:port`. Regex DB, user DB per DB (bukan root), dan DROP USER `@'%'`/`@'10.0.2.1'` sesuai M5-D18. Penjaga detak juga mengikat `kill -0` proses utama. Celah: batas env penjaga detak | G1B-3 |
| B6 | `reset-db`, `plan_reset`, verify, manifest, DdlSnapshot | checked | `plan_reset` (`dbdiff.rs:1269`) memberi Fail untuk objek di luar pristine, tabel ekstra atau hilang, perubahan jenis, sidik sequence, dan tabel ber-FK yang skemanya berubah; checksum yang tidak diberikan server berujung Dml. `execute_reset` memeriksa ulang target, `kill_idle_trx` hanya pada DB target, lalu verifikasi akhir. Oracle tanpa kolom auto_increment (information_schema), jadi DML reset tidak menggeser counter AI. Bukti independen: `karat_m5r12_pristine` dari snapshot v5 cocok dengan `pristine-v5.sums`. `reset-db --verify-only` atas DB oracle hidup saat review rc 1 hanya karena `tabActivity Log: Dml; tabUser: Dml`, yaitu jejak login reviewer lain sesudah `oracle_window_end` (bagian 5); bukan regresi. `verify-v5.sql` = 0 beda | – |
| B7 | roundtrip schema-noop dan `ROUNDTRIP_SCHEMA_BASE` | unchecked | `rt_noop.py` meniru `DBTable.sync` (schema.py: is_new → create, selain itu alter). `frappe.db.sql_ddl` di-patch, dan `run_alter` memanggilnya lewat lookup atribut, jadi semua DDL tertangkap. UPDATE `change_nullability` di-rollback; `get_meta(dt, False)` membaca Custom Field dari DB. Lulus hanya bila `noop_checked > 0`, ddl kosong, dan errors kosong; keluaran rusak berarti GAGAL. Bawaan base = DB oracle sesudah suite (H-C5). Celah: env warisan `ROUNDTRIP_SCHEMA_BASE` | G1B-5 |
| B8 | `ci.sh` paralel (propagasi rc), acceptance map, history | unchecked | `run_pair` melaporkan status tahap latar dan kegagalan `prepare_pair` lewat `report_stage` (failed=1). `env -u KARAT_ORACLE_WINDOW cargo test` di tahap rust benar. Logika oracle-restored/`oracle_dirty` aman untuk urutan full. Uji lokal: `ci-parallel-test` 90/0, `ci-e2e-report-test` 105/0, `ci-stats --self-test` 0 gagal. Risiko sisa tanpa temuan: batas H9 @M5 (`e2e-karat.sh`, G1) memotong log per byte saat npx bergerbang selesai, sehingga baris `Karat M1:` dari request bergerbang yang masih terbang sesudah batas dinilai sebagai laporan | G1B-1 |
| B9 | Retry-After bertoleransi | checked | Upstream `rate_limiter.py:181` `str(max(frappe.cache.ttl(cache_key), 1))`. `validate_tolerance` menolak wildcard, `$len`, root raw/shell/status, n di luar 1..=60, dan path di luar `expect_same`; `ci.sh` menjalankan `--check`. `align_leaf` hanya menyamakan jenis yang sama (angka JSON atau desimal biasa) dengan selisih ≤ n. Satu-satunya pemakai, `send_login_link_rate`, memakai n=5 pada dua langkah 429 | – |
| B10 | `res-lock` K-M5-4 | checked | `res-lock.sh` baris 67-69: 3 GiB, 512 halaman/detik, sampel 2 detik, tanpa env. Perbandingan delta ≤ 1024, jadi 512,5 ditolak; `pswpin` menurun atau tak terbaca = galat 1; swap terpakai hanya dicetak. Saat review `mem`: MemAvailable 5952 MiB, swap-in 5,5/detik, swap 6879 MiB, rc 0. Env `RES_LOCK_MEMINFO/VMSTAT/VMSTAT2` (VMSTAT2 melewati sleep) memang diizinkan K-M5-4 | – |
| B11 | `check-m4-docs` K-M5-5 | checked | Sesudah "## 14. Keputusan Gate 2", angka registri dan Status `CLAUDE.md` dibaca lewat `git show 9f123c9:<rel>` (baris 283-296); commit tak terbaca berarti error. Self-test punya kasus Gate 2 positif dan negatif. Run saat review: "mode final, 0 peringatan, LULUS". Catatan kecil: `--stamp-rev` diterima juga di luar `--self-test`, tetapi `ci.sh` tidak memakainya | – |
| B12 | False-pass runner: dbdiff skema, self-check, TIDAK-DIJALANKAN, catatan dbdiff | checked | `schema_report` gagal bila salah satu sisi galat atau ada baris yang hanya ada di satu sisi; `NoSchemaDiff` menggagalkan skenario. Skenario reset/ddl di `read/www` terhadap oracle hidup dilaporkan TIDAK-DIJALANKAN (gagal). Catatan `apply_rule` (decrypt gagal) masuk lines db_check sehingga langkah gagal (`runner.rs` sekitar baris 2161-2166). `dbdiff_on` mematikan self-check dbdiff hanya untuk non-reset | – |
| B13 | Penjaga counter M5-D21: `guard.rs` vs `global-setup.ts` | checked | `ROW_PROBES` TS (`global-setup.ts:94`) sama dengan `guard.rs:283` (User Permission, Custom Field, Property Setter, User, Role, Has Role, Custom DocPerm, sidik skema `tabKT*`). Keduanya membaca `seed-docs.txt` yang sama (v5, `d6d54ba`), dan rumus kolom meta mengikuti `read_seed_digests` | (cakupan: G1E-3) |
| B14 | dbdiff `__Auth` `decrypt_invalid` sempit (G1) | checked | `dbdiff.rs:767-775`: hanya token yang persis sama dibiarkan literal; token terdaftar yang bisa didekripsi dilaporkan sebagai aturan basi; kegagalan lain lewat note yang menggagalkan db_check. `decrypt_invalid` wajib bersama `decrypt` dan berbentuk token Fernet; uji repo memastikan nilainya = `seed.py:BADTOKEN` | – |
| B15 | K-M5-16 `review_items_int_join` tanpa asersi hilang | checked | Lihat B1. Tujuan skenario (TypeError join 500 untuk item int, item sukses tetap ter-commit, item teks 200) diuji tegas di KT AutoInc dengan LinkExistsError dinamis lewat KT Types; isolation menjadi reset (sequence). Langkah KT Simple ber-DEV-46 diikuti GET dengan db_check `tabKT Simple` dan Deleted Document yang tegas | – |

### Lensa C: antrean dan kerangka CLI (S5)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| C1 | `run_enqueue` (`karat-core/src/jobs.rs:408-519`) menjalankan langkah 1-13 jobs.md 2.1 dalam urutan `background_jobs.py:enqueue` 121-255 | checked | Urutan sama baris demi baris dengan upstream 160-255. Dua beda disengaja dan tercatat: hasil `now=True` dibuang (`Ok(None)`, karena signature `Option<JobId>` terkunci), dan `validate_queue` dijalankan pemanggil sebelum `EnqueueRequest` dibuat (upstream melewati validasi bila `now=True`). Kasus `job_name=""` (`or` vs `unwrap_or`) tidak terlihat dari luar | – |
| C2 | `create_job_id`/uuid4 dan semantik dedup (queued/started → None tanpa galat, status lain → delete lalu lanjut; tanpa `job_id` → ValidationError "paramater") | checked | Cocok dengan upstream 164-180 dan 728-760. Oracle lewat `docker exec` python dengan `frappe.init` saja: `create_job_id('')` = `oracle.localhost\|\|<uuid4>`, `create_job_id('a:b')` = `oracle.localhost\|\|a\|b`, sama dengan `jobs.rs:105-129` | – |
| C3 | `now=True` dan `is_async=False` (kwarg lama `async`) di Ctx dan transaksi pemanggil; `enqueue_after_commit` diabaikan; dedup lebih dulu | checked | `jobs.rs:478-486` cocok dengan upstream 194-196. Karat tidak punya `frappe.in_test`, jadi `is_async=False` selalu call_directly (setara di luar uji). `InlineQueue::call_now` (`inline.rs:409-421`) memanggil handler pada Ctx pemanggil tanpa `frappe.local.job`, sama dengan `frappe.call`. Uji `now_dan_async_false_langsung`, `now_di_ctx_pemanggil` | – |
| C4 | QueueOverloaded (`cint(conf.max_queued_jobs) or 500` + 50 per site, `count >= max`, judul, indikator, 503, juga untuk `enqueue_after_commit`) | checked | Cocok dengan `_check_queue_size` 796-814; `error.rs:117` memberi 503. `primary_action` "Monitor System Health" tidak dipasang; tercatat di handoff-s05 dan tidak terjangkau dengan antrean Inline karena `queue_len` hanya menghitung envelope hasil push. Begitu antrean Redis S10 aktif, beda ini terlihat untuk Administrator (bagian 4.4) | – |
| C5 | `validate_queue`: pesan dan urutan `get_queues_timeout`, tipe ValidationError, timeout 300/300/1500 | checked | Oracle (baca): `get_queues_timeout` = `{'short': 300, 'default': 300, 'long': 1500}`; `validate_queue('x')` memberi ValidationError "Queue should be one of short, default, long" dengan indikator merah. Sama dengan `jobs.rs:184-193` dan `QueueName::default_timeout` | – |
| C6 | Urutan `AfterCommit::Enqueue` terhadap commit dan rollback (siap sesudah commit, dibuang saat rollback atau commit gagal, savepoint tidak membuang, `CommitFlush` dan `run_ready_in` sebelum respons) | checked | `after_commit.rs` (core) `on_commit`/`on_rollback`, `tx.rs` `rollback_to` tanpa reset (= `database.py:1262-1264`), `CommitFlush` (`karat-http after_commit.rs:231-253`; Enqueue langsung, Job ditunda ke akhir), dan `pipeline.rs:1144-1149` (commit lalu `run_ready_in`) cocok dengan `database.py:rollback` 1260-1279. Uji `enqueue_after_commit_rollback_dan_commit` | – |
| C7 | Antrean Inline dan DEV-29: terikat commit, `flags.commit`, FIFO, bertingkat, kegagalan hanya di-log, status dedup (InlinePending) mengikuti siklus commit dan rollback | unchecked | `InlinePending` tidak dibersihkan saat rollback maupun sesudah job selesai di Ctx yang sama, sehingga enqueue dedup berikutnya tidak menjalankan job. Uji `rollback_membuang_job` berdokumen "dedup sesudahnya tidak terhalang" tetapi tidak menguji dedup. Bagian lain sesuai DEV-29 (teks S5 diterapkan G1, K-M5-13) | G1C-1 |
| C8 | Serialisasi `JobEnvelope` dan `JobInfo` sama dengan `queue_args`/`frappe.local.job`; `job_name = job_name or method_name`; `user = session.user` | checked | `jobs.rs:254-287` cocok dengan interfaces.md bagian 1; ada uji bolak-balik JSON. `failure_ttl`/`result_ttl` tidak dibawa envelope; S10 membacanya dari conf saat push. `after_job` (CallbackManager) hanya dipakai `email/smtp.py` | – |
| C9 | `KARAT_JOBS_BACKEND` (kosong/inline = Inline; redis = galat bertipe sampai S10; nilai lain ditolak; dipakai `karat serve` dan SiteRunner) | checked | Binary `target/debug/karat` (build 10.56, kode S5) disalin ke scratch. `KARAT_JOBS_BACKEND=redis` dan `=rq` keduanya rc 1 dengan pesan bertipe, sebelum bind. Pesannya tercetak dua kali (dicatat di C11) | G1C-3 |
| C10 | Registri job (duplikat ditolak, salinan `reg.jobs()`, method tidak terdaftar = ImportError saat job dijalankan, Ctx job seperti `execute_job`) | checked | `registry.rs:1120-1157`, `karat-jobs lib.rs:install` dipanggil sesudah `registry()` di `composed_registry`, dan `after_commit_jobs.rs:job_ctx_for/as_job_ctx`. Uji `inherit_bridges_menyalin_semua_jembatan` menjaga paritas jembatan. Belum ada pemanggil `ctx.enqueue` di jalur produksi | – |
| C11 | `GlobalOpts`, `get_sites`, `get_site` sesuai `bench_helper.py:get_sites` dan `commands/__init__.py:get_site`; exit 2/1; pesan SiteNotSpecified/IncorrectSitePath | unchecked | Urutan resolusi (all, nama, `FRAPPE_SITE`, `default_site`, `currentsite.txt` sebagai peringatan), teks peringatan, dan kode keluar 2/1 cocok dengan upstream 112-132 dan `pass_context`. `CliError::Config/Io/Backend` mencetak pesannya dua kali di stderr | G1C-3 |
| C12 | `SiteRunner::run` (init, connect Administrator, `RequestHead::none`, jembatan dan Dispatcher, commit/rollback, antrean after-commit, galat commit = Db) | checked | `sites.rs:118-157` cocok dengan pola `commands/*` dan `config.py:_get_site_config` ("<site> does not exist."). Commit gagal diperlakukan sebagai rollback untuk antrean. Pool CLI 2 dan AppConfig bawaan baru relevan untuk S10/S21. Uji DB `site_runner_db` tidak dijalankan ulang (G1 melaporkan `make check` hijau) | – |
| C13 | `update_site_config`/`update_common_site_config` (kunci, flock, poll 0,05 detik, timeout 30 detik, koersi, tulis tmp, `copymode`, `os.replace`) | checked | Dibandingkan dengan `installer.py:721-766` dan `synchronization.py:filelock`; cocok. Oracle memakai filelock 4.2.12 (`UnixFileLock`, flock, poll bawaan 0,05, berkas kunci tidak di-unlink di Unix), jadi semantik yang ditiru benar; hanya catatan versi dan lisensinya yang salah. Kasus tepi `--sites .` di bagian 4.4 | G1C-2 |
| C14 | Registri oracle_methods sesudah karat-cli menjadi lib + bin | checked | `d1bf750` hanya mengganti path `main.rs` menjadi `lib.rs`; asersi tetap. `oracle-methods.json` belum dibangkitkan ulang di v5 dan K-M5-19 sudah tercatat G1, jadi bukan temuan baru | – |
| C15 | Registri dokumen S5 (DEV-29, stubs, upstream-map, deps.md, notice filelock, ADR 0006) | unchecked | DEV-29 memuat kalimat M5 S5, `upstream-map` baris 86-88 ada, dan `deps.md` mencantumkan karat-jobs. Notice filelock salah versi dan lisensi | G1C-2 |

### Lensa D: auth (S6, S8) dan paritas zxcvbn

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| D1 | Paritas karat-zxcvbn dengan zxcvbn-python lewat property test dengan seed BARU terhadap oracle hidup (baca, kunci bersama), termasuk `raw` | unchecked | Seed `d14e5eed01` (300 kasus): 299/300, kasus 274 gagal. Seed `7e57c0de42` (600): 597/600, kasus 131, 494, 560 gagal. Akarnya dua: 10**19 (kasus 274, 494) dan tie repr float (kasus 131, 560). Klaim handoff-s06 "900/900" hanya berlaku untuk seed `5a0c0b6e` dan `9f31c2d4e5`. Korpus property tidak pernah mengirim `user_data` eksplisit dan membuang karakter kontrol | G1D-2, G1D-3 |
| D2 | Lower/upper/Cased/Case_Ignorable karat-zxcvbn vs CPython 3.14 (Unicode 16.0.0), eksaustif | unchecked | Dump CPython dari image oracle (`docker run --rm --network none`); replika `pystr.rs` atas 1.112.064 code point. Hanya 1 beda: U+0295 (islower dan konteks sigma akhir). İ, sigma, ß/ẞ, ligatur, kontrol, dan elemen `user_data` non-str (dict, float, bool, null, list) sama saat dibandingkan live | G1D-1 |
| D3 | IndexError/ValueError: kontrak K-M5-10, pemetaan ke FrappeError, jalur HTTP | unchecked | Perilaku sesuai upstream: `"ab12345\n"` memberi 500 `{"exc_type":"ValueError"}` (bentuk Guest seperti `report_error`), password kosong 200 `{}`. Error Log 500 masih D-4 sampai S9 dan tidak diuji di oracle hidup karena menulis Error Log. interfaces.md:285 tidak memuat varian `ZxcvbnError::Internal(String)` | G1D-4 |
| D4 | Data terbangkit (frequency_lists, adjacency_graphs, unicode.json), SHA256SUMS, sumber upstream, atribusi K-M5-18 | checked | `sha256sum -c SHA256SUMS`: ketiga JSON OK. Delapan baris sumber upstream diverifikasi generator di container (`gen-zxcvbn-data.sh --check` tidak dijalankan ulang). `THIRD_PARTY_NOTICES.md` memuat bagian zxcvbn-python, Dropbox, dan sumber data (baris 1433-1490). `unicode.json` hanya berisi isdecimal/isspace/assigned, padahal properti huruf besar/kecil juga perlu (G1D-1) | – |
| D5 | Method `test_password_strength` (allow_guest, `{}` bila kebijakan mati, `user_data` dari sesi atau eksplisit, `str()` elemen non-str, null, potongan 128, fallback json.dumps untuk int besar) | checked | Kode dibandingkan dengan `user.py:1186-1221` dan `password_strength.py`. Sekitar 20 permintaan Guest langsung (oracle vs Karat :19614) sama, termasuk `user_data` campuran dan int besar. Batas fallback salah di 10**19 | G1D-2 |
| D6 | `handle_password_test_fail` dan `get_feedback` Frappe vs `user.py:1584-1608` dan `password_strength.py` | checked | Urutan warning/suggestions, fallback "Better add…", `if "feedback" in feedback`, warning None, ValidationError 417 dengan title dan indicator red cocok. Cabang `repeated_char`, `l33t_entropy`, dan `english` mati di 4.5.0, jadi tepat tidak ditiru. Integrasi `User.validate` milik S17 | – |
| D7 | Kebijakan password (`enable_password_policy`, `minimum_password_score`, passed butuh skor > 0) | checked | `password_policy.rs:133-149` dan `:318-321` cocok (cint untuk passed, `int(x or 2)` untuk feedback). Selain kasus U+0295, hasil passed sama di semua uji live | – |
| D8 | `@rate_limit` di router v1 dan v2 (urutan, kunci `rl:<modul.fungsi>:<identitas>:<detik>`, SET NX EX + INCRBY, Retry-After, methods, limit dinamis) | checked | `rate_limit.rs:30-155` dan `pipeline.rs:814-838` dibandingkan dengan `rate_limiter.py:104-191`. v1 dan v2 lewat `call_whitelisted`; cek methods sebelum counter; kunci persisten `rl:*` dan `rate-limit-counter-*` dipertahankan `clear_cache` (`karat-core cache.rs:44-45`). `send_login_link_rate` lulus di OE dan jendela G1. Jalur 429 non-JSON (`rate_limiter.respond()` None) hanya diuji unit, tanpa bukti oracle | – |
| D9 | `@rate_limit` di `frappe.call` dalam proses (`Dispatcher::call` → `call_checked`), tanpa jalur handler yang melewati counter | checked | Pemanggil `(spec.handler)`: `pipeline.rs:810` (jalur unchecked `run_doc_method`, tanpa `@rate_limit` upstream), `:826` (`bind_checked`), `api/mod.rs:55` (`call_checked`), dan karat-jobs (tanpa request, dilewati seperti `not frappe.request`). Tidak ada jalur yang lolos | – |
| D10 | `conf.rate_limit` RateLimiter (Redis mentah, header X-RateLimit-*, Retry-After, update sesudah respons, 429) | checked | Dicek di tingkat kode terhadap `rate_limiter.py:15-101` dan `app.py:220, 270, 420`. Oracle tidak punya `conf.rate_limit` dan config oracle tidak boleh diubah, jadi buktinya hanya uji unit | – |
| D11 | Login tracker dan lockout (urutan authenticate, hash, ambang `>`, jendela, tracker IP, fail-open) | checked | `login.rs:202-276` dan `tracker.rs` vs `auth.py:268-301` dan `:516-638`: urutan, kunci (`c.name`), pesan, dan SecurityException 500 cocok; baca-tulis non-atomik ditiru. `login_lockout` 20/20 di jendela G1 | – |
| D12 | `send_login_link`: rate limit, cabang D-4 S-AUTH-15 sesudah counter, tanpa enumerasi user | checked | `login.rs:656-680` vs `www/login.py:133-149`. Limit `or 5` dan nilai negatif setara. Respons tidak bergantung pada keberadaan user | – |
| D13 | `get_password`, `frappe.client.get_password`, `get_decrypted_password_strict`, `ignore_save_passwords` | checked | `password.rs`, `client.rs:488-498`, `crypto.rs:176-200`, dan `validate.rs:665-781` vs `document.py:3475-3506`, `client.py:356-364`, `utils/password.py:23-48`. `read/auth/get_password` lulus di G1, termasuk `kt5-badtoken` 417 | – |
| D14 | `update_password(ctx, user, pwd, logout_all_sessions)` | checked | `karat-auth password.rs:117-133` dan `user.rs:355-368` cocok dengan `utils/password.py:137-177`; `clear_sessions`/`get_sessions_to_clear` (M4) cocok dengan `sessions.py:52-95` | – |
| D15 | Kebocoran informasi (enumerasi user, timing, traceback) dan skenario DEV-54 (ADR 0008 B2) | unchecked | Pesan login dan timing ditiru dari upstream: Karat :19614 user tidak ada 0,016-0,023 detik vs user ada 0,047 detik (`find_by_credentials` tanpa pbkdf2, sama seperti `user.py:1036`). DEV-54 fail-safe sudah benar, tetapi komentar skenario `login_fail_cold_cache` tidak akurat soal cakupan db_diff off | G1D-5 |

### Lensa E: fixture v5 (S4)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| E1 | Isi fixture v5 F1-F12 cocok dengan catatan pemilik (users.md, timeline.md, customize.md, auth.md, jobs.md 5.4) dan pilihan handoff-s04 bagian 1 | checked | Diperiksa terhadap DB dari snapshot v5 dan oracle (baca). KT Customize: Data/Int/Currency precision 3/Select/Link/Check/Date/Small Text/Text Editor/Table, code KT5-DUP ganda, description 175 karakter. KT Perm Target: `secret` permlevel 1, Link KT Simple. KT Timeline: `assigned_to`, Comment HTML Quill milik `user_limited`, markdown, `published=1`, Like, ToDo Open/Closed/Cancelled, DocShare everyone, 2 Version, Communication `kt5-comm-1..3` (termasuk Automated Message) dengan File URL remote. User v5, role, Role Profile, User Group, dan Session Default ada; Email Account 0 (v4 dan v5). Tiga penyimpangan dari catatan pemilik berdasar: KT Timeline dipakai alih-alih KT Simple, DefaultValue Administrator `kt_simple` tidak diambil, F1 opsional tidak diambil | – |
| E2 | `verify-v5.sql` menangkap beda (uji mutasi); pengecualian v5 di empat cek v2 tidak melonggarkan | checked | Oracle hidup: 133 baris, JUMLAH BEDA 0. Mutasi dalam transaksi yang di-ROLLBACK di `karat_m5r15`: tertangkap isi Comment kt5, Document Follow, Communication, User Group Member, `Notification Settings.enabled`, DocShare everyone, DefaultValue Administrator. Lolos: `Notification Settings.seen`, hash password dan `api_secret` user v5 (hash user v4 juga lolos sejak v4), `ToDo.description`, Notification Log baru, `desk_theme`. Celah ini tertutup `pristine-v5.sums` (mutasi `seen` terdeteksi manifest) dan info M5-D21, jadi bukan temuan. Bagian v1-v4 dibanding `verify-v4.sql` hanya menambah eksklusi `kt5-%` dan user v5, yang diperiksa ulang di bagian v5 | – |
| E3 | Snapshot v5: sha256, `files.tar`/`files-v4.sha256` tetap, beda tabel v4→v5 hanya tabel seed + derau migrate | checked | sha256 snapshot `44ce63ff9e64…`, `files.tar` `c972d331…` = v4. Diff per tabel: 7 tabel baru (tabKT v5); data berubah persis sesuai handoff-s04 bagian 5, tanpa perubahan DDL tabel lama. Baris v4 di tabUser, DocType, Comment, DocShare, File, DefaultValue, DocField, DocPerm hanya bertambah. Yang diganti hanya derau migrate (Workspace Flow beserta Link/Shortcut/Has Role, Navbar Item, Installed Application); tabSingles hanya beda `modified` Navbar/Installed Applications/System Settings | – |
| E4 | `pristine-v5.sums` cocok dengan snapshot dan `reset-db` menangkap drift | checked | `reset-db --pristine karat_m5r15 --manifest fixtures/pristine-v5.sums`: cocok (344 = 341 tabel + 3 sequence). Mutasi `Notification Settings.seen` `user_sysmgr` membuat manifest gagal, dan sesudah mutasi dibalik cocok lagi. Pemilihan manifest lewat `sort -V` dan header snapshot ada di `harness.sh:585-596` | – |
| E5 | `seed-docs.txt` dan `counter-doctypes.txt` konsisten dengan snapshot v5; penjaga seed mencakup seed v5 | unchecked | Konsistensi lulus: `seed-docs --check` sama (371 dokumen, 39 tabel), `counter-doctypes --check` sama (19 DocType). Cakupannya bolong: seed v5 di tabComment, tabCommunication, tabDocument Follow, tabUser Group Member, tabToDo, tabVersion, dan tabSession Default tidak dijaga | G1E-3 |
| E6 | User v5 dan jejak login pertama (K-M5-11, M5-D5 h) | checked | Diulang di oracle hidup dengan `user_follow` (belum login sejak pemulihan): login, `get_logged_user`, `/desk`, logout ber-CSRF. CHECKSUM TABLE semua tabel sebelum dan sesudah: hanya tabUser dan tabActivity Log berubah; Notification Settings tetap. Catatan: `/desk` pertama juga mengisi `tabUser.last_known_versions` (`frappe/utils/change_log.py:get_change_log` → `update_last_known_versions`, `update_modified=False`), jejak yang sama dengan `user_limited` tetapi kolomnya tidak disebut di daftar K-M5-11. Request token `user_sysmgr` hanya menulis `last_active` dan `last_ip` | – |
| E7 | Bentuk data KT Timeline (Comment, Like, ToDo, Version, Communication, `_comments`/`_liked_by`/`_assign`) | checked | `_comments` berisi `[{"name": ...}]` sesuai v16 `comment.py:update_comment_in_doc` 222-239 untuk Comment dan Communication (termasuk Automated Message). Like = Comment Like "Liked" ditambah `_liked_by`. Teks Comment Assigned/Assignment Completed/self-assign dari controller ToDo; `_assign` hanya memuat ToDo Open. Communication berstatus Linked dengan Communication Link ke `kt5-timeline-1`; lampiran memicu Comment Attachment. Version berisi diff `stage` dan `title` | – |
| E8 | Dampak DocShare everyone `kt5-share-5` terhadap daftar dan izin | checked | Share everyone sudah ada sejak v2 (KT Owned `kto-admin-2`). Semua user KT User sudah punya read KT Timeline lewat role; tambahan efek hanya untuk `user_website` (tanpa role). KT Timeline tidak punya Link ke DocType ber-User Permission. `get_count` KT Timeline sama di oracle dan Karat untuk `user_limited` dan `user_perm` | – |
| E9 | Data E2E (`e2e/tests/data/**`) dan penyesuaian spec @M4 tidak melonggarkan | checked | `limited-can-read` +4 DocType (KT Perm Target tidak ikut). `desk-perm-nav`: modul V5 ditambahkan ke daftar persis. `desk-user-limited`: jangkar tunggu diganti, asersi `arrayContaining` tetap (`awesome_bar.js:111`, `:415`). `limited-sidebar` tidak berubah. `oracle-methods.json` sengaja tidak dibangkitkan ulang (isu terbuka) | – |
| E10 | Kebersihan rahasia (encryption_key fixture, tanpa IP publik, email nyata, atau rahasia di snapshot dan rekaman) | checked | `encryption_key` oracle = `seed.ENCRYPTION_KEY` publik, dan `ensure_encryption_key` menolak kunci lain. `flow_server_secret` di site_config oracle tidak ada di repo maupun snapshot. Snapshot v5 tanpa alamat IPv4; email baru hanya `@example.com`; tanpa path host. BADTOKEN berasal dari kunci fixture lain (md5 `02fa3ae4…`, sama dengan cek verify). Rekaman G1 bersih dari IP, csrf, dan sid. IP di diff gelombang 1 dan G1 hanya 127.0.0.1, 10.x, dan 203.0.113.x (TEST-NET-3) | – |
| E11 | Karat bisa memakai DocType v5 (controller Plain; getdoc dan insert seperti oracle) | unchecked | GAGAL: ketujuh DocType v5 berstatus `Unported` di ControllerRegistry, sehingga getdoc dan insert menjadi D-4 S-DOC-12 | G1E-1 |
| E12 | Dampak fixture v5 ke skenario M1-M4 dan uji Rust; paritas jalur baca yang tersentuh v5 | checked | `ci.sh full` run 5 lulus. Perubahan skenario G1 untuk v5 hanya `read/meta` hasil gen; uji DB diperbarui di `80a13cb` (Session Default idx 2/3, `can_submit` KT Queued Submit). Oracle dan Karat sama untuk `get_session_default_values` (`user_sysmgr`, `user_perm`, `user_limited`), getdoctype KT Customized, `get_logged_user` token `user_sysmgr`, dan `/desk` `user_sysmgr` (200, tanpa `Karat M1:`). Tidak ada skenario atau spec M1-M4 yang menyentuh form DocType v5, jadi G1E-1 tidak terlihat di CI | – |
| E13 | Guard registri yang bergantung pada isi snapshot sudah diperbarui untuk v5 (S-MISC-01, S-DOC-10, S-DOC-18, dan lainnya) | unchecked | S-MISC-01, S-DOC-10, dan S-DOC-18 sudah diperbarui dan benar. S-DOC-12 (diubah G1 di `9173af7`) mengklaim modul `Karat Fixtures V5` Plain padahal kodenya `Unported` (G1E-1). S-META-09 masih menulis "Snapshot: 0 Property Setter" padahal snapshot v5 punya 10 (G1E-2). Pemindaian guard lain tidak menemukan yang basi | G1E-1, G1E-2 |
| E14 | Counter, sequence, dan efek samping seed (Notification Log, Error Log, Sessions, Email Queue, SJT) | checked | DB dari snapshot v5: Notification Log 0, Error Log 0, Sessions 0, Activity Log 0, Deleted Document 0, Email Queue 0, SJT 42 (bagian dump identik dengan v4). tabSeries `'' 12`, `KT- 2`, `KT-SER-2026- 3`, `KTS- 7`; sequence tetap tiga. Oracle hidup saat review sama | – |
| E15 | Skenario `read/fixture/v5_users`, penolakan `user_lockout` di skenario shared, dokumen `CLAUDE.md` dan `difftest.md` bagian v5 | checked | `v5_users` memakai login, `/desk`, logout ber-CSRF, token, dan db_check Notification Settings, tanpa `user_lockout`. `scenario.rs:866-867` dan `1096/1115` (`RESET_ONLY_USERS`) menolak `user_nosettings` dan `user_lockout` di skenario shared. `difftest.md` bagian v5 akurat. `CLAUDE.md` hanya menyebut `kt5-comm-1` padahal ada `kt5-comm-1..3` (nit, bukan temuan) | – |

## 2. Temuan mentah per lensa

Ditulis dari laporan reviewer. Severity di sini usulan reviewer; putusan dan severity akhir ada di bagian 3. Bukti
lengkap ada di scratch reviewer (`progress.md` per lensa).

### Lensa A

**G1A-1** (butir A15; usulan minor, correctness; tanpa verifikasi tulis). `get_open_count`: item pada DocType tanpa
fieldname dashboard dijawab 500 `Exception` buatan Karat, sedangkan oracle 500 `TypeError`. Beda ini tidak terdaftar.
Path Karat: `crates/karat-desk/src/misc/notifications.rs`. Upstream: `frappe/desk/notifications.py:get_external_links`
(`filters[fieldname] = name` dengan fieldname None) → `get_doc_count` → `frappe.get_all` →
`frappe/database/query.py:_validate_and_prepare_filter_field` baris 924 (`` if "`" in field ``). Bukti: oracle hidup
(baca, token `user_sysmgr` tanpa sesi) `POST frappe.desk.notifications.get_open_count`
`{"doctype":"KT Simple","name":"kt-simple-seed-1","items":["ToDo"]}` → 500 `exc_type` TypeError "argument of type
'NoneType' is not a container or iterable" (traceback berakhir di `database/query.py` baris 924). Karat pribadi
`karat_m5r11` → 500 `exc_type` Exception "get_open_count: ToDo tanpa fieldname tautan", tanpa baris `Karat M1:`
sehingga H5 tidak menangkapnya. `notifications.rs:445-455` mengembalikan `FrappeError::internal`; komentarnya mengira
cabang ini hanya terjangkau DocType tanpa item, padahal parameter `items` dari klien membuatnya terjangkau untuk semua
DocType fixture dan DocType lain tanpa dashboard. Tidak ada baris `docs/stubs.md` atau `docs/deviations.md`. Saran:
tiru alur upstream untuk fieldname None (`get_dynamic_link_filters`, `get_child_doctypes_with_field` dengan
`has_field(None)` False, lalu TypeError dari `get_doc_count` yang tidak ditangkap sebagai timeout) dan tambah langkah
`expect_same: [status, body]` di `scenarios/read/misc/get_open_count.yaml` (aman di oracle hidup karena
`get_open_count` `@frappe.read_only`).

**G1A-2** (butir A4; usulan minor, registry-docs; butuh verifikasi tulis). DEV-46 juga berlaku di
`frappe.desk.form.utils.remove_attach` (`fid` int/bool), tetapi jalur ini tidak tercatat di DEV-46, U5 K1, maupun
skenario. Path: `crates/karat-desk/src/file_api.rs`, `docs/deviations.md`, `docs/m5/plan.md`. Upstream:
`frappe/desk/form/utils.py:remove_attach` (`fid = frappe.form_dict.get('fid')`; `frappe.delete_doc('File', fid)`) →
`model/delete_doc.py:delete_doc` (`isinstance(name, int)` → `names=[fid]`) → `frappe.db.exists` dan
`delete_from_table` dengan angka mentah, mekanisme yang sama dengan R0A-1. Bukti: `file_api.rs:375-391` meneruskan
`fid` JSON Number sebagai `Value::Int` dan bool sebagai `Value::Json(Bool)` ke `karat_doc::delete::delete_doc`, sehingga
pagar `name_comparable` S1 ikut berlaku. Karat pribadi: `{"fid":0}` dan `{"fid":true}` → 200 `{}`, tabFile 24 → 24,
log serve dua baris `DEV-46: nama bukan str ...`. Upstream (dari source): `fid=0`/`true` sebagai Administrator atau
System Manager menghapus File pertama yang cocok secara numerik lalu semua baris tabFile bernilai sama.
`grep -c remove_attach docs/deviations.md` = 0; daftar jalur K1 di `plan.md` baris 257 dan baris DEV-46 tidak
menyebutnya, jadi beda yang terlihat dari luar ini tidak terdaftar dan tidak masuk draf GHSA. Saran: tambah
`file_api.rs:remove_attach` ke baris DEV-46, tabel U5 K1, dan draf GHSA ORCH; tambah langkah ber-`deviation: DEV-46`
di skenario reset dengan dokumen File bernama digit milik skenario dan langkah baca tegas sesudahnya; bukti oracle di
OE (jangan di oracle hidup).

**G1A-3** (butir A1; usulan minor, registry-docs; tanpa verifikasi tulis). `interfaces.md` bagian S7 tidak cocok dengan
HEAD. Path: `docs/m5/interfaces.md`, `crates/karat-doc/src/doc_events.rs`,
`crates/karat-desk/src/misc/notifications.rs`, `crates/karat-auth/src/session.rs`, `crates/karat-meta/src/cache.rs`.
Upstream: `frappe/cache_manager.py:clear_doctype_cache` 132-144 (mengantre dirinya sendiri). Bukti:
(a) `interfaces.md:455` dan `:464` menyebut `doc_events::NOTIFICATION_COUNT_PORTED` dan
`karat_desk::misc::notifications::{timeout_as_empty_count, is_statement_timeout}` sebagai nama yang boleh dipakai
gelombang 2, padahal ketiganya privat (`doc_events.rs:229`, `notifications.rs:62`, `:76`).
(b) `interfaces.md:265` "Pemanggil pertama `clear_doctype_cache` di jalur tulis: S7 (C14)", padahal pemanggil di HEAD
hanya uji (`karat-meta/tests/cache_redis.rs`, `karat-http/tests/perm_two_appstate.rs`) dan lengan runner
`after_commit.rs:302`; C14 masih terbuka sampai S16/S17 (`gaps.md:195`).
(c) `interfaces.md:133-135` menyuruh pemanggil mengantre `ctx.db.after_commit(...UserCache...)` dan
`after_rollback(...)` sendiri, padahal `session.rs:240-266` dan `karat-meta cache.rs:275-300` sudah mengantre lewat
`queue_repeat`; pemanggil gelombang 2 yang mengikuti bagian 2 akan mengantre dua kali. Saran (lewat ORCH): hapus atau
tandai privat ketiga nama di bagian 11 (atau jadikan `pub` bila memang untuk gelombang 2, misalnya
`is_statement_timeout` untuk errno bertipe K-M5-8), ubah baris 265 menjadi "pemanggil pertama di jalur tulis: S16/S17
(C14 terbuka)", dan ganti petunjuk bagian 2 menjadi "panggil `clear_user_cache`/`clear_doctype_cache` di titik
upstream; pengulangan sesudah commit dan rollback sudah otomatis".

Catatan reviewer A tanpa nomor temuan: DEV-46 `get_open_count` belum punya uji yang gagal bila pagar dicabut (sudah
tercatat); risiko desain `perm_log` (A14); `commit_after_response` meng-commit seluruh GET getdoc (A11); SCAN ganda
saat login (A5); M5-D11 d "S7 pemanggil pertama `clear_doctype_cache`" belum terpenuhi (G1A-3 b).

### Lensa B

**G1B-1** (butir B8; usulan minor, harness-false-pass). `ci-stats.py acceptance` mencatat `ok` walau spec peta hilang
dari laporan atau semua test di-skip. Path: `scripts/report/ci-stats.py`, `scripts/ci-acceptance-map.tsv`. Bukti:
`ci-stats.py:306` `mine = [t for t in tests if t[0] in specs]`, sehingga "belum ada" hanya muncul bila tidak satu pun
spec acceptance itu ada di laporan; baris 310 menghitung `skipped` sebagai lulus. Laporan rakitan (hanya
`desk-my-settings` expected dan `desk-timeline` dengan satu test skipped) memberi `acceptance:2 ok karat 1 test, 0
dilewati` (spec utama acceptance 2 a-f tidak ada) dan `acceptance:4 ok karat 1 test, 1 dilewati`. `ci.sh:277/503/504`
menulis baris ini ke `history.tsv` sebagai data acceptance laporan M5 bagian 11. Saran: setiap spec di peta wajib muncul
di laporan; spec hilang atau acceptance yang semua test-nya skipped memberi "belum ada"/"dilewati", bukan `ok`; tambah
kasus self-test.

**G1B-2** (butir B3; usulan minor, robustness). `requireRestoredRun` lolos ke oracle hidup bila `E2E_TARGET_KIND=oe`
tanpa `ORACLE_URL`; sisi Rust memvalidasi port OE, sisi TS tidak. Path: `e2e/tests/helpers.ts`. Bukti: `helpers.ts:70`
`if (TARGET === "karat" || process.env.E2E_TARGET_KIND === "oe") return false;` dijalankan sebelum URL dicek, dan baris
106-107 `requireRestoredRun` langsung `return` bila `!isLiveOracle()`. `baseUrlFor()` bawaan tetap
`http://oracle.localhost:8020` (`helpers.ts:33`, `playwright.config.ts:8`). Sebaliknya `main.rs:1487-1495`
(`oracle_kind`) menolak kind oe bila URL di luar 19700-19799. Probe node 22 dengan `env -u ORACLE_URL
E2E_TARGET_KIND=oe` mencetak `baseUrlFor() = http://oracle.localhost:8020 isLiveOracle() = false`; tanpa
`E2E_TARGET_KIND` hasilnya `true`. Spec yang menulis data admin di balik `requireRestoredRun()` lalu berjalan terhadap
oracle hidup tanpa token jendela (kelas insiden K-M5-14); `global-setup` hanya mendeteksinya sesudahnya. Pemicunya
masuk akal: `oracle-sandbox.sh serve` mengekspor `DIFFTEST_ORACLE_URL`, bukan `ORACLE_URL` (`docs/difftest.md:1358`).
Saran: `isLiveOracle` menilai URL lebih dulu (`oracle.localhost:8020` tetap hidup walau `E2E_TARGET_KIND=oe`), dan
`E2E_TARGET_KIND=oe` wajib berport 197NN seperti `oracle_kind` Rust; selain itu galat di `globalSetup` atau
`requireRestoredRun`.

**G1B-3** (butir B5; usulan minor, robustness). Penjaga detak OE bisa dimatikan lewat env: `SANDBOX_HEARTBEAT_MAX/POLL`
tanpa batas atas. Path: `scripts/oracle-sandbox.sh`. Bukti: baris 66-67 `HB_MAX="${SANDBOX_HEARTBEAT_MAX:-900}"`,
`HB_POLL="${SANDBOX_HEARTBEAT_POLL:-5}"` tanpa validasi, disisipkan apa adanya ke loop di semua container (baris 118).
`SANDBOX_HEARTBEAT_MAX=999999` menghasilkan loop `... -le 999999 ]; do sleep 5; done`. M5-D18 menetapkan container
keluar bila mtime > 900 detik dan kepala skrip (baris 42) menjanjikan OE yatim mati ≤ 15 menit; dengan env besar OE
yatim hidup jauh melewati slot `res-lock oe` yang dilepas penahan pada umur 4 jam. Beda dengan pola K-M5-4 (ambang
sengaja tidak bisa diubah lewat env). Saran: validasi bilangan bulat positif; nilai > 900 (POLL > 60) ditolak die
kode 2; nilai lebih kecil tetap boleh untuk self-test.

**G1B-4** (butir B3; usulan minor, robustness). `dbQuery` E2E "hanya SELECT" bisa ditembus multi-statement
(`mariadb -e` sebagai root). Path: `e2e/tests/helpers.ts`. Bukti: baris 197 hanya mengecek awalan
`/^\s*select\b/i`, lalu baris 198-200 menjalankan `mariadb -h 127.0.0.1 -P 3320 -uroot -N -B <db> -e <sql>`. Klien
mariadb mengeksekusi setiap pernyataan yang dipisah `;` di `-e` (dibuktikan baca saja dengan dua SELECT di
`information_schema`). Jadi `SELECT 1; DELETE ...` lolos sebagai root di server yang juga memuat DB oracle hidup, dan
nama tabel ber-kualifikasi DB oracle juga lolos, padahal komentar baris 194 menyebut DB oracle hidup tidak dibaca spec.
Saran: tolak `;` (selain satu di akhir) dan nama ber-kualifikasi DB; lebih baik user MariaDB baca saja yang hanya
punya SELECT pada `E2E_KARAT_DB`, atau `--init-command='SET SESSION TRANSACTION READ ONLY'` ditambah larangan
multi-statement.

**G1B-5** (butir B7; usulan minor, harness-false-pass). `ci.sh` meneruskan `ROUNDTRIP_SCHEMA_BASE` dari env tanpa
membuang atau mencatatnya, sehingga kenop `pristine` bisa melonggarkan H-C5 diam-diam. Path: `scripts/ci.sh`,
`scripts/roundtrip.sh`. Bukti: keputusan G1 (`handoff-wave1.md:213-216`) menyatakan `pristine` hanya kenop darurat dan
tidak dipakai `ci.sh`; usulan S2 meminta `pristine` dicatat di `history.tsv`. Kenyataannya `ci.sh:421` memanggil
`roundtrip.sh` tanpa `env -u ROUNDTRIP_SCHEMA_BASE`, `grep ROUNDTRIP_SCHEMA_BASE scripts/ci.sh` kosong, dan
`roundtrip.sh:151` memakai nilai warisan apa pun. S2 R3b membuktikan `pristine` meloloskan DDL oracle yang tidak dibuat
Karat, sementara `history.tsv` tetap hanya mencatat `difftest:roundtrip ok`. Saran: `env -u ROUNDTRIP_SCHEMA_BASE` di
`stage_difftest`, atau tolak di gerbang dengan pola penolakan `KARAT_CI_DB_TESTS=0` dan tulis base ke `history.tsv`.

Catatan reviewer B tanpa nomor temuan: batas H9 @M5 per byte log (B8); env `RES_LOCK_VMSTAT2` yang melewati sampel 2
detik (diizinkan K-M5-4); `--stamp-rev` diterima di luar self-test (B11); syarat G1 "`reset-db --verify-only` lulus di
DB oracle" hanya berlaku pada titik jendela, karena login sesudahnya menulis tabActivity Log dan tabUser (B6).

### Lensa C

**G1C-1** (butir C7; usulan minor, correctness). Antrean Inline: `InlinePending` tidak dibersihkan saat rollback atau
sesudah job selesai, sehingga enqueue dedup berikutnya di Ctx yang sama tidak pernah menjalankan job. Path:
`crates/karat-jobs/src/inline.rs` (61, 134, 376, 425, 436, 604) dan `crates/karat-jobs/src/testing.rs:48`. Upstream:
`frappe/utils/background_jobs.py:enqueue` 164-180 (dedup hanya lewat `get_job`, yaitu job yang sudah ada di Redis),
250-253 (`enqueue_after_commit` menunda ke `frappe.db.after_commit`), dan `frappe/database/database.py:rollback`
1266-1267 (`after_commit.reset()`); job finished/failed dihapus lalu di-enqueue ulang (176-178). Bukti:
`InlineQueue::mark_pending` (`inline.rs:134`) mencatat id di `ctx.ext` `InlinePending` dari `push_now` (425) dan
`defer_after_commit` (436); `job_status` (376) memperlakukannya sebagai Queued; satu-satunya penghapus adalah
`testing::drain` (`testing.rs:48`). Uji tambahan di salinan `git archive HEAD`: enqueue_after_commit + deduplicate,
rollback, enqueue ulang → job tidak jalan sama sekali (upstream sekali); enqueue langsung + rollback → nol kali
(upstream sekali, job pertama dari Redis); sesudah job selesai di Ctx yang sama dedup berikutnya tetap dibuang
(upstream: finished → delete → enqueue ulang). Uji `rollback_membuang_job` (`inline.rs:604-615`) berdokumen "dedup sesudahnya tidak
terhalang" tetapi tidak pernah meng-enqueue ulang. Dampak saat ini laten (belum ada pemanggil `ctx.enqueue` di jalur
produksi); pemanggil dedup upstream masuk lewat gelombang 2. Saran: ikat `InlinePending` ke siklus Tx (buang saat
rollback; saat commit pindah ke penyimpanan bersama sebagai Queued lalu hapus di `mark_done`; jangan tandai pending
untuk `enqueue_after_commit` sebelum commit), uji dedup sesudah rollback dan sesudah selesai tanpa `testing::drain`, dan
perbaiki dokumen uji.

**G1C-2** (butir C15; usulan minor, registry-docs). Notice filelock salah versi dan lisensi: oracle memasang filelock
4.2.12 (MIT), bukan 3.x (Unlicense). Path: `THIRD_PARTY_NOTICES.md:593`,
`docs/adr/0006-notice-port-perilaku-pihak-ketiga.md:27`, `docs/m5/handoff-s05.md`. Upstream:
`frappe/utils/synchronization.py:filelock` (`from filelock import FileLock`), pyproject frappe `"filelock~=4.2.4"`.
Bukti (baca saja di container oracle): `filelock 4.2.12`, kelas `filelock._unix.UnixFileLock`, License-Expression MIT,
LICENSE dist-info "MIT License, Copyright (c) 2025 Bernát Gábor and contributors". Repo menulis "filelock 3.x
(Unlicense, domain publik)" di daftar tanpa bagian tersendiri, padahal paragraf yang sama mengklaim versi dan lisensi
diverifikasi dari dist-info. Opsi B ADR 0006 memberi bagian sendiri untuk pustaka MIT yang perilakunya di-port.
Semantik yang ditiru tetap benar di 4.2.12. Saran: ganti entri dengan versi dan lisensi yang benar, pindahkan ke bagian
sendiri dengan teks LICENSE dari dist-info oracle (atau catat alasan bila ORCH memutuskan semantik saja tidak butuh
notice), dan perbaiki bagian Notice handoff-s05.

**G1C-3** (butir C11; usulan minor, robustness). Galat CLI bertipe tercetak dua kali di stderr karena `Display` dan
`source()` `CliError` sama-sama membawa galat dalam. Path: `crates/karat-cli/src/lib.rs` (88, 89, 91, 98),
`crates/karat-cli/src/main.rs:21`. Upstream: `frappe/utils/bench_helper.py:handle_exception` (`click.echo(exc)`
sekali). Bukti: `KARAT_JOBS_BACKEND=redis karat serve ...` → `Error: KARAT_JOBS_BACKEND=redis belum tersedia ... pakai
inline: KARAT_JOBS_BACKEND=redis belum tersedia ... pakai inline` rc 1; `=rq` sama. Akan terjadi juga pada
LockTimeoutError `update_site_config` dan `common_site_config` rusak di perintah S20-S22. Saran: untuk varian
pembungkus pilih salah satu (Display tanpa galat dalam dengan `source()` Some, atau pola `#[error(transparent)]`), dan
tambah uji format `{e:#}` untuk `CliError::Backend/Config/Io`.

Catatan reviewer C tanpa nomor temuan dirutekan di bagian 4.4 (S10, DEV-29, `--sites .`, SiteRunner).

### Lensa D

**G1D-1** (butir D2; usulan minor, correctness). karat-zxcvbn: U+0295 (ʕ) dianggap bukan huruf kecil dan bukan Cased
karena tabel std Rust lebih baru, sehingga skor dan hasil kebijakan password berbeda dari oracle. Path:
`crates/karat-zxcvbn/src/pystr.rs`, `crates/karat-zxcvbn/data/unicode.json`, `scripts/gen-zxcvbn-data.sh`. Upstream:
CPython 3.14 (unicodedata 16.0.0) `str.islower`/`str.lower` (`Objects/unicodectype.c`, `handle_capital_sigma`);
`zxcvbn/scoring.py:uppercase_variations` (`c.islower()`), `zxcvbn/matching.py:dictionary_match`
(`password.lower()`). Bukti: perbandingan eksaustif dump CPython dengan replika `pystr.rs:69-108` (rustc 1.100.1):
1 beda di 1.112.064 code point, U+0295. `is_upper`/`is_lower` memakai `char::is_lowercase` std Rust dan `lower()`
memakai `str::to_lowercase`; masker hanya untuk code point unassigned, jadi U+0295 (assigned di Unicode 16 tetapi
berubah properti di Unicode 17+) lolos. Live (Guest): `{"new_password":"aʕBc","user_data":["aʕbc"]}` oracle
uppercase_variations 4.0 dan guesses 5.0, Karat 3.0 dan 4.0; `{"new_password":"kqjzvxwʕΣ","user_data":["kqjzvxwʕσ"]}`
oracle score 3 dan passed true, Karat score 0 dan passed false. Kasus kedua akan membuat `User.validate` (S17) menolak
password yang diterima upstream. Saran: bangkitkan dari Python oracle tabel Lowercase/Uppercase/Cased/Case_Ignorable
dan pemetaan `lower()` per code point (atau minimal daftar pengecualian terhadap std Rust), pakai di
`Data::lower`/`is_upper`/`is_lower`, tambah perbandingan eksaustif ke `gen-zxcvbn-data.sh --check`, dan tambah vektor
emas serta langkah `read/auth/password_strength` dengan ʕ.

**G1D-2** (butir D1; usulan minor, correctness). Fallback json.dumps salah batas: 10**19 (token bruteforce 19 karakter)
masih diterima orjson (≤ 2^64-1), tetapi Karat menganggapnya int besar. Path:
`crates/karat-zxcvbn/src/scoring.rs`, `crates/karat-zxcvbn/src/pyval.rs`, `crates/karat-auth/src/password_policy.rs`.
Upstream: `frappe/utils/data.py:orjson_dumps` (orjson 3.11.9 menolak hanya int di luar [-2^63, 2^64-1]),
`zxcvbn/scoring.py:bruteforce_guesses` (`10 ** len(token)`). Bukti: `scoring.rs:316-320` memakai `len <= 18` untuk
`Num::Int` dan `Num::Pow10` untuk 19 ke atas; `pyval.rs:67` mengubah Pow10 menjadi `PyValue::BigInt`, dan
`has_big_int` (`pyval.rs:121-129`) memilih json.dumps (`password_policy.rs:354-378`). Property seed `d14e5eed01` kasus
274 (raw berbeda mulai karakter 11, panjang 1176 vs 1372) dan seed `7e57c0de42` kasus 494. Repro 19 karakter
`日本語漢字パスワード中文密码ابجده`: oracle orjson kompak, Karat json.dumps; 20 karakter kedua sisi json.dumps. Saran:
klasifikasi int sesuai orjson (hanya int > u64::MAX memicu `has_big_int`), langkah 19 dan 20 karakter di
`read/auth/password_strength`, vektor emas, dan pertimbangkan satu seed property tambahan di syarat selesai.

**G1D-3** (butir D1; usulan minor, correctness). Repr float terpendek: Karat memakai `format!("{:e}")` Rust yang
membulatkan tie ke atas, sedangkan Python repr dan orjson half-even, sehingga teks respons berbeda (misalnya
`1893768855040000.3` vs `.2`). Path: `crates/karat-core/src/json.rs`, `crates/karat-zxcvbn/src/pyval.rs`. Upstream:
CPython `float_repr` (`Python/dtoa.c` `_Py_dg_dtoa` mode 0) dan orjson 3.11.9. Bukti: seed `7e57c0de42` kasus 131 dan
560 gagal di raw dengan panjang sama: oracle `"offline_slow_hashing_1e4_per_second":1893768855040000.2`, Karat
`...0.3`; oracle `"online_no_throttling_10_per_second":1728000000001000.2`, Karat `...1000.3`. Nilai double identik
(ulp 0,25). Di image oracle `orjson.dumps([1893768855040000.25, 1728000000001000.25])` memberi `.2`; rustc 1.100
`format!("{:e}", 1893768855040000.25)` memberi `1.8937688550400003e15`. `json.rs:615-621` `shortest_digits`
(dipakai `orjson_float` untuk semua respons API dan `py_float_repr`) dan `pyval.rs:240-247` memakai `{:e}`. Bug ini
ada di karat-core sejak M1 dan baru terlihat lewat property S6; field Float/Currency berbesaran ≥ ±5e14 juga
terdampak. Saran: ganti `shortest_digits` dengan algoritma setara Python repr (port dtoa mode 0, atau shortest Rust
dilanjutkan cek tie dengan ekspansi desimal eksak lalu pilih digit genap), satu implementasi untuk karat-core dan
karat-zxcvbn, ditambah uji unit nilai tie dan vektor property/emas.

**G1D-4** (butir D3; usulan minor, registry-docs). `interfaces.md` tidak memuat varian `ZxcvbnError::Internal(String)`
padahal G1 menyatakan signature M5-D1 cocok. Path: `docs/m5/interfaces.md`, `crates/karat-zxcvbn/src/lib.rs`. Bukti:
`interfaces.md:285` hanya `Python { exc_type, message }`; `lib.rs:38-48` memuat juga `Internal(String)`, ditangani
`password_policy.rs:50-61`, dan tercantum di handoff-s06 bagian 1. Saran: tambahkan `Internal(String)` (data rusak
atau bug Karat, menjadi 500 internal) ke `interfaces.md` bagian 6.

**G1D-5** (butir D15; usulan minor, registry-docs). `login_fail_cold_cache`: alasan db_diff off ("satu-satunya tulisan
skenario adalah dua baris Activity Log") salah, karena langkah 3-4 juga menulis Activity Log login/logout, tabSessions,
dan `tabUser.last_*`. Path: `scenarios/write/auth/login_fail_cold_cache.yaml`, `docs/deviations.md`. Upstream:
`frappe/core/doctype/activity_log/feed.py:login_feed/logout_feed`, `frappe/auth.py:LoginManager.post_login`. Bukti:
komentar kepala skenario (baris 8-9) membenarkan `db_diff: { mode: off, deviation: DEV-54 }`, padahal di Karat pribadi
satu login Administrator menulis Activity Log Login, tabSessions, dan `tabUser.last_login`/`last_ip`. Hanya kolom
db_check langkah 1-2 yang dibandingkan. Asersi login/logout admin masih tercakup `write/auth/login_lockout` (dbdiff
auto), jadi tidak ada beda nyata yang tersembunyi saat ini. Saran: perbaiki komentar (dan teks DEV-54 bila perlu);
lebih baik tambah db_check langkah 3-4 dan perluas kolom db_check langkah 2, atau buang langkah 3-4 bila reset IP
tracker tidak dibutuhkan.

Catatan reviewer D tanpa nomor temuan dirutekan di bagian 4.4 (enumerasi timing login, `find_by_credentials`).

### Lensa E

**G1E-1** (butir E11; usulan **major**, correctness). Ketujuh DocType fixture v5 (modul `Karat Fixtures V5`) berstatus
`Unported` di Karat: getdoc dan insert D-4, padahal guard S-DOC-12 (diubah G1) mengklaim Plain. Path:
`crates/karat-doc/src/controller.rs`, `docs/stubs.md`. Upstream: `frappe/desk/form/load.py:getdoc` →
`doc.run_method('onload')` untuk controller `pass` (ketujuh kelas di
`oracle/apps/karat_fixtures/karat_fixtures/karat_fixtures_v5/doctype/*/*.py`) = 200; `frappe/model/document.py:insert`
tanpa hook controller. Bukti: `controller.rs:369-385` `status()` memberi Plain hanya untuk modul `Karat Fixtures` dan
`Karat Fixtures V4`; modul V5 jatuh ke `Status::Unported`, lalu `core_hook` (`controller.rs:600-601`) benar untuk setiap
event sehingga `dispatch.rs:107-110` memberi D-4 "controller X.<event>" (S-DOC-12). Uji `status_modul_fixture_v4_plain`
(`controller.rs:812-830`) malah mengasersi V5 tetap `Unported`. Commit G1 `9173af7` mengubah guard S-DOC-12 menjadi
"... `Karat Fixtures V5`) berstatus Plain" tanpa perubahan kode. Oracle (8020) vs Karat (`karat_m5r15`), token
`user_sysmgr`: getdoc KT Timeline `kt5-timeline-1/-2`, KT Customize `kt5-cust-1`, KT Customized `kt5-customized-1`, KT
Queued Submit `kt5-queued-1`, KT Perm Target `kt5-permtarget-1` → oracle 200, Karat 501 `NotImplementedError: Karat
M1: controller <DocType>.onload`. Insert REST (hanya Karat) → 501 "simpan <DocType> (controller Python)". Pola sama
dengan K-G2-1 M4. Tidak terlihat di `ci.sh` M4 karena tidak ada skenario/spec M1-M4 yang membuka form DocType v5.
Dampak: tahap gelombang 2 yang dirancang di atas DocType ini (S12/S16 KT Customize, S14/S19 KT Timeline, S15/S18 KT
Perm Target, S20 KT Queued Submit) langsung kena D-4 di onload. Saran: tambah modul `Karat Fixtures V5` di
`ControllerRegistry::status`, ubah uji menjadi positif untuk V5 dengan negatif untuk nama mirip (`Karat Fixtures V6`,
`karat fixtures v5`), lalu smoke getdoc oracle vs Karat untuk ketujuh DocType.

**G1E-2** (butir E13; usulan minor, registry-docs). Guard S-META-09 basi: "Snapshot: 0 Property Setter [O]", padahal
snapshot v5 memuat 10 Property Setter (KT Customized, F2). Path: `docs/stubs.md`. Upstream:
`frappe/custom/doctype/property_setter/property_setter.py` (Property Setter F2 dari `seed_v5` dengan `property_type`
`customize_form.py:doctype_properties`/`docfield_properties`). Bukti: `docs/stubs.md:78`; dump v4 0 pernyataan INSERT
`tabProperty Setter`, v5 1 pernyataan; DB dari snapshot v5 `COUNT(*)` 10, `property_type` Check/Data/Text. Tidak ada
yang Date/Datetime/Time, jadi jalur D-4 tidak terpicu, tetapi pernyataan guard keliru. Daftar "Registri" handoff-s04
hanya memuat S-MISC-01/S-DOC-10/S-DOC-18. Saran: ubah guard menjadi kira-kira "Snapshot v5: 10 Property Setter di KT
Customized (F2), tidak ada yang bertipe Date/Datetime/Time [O DB]; ...".

**G1E-3** (butir E5; usulan minor, robustness). Penjaga seed tidak mencakup seed v5 di luar tabKT*: perubahan Comment
`kt5-cmt-*`, Document Follow `kt5-follow-1`, Communication `kt5-comm-*`, dan User Group Member tidak terdeteksi di
oracle hidup. Path: `crates/karat-difftest/src/guard.rs`, `crates/karat-difftest/data/seed-docs.txt`, `scripts/ci.sh`.
Upstream: `frappe/core/doctype/comment/comment.py:update_comment_in_doc` 222-239 (v16: `_comments` hanya `{"name"}`,
jadi mengubah isi Comment seed tidak mengubah baris induk yang dijaga lewat `_comments`). Bukti: `guard.rs:55-64`
`SEED_EXTRA_TABLES` = Custom Icon, DocShare, Number Card, Report, User Permission; `is_seed_table` (`guard.rs:598-600`)
hanya menerima itu ditambah `tabKT `. `seed-docs.txt` G1 (`d6d54ba`) hanya bertambah 21 baris. Di DB dari snapshot v5:
`counters --out` 86 entri; empat mutasi (Comment, Document Follow, Communication, User Group Member) → `counters
--compare` "86 entri sama", rc 0. `verify-v5.sql` menangkap keempatnya, tetapi hanya di `finalize_oracle` sesudah
`restore_oracle` (`ci.sh:324-328`), sehingga pencemaran baris ini oleh run shared di oracle hidup dipulihkan tanpa
pernah dilaporkan sebagai seed bergeser. Selama gelombang, pencemaran itu bisa menimbulkan beda palsu bagi agen lain.
Saran: tambah tabComment, tabCommunication, tabDocument Follow, tabToDo, tabVersion, tabUser Group (dan anggota lewat
`modified` induk), dan tabSession Default ke `SEED_EXTRA_TABLES` atau probe seed khusus v5 (ringkasan hanya atas nama
terdaftar), lalu bangkitkan ulang `seed-docs.txt`; alternatifnya catat batas ini di `docs/difftest.md` bagian penjaga.

Catatan reviewer E tanpa nomor temuan: celah `verify-v5` tertutup `pristine-v5.sums` (E2); `last_known_versions` di
luar daftar K-M5-11 (E6); `CLAUDE.md` hanya menyebut `kt5-comm-1` (E15).

## 3. Verifikasi

Verifikator per lensa bekerja skeptis terhadap HEAD `0fbf922` dan mereproduksi setiap temuan sendiri: lewat oracle
hidup (baca saja, di bawah `oracle_lock_shared`), OE (G1A-2), Karat pribadi, atau grep. Kolom "Usulan pemilik" adalah
usulan verifikator; usulan rute pencatat ada di bagian 4.

| Temuan | Putusan | Bukti ringkas verifikator | Severity (usulan → akhir) | Milestone | Usulan pemilik (verifikator) | Cakupan perbaikan |
| --- | --- | --- | --- | --- | --- | --- |
| G1A-1 | **CONFIRMED** | Diulang di oracle hidup (baca, kunci bersama, token `user_sysmgr` tanpa sesi): items `["ToDo"]` → 500 TypeError (`database/query.py` baris 924); Karat `karat_m5r21` → 500 Exception, 0 baris `Karat M1:`. Kontrol tanpa items: kedua sisi 200 `{count:{external_links_found:[],internal_links_found:[]}}`. Varian baru: items `["KT Nonexistent"]` oracle **404** DoesNotExistError (`frappe.get_meta(d)` di `get_child_doctypes_with_field` sebelum filter None), Karat 500, jadi status HTTP pun berbeda; items `["KT Parent"]` oracle 500 TypeError, Karat 500 Exception. `grep 'fieldname tautan'` di stubs/deviations: 0. Perbaikan harus mengikuti urutan upstream (`get_meta(d)` dulu) | minor → minor | M5 | G1-fix (berkas sama dengan paritas timeout `get_open_count` K-M5-8) | kecil; dua langkah `expect_same: [status, body]` di `read/misc/get_open_count.yaml` |
| G1A-2 | **CONFIRMED** | Karat (`user_sysmgr`): `fid` 0, true, 1 masing-masing 200 `{}`, tabFile 24 → 24, 3 baris log DEV-46. OE r21 (snapshot v5, slot oe): `{fid:true}` 200, File tetap 24 (tidak ada nama bernilai 1, identik dengan Karat); `{fid:0}` 200 tetapi tabFile **24 → 7**: 17 baris `name = 0` terhapus, termasuk folder Home, Home/Attachments, Home/kt4-folder, `kt4-file-private/-restricted/-admin-only`, dan lampiran KT Types/KT Attach/Communication; Deleted Document hanya satu baris dan `File.on_trash` (larangan Home/Attachments) hanya berjalan untuk baris pertama. `grep remove_attach` di deviations, decisions, review-g0, handoff-s01, handoff-wave1 = 0; `stubs.md` hanya menyebutnya di S-HTTP-02. `scenarios/write/file/remove_attach.yaml` hanya memakai `fid` str. Dari source (tidak direproduksi dengan user rendah): `file.json` memberi role All izin delete File dan `has_permission` (`file.py:1129-1166`) hanya dicek atas baris pertama, jadi user non-System Manager yang memiliki File pertama bernilai numerik N bisa menghapus semua File bernilai N milik orang lain. Di fixture baris pertama `name=0` milik Administrator dan terlampir ke KT Types, jadi `user_limited` tidak bisa memicunya | minor → minor (Karat sudah fail-safe; yang kurang registri, uji, dan cakupan GHSA) | M5 | G1-fix: Lokasi DEV-46, tabel U5 K1 (`plan.md:257`), skenario ber-DEV-46 `isolation: reset` dengan bukti OE; draf GHSA: keputusan ORCH (luar repo) | kecil |
| G1A-3 | **CONFIRMED** | Grep di HEAD: (a) ketiga nama di bagian 11 privat (`DOCTYPE_HANDLERS` dan `notification_filters_for` memang `pub`); (b) pemanggil non-uji `clear_doctype_cache` hanya definisi dan jembatan internal (`cache.rs:78 repeat_doctype_cache`, `:472 clear_global_cache` tanpa pemanggil produksi, lengan runner `after_commit.rs:302`); kewajiban M5-D11 d (`decisions.md:134`, `plan.md:30`) belum terpenuhi, `gaps.md:195` menunjuk W7/W11; tanpa dampak runtime di HEAD karena insert Client Script dan Kanban Board (yang di upstream memanggil `clear_cache(doctype=...)`) masih 501; (c) `AfterCommitQueue::push` (`karat-core after_commit.rs:181`) tidak men-dedup, jadi pemanggil yang mengikuti bagian 2 mengulang SCAN atau query parent dua kali per commit (biaya, tidak salah) | minor → minor | M5 | G1-fix lewat commit gerbang sesuai kepala `interfaces.md`; pemilik baru kewajiban M5-D11 d (C14): keputusan ORCH (S16/S17 menurut `gaps.md:195`) | kecil |
| G1B-1 | **CONFIRMED** | Laporan rakitan sendiri (desk-my-settings 1 expected, desk-timeline 2 skipped, desk-customize 1 skipped; tanpa desk-user-role dan desk-timeline-two): rc 0 dengan `acceptance:1 ok`, `acceptance:2 ok karat 1 test, 0 dilewati` (spec a-f hilang), `acceptance:4 ok karat 2 test, 2 dilewati`. Dampak terbatas pada data (`ci.sh:281-282` "tidak menentukan hasil tahap"), tetapi baris ini bukti acceptance laporan M5 bagian 11 dan spec yang hilang dari run tidak tertangkap Playwright | minor → minor | M5 | G1-fix (`ci-stats.py` tanpa pemilik gelombang 2) | kecil |
| G1B-2 | **CONFIRMED** | Probe node 22 memanggil `requireRestoredRun` dengan `env -u ORACLE_URL -u KARAT_ORACLE_WINDOW CI=1`: dengan `E2E_TARGET_KIND=oe` → `baseUrlFor= http://oracle.localhost:8020 isLiveOracle= false insideWindow= false` lalu **LOLOS tanpa skip dan tanpa galat**; tanpa kind → `GALAT: CI=1 terhadap oracle hidup tanpa token jendela`. Menyalahi M5-D18 h(3). Tidak ada lapisan pencegah lain: `playwright.config.ts` tidak memvalidasi kind; penjaga counter `global-setup` hanya mendeteksi sesudah tulis. Pemicu realistis: `oracle-sandbox.sh:305` hanya mencetak `export DIFFTEST_ORACLE_URL=...`; permintaan S3 ke S2 (`handoff-s03.md:336-337`) agar serve mencetak `E2E_TARGET_KIND`/`ORACLE_URL` tidak dikerjakan. Varian: `TARGET=karat` dengan `KARAT_URL` ke 8020 juga lolos | **minor → major** (menembus pagar K-M5-8 untuk kelas insiden K-M5-14; gelombang 2 punya 7 tahap yang menulis spec) | M5 | G1-fix, didahulukan sebelum tahap gelombang 2 menjalankan spec @M5 terhadap OE (`helpers.ts` dan `oracle-sandbox.sh` tanpa pemilik gelombang 2) | kecil: nilai URL dulu, kind oe wajib port 197NN, serve mencetak kedua env |
| G1B-3 | **CONFIRMED** | `sandbox_heartbeat_loop` (baris 115-119) yang dirender dengan `SANDBOX_HEARTBEAT_MAX=999999 SANDBOX_HEARTBEAT_POLL=3600` menghasilkan `... -le 999999 ]; do sleep 3600; done`. Nilai env juga disisipkan mentah ke string sh container. Kenop terdokumentasi (baris 53) untuk self-test; hanya rusak bila agen sengaja memakai nilai besar, akibatnya sebatas sumber daya host | minor → minor | M5 | G1-fix | kecil |
| G1B-4 | **CONFIRMED** | DB sekali pakai `karat_m5r22_probe` (dibuat lalu di-DROP): `"SELECT 'stmt1'; SELECT 'stmt2'"` → dua baris; `"SELECT 1; CREATE TABLE ...; INSERT ..."` → DDL dan DML sebagai root lolos guard (baris terlihat di mysql); akses ber-kualifikasi DB lain juga lolos (`information_schema.SCHEMATA`). Belum ada pemanggil `dbQuery` dan SQL ditulis agen penulis spec, bukan masukan tak tepercaya. Temuan baru verifikator: di host ini `dbQuery` selalu gagal `ERROR 1045 Access denied for user 'root'@'10.0.2.1'` karena `~/.my.cnf` [client] password menimpa `MYSQL_PWD`; gagal keras, bukan false-pass; `global-setup` tidak terkena (memakai `docker compose exec`) | minor → minor | M5 | G1-fix, digabung dengan G1B-2 | kecil: `mariadb --no-defaults`, sesi baca saja, tolak `;` di tengah dan nama ber-kualifikasi DB |
| G1B-5 | **CONFIRMED** | `grep ROUNDTRIP_SCHEMA_BASE scripts/ci.sh` kosong; `apply_milestone_env` dengan `MILESTONE=M5 ROUNDTRIP_SCHEMA_BASE=pristine DIFFTEST_KARAT_LOG=0` → `DIFFTEST_KARAT_LOG` dihapus, `ROUNDTRIP_SCHEMA_BASE=pristine` diteruskan, proses anak melihat `base=pristine`. `ci.sh` sudah punya pola membuang kenop pelonggar warisan (review G4 C-2, baris 117) tetapi tidak untuk kenop ini. Koreksi atas reviewer: base tercatat di log tahap (`roundtrip.sh` mencetak DB pembanding), hanya tidak di `history.tsv` | minor → minor | M5 | **S3b** (hunk `stage_difftest`/history `scripts/ci.sh` milik S3b, `owners.tsv` baris 47; M5-D22 c melarang G1-fix di sana): permintaan di handoff-s03b; cadangan G2 | kecil |
| G1C-1 | **CONFIRMED** | Uji sendiri `verif_g1c1_pending` di salinan `git archive HEAD` (`CARGO_TARGET_DIR=target/r13-copy`, dipakai ulang): A after_commit + rollback → `status_sesudah_rollback=Some(Queued) second=None ... executed=0`; B langsung + rollback → `second=None ... executed=0`; C selesai di Ctx sama → `status_sesudah_selesai=Some(Queued) third=None ... executed=1`; D dua `enqueue_after_commit` dalam satu Tx → `executed=1`; E Ctx baru (kontrol) → `executed=1`. Penulis `InlinePending` hanya `mark_pending`; penghapus hanya `testing.rs:48`; `testing::drain` menyamarkan bug. Pembatas dampak: tidak ada pemanggil `ctx.enqueue` produksi (`sites.rs:281` di mod tests); skenario C praktis tidak terjangkau (`CommitFlush` menunda Job ke akhir request, `run_ready` membuat Ctx baru per job); S10 membalik bawaan ke redis. Skenario D: upstream memanggil `enqueue_call` dua kali dan RQ 2.6.1 `queue.py:493-503` selalu rpush; apakah worker menjalankannya dua kali belum diverifikasi | minor → minor | M5 | G1-fix (`inline.rs`/`testing.rs` tanpa pemilik gelombang 2); S10 meniru uji semantik untuk `RedisJobQueue` (`enqueue_after_commit` belum queued sebelum commit, dedup sesudah rollback diterima) | kecil |
| G1C-2 | **CONFIRMED** | Container oracle (baca): `filelock-4.2.12.dist-info`, `Version: 4.2.12`, `License-Expression: MIT`, pyproject `filelock~=4.2.4`; `reference/frappe/pyproject.toml:15` sama. Repo: `THIRD_PARTY_NOTICES.md:593` di bawah "Tidak butuh bagian tersendiri" (pembukanya mengklaim versi dan lisensi diverifikasi G1 dari dist-info), ADR 0006:27, `handoff-s05.md:114-115` | minor → minor | M5 | G1-fix (notice, ADR 0006, bagian Notice handoff-s05); bila semantik saja dianggap tidak butuh bagian notice: keputusan ORCH, tetapi versi dan lisensi tetap dikoreksi | kecil |
| G1C-3 | **CONFIRMED** | Binary `target/debug/karat` (build 10.56, sesudah commit karat-cli/karat-jobs terakhir `d1bf750` 07.43): `redis` dan `rq` masing-masing pesan ganda, rc 1. Dari source (belum direproduksi karena serve tidak memanggil `get_sites`): `ConfigError` Io/Invalid/Write (`config.rs:12-33`) punya field `source` yang juga ada di Display, jadi `CliError::Config(Invalid)` tercetak tiga kali dan LockTimeout dua kali. Jalur Backend sudah terjangkau lewat env salah setel; Config/Io baru di S20-S22. Kosmetik | minor → minor | M5 | G1-fix (badan `CliError` milik S5; baris `owners.tsv` gelombang 2 di `lib.rs` hanya baris mod/registrasi) | kecil |
| G1D-1 | **CONFIRMED** | rustc 1.100.1 `'\u{0295}'.is_lowercase()=false`; Python 3.14.8 (unidata 16.0.0) `islower=True`, `'kqjzvxwʕΣ'.lower()` → `ς` vs Rust `σ`. Eksaustif ulang: islower/isupper beda 221 code point, hanya U+0295 yang assigned (`Ll`), sisanya `Cn` (tertutup masker); `lower()` dan tiga konteks sigma akhir atas 292.531 code point assigned: beda 1 (U+0295). Live (Guest, oracle vs Karat `karat_m5r24`): kasus Σ score 3/true vs 0/false; kontrol dengan `a` identik; `aʕBc` 4.0/5.0 vs 3.0/4.0. Tambahan, **arah tidak fail-safe**: `{"new_password":"kqjzvxwʕς","user_data":["kqjzvxwʕΣ"]}` oracle score 0/false, Karat score 3/true, jadi sesudah S17 Karat menerima password yang ditolak upstream | minor → minor (butuh nama dengan ʕ dan sigma akhir) | M5 | G1-fix (karat-zxcvbn), selesai sebelum S17 memasang kebijakan di `User.validate` | sedang (minimal: daftar pengecualian, kecil) |
| G1D-2 | **CONFIRMED** | Live (Guest): 18 karakter raw sama (753 byte); 19 karakter raw beda (oracle 730 byte orjson kompak, Karat 870 byte json.dumps, JSON hasil parse sama); 20 karakter sama (866 byte). orjson 3.11.9 di image: `dumps([10**19, 2**64-1])` berhasil, `2**64` TypeError "Integer exceeds 64-bit range"; fallback di `frappe/utils/data.py:2791-2796`. Komentar `has_big_int` sendiri menyebut "di luar rentang i64..u64" tetapi implementasi membatasi di i64, jadi satu-satunya nilai salah klasifikasi adalah 10**19. Dampak hanya teks respons | minor → minor | M5 | G1-fix (karat-zxcvbn scoring/pyval dan `password_policy.rs`) | kecil |
| G1D-3 | **CONFIRMED** | rustc 1.100.1: `{:e}` 1893768855040000.25 → `1.8937688550400003e15`, `{}`/`{:?}` → `...0.3`; Python 3.14.8 repr, json.dumps, dan orjson 3.11.9 → `...0.2` (half-even, ulp 0,25). Live: kedua password repro raw beda dengan panjang sama, JSON hasil parse sama. Cakupan lebih luas: pola `format!("{:e}")` sebagai "terpendek" ada di empat tempat, yaitu `karat-core json.rs:616` (`shortest_digits`, respons API, sejak `55aa46d` M1), `karat-core pyrepr.rs:200` (`py_float_repr`, dipakai karat-doc db/serialize/format/links), `karat-zxcvbn pyval.rs:247`, dan `karat-realtime handlers.rs:97` (Number.toString JS; tie-break V8 belum dicek). Tie hanya terjadi di tengah dua kandidat terpendek (misalnya pecahan .25/.75 di [2^50, 2^51)): sering di crack_times zxcvbn, jarang untuk field Float/Currency | minor → minor | M5 | G1-fix (karat-core `json.rs`/`pyrepr.rs` dan karat-zxcvbn `pyval.rs`, sebaiknya satu implementasi) | sedang |
| G1D-4 | **CONFIRMED** | `interfaces.md:285` hanya `Python{..}`; `lib.rs:38-48` memuat `Internal(String)` tanpa `#[non_exhaustive]`, dipakai `scoring.rs:111/226/234`, ditangani `password_policy.rs:59`; tercantum di `handoff-s06.md:38`, padahal `handoff-wave1.md:87` menyatakan signature M5-D1 cocok. Hanya dokumen kontrak; match eksaustif konsumen langsung tertangkap kompilator | minor → minor | M5 | G1-fix (`interfaces.md` bagian 6) | kecil |
| G1D-5 | **CONFIRMED** | Komentar `login_fail_cold_cache.yaml:8-9` dibantah langkah 3-4 (baris 40-51). Karat `karat_m5r24`: sesudah login Administrator ada Activity Log Login (ip_address terisi), tabSessions 1, `last_login` terisi dan `last_ip` 127.0.0.1; sesudah logout Activity Log Logout dan tabSessions 0; upstream menulis hal yang sama lewat `login_feed`/`logout_feed` dan `post_login`. Tidak ada beda nyata tersembunyi: `write/auth/login_lockout` tanpa kunci db_diff (dbdiff aktif untuk `write/**`, `docs/difftest.md:907`) memuat login/logout Administrator. Teks DEV-54 (`docs/deviations.md:63`) tidak membuat klaim sempit itu; hanya komentar YAML yang salah | minor → minor | M5 | G1-fix (komentar skenario; opsional teks DEV-54 dan db_check langkah 3-4) | kecil |
| G1E-1 | **CONFIRMED** | Source HEAD sama dengan reviewer (`status()` 369-385; uji 816-830 mengasersi V5 `Unported`; `9173af7` hanya mengubah teks guard). Ketujuh controller V5 berisi `pass` tanpa `track_seen`/`track_views`; plan bagian 3.2 tidak menugaskan pendaftaran modul V5 ke tahap mana pun. Repro (`karat_m5r25`, snapshot v5 `44ce63ff9e644738`): getdoc enam dokumen v5 oracle 200, Karat 501 `Karat M1: controller <DocType>.onload`; insert REST empat DocType 501. Uji usulan perbaikan: `tabDocType.custom=1` untuk modul V5 di DB pribadi (cabang Plain yang sama) → getdoc KT Customize, KT Perm Target, KT Queued Submit identik dengan oracle (diff `jq -S` 0 baris); KT Timeline lalu berhenti di D-4 "docinfo.communications berisi baris" (S-DOC-10, milik S19). Perbaikan satu baris cukup, dan sesudahnya narasi guard S-DOC-10/S-DOC-18 kembali akurat | major → **major** (bukan blocker M5-D20: bukan acceptance langsung dan jalurnya fail-closed D-4) | M5 | G1-fix butir pertama; saran ke ORCH: integrasi kecil sebelum S12/S14/S15 mulai (pola K-G2-1), karena G1-fix baru dapat slot sesudah S13 | kecil |
| G1E-2 | **CONFIRMED** | `docs/stubs.md:78`; INSERT `tabProperty Setter` v5 1 dan v4 (`git show 9f123c9`) 0; DB pribadi v5: `10  Check,Data,Text  KT Customized`. Klaim fakta [O] keliru, dampak runtime nihil | minor → minor (setara nit) | M5 | G1-fix (teks guard satu baris registri, M5-D22 a); alternatif: biarkan sampai S23 menghapus baris (U3); bila U3 ditolak baris bertahan sampai M7, jadi koreksi G1-fix lebih aman | kecil |
| G1E-3 | **CONFIRMED** | `guard.rs:58-64` dan `599-601` seperti reviewer; `SEED_META_COLUMNS` (`guard.rs:271`) hanya kolom `_comments`/`_liked_by`/`_user_tags`/`_assign` induk; `comment.py:222-239` `update_comment_in_doc` langsung return bila nama Comment sudah ada di `_comments`. Repro `karat_m5r25`: `counters --out` 86 entri; tujuh mutasi (Comment content, Document Follow user, Communication subject, DELETE User Group Member, ToDo description, DELETE Version `kt5-version-2`, Session Default `ref_doctype`) → `counters --compare` "86 entri sama", rc 0. `finalize_oracle` (`ci.sh:321-335`) menjalankan `verify-v*.sql` sesudah `restore_oracle`, jadi membuktikan pemulihan, bukan menangkap pencemaran; `difftest.sh:191` hanya `counters --compare`. Mitigasi sudah ada (pagar K-M5-8, aturan M5-D5); M5-D21 tidak eksplisit menuntut tabel ini | minor → minor | M5 | G1-fix (wilayah penjaga M5-D21, S3 gelombang 1 sudah selesai): perluas `SEED_EXTRA_TABLES` atau probe seed v5, bangkitkan ulang `seed-docs.txt` dari DB pristine v5; bila ORCH memilih tidak memperluas: keputusan ORCH dan batas dicatat di `docs/difftest.md` | kecil |

Tambahan dari verifikator yang tidak berupa temuan baru:

- **Lensa A**: G1A-1 punya varian dengan status HTTP berbeda (404 vs 500), jadi perbaikan wajib memanggil
  `get_meta(d)` sebelum TypeError. Di OE, `fid=0` menghapus 17 dari 24 File, termasuk folder Home dan Home/Attachments
  serta berkas privat user lain, dengan satu Deleted Document; cakupan draf GHSA sebaiknya mencakup `remove_attach`.
  Kewajiban M5-D11 d belum terpenuhi tetapi belum berdampak runtime.
- **Lensa B**: G1B-2 dinaikkan ke major. Temuan baru verifikator: `dbQuery` E2E tidak bisa dipakai di host ini karena
  `~/.my.cnf` menimpa `MYSQL_PWD`; perbaikannya `--no-defaults`, digabung dengan G1B-4. Koreksi kecil G1B-5: base
  roundtrip tercatat di log tahap, hanya tidak di `history.tsv`.
- **Lensa C**: G1C-1 sebaiknya selesai sebelum S10 memigrasikan `update_last_synced_on` (deduplicate) ke
  `ctx.enqueue`; teks DEV-29 ("dedup hanya per `job_id` dalam satu request") tidak perlu diubah bila G1C-1 diperbaiki.
- **Lensa D**: G1D-1 juga terjadi ke arah tidak fail-safe (Karat menerima password yang ditolak upstream sesudah S17),
  dan G1D-3 mencakup empat implementasi. Catatan reviewer di luar lensa (`find_by_credentials` memakai `str::trim`/
  `to_lowercase` Rust, bukan `strip()`/`lower()` Python; beda untuk U+001C–U+001F) tidak diverifikasi; dari sifat
  White_Space Rust dibanding `str.isspace` Python, klaim itu masuk akal.
- **Lensa E**: simulasi Plain menunjukkan perbaikan G1E-1 satu baris cukup; sisa di KT Timeline hanya D-4 docinfo
  (S-DOC-10/S19) yang sudah terdokumentasi.

## 4. Usulan rute untuk ORCH

Bagian ini usulan pencatat, disusun dari usulan verifikator, M5-D20, M5-D22 c, dan `docs/m5/owners.tsv` gelombang 2
(`0fbf922`). Rute diputuskan ORCH. "Tanpa pemilik gelombang 2" berarti path tidak ada di tabel gelombang 2 selain
baris `*`, sehingga bisa diberikan ke baris `G1-fix` (belum ada di `owners.tsv`, akan ditambahkan ORCH).

Tanda: **[K]** menyentuh keamanan produk; **[GHSA]** kandidat perluasan draf GHSA upstream yang disiapkan ORCH di luar
repo; **[H]** menyentuh pagar oracle hidup atau sumber daya host (keamanan harness).

### 4.1 Urutan yang disarankan

Tidak ada blocker (M5-D20), jadi tidak ada temuan yang wajib diperbaiki agen gerbang sebelum gelombang 2. Namun
G1-fix baru mendapat slot sesudah S13 (plan bagian 3.2 "Gelombang 2: 7 slot"), padahal empat temuan terikat waktu:

1. **G1E-1 (major)**: S12, S14, dan S15 mulai serentak di awal gelombang 2 dan langsung memakai DocType v5 (getdoc dan
   insert D-4). Usulan: integrasi kecil ORCH sebelum gelombang 2 mulai (pola K-G2-1 M4), yaitu satu baris di
   `ControllerRegistry::status` dan uji positif V5 dengan negatif nama mirip, ditambah smoke getdoc oracle (baca) vs
   Karat untuk ketujuh DocType. Alternatif: butir pertama G1-fix, dengan menerima tahap gelombang 2 kena D-4 sampai
   G1-fix masuk.
2. **G1B-2 (major) [H] dan G1B-4 [H]**: sebelum tahap gelombang 2 menjalankan spec `@M5` terhadap OE (plan 3.2
   langkah 1). Usulan: integrasi kecil ORCH yang sama atau butir awal G1-fix. Isinya `isLiveOracle` menilai URL lebih
   dulu, kind `oe` wajib port 197NN, `oracle-sandbox.sh serve` mencetak `E2E_TARGET_KIND`/`ORACLE_URL`, dan `dbQuery`
   dengan `--no-defaults`, sesi baca saja, serta larangan multi-statement. Sampai itu selesai, prompt tahap gelombang 2
   sebaiknya mewajibkan `ORACLE_URL` eksplisit setiap kali `E2E_TARGET_KIND=oe`.
3. **G1C-1**: sebelum S10 memigrasikan `update_last_synced_on` ke `ctx.enqueue`. Usulan: G1-fix, atau ORCH memberikan
   `crates/karat-jobs/src/inline.rs` dan `testing.rs` ke S10 (perlu baris baru `owners.tsv`), karena S10 tetap harus
   meniru uji semantiknya untuk `RedisJobQueue`.
4. **G1D-1 [K]**: sebelum S17 (gelombang 3) memasang kebijakan password di `User.validate`. G1-fix di gelombang 2
   cukup.

### 4.2 Rute per temuan

| Temuan | Severity | Usulan rute | Path dan kepemilikan gelombang 2 | Tanda | Catatan |
| --- | --- | --- | --- | --- | --- |
| G1E-1 | major | Integrasi kecil ORCH sebelum gelombang 2, atau G1-fix butir pertama | `crates/karat-doc/src/controller.rs`: baris `*` hanya untuk registrasi di `ControllerRegistry::builtin`; badan `status()` tanpa pemilik | – | Bagian 4.1 butir 1. Guard S-DOC-12 tetap, baru benar sesudah kode diubah |
| G1B-2 | major | Integrasi kecil ORCH sebelum spec `@M5` gelombang 2, atau G1-fix butir awal | `e2e/tests/helpers.ts`, `scripts/oracle-sandbox.sh`: tanpa pemilik | [H] | Bagian 4.1 butir 2; satu perbaikan dengan G1B-4 |
| G1B-4 | minor | Bersama G1B-2 | `e2e/tests/helpers.ts`: tanpa pemilik | [H] | Termasuk `--no-defaults` (temuan verifikator) |
| G1B-3 | minor | G1-fix | `scripts/oracle-sandbox.sh`: tanpa pemilik; skrip bersama, ubah baca-ubah-`mv` di bawah flock (M5-D22 f) | [H] | – |
| G1B-1 | minor | G1-fix | `scripts/report/ci-stats.py`: tanpa pemilik | – | Tambah kasus self-test spec parsial dan skip penuh |
| G1B-5 | minor | Permintaan di handoff-s03b (masuk syarat selesai S3b); cadangan G2 | `scripts/ci.sh` hunk tahap dan history: S3b (baris 47); M5-D22 c melarang G1-fix | – | – |
| G1A-1 | minor | G1-fix (hunk `get_open_count`/`get_external_links`) | `crates/karat-desk/src/misc/notifications.rs`: S14 memiliki hunk `get_notification_info` saja (baris 162), jadi baris G1-fix bercatatan hunk dan `--patch`; `scenarios/read/misc/get_open_count.yaml`: tanpa pemilik | – | Urutan upstream `get_meta(d)` sebelum TypeError (varian 404) |
| G1A-2 | minor | Pecah tiga: skenario dan bukti OE oleh G1-fix; teks baris DEV-46 lewat permintaan ke S14; tabel U5 K1 dan draf GHSA oleh ORCH | `docs/deviations.md` baris DEV-46: hunk S14 (baris 163); `docs/m5/plan.md`: ORCH; skenario baru di luar pola `scenarios/write/delete/*` milik S10 (usulan nama: `scenarios/write/file/remove_attach_non_str.yaml`); `crates/karat-desk/src/file_api.rs` tidak perlu diubah | [K] [GHSA] | Karat sudah fail-safe. GHSA: role All punya delete File dan `has_permission` hanya atas baris pertama (`file.py:1129-1166`), dari source |
| G1A-3 | minor | ORCH | `docs/m5/interfaces.md`: ORCH (M5-D22 d); G1 sudah ditutup, jadi lewat ORCH atau G1-fix bila ORCH memberi baris. Bila nama dijadikan `pub`: hunk kode G1-fix | – | Pemilik baru kewajiban M5-D11 d (C14): keputusan ORCH (S16/S17 menurut `gaps.md:195`) |
| G1D-4 | minor | ORCH, bersama G1A-3 | `docs/m5/interfaces.md` bagian 6: ORCH | – | – |
| G1C-1 | minor | G1-fix, atau ORCH memindahkan path ke S10 | `crates/karat-jobs/src/inline.rs`, `testing.rs`: tanpa pemilik (S10 memiliki `queue.rs`, `worker.rs`, `execute.rs`, `lua/*`) | – | Bagian 4.1 butir 3. Permintaan uji semantik `RedisJobQueue` ke S10 |
| G1C-2 | minor | G1-fix, atau G2 (notice diterapkan agen gerbang, M5-D22 a) | `THIRD_PARTY_NOTICES.md`, `docs/adr/0006-*.md`, `docs/m5/handoff-s05.md`: tanpa pemilik gelombang 2 | – | Keputusan ORCH: bagian notice tersendiri atau cukup koreksi versi dan lisensi |
| G1C-3 | minor | G1-fix | `crates/karat-cli/src/lib.rs` badan `CliError`: tanpa pemilik; S10 menambah varian Command lewat baris `*`, jadi edit per hunk | – | – |
| G1D-1 | minor | G1-fix sebelum S17 | `crates/karat-zxcvbn/*`, `scripts/gen-zxcvbn-data.sh`: tanpa pemilik | [K] | Keputusan ORCH: apakah generator tabel CPython digabung dengan milik S13 (`crates/karat-core/src/pystr.rs`, `crates/karat-core/data/unicode_*`, `oracle/scripts/gen_unicode_tables.py`) atau tetap terpisah di karat-zxcvbn |
| G1D-2 | minor | G1-fix | `crates/karat-zxcvbn/src/{scoring,pyval}.rs`, `crates/karat-auth/src/password_policy.rs`, `scenarios/read/auth/password_strength*`: tanpa pemilik | – | Satu seed property tambahan di syarat selesai |
| G1D-3 | minor | G1-fix | `crates/karat-core/src/{json,pyrepr}.rs`, `crates/karat-zxcvbn/src/pyval.rs`: tanpa pemilik (S13 hanya `pystr.rs`); `crates/karat-realtime/src/handlers.rs` tanpa pemilik | – | Bug lama sejak M1 (`55aa46d`). Tie-break JS (V8 Number.toString) dicek terpisah sebelum `handlers.rs` disentuh |
| G1D-5 | minor | G1-fix | `scenarios/write/auth/login_fail_cold_cache.yaml`: tanpa pemilik | – | Komentar cukup tanpa jendela. db_check tambahan butuh bukti OE atau jendela G2 (`write/auth/` dipagari dari oracle hidup) |
| G1E-2 | minor | G1-fix | `docs/stubs.md` baris S-META-09: pemilik S23 (gelombang 4, tidak aktif) | – | Alternatif: tunggu S23 (bergantung U3) |
| G1E-3 | minor | G1-fix, atau keputusan ORCH untuk hanya mendokumentasikan batas | `crates/karat-difftest/src/guard.rs`, `crates/karat-difftest/data/seed-docs.txt`: tanpa pemilik (S3b hanya `runner.rs`, `main.rs`, `scenario.rs`) | [H] (ringan) | `seed-docs.txt` dibangkitkan ulang dari DB pristine v5 |

Tidak ada temuan yang diusulkan ke M6 atau M7: semuanya jalur M5 (K32). Butir G1-fix dari review ini menambah
daftar yang sudah diputuskan: K-M5-6 (R0A-2), K-M5-8 (`Atom::Tuple`), K-M5-17 (tabel probe uji), dan K-M5-19
(`get_country_timezone_info`).

### 4.3 Butir unchecked yang dibawa ke G2

Dibawa sekali (M5-D20). Kolom kedua adalah yang perlu diperiksa ulang di G2 sesudah perbaikan.

| Butir | Diperiksa di G2 |
| --- | --- |
| A1 | `interfaces.md` dicocokkan lagi dengan HEAD sesudah G1A-3 dan G1D-4, termasuk antarmuka gelombang 2 yang di-commit S9, S12, S13, S14 |
| A4 | DEV-46 mencakup `remove_attach` (G1A-2) dan `assign_to` (S14); uji yang gagal bila pagar `get_open_count` dicabut (R0A-3 "Sisa", pemilik diputuskan ORCH) |
| A15 | Cabang fieldname None `get_open_count` setara oracle, termasuk varian DocType yang tidak ada (G1A-1) |
| B3 | Sisi E2E pagar: `requireRestoredRun` dengan `E2E_TARGET_KIND=oe` tanpa `ORACLE_URL` gagal; `dbQuery` menolak multi-statement (G1B-2, G1B-4) |
| B5 | Penjaga detak OE kebal env (G1B-3) |
| B7 | `ROUNDTRIP_SCHEMA_BASE` dibuang atau dicatat oleh `ci.sh` (G1B-5, S3b) |
| B8 | Peta acceptance tidak lagi memberi `ok` palsu (G1B-1); risiko sisa batas H9 per byte |
| C7 | Siklus `InlinePending` (G1C-1) dan uji dedup S10 untuk `RedisJobQueue` |
| C11 | Pesan galat CLI tunggal (G1C-3) |
| C15 | Notice filelock (G1C-2) |
| D1 | Property zxcvbn dengan seed baru lulus `raw` sesudah G1D-2 dan G1D-3; korpus mengirim `user_data` eksplisit dan karakter kontrol |
| D2 | Perbandingan eksaustif Unicode di `gen-zxcvbn-data.sh --check` (G1D-1) |
| D3 | `ZxcvbnError::Internal` di `interfaces.md` (G1D-4); Error Log 500 sesudah S9 |
| D15 | Komentar dan cakupan db_check `login_fail_cold_cache` (G1D-5) |
| E5 | Cakupan penjaga seed v5 (G1E-3) |
| E11 | Smoke getdoc ketujuh DocType v5 oracle vs Karat (G1E-1) |
| E13 | Guard S-DOC-12 benar sesudah G1E-1; guard S-META-09 (G1E-2) |

### 4.4 Catatan tanpa temuan yang perlu pemilik

- **S10**: `primary_action` "Monitor System Health" QueueOverloaded terjangkau sesudah antrean Redis aktif; belum ada
  baris stub atau DEV dan belum masuk handoff-wave1 bagian 8 (C4). RQ dengan `job_id` sama tanpa dedup kemungkinan
  mendorong id dua kali (worker menjalankan dua kali, Inline sekali), perlu diverifikasi di OE (C, verifikator C
  skenario D). Envelope tanpa `failure_ttl`/`result_ttl` (C8). `CLI_DB_MAX_CONNECTIONS` 2 dan AppConfig bawaan
  SiteRunner ditinjau S10/S21 (C12).
- **DEV-29 (S10)**: Inline `push_now` menandai `flags.commit`, sehingga GET yang meng-enqueue ikut meng-commit tulisan
  lain GET itu (upstream rollback). DEV-29 menyebut `flags.commit` tetapi tidak menyebut akibat ini; presedennya
  `update_last_synced_on` M4. Pola yang sama di `add_seen`/`add_viewed` (A11) perlu diperhatikan S17.
- **`update_common_site_config`** dengan `--sites .`: kunci global menjadi `./config`, bukan `<bench>/config` (kasus
  tepi; bawaan `var/sites` aman). Pemilik usulan: S21/S22 saat perintah CLI admin di-port.
- **Permission Log (A14)**: uji pagar "setiap controller Rust untuk kelas manifest perm_log mengembalikan Some untuk
  on_update" diusulkan untuk tahap yang mem-port controller ber-perm_log (S15, S17) dan ditagih review G4 lensa B.
- **Biaya login (A5)**: SCAN ganda `user:<u>*` per login; informatif untuk NFR-2 (S25).
- **Enumerasi timing login (D15)**: user tidak ada dijawab tanpa pbkdf2, ditiru dari upstream. Kandidat hardening M7,
  bisa dimasukkan ORCH ke draf GHSA bersama DEV-54. **[GHSA]**
- **`find_by_credentials` (di luar lensa D)**: `str::trim`/`to_lowercase` Rust vs `strip()`/`lower()` Python, beda
  untuk U+001C–U+001F; kode M2, belum diverifikasi. Verifikasinya menulis (login gagal menulis Activity Log dan counter
  tracker), jadi hanya di OE. Usulan: G1-fix memverifikasi di OE, atau dicatat M7 bila fail-closed.
- **K-M5-11 (E6)**: `/desk` pertama juga menulis `tabUser.last_known_versions`. Keputusan ORCH: tambahkan kolom itu ke
  tafsir K-M5-11 (jejak yang sama dengan `user_limited`) atau biarkan.
- **Dokumen kecil**: `CLAUDE.md` hanya menyebut `kt5-comm-1` (E15); dok kepala `perm_two_appstate.rs` tidak akurat
  (A10); `--stamp-rev` `check-m4-docs.sh` diterima di luar self-test (B11). Usulan: G1-fix bila sempat.
- **Jendela G2**: `reset-db --verify-only` terhadap DB oracle hidup hanya bermakna di titik jendela, karena login dan
  request token sesudah pemulihan menulis tabActivity Log dan tabUser (B6, bagian 5).

### 4.5 Keputusan ORCH yang diminta

1. Urutan G1E-1 dan G1B-2/G1B-4: integrasi kecil sebelum gelombang 2, atau G1-fix (bagian 4.1).
2. Baris `G1-fix` di `owners.tsv`, termasuk hunk `get_open_count` di `notifications.rs` (berbagi berkas dengan S14) dan
   berkas tanpa pemilik di bagian 4.2.
3. Pemilik `inline.rs`/`testing.rs` (G1C-1): G1-fix atau S10.
4. Permintaan ke S14 (baris DEV-46 `remove_attach`) dan S3b (`ROUNDTRIP_SCHEMA_BASE`), lewat prompt atau handoff
   tahap pemilik (M5-D22 c).
5. Pemilik baru kewajiban M5-D11 d (C14, pemanggil pertama `clear_doctype_cache` di jalur tulis).
6. Cakupan draf GHSA: `remove_attach` (G1A-2) dan, opsional, enumerasi timing login.
7. Notice filelock: bagian tersendiri atau koreksi saja (G1C-2).
8. Tabel Unicode CPython: satu generator bersama S13 atau terpisah di karat-zxcvbn (G1D-1).
9. Penjaga seed v5: perluas atau dokumentasikan batas (G1E-3).
10. Tafsir K-M5-11 untuk `last_known_versions` (bagian 4.4).

## 5. Lingkungan, sentuhan oracle, dan sisa pembersihan (untuk ORCH)

Sentuhan oracle hidup selama review dan verifikasi (dilaporkan agen; counter tidak bergeser: tabSeries `'' 12`,
`KT- 2`, `KT-SER-2026- 3`, `KTS- 7`; tabSessions oracle 0 di akhir):

- **Reviewer A**: satu request baca `get_open_count` (token `user_sysmgr`, tanpa sesi), dikirim **tanpa** memegang
  `oracle_lock_shared` (pelanggaran aturan, dicatat apa adanya).
- **Verifikator A**: empat request `get_open_count` di bawah kunci bersama; dua dijawab 500. Setiap 500 di oracle
  memanggil `log_error_snapshot(defer_insert=True)`, yang mengantre entri Error Log di Redis oracle
  (`insert_queue_for_Error Log`). Scheduler oracle mati (`enable_scheduler` 0), jadi tabError Log tetap 0; antrean itu
  hilang di pemulihan berikutnya. Request reviewer A juga begitu. Redis oracle tidak dibaca atau disentuh.
- **Reviewer B**: baca saja (`verify-v5.sql` 0 beda, `reset-db --verify-only` atas DB oracle). **Verifikator B**: DB
  sekali pakai `karat_m5r22_probe` di MariaDB 3320 (server yang sama dengan DB oracle), dibuat lalu di-DROP.
- **Lensa C**: `docker exec` python dengan `frappe.init` saja (tanpa connect, login, atau tulis) dan pembacaan
  metadata filelock.
- **Reviewer D**: dua run property (300 dan 600 kasus). Runner login dan logout Administrator serta `user_limited`
  sendiri, sehingga ada 10 baris Activity Log baru dan kolom `last_*` tabUser berubah (jejak inilah yang membuat
  `reset-db --verify-only` reviewer B rc 1). Ditambah ±25 request Guest `test_password_strength`, `docker exec cat`
  sumber zxcvbn, dan dua container `docker run --rm --network none` dari image oracle. **Verifikator D**: request Guest
  di bawah kunci bersama; property tidak dijalankan ulang.
- **Reviewer E**: satu login, `/desk`, dan logout ber-CSRF `user_follow` (diizinkan K-M5-11), ditambah request token
  `user_sysmgr`, `user_limited`, `user_perm` (`last_active`/`last_ip`); `/desk` juga mengisi `last_known_versions`.
  **Verifikator E**: 12 getdoc DocType v5 dengan token `user_sysmgr` (DocType tanpa `track_seen`/`track_views`; tabView
  Log 0).
- Tidak ada OE, Playwright, atau skenario `write/`/reset terhadap oracle hidup. OE hanya dipakai verifikator A (r21,
  slot `res-lock oe`, `down --drop` di akhir).

Akibatnya DB oracle hidup kini berbeda dari pristine di tabActivity Log dan tabUser, dan Redis oracle memuat antrean
Error Log tertunda, sampai pemulihan di jendela G2. `reset-db --verify-only` terhadap oracle hidup akan gagal sampai
saat itu, dan itu bukan regresi.

Sisa pembersihan yang `rm -rf`-nya ditolak izin sesi reviewer (tidak dihapus pencatat; pola K-G4-6, tabel tindakan
manual [handoff-keputusan.md](handoff-keputusan.md) bagian 7):

| Sisa | Asal | Ukuran dan isi |
| --- | --- | --- |
| `target/r13-copy` | Reviewer lensa C; dipakai ulang verifikator C (tulisan di luar scratch, dicatat verifikator) | ±630 MB di `/home`, artefak build uji karat-jobs, tanpa rahasia. Target dir hanya dihapus gerbang atau user |
| `target/r14-copy` | Reviewer lensa D | ±21 MB di `/home`, build program pembanding Unicode |
| Scratch `m5-review-g1/C/src` dan `m5-review-g1/C/bin` | Reviewer lensa C | ±28 MB salinan `git archive` HEAD dan ±105 MB binary karat, di disk root |
| Scratch `m5-review-g1/D/bin` | Reviewer lensa D | ±161 MB salinan binary karat dan karat-difftest, di disk root |
| Scratch `m5-verify-g1/B/home` | Verifikator lensa B | Direktori kosong (HOME alternatif probe) |

Sisa lain milik lensa tidak ada: proses Karat, DB dan user DB `karat_m5r1*`/`karat_m5r2*`, `var/sites-karat_m5r*`,
kunci Redis prefix reviewer, OE, dan sesi login sudah dibersihkan agen masing-masing (dilaporkan `cleanup_done`; lensa C
dan D reviewer `false` hanya karena sisa di tabel ini). `df -h /` saat verifikasi 9,6–9,8 GB, saat pencatatan 10 GB.
