# M3 riset: suite `write/`, uji bolak-balik, dan strategi controller (input ADR 0004)

Riset 8 Des 2026 terhadap Frappe v16.63.1 (`042b589`, `reference/frappe`) dan HEAD Karat saat itu (`4799701`, binary
`target/debug/karat` 08:09). Cakupan:

- (a) harness: cara suite `write/` membuktikan "respons sama **dan** selisih isi database kosong setelah normalisasi",
  pemulihan/isolasi antar skenario, uji 50 insert paralel, uji bolak-balik `bench migrate`, dan matriks skenario;
- (b) controller Python: DocType inti yang controller-nya tersentuh jalur tulis M3 pada fixture, statistik hook
  controller seluruh frappe, dan opsi strategi untuk ADR 0004 (Gate 1 keputusan 4);
- (c) 13 stub bermilestone M3 di `docs/stubs.md`: syarat penghapusan dan topik pemiliknya.

Topik lain yang sudah menulis catatan dirujuk, tidak diulang: [lifecycle.md](lifecycle.md) (urutan hook, Version,
submit/cancel/amend), [naming.md](naming.md) (penamaan, child table, `tabSeries`, 50 paralel di oracle),
[validation.md](validation.md) (validasi, sanitasi ammonia, permlevel), [delete.md](delete.md) (hapus, cek link).

Penanda verifikasi:

- **[OE]** oracle efemeral: Frappe asli dari image oracle yang sama (`karat-oracle:v16.63.1`), dijalankan sebagai
  container sementara di jaringan `karat-oracle_default` terhadap DB pribadi hasil `fixtures/snapshot.sql.gz` dan Redis
  sementara. Oracle hidup tidak disentuh. Dipakai untuk pilot `bench migrate` dan perbandingan isi DB penuh.
- **[O]** oracle hidup, hanya baca: query `information_schema`, hitung baris, variabel server MariaDB, dan skrip `ast`
  di container `backend` (tanpa import modul Frappe). Tidak ada data oracle hidup yang ditulis oleh riset ini.
- **[K]** binary Karat HEAD dengan DB pribadi `karat_m3suite` (sudah dihapus).
- **[S]** hanya dari membaca source.
- **[R:x]** diverifikasi topik lain (dokumen `x.md`), dikutip.

## 0. Ringkasan temuan

1. **Harness sekarang hanya membandingkan tabel yang disebut `db_check`.** Tabel lain yang ditulis salah satu sisi
   (mis. `tabComment` `Deleted`, `tabDeleted Document`) tidak pernah terlihat. Untuk acceptance M3 dibutuhkan
   pembanding isi DB otomatis per skenario. [S: `karat-difftest/src/runner.rs:db_check` 444-489]
2. **Mendeteksi tabel yang berubah itu murah.** `CHECKSUM TABLE` atas 303 tabel snapshot butuh 0,16 detik. Dua DB yang
   dipulihkan dari snapshot yang sama memberi checksum identik per tabel. Setelah login, `savedocs` insert dan update,
   lalu logout, himpunan tabel yang berubah sama di kedua sisi: `tabUser`, `tabActivity Log`, `tabKT Simple`,
   `tabVersion` [OE][K].
3. **Pilot perbandingan tabel penuh oracle efemeral vs Karat lulus untuk data dokumen.** `tabKT Simple`, `tabVersion`,
   dan `tabSeries` sama setelah normalisasi. Selisih yang tersisa hanya tiga [OE][K]:
   - IP klien (`10.0.2.1` di oracle lewat gateway docker, `127.0.0.1` di Karat; M2-D17);
   - `tabSessions.sid` = `sha256(sid)` 64 hex, yang tidak dikenali normalizer (hanya hash 10 dan 56 karakter);
   - `sessiondata.session_ip`.
4. **Urutan dump child table tidak deterministik.** Baris child berbagi `creation` dengan induknya (25 baris KT Child
   hanya punya 10 nilai `creation`), jadi `ORDER BY creation, name` memecah seri dengan nama hash acak. Hasilnya beda
   antar sisi untuk baris baru [O][R:lifecycle]. Ini harus diperbaiki sebelum skenario child pertama.
5. **Reset tingkat tabel dari DB pristine butuh 0,19 detik.** Pemulihan penuh butuh 38-67 detik (`docs/difftest.md`),
   atau 45-55 detik di pengukuran ini. Setelah `DELETE` lalu `INSERT … SELECT` dari DB pristine, checksum keempat tabel
   kembali identik dengan snapshot [K]. Dengan begitu isolasi per skenario (`isolation: reset`) layak untuk skenario
   yang bergantung pada counter bersama.
6. **Uji bolak-balik bisa dijalankan tanpa menyentuh oracle hidup [OE].**
   - Caranya: container sementara dari image oracle di jaringan `karat-oracle_default`, direktori `sites/` sendiri
     (site sementara yang `site_config.json`-nya menunjuk DB Karat), dan Redis sementara.
   - `bench --site <tmp> migrate` selesai dalam ±35 detik.
   - Skema (6.768 baris `information_schema` TABLES/COLUMNS/STATISTICS) identik sebelum dan sesudah, baik untuk DB
     snapshot murni maupun DB yang ditulis Karat.
   - 172 dokumen (semua DocType Karat Fixtures non-child non-single + Version) terbaca lewat `frappe.get_doc` tanpa
     error.
   - `migrate` sendiri menulis data (Workspace, Has Role, Tag Link, `tabSingles`, dan lainnya; 16 nama di
     `touched_tables.json`), jadi pembanding bolak-balik harus skema + `get_doc`, bukan isi data.
7. **Statistik controller [O, `ast` atas source di container]:**
   - frappe v16.63.1 punya 333 DocType (snapshot 344 = 333 + 11 Karat Fixtures).
   - 162 punya minimal satu method hook siklus hidup yang tidak kosong. Terbanyak: `validate` 112, `on_update` 82,
     `on_trash` 64, `autoname` 27, `before_insert` 25, `after_insert` 20.
   - 171 tidak punya method hook sama sekali: 112 child, 14 single, 2 virtual, dan 45 DocType biasa.
8. **Jalur tulis M3 pada fixture hanya menyentuh empat controller inti:**
   - `Version`: insert internal, controller tanpa event simpan.
   - `Deleted Document`: hanya `db_insert`.
   - `Comment`: feed `Deleted`. Efektifnya hanya `validate` (`comment_email`, sanitasi `None`).
   - `Activity Log`: login/logout, sudah di-port di M2.

   DocType lain yang terkena hanya disentuh lewat SQL langsung di job `delete_dynamic_links`: ToDo, DocShare, View Log,
   Document Follow, Notification Log, Submission Queue, Email Unsubscribe, Communication (+Link), Activity Log.
   `doc_events["*"]` bawaan frappe no-op untuk DocType fixture [S][R:lifecycle].
9. **Tidak semua 13 stub M3 bisa dihapus utuh di M3 tanpa melanggar penjadwalan SPEC**:
   - S-DOC-01: controller inti lain baru di M4/M5/M6.
   - S-AUTH-09: Notification butuh `safe_eval` Python dan Email Queue.
   - S-HTTP-17: `rename` M7, `add_comment` butuh controller Comment M5.
   - Bagian S-DOC-04/05/06/07: Phone, Code Python, `dateutil`, data URL ke File, terjemahan, field virtual.

   Usulan: pecah barisnya menjadi baris baru ber-milestone yang benar. Ini perlu persetujuan user, sejalan dengan Q-V1
   di validation.md.
10. **Self-check terhadap oracle hidup butuh tiga perluasan harness:**
    - nama unik per sisi `${uniq}` yang disamarkan, karena nama `field:`/Prompt sisi A membuat sisi B 409;
    - normalisasi nomor seri khusus self-check (`volatile`), karena sisi A dan B memakai counter yang sama;
    - `settle` untuk job `delete_dynamic_links` yang di oracle berjalan asinkron setelah commit.

## 1. Sumber yang dibaca

### 1.1 Upstream

| File | Fungsi (baris) |
| --- | --- |
| `frappe/model/document.py` | `run_method` (1562-1583), `run_notifications` (1589-1645), `run_before_save_methods` (1712-1745), `load_doc_before_save` (1747-1764), `run_post_save_methods` (1766-1802), `notify_update` (1816-), `save_version` (1911-1935), `hook`/`compose`/`composer` (1937-1985) |
| `frappe/model/delete_doc.py` | `delete_dynamic_links` (542-558), `delete_references` (561-570), `clear_references` (573-590), `clear_timeline_references` (593-594), `insert_feed` (595-) |
| `frappe/core/doctype/comment/comment.py` | `Comment.after_insert` (59-67), `validate` (69-74), `on_update` (76-88), `on_trash` (90-92), `notify_change` (94-113), `remove_comment_from_cache` (115-121), `update_comment_in_doc` (222-239), `get_comments_from_parent` (242-263), `update_comments_in_parent` (266-) |
| `frappe/desk/doctype/todo/todo.py` | `ToDo.validate` (40), `on_update` (68), `on_trash` (74), `update_in_reference` (88-135) |
| `frappe/desk/form/assign_to.py` | `close_all_assignments` (176); satu-satunya pemanggil jalur dokumen: `automation/doctype/assignment_rule/assignment_rule.py` (112) |
| `frappe/hooks.py` | `doc_events` (221-), `on_session_creation` (119), `on_logout` (126) |
| `frappe/core/doctype/attachment_queue/attachment_queue.py` | `unlink_deleted_document` (129-) |
| `frappe/search/sqlite_search.py` | `update_doc_index` (1954-), `delete_doc_index` (1983-) |
| `frappe/sessions.py` | `sha256_hash(sid)` (41), `insert_session_record` (343), `update_user_metadata` (497-533, `run_notifications` 530-533) |
| `frappe/email/doctype/notification/notification.py` | `evaluate_alert` (847-887: `safe_eval` kondisi Python, `evaluate_filters`, `alert.send`) |
| `frappe/app.py` / `frappe/utils/error.py` | `log_error_snapshot` (app 432; error 163-174: `log_error(defer_insert=True)`) |
| `frappe/migrate.py` | `SiteMigration.setUp` (84-97), `tearDown` (99-117), `pre_schema_updates` (120-), `run_schema_updates` (146-155), `post_schema_updates` (157-212), `required_services_running` (214-227), `lower_lock_timeout` (229-236), `kill_idle_connections` (238-267), `run` (269-295) |
| `frappe/database/database.py` | `log_touched_tables` (1535-1561) |
| `frappe/database/__init__.py` | `get_db` (63-) |
| `frappe/**/doctype/*/<nama>.py` | Semua 333 controller, dipindai `ast` (bagian 2.7) |

### 1.2 Karat (HEAD)

| File | Isi yang relevan |
| --- | --- |
| `crates/karat-difftest/src/db.rs` | `dump_table` (86-): protokol teks, urutan `ORDER BY creation, name` (115-137) |
| `crates/karat-difftest/src/runner.rs` | `Side::new` (87-, variabel bawaan `host`, `origin`, `user`, `run_id`), `db_check` (444-489, normalisasi berpasangan lalu `drift`), `dump` (491-524, satu koneksi per sisi) |
| `crates/karat-difftest/src/normalize.rs` | `is_hash_like` (67-83: 10 karakter `[0-9a-v]` atau 56 hex), aturan nilai bersama, `<TSn>` |
| `crates/karat-difftest/src/scenario.rs` | `DbCheck` (152-190), `milestone` |
| `scripts/harness.sh`, `scripts/difftest.sh`, `scripts/karat-env.sh`, `scripts/snapshot.sh` | Pemulihan per suite, Redis Karat per prefix, DB pribadi |
| `crates/karat-doc/src/controller.rs` | `is_plain` (29): Karat Fixtures, kustom non-tree, `Version`/`Activity Log` insert internal |
| `crates/karat-doc/src/guard.rs` | `check_save` (27-): pagar S-DOC-01/S-DOC-08, `GUARD_SQL` (13) |
| `crates/karat-doc/src/save.rs` | `insert` (408), `save` (469), komentar STUB S-DOC-02/04/07/09 |
| `crates/karat-doc/src/activity_log.rs` | Controller kecil Activity Log (M2-D17) |
| `crates/karat-sdk/src/hooks/{mod.rs,frappe.rs}` | Manifest hooks statis, `doc_events` (frappe.rs 203-) |
| `crates/karat-core/src/cache.rs` | `Invalidation`/`CacheKind` (379-434), kanal `<db>\|karat:invalidate` |
| `oracle/compose.yaml` | Jaringan, layanan (`queue` worker jalan, scheduler dimatikan `oracle/up.sh`) |

## 2. Perilaku presisi

### 2.1 Harness hari ini: apa yang dibandingkan `db_check`

1. `db_check` per langkah: `{table, where, columns}`. Tabel di-dump dari kedua DB lewat protokol teks MariaDB.
   Kolomnya mengikuti urutan tabel, barisnya `ORDER BY creation, name` bila kedua kolom ada. Tanpa kolom itu, semua
   kolom dipakai sebagai urutan (mis. `tabSeries`, `tabSingles`, `__Auth`) [S `db.rs` 115-137].
2. Dump dinormalisasi berpasangan (`normalize_pair`) dengan `SideNorm` milik langkah itu, jadi pemetaan hash `<Hn>` dan
   timestamp `<TSn>` sama dengan pemetaan di respons langkah yang sama. Nilai yang muncul di kedua sisi (seed) tetap
   literal [S].
3. Dua kemungkinan hasil:
   - Ada selisih: dilaporkan per daun, `db[<tabel>][i].<kolom>`.
   - Tidak ada selisih: cek pergeseran timestamp mentah (`ts_tolerance`).
4. Pemulihan hanya sekali per suite (`scripts/difftest.sh`, `DIFFTEST_RESTORE=all`):
   - oracle: `restore_oracle` (DROP/CREATE + impor snapshot, lalu `FLUSHALL` `redis-cache` oracle), 38-67 detik;
   - Karat: `restore_karat_db` + `flush_karat_redis`, lalu restart Karat (cache L1).

   Self-check (`--self-check`) berjalan tanpa pemulihan terhadap oracle hidup. Sisi A dan B adalah oracle yang sama,
   dengan langkah berselang-seling A lalu B.
5. Di self-check, tabel penuh selalu sama karena kedua sisi membaca DB yang sama. Di oracle vs Karat, tabel penuh hanya
   sama bila kedua DB menerima tulisan identik sejak pemulihan. Artinya semua skenario sebelumnya harus lulus. Satu
   kegagalan tulis di tengah suite merambat ke semua `db_check` tabel penuh berikutnya dan ke nomor seri.

Kekurangan untuk jalur tulis (nomor G dipakai di bagian 4 dan 6):

| # | Kekurangan | Bukti |
| --- | --- | --- |
| G1 | Urutan baris child tidak deterministik: child berbagi `creation` induk, jadi pemecah serinya nama hash | [O] 25 KT Child / 10 nilai `creation`, 90 KT Types Tag / 45; dump urut `idx` 2,1 untuk `KTP-00001` |
| G2 | Kolom yang hanya ditulis satu sisi atau tabel yang tidak disebut skenario tidak pernah dibandingkan (tidak ada pembanding seluruh DB) | [S] |
| G3 | IP klien berbeda per sisi: `tabActivity Log.ip_address`, `tabUser.last_ip`, `tabSessions.sessiondata.session_ip`. Hari ini dikecualikan manual lewat `columns` (M2-D17) | [OE][K] bagian 3.1 |
| G4 | `tabSessions.sid` = `sha256_hash(sid)` (`sessions.py` 41) 64 hex, tidak dikenali `is_hash_like` | [OE][K][S] |
| G5 | `__Auth.password` (Password field, `api_secret`) berisi token Fernet acak (IV + waktu) | [S][R:validation W12] |
| G6 | Job after-commit oracle (`delete_dynamic_links`) menulis DB secara asinkron di worker RQ: `tabVersion`, `tabComment`, `tabToDo`, `tabDocShare`, dan lainnya terhapus setelah respons | [R:lifecycle 2.10, delete 2.10] |
| G7 | Self-check: nomor seri sisi A dan B berbeda (counter yang sama dipakai dua kali) | [R:naming 6.4] |
| G8 | Self-check: nama `field:`/Prompt/v2 ber-`name` yang dibuat sisi A membuat insert sisi B 409 | [S] |
| G9 | Ketergantungan urutan antar skenario dan rambatan kegagalan (butir 5 di atas) | [S] |
| G10 | Hash tanpa angka di dalam teks JSON kolom (`tabVersion.data`, `tabDeleted Document.data`, `_comments`) hanya dikenali bila nilainya juga muncul utuh di dokumen yang sama atau dipasangkan dengan hash berangka. Peluang gagal kecil (±1-3% per nama per sisi) dan tidak deterministik | [S `normalize.rs` 659-] |
| G11 | `CHECKSUM TABLE` tidak mencakup objek `SEQUENCE` (snapshot: `flow_knowledge_chunk_id_seq`, `web_form_list_column_id_seq`). Autoincrement v16 memakai sequence | [O] |

### 2.2 Tabel yang ditulis jalur tulis M3 pada fixture

Gabungan jejak SQL topik lifecycle dan delete [R:lifecycle, R:delete] dan pilot ini [OE][K]:

| Sumber | Tabel | Kapan |
| --- | --- | --- |
| Login/logout harness (setiap skenario ber-`as`) | `tabSessions` (INSERT lalu DELETE saat logout), `tabUser` (`last_login`, `last_ip`, `last_active`), `tabActivity Log` (2 baris: login, logout) | Sinkron |
| Insert/update/submit/cancel | `tab<KT …>` + child, `tabVersion` (bila ada diff), `tabSeries` (autoname seri/`format:`), `tabSingles` (KT Single) | Sinkron |
| Delete | `tab<KT …>` + child (DELETE), `tabSeries` (revert bila nomor terakhir), `tabDeleted Document` (`db_insert`), `tabComment` (`Deleted`), `tabTag Link`, `__global_search`, `__Auth` (DELETE) | Sinkron |
| Delete, job `delete_dynamic_links` | `tabSubmission Queue`, `tabToDo`, `tabEmail Unsubscribe`, `tabDocShare`, `tabVersion`, `tabComment`, `tabView Log`, `tabDocument Follow`, `tabNotification Log` (DELETE); `tabCommunication Link` (DELETE); `tabCommunication`, `tabActivity Log` (`reference_*`/`timeline_*` → NULL) | **Asinkron** di oracle (worker `queue` jalan), setelah commit |
| Error 5xx | `tabError Log` lewat `log_error(defer_insert=True)`: masuk antrean Redis, baru ke DB oleh job `deferred_insert.save_to_db` (scheduler, mati di oracle). Karat: S-HTTP-12 (M5) | Tidak sampai DB selama scheduler mati [S] |
| `bench migrate` (bolak-balik) | `tabWorkspace*`, `tabHas Role`, `tabNavbar Item`, `tabTag`, `tabTag Link`, `tabSingles`, `tabInstalled Application` (`touched_tables.json`) | Bukan bagian suite |

Konfigurasi yang membuat efek samping lain mati di snapshot [O, DB pristine]:

- Notification 2 baris, keduanya `enabled=0` (Error Log, Integration Request).
- Kosong: Webhook, Server Script, Assignment Rule, Milestone Tracker, Workflow, Automation Flow, Flow Trigger,
  User Type non-standar, Document Naming Rule, ToDo, Tag Link, Version, Activity Log, Document Follow.
- Semua user uji dan Administrator `follow_created_documents=0`.
- Terisi: Comment 18 (`Attachment` KT Types 12, `Shared` 6), DocShare 6, File 14.

### 2.3 Isolasi antar skenario: opsi

| Opsi | Cara | Biaya per skenario | Kelebihan | Kekurangan |
| --- | --- | --- | --- | --- |
| A (sekarang) | Pulihkan sekali per suite, skenario urut identik di kedua sisi | 0 | Sederhana | G9: satu kegagalan merambat; counter bersama bergantung urutan |
| B | Pulihkan snapshot penuh per skenario | 40-120 dtk (oracle + Karat) | Paling bersih | 60 skenario = 1-2 jam; tidak realistis untuk CI per push |
| C | **Reset tabel yang berubah** dari DB pristine di server MariaDB yang sama (`DELETE` + `INSERT … SELECT`, sequence `SETVAL`), lalu kosongkan cache kedua sisi | ±0,2 dtk + flush cache [K] | Bersih untuk tabel tulis; deteksi tabel lewat checksum | Butuh DB pristine; harus menunggu job oracle selesai sebelum reset |
| D | **Skenario mengisolasi diri**: nama/judul unik `${uniq}`, kunci seri unik (`E2E-${uniq}-.####`), `db_check` difilter nama yang ditangkap | 0 | Tahan terhadap rambatan, jalan di self-check oracle hidup | Tidak bisa untuk perilaku counter bersama (`KTS-`, `''` untuk `format:KTP-{#####}`, revert seri terakhir, Single) |

**Rekomendasi: D sebagai default dan C untuk skenario yang menyatakan `isolation: reset`.** Contoh skenario C:
seri bawaan, revert seri, KT Single, dan `user_perm` dengan `is_default`. Opsi B tetap dipakai sekali per run CI,
yaitu pemulihan yang sudah ada.

Kenapa C aman [K][OE]:

- DB oracle dan DB Karat ada di satu server MariaDB (`127.0.0.1:3320`). DB pristine bisa jadi sumber `INSERT …
  SELECT` lintas database untuk keduanya.
- `CHECKSUM TABLE` (live, bukan QUICK) bersifat isi-saja. Urutan fisik tidak berpengaruh, terbukti dari dua DB hasil
  impor dan hasil reset yang memberi checksum sama.
- Dua hal yang wajib diurus:
  - **Cache oracle**: `FLUSHALL` `redis-cache` oracle, sama dengan yang sudah dilakukan `restore_oracle`. Ini juga
    membatalkan `ClientCache` L1 worker yang memakai `CLIENT TRACKING`.
  - **Cache Karat**: `flush_karat_redis <db>` plus `PUBLISH <db>|karat:invalidate {"kind":"All"}` ke Redis Karat
    (`cache.rs` 379-434). Restart Karat tidak perlu.

  Pada pilot, `get_single_value` dan `getdoc` KT Single di oracle efemeral langsung membaca nilai pristine setelah
  reset tabel tanpa flush. Karat juga demikian untuk `get_single_value`. Flush tetap wajib karena jalur lain
  meng-cache: `document_cache`, `bootinfo`, dan Single L1 Karat.
- Sebelum reset, job oracle harus selesai. Tunggu `LLEN rq:queue:{default,short,long}` = 0 dan `ZCARD rq:wip:*` = 0 di
  `redis-queue` oracle (hanya baca), dengan batas waktu.

### 2.4 Pembanding isi DB otomatis (acceptance "selisih isi database kosong")

Definisi yang diusulkan untuk butir acceptance pertama M3. Setiap skenario `write/` lulus bila keempat syarat ini
terpenuhi:

1. Setiap `expect_same` lulus.
2. Setiap `db_check` eksplisit lulus.
3. **dbdiff skenario**:
   - Ambil checksum semua tabel kedua DB sebelum langkah pertama (setelah login setup).
   - Ambil lagi setelah teardown logout dan `settle`.
   - Himpunan tabel yang berubah harus sama di kedua sisi.
   - Isi setiap tabel yang berubah harus sama setelah normalisasi, kecuali kolom yang terdaftar di
     `scenarios/write/dbdiff.yaml`. Setiap pengecualian wajib merujuk DEV-n atau keputusan.
4. Setelah suite: **dbdiff penuh**. Semua tabel yang checksum-nya berbeda antar kedua DB di-dump, dinormalisasi, dan
   dibandingkan. Hasilnya harus kosong.

Tabel yang tidak disentuh skenario tidak dilaporkan ulang di skenario berikutnya, karena pembandingnya adalah checksum
per sisi sebelum vs sesudah. Jadi selisih ditunjuk ke skenario yang membuatnya.

Daftar pengecualian/normalisasi awal (dari pilot dan M2):

| Tabel.kolom | Perlakuan | Dasar |
| --- | --- | --- |
| `tabActivity Log.ip_address`, `tabUser.last_ip`, `tabSessions.sessiondata` (`session_ip`) | Masker IP klien per sisi → `<CLIENT_IP>` (dipelajari otomatis setelah login setup: `SELECT last_ip FROM tabUser WHERE name=<user>`) | M2-D17, G3 |
| `tabSessions.sid` | Masker `sha256(sid)` per sisi → `<SID_HASH>`. Harness sudah tahu `sid` setiap sisi | G4 |
| `__Auth.password` | Dekripsi Fernet dengan `encryption_key` bersama (dibaca dari config site Karat), bandingkan plaintext | G5 |
| `tabUser.last_login`, `last_active` | Token `<TSn>` biasa + cek pergeseran | - |
| Sequence | `SELECT next_not_cached_value FROM <seq>` dibandingkan apa adanya | G11 |

### 2.5 Uji 50 insert paralel (FR-DOC-8)

Perilaku upstream sudah dipetakan topik naming [R:naming 2.7]:

- SQL dalam transaksi request: `SELECT current … FOR UPDATE`, lalu `UPDATE … current+1`, atau `INSERT … 1` bila kunci
  belum ada.
- Tanpa retry. 1020/1213 dijawab 500 `QueryDeadlockError`.
- Hasil di oracle:
  - Sesi Administrator ke `KT-SER-2026-`, `KT-.####`, dan kunci baru (50 dan 100 paralel): semua 200, nama unik
    berurutan.
  - Token `user_limited` ke KT Submittable: 14 sukses dan 36×500 (1020). Penyebabnya, jalur token membaca `tabUser`
    sebelum `getseries`.
  - `user_limited` ke KT Series: 50×403 (Custom DocPerm hanya `read`), counter tidak bergerak.

Tambahan dari riset ini [O]: `@@innodb_snapshot_isolation = 1` dan `REPEATABLE-READ` adalah setelan **server**. DB
Karat ada di server yang sama, jadi Karat juga akan terkena 1020 bila melakukan *consistent read* sebelum `FOR
UPDATE` di transaksi yang sama.

Syarat lulus yang diusulkan (gerbang M3):

| Varian | Target | Syarat |
| --- | --- | --- |
| P1: sesi Administrator, `KT-.####` (kunci ada) | oracle dan Karat | 50/50 2xx (oracle juga 50/50); tidak ada nama ganda; nama = `{start+1 … start+50}` tanpa celah; `tabSeries.current` = start + 50; jumlah baris baru = 50 |
| P2: sesi Administrator, kunci baru `E2E-PAR-${run_id}-.####` | oracle dan Karat | Tidak ada nama ganda; nama = `{1 … sukses}`; `current` = sukses. Status 2xx dicatat, tidak digerbang (1213 tidak deterministik, juga mungkin di upstream) |
| P3: token Administrator ke KT Series | oracle dan Karat | Tidak ada nama ganda/celah; error hanya `QueryDeadlockError` 500. Jumlah sukses dicatat, tidak digerbang |

Desain harness ada di bagian 6.1 (subperintah `parallel`).

### 2.6 Uji bolak-balik `bench migrate` (Kontrak 1 SPEC)

Prosedur yang lulus di pilot [OE] (perintah persis di bagian 3.4):

1. DB sumber = DB Karat setelah suite `write/` dan uji paralel. Bisa salinan, bisa langsung DB `karat_difftest`
   karena run CI berikutnya memulihkannya lagi.
2. Dump skema `information_schema` (TABLES: tipe, engine, row format, kolasi, create options, comment; COLUMNS: posisi,
   tipe, nullable, default, charset, kolasi, key, extra, comment; STATISTICS: index, urutan, kolom, unik, sub_part,
   tipe) terurut. Dibandingkan juga dengan skema DB pristine, harus identik karena Karat M3 tidak menjalankan DDL.
3. Redis sementara:
   `docker run -d --rm --name <rt>-redis --network karat-oracle_default redis:7.2`.
4. Direktori `sites/` sementara:
   - `apps.txt` (`frappe`, `karat_fixtures`);
   - `common_site_config.json` (`db_host: db`, `db_port: 3306`, `redis_cache`/`redis_queue`/`redis_socketio` ke
     Redis sementara);
   - `<site>/site_config.json` (`db_name`/`db_user`/`db_password` DB sumber, `db_type: mariadb`, `encryption_key`
     oracle);
   - `<site>/{logs,locks,private/files,public/files}`. **`logs` wajib**: tanpa itu `frappe.logger` gagal
     `FileNotFoundError …/logs/database.log` (pilot pertama gagal di sini).
5. `docker run --rm --network karat-oracle_default -v <sites>:/home/frappe/frappe-bench/sites --entrypoint bash
   karat-oracle:<tag> -lc 'cd /home/frappe/frappe-bench && bench --site <site> migrate'`. Dari source `migrate.py`:
   - `required_services_running` hanya memeriksa `redis_cache`.
   - `kill_idle_connections` hanya membunuh koneksi tidur > 30 detik yang `db` = `db_name` site itu.
   - `filelock("bench_migrate")` ada di `sites/<site>/locks`.
   - `tearDown` meng-enqueue `build_index_for_all_routes` ke `redis_queue` (Redis sementara, tidak dieksekusi siapa
     pun) dan mem-publish `version-update` ke `redis_socketio`.

   Oracle hidup, `sites` volume-nya, worker, dan scheduler-nya tidak disentuh.
6. Dump skema lagi dan bandingkan. Selisih apa pun = FAIL.
7. Cek `frappe.get_doc` lewat `bench --site <site> console`:
   - Skrip memakai path absolut, karena cwd console adalah `sites/`.
   - Untuk setiap DocType yang tabelnya berubah selama suite (checksum vs pristine; child dibaca lewat induknya),
     jalankan `get_doc` untuk setiap nama, lalu `as_dict()`. Version dan Deleted Document juga `json.loads(data)`.
   - Daftar gagal harus kosong. Skrip di-rollback.
8. Bersihkan:
   - Container dibuat dengan `--rm`; hentikan Redis sementara.
   - File yang dibuat container dimiliki uid 1000. Akhiri perintah container dengan `chmod -R a+rwX sites` supaya host
     bisa menghapusnya. Pilot ini tidak melakukannya, lihat Lampiran.

Yang **tidak** dibandingkan: isi data setelah migrate. `migrate` menulis ulang child Workspace, Has Role, Tag, dan
lainnya dengan nama hash baru, jadi isi pasca-migrate tidak deterministik. Sebagai informasi (tidak digerbang),
`touched_tables.json` boleh dibandingkan dengan migrate DB oracle setelah suite yang sama. Pada pilot, himpunannya sama
(16 nama). Urutan list berbeda karena berasal dari `set`. Nama terpotong seperti `tabHas`, `tabInstalled`, `tabNavbar`
adalah quirk regex satu kata `log_touched_tables`.

SPEC "Strategi testing" menyebut uji ini "tiap malam". Karena CI di sini lokal per push (ADR 0001), usulnya jadi
bagian `make ci-full` sejak gerbang `KARAT_MILESTONE=M3`. Biayanya ±1,5 menit: migrate ±35 detik, `get_doc` ±10 detik,
dua dump skema <1 detik, dan salinan DB opsional ±45 detik.

### 2.7 Controller Python

#### 2.7.1 Statistik seluruh frappe [O]

Metode: `ast` atas setiap `frappe/**/doctype/<x>/<x>.json` (`doctype == "DocType"`) dan kelas `<x>.py` bernama
`doctype.replace(" ","").replace("-","")`. Python di host (3.10) tidak bisa mem-parse f-string PEP 701 upstream, jadi
pemindaian dijalankan dengan Python 3.14 di container `backend` tanpa import modul. Method yang isinya hanya
`pass`/docstring tidak dihitung, dan hanya nama hook siklus hidup yang dihitung. Angka `docs/gate1.md` (164 dari
335) memakai metode lain; selisihnya kecil.

| Ukuran | Nilai |
| --- | --- |
| DocType inti frappe | 333 (child 121, single 34, virtual 14) |
| Dengan ≥1 method hook tidak kosong | 162 (child 9, single 20, virtual 12) |
| Tanpa method hook sama sekali | 171: child 112, single 14, virtual 2, **biasa 45** |
| Kelas dasar selain `Document` | `WebsiteGenerator` 5 (Help Article, Web Page, Web Form, Help Category, Studio App), `DeskViews` 2 (Sidebar, Workspace), `CommunicationEmailMixin` 1 (Communication) |
| Per modul (yang ber-hook) | Core 51, Desk 32, Website 20, Flow 13, Integrations 10, Email 9, Automation 6, Printing 6, Custom 5, Studio 4, Contacts 3, Geo 2, Workflow 1 |

Per hook (jumlah DocType dengan method tidak kosong):

| Hook | Jumlah | Hook | Jumlah |
| --- | --- | --- | --- |
| `validate` | 112 | `delete` (override) | 9 |
| `on_update` | 82 | `after_delete` | 8 |
| `on_trash` | 64 | `db_update` (override) | 8 |
| `autoname` | 27 | `before_validate` | 7 |
| `before_insert` | 25 | `get_list`, `get_count` (virtual) | 4, 4 |
| `after_insert` | 20 | `on_change` | 4 (Flow Model, Flow Provider, Flow Trigger, Kanban Board) |
| `before_rename` | 15 | `get_stats` | 3 |
| `before_save` | 13 | `before_naming` | 3 (DocType Settings Map, Sidebar, User) |
| `onload` | 12 | `as_dict` (override) | 2 (Page, Personal Data Download Request) |
| `load_from_db` (virtual) | 12 | `insert` (override) | 2 (Personal Data Download Request, Submission Queue) |
| `after_rename` | 11 | `on_submit`, `on_cancel` | 1, 1 (keduanya DuckDB Sync) |
| `db_insert` (override) | 9 (User, User Session Display, Recorder Suggested Index, 6× System Health Report*) | `before_print` | 1 (Note) |

45 DocType biasa tanpa hook: API Request Log, Access Log, Automation Run, Automation Trigger Queue, Calendar View,
Color, Dashboard Settings, Data Import Log, Deleted Document, Desktop Layout, Discussion Topic, Document Follow, Domain,
Email Flag Queue, Email Rule, Flow Knowledge Chunk, Gender, List View Settings, Milestone, Network Printer Settings,
OAuth Authorization Code, Onboarding Step, Patch Log, Permission Log, Print Heading, Route History, SMS Log, Salutation,
Scheduled Job Log, Scheduler Event, Sidebar Item Group, Slack Webhook URL, Success Action, Tag, Tag Link, Token Cache,
Unhandled Email, View Log, Web Page View, Webhook Request Log, Website Sidebar, Workflow Action, Workflow Action Master,
Workflow State, Workflow Transition Tasks.

Selain kelas, `doc_events` frappe menambah handler untuk `*` dan untuk Event, Contact, DocType, Page, dan DocShare
(`hooks.py` 221-). Semua handler `*` no-op untuk DocType fixture selama konfigurasinya kosong. Contohnya:

- `unlink_deleted_document` keluar bila meta tanpa `enable_upload_first_workflow`.
- `update_doc_index`/`delete_doc_index` keluar bila DocType tidak ada di `doc_configs`.

Pagar Karat ada di `guard.rs:GUARD_SQL` (S-DOC-08) [S][R:lifecycle 0.1].

#### 2.7.2 DocType inti yang tersentuh jalur tulis M3 pada fixture

| DocType | Jalur M3 yang menyentuhnya | Yang dilakukan controller (path:fungsi) | Yang perlu di Karat M3 |
| --- | --- | --- | --- |
| Version | `save_version` (update/submit/cancel/amend), `docinfo.versions`, job hapus | `core/doctype/version/version.py`: hanya `onload` (event) + helper diff. Insert lewat `version.insert(ignore_permissions=True)` menjalani lifecycle penuh dengan `doc_events["*"]` yang no-op [R:lifecycle 2.16] | Sudah ada (`Use::InternalInsert`); perluas diff child/amend/judul Link (topik lifecycle) |
| Deleted Document | `add_to_deleted_document` saat hapus | Tanpa method hook. Hanya `db_insert()` setelah `set_new_name` (hash) [R:lifecycle 2.10 langkah 13, delete 2.8] | `db_insert` + `as_json` indent 1 `sort_keys` `ensure_ascii` |
| Comment | `insert_feed` saat hapus (`comment_type="Deleted"`, `reference_name` NULL, `content` NULL) | `validate` (69-74): `comment_email = session.user` bila kosong; `content = sanitize_html(content, always_sanitize=True, disallowed_tags=…)`. `after_insert` (59-67): `notify_mentions` (no-op tanpa `reference_name`/`content`), `notify_change("add")` (key_map tanpa `Deleted` → keluar). `on_update` (76-88): `update_comment_in_doc` keluar karena `comment_type != "Comment"` | Controller sempit hanya untuk `Deleted`: `comment_email`, sanitasi `None` lolos. Tipe lain tetap D-4 |
| Activity Log | Login/logout harness; job hapus mengosongkan referensi | `before_insert`, `validate` (di-port M2, `karat-doc/src/activity_log.rs`) | Tidak ada tambahan selain `clear_references` SQL di job hapus |
| ToDo, DocShare, View Log, Document Follow, Notification Log, Submission Queue, Email Unsubscribe, Communication, Communication Link | Job `delete_dynamic_links` | **Tidak lewat controller**: `frappe.db.delete` / `UPDATE … SET … = NULL` (`delete_doc.py` 542-594) | SQL langsung di antrean after-commit |
| Tag Link, `__global_search`, `__Auth` | Hapus dokumen | SQL `DELETE` langsung | SQL langsung |
| File | `remove_all` saat hapus (SELECT lampiran); field Attach (`attach_files_to_document`) | `file.py`: 7 hook (autoname, before_insert, after_insert, before_validate, validate, after_rename, on_trash) | M4. Di M3: SELECT lampiran nyata; ada lampiran → D-4. Pagar Attach `guard.rs` sebaiknya dipersempit ke "field Attach **terisi**" supaya KT Types tanpa lampiran bisa disimpan (lihat 5.10) |
| Document Follow | `_follow_document` setelah insert bila `User.follow_created_documents` | Tanpa hook kelas; insert + toast | Semua user fixture 0. Pertahankan pagar: nilai 1 → D-4 sampai M5, atau port kecil (insert + msgprint) |
| User | Hanya `last_login`/`last_ip`/`last_active` lewat `db.set_value` saat login (M2) | 11 hook (paling berat) | Tidak ada di M3 |
| Notification | `run_notifications` di setiap `run_method`; `update_user_metadata(run_notifications=True)` saat login | `evaluate_alert` (847-887): kondisi Python `safe_eval` atau `Filters`, `alert.send` (Email Queue, Notification Log, Slack/SMS) | Tetap pagar (S-DOC-08, S-AUTH-09); lihat 4.3 |

Kesimpulan: **M3 tidak butuh port controller inti yang berarti.** Yang dibutuhkan adalah mesin dispatcher
(`run_method` + registri + `doc_events`) yang mengganti asumsi "controller kosong" di `save.rs`, ditambah tiga
pemakaian internal yang sempit.

### 2.8 Administrator dan user terbatas di harness

- `as:` login di kedua sisi sebelum langkah pertama, lalu logout di akhir. Ini menulis `tabActivity Log` (2 baris),
  `tabUser`, dan `tabSessions` di kedua sisi untuk **setiap** skenario. dbdiff skenario melihat tabel ini setiap kali,
  jadi masker IP/sid di 2.4 wajib, bukan opsional.
- Ganti user per langkah dengan header `Authorization: token` hanya dari sesi Guest (`docs/difftest.md` "Aturan untuk
  penulis skenario"). Uji paralel P3 dan skenario token memakai skenario tanpa `as`.
- Kolom yang membedakan user: `owner`, `modified_by`, `Deleted Document.owner`, `Comment.comment_email`,
  `Activity Log.user`/`full_name`. Kolom ini dibandingkan literal karena nilainya sama di kedua sisi.
- `user_limited` hanya punya `read` di KT Series (Custom DocPerm), jadi uji paralel memakai Administrator.
  `user_website` tidak punya role desk. Skenario 403-nya tidak menulis apa pun, jadi dbdiff skenario hanya berisi baris
  login/logout.

## 3. Contoh nyata

### 3.1 Pilot `db_check` tabel penuh: oracle efemeral vs Karat [OE][K]

Skenario sementara (bukan di repo) = salinan `scenarios/desk/savedocs.yaml` dengan `db_check: [tabKT Simple,
tabVersion, tabSeries, tabActivity Log, tabSessions, tabUser]` di langkah insert dan update. Kedua DB baru dipulihkan
dari snapshot. Oracle efemeral: `bench --site rt.localhost serve --port 8000 --noreload --nothreading` dipetakan ke
`127.0.0.1:18478`. Karat: `127.0.0.1:18477`.

```text
$ target/debug/karat-difftest <scratch>/scen --oracle-url http://127.0.0.1:18478 --oracle-host rt.localhost \
    --oracle-db mysql://root:<ROOT_PW>@127.0.0.1:3320/karat_m3suite_base \
    --karat-url http://127.0.0.1:18477 --karat-sites var/sites-karat_m3suite
== write/proto_dbdiff as Administrator, M1
  FAIL  1. savedocs insert [200/200]
        db[tabActivity Log][0].ip_address: oracle="10.0.2.1" karat="127.0.0.1"
        db[tabSessions][0].sid: oracle="1c02abaf…eb375e" karat="175b2391…85aa061"        (64 hex = sha256(sid))
        db[tabSessions][0].sessiondata: string berbeda mulai karakter 104; panjang oracle=180 karat=181
            oracle: …"session_expiry\":\"170:00:00\",\"session_ip\":\"10.0.2.1\",\"user\":\"Administrator\"…
            karat:  …"session_expiry\":\"170:00:00\",\"session_ip\":\"127.0.0.1\",\"user\":\"Administrator\"…
        db[tabUser][2].last_ip: oracle="10.0.2.1" karat="127.0.0.1"
  PASS  2. getdoc dokumen baru (buka lagi) [200/200]
  FAIL  3. savedocs update qty 3 -> 5 [200/200]      (selisih yang sama, hanya IP dan sid)
  PASS  4. getdoc setelah update memuat Version [200/200]
```

`tabKT Simple`, `tabVersion`, dan `tabSeries` tabel penuh tidak muncul di selisih, jadi ketiganya sama setelah
normalisasi `<Hn>`/`<TSn>`. Contoh baris Version yang ditulis Karat [K]:

```text
e4c589tjj3  cs7d3to13v  {"added":[],"changed":[["qty","3","5"],["status","Open","Closed"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}
```

### 3.2 Checksum: tabel yang berubah [OE][K]

```sql
SELECT GROUP_CONCAT(CONCAT('`',TABLE_NAME,'`')) FROM information_schema.TABLES
 WHERE TABLE_SCHEMA='<db>' AND TABLE_TYPE='BASE TABLE';          -- 303 tabel (+ 2 SEQUENCE)
CHECKSUM TABLE <daftar di atas>;                                  -- 0,16 dtk
```

Dua DB hasil impor snapshot memberi checksum identik untuk semua 303 tabel. Setelah run 3.1 (termasuk logout
teardown), tabel yang berubah dibanding awal:

```text
Karat:           tabUser, tabActivity Log, tabKT Simple, tabVersion
oracle efemeral: tabUser, tabActivity Log, tabKT Simple, tabVersion
```

`tabSessions` kembali seperti awal karena baris sesi dihapus saat logout.

### 3.3 Reset tingkat tabel [K]

```sql
SET FOREIGN_KEY_CHECKS=0; START TRANSACTION;
DELETE FROM karat_m3suite.`tabUser`;         INSERT INTO karat_m3suite.`tabUser`         SELECT * FROM karat_m3suite_pristine.`tabUser`;
DELETE FROM karat_m3suite.`tabActivity Log`; INSERT INTO karat_m3suite.`tabActivity Log` SELECT * FROM karat_m3suite_pristine.`tabActivity Log`;
DELETE FROM karat_m3suite.`tabKT Simple`;    INSERT INTO karat_m3suite.`tabKT Simple`    SELECT * FROM karat_m3suite_pristine.`tabKT Simple`;
DELETE FROM karat_m3suite.`tabVersion`;      INSERT INTO karat_m3suite.`tabVersion`      SELECT * FROM karat_m3suite_pristine.`tabVersion`;
COMMIT;
-- 0,187 dtk; CHECKSUM TABLE seluruh DB kembali identik dengan snapshot
```

Perbandingan biaya pemulihan penuh pada pengukuran yang sama:

- `karat-env.sh` untuk DB baru: 54,9 detik.
- Impor snapshot ke DB kosong: 45,3 detik.

Snapshot berukuran 334 KB gz, 7.263 baris, 15 MB.

### 3.4 Pilot uji bolak-balik [OE]

```text
$ docker run -d --rm --name m3suite-rt-redis --network karat-oracle_default redis:7.2
$ tree rt-sites   (chmod a+rwX)
  apps.txt                      frappe\nkarat_fixtures
  common_site_config.json       {"db_host":"db","db_port":3306,"redis_cache":"redis://m3suite-rt-redis:6379",
                                 "redis_queue":"redis://m3suite-rt-redis:6379","redis_socketio":"redis://m3suite-rt-redis:6379"}
  rt.localhost/site_config.json {"db_name":"karat_m3suite_base","db_password":"<DB_PW>","db_user":"karat_m3suite_base",
                                 "db_type":"mariadb","encryption_key":"<ENC_KEY oracle>"}
  rt.localhost/{logs,locks,private/files,public/files}
$ docker run --rm --name m3suite-rt-migrate --network karat-oracle_default \
    -v $PWD/rt-sites:/home/frappe/frappe-bench/sites --entrypoint bash karat-oracle:v16.63.1 \
    -lc 'cd /home/frappe/frappe-bench && bench --site rt.localhost migrate'
Migrating rt.localhost
Updating DocTypes for frappe … karat_fixtures …
Syncing jobs... Syncing fixtures... Syncing dashboards... Syncing customizations... Syncing languages...
Flushing deferred inserts... Removing orphan doctypes... (Workspaces, Dashboards, Pages, Reports, Notifications,
Sidebars, Docks, List Filters, Kanban Boards, Desktop Icons) Syncing portal menu...
Updating installed applications... Executing `after_migrate` hooks...
Queued rebuilding of search index for rt.localhost
real 0m34,7s   rc=0
```

| DB | Skema sebelum vs sesudah (`schema.sh`, 6.768 baris) | `touched_tables.json` | `get_doc` |
| --- | --- | --- | --- |
| Snapshot murni (`karat_m3suite_base`) | identik | 16 nama: tabTag Link, tabInstalled, tabWorkspace Custom Block, tabSingles, tabWorkspace Shortcut, tabNavbar Item, tabWorkspace Quick List, tabWorkspace Number Card, tabWorkspace Link, tabWorkspace Chart, tabTag, tabInstalled Application, tabHas, tabNavbar, tabWorkspace, tabHas Role | - |
| Ditulis Karat (`karat_m3suite`: login, `savedocs` insert + update KT Simple, Version) | identik (36,7 dtk) | himpunan sama, urutan beda | `{"checked": 172, "bad": []}` |

Skrip cek `get_doc` (jalan di console container yang sama, di-rollback):

```python
import json, frappe
dts = [d.name for d in frappe.get_all("DocType", filters={"module": "Karat Fixtures", "istable": 0, "issingle": 0})]
dts += ["Version", "Deleted Document", "Comment"]
bad, n = [], 0
for dt in sorted(dts):
    for name in frappe.get_all(dt, pluck="name", order_by="creation desc", limit=500):
        try:
            d = frappe.get_doc(dt, name); d.as_dict()
            if dt == "Version": json.loads(d.data)
            n += 1
        except Exception as e:
            bad.append((dt, name, repr(e)))
print(json.dumps({"checked": n, "bad": bad}, default=str)); frappe.db.rollback()
```

### 3.5 Snapshot dan server [O]

```text
SELECT @@innodb_snapshot_isolation, @@transaction_isolation  ->  1  REPEATABLE-READ   (server, berlaku untuk DB Karat)
SELECT TABLE_TYPE, COUNT(*) ... TABLE_SCHEMA=<snapshot>       ->  BASE TABLE 303, SEQUENCE 2 (tanpa AUTO_INCREMENT)
KT Child: parent, name, idx, creation (ORDER BY creation, name)
  KTP-00001 t6c74ckjgm 2 2026-12-01 03:00:01.000001
  KTP-00001 t6c7ijk9kk 1 2026-12-01 03:00:01.000001      <- idx 2 sebelum 1: pemecah seri = hash
  COUNT(*) 25, COUNT(DISTINCT creation) 10;  KT Types Tag 90 / 45
Notification: Error Log (New, enabled 0), Integration Request (Save, enabled 0)
```

## 4. Kebutuhan M3

### 4.1 Wajib nyata (harness, uji, controller)

| # | Isi | Alasan / acceptance |
| --- | --- | --- |
| H1 | Urutan dump stabil (G1): `ORDER BY creation` lalu `parenttype, parentfield, idx` bila kolom ada, lalu `name`. Ditambah urutan stabil di harness yang memakai kunci baris tanpa nilai berbentuk hash sebelum penomoran `<Hn>` | Skenario child pertama (naming, lifecycle) |
| H2 | Masker per sisi: IP klien `<CLIENT_IP>` (dipelajari setelah login), `sha256(sid)` `<SID_HASH>`, `${uniq}` `<UNIQ>` | G3, G4, G8; menghapus pengecualian manual `columns` M2-D17 di skenario baru |
| H3 | Variabel bawaan `uniq`: oracle vs Karat = `run_id` di kedua sisi (literal); self-check = `<run_id>a` / `<run_id>b` (dimasker) | G8 |
| H4 | `volatile: [regex]` tingkat skenario, khusus self-check. Nama seri yang cocok dipetakan ke `<Sn>` per sisi menurut urutan kemunculan; di oracle vs Karat dibandingkan literal | G7 |
| H5 | `db_check` `settle` (ms): ulang dump sampai sama atau batas waktu. Juga tunggu job oracle idle (RQ `redis-queue` hanya baca) sebelum dbdiff dan sebelum reset | G6, delete/lifecycle |
| H6 | dbdiff skenario + dbdiff penuh (2.4) dengan `scenarios/write/dbdiff.yaml` (pengecualian ber-rujukan) | Acceptance butir 1 |
| H7 | Transformasi kolom Fernet → plaintext untuk `__Auth` | G5, validation W12 |
| H8 | `isolation: reset` + DB pristine (2.3 opsi C) + flush cache kedua sisi; self-check skenario ini berjalan **berurutan** (semua langkah sisi A setelah reset, lalu reset, lalu semua langkah sisi B) | Counter bersama, revert seri, Single |
| H9 | Subperintah `parallel` (2.5, P1-P3) terhadap oracle dan Karat | Acceptance butir 3 |
| H10 | `scripts/roundtrip.sh` (2.6) + tahap di `ci.sh` | Acceptance butir 4 |
| H11 | Dispatcher `run_method` + registri controller + manifest controller inti terbangkitkan (6.3) | ADR 0004; mengganti "controller kosong" di `save.rs`; prasyarat lifecycle |
| H12 | Controller internal sempit: Deleted Document (`db_insert`), Comment `Deleted`, Version (sudah), Activity Log (sudah) | Hapus (FR-DOC-1, FR-DOC-11) |
| H13 | Antrean after-commit di `Ctx`. Job `delete_dynamic_links` dijalankan **sinkron setelah commit, sebelum respons dikirim**, dalam transaksi baru. Ini deviasi waktu, bukan isi (catat DEV baru): di oracle job jalan di worker setelah respons | Isi DB akhir sama; harness `settle` untuk sisi oracle |
| H14 | Aturan data uji diperluas di `docs/difftest.md`: semua DocType KT, judul/nama `e2e-${uniq}-…`, kunci seri `E2E-…`; dokumen ber-`name` otomatis dicatat lewat `capture` | Self-check di oracle hidup |

### 4.2 Boleh ditunda

| Isi | Milestone | Alasan |
| --- | --- | --- |
| Membandingkan isi data setelah `bench migrate` | Tidak pernah (informatif saja) | `migrate` menulis ulang child Workspace/Has Role dengan hash baru; Kontrak 1 hanya meminta skema + `get_doc` |
| Property test tulis (insert/update acak) | M7 | Tidak diminta SPEC; suite `write/` + dbdiff sudah menutup acceptance |
| Membandingkan Redis (antrean `insert_queue_for_*`, `global_search_queue`, pub/sub realtime) | M4 (realtime), M5 (job) | Difftest tidak membandingkan Redis; Karat tidak berbagi format (DEV-5) |
| `touched_tables.json` sebagai gerbang bolak-balik | - | Berasal dari `set`, dan regex memotong nama berspasi |
| Uji paralel gerbang 2xx untuk kunci baru dan token (P2, P3) | Tidak digerbang | 1213/1020 tidak deterministik di upstream |
| Port controller inti lain (File, Comment penuh, ToDo, Tag, Notification, ...) | M4-M6 sesuai SPEC "Controller inti yang di-port" | Tidak dibutuhkan acceptance M3 (2.7.2) |

### 4.3 Ke-13 stub bermilestone M3

Kolom "Utuh di M3?" berarti seluruh baris bisa dihapus tanpa memindahkan sisanya. "Tidak" berarti barisnya harus
dipecah: bagian M3 dihapus, sisanya menjadi baris baru ber-milestone sesuai SPEC. Ini penjadwalan ulang yang perlu
persetujuan user (pertanyaan T1).

| Stub | Yang diperlukan untuk menghapus | Topik pemilik | Utuh di M3? | Sisa yang diusulkan |
| --- | --- | --- | --- | --- |
| S-HTTP-11 | `sanitize_html` (ammonia 4.1.4 + allowlist upstream) untuk `form_dict` Guest `allow_guest` non-`xss_safe` | validation (W2) | Ya | - |
| S-HTTP-15 | `clean_html` nh3 untuk pesan `msgprint` | validation (W1) | Ya | - |
| S-HTTP-16 | Rute tulis REST v1 `create_doc`/`update_doc`/`delete_doc` dan v2 POST/PATCH/PUT/DELETE di atas lifecycle | write API (belum ada dokumen saat riset ini), lifecycle, delete | Ya | - |
| S-HTTP-17 | `execute_doc_method`/`run_doc_method` untuk `submit`, `cancel`, `discard` nyata; deskriptor dan atribut non-teks | write API, lifecycle, delete (`run_method_submit_cancel`) | **Tidak** | `rename` → M7 (SPEC M7 "rename dokumen"); `add_comment` → M5 (controller Comment, FR-DESK-7); method whitelisted milik controller inti → M5/M6 bersama controllernya |
| S-AUTH-09 | `update_user_metadata(run_notifications=True)`: `run_notifications` User `before_change`/`on_update` dengan `evaluate_alert` | suite/controller (ADR 0004) | **Tidak** (rekomendasi) | Pertahankan pagar (Notification aktif → D-4). Pindah ke M6 bersama Email Queue/Account (SPEC M6). Alternatif M3 parsial: kondisi `Filters` (`evaluate_filters`, portabel dari mesin filter M2) + kanal System Notification; kondisi Python (`safe_eval`) tetap D-4 (D9/Q1) |
| S-DOC-01 | Dispatcher + registri controller (H11), controller internal sempit (H12), status per DocType dari manifest | suite/controller + lifecycle | **Tidak** | Baris baru (mis. S-DOC-12) "controller DocType inti berstatus belum di-port: D-4 per event": File M4, kelompok SPEC M5, sisanya M6 |
| S-DOC-02 | `validate_higher_perm_levels`, `reset_values_if_no_permlevel_access`, `_restore_masked_fields_from_db`; default `:DocType` dan default user berupa list | validation (W3, W4), permission tulis | Ya | - |
| S-DOC-03 | Semua mode autoname, Document Naming Rule (cache), autoincrement (sequence), UUID, `amended_from` | naming | Ya (naming 4.3) | `before_naming`/`autoname` controller "By script" ikut baris S-DOC-12 |
| S-DOC-04 | Transisi submit/cancel/UAS, `fetch_from`, opsi Data, Password, `set_only_once` child, repr non-ASCII, Version child/amend/judul Link, `follow_created_documents` | lifecycle, validation, naming | **Tidak** | Phone (`phonenumbers`) → M7; Code Python (`compile_command`) → M6/deviasi; `get_datetime` non-ISO (`dateutil`) → M7; Link ke DocType virtual → M6 (validation 4.2) |
| S-DOC-05 | `_sanitize_content` nyata (parent + child) di atas ammonia | validation (W1) | **Tidak** | `_extract_images_from_text_editor` (data URL → File) → M4 (controller File) |
| S-DOC-06 | `format_value` untuk diff Version: Datetime, Time, Duration, Markdown, Table MultiSelect, Currency ber-`options`, pola babel, `getdate` non-ISO, `number_format`, judul Link | lifecycle (FR-DOC-9), validation | **Tidak** (sudah "M3, M7") | `_()` terjemahan → baris M7 bersama S-WWW-03 |
| S-DOC-07 | Child table dari dict dan simpan, `update_single`, dict JSON/Read Only, list/dict kolom, `DuplicateEntryError` | naming (child, nama ganda), validation (W9, W10), lifecycle (Single) | **Tidak** | Field dan child table virtual (`as_dict` tanpa `ignore_virtual`) → M6 (controller virtual) |
| S-DOC-11 | `savedocs` action Submit/Update/Cancel, `doc` bukan objek | lifecycle | Ya | - |

Ringkasan: 6 baris bisa hilang utuh (S-HTTP-11, S-HTTP-15, S-HTTP-16, S-DOC-02, S-DOC-03, S-DOC-11). 7 baris perlu
dipecah (S-HTTP-17, S-AUTH-09, S-DOC-01, S-DOC-04, S-DOC-05, S-DOC-06, S-DOC-07). Tanpa persetujuan pemecahan,
acceptance "13 baris M3 terhapus" tidak bisa dipenuhi tanpa menarik pekerjaan M4-M7 ke M3.

## 5. Jebakan dan kasus tepi

1. **Child berbagi `creation` induk** (G1). Selain urutan dump, `<TSn>` untuk `creation` child sama dengan induknya.
   Ini benar dan harus tetap terlihat. Jangan "memperbaiki" penomoran timestamp per baris.
2. **`idx` tidak dinomori ulang server** [R:lifecycle 0.5]. Urutan `ORDER BY idx` bisa punya `idx` ganda (`frappe.client.
   insert` child), sehingga pemecah seri terakhir tetap perlu kunci tanpa hash (H1).
3. **Job asinkron oracle selesai "biasanya" sebelum SELECT berikutnya**, tetapi tidak dijamin [R:delete 2.10]. `settle`
   tanpa batas waktu menyembunyikan bug Karat yang tidak menghapus. Pakai batas (mis. 5 detik), lalu laporkan selisih.
4. **Reset di oracle hidup menghapus data riset agen lain** dan melanggar aturan "seed jangan diubah" di luar CI.
   Skenario `isolation: reset` di self-check tanpa pemulihan **tidak dijalankan** dan dilaporkan `TIDAK-DIJALANKAN
   (butuh DIFFTEST_RESTORE=all)`, bukan lulus. Tahap CI menjalankannya setelah `restore_oracle`.
5. **`FLUSHALL` oracle memutus sesi** semua klien oracle, termasuk e2e/agen lain. Hanya boleh dalam jendela CI yang
   memang memulihkan oracle (sama dengan `restore_oracle` hari ini).
6. **Masker IP harus per sisi dan dipelajari**, bukan konstanta `10.0.2.1`. Subnet jaringan docker bisa berubah bila
   oracle dibuat ulang.
7. **`innodb_snapshot_isolation=1` berlaku untuk DB Karat** (setelan server). Read apa pun di transaksi Karat sebelum
   `getseries` (guard SQL, permission, defaults) bisa memicu 1020 di bawah konkurensi. Varian P1 menangkapnya karena
   oracle 50/50 [R:naming 6.3].
8. **`kill_idle_connections` migrate** membunuh koneksi tidur > 30 detik ke DB yang sama. Jangan menjalankan bolak-balik
   terhadap DB yang sedang dipakai Karat atau harness. Hentikan Karat dulu, atau pakai salinan DB.
9. **Folder `logs` site sementara wajib ada**, dan file yang ditulis container milik uid 1000. Tanpa `chmod` di dalam
   container, host tidak bisa menghapusnya (Lampiran).
10. **Pagar Attach di `guard.rs` terlalu kasar**. Pagar menolak simpan semua DocType ber-field Attach (KT Types),
    padahal `attach_files_to_document` hanya bertindak untuk field yang **terisi**. Banyak skenario KT Types (Prompt,
    Table MultiSelect, Password, Email, sanitasi) akan D-4 tanpa alasan. Persempit ke "field Attach/Attach Image
    terisi dan berubah".
11. **`log_error(defer_insert=True)`** membuat Error Log oracle tidak ke DB selama scheduler mati. Bila suatu saat
    scheduler oracle dinyalakan, dbdiff akan menemukan `tabError Log` di oracle saja (S-HTTP-12, M5).
12. **Hash tanpa angka di teks JSON** (G10). Gagal sporadis di `tabVersion.data`/`tabDeleted Document.data` mungkin
    berasal dari sini. Mitigasinya: dump tabel induk di langkah yang sama, supaya nama utuh dikenal.
13. **Self-check berselang-seling mengubah semantik revert seri** (sisi A tidak lagi "terakhir" karena sisi B sudah
    insert). Karena itu skenario counter bersama memakai `isolation: reset` + self-check berurutan (H8).
14. **`--nothreading` oracle efemeral** hanya untuk pilot. Uji paralel selalu terhadap oracle hidup (gunicorn + nginx)
    supaya pembandingnya sama dengan pengukuran topik naming.
15. **Controller "tanpa hook" ≠ aman ditulis**. 45 DocType biasa tanpa method hook tetap punya hook permission di
    modul, `doc_events`, autoname JSON (Prompt untuk Tag), dan method whitelisted. Status "Plain" untuk DocType inti
    harus dipromosikan lewat skenario, bukan otomatis dari manifest (6.3).

## 6. Usulan desain

### 6.1 `karat-difftest`

Perubahan skema skenario (`scenario.rs`, divalidasi `--check`):

```yaml
name: write/naming/series_default
milestone: M3
as: Administrator
isolation: reset            # baru: shared (default) | reset
volatile: ['KT-SER-\d{4}-\d{5}', 'KTS-\d{5}(-\d+)?']   # baru: hanya self-check
db_diff: auto               # baru: auto (default untuk write/**) | off (wajib deviation/alasan)
vars: { t: "e2e-${uniq}-ser" }  # baru: ${uniq}
steps:
  - name: …
    db_check:
      - { table: tabSeries, where: "name = 'KT-SER-2026-'" }
      - { table: tabVersion, where: "docname = '${n}'", settle: 5000 }    # baru: settle ms
      - { table: __Auth, where: "doctype='KT Types' and name='${n}'", decrypt: [password] }  # baru
```

Modul:

| Modul | Isi |
| --- | --- |
| `db.rs` | `dump_table` dengan urutan H1; `checksum_all(conn) -> BTreeMap<String, Option<u64>>` (satu `CHECKSUM TABLE` untuk semua BASE TABLE + `next_not_cached_value` sequence); `reset_tables(conn, target_db, pristine_db, &[table])` (DELETE + INSERT SELECT dalam satu transaksi, `SETVAL` sequence); `ensure_pristine(db, snapshot_sha)` (komentar DB `COMMENT 'snapshot:<sha256>'`, dipulihkan bila beda) |
| `normalize.rs` | Masker `<CLIENT_IP>`, `<SID_HASH>`, `<UNIQ>`; `volatile` → `<Sn>` (self-check saja); transformasi `decrypt` (Fernet dari `karat_auth::crypto`, kunci dari config site) |
| `runner.rs` | Per skenario: (reset bila `isolation: reset`: tunggu job oracle → reset dua DB → `FLUSHALL` oracle + flush/PUBLISH Karat), checksum awal → langkah → logout → `settle` → checksum akhir → dbdiff tabel yang berubah. Self-check `isolation: reset` berurutan (simpan respons dan dump sisi A, bandingkan per langkah) |
| `dbdiff.rs` (baru) | Konfigurasi `scenarios/write/dbdiff.yaml` (tabel → `exclude_columns`/`mask` + `reason`/`deviation`), dbdiff skenario dan dbdiff penuh (`karat-difftest dbdiff --oracle-db … --karat-sites …`) |
| `parallel.rs` (baru) | `karat-difftest parallel --target oracle\|karat --variant p1\|p2\|p3 --n 50`: login sekali (sesi + CSRF bila perlu) atau token; `tokio::sync::Barrier` lalu N request di N koneksi TCP; baca `tabSeries.current` sebelum dan sesudah; periksa duplikat, celah, jumlah baris, kelas error; cetak ringkasan seperti tabel naming 2.7 |
| `oracle_jobs.rs` (baru) | `wait_idle(timeout)`: `docker compose -p karat-oracle exec -T redis-queue redis-cli` `LLEN rq:queue:{default,short,long}` + `ZCARD rq:wip:{…}` (hanya baca), atau env `DIFFTEST_ORACLE_REDIS_QUEUE` bila harness mendapat akses langsung |

Ketergantungan: `sha2` dan Fernet sudah ada di workspace (`karat-auth`). Tambah `karat-auth` (crate workspace) ke
`karat-difftest`, dengan catatan `docs/deps.md` bila dianggap dependency baru crate itu.

### 6.2 Skrip dan CI

- `scripts/harness.sh`:
  - `ensure_pristine_db` (DB `karat_pristine` di MariaDB oracle, dipulihkan bila sha snapshot berubah, ±45 dtk sekali);
  - `oracle_jobs_idle`;
  - `flush_oracle_cache` (memakai `FLUSHALL` `redis-cache` yang sama dengan `restore_oracle`).
- `scripts/roundtrip.sh <db> [--copy]`: langkah 2.6. Nama container/Redis berprefix `karat-rt-<pid>`. `trap` untuk
  `docker rm -f`. Perintah migrate diakhiri `chmod -R a+rwX sites`. Exit 1 bila skema berbeda atau `get_doc` gagal.
  Log di `target/ci/<stamp>/roundtrip.log`.
- `scripts/ci.sh difftest` (gerbang M3):

  ```text
  1. restore_oracle + ensure_pristine_db
  2. self-check (termasuk write/ isolation:reset berurutan)
  3. restore_oracle + restore Karat
  4. oracle vs Karat + dbdiff penuh
  5. parallel P1-P3 oracle dan Karat
  6. stop Karat
  7. roundtrip karat_difftest
  ```

  Perkiraan tambahan waktu: write/ ±60 skenario × (±0,5 dtk dbdiff + langkah) ≈ 5-8 menit per mode; paralel ±10 dtk;
  bolak-balik ±1,5 menit.

### 6.3 Controller: input ADR 0004

**Konteks.**

- D7 mengunci "controller adalah trait Rust, di-compile ke binary, tanpa embed Python di core".
- Gate 1 keputusan 4 meminta strategi sebelum M3.
- S-DOC-01 hari ini menolak seluruh DocType yang tidak `is_plain`.
- Statistik 2.7.1: 162 DocType inti ber-hook, sementara M3 hanya menyentuh 4 (2.7.2).

**Opsi.**

| Opsi | Isi | Penilaian |
| --- | --- | --- |
| A | Port semua controller inti sekaligus di M3 | Ditolak. Ratusan hook, sebagian besar (User, File, DocType, Workspace) tidak dibutuhkan acceptance M3; bertentangan dengan jadwal SPEC "Controller inti yang di-port" |
| B | Jalankan controller Python asli (PyO3/RustPython) | Ditolak. Melanggar D2/D7, acceptance M6 "mesin tanpa Python", dan menyeret Server Script (D9/Q1) |
| C | Anggap controller inti no-op | Ditolak. Selisih diam-diam; melanggar kebijakan fail-closed D-4 |
| D | **Registri controller Rust + port per DocType saat dibutuhkan + fail-closed per event berdasarkan manifest terbangkitkan** | **Rekomendasi** |
| E | Seperti D, tetapi DocType inti tanpa method hook otomatis "Plain" | Ditolak sebagai default (5.15). Boleh sebagai daftar kandidat promosi |

**Rekomendasi (opsi D), rinciannya:**

1. **Trait di `karat-doc`.** `karat-doc` bergantung pada `karat-sdk` (manifest hooks di `guard.rs`), jadi trait tidak
   bisa di `karat-sdk` tanpa siklus [R:lifecycle 6.1]. Kelak `karat-sdk` me-re-export trait ini untuk app (M6).

   ```rust
   // karat-doc/src/controller.rs
   pub enum Event { BeforeInsert, BeforeNaming, Autoname, BeforeValidate, Validate, BeforeSave, BeforeSubmit,
       BeforeCancel, BeforeUpdateAfterSubmit, AfterInsert, OnUpdate, OnSubmit, OnCancel, OnUpdateAfterSubmit,
       OnChange, OnTrash, AfterDelete, BeforeDiscard, OnDiscard, BeforeRename, AfterRename, Onload }
   pub trait DocController: Send + Sync + 'static {
       /// Event yang diimplementasikan (sisanya no-op yang sudah dibuktikan, lihat manifest).
       fn events(&self) -> &'static [Event];
       fn run<'a>(&'a self, ctx: &'a mut Ctx, st: &'a mut DocState, ev: Event)
           -> BoxFuture<'a, FrappeResult<Option<Json>>>;
       /// Override penyimpanan (User/virtual): None = Document dasar.
       fn storage(&self) -> Option<&dyn DocStorage> { None }
       /// Method whitelisted milik controller (run_doc_method), nama -> handler.
       fn methods(&self) -> &'static [(&'static str, DocMethod)] { &[] }
   }
   pub enum Status { Plain, Ported(Arc<dyn DocController>), Internal(&'static [Use]), Unported }
   pub struct ControllerRegistry { by_doctype: HashMap<String, Status> }   // dibangun karat-cli saat start
   ```
2. **Manifest controller inti terbangkitkan.** Isinya `crates/karat-doc/data/core_controllers.v16.63.1.json`: per
   DocType, hook dengan badan tidak kosong, kelas dasar, method whitelisted di kelas, dan fungsi modul
   (`has_permission`, `get_permission_query_conditions`, `on_doctype_update`). Dibangkitkan oleh skrip `ast` (bagian
   2.7.1) yang dijalankan dengan Python container oracle. Uji `karat-doc/tests/core_controllers.rs` membandingkan
   manifest dengan dump terbaru saat naik tag, polanya sama dengan `karat-sdk/tests/hooks_oracle.rs`.
3. **Dispatcher `run_method(ctx, st, ev)`**, urutan upstream `document.py` 1562-1583 dan 1937-1985:
   1. cek shadow key (`shadow.rs`);
   2. registri:
      - `Plain` → lanjut;
      - `Ported(c)` dengan `ev ∈ c.events()` → jalankan;
      - `Internal(uses)` → hanya untuk `Use` yang terdaftar, selain itu D-4;
      - `Unported` → D-4 **hanya bila manifest mencatat hook tidak kosong untuk `ev`**, selain itu lanjut;
   3. `doc_events[doctype][ev]` (handler Rust terdaftar, atau D-4);
   4. `doc_events["*"][ev]` (daftar no-op terbukti + pagar `GUARD_SQL`);
   5. `run_notifications`/`run_webhooks`/server script/automations (pagar S-DOC-08).

   Nilai kembali dikomposisi seperti `add_to_return_value` (dict di-update, non-dict menimpa).
4. **Fail-closed per event untuk `Unported`.** Ini lebih halus dari S-DOC-01 sekarang. Contoh: `getdoc` DocType inti
   yang hanya punya `onload` kosong menjadi nyata. Namun **jalur simpan** DocType inti `Unported` tetap D-4 di M3:
   `guard.rs:check_save` menolak status `Unported` untuk `Use::Save` sampai DocType itu dipromosikan. Tujuannya
   menghindari permukaan tulis yang belum diuji (5.15).
5. **Kriteria "cukup" untuk promosi `Unported` → `Ported`/`Plain`:**
   - setiap hook tidak kosong di manifest untuk DocType itu punya implementasi Rust atau catatan "no-op terbukti"
     dengan `path:baris`;
   - method whitelisted yang dipakai Desk/REST untuk DocType itu di-port, atau tetap D-4 dengan baris stub;
   - ada skenario difftest yang memicu setiap hook yang di-port, dengan dbdiff skenario kosong, untuk Administrator dan
     satu user terbatas bila permission berlaku;
   - urutan hook dicocokkan dengan rekaman oracle (`hook_order.oracle.txt`, lifecycle 6.5);
   - baris `docs/upstream-map.md` diperbarui.
6. **Pesan D-4**: format yang ada (`Karat M1: simpan X (controller Python)`) ditambah nama event, mis. `controller
   Comment.after_insert`. Tetap 501 `NotImplementedError`.
7. **Prioritas.**

   | Milestone | DocType / handler |
   | --- | --- |
   | M3 | Karat Fixtures (`Plain`), kustom non-tree (`Plain`), Version (`Internal: save_version`), Deleted Document (`Internal: db_insert`), Comment (`Internal: feed Deleted`), Activity Log (`Internal: auth`), Document Follow (`Internal: follow`, opsional; selain itu pagar). Handler `*` no-op terbukti. `delete_dynamic_links` sebagai SQL after-commit |
   | M4 | File (+ `attach_files_to_document`, `remove_all`, data URL Text Editor), Page/Workspace sejauh FR-DESK-6 |
   | M5 | Daftar SPEC (User, Role, Has Role, Custom DocPerm, User Permission, DocShare, Custom Field, Property Setter, Customize Form, Comment penuh, ToDo, Tag, Error Log, Scheduled Job Type), ditambah yang diseret FR-DESK-7..9: Notification Log (mention/assign), Tag Link (`add_tag`), View Log, Route History (job `deferred_insert`), Document Follow penuh, List Filter, Kanban Board |
   | M6 | Daftar SPEC (DocType, Module Def, Workflow*, Report, Print Format, Email Queue, Email Account, Patch Log), Notification (`evaluate_alert`; kondisi Python mengikuti Q1), Webhook, Assignment Rule, Milestone Tracker, Auto Repeat, controller virtual |
8. **Akibat ke registri stub**: S-DOC-01 dihapus di M3 dan diganti baris baru "status `Unported`" ber-milestone per
   kelompok (M4/M5/M6). S-AUTH-09 dipindah ke M6 (atau M3 parsial, 4.3). Keduanya perlu persetujuan user.

### 6.4 Matriks skenario `write/`

Isi sekarang:

- `write/` hanya 1 file, `write/insert_simple_mandatory.yaml` (M3, gagal di luar gerbang karena S-HTTP-16).
- Skenario yang sudah menulis ada di `desk/` (17 file, 5 ber-`db_check`: `savedocs*`, `route_history`) dan `auth/`
  (18 file, 8 ber-`db_check` Activity Log).
- `read/` 203 file tanpa `db_check`.

Usulan struktur direktori dan pemilik:

| Direktori | File (sumber usulan) | Pemilik |
| --- | --- | --- |
| `write/lifecycle/` | `submit_cancel`, `amend_delete`, `limited_token`, `docstatus_errors`, `child_version`, `single` (`isolation: reset`), `client_methods`, `version_format`, `permission` (lifecycle 6.6, 9 file) | lifecycle |
| `write/naming/` | `series_explicit`, `series_default` (reset), `series_custom`, `series_rollback`, `series_perm`, `format_shared_counter` (reset), `field_autoname`, `prompt`, `v2_name_set`, `amend`, `delete_revert` (reset) (naming 6.4, 11 file) | naming |
| `write/child/` | `insert_rows`, `update_rows`, `move_row`, `client_insert_child`, `savedocs_rows`, `table_multiselect`, `errors` (naming 6.4, 7 file) | naming |
| `write/validate/` | `mandatory`, `select_link`, `dynamic_link`, `length`, `unique_duplicate`, `docstatus`, `permlevel`, `sanitize`, `coercion`, `defaults` (reset: `user_perm` `is_default`), `password`, `email`, `set_only_once`, `guest_sanitize` (validation 6.4, 14 file) | validation |
| `write/delete/` | `rest_basic`, `link_static`, `link_dynamic`, `child_rows`, `submit_cancel_amend_delete` (reset), `permission`, `items_bulk`, `run_method_submit_cancel` (delete 6.6, 8 file M3; `side_effects` M4) | delete |
| `write/api/` | v1 POST/PUT/DELETE, v2 POST/PATCH/PUT/DELETE, `frappe.client.{insert, insert_many, save, set_value, submit, cancel, delete, bulk_update}` per bentuk argumen; Guest/`user_website` 403 (perkiraan 8-10 file) | write API |
| `write/perm/` | Jalur tulis per user (create/write/submit/cancel/delete/amend × Administrator/`user_limited`/`user_perm`/`user_website`/Guest, `if_owner` KT Owned, User Permission saat simpan) (perkiraan 6-8 file) | permission tulis |
| `write/harness/` | `uniq_names` (Prompt/`field:` di self-check), `reset_isolation` (reset mengembalikan seed + counter), `settle_job` (hapus lalu Version hilang), `dbdiff_negative` (langkah sengaja menulis tabel yang tidak disebut `db_check`; dbdiff wajib menangkapnya di unit test runner, bukan skenario gagal) | suite |
| `write/insert_simple_mandatory.yaml` | Tetap; pindahkan `db_check` ke `where` judul atau biarkan (`isolation: reset`) | suite |

Total ±65-75 file. Ada duplikasi antar topik yang perlu diputuskan satu pemilik:

- amend: lifecycle, naming, delete. Usul: pemilik delete (`submit_cancel_amend_delete`) untuk alur, naming untuk nama.
- docstatus: lifecycle `docstatus_errors` vs validation `docstatus`. Usul: gabung di validation.
- revert seri: naming `delete_revert` vs delete. Usul: naming.

Peta acceptance M3 butir 2 ("jalur error lulus") ke skenario. Setiap jalur diuji lewat REST v1, v2, `frappe.client`,
dan `savedocs`:

| Jalur error | Skenario |
| --- | --- |
| Mandatory | `write/insert_simple_mandatory`, `write/validate/mandatory`, `write/child/errors` |
| Link tidak valid | `write/validate/select_link`, `write/validate/dynamic_link`, `desk/savedocs_errors` |
| Duplikat | `write/validate/unique_duplicate`, `write/naming/field_autoname`, `write/naming/prompt`, `write/naming/amend` |
| Konflik `modified` | `write/lifecycle/submit_cancel`, `write/lifecycle/single`, `desk/savedocs_errors` |
| Transisi `docstatus` ilegal | `write/validate/docstatus`, `write/lifecycle/docstatus_errors` |
| Permission ditolak | `write/perm/*`, `write/delete/permission`, `write/naming/series_perm`, `write/validate/permlevel` |

Peta butir 3 dan 4: `karat-difftest parallel` (P1 gerbang) dan `scripts/roundtrip.sh`. Keduanya bukan file skenario,
tetapi tercatat di ringkasan run dan `target/ci/history.tsv`.

### 6.5 Unit test

- `db.rs`:
  - klausa urutan untuk tabel dengan/tanpa `creation`, `parent*`, `idx`;
  - kunci urut stabil tanpa hash (dua baris berbeda hanya di nama hash tetap berurutan sama di kedua sisi);
  - builder SQL reset (quote, sequence);
  - parser keluaran `CHECKSUM TABLE` (nilai NULL untuk tabel yang hilang).
- `normalize.rs`:
  - masker `<CLIENT_IP>` di string bebas dan di JSON `sessiondata` ber-escape;
  - `<SID_HASH>`;
  - `<UNIQ>`;
  - `volatile` hanya aktif di self-check dan penomoran per sisi;
  - dekripsi Fernet (vektor dari `karat-auth`) dan token rusak → selisih eksplisit, bukan panik.
- `runner.rs` (server palsu seperti uji yang ada):
  - `settle` ulang sampai sama dan batas waktu;
  - dbdiff skenario menangkap tabel yang hanya berubah di satu sisi;
  - self-check berurutan untuk `isolation: reset`;
  - `isolation: reset` di self-check tanpa pemulihan → `TIDAK-DIJALANKAN`, exit code tidak hijau palsu.
- `parallel.rs`: deteksi duplikat, celah, `current` tidak cocok, dan klasifikasi status (logika murni atas daftar hasil).
- `scenario.rs`: validasi `isolation`, `volatile` (regex sah), `settle` > 0, `decrypt` hanya untuk kolom yang ada,
  `db_diff: off` wajib `deviation`.
- `karat-doc` (controller):
  - dispatcher (urutan controller → `doc_events[dt]` → `*`, komposisi nilai kembali, `Unported` + hook tidak kosong →
    D-4, `Unported` + hook kosong → lanjut);
  - `Internal` menolak `Use` lain;
  - manifest dimuat dan cocok dengan registri (setiap `Ported` menyebut event yang memang ada di manifest).
- Uji integrasi DB (`KARAT_TEST_SITES`):
  - `delete_dynamic_links` SQL;
  - Deleted Document `db_insert` + `as_json`;
  - Comment `Deleted` (validate sempit);
  - 20 task paralel `getseries` tanpa duplikat (bersama naming).

## 7. Perkiraan ukuran dan urutan kerja

H = hari kerja ±5,7 jam (konvensi laporan M2). Hanya porsi harness, uji, dan kerangka controller. Port lifecycle,
naming, validasi, dan hapus ada di dokumen topiknya.

| # | Paket | Bergantung | Ukuran |
| --- | --- | --- | --- |
| 1 | ADR 0004 (draft dari 6.3) + keputusan pemecahan stub (4.3) | Keputusan user | 0,1 H |
| 2 | H1 urutan dump + H2/H3 masker per sisi dan `${uniq}` + H4 `volatile` + unit test | - | 0,15 H |
| 3 | H5 `settle` + tunggu job oracle | - | 0,05 H |
| 4 | H6 dbdiff skenario/penuh + `dbdiff.yaml` + H7 Fernet | 2 | 0,2 H |
| 5 | H8 `isolation: reset` + DB pristine + flush cache + self-check berurutan | 4 | 0,15 H |
| 6 | H11 registri + dispatcher + manifest terbangkitkan + uji manifest; H12 Deleted Document/Comment sempit | 1 | 0,25 H |
| 7 | H13 antrean after-commit + `delete_dynamic_links` sinkron (bersama lifecycle/delete) | 6 | 0,05 H |
| 8 | H9 `parallel` P1-P3 + jalankan terhadap oracle | Naming selesai untuk Karat | 0,1 H |
| 9 | H10 `roundtrip.sh` + tahap CI + dokumentasi `docs/difftest.md` | - | 0,15 H |
| 10 | Skenario `write/harness/*`, koordinasi matriks 6.4, self-check `--repeat 2` seluruh `write/` | Semua topik | 0,15 H |
| | **Total** | | **±1,35 H** |

Urutan yang disarankan:

1. Paket 1, lalu 2-5. Harness harus siap sebelum topik lain menulis skenario `write/`, karena aturan "skenario dulu,
   gagal terhadap Karat, lulus terhadap oracle" butuh self-check yang benar untuk tulis.
2. Paket 6-7 paralel dengan awal lifecycle.
3. Paket 9 bisa dikerjakan kapan saja, karena DB M2 sudah lolos pilot.
4. Paket 8 setelah naming.
5. Paket 10 terakhir.

## 8. Pertanyaan terbuka

- **T1.** Setujui pemecahan 7 baris stub M3 (4.3) menjadi bagian M3 + baris baru ber-milestone M4/M5/M6/M7? Tanpa
  ini, acceptance "13 baris M3 terhapus" memaksa port File, Comment penuh, Notification, rename, dan virtual ke M3.
  Terkait Q-V1 di validation.md.
- **T2.** S-AUTH-09: pindah ke M6 (rekomendasi), atau port parsial Notification `Filters` + System Notification di M3?
- **T3.** Job after-commit dijalankan sinkron sebelum respons (deviasi waktu, H13), atau langsung dengan antrean job
  M5 lebih awal?
- **T4.** Uji bolak-balik di `make ci-full` setiap push (±1,5 menit), atau hanya di penutupan milestone? SPEC menyebut
  "tiap malam", tetapi tidak ada CI malam (ADR 0001).
- **T5.** Fixture v3 (delete.md 4.4: `allow_on_submit`, DocType submittable kedua, field `disabled`) menambah cakupan
  suite. Perlu rebuild oracle dan snapshot baru.

## Lampiran: artefak dan sisa

- Skrip di `/tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/m3-suite/`:
  - `ctrl_stats.py` dan hasilnya `stats.json` (statistik 2.7.1);
  - `schema.sh` (dump skema `information_schema`);
  - `k.sh` (curl ber-jar);
  - `scen/write/proto_dbdiff.yaml` (pilot 3.1);
  - `migrate_base.log`, `migrate_k.log`, `schema_*.txt`, `cks*.txt`.
- DB pribadi `karat_m3suite`, `karat_m3suite_base`, `karat_m3suite_pristine` beserta user dan `var/sites-*`-nya sudah
  dihapus. Kunci `karat_m3suite*|*` di Redis Karat sudah dikosongkan. Proses Karat `:18477` sudah dihentikan.
- **Sisa yang belum bisa dibersihkan** (izin `docker stop`/`docker run -u root` ditolak di sesi ini):
  - container `m3suite-eph-oracle` (`127.0.0.1:18478`, `bench serve` terhadap DB yang sudah di-drop);
  - container `m3suite-rt-redis` (Redis sementara di jaringan `karat-oracle_default`).

  Keduanya `--rm`. Bersihkan dengan `docker stop m3suite-eph-oracle m3suite-rt-redis`. Direktori
  `scratchpad/m3-suite/rt-sites/` sebagian dimiliki uid 1000 (ditulis container). Hapus dengan `docker run --rm -v
  <dir>:/w --entrypoint bash karat-oracle:v16.63.1 -c 'chmod -R a+rwX /w'` lalu `rm -rf`. Tidak ada yang menyentuh
  oracle hidup.
