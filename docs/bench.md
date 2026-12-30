# Bench NFR-2

Status: **final penutupan M4** (S18b, 13 Desember 2026). Bagian 5 berisi hasil dasar B0, bagian 6 angka indikatif
S17, bagian 7 pengukuran ulang G3 di slot sepi, bagian 9 pengukuran resmi S18b di slot tanpa agen lain, dan bagian 10
putusan NFR-2 untuk Gate 2 (laporan `docs/m4/report.md` bagian 5).

Acuan: SPEC.md:461 (NFR-2: throughput `GET /api/resource/<DocType>` ≥ 3× oracle, p99 `getdoc` < oracle, memori idle
< 150 MB), SPEC.md:549 (Gate 2), SPEC.md:592 (benchmark per milestone). Keputusan: M4-D15, K-G1-1, K-G2-11
([docs/m4/decisions.md](m4/decisions.md)). Riset dan titik ukur: [docs/m4/bench.md](m4/bench.md) bagian 5.4 dan 7.1.
Dasar: [docs/m4/handoff-b0.md](m4/handoff-b0.md). Pekerjaan jalur panas: [docs/m4/handoff-s17.md](m4/handoff-s17.md).

## 1. Lingkungan

| Butir | Nilai |
| --- | --- |
| Host | Intel Xeon E3-1241 v3 @ 3,50 GHz, 4 core/8 thread, RAM 15 GiB, kernel 6.8.0-149-generic |
| Oracle | Image v4 (fixture-hash `32b8cad38f699454`), Frappe v16.63.1, nginx → gunicorn 2 worker × 4 thread `gthread` `--preload` → MariaDB (container), Redis container; apa adanya (U7, K18) |
| Karat | `karat serve` build release (`cargo build --release --locked -p karat-cli`, profil release bawaan: opt-level 3, tanpa LTO), pool DB 8 (= gunicorn 2 × 4, K18), DB pribadi dari snapshot v4, Redis Karat 127.0.0.1:6320 |
| Target dir release | `/mnt/01DBBA1D2B3C1F60/karat-release` (M4-D15: tidak ada `target/release` di disk root) |
| Generator beban | `oha` 1.17.0 `target/tools/oha`, sha256 `85c6eb98066b8c8bd513b2dd96fafd8f9863249ea653606bae1ca2e3a75c43d2`, rilis `https://github.com/hatoo/oha/releases/download/v1.17.0/oha-linux-amd64` (alat, bukan crate; tidak masuk `docs/deps.md`, M4-D12) |
| Topologi (a), resmi | Karat ke MariaDB langsung lewat IP container (setara gunicorn → db, bench.md 5.4 a); Redis tetap lewat `docker-proxy` 6320 |
| Topologi (b) | Karat ke MariaDB lewat `docker-proxy` 127.0.0.1:3320 (setelan CI dan `scripts/karat-env.sh`) |

Setiap ringkasan mencatat stempel, git rev, sha256 binary, topologi, ukuran pool, dan load host.

## 2. Titik ukur

| ID | Request | Auth | c | Fungsi |
| --- | --- | --- | --- | --- |
| T1 | `GET /api/resource/KT%20Simple` | Administrator sesi | 1, 8, 32 | Titik utama NFR-2 |
| T2 | `?fields=["*"]&limit=20` (filter seed `kt-`) | Administrator sesi | 8 | Lebar kolom |
| T3 | `DocField?fields=["*"]&limit=500` (745.707 byte) | Administrator sesi | 8 | Payload besar |
| T4 | T1 | `user_limited` sesi | 8 | Permission penuh |
| T5 | T1 | `user_perm` sesi | 8 | User Permission |
| T6 | T1 | `user_limited` token | 8 | Token (menulis DB tiap request; tidak dipakai mode `--polite`) |
| T7 | `getdoc` KT Simple `kt-simple-seed-1` | Administrator sesi | 1 (n = 2.000), 8 | p99 NFR-2 |
| T8 | `getdoc` KT Parent `KTP-00005` | Administrator sesi | 1, 8 | getdoc dengan child |
| T9 | `getdoc` KT Simple | `user_limited` sesi | 1, 8 | getdoc user terbatas |
| T10 | `GET /api/method/ping` | Guest | 8 | Lantai overhead kerangka |

Request setiap titik persis seperti yang dikirim `oha` (GET, `Host` dan `Cookie` sesi saja) diperiksa difftest di
`scenarios/read/bench/{points,points_limited,points_perm,payload_big}.yaml` (status, header, body, raw). Skenario ini
harus lulus sebelum mengukur; `payload_big` juga menjaga body identik untuk perubahan jalur panas.

Memori (VmRSS `karat serve`): M1 baru start (+1 ping); M2 sesudah semua titik; idle = M2 lalu diam 60 detik (definisi
M4-D15); M3 sesudah satu run E2E `desk-user-limited` `TARGET=karat` (opsional `--mem-m3`); M4 sesudah `getdoctype`
semua DocType non-child (kasus terburuk, dilaporkan, opsional `--mem-m4`). Oracle: VmRSS, VmHWM, RssAnon, VmSwap per
proses gunicorn.

## 3. Protokol (`scripts/bench.sh`)

1. Prasyarat: `oha` terpatok sha256, binary release dari `/mnt` (`BENCH_BUILD=1` membangun dulu dari working tree),
   oracle jalan, DB Karat pribadi dari snapshot (`scripts/karat-env.sh` tanpa `FORCE`), prefix Redis DB itu
   dikosongkan, kunci bersama oracle (`oracle_lock_shared`, M4-D21 a).
2. Penjaga sopan: sebelum setiap putaran load 1 menit ≤ `BENCH_LOAD_MAX` (2,5). Bila tidak turun dalam
   `BENCH_LOAD_WAIT_MAX` detik (900), batal dengan exit 3. Penjaga tidak dimatikan untuk angka resmi.
3. Login serial semua user yang dibutuhkan; logout dan cookie dihapus di akhir.
4. Kesetaraan: setiap titik di-GET sekali di kedua sisi; status dan md5 body harus sama (`body-check.tsv`). Titik yang
   beda dilewati dan dilaporkan.
5. Urutan per titik O/K/O/K/O/K (`--rounds`, bawaan 3): tiap putaran semua titik, oracle lalu Karat. Pemanasan c = 8
   selama 2 detik tepat sebelum setiap run. `oha --no-tui --disable-compression --worker-threads 2`, keep-alive.
6. Akuntansi CPU per request dari `/proc` per kelompok PID (gunicorn, nginx, mariadbd, redis, docker-proxy, karat).
   Angka yang dipakai: median rps tiga run, median p99 tiga run, CPU app dan tumpukan per request.
7. Data mentah (`oha` JSON, sampel `/proc`, log Karat, env) di `target/bench/<stamp>/` (gitignored); ringkasan TSV di
   `docs/bench/<stamp>.tsv`; ringkasan Markdown di `target/bench/<stamp>/summary.md`.

Selama gelombang paralel, `--polite` membatasi c ≤ 8 dan durasi ≤ 20 detik, serta melewati T6 (menulis DB oracle).
Angka mode itu indikatif.

## 4. Cara menjalankan

```sh
make bench ARGS="--dry-run"                          # prasyarat dan selftest ringkasan, tanpa server
BENCH_BUILD=1 make bench                             # titik inti (T1 c=1,8,32; T3 c=8; T7 c=1 n=2000 dan c=8), topologi a
BENCH_BUILD=1 make bench ARGS="--points all --mem-m4" # semua titik dan memori M4
make bench ARGS="--topology b --points T1,T7"        # setelan CI (docker-proxy 3320)
make bench ARGS="--polite --rounds 1 --duration 5s"  # indikatif saat agen lain bekerja
```

Variabel lain (`BENCH_DB`, `BENCH_PORT`, `BENCH_POOL`, `BENCH_ROUNDS`, `BENCH_BIN`, ...) ada di kepala
`scripts/bench.sh`. Exit: 0 selesai, 2 prasyarat salah, 3 dibatalkan penjaga beban, 4 kesetaraan body gagal di semua
titik. Pembersihan DB pribadi (`DROP DATABASE`, `rm -rf var/sites-<db>`, `flush_karat_redis <db>`) tetap tugas
pemanggil, kecuali `BENCH_KEEP_DB` diatur.

## 5. Hasil dasar B0 (11 Desember 2026, sebelum gelombang 1)

Stempel `20261211T074915Z`, git `fd85af8`, ringkasan [bench/b0-20261211T074915Z.tsv](bench/b0-20261211T074915Z.tsv),
rincian [m4/handoff-b0.md](m4/handoff-b0.md). Satu agen, tanpa agen lain, topologi (a), pool 8.

| Titik | c | Oracle rps | Karat rps | K/O | p99 O ms | p99 K ms |
| --- | --- | --- | --- | --- | --- | --- |
| T1 | 1 | 285,2 | 346,1 | 1,21× | 5,47 | 8,48 |
| T1 | 8 | 699,6 | 2.577,3 | 3,68× | 21,52 | 5,06 |
| T1 | 32 | 462,9 | 2.970,2 | 6,42× | 128,18 | 15,27 |
| T3 | 8 | 130,0 | 126,9 | **0,98×** | 115,95 | 84,57 |
| T7 | 1 (n = 2.000) | 84,2 | 173,6 | 2,06× | 26,88 | **16,60** |
| T7 | 8 | 271,6 | 1.064,9 | 3,92× | 53,03 | 11,80 |

Memori Karat: M1 16,9 MB; idle (tanpa E2E) 141,7 MB; M4 243,7 MB. CPU Karat T3 46,7 ms/request (gunicorn 16,8 ms).
Topologi (b): T1 c=8 2,73×, T7 c=1 p99 18,66 ms vs 27,06 ms.

## 6. Perubahan jalur panas S17 dan angka indikatif (gelombang 3)

Urutan K-G1-1 dengan batas K-G2-11: B11, B8 + B9, B7, B5; B10 (`--max-inflight`) tidak dikerjakan. Angka di bawah
diukur selagi lima agen lain membangun dan menguji (load 1 menit host 2–14), jadi hanya indikatif. Indikator utamanya
CPU Karat per request dari `/proc` (A/B binary lama dan baru berselang-seling, Karat saja kecuali disebut lain).

| Butir | Commit | Perubahan | Efek terukur (indikatif) |
| --- | --- | --- | --- |
| B11 | `8e20f49` | Jalur list baris besar tanpa salinan per sel: encode respons tanpa clone pohon, `QueryOutput::into_json`, `Table::into_dicts` dengan hash kolom sekali per query, encoder orjson tanpa alokasi sementara | T3 c=1 CPU 29–31 → 17–20 ms/request; RSS sesudah 700 request T3 146–152 → 99–104 MB. Body identik (`read/bench/payload_big`) |
| B8 + B9 | `8a967f8` | Peta Permission Type dan peta Server Script `permission_query` di L1 per proses ber-epoch | Query per request T1: 4 → 2; getdoc −1 |
| B7 | `c805bcb` | Cache info User di Redis Karat (`get_user_info_cached`, TTL 3600 s) | Dengan titik panggil `Session.resume` diganti (belum di HEAD, handoff-s17): query T1 2 → 1, T7 14 → 13; CPU Karat T1 c=8 0,95–1,00 → 0,82–0,83 ms/request, T7 c=1 1,77 → 1,56 ms/request |
| B5 | `30cb8d1` | L1 form meta tanpa pohon DocMeta kedua | M4 (getdoctype 246 DocType non-child): 172–177 → 107–116 MB; CPU getdoctype hit 1,3 → 1,4 ms/request; total byte identik. Koreksi review G3 D-1: L1 form semula berkunci nama yang diminta, jadi varian huruf/spasi akhir nama DocType menumpuk ±220 KB per varian tanpa batas (premis "batas 1024 kunci tidak tercapai" gugur); G3-fix memakai kunci kanonik `meta.name` (600+600 varian `Notification Settings`: RSS 42,9 → 47,5 → 47,7 MB, datar) |

Profil T3 sesudah B11 (pengambil sampel gdb, `perf` tidak tersedia; 104 sampel sibuk, c = 1): tidak ada satu fungsi
yang bisa diperbaiki dengan ≥ 15% CPU. Biaya tersebar di tiga lintasan pohon per sel: dekode sqlx dan baris
`IndexMap` (±35%), konversi ke `serde_json` dengan hash SipHash per key (±15%), encode JSON (±10%), sisanya alokator.
B11 dihentikan sesuai K-G2-11 (lihat handoff-s17).

Run `scripts/bench.sh --polite --rounds 1 --duration 5s` (stempel `s17test-20261212T085959Z`, git `581699b`, sesudah
B11, B8, dan B9, sebelum B7 dan B5; topologi a; load 2,5–3,9):

| Titik | c | Oracle rps | Karat rps | K/O | p99 O ms | p99 K ms | CPU app O/K ms per request |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T1 | 1 | 274,1 | 642,6 | 2,34× | 5,88 | 3,85 | 3,03 / 1,08 |
| T1 | 8 | 679,8 | 3.539,8 | 5,21× | 20,72 | 3,84 | 3,67 / 0,91 |
| T3 | 8 | 125,2 | 206,0 | **1,65×** | 123,55 | 53,87 | 17,31 / 26,96 |
| T7 | 1 (n = 2.000) | 79,0 | 180,6 | 2,29× | 27,17 | **14,42** | 8,65 / 2,02 |
| T7 | 8 | 250,3 | 1.080,1 | 4,32× | 57,48 | 12,85 | 9,05 / 1,63 |

Memori Karat di run itu: M1 18,7 MB, M2 99,6 MB (idle tidak diukur, mode sopan). Body semua titik identik (md5).

Run kedua sesudah B7 dan B5 (stempel `s17-20261212T100121Z`, ringkasan
[bench/s17-20261212T100121Z.tsv](bench/s17-20261212T100121Z.tsv); git `3174540` ditambah titik panggil B7 di
`login.rs` yang belum di HEAD; `--polite --rounds 1 --duration 5s --mem-m4`; topologi a; load 2,2–3,9):

| Titik | c | Oracle rps | Karat rps | K/O | p99 O ms | p99 K ms | CPU app O/K ms per request |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T1 | 1 | 271,0 | 660,0 | 2,44× | 5,86 | 3,85 | 3,05 / 1,02 |
| T1 | 8 | 674,3 | 4.041,9 | 5,99× | 21,59 | 3,45 | 3,70 / 0,79 |
| T3 | 8 | 118,0 | 205,8 | **1,74×** | 128,16 | 54,03 | 18,36 / 27,00 |
| T7 | 1 (n = 2.000) | 85,5 | 215,2 | 2,52× | 18,71 | **8,85** | 8,01 / 1,64 |
| T7 | 8 | 246,2 | 1.113,5 | 4,52× | 59,52 | 11,67 | 9,17 / 1,51 |

Memori Karat: M1 19,2 MB; M2 dan idle (diam 60 detik, tanpa E2E) **90,9 MB**; M4 (sesudah semua titik lalu
`getdoctype` 246 DocType non-child) **150,7 MB** (B0: 141,7 dan 243,7 MB). Body semua titik identik (md5).

## 7. Hasil G3 (12 Desember 2026)

Stempel `20261212T133213Z`, git `74562d8` (HEAD gelombang 3 sesudah G3: titik panggil B7 di `login.rs` aktif sejak
`d09c44b`), ringkasan [bench/20261212T133213Z.tsv](bench/20261212T133213Z.tsv), data mentah di
`target/bench/20261212T133213Z/`. Binary release dibangun di `/mnt/01DBBA1D2B3C1F60/karat-release` (`cargo build
--release --locked -p karat-cli`, sha256 `dc1b4ba0…`), lalu `BENCH_DB=karat_m4g3 BENCH_PORT=18530 scripts/bench.sh
--points all --mem-m4`: tiga putaran, 10 detik per run, topologi (a), pool 8, penjaga beban 2,5 aktif (beberapa
putaran ditunda sampai load turun). G3 satu-satunya agen; oracle baru dipulihkan ke snapshot v4 sesudah jendela G3.
Load 1 menit di dalam putaran naik sampai ±6 karena bench sendiri (8 thread). Body semua titik identik (md5).

| Titik | c | Oracle rps | Karat rps | K/O | p99 O ms | p99 K ms | CPU app O/K ms per request |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T1 | 1 | 290,9 | 294,9 | **1,01×** | 8,32 | 6,33 | 2,87 / 2,16 |
| T1 | 8 | 736,8 | 4.377,8 | **5,94×** | 19,90 | 2,98 | 3,44 / 0,76 |
| T1 | 32 | 475,2 | 5.512,3 | 11,60× | 132,68 | 8,30 | 8,10 / 0,76 |
| T2 | 8 | 469,3 | 2.921,1 | 6,22× | 31,01 | 4,20 | 5,94 / 1,35 |
| T3 | 8 | 130,5 | 225,5 | **1,73×** | 115,83 | 49,54 | 16,74 / 25,68 |
| T4 | 8 | 672,4 | 3.884,5 | 5,78× | 21,25 | 3,25 | 3,83 / 0,83 |
| T5 | 8 | 480,1 | 3.261,7 | 6,79× | 32,44 | 3,88 | 5,78 / 0,92 |
| T6 | 8 | 249,1 | 383,2 | **1,54×** | 69,78 | 29,28 | 8,53 / 2,97 (mariadbd 1,26 / 2,20) |
| T7 | 1 (n = 2.000) | 49,1 | 107,1 | 2,18× | 43,64 | **18,25** | 13,98 / 3,31 |
| T7 | 8 | 268,2 | 1.245,3 | 4,64× | 54,21 | 9,33 | 8,56 / 1,43 |
| T8 | 1 | 48,4 | 105,0 | 2,17× | 43,73 | 18,85 | 14,08 / 3,51 |
| T8 | 8 | 271,1 | 1.195,4 | 4,41× | 53,61 | 9,58 | 8,45 / 1,61 |
| T9 | 1 | 48,5 | 99,9 | 2,06× | 45,11 | 20,27 | 14,26 / 3,62 |
| T9 | 8 | 257,1 | 1.143,7 | 4,45× | 56,35 | 10,03 | 8,97 / 1,59 |
| T10 | 8 | 976,5 | 16.170,2 | 16,56× | 20,60 | 0,91 | 3,05 / 0,25 |

Memori Karat (VmRSS): M1 18,9 MB; M2 99,8 MB; **idle 99,8 MB** (diam 60 detik, tanpa E2E; B0 141,7 MB); **M4 152,1 MB**
(sesudah semua titik lalu `getdoctype` 246 DocType non-child; B0 243,7 MB). M3 tidak diukur.

Putusan per kriteria NFR-2 (`SPEC.md:461`), angka G3 indikatif untuk Gate 2 (resmi S18):

- **Throughput `GET /api/resource/<DocType>` ≥ 3× oracle**: T1 c = 8 5,94× (B0 3,68×), c = 32 11,60×; list dengan
  izin T2/T4/T5 5,8–6,8×. **Di bawah 3×**: T3 payload besar 1,73× (B0 0,98×; E-20), T6 token 1,54× (titik baru,
  belum pernah diukur B0/S17), dan T1 c = 1 1,01×.
- **p99 `getdoc` tidak lebih lambat dari oracle**: lulus di semua titik getdoc (T7–T9 c = 1 18–20 ms vs 44–45 ms;
  c = 8 9–10 ms vs 54–56 ms).
- **Memori idle < 150 MB**: lulus (99,8 MB). Kasus terburuk M4 152,1 MB, sedikit di atas 150 MB (bukan definisi idle
  M4-D15).

Catatan pengukuran:

- **T1 c = 1 tidak stabil antar-run** (B0 346 rps, S17 indikatif 642–660 rps, G3 295 rps; oracle 271–291 rps di
  ketiganya). Durasi server per request di log Karat sama di c = 1 dan c = 8 (median 1,5–3,3 ms vs 1,6 ms), jadi
  c = 1 didominasi latensi bangun CPU: governor `schedutil` (0,8–3,9 GHz) dan `intel_idle` membuat host yang sepi
  (B0, G3) lebih lambat per request daripada host yang sibuk agen lain (S17). Mengunci governor `performance` butuh
  root (di luar wewenang agen). Untuk Gate 2, c = 1 sebaiknya dilaporkan sebagai rentang, bukan kriteria 3×.
- **T6 (token)**: setiap request menulis DB (CPU mariadbd 2,20 ms per request Karat vs 1,26 oracle) dan mendekripsi
  `api_secret`; Karat 2,97 ms CPU app per request. Diprofil B12 (bagian 7.1): terikat latensi `COMMIT` MariaDB ×
  ukuran pool, bukan CPU.
- T3 tidak berubah berarti sejak S17 (1,74× indikatif → 1,73×): CPU Karat 25,7 ms per request di c = 8 (c = 1 S17:
  16,7 ms), gunicorn 16,7 ms. Usulan E-20 di bagian 8 tetap.

### 7.1 Profil T6 (B12, K-G3-9, 12 Desember 2026)

Rincian lengkap ada di [m4/handoff-b12.md](m4/handoff-b12.md). Angka di bagian ini indikatif: agen lain sedang
berjalan, load 3–9, dan penjaga beban dilonggarkan.

`scripts/bench.sh --points T6` (stempel `b12-20261212T153707Z`, ringkasan
[bench/b12-20261212T153707Z.tsv](bench/b12-20261212T153707Z.tsv), binary `53d3889`, topologi a, pool 8) mencatat
oracle 258,5 rps dan Karat 404,7 rps, jadi **1,57×**. p99 70,47 vs 27,24 ms, CPU app 6,40 vs 2,21 ms per request, dan
body sama (md5).

Run Karat saja dengan pool lebih besar:

| Pool Karat | Karat rps | Rasio thd 258,5 rps oracle | Ringkasan |
| --- | --- | --- | --- |
| 16 | 764,4 | 2,96× | [b12-pool16-20261212T153833Z.tsv](bench/b12-pool16-20261212T153833Z.tsv) |
| 32 | 1.361,9 | 5,27× | [b12-pool32-20261212T153912Z.tsv](bench/b12-pool32-20261212T153912Z.tsv) |

Pengukuran per tahap (binary berinstrumen di luar repo) dan 240 sampel stack gdb menunjukkan hal berikut:

- Dekripsi Fernet hanya 6,5 µs per request.
- `validate_api_key_secret` memakan 16,6% sampel sibuk, sebagian besar tiga query DB. Bagian yang bisa dibuang hanya
  bisa dibuang lewat cache rahasia, yang tidak setara upstream untuk perubahan DB di luar Karat; bersama dua
  `get_user_info`, bagian itu ±10,8%.
- `COMMIT` tulisan sesudah respons (`Session.update`, `update_user_metadata`) median 14–17 ms. MariaDB melakukan
  ±100 flush redo log per detik (fsync ±9–10 ms di disk root) dengan group commit ±4 commit per flush pada pool 8.
- Request menunggu koneksi pool ±18 ms di c = 8. Karena itu rps T6 naik hampir linear dengan pool.
- Oracle terikat GIL: 258 rps × 6,4 ms ≈ 1,65 core untuk 2 worker.

Putusan B12: tidak ada hotspot CPU ≥ 15% yang bisa diperbaiki tanpa mengubah perilaku, sehingga B12 berhenti dengan
0 baris produksi. Usulan E-20 di bagian 8.

## 8. Putusan sementara dan risiko

Bagian ini mencatat putusan sementara sampai G3/B12 (dasar usulan E-20). Putusan resmi dari angka S18b ada di
bagian 10. Angka S18b sejalan dengan G3: selisih rasio ≤ 0,1× di titik yang menentukan putusan (T1 c = 8, T2–T6);
T1 c = 32 dan getdoc c = 1 sedikit lebih tinggi (+0,1–0,3×); T1 c = 1 tetap dilaporkan sebagai rentang.

- **T1 (titik utama)**: di atas 3× pada c = 8 sejak B0 (topologi a); di c = 1 tidak, dan tidak stabil antar-run:
  rentang B0/S17/G3 1,01–2,3× (G3 1,01×; K-G3-10, dilaporkan sebagai rentang). Topologi (b) tipis (2,73× di B0, sebelum
  B7–B9).
- **T3 (payload besar)**: tetap di bawah 3× sesudah B11 (indikatif 1,65–1,74×). CPU Karat per request sebanding dengan
  gunicorn (17–27 ms vs 17 ms). Usulan **E-20** (U7) dari S17: target 3× NFR-2 diberlakukan untuk list biasa (T1, T2,
  T4, T5); untuk payload ±750 KB, target sementara ≥ 1,5× dengan p99 < oracle, sampai jalur list dialirkan langsung ke
  JSON tanpa pohon perantara (M7: encoder streaming dari baris DB, alokator lain lewat ORCH). Keputusan ada di
  orchestrator/user (Gate 2), bukan di S17.
- **p99 getdoc (T7 c = 1)**: lulus di B0, kedua run indikatif S17, dan G3 (8,9–18,3 ms vs 18,7–43,6 ms; G3 18,25 vs
  43,64 ms).
- **Memori idle**: B0 141,7 MB tanpa E2E; sesudah B11, B7, dan B5 90,9 MB (indikatif S17), 99,8 MB (G3). M4 kasus
  terburuk 150,7 MB (S17) dan 152,1 MB (G3; B0 243,7 MB). M3 (sesudah E2E) belum diukur.
- **T6 (token) dan T1 c = 1** di bawah 3× pada run G3 (bagian 7); keduanya butir laporan Gate 2 bersama E-20.
  **Usulan E-20 untuk T6 (B12, bagian 7.1)**: T6 dicatat sebagai titik terikat-DB, seperti T3. Tulisan dan `COMMIT`
  per request adalah perilaku upstream (`frappe/sessions.py:Session.update`, `update_user_metadata`). Sasaran
  sementaranya ≥ 1,5× dengan p99 < oracle (G3 dan B12: 1,54–1,57×, p99 27–29 vs 70 ms). Angka pendamping dengan pool
  16 dan 32 (2,96× dan 5,27×) menyimpang dari paritas K18. Penggabungan tulisan `last_active` tidak disarankan untuk
  M4 karena mengubah jejak DB dan butuh DEV.
- **Risiko**: baseline oracle tidak stabil (C11: 263 vs 586–700 rps T1 c=8), margin T1 bergantung topologi, log
  Karat ke disk fuseblk `/mnt` memakan ±4% throughput (B0 4.2).

## 9. Hasil resmi penutupan M4 (S18b)

Pengukuran resmi M4-D15 di slot tanpa agen lain, dengan prosedur yang sama dengan G3 (bagian 7): build release HEAD
kode akhir di `/mnt/01DBBA1D2B3C1F60/karat-release` (`BENCH_BUILD=1`, `cargo build --release --locked -p karat-cli`,
2 menit 44 detik), lalu `BENCH_DB=karat_m4s18 BENCH_PORT=18318 BENCH_STAMP=s18-20261212T225000Z scripts/bench.sh
--points all --mem-m3 --mem-m4`: tiga putaran O/K/O/K/O/K, 10 detik per run, topologi (a), pool 8, penjaga beban 2,5
aktif. Oracle baru dipulihkan ke snapshot v4 di akhir jendela S18b `S18-final` (counter oracle sama dengan
`karat_pristine` sebelum dan sesudah bench).

- Stempel, git rev, dan sha256 binary release: `s18-20261212T225000Z`, git `af7961c` (perubahan kode server sesudahnya
  sampai HEAD kode akhir `ede91dd` hanya `karat-doc/src/delete.rs:delete_name` (`ede91dd`, jalur `delete_items` item `bool`) yang tidak dilewati titik T1–T10; sisanya dokumen, aturan dbdiff, harness `karat-difftest`, uji, dan spec E2E), sha256
  `9c0a7ca3493f386552205e5d3a1df3ee5798154e226ece539e52350ce5746937`, rustc 1.100.1, `oha` 1.17.0 terpatok.
- Ringkasan TSV: [bench/s18-20261212T225000Z.tsv](bench/s18-20261212T225000Z.tsv); data mentah di
  `target/bench/s18-20261212T225000Z/` (oha JSON, sampel `/proc`, log Karat `karat.log.gz`, `env.txt`, `summary.md`,
  `e2e-m3.log`, `m4-getdoctype-codes.txt`). Log Karat: 0 respons 5xx, 0 baris `Karat M1:`. Body semua titik identik
  (md5, `body-check.tsv`; T3 745.707 byte di kedua sisi).
- Tabel titik T1–T10 (median tiga run; p99 median tiga run; CPU app per request dari `/proc`):

| Titik | c | Oracle rps | Karat rps | K/O | p99 O ms | p99 K ms | CPU app O/K ms per request |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T1 | 1 | 292,1 | 313,6 | **1,07×** | 8,14 | 6,38 | 2,85 / 2,05 |
| T1 | 8 | 725,7 | 4.360,7 | **6,01×** | 21,01 | 3,00 | 3,48 / 0,76 |
| T1 | 32 | 467,5 | 5.545,0 | 11,86× | 133,00 | 8,15 | 8,40 / 0,77 |
| T2 | 8 | 473,0 | 2.900,5 | 6,13× | 30,08 | 4,35 | 5,88 / 1,35 |
| T3 | 8 | 131,3 | 224,0 | **1,71×** | 112,43 | 51,28 | 16,63 / 25,75 |
| T4 | 8 | 669,6 | 3.876,2 | 5,79× | 21,33 | 3,33 | 3,84 / 0,83 |
| T5 | 8 | 476,4 | 3.247,7 | 6,82× | 30,98 | 3,94 | 5,86 / 0,93 |
| T6 | 8 | 250,9 | 382,0 | **1,52×** | 68,61 | 29,10 | 8,60 / 2,96 (mariadbd 1,27 / 2,20) |
| T7 | 1 (n = 2.000) | 48,4 | 110,3 | 2,28× | 43,78 | **18,56** | 14,16 / 3,19 |
| T7 | 8 | 266,9 | 1.242,9 | 4,66× | 55,12 | 9,28 | 8,57 / 1,44 |
| T8 | 1 | 46,6 | 106,6 | 2,29× | 43,64 | 19,19 | 14,70 / 3,46 |
| T8 | 8 | 271,0 | 1.183,5 | 4,37× | 53,28 | 9,67 | 8,48 / 1,61 |
| T9 | 1 | 44,6 | 102,0 | 2,29× | 45,75 | 21,15 | 15,49 / 3,52 |
| T9 | 8 | 256,0 | 1.130,8 | 4,42× | 56,53 | 9,95 | 9,02 / 1,60 |
| T10 | 8 | 967,2 | 16.136,9 | 16,68× | 24,25 | 0,94 | 3,01 / 0,25 |

- Memori M1–M4 (VmRSS `karat serve`): M1 (baru start + ping) **18,3 MB** (18.348 kB); M2 (sesudah semua titik)
  **103,3 MB** (103.304 kB); **idle** (M2 lalu diam 60 detik, definisi M4-D15 tanpa E2E) **103,3 MB**; **M3** (sesudah
  satu run E2E `desk-user-limited.spec.ts` `TARGET=karat` 3/3 lulus, termasuk tes i, lalu diam 60 detik; pertama kali
  diukur) **133,8 MB** (133.800 kB); **M4** (sesudah M3 lalu `getdoctype` 246 DocType non-child, 246 × 200) **186,5 MB**
  (186.540 kB). M4 S18b diukur sesudah M3 (E2E menambah DocType dan dokumen yang sudah dimuat), jadi tidak sebanding
  langsung dengan M4 G3 152,1 MB / S17 150,7 MB / B0 243,7 MB yang diukur tanpa E2E. Oracle (empat proses gunicorn):
  VmRSS 2,8–358,3 MB per proses, dengan swap 73,6–221,8 MB per proses (`target/bench/s18-20261212T225000Z/mem.tsv`).
- Kondisi host: tidak ada agen lain (S18b satu-satunya agen; tidak ada `karat serve`, Playwright, atau build lain
  selama pengukuran); layanan produksi host tetap berjalan (container Postiz, Temporal, n8n, MariaDB oracle, aplikasi
  Node). Load 1 menit sebelum putaran 1 masih 5,45 (sisa build release) dan turun ke 2,03 sesudah empat penundaan
  penjaga; total 13 penundaan 15 detik di tiga putaran. Load di dalam putaran 1,7–6,6 (bench sendiri: oha 2 thread
  pekerja ditambah server). Disk root sisa 11 GB (T6 peka fsync disk root, B12).

## 10. Putusan NFR-2 (Gate 2)

Putusan per kriteria `SPEC.md:461` dari angka resmi bagian 9, dengan riwayat B0 (bagian 5), S17 (bagian 6), dan G3
(bagian 7) sebagai rentang. Setiap baris menyebut stempel data mentah. Revisi angka: E-20
([spec-errata.md](spec-errata.md); diusulkan K-G4-3, diterima user 13 Des 2026 di Gate 2, `docs/m4/report.md`
bagian 14), sehingga T3 dan T6 dinilai dengan kriteria E-20. Diperiksa `scripts/check-m4-docs.sh`.

- **Putusan throughput** (`target/bench/s18-20261212T225000Z/`): **lulus untuk list baca-saja** (kriteria 3×
  `SPEC.md:461`): T1 c = 8 **6,01×** (G3 5,94×, B0 3,68×), c = 32 11,86×; T2 6,13×, T4 5,79×, T5 6,82× (izin penuh dan
  User Permission). **Di bawah 3×, memenuhi sasaran sementara E-20 (≥ 1,5× dengan p99 < oracle)**: T3 payload ±745 KB
  **1,71×**, p99 51,28 vs 112,43 ms (G3 1,73×, B0 0,98×); T6 token **1,52×**, p99 29,10 vs 68,61 ms (G3 1,54×, B12
  1,57×; terikat `COMMIT`/fsync MariaDB × pool 8). T1 c = 1 **1,07×** dilaporkan sebagai rentang (K-G3-10, governor
  `schedutil`): B0/S17/G3/S18b **1,01–2,44×** (B0 1,21×, S17 2,34–2,44×, G3 1,01×, S18b 1,07×); p99 T1 c = 1 tetap di
  bawah oracle (6,38 vs 8,14 ms). Ringkasnya NFR-2 throughput **meleset sebagian dengan usulan E-20**, bukan penghalang
  Gate 2 (K-G1-1).
- **Putusan p99 getdoc** (`target/bench/s18-20261212T225000Z/`): **lulus** di semua titik getdoc: T7 c = 1 (n = 2.000)
  **18,56 vs 43,78 ms**, c = 8 9,28 vs 55,12 ms; T8 c = 1 19,19 vs 43,64 ms, c = 8 9,67 vs 53,28 ms; T9 (`user_limited`)
  c = 1 21,15 vs 45,75 ms, c = 8 9,95 vs 56,53 ms. Rentang T7 c = 1 B0/S17/G3/S18b: Karat 8,9–18,6 ms vs oracle
  18,7–43,8 ms (B0 16,60 vs 26,88; S17 8,85 vs 18,71; G3 18,25 vs 43,64; S18b 18,56 vs 43,78).
- **Putusan memori idle** (`target/bench/s18-20261212T225000Z/`): **lulus**: idle (definisi M4-D15: sesudah semua titik
  lalu diam 60 detik, tanpa E2E) **103,3 MB < 150 MB** (G3 99,8 MB, S17 90,9 MB, B0 141,7 MB). Sebagai informasi: M3
  (sesudah E2E `user_limited`) 133,8 MB < 150 MB; M4 kasus terburuk (sesudah M3 dan `getdoctype` 246 DocType) 186,5 MB,
  di atas 150 MB tetapi bukan definisi idle.

## 11. Bench M5 (draf S25, 19 Desember 2026)

Status: bagian 11.1-11.7 **draf persiapan** S25 (plan M5 bagian 3.2, `SPEC.md:592` "tiap milestone"); putusan resmi
di bagian 11.8 dari bench resmi S26b `s26-20261220T083204Z` (20 Desember 2026). Angka 11.1-11.7 berasal dari
gladi dengan build release, dan semuanya indikatif. Satu agen lain (S22) hidup dengan container OE dan proses
acceptance 5. Perintah beratnya menunggu kunci giliran `scripts/heavy.sh` selama run, tetapi load 1 menit host tetap
1,5–6,8. Angka resmi dan putusan NFR-2 M5 milik S26b (bench resmi di slot tanpa agen lain, bagian 11.7). Kriteria
E-20 tidak berubah. Titik memori proses baru dinilai terhadap "< 150 MB per proses" (`SPEC.md:461`, MB = 1.000 kB
seperti bagian 9).

### 11.1 Titik dan memori baru

| ID | Request atau proses | Auth | c | Fungsi |
| --- | --- | --- | --- | --- |
| T11 | `getdoc` KT Customized `kt5-customized-1` (fixture v5 F2: Custom Field, Property Setter, child ber-Custom Field) | Administrator sesi | 1, 8 | p99 getdoc dengan meta gabungan (`frappe/model/meta.py:Meta.process`) |
| T12 | `GET /api/resource/KT%20Customized?fields=["name","title","status","custom_note","custom_score","custom_grade"]&filters=[["name","like","kt5-%"]]&limit=20` | Administrator sesi | 8 | List dengan kolom Custom Field dan urutan dari Property Setter `sort_field` |
| M5a | `karat worker` idle (antrean kosong, `concurrency` 1) | — | — | VmRSS dan CPU di jendela diam |
| M5b | `karat schedule` idle (`enable_scheduler` dari snapshot = 0, tick 60 detik) | — | — | VmRSS dan CPU di jendela diam |
| M5c | `karat dev` idle sendirian (web, worker, dan scheduler satu proses; port `BENCH_PORT_B`, pool 4) | — | — | VmRSS dan CPU di jendela diam |
| M5d | `karat serve` sebelum, sesudah siklus 1, dan sesudah 50 siklus Custom Field: POST `Custom Field` `bench_m5d` di KT Customized, `getdoc`, DELETE, `getdoc` | token `user_sysmgr` | — | Pertumbuhan memori proses web karena invalidasi meta (`custom_field.py:on_update`/`on_trash`, `clear_cache(doctype=dt)`) |

Kesetaraan T11/T12 dijaga skenario `scenarios/read/bench/getdoc_customized.yaml` dan
`scenarios/read/bench/list_custom_fields.yaml`. Keduanya baca saja dan `milestone: M5`. Self-check oracle hidup dan
oracle hidup vs Karat release `5a79c0d` lulus 2/2. Di setiap run `bench.sh`, body T11/T12 juga sama md5-nya
(1.540 dan 420 byte).

Jendela diam M5a–M5c: `BENCH_SETTLE_S` (5 detik) lalu `BENCH_IDLE_S` (60 detik). CPU proses diukur di jendela itu dari
`/proc/<pid>/stat` (`utime` + `stime`). M5a dan M5b dinyalakan bersama seperti topologi `bench start`. M5d berjalan
sesudahnya selagi worker hidup (DELETE meng-enqueue satu job per siklus, 50 job selesai di log worker). M5c dijalankan
sesudah worker dan scheduler dimatikan, supaya scheduler `karat dev` tidak berebut lease. M3 dan M4 diukur sesudah
titik M5. `m5d-trace.tsv` mencatat VmRSS setiap 10 siklus.

### 11.2 Tambahan protokol

- `make bench ARGS="..."` = `scripts/res-lock.sh run release --label bench -- scripts/heavy.sh scripts/bench.sh ...`.
  Slot `release` (eksklusif, juga untuk build release, M5-D24) diambil dulu, lalu kunci giliran `heavy.sh` (K-M5-59).
  Urutannya sama dengan build release, jadi kedua kunci tidak saling menunggu. Selama run tidak ada build atau uji berat
  agen lain. `--mem M3` mengambil slot `playwright` di dalamnya. `scripts/bench.sh --dry-run` boleh dijalankan
  langsung.
- `--points m5` (T11, T12), `all` (T1–T12), `none` (memori saja, sisi Karat). `--mem LIST` (M3, M4, M5a–M5d, `m5`);
  `--mem-m3`/`--mem-m4` tetap ada sebagai alias.
- Bawaan M5: `BENCH_DB` `karat_m5s25`, `BENCH_PORT` 19325, `BENCH_PORT_B` 19425, `KARAT_JOBS_BACKEND` `redis` (M5-D9 g).
  `KARAT_DB_MAX_CONNECTIONS` pemanggil tidak diteruskan ke worker/schedule (pool bawaan 3 dan 2). `BENCH_BIN_REV`
  mencatat rev sumber binary prabangun.
- Kolom memori baru `cpu_ms`, `window_s`, dan putusan `lt_150mb`. Yang dinilai hanya idle (M4-D15) dan M5a–M5d. M1–M4,
  `M5d-pre`, dan `M5d-1` adalah informasi.

### 11.3 Gladi sisi oracle (kunci bersama, c ≤ 8)

Stempel `s25-20261219T095343Z` (data mentah `target/bench/s25-20261219T095343Z/`, lokal). Binary release dari `5a79c0d`
(`cargo build --release --locked -p karat-cli` di `/mnt/01DBBA1D2B3C1F60/karat-release`, 8 menit 9 detik dengan
`CARGO_BUILD_JOBS=2`), sha256 `a5cddb6798983be682de53e613706e7fcb92fa1553b2a503f385dadf30443189`. Perintah:
`scripts/bench.sh --polite --rounds 3 --duration 5s --points T1,T3,T7,T11,T12 --no-idle`. Topologi a, pool 8, penjaga
beban 2,5 aktif (tunda 45 dan 75 detik sebelum putaran 2 dan 3). Beban ke oracle 236 detik (24 run oracle termasuk
pemanasan). Wall-clock selama kunci bersama ±9,5 menit. `karat-difftest counters --compare` sebelum/sesudah: 94
entri sama. Body semua titik identik (md5). Log Karat: 0 respons 5xx, 0 `Karat M1:`.

| Titik | c | Oracle rps | Karat rps (min–maks) | K/O | p99 O ms | p99 K ms | CPU app O/K ms per request |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T1 | 1 | 284,0 | 499,4 (284,0–639,7) | 1,76× | 5,45 | 6,06 | 2,91 / 1,33 |
| T1 | 8 | 664,1 | 3.967,9 | **5,97×** | 25,12 | 3,64 | 3,71 / 0,80 |
| T3 | 8 | 125,2 | 201,1 (135,2–211,1) | **1,61×** | 121,77 | 59,49 | 17,31 / 26,14 |
| T7 | 1 (n = 2.000) | 73,6 | 193,2 | 2,63× | 30,07 | **14,27** | 9,18 / 1,82 |
| T7 | 8 | 251,6 | 1.148,5 | 4,57× | 57,04 | 10,73 | 9,02 / 1,50 |
| T11 | 1 | 78,3 | 164,3 | 2,10× | 31,10 | **15,29** | 8,60 / 2,23 |
| T11 | 8 | 258,8 | 1.117,7 | 4,32× | 56,29 | 11,80 | 8,76 / 1,59 |
| T12 | 8 | 606,8 | 3.776,0 | **6,22×** | 25,49 | 3,51 | 4,03 / 0,87 |

Bacaan sementara (indikatif, bukan putusan):

- T1 c = 8 5,97× (S18b 6,01×). T12, yaitu list dengan kolom Custom Field, 6,22×, sejajar list biasa T1/T2.
- p99 `getdoc` Karat di bawah oracle di semua titik getdoc yang diukur, termasuk T11 dengan meta gabungan (c = 1 15,29
  vs 31,10 ms; c = 8 11,80 vs 56,29 ms).
- T3 1,61× dengan p99 59,49 vs 121,77 ms memenuhi sasaran E-20 (≥ 1,5× dengan p99 < oracle). Putaran 2 Karat turun ke
  135 rps pada load 4,6, jadi T3 peka beban host.
- T1 c = 1 tetap rentang (K-G3-10): Karat 284–640 rps di tiga putaran.

### 11.4 Gladi Karat saja (semua titik)

Stempel `s25k-20261219T100804Z` (`target/bench/s25k-20261219T100804Z/`), binary yang sama. Perintah: `scripts/bench.sh
--karat-only --points all --rounds 3 --duration 5s --mem m5,M4`. Tanpa mode sopan (c = 32 ikut). Body 12 titik direkam;
pembanding sisi oracle ada di 11.3. Log semua proses: 0 respons 5xx, 0 `Karat M1:` (serve, worker, schedule, dev).

| Titik | c | Karat rps | p99 K ms | CPU app K ms per request | S18b Karat rps / CPU app ms (bagian 9) |
| --- | --- | --- | --- | --- | --- |
| T1 | 1 | 511,3 | 5,91 | 1,29 | 313,6 / 2,05 |
| T1 | 8 | 4.024,1 | 3,48 | 0,79 | 4.360,7 / 0,76 |
| T1 | 32 | 5.113,5 | 8,91 | 0,79 | 5.545,0 / 0,77 |
| T2 | 8 | 2.667,7 | 4,91 | 1,38 | 2.900,5 / 1,35 |
| T3 | 8 | 212,1 | 53,28 | 26,15 | 224,0 / 25,75 |
| T4 | 8 | 3.551,2 | 3,69 | 0,85 | 3.876,2 / 0,83 |
| T5 | 8 | 2.977,5 | 4,42 | 0,95 | 3.247,7 / 0,93 |
| T6 | 8 | 350,1 | 31,96 | 2,40 | 382,0 / 2,96 |
| T7 | 1 (n = 2.000) | 172,2 | 15,59 | 2,06 | 110,3 / 3,19 |
| T7 | 8 | 1.156,7 | 10,38 | 1,49 | 1.242,9 / 1,44 |
| T8 | 1 | 167,4 | 16,02 | 2,16 | 106,6 / 3,46 |
| T8 | 8 | 1.106,1 | 10,91 | 1,67 | 1.183,5 / 1,61 |
| T9 | 1 | 154,5 | 18,37 | 2,33 | 102,0 / 3,52 |
| T9 | 8 | 1.035,5 | 11,78 | 1,67 | 1.130,8 / 1,60 |
| T10 | 8 | 15.027,9 | 1,05 | 0,25 | 16.136,9 / 0,25 |
| T11 | 1 | 175,4 | 16,04 | 2,05 | — |
| T11 | 8 | 1.134,0 | 10,74 | 1,58 | — |
| T12 | 8 | 3.741,1 | 3,65 | 0,86 | — |

Bacaan sementara: rps c ≥ 8 Karat 5–8% di bawah S18b di semua titik, dengan CPU app per request +0–4% (T1 c = 8 0,79 vs
0,76 ms; T7 c = 8 1,49 vs 1,44 ms; T6 justru −19%). Selisih rps lebih besar daripada selisih CPU, jadi sebagian besar
berasal dari host yang tidak sepi (load 1,5–6,8; S18b tanpa agen lain). Sisanya adalah biaya jalur panas M5 yang kecil.
Getdoc c = 1 lebih cepat daripada S18b (governor CPU, K-G3-10). T11 (meta gabungan) dekat T7, yaitu DocType tanpa
kustomisasi: c = 8 1.134,0 vs 1.156,7 rps, CPU 1,58 vs 1,49 ms. T12 sedikit di bawah T1 c = 8: 3.741,1 vs 4.024,1 rps,
CPU 0,86 vs 0,79 ms.

### 11.5 Memori proses M5

| Titik | Proses | Gladi memori saja `s25mem-20261219T094326Z` | Gladi penuh `s25k-20261219T100804Z` | < 150 MB |
| --- | --- | --- | --- | --- |
| idle (M4-D15) | `karat serve` | — (`--no-idle`) | 69,3 MB (VmHWM 129,3 MB) | ya |
| M5a | `karat worker` | 19,6 MB; CPU 440 ms per 60 detik | 19,4 MB; CPU 300 ms per 60 detik | ya |
| M5b | `karat schedule` | 19,7 MB; CPU 0 ms per 60 detik | 19,0 MB; CPU 0 ms per 60 detik | ya |
| M5c | `karat dev` | 25,7 MB; CPU 300 ms per 60 detik | 28,4 MB; CPU 190 ms per 60 detik | ya |
| M5d-pre / M5d-1 (info) | `karat serve` | 33,5 / 61,7 MB | 69,6 / 83,5 MB | — |
| M5d (50 siklus, 201/201 respons 2xx) | `karat serve` | 99,5 MB | 111,0 MB (VmHWM 129,3 MB) | ya |
| M4 (info, sesudah M5d) | `karat serve` | — | 156,2 MB (`getdoctype` 251 DocType, 251 × 200) | — |

Run M5d 200 siklus (`s25m5d-20261219T094739Z`, `--points none --mem M5d`, 801/801 respons 2xx) memakai jejak setiap 10
siklus: 79,2 MB (10), 101,5 MB (40), lalu 95,5–102,5 MB dari siklus 50 sampai 200; akhir 99,8 MB, VmHWM 103,7 MB.
Pertumbuhannya mendatar sesudah ±40 siklus, tidak linear per siklus, jadi tidak ada tanda kebocoran meta karena
invalidasi Custom Field. Lonjakan pertama (siklus 1: +27 MB) adalah pemanasan jalur Customize/DDL. M4 sesudah M5d
(156,2 MB) memuat sisa M5d. Angka itu tidak sebanding dengan M4 S18b (186,5 MB sesudah M3) atau G3 (152,1 MB).
CPU idle worker (0,3–0,44 detik per menit) berasal dari putaran pemblokiran Redis antrean. Scheduler tanpa CPU terukur
pada `enable_scheduler` 0.

### 11.6 Catatan K-M5-56 (DEV-50) dan kandidat B12

DEV-50 (`crates/karat-desk/src/timeline/tag.rs:get_tagged_docs`) menyaring setiap baris dengan `has_permission(dt,
"read", name)`. Upstream `frappe/desk/doctype/tag/tag.py:get_tagged_docs` (60-63) menjalankan satu query sesudah izin
tingkat DocType. Biayanya diukur di Karat release pribadi (`karat_m5s25`, pool 4, topologi b): `GET
frappe.desk.doctype.tag.tag.get_tagged_docs?doctype=KT Simple&tag=%`, median 10 request sesudah satu pemanasan; jumlah
query dari span `request` log Karat. Ada dua keadaan: snapshot (2 baris ber-`_user_tags`) dan sesudah 2.000 baris KT
Simple ber-tag disisipkan langsung ke DB pribadi (2.002 baris).

| User | 2 baris: query / ms | 2.002 baris: query / ms | Biaya per baris |
| --- | --- | --- | --- |
| Administrator (sesi) | 1 / 1,68 | 1 / 4,72 | — (tanpa cek per baris) |
| `user_limited` (token, KT User) | 8 / 2,79 | 2.008 / 379,27 | ±1 query, ±0,19 ms |
| `user_perm` (token, User Permission KT Simple) | 10 / 3,71 | 4.010 / 964,08 (hasil 0 baris) | ±2 query, ±0,48 ms |

Biaya per baris ini linear dengan jumlah dokumen ber-tag dan tidak ada di upstream. Endpoint ini bukan titik NFR-2
(`/api/resource`), jadi tidak masuk putusan. Usulan untuk M7: menyaring dengan satu query berkondisi izin (pola
`build_match_conditions` `get_list`) atau memeriksa per potongan dengan baris dokumen yang dimuat sekaligus, dengan
semantik DEV-50 tetap.

Kandidat B12 kecil (`authz.rs:validate_auth` tanpa cache, K-G4-4): tidak terlihat di gladi. T6 Karat 350,1 rps dengan
CPU app 2,40 ms per request (S18b 382,0 rps / 2,96 ms), dan T6 tetap terikat `COMMIT`/fsync (bagian 7.1). Tidak ada
profil baru, jadi kandidat itu tetap M7.

### 11.7 Untuk S26b (bench resmi) dan G4

- **Bench resmi S26b** (slot tanpa agen lain, `docs/m5/plan.md` bagian 11 butir 6):
  `BENCH_BUILD=1 BENCH_DB=karat_m5s26 BENCH_PORT=19326 BENCH_STAMP=s26-<UTC> make bench ARGS="--points all --mem m5,M3,M4"`.
  Perkiraan durasi: build release ±8 menit (`CARGO_BUILD_JOBS=2`); tiga putaran 10 detik untuk 12 titik di dua sisi
  ±25–30 menit ditambah tunda penjaga beban; memori (idle 60 detik, M5a/M5b 65 detik, M5d ±30 detik, M5c ±70 detik, M3
  ±3 menit, M4 ±1 menit) ±8 menit. Ringkasan TSV ke `docs/bench/<stamp>.tsv` (pemilik S26). Putusan NFR-2 M5 ditulis di
  bagian ini dengan stempel data mentah. Gunakan prefiks baris yang berbeda dari bagian 10, misalnya `- **Putusan M5
  throughput**`, karena `scripts/check-m4-docs.sh` membaca baris pertama yang berawalan `- **Putusan throughput**`.
- **Jendela G4**: tidak ada yang dipindah. Gladi sisi oracle sudah dijalankan di bawah kunci bersama dalam anggaran
  (11.3). Sisi oracle penuh (c = 32, T6 oracle, durasi 10 detik) hanya bagian bench resmi S26b.

### 11.8 Putusan NFR-2 M5 (diisi S26b)

Kerangka putusan ditulis S26a (20 Desember 2026) supaya `scripts/check-m5-docs.sh` mode draf menandainya sebagai isian
S26b, bukan baris yang hilang. Angka dan putusan hanya dari bench resmi S26b (bagian 11.7, slot tanpa agen lain);
angka gladi S25 (11.3-11.5) tetap indikatif. Kriteria E-20 tetap; titik memori M5a-M5d dinilai terhadap "< 150 MB per
proses" (`SPEC.md:461`), dan M5d hanya "ya" bila siklusnya sah (`m5d_non2xx` = 0, G4E-6, K-M5-77, dan `m5d_cycles` >= 50
(K-M5-88; baris `m5d_cycles: N` tersendiri di `env.txt` sejak G4-fix-h `9aaadb1`)). Setiap baris wajib
menyebut stempel `target/bench/<stempel>/` yang ringkasannya ada di `docs/bench/<stempel>.tsv` (mode pra-stempel dan
final).

Data resmi: stempel `s26-20261220T083204Z` (data mentah `target/bench/s26-20261220T083204Z/`, ringkasan
[bench/s26-20261220T083204Z.tsv](bench/s26-20261220T083204Z.tsv)), git `68f9440074567bf2730cddccc4294f9065204c9b`,
binary release `/mnt/01DBBA1D2B3C1F60/karat-release/release/karat` sha256
`715f7592a426938234439960d514b226e8cb8935714f638e9896617251f87be8` (rustc 1.100.1, oha 1.17.0 terpatok), topologi a,
pool 8, tiga putaran 10 detik, `--points all`, kedua sisi, `--mem m5,M3,M4`. Semua titik 0 non-2xx dan 0 error;
`karat_5xx` 0, `aborted` 0, badan oracle dan Karat identik di 12 titik (`body-check.tsv`).

- **Putusan M5 throughput** (`target/bench/s26-20261220T083204Z/`, git `68f9440`): **lulus untuk list baca-saja**
  (kriteria 3x `SPEC.md:461`): T1 c = 8 **5,86x** (4.024,6 vs 686,9 rps; S18b 6,01x), c = 32 11,04x; T2 6,03x, T4
  5,55x, T5 6,16x; titik M5 T12 (list ber-Custom Field) **6,07x**, T10 15,99x. **Di bawah 3x, memenuhi E-20 (>= 1,5x
  dengan p99 < oracle)**: T3 payload besar **1,70x**, p99 52,69 vs 123,42 ms (S18b 1,71x); T6 token **1,54x**, p99
  31,48 vs 77,74 ms (S18b 1,52x, G3 1,54x, B12 1,57x). Margin T6 tipis (2,7 % di atas 1,5x) dan struktural: terikat
  `COMMIT`/fsync MariaDB x pool 8 (bagian 7.1), tidak berubah sejak G3; risiko ini dilaporkan ke user (laporan M5
  bagian 5 dan 10). T1 c = 1 **2,27x** (628,4 vs 277,2 rps, rentang tiga putaran Karat 593,7-641,1 rps) dilaporkan
  sebagai rentang (K-G3-10): B0/S17/G3/S18b/S26b 1,01-2,44x; p99 T1 c = 1 di bawah oracle (4,31 vs 5,68 ms).
- **Putusan M5 p99 getdoc** (`target/bench/s26-20261220T083204Z/`, git `68f9440`): **lulus** di semua titik getdoc,
  p99 Karat di bawah oracle: T7 c = 1 **9,76 vs 18,84 ms**, c = 8 10,51 vs 55,72 ms; T8 c = 1 9,92 vs 18,95 ms, c = 8
  10,88 vs 55,71 ms; T9 (`user_limited`) c = 1 11,04 vs 19,57 ms, c = 8 11,55 vs 58,41 ms; titik M5 T11 (getdoc KT
  Customized ber-Meta kustom) c = 1 **10,12 vs 22,27 ms**, c = 8 10,83 vs 55,26 ms. Throughput getdoc 2,23-4,48x.
- **Putusan M5 memori** (`target/bench/s26-20261220T083204Z/`, git `68f9440`): **lulus** (< 150 MB per proses, MB =
  1.000 kB): idle (M4-D15, tanpa E2E) **95,1 MB** (VmHWM 128,2 MB; S18b 103,3 MB); M5a `karat worker` idle 18,8 MB
  (CPU 220 ms per 60 dtk); M5b `karat schedule` idle 19,8 MB (CPU 0 ms); M5c `karat dev` satu proses 25,5 MB (CPU
  140 ms); M5d `karat serve` sesudah 50 siklus tambah/hapus Custom Field **129,0 MB** (VmHWM 133,4 MB). Siklus M5d sah:
  `m5d_cycles` 50 (>= 50, K-M5-88) dan `m5d_non2xx` 0 (201/201 respons 2xx, G4E-6, K-M5-77); jejak 10/20/30/40/50
  siklus 112,6/125,6/134,4/129,2/129,0 MB mendatar sesudah siklus 30 (`m5d-trace.tsv`). Sebagai informasi (bukan
  definisi idle): M3 (sesudah E2E `user_limited`) 145,3 MB, M4 (sesudah `getdoctype` 251 DocType) 186,3 MB (S18b
  133,8 dan 186,5 MB).

Kondisi host: S26b satu-satunya agen (tidak ada agen lain, `karat serve` lain, Playwright, atau OE selama build dan
pengukuran; container `youthful_noyce` tidak ada, jadi K-M5-82 i "bench ulang sesudah container dihentikan" sudah
terpenuhi oleh run ini). Layanan produksi host tetap berjalan (container Postiz, Temporal, n8n, MariaDB dan Redis
oracle, Redis Karat). Load 1 menit sebelum build 1,15; build release ±9 menit; penjaga beban menunda 15, 60, dan 75
detik sebelum putaran 1, 2, dan 3; median load 1 menit per titik 2,3-7,4 (bench sendiri). Disk root sisa 11 GB.

## 12. Bench M6

Alatnya disiapkan S21 (25 Desember 2026); angka resmi `s22-20261228T125613Z` dan putusannya ada di 12.5. `scripts/nfr8.sh` lulus
dengan 10 site (`20261226T070642Z`, biner debug) dan dengan 100 site (biner rilis, 29 Desember 2026).
Kriteria NFR-2 dan E-20 tidak berubah.

### 12.1 Titik dan memori baru

| ID | Request atau proses | Auth | c | Fungsi |
| --- | --- | --- | --- | --- |
| T13 | Sama dengan T1, di site yang memasang `karat_demo` | Administrator sesi | 1, 8 | Biaya hook app per request; pembandingnya T1 |
| T14 | `getdoc` `kt6-bench-1` dari DocType `KT6 Bench` buatan Desk | Administrator sesi | 1 (n = 2.000), 8 | Meta dari DB tanpa berkas JSON app; pembandingnya T7. Field, izin, dan isinya sama dengan KT Simple `kt-simple-seed-1` |
| M6a | `karat serve` ber-bundle, idle sesudah semua aset tersemat diminta sekali | — | — | Halaman bundle yang tersentuh ikut VmRSS (FR-CLI-15) |
| M6b | `karat-demo serve` dengan app terpasang, idle | — | — | Memori proses ber-app |
| M6c | Satu `karat-demo serve` dengan dua site hangat, idle | — | — | Memori multi-site |

- T13 dan T14 **hanya sisi Karat**. Angkanya masuk tabel "Pasangan" di ringkasan (rps, rasio, p99, CPU terhadap T1 dan T7 di
  run yang sama), berlabel indikatif, dan tidak ikut putusan NFR-2 lawan oracle.
- Kesetaraan T14 dijaga `scenarios/read/bench/t14_getdoc_desk_doctype.yaml` (`isolation: reset`, `ddl: true`). `bench.sh`
  membaca badan DocType dan dokumennya dari skenario itu, jadi yang diukur dan yang diperiksa sama. Body T13 harus sama
  md5-nya dengan T1 di run itu; bila berbeda, titiknya dilewati.
- M6a-M6c dinilai terhadap 150 MB seperti titik lain (`SPEC.md:461`, MB = 1.000 kB). Putusannya "ya" hanya bila semua
  permintaan pemanasan dijawab 200 (`m6_failed` di `env.txt`). Untuk M6a log `serve` juga harus menyebut aset `embedded`.

### 12.2 Protokol

- Titik M6 memakai server kedua, `karat-demo serve`, di DB `<BENCH_DB>_app` (snapshot, `install-app karat_demo`, lalu
  DocType T14). Server utama dan DB-nya tidak berubah, jadi T1-T12 tetap sebanding dengan bench M5. Server kedua hanya
  menyala bila T13, T14, atau M6b diminta, dan diam selama titik lain diukur.
- M6a-M6c diukur bersama di satu jendela (`BENCH_SETTLE_S` 5 detik, `BENCH_IDLE_S` 60 detik), sesudah M5c dan sebelum M3/M4.
- Portnya `BENCH_PORT_M6` dan dua port berikutnya (bawaan `BENCH_PORT` + 200).
- Biner tambahan: `karat-demo` rilis (dibangun bersama `karat` oleh `BENCH_BUILD=1`) dan biner ber-bundle dari
  `scripts/probe/bundle.sh`.
- Hasil lama tidak berubah: `bench_summary.py summary` atas 68 run di `target/bench/` memberi TSV dan Markdown yang sama
  persis sebelum dan sesudah titik M6 ditambahkan, dan untuk `s26-20261220T083204Z` sama dengan `docs/bench/`.

### 12.3 NFR-8 (`scripts/nfr8.sh`)

Satu `karat serve` melayani N site (bawaan 100) di MariaDB sekali pakai. Hasilnya data; gerbangnya M7 (U19, E-29 butir 2).
Yang dicatat: login dan permintaan pertama per site, daftar ToDo bergiliran di semua site dibandingkan dengan satu site,
VmRSS, berkas terbuka, dan koneksi DB. Setiap jawaban harus memuat penanda site-nya sendiri, sesi satu site harus ditolak
site lain, dan site terakhir ditaruh sesudah server jalan (tanpa restart). Bila salah satunya tidak terpenuhi, exit 1.

Datadir ada di `target/nfr8-db/` pada `/home` (ext4, U19), bukan `/mnt` seperti rancangan awal di `docs/m6/ci.md` 5.7.
Ukuran terukur 24 Desember 2026: 44 MB per DB site baru, 46 MB per DB snapshot, ditambah ±0,3 GB berkas server. Skrip menolak
mulai bila `/home` akan turun di bawah 21 GB (di sini 1 GB = 1.024 MB):

| Site | Perkiraan data | `/home` bebas yang dibutuhkan |
| --- | --- | --- |
| 3 (uji skrip) | 0,8 GB | 21,8 GB |
| 10 (`nightly`, `--ci`) | 1,2 GB | 22,2 GB |
| 100 | 5,4 GB | 26,4 GB |

### 12.4 Untuk S22b (bench resmi)

Di slot tanpa agen lain, dari commit gerbang:

```sh
scripts/probe/bundle.sh
BENCH_BUILD=1 BENCH_DB=karat_m6s22 BENCH_PORT=19322 BENCH_STAMP=s22-<UTC> make bench ARGS="--points all --mem m5,m6,M3,M4"
KARAT_BIN=/mnt/01DBBA1D2B3C1F60/karat-release/release/karat M6_LOG_DIR=target/bench/s22-<UTC>/nfr8 \
  NFR8_DB_ARGS=--max-connections=1000 scripts/nfr8.sh
```

`NFR8_DB_ARGS` perlu untuk 100 site: dengan `max_connections` 400 bawaan skrip, run-nya tidak sah (12.5, K-M6-149).

Perkiraan tambahan terhadap bench M5, belum diukur: empat run per putaran (±3 menit untuk tiga putaran), titik memori
±2 menit, dan build `karat-demo` rilis. NFR-8 dijalankan sesudah bench selesai, bukan bersamaan.

Titik satu koneksi (T1 c 1, T7 c 1) berubah 30 % atau lebih antarsesi untuk biner yang sama, diduga keadaan daya CPU. Selisih
antarbiner di titik itu dinilai dengan potongan pendek berselang, bukan satu putaran 10 detik (K-M6-107).

### 12.5 Putusan NFR-2 dan NFR-8 M6

Diisi dari bench resmi. Setiap baris menyebut `target/bench/<stempel>/` yang ringkasannya ada di `docs/bench/`.

- **Putusan M6 throughput** (`target/bench/s22-20261228T125613Z/`, git `8b707763`): **lulus**. Daftar baca-saja 5,77x sampai 16,45x
  (syarat 3x). T3 1,78x dengan p99 48,42 lawan 114,33 ms, dan T6 1,52x dengan p99 30,69 lawan 70,93 ms, keduanya memenuhi E-20
  (1,5x, p99 di bawah oracle). Margin T6 1 %. T1 c 1 1,08x (312 lawan 288 rps) dilaporkan sebagai rentang
  (K-G3-10): 1,01x sampai 2,44x sejak B0, ditentukan keadaan daya CPU. T13 lawan T1 1,00x di c 8 (indikatif)
- **Putusan M6 p99 getdoc** (`target/bench/s22-20261228T125613Z/`, git `8b707763`): **lulus**. T7, T8, T9, dan T11 di c 8 9,47 sampai
  10,40 ms lawan 51,77 sampai 55,68 ms; di c 1 18,98 sampai 21,16 ms lawan 43,53 sampai 58,23 ms. T14 9,48 ms lawan T7 9,94 ms di
  c 8 (indikatif)
- **Putusan M6 memori** (`target/bench/s22-20261228T125613Z/`, git `8b707763`): **lulus** (di bawah 150 MB per proses, MB = 1.000 kB). Idle
  115,1; M5a 26,9; M5b 24,1; M5c 34,8; M5d 124,6; M6a 100,0; M6b 91,2; M6c 90,2. Idle naik dari 95,1 di M5. Di luar definisi
  idle: 143,8 sesudah E2E
  `desk-user-limited` (M3) dan 194,1 sesudah `getdoctype` 251 DocType (M4)
- **Putusan M6 NFR-8** (`target/bench/s22-20261228T125613Z/`, git `8b707763`, tanpa ambang): 100 site di satu proses, 0 jawaban salah, 0 sesi
  tertukar, dan 0 baris ERROR dengan `max_connections` 1.000. Bergiliran 3.096 rps dengan p99 4,74 ms, satu site 3.064 rps dengan p99
  7,05 ms. VmRSS 216,2 MB sesudah 100 site hangat (1,7 MB per site) dan 226,8 MB sesudah beban. Puncak 410 koneksi DB, dan semuanya
  masih terbuka sesudah 60 detik diam. **Dengan `max_connections` 400 (bawaan skrip) run-nya tidak sah**: fase bergiliran bersih,
  tetapi di fase satu site 43.052 permintaan dijawab 500 galat 1040, karena koneksi diam site lain sudah memenuhi batas
  (K-M6-149; [m6s22-nfr8-20261229.tsv](bench/m6s22-nfr8-20261229.tsv)). Diperbaiki di M7 (K-M7-2)
