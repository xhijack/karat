# Bench NFR-2

Status: **draf S17** (gelombang 3 M4, 12 Desember 2026). Bagian 5 berisi hasil dasar B0, bagian 6 angka indikatif
S17. Hasil yang dihitung untuk Gate 2 ditulis G3 di bagian 7 (pengukuran ulang di slot sepi) dan S18 (pengukuran resmi
di slot tanpa agen lain, laporan `docs/m4/report.md`).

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
| B5 | `30cb8d1` | L1 form meta tanpa pohon DocMeta kedua | M4 (getdoctype 246 DocType non-child): 172–177 → 107–116 MB; CPU getdoctype hit 1,3 → 1,4 ms/request; total byte identik |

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

## 7. Hasil G3 (diisi G3)

Pengukuran ulang `BENCH_BUILD=1 make bench ARGS="--points all --mem-m4"` di slot sepi sesudah titik panggil B7
dipasang. Tabel, stempel, dan putusan per kriteria NFR-2 ditulis di sini; ringkasan TSV di `docs/bench/<stamp>.tsv`.

## 8. Putusan sementara dan risiko

- **T1 (titik utama)**: di atas 3× pada c = 8 sejak B0 (topologi a); di c = 1 tidak (1,2–2,3×). Topologi (b) tipis
  (2,73× di B0, sebelum B7–B9).
- **T3 (payload besar)**: tetap di bawah 3× sesudah B11 (indikatif 1,65–1,74×). CPU Karat per request sebanding dengan
  gunicorn (17–27 ms vs 17 ms). Usulan **E-20** (U7) dari S17: target 3× NFR-2 diberlakukan untuk list biasa (T1, T2,
  T4, T5); untuk payload ±750 KB, target sementara ≥ 1,5× dengan p99 < oracle, sampai jalur list dialirkan langsung ke
  JSON tanpa pohon perantara (M7: encoder streaming dari baris DB, alokator lain lewat ORCH). Keputusan ada di
  orchestrator/user (Gate 2), bukan di S17.
- **p99 getdoc (T7 c = 1)**: lulus di B0 dan kedua run indikatif (8,9–16,6 ms vs 18,7–27,2 ms).
- **Memori idle**: B0 141,7 MB tanpa E2E; sesudah B11, B7, dan B5 90,9 MB (indikatif). M4 kasus terburuk 150,7 MB
  (B0 243,7 MB). M3 (sesudah E2E) belum diukur.
- **Risiko**: baseline oracle tidak stabil (C11: 263 vs 586–700 rps T1 c=8), margin T1 bergantung topologi, log
  Karat ke disk fuseblk `/mnt` memakan ±4% throughput (B0 4.2).
