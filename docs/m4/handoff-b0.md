# M4 B0: pengukuran dasar NFR-2 dan putusan B7–B10/B5

Tahap B0 pra-gelombang (M4-D15; [plan.md](plan.md) bagian 3.2 "Pra-gelombang", [bench.md](bench.md) bagian 5 dan
7.1). Diukur 11 Desember 2026 pukul 14.49–15.17 WIB, satu agen, tanpa agen lain. Angka di sini adalah **dasar**
sebelum gelombang 1, bukan hasil resmi NFR-2. Hasil resmi tetap tugas S17/G3/S18 dengan `scripts/bench.sh`.

- Stempel: `20261211T074915Z`. Data mentah ada di `target/bench/b0-20261211T074915Z/` (gitignored), ringkasan TSV di
  [docs/bench/b0-20261211T074915Z.tsv](../bench/b0-20261211T074915Z.tsv).
- git `fd85af89b3241e3dc98674e371a6400c61d34a5a` (HEAD bootstrap).
- Binary `/mnt/01DBBA1D2B3C1F60/karat-release/release/karat`, sha256
  `41b20ce07862312986cc2c854e45ef10acbdbbc4b204f63c3880df28e90f00fe`. Dibangun dengan
  `CARGO_TARGET_DIR=/mnt/01DBBA1D2B3C1F60/karat-release cargo build --release --locked -p karat-cli`: profile
  release bawaan (opt-level 3, tanpa LTO), rustc 1.100.1, 2 menit 24 detik dinding, RSS cargo maks 1,07 GB. Target
  dir 643 MB di `/mnt` dan disimpan untuk S17. Disk root tidak bertambah (`df -h /` tetap 12 GB tersisa).
- `oha` 1.17.0 di `target/tools/oha`, sha256 `85c6eb98066b8c8bd513b2dd96fafd8f9863249ea653606bae1ca2e3a75c43d2`,
  cocok dengan bench.md B2. Sumbernya rilis resmi `https://github.com/hatoo/oha/releases/download/v1.17.0/oha-linux-amd64`.
  Tidak dicatat di `docs/deps.md` (M4-D12, C12: aturan deps hanya untuk crate Cargo). Versi dan sha256 masuk
  `docs/bench.md` oleh S17.

## 1. Putusan

| Butir | Putusan | Angka penentu |
| --- | --- | --- |
| **B8** peta Permission Type per proses | **Perlu** | T1 c=8 hanya 3,68× pada topologi (a) dan **2,73×** pada topologi CI (b). Pada c=1 hanya 1,21× (b: 1,02×). Karat menjalankan 6 round trip DB per list (BEGIN, 4 SELECT, ROLLBACK), oracle 1 SELECT. CPU mariadbd per request Karat 0,60 ms, oracle 0,44 ms (c=8) |
| **B9** peta Server Script `permission_query` | **Perlu** | Sama dengan B8. Menghapus satu SELECT per list |
| **B7** cache info User (Redis) | **Perlu**, prioritas sesudah B8/B9 | Sama dengan B8. Menghapus satu SELECT per request list dan getdoc. Ada invalidasi `clear_document_cache` (C17, S-DOC-09), jadi risikonya lebih besar |
| **B10** `--max-inflight` | **Tidak perlu untuk NFR-2** | Pada c=32 Karat 2.970 rps, p99 15,3 ms, nol error, nol 5xx. Tetap opsional, bawaan mati, diputuskan user (K19) |
| **B5** batas L1 meta | **Perlu diputuskan** (pemicu bench.md B5 terpenuhi), prioritas sesudah B11 | M4 = **243,7 MB** > 150 MB di build release. Tetapi memori idle versi M4-D15 sudah **141,7 MB** tanpa semua meta, dan penyebabnya jalur list (B11), bukan meta. Bila B5 dikerjakan, pakai opsi "bundle form meta sebagai byte JSON". Batas 1024 kunci tidak pernah tercapai (229 DocType), dan TTL 600 s baru menolong setelah 10 menit. *Koreksi review G3 D-1: premis ini salah, karena kunci L1 form adalah nama yang diminta (varian huruf/spasi akhir tak terhingga); G3-fix mengubah kuncinya menjadi `meta.name` kanonik* |
| **B11 (usulan baru, perlu keputusan ORCH)** amplifikasi CPU dan memori jalur list baris besar | **Perlu** (risiko NFR-2 terbesar) | T3 `DocField fields=["*"] limit=500` (745.707 byte) hanya **0,98×** oracle. CPU Karat **46,7 ms/request**, gunicorn 16,8 ms. Satu respons 745 KB di c=1 menahan ±43 MB RSS sesudahnya, di c=8 ±115 MB. Tanpa B11, throughput `GET /api/resource` payload besar gagal 3×, dan memori idle tinggal 8 MB di bawah 150 MB |

Butir NFR-2 lain:

- **p99 `getdoc` c=1 (T7) lulus.** Karat 16,60 ms, oracle 26,88 ms (rasio 0,62). Di ketiga pasangan Karat < oracle
  (14,00/28,96; 17,59/26,88; 16,60/24,84). Topologi (b) juga lulus: 18,66 ms vs 27,06 ms.
- **Memori idle (definisi M4-D15 tanpa run E2E) lulus tipis.** 141,7 MB < 150 MB. Titik M3 (sesudah E2E
  `user_limited`) belum diukur, karena E2E Desk butuh browser dan oracle, di luar B0.

Urutan kerja yang disarankan untuk S17: B11, lalu B8 dan B9, lalu B7. Sesudahnya ukur ulang. B5 dikerjakan hanya bila
M3 sesudah E2E > 150 MB atau ORCH meminta kasus terburuk M4 < 150 MB. B11 di luar daftar plan (M4-D15 dan S17 hanya
menyebut B7–B10/B5), jadi ORCH perlu memutuskan apakah B11 masuk lingkup S17 (lihat bagian 6).

## 2. Metode

Kerangka bench.md 7.1 dijalankan manual. Skripnya ada di `target/bench/b0-20261211T074915Z/scripts/`: `b0.py`
(runner), `summary.py`, `mem_exp.sh`, `log_exp.sh`.

- **Titik.** Semuanya `GET`, Administrator sesi cookie (login sekali per sisi, serial):
  - T1 `/api/resource/KT%20Simple` (20 baris, 430 byte), c = 1, 8, 32, masing-masing 10 s;
  - T3 `/api/resource/DocField?fields=["*"]&limit=500` (745.707 byte), c = 8, 10 s;
  - T7 `/api/method/frappe.desk.form.load.getdoc?doctype=KT%20Simple&name=kt-simple-seed-1` (1.019 byte), c = 1
    `-n 2000` (p99 NFR-2) dan c = 8 selama 10 s.
- **Kesetaraan.** Status, ukuran, dan md5 body ketiga titik identik di kedua sisi sebelum mulai (`body-check.txt`).
  `tabKT Simple` 43 baris dan `tabDocField` 3.967 baris di kedua DB. Semua run 100% 200, tanpa error transport. Log
  Karat proses (a) memuat 282.334 request berstatus 200 dan proses (b) 99.595, dengan nol 5xx dan nol `Karat M1:`.
  Eksperimen bagian 4 juga nol 5xx.
- **oha.** `--no-tui --disable-compression --worker-threads 2 -c C` dengan `-w -z 10s` atau `-n 2000`, keep-alive.
  Pemanasan `-c 8 -z 2s` dilakukan tepat sebelum setiap run (bench.md 6 butir 9).
- **Urutan.** Tiga putaran; tiap putaran semua titik, O lalu K, sehingga tiap titik berurutan O/K/O/K/O/K. Angka
  yang dipakai: median rps tiga run dan median p99 tiga run (kolom `p99_ms_median`). TSV juga memuat p99 dari run
  ber-rps median.
- **Penjaga beban.** Sebelum tiap putaran, load 1 menit harus ≤ 2,5. Putaran 1 mulai di 2,04, putaran 2 menunggu
  60 s lalu 2,14, putaran 3 menunggu 90 s lalu 2,31. Di dalam putaran, load naik sampai 5–8 karena run itu sendiri,
  terutama T3 yang membuat 8 thread Karat jenuh CPU. Latar host: Xorg, RustDesk, dan orchestrator node memakai
  ±0,5 core sepanjang pengukuran (ada sesi remote desktop aktif).
- **CPU per komponen.** Selisih `utime+stime` `/proc/<pid>/stat` per kelompok PID: PID container dari
  `docker top`, `docker-proxy` per port, dan proses Karat. Ditambah busy sistem dari `/proc/stat`.
- **Topologi.** Oracle apa adanya (U7): klien → `docker-proxy` 8020 → nginx → gunicorn 2 worker × 4 thread
  `gthread` `--preload` → MariaDB lewat bridge. Karat release pool 8 (K18, U7) dalam dua varian:
  - **(a) utama**: DB langsung ke IP container `FRAPPE_DB_HOST=10.0.2.2 FRAPPE_DB_PORT=3306`, setara gunicorn → db
    (bench.md 5.4 a). Redis tetap 127.0.0.1:6320 lewat `docker-proxy`, karena aturan tahap hanya mengizinkan alamat
    itu; Karat sedikit dirugikan (±0,14 ms CPU per request di `docker-proxy` 6320).
  - **(b)** DB lewat `docker-proxy` 127.0.0.1:3320, setelan CI dan `scripts/karat-env.sh`.
  - IP container berubah sejak riset (DB kini 10.0.2.2, bukan 10.0.2.3), jadi resolusikan dengan `docker inspect`
    tepat sebelum mengukur.
- **Log Karat** (JSON per request, NFR-4) ditulis ke berkas di `/mnt` (fuseblk/NTFS-3G). Eksperimen 4.2 menunjukkan
  biayanya ±4% throughput T1 c=8, jadi angka Karat di sini sedikit konservatif.
- **Tidak diukur** (di luar B0):
  - T2, T4, T5, T6 (token menulis), T8, T9, T10;
  - c = 64;
  - varian (c) `TOKIO_WORKER_THREADS=2`;
  - memori M3 (sesudah E2E);
  - `SHOW GLOBAL STATUS` per titik.

## 3. Hasil

### 3.1 Throughput dan latensi, topologi (a)

| Titik | c | Oracle rps median (min–maks) | Karat rps median (min–maks) | Rasio K/O | p99 O ms median | p99 K ms median | p99 K/O |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T1 list KT Simple | 1 | 285,2 (281,9–286,6) | 346,1 (315,0–375,7) | 1,21× | 5,47 | 8,48 | 1,55 |
| T1 | 8 | 699,6 (699,1–701,5) | 2.577,3 (2.561,5–2.609,2) | **3,68×** | 21,52 | 5,06 | 0,24 |
| T1 | 32 | 462,9 (454,3–464,9) | 2.970,2 (2.956,3–2.972,6) | 6,42× | 128,18 | 15,27 | 0,12 |
| T3 DocField 500 baris | 8 | 130,0 (128,8–131,1) | 126,9 (126,7–127,4) | **0,98×** | 115,95 | 84,57 | 0,73 |
| T7 getdoc | 1 (n=2000) | 84,2 (81,1–85,9) | 173,6 (155,2–180,2) | 2,06× | 26,88 | **16,60** | **0,62** |
| T7 getdoc | 8 | 271,6 (271,1–273,6) | 1.064,9 (1.056,5–1.065,4) | 3,92× | 53,03 | 11,80 | 0,22 |

Oracle sangat stabil dalam jendela ini: T1 c=8 bernilai 694–702 rps di enam run (a dan b). Catatan C11 (263 rps)
tidak terulang. Oracle pada c=32 lebih lambat daripada c=8 (463 vs 700 rps): CPU nginx naik ke 3,4 ms/request dan
gunicorn ke 8,1 ms/request.

### 3.2 Topologi (b), Karat lewat `docker-proxy` 3320 (setelan CI)

| Titik | c | Oracle rps median | Karat rps median | Rasio K/O | p99 O ms | p99 K ms | p99 K/O |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T1 | 1 | 281,3 | 286,1 | 1,02× | 5,70 | 10,36 | 1,82 |
| T1 | 8 | 697,7 | 1.903,5 | **2,73×** | 21,51 | 6,57 | 0,31 |
| T7 | 1 (n=2000) | 81,9 | 137,0 | 1,67× | 27,06 | 18,66 | 0,69 |

`docker-proxy` 3320 memakan 0,70 ms CPU per request T1 c=8 (1,21 ms di c=1, 1,93 ms per getdoc c=1). Jumlahnya
sebanding dengan jumlah round trip DB, jadi B7–B9 juga mengecilkan biaya ini.

### 3.3 CPU per request per komponen (ms, topologi a)

| Titik | c | Sisi | App (gunicorn/karat) | nginx | mariadbd | Redis | docker-proxy 8020/6320 | Tumpukan | Request per detik-CPU tumpukan |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| T1 | 8 | O | 3,57 | 0,22 | 0,44 | 0,14 | 0,10 | 4,47 | 224 |
| T1 | 8 | K | 1,15 | | 0,60 | 0,08 | 0,14 | 1,97 | 508 |
| T3 | 8 | O | 16,76 | 0,76 | 3,03 | 0,18 | 0,36 | 21,09 | 47 |
| T3 | 8 | K | **46,70** | | 3,39 | 0,23 | 0,38 | 50,69 | **20** |
| T7 | 1 | O | 8,16 | 0,31 | 3,54 | 0,18 | 0,16 | 12,35 | 81 |
| T7 | 1 | K | 2,20 | | 3,85 | 0,08 | 0,14 | 6,27 | 160 |

Tabel lengkap ada di `cpu-components.tsv`. Untuk getdoc, mariadbd memakan lebih banyak CPU daripada Karat sendiri
(15 query Karat vs 10 oracle, bench.md 2.5), sehingga B7/B8 juga menolong T7.

### 3.4 Memori Karat (VmRSS; build release)

| Titik | VmRSS | RssAnon | PSS | Keterangan |
| --- | --- | --- | --- | --- |
| **M1** baru start (+1 ping) | **16,9 MB** | 2,3 MB | 14,7 MB | `mem-M1-karat.txt` |
| M2 sesudah semua titik | 141,7 MB (HWM 165,9) | 121,2 MB | 139,3 MB | `mem-M2-karat.txt` |
| Idle M4-D15 (sesudah pemanasan dan semua titik, diam 60 s) | **141,7 MB** | 121,2 MB | 139,3 MB | `mem-idle60-karat.txt`; tanpa run E2E |
| M4 sesudah `getdoctype` 229 DocType non-child (6,26 MB JSON) | **243,7 MB** | 223,0 MB | 241,3 MB | `mem-M4-karat.txt`; semua 200 |
| Varian (b) sesudah T1 dan T7 saja (tanpa T3) | 36,4 MB | 16,0 MB | | `mem-varb-end.txt` |

Oracle (VmRSS, VmSwap 0): master 96,9 MB, worker 110,8 dan 134,0 MB sebelum titik; 142,1 dan 145,7 MB sesudahnya.

## 4. Eksperimen tambahan (Karat saja, tanpa request ke oracle)

### 4.1 Asal 141,7 MB idle

Setiap baris di bawah adalah proses baru dengan beban sama: T1 c=8 10 s, lalu T3 10 s, lalu T7 c=8 10 s, lalu diam
60 s (`memexp-*.txt`).

| Varian | Sesudah T1 | Sesudah T3 | Diam 60 s |
| --- | --- | --- | --- |
| glibc bawaan, T3 c=8 | 34,0 MB | 149,6 MB | 142,2 MB |
| `MALLOC_ARENA_MAX=2`, T3 c=8 | 33,1 MB | 131,1 MB | 128,7 MB |
| `MALLOC_MMAP_THRESHOLD_=131072 MALLOC_TRIM_THRESHOLD_=131072`, T3 c=8 | 33,8 MB | 139,3 MB | 137,4 MB |
| glibc bawaan, **T3 c=1** | 33,4 MB | 76,4 MB | 77,4 MB |

Kesimpulan:

- RSS yang tertahan naik sebanding dengan jumlah respons T3 yang diproses serentak. Satu respons 745 KB menahan ±43 MB.
- Setelan arena atau ambang mmap glibc hanya memangkas 3–10%.
- Jadi yang membengkak adalah puncak sementara per request (pohon nilai baris, salinan JSON, buffer encode), yang
  ditahan allocator sesudahnya. Ini bukan cache meta.
- Allocator lain (jemalloc atau mimalloc) belum dicoba, karena butuh dependency baru lewat ORCH.

### 4.2 Biaya log ke `/mnt` (fuseblk)

Dua proses jalan bersamaan: A menulis log ke berkas `/mnt`, B ke `/dev/null`. Beban T1 c=8 10 s, berselang-seling
A/B tiga kali (`logexp.txt`).

- A: 2.588, 2.609, 2.601 rps.
- B: 2.700, 2.706, 2.746 rps.

Selisihnya ±4%. Untuk pengukuran resmi, S17 sebaiknya menulis log ke disk biasa atau tmpfs, dan mencatat pilihannya.

## 5. Petunjuk B11 untuk S17 (hipotesis, belum diprofilkan)

`perf` tidak bisa dipakai tanpa sudo (`kernel.perf_event_paranoid = 4`), dan `valgrind`/`heaptrack` tidak terpasang.
Karena itu hotspot di bawah **belum dibuktikan**. Langkah pertama S17 adalah instrumentasi waktu per tahap,
misalnya span `tracing` dengan `duration`. Kandidat dari membaca kode:

- `crates/karat-db/src/decode.rs:decode_row_values`/`decode_row`: tiap sel mengalokasikan `type_info().name()`, dan
  tiap baris mengalokasikan kunci `IndexMap` sebagai `String` (20.000 sel per respons T3).
- `crates/karat-db/src/query/exec.rs:QueryOutput::to_json`: salinan penuh `Value` → `serde_json::Value` dengan clone
  kunci per baris.
- `crates/karat-http/src/response.rs` baris 54: `orjson_dumps(&Json::Object(ctx.response.clone()))` meng-clone dalam
  seluruh pohon respons sebelum encode. `karat-core/src/json.rs:exceeds_depth` membuat `Box<dyn Iterator>` per
  kontainer.
- Jalur `frappe.client.get_list` → `reportview::validate_args` → `frappe_get_list` (`crates/karat-desk/src/client.rs`)
  untuk masking dan allowlist kolom per baris.

Sasaran B11 yang terukur:

- T3 c=8 ≥ 3× oracle, artinya ≥ ±390 rps. Untuk itu CPU Karat perlu ≤ ±10 ms/request: 390 rps × 10 ms ≈ 3,9 core
  dari 8 thread, sisanya untuk mariadbd (±1,3 core) dan generator beban.
- RSS idle sesudah T3 c=8 jauh di bawah 150 MB.
- Body tetap identik (md5) dengan oracle.

## 6. Isu untuk orchestrator

1. **B11 di luar daftar plan.** M4-D15 dan rincian S17 hanya memuat B7–B10/B5. Tanpa B11, acceptance 4 (NFR-2
   throughput `GET /api/resource/<DocType>`) gagal untuk payload besar (T3 0,98×). Perlu keputusan ORCH: masuk lingkup
   S17 (gelombang 3), atau dilaporkan sebagai usulan E-20 (U7). Bukan perubahan D1–D14, jadi tidak ada draft ADR.
2. **Topologi resmi.** Margin T1 bergantung pada topologi: 3,68× dengan DB langsung, 2,73× lewat `docker-proxy`.
   bench.md 5.4 menyebut (a) resmi. Protokol `scripts/bench.sh` (S17) wajib menulis topologinya di setiap angka.
3. **Latensi c=1 list.** p99 T1 c=1 Karat lebih tinggi daripada oracle (8,48 vs 5,47 ms; b: 10,36 ms), padahal p50
   lebih rendah (2,13 vs 3,33 ms). Ini bukan kriteria NFR-2 (p99 NFR-2 hanya untuk getdoc), tetapi gejala round trip
   dan wakeup thread. B7–B9 diharapkan memperbaikinya; S17 perlu mengukurnya ulang.

## 7. Jejak di oracle

- Hanya `GET`, ditambah satu `POST /api/method/login` Administrator untuk sesi cookie. Login itu menulis baris
  `tabSessions` dan satu Activity Log `biiso9tpg1` (14.49.28), seperti setiap login difftest dan E2E. Tidak dihapus,
  karena menghapus menambah tulisan (Deleted Document). Jejak ini dipulihkan `restore_oracle` di jendela G1.
- Counter tidak berubah (dicek sesudah pengukuran): `tabSeries` `'' 12`, `KT- 2`, `KT-SER-2026- 3`, `KTS- 7`; DNR
  `kt-rule-naming` 0.
- Oracle tidak di-restart dan konfigurasinya tidak diubah.

## 8. Pembersihan

- Semua proses Karat release (18317, 18417) sudah dimatikan.
- `DROP DATABASE karat_m4s17` dan `DROP USER 'karat_m4s17'@'%'` (`karat_m4s17_pristine` tidak pernah dibuat).
  `SHOW DATABASES LIKE 'karat%'` kini hanya `karat_citest`, `karat_dev`, `karat_difftest`, `karat_pristine`.
- `var/sites-karat_m4s17` dihapus. `flush_karat_redis karat_m4s17` menghapus 7 kunci, dan `karat_m4*` kini 0 kunci.
- Log mentah Karat di `/mnt` dihapus setelah salinan gzip-nya disimpan di `target/bench/b0-20261211T074915Z/`.
  Berkas cookie dan sid di scratch juga dihapus. Data mentah tidak memuat sid (sudah dicek).
- Yang disimpan: `/mnt/01DBBA1D2B3C1F60/karat-release` (target release, 643 MB, untuk S17), `target/tools/oha`, dan
  `target/bench/b0-20261211T074915Z/` (6,5 MB).

## Registri

Tidak ada perubahan baris `docs/stubs.md` maupun `docs/deviations.md`. B0 tidak mengubah kode. Bila B7 dikerjakan,
klausa `clear_document_cache` User di S-DOC-09 menjadi nyata (C17, bench.md 5.3). Itu milik S17.

## Upstream map

Tidak ada baris baru: B0 tidak mem-port fungsi upstream. Acuan perilaku titik ukur tetap seperti di bench.md bagian
1: `frappe/api/v1.py:document_list`, `frappe/client.py:get_list`, `frappe/desk/form/load.py:getdoc`,
`frappe/app.py:application`.
