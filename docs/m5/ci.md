# Riset M5: waktu CI dan data laporan M5

Topik: (a) anggaran `scripts/ci.sh full` 45 menit (K-GATE2-12, revisi M4-D3) dan optimasi yang tidak melonggarkan
perbandingan, (b) data laporan M5 (pola `docs/m4/plan.md` bagian 11 dan `docs/m4/handoff-keputusan.md`), (c) NFR M5
(dampak DDL dan job queue terhadap NFR-2 dan memori). Ditulis agen riset `riset5:ci` (percobaan kedua; percobaan
pertama terputus batas pemakaian akun sebelum menulis apa pun dan tidak meninggalkan scratch), 13 Des 2026, HEAD
`10a376d` (kode = `ede91dd`).

Penanda asal angka:

- **[CI]** dibaca dari log run CI nyata (`target/ci/history.tsv`, `target/ci/<stamp>/`, `target/difftest/karat-serve.log`
  run penutupan C). Tiga run penutupan M4: A `20261213T062100Z`, B `20261213T070415Z`, C `20261213T074624Z`.
- **[U]** diukur dalam riset ini di lingkungan pribadi (DB `karat_m5r8`, `karat_m5r8_pristine`, `karat_m5r8_tmp`,
  Karat pribadi di port 18898; server MariaDB oracle 127.0.0.1:3320 hanya dipakai untuk DB pribadi). Host dipakai
  bersama agen riset lain (load 1-2 dari 8 core), jadi angka [U] bisa ±20%.
- **[S]** dari membaca source/skrip saja.
- **[E]** perkiraan yang dihitung dari [CI]/[U]/[S]; rumusnya ditulis.
- **[O]** diverifikasi ke oracle hidup. Topik ini hampir tidak butuh oracle hidup: satu-satunya akses adalah
  `docker compose -p karat-oracle exec -T backend true` (latensi exec, tanpa efek) dan membaca `SHOW VARIABLES`/
  `information_schema` server MariaDB (baca saja). Tidak ada request HTTP, tulisan, atau akses Redis oracle.

Tidak ada `ci.sh full`, `restore_oracle`, atau jendela oracle yang dijalankan.

## 1. Sumber

Skrip dan harness (HEAD `10a376d`):

| Path | Fungsi (baris) | Untuk |
| --- | --- | --- |
| `scripts/ci.sh` | urutan `full` (75), `stage_rust` (141-227), `stage_e2e-oracle` (244-249), `finalize_oracle` (275-299), `stage_difftest` (307-352), `prepare_pair` (580-589), `pair_stage` (594-599), `run_pair` (604-628), `run_stages` (631-642) | struktur waktu `full` |
| `scripts/difftest.sh` | pemulihan (110-118), `ensure_pristine_db` (129), penjaga counter (139-149), start Karat dan pool K18 (168-178), uji paralel (197-212) | bagian oracle vs Karat |
| `scripts/harness.sh` | `restore_oracle` (320-336), `kill_idle_trx` (304-315), `reset_oracle_files` (405-414), `ensure_pristine_db` (463-483), `restore_karat_db` (489-498), `build_karat`/`start_karat` (501-529) | biaya pemulihan |
| `scripts/karat-env.sh` | aset (74-), source app (109-), DB (120-132: DROP, CREATE, impor `gunzip | mariadb`), berkas site (179) | `prepare_pair`, `restore_karat_db` |
| `crates/karat-difftest/src/runner.rs` | `run`/`run_scenario` (711-858: sisi A lalu B berurutan untuk reset, login, snapshot dbdiff, setiap langkah), `dbdiff_on` (863-876), `reset_side` (901-962), `dbdiff_begin`/`dbdiff_end` (965-1000), `run_step_inner` (1303-1420: request sisi A lalu sisi B), `db_check` + `settle` (1645-1720), `wait_oracle_jobs` (1871-1886), `exchange` (2060-2110), `login` (2175-2200, retry 1 detik), konstanta `DEFAULT_SETTLE_POLL` 250 ms (64), `DEFAULT_JOBS_SETTLE` 5 detik (67), `DEFAULT_RESET_JOBS_SETTLE` 60 detik (75) | biaya per skenario |
| `crates/karat-difftest/src/oracle_jobs.rs` | `JOBS_SCRIPT` (SCAN + TYPE + LLEN/ZCARD per kunci lewat `redis-cli`), `JOBS_IDLE_GAP` 200 ms, `wait_idle` (dua bacaan nol berturut-turut), `docker_exec` | biaya tunggu job oracle |
| `crates/karat-difftest/src/dbdiff.rs` | kepala modul (1-23), `checksum_all` (271-), `Snapshot::begin`/`finish` (370-410), `load_pristine` (1048-1080), `reset_db` (1086-1170: tabel berubah, `DELETE` + `INSERT … SELECT` dalam satu transaksi, himpunan tabel beda = error) | reset dan dbdiff |
| `crates/karat-difftest/src/logattr.rs` | `END_PAUSE` 200 ms (26) | jeda H5 per skenario |
| `crates/karat-difftest/src/sio.rs` | `DEFAULT_SUBSCRIBE_GAP_MS` 400 (42), `DEFAULT_QUIET_MS` 500 (45) | langkah realtime |
| `crates/karat-difftest/src/main.rs` | `LiveExec::scenario` (865-870: durasi per direktori hanya badan skenario; dbdiff penuh tidak ikut), `summary_tsv` (822-852), `reset_setup` (987-1076), pilihan sisi self-check Karat (539-556) | arti angka durasi |
| `Cargo.toml` | `[profile.dev]` dan `[profile.dev.package.*]` (97-118; preseden opt-level 2 untuk harness dan tiga dependency panas) | usulan O2 |

Dokumen: `docs/m4/report.md` bagian 3, 4, 8, 10, 14; `docs/m4/plan.md` bagian 9 dan 11; `docs/m4/handoff-keputusan.md`;
`docs/m4/handoff-s18.md` bagian "Skrip biaya dan waktu"; `docs/m4/decisions.md` M4-D3, K-G2-10, K-G3-6, K-G4-2,
K-GATE2-12; `docs/bench.md`; `SPEC.md:461` (NFR-2), `:466` (NFR-7), `:552-562` (M5), `:592` (bench tiap milestone);
riset M5 lain bagian "Kebutuhan harness": `docs/m5/customize.md` 5.5 (H-C1..H-C8), `jobs.md` 5.5, `users.md` 5.5,
`timeline.md` 5.5, `auth.md` 5.5, `cli.md` (backup/restore).

Alat laporan di luar repo: `/tmp/claude-1001/s/655688306844/scratchpad/m4-s18/cost.py` (366 baris), `loc.py` (21
baris), keluaran `/tmp/claude-1001/s/655688306844/scratchpad/m4-s18b/cost/*.md|tsv`, pembangun dokumen stempel
`/tmp/claude-1001/s/655688306844/scratchpad/m4-s18b/stempel/build.py`.

## 2. Perilaku presisi `ci.sh full` sekarang (gerbang M4)

### 2.1 Jalur kritis [S][CI]

`full` = `oracle`, `rust ‖ e2e-oracle`, `audit`, `prepare_pair e2e-karat` (serial), `difftest ‖ e2e-karat`.
Rekonstruksi dinding tiga run penutupan (totalnya cocok dengan laporan M4 bagian 8):

| Segmen | Run A | Run B | Run C | Isi |
| --- | --- | --- | --- | --- |
| `oracle` | 8 | 8 | 8 | `make oracle-up` + `make redis-up` (idempoten) |
| `rust ‖ e2e-oracle` | 214 | 180 | 180 | rust: pulihkan `karat_citest` (±45 dtk [U]), fmt, clippy (cache), `cargo test` (81 biner uji, jumlah waktu jalan 84,9 dtk [CI], tanpa kompilasi), `--check`, `gen --check`, `gen-mimetypes --check`, uji runner, `check-m4-docs.sh`, smoke. e2e-oracle: `restore_oracle` lalu Playwright 16 spec 1,7 menit |
| `audit` | 3 | 3 | 2 | `cargo deny`, `cargo audit` |
| `prepare_pair` | 42 | 38 | 37 | `FORCE=1 karat-env.sh` untuk `karat_dev` (salin aset + source app + pulihkan DB); dihitung sebagai selisih durasi e2e-karat (diukur dari awal pasangan) dan difftest |
| `difftest` | 2.322 | 2.280 | 2.126 | lihat 2.2 |
| (e2e-karat) | paralel | paralel | paralel | log selesai ±3 menit setelah mulai (pulihkan `karat_dev` kedua kali, 2 proses, 16 spec 1,7 menit, H9) |
| **Total** | **2.589** | **2.509** | **2.353** | rata-rata 2.484 dtk = 41,4 menit |

Jadi `difftest` = 90-91% jalur kritis. Pasangan `rust ‖ e2e-oracle` 7%, sisanya < 2%.

### 2.2 Isi tahap `difftest` [CI]

| Bagian | A | B | C | Rincian |
| --- | --- | --- | --- | --- |
| self-check (oracle vs oracle) | 1.016 | 971 | 947 | badan skenario 935 / 906 / 874; sisanya ±65-81: `restore_oracle`, cek pristine, property 200 kasus, start |
| oracle vs Karat | 1.257 | 1.260 | 1.129 | badan skenario 1.133 / 1.137 / 1.002; sisanya ±123-127: `restore_oracle` + `restore_karat_db` (berurutan), start Karat, property 1.000 kasus, 34 dbdiff penuh (33 segmen sebelum reset + akhir), uji paralel P1-P4 × 2 target (±1 dtk per uji + start proses), stop |
| roundtrip | 15 | 14 | 15 | container `bench migrate` sekali pakai 12 dtk |
| oracle-final | 34 | 34 | 35 | `restore_oracle`, `verify-v4.sql`, counter × 2, sha256 berkas |

Sisa overhead oracle vs Karat (±125 dtk) dipecah [E]: dua pemulihan penuh berurutan ±70-80 dtk (2.3), property
1.000 kasus ±20-40 dtk (satu request per sisi per kasus), uji paralel 8 × (proses baru + 50 request) ±8 dtk, sehingga
**34 dbdiff penuh hanya ±10-25 dtk** (per segmen: tunggu job 0,44 dtk + `CHECKSUM TABLE` dua DB + dump tabel yang
checksum-nya beda). Segmen dbdiff penuh bukan sumber waktu yang besar; biaya `isolation: reset` ada di reset dan login
ulang per sisi (2.3), bukan di segmennya.

Durasi badan skenario per direktori, run B (detik; `rst` = jumlah skenario `isolation: reset` di direktori itu):

| Direktori | n | self | ovk | ovk − self | rst |
| --- | --- | --- | --- | --- | --- |
| desk/realtime | 11 | 141,8 | 143,8 | 2,0 | 0 |
| write/delete | 12 | 86,1 | 85,0 | −1,1 | 0 |
| write/naming | 26 | 75,3 | 70,9 | −4,4 | 12 |
| write/validate | 23 | 44,4 | 68,4 | 24,0 | 0 |
| write/file | 18 | 43,5 | 60,5 | 17,0 | 2 |
| desk/limited | 7 | 43,2 | 46,6 | 3,4 | 1 |
| write/lifecycle | 16 | 42,7 | 46,0 | 3,3 | 4 |
| read/meta | 11 | 28,1 | 44,3 | 16,2 | 0 |
| desk | 37 | 21,8 | 43,3 | 21,5 | 0 |
| read/filter | 40 | 22,6 | 37,3 | 14,7 | 0 |
| read/perm | 39 | 20,8 | 34,9 | 14,1 | 0 |
| write/api | 14 | 17,2 | 33,6 | 16,4 | 0 |
| read | 38 | 18,4 | 31,4 | 13,0 | 0 |
| write/client | 12 | 20,4 | 31,2 | 10,8 | 0 |
| write/child | 12 | 16,2 | 28,1 | 11,9 | 0 |
| write/bulk | 4 | 27,9 | 25,2 | −2,7 | 2 |
| write/linked | 5 | 23,3 | 23,4 | 0,1 | 1 |
| auth | 19 | 9,3 | 22,1 | 12,8 | 0 |
| write/report | 6 | 29,0 | 21,8 | −7,2 | 2 |
| write/perm | 9 | 19,1 | 21,4 | 2,3 | 3 |
| www | 22 | 11,5 | 19,4 | 7,9 | 0 |
| write/harness | 6 | 14,1 | 19,2 | 5,1 | 1 |
| write/desk | 4 | 24,4 | 17,9 | −6,5 | 4 |
| 26 direktori lain | 147 | 104,7 | 161,1 | 56,4 | 3 |
| **Jumlah** | **538** | **905,8** | **1.136,7** | **230,9** | **35** |

Pengamatan (sebab ditelusuri di 2.3):

1. Oracle vs Karat lebih lambat 231 detik dari self-check walaupun self-check memanggil oracle dua kali per langkah.
2. Tiga direktori dengan jeda tetap (realtime, `write/delete` dengan `settle`, `write/naming` dengan 12 reset)
   memakan 303 detik (33%) self-check dan 300 detik (26%) oracle vs Karat.
3. Direktori ber-reset (`write/naming`, `write/desk`, `write/report`) lebih cepat di oracle vs Karat: self-check
   menjalankan skenario reset berurutan (`run_sequential`: reset, sisi A, reset, sisi B), jadi reset dibayar dua kali
   terhadap oracle.

### 2.3 Ke mana waktu habis per skenario [S][U][CI]

Semua pekerjaan per skenario **serial**: `run_scenario` (`runner.rs:754-858`) mereset sisi 0 lalu sisi 1, login sisi 0
lalu sisi 1, membuka snapshot dbdiff sisi 0 lalu 1, dan `run_step_inner` (1303-1340) mengirim request sisi A, menunggu
jawabannya, baru mengirim sisi B. Komponen terukur:

| Komponen | Biaya satuan | Frekuensi per run `full` | Total [E] |
| --- | --- | --- | --- |
| Login Karat debug (`/api/method/login`, pbkdf2-sha256 29.000 iterasi tanpa optimasi) | **291,9 ms** rata-rata [CI: 503 login di log Karat run C] | 503 (oracle vs Karat) | **146,8 dtk** [CI] |
| Request API Karat debug lain | 18,8 ms rata-rata [CI: 6.218 request] | 6.218 | 116,7 dtk [CI] |
| `/socket.io` Karat (long-poll, sebagian besar menunggu) | 140,5 ms [CI: 616] | 616 | 86,5 dtk [CI] |
| Seluruh waktu server Karat run C | – | 8.091 request | 368,6 dtk [CI] |
| `wait_oracle_jobs` (`wait_idle`: probe + jeda 200 ms + probe; probe = `docker compose exec` ±80 ms [O, `backend true`] + ±14 kali `redis-cli` di container ±40 ms [U, diukur di container Redis Karat]) | ±0,44 dtk minimum | self-check ±317 (177 `db_check` ber-`settle` + reset berurutan 2 × 35 + dbdiff akhir skenario reset 2 × 35); oracle vs Karat ±429 (177 `settle` + 183 dbdiff skenario `write/**` + 35 reset + 34 dbdiff penuh) | **±330 dtk** (±140 self-check, ±190 oracle vs Karat) [E] |
| `END_PAUSE` H5 | 200 ms | 538 (hanya oracle vs Karat) | 107,6 dtk [S] |
| Reset satu sisi oracle: tunggu job + `reset_db` (2 × `CHECKSUM TABLE` 337 tabel 0,024 dtk [U] + DML tabel berubah) + `FLUSHALL` (`docker exec`) + berkas (`docker exec` + tar) | ±0,8 dtk [E] | self-check 70, oracle vs Karat 35 | ±85 dtk [E] |
| Reset sisi Karat (DML + `UNLINK <db>|*` + `PUBLISH` + berkas lokal) | ±0,2 dtk [E] | 35 | ±7 dtk [E] |
| Snapshot dbdiff (`CHECKSUM TABLE` + `START TRANSACTION WITH CONSISTENT SNAPSHOT`) per sisi | ±0,03-0,1 dtk [U] | 183 × 2 | ±20 dtk [E] |
| Langkah realtime (sambung socket + subscribe 400 ms + pemicu + quiet 500 ms atau `within_ms` penuh untuk `expect_none`), per sisi berurutan | 1-3 dtk per sisi | 48 langkah | ±140 dtk per run [CI: desk/realtime saja 142-144] |

Tidak ada jeda tetap lain di runner selain `login` yang mengulang dengan jeda 1 detik bila 5xx (`runner.rs:2183`,
jarang terjadi).

Biaya pemulihan penuh dan alternatifnya [U] (DB pribadi di server MariaDB oracle, snapshot v4 3,0 MB tak terkompresi,
337 objek: 331 InnoDB, 3 MyISAM, 3 SEQUENCE, ±7.630 baris):

| Cara | Waktu | Catatan |
| --- | --- | --- |
| `karat-env.sh` DB baru (DROP + CREATE + impor + flush Redis + berkas) | 47,8 dtk | sama dengan `restore_karat_db` |
| Impor `gunzip | mariadb` saja | 33,1 dtk (klien host), 33,9 dtk (`docker exec`) | 334 `CREATE TABLE`, terikat DDL dan fsync (`innodb_flush_log_at_trx_commit=1`, `innodb_doublewrite=ON`, `O_DIRECT`, volume Docker di disk root yang dipakai layanan produksi) |
| `DROP DATABASE` 337 tabel | 8,3 dtk | bagian awal `restore_oracle`/`restore_karat_db` |
| `ensure_pristine_db` (bangun ulang) | 36,6 dtk | hanya bila sha snapshot berubah |
| Klona `CREATE TABLE … LIKE` + `INSERT … SELECT` dari pristine | 18,4 dtk | masih terikat DDL; bukan solusi |
| **Reset DML semua 334 tabel dasar dari pristine** (`DELETE` + `INSERT … SELECT`, satu transaksi) | **0,36 dtk** (2,4 dtk dingin pertama) | tanpa DDL |
| Sidik skema per tabel (`information_schema.COLUMNS` + `STATISTICS`, MD5 per tabel) | 0,027 + 0,013 dtk | dasar reset sadar-skema (lihat O1) |
| `CHECKSUM TABLE` 337 tabel | 0,024 dtk | |

Pemulihan penuh di jalur kritis run `full` [S]: `prepare_pair` (`karat_dev`), self-check (`restore_oracle`), oracle vs
Karat (`restore_oracle` lalu `restore_karat_db`, berurutan), `finalize_oracle` (`restore_oracle`) = **5 × ±40 detik
= ±200 detik**. Di luar jalur kritis: `karat_citest` (awal tahap rust), `restore_oracle` awal e2e-oracle, pemulihan
`karat_dev` kedua oleh `e2e-karat.sh` (tersembunyi di balik difftest).

### 2.3a Pembagian waktu oracle, Karat, dan harness [U][CI][E]

Run Karat-vs-Karat self-check penuh di DB pribadi (`karat-difftest --self-check --self-check-target karat`, Karat debug
`ede91dd` yang sama dengan CI, pool 4, `DIFFTEST_RESET=karat` dengan pristine pribadi, `DIFFTEST_ORACLE_JOBS=off`, tanpa
`--karat-log` jadi tanpa `END_PAUSE`): **794,7 detik** badan skenario (537/538 lulus; satu gagal = skenario M5 di atas
gerbang yang memang 501). Per direktori (detik; self = oracle vs oracle, ovk = oracle vs Karat, kk = Karat vs Karat):

| Direktori | self | ovk | kk | Bacaan |
| --- | --- | --- | --- | --- |
| desk/realtime | 141,8 | 143,8 | 143,9 | jeda tetap langkah realtime, sama di semua target |
| write/delete | 86,1 | 85,0 | 29,5 | ±56 dtk = latensi hapus oracle + menunggu job RQ oracle yang benar-benar berjalan (`delete_dynamic_links`, `delete_items`) |
| write/naming (12 reset) | 75,3 | 70,9 | 37,4 | reset + job oracle |
| write/validate | 44,4 | 68,4 | 50,3 | Karat debug lebih lambat dari oracle |
| read/filter | 22,6 | 37,3 | 31,8 | Karat debug lebih lambat dari oracle |
| read/meta | 28,1 | 44,3 | 30,1 | `getdoctype` besar, debug lambat |
| auth | 9,3 | 22,1 | 20,6 | login debug 286 ms |
| **Jumlah 538** | **905,8** | **1.136,7** | **794,7** | |

Dengan model ovk ≈ O + K + tunggu job + `END_PAUSE` dan kk ≈ 2K: sisi Karat debug K ≈ 397 dtk (termasuk ±72 dtk jeda
realtime per sisi), sehingga sisi oracle O ≈ 1.137 − 397 − ±190 − 108 ≈ ±440 dtk; dari self-check ≈ 2O + ±140 tunggu
job, O ≈ ±380 dtk. **Kesimpulan: di oracle vs Karat, Karat debug memakan waktu yang sebanding dengan oracle**, padahal
Karat release 1,5-16× lebih cepat dari oracle (NFR-2).

Latensi Karat pribadi port 18898/18899, DB `karat_m5r8`, 10 login Administrator dan 20 `GET /api/resource/KT Simple`
(median) [U]:

| Binary | Login | GET list 20 baris |
| --- | --- | --- |
| debug `ede91dd` (sama dengan CI) | 285,6 ms | 6,2 ms |
| release `/mnt/01DBBA1D2B3C1F60/karat-release/release/karat` (`af7961c`, bench S18) | 59,0 ms | 2,8 ms |

Uji mikro pbkdf2-sha256 29.000 iterasi (crate `pbkdf2` 0.13.0, `sha2` 0.11.3, `hmac` 0.13.0 dari `Cargo.lock`, target
di `/home/erpnext/karat/target/m5r8-pbk`) [U]: opt-level 0 semua 243,2 ms; dependency kripto opt-level 3 saja 109,6 ms;
semua dependency opt-level 3 dengan crate pemanggil opt-level 0 67,8 ms; crate pemanggil opt-level 2 saja 148,3 ms;
**dependency kripto opt-level 3 + crate pemanggil opt-level 2: 17,9 ms**; release 20,4 ms. Hash keluaran sama di semua
varian. Jadi ±225 ms dari 286 ms login debug adalah pbkdf2 tanpa optimasi.

### 2.4 Celah harness yang ditemukan: tabel MyISAM tidak terlihat oleh dbdiff skenario [U][S]

Tiga tabel snapshot ber-engine MyISAM: `tabError Log`, `tabData Import Log`, `__global_search` [U, `information_schema`].
`Snapshot::begin` membaca isi "sebelum" lewat transaksi `WITH CONSISTENT SNAPSHOT` (`dbdiff.rs:370-410`), yang tidak
berlaku untuk MyISAM. Diverifikasi di DB pribadi: koneksi A membuka snapshot, koneksi B menyisip satu baris ke
`tabError Log` dan satu ke `tabToDo`; di dalam snapshot A, `tabError Log` langsung terlihat 1 baris sedangkan `tabToDo`
tetap 2 (3.6). Akibatnya untuk tabel MyISAM `finish` membaca "sebelum" = "sesudah", selisihnya kosong walaupun checksum
berubah, dan `compare` membuang tabel berselisih kosong dari himpunan tabel berubah (`dbdiff.rs`, closure `changed`:
`filter(|(t, td)| !td.is_empty() …)`). Jadi **dbdiff skenario tidak pernah melihat tulisan Error Log** di sisi mana pun.

Yang sudah menutupi sebagian [S]: dbdiff penuh per segmen (oracle vs Karat saja) membandingkan isi tabel antar-DB,
dan aturan `tabError Log` di `scenarios/write/dbdiff.yaml:47-53` (DEV-37) sudah ada karena G4 menemukan baris Error
Log `write/bulk/submit_error_log` di segmen dbdiff penuh ("tabel MyISAM sehingga baris bertahan lintas rollback").
Celah yang tersisa: atribusi per skenario, tulisan yang dihapus lagi sebelum segmen berikutnya (mis. `clear_error_logs`
yang men-TRUNCATE di topik jobs), dan self-check (tanpa dbdiff penuh). M5 menjadikan Error Log controller inti (FR-JOB-2
"kegagalan dicatat ke Error Log", `SPEC.md:368`, `SPEC.md:411`), jadi celah ini wajib ditutup di M5: untuk tabel
non-transaksional (engine selain InnoDB, dibaca dari `information_schema.TABLES`), isi "sebelum" diambil saat `begin`
seperti baris sequence. Biaya: tiga tabel kecil per snapshot (`tabError Log` 0 baris di snapshot), < 10 ms.

### 2.5 Insiden selama riset (untuk orchestrator)

Port pribadi yang diberikan ke topik ini, 18798, ternyata dipakai agen riset acceptance (DB `karat_m5r7_oe`): skripnya
`/tmp/claude-1001/s/655688306844/scratchpad/m5-plan/acceptance/oe-up.sh` menjalankan `bench --site oe.localhost serve
--port 18798` dengan `default_site` `oe.localhost`. Skrip pengukuran saya tidak memeriksa port lebih dulu, sehingga
`karat serve` saya gagal bind dan run Karat-vs-Karat self-check saya **mengirim request ke oracle efemeral agen
acceptance** pada 13 Des 2026 22.38.40-22.40.55 WIB (±135 detik): 177 skenario awal urutan abjad (`auth` 19, `desk`
37, `desk/limited` 7 termasuk login dan submit KT Submittable, `desk/realtime` 11 dengan insert/hapus KT Public/KT
Simple `e2e-*`, `read/*` sampai `read/filter_shape`), dengan host `karat.localhost` yang jatuh ke site bawaan
`oe.localhost`. Kemungkinan efek di DB `karat_m5r7_oe`: baris `tabSessions`/`tabActivity Log`, dokumen dan Deleted
Document `e2e-*`, counter `tabSeries` `KTS-` bergeser. Oracle hidup, DB oracle, dan Redis oracle tidak tersentuh; reset
skenario hanya menulis DB saya (`karat_m5r8`). Saya menghentikan run itu begitu terlihat, lalu menjalankan ulang di port
18898 dengan pemeriksaan port dan PID. Saran untuk orchestrator: beri tahu agen acceptance bahwa angka/DB OE-nya
mungkin tercemar sejak 22.38 WIB, dan di M5 alokasikan port riset/tahap dari satu tabel (pola `183NN` M4-D5) yang
dicek `port_in_use` oleh setiap skrip yang menyalakan server.

## 3. Contoh data nyata

Topik ini tidak punya jalur request Desk. "Request/response" di sini adalah keluaran nyata alat CI dan pengukuran.

### 3.1 `target/ci/history.tsv` run B [CI]

```text
20261213T070415Z	ede91dd	gerbang	M4 oracle rust e2e-oracle audit difftest e2e-karat	-
20261213T070415Z	ede91dd	oracle	ok	8s
20261213T070415Z	ede91dd	rust	ok	180s
20261213T070415Z	ede91dd	e2e-oracle	ok	180s
20261213T070415Z	ede91dd	difftest:self-check	ok	971s
20261213T070415Z	ede91dd	difftest:oracle-vs-karat	ok	1260s
20261213T070415Z	ede91dd	difftest:roundtrip	ok	14s
20261213T070415Z	ede91dd	difftest:oracle-final	ok	34s
20261213T070415Z	ede91dd	difftest	ok	2280s
20261213T070415Z	ede91dd	e2e-karat	ok	2318s
```

Durasi `e2e-oracle` dan `e2e-karat` diukur dari awal pasangan (`run_pair`), jadi `e2e-karat` 2.318 = `prepare_pair`
38 + menunggu difftest; isi e2e-karat sendiri selesai ±3 menit (mtime `e2e-karat.log` 14.10 vs `rust.log` 14.07 WIB).
`difftest.log` tidak bercap waktu per baris; satu-satunya rincian waktu di dalam tahap adalah baris `Durasi per
direktori` (self-check dan oracle vs Karat) dan `difftest-summary.tsv` (oracle vs Karat saja).

### 3.2 `difftest-summary.tsv` run B (cuplikan) [CI]

```text
ok	1
gate	M4
scenarios	538
seconds	1136.7
dir	desk/realtime	143.827	11
dir	write/delete	85.032	12
dir	write/naming	70.900	26
```

### 3.3 Baris log Karat run C (`target/difftest/karat-serve.log`, port 8022) [CI]

```json
{"timestamp":"2026-12-13T08:07:23.852588Z","level":"INFO","fields":{"message":"request"},"target":"karat_http",
 "span":{"duration_ms":328.526504,"method":"POST","path":"/api/method/login","queries":49,"site":"karat.localhost",
 "status":200,"user":"Administrator","name":"request"},"spans":[]}
```

Agregat seluruh log run C (skrip Python di scratch, membaca `span.duration_ms`): 8.091 request, 368,6 detik waktu
server; `/api/method/login` 503 × 291,9 ms = 146,8 dtk; API lain 6.218 × 18,8 ms = 116,7 dtk; `/socket.io` 616 ×
140,5 ms = 86,5 dtk; logout 523 × 22,0 ms = 11,5 dtk; Desk 41 × 131,6 ms = 5,4 dtk.

### 3.4 Pengukuran pemulihan [U]

```text
$ /usr/bin/time env KARAT_DB=karat_m5r8 KARAT_SITES_DIR=var/sites-karat_m5r8 scripts/karat-env.sh
pulihkan fixtures/snapshot.sql.gz -> DB karat_m5r8
...
WALL 47.79 s
$ ensure_pristine_db karat_m5r8_pristine                      -> WALL 36.57 s
create 0.0076  import(host client) 33.11  drop 8.32          (DB karat_m5r8_tmp)
import via docker exec: 33.90
clone LIKE+INSERT: 18.43 s
full DML reset: 2.378 s (dingin), 0.357 s
checksum all: 0.0245 s / 0.0242 s / 0.0250 s  (337 tabel)
columns 0.027 s, statistics 0.014 s           (sidik skema)
```

Server MariaDB oracle (baca `SHOW VARIABLES`, tanpa mengubah apa pun) [O]: MariaDB 11.8.9,
`innodb_flush_log_at_trx_commit=1`, `innodb_doublewrite=ON`, `innodb_flush_method=O_DIRECT`, `log_bin=OFF`,
`innodb_buffer_pool_size` 128 MiB, `innodb_file_per_table=ON`, `lock_wait_timeout` 86400, `max_connections` 151.
`information_schema` DB pristine: 334 BASE TABLE (331 InnoDB, 3 MyISAM), 3 SEQUENCE, tanpa kolom AUTO_INCREMENT,
0 VIEW, 0 TRIGGER, 0 ROUTINE, 0 EVENT.

### 3.5 Latensi `docker compose exec` [O][U]

```text
docker compose -p karat-oracle exec -T backend true          0.08 0.08 0.08 0.08 0.08 (detik)
docker exec karat-oracle-backend-1 true                       0.05 0.05 0.05
Redis Karat: exec + 14 x redis-cli ping (tiruan JOBS_SCRIPT)  0.12 0.12 0.12
Redis Karat: exec + 1 x redis-cli ping                        0.10 0.10 0.10
```

Probe antrean oracle sendiri (`JOBS_SCRIPT` di `redis-queue` oracle) tidak dijalankan riset ini supaya Redis oracle
tidak disentuh sama sekali; angkanya ditiru dengan jumlah pemanggilan `redis-cli` yang sama di Redis Karat.

### 3.6 Celah MyISAM (DB pribadi `karat_m5r8`) [U]

```text
A: START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY; SELECT COUNT(*) ...
A0 errlog	0        A0 todo	2
B (0,7 dtk kemudian): INSERT `tabError Log` ('research-m5-ci-myisam'); INSERT `tabToDo` ('research-m5-ci-innodb')
A1 errlog	1        A1 todo	2        <- MyISAM terlihat di dalam snapshot, InnoDB tidak
```

Kedua baris uji dihapus lagi sesudahnya.

## 4. Keadaan Karat sekarang untuk area ini

### 4.1 Yang sudah nyata

- `ci.sh full` dengan dua pasangan paralel (K-G2-10 `difftest ‖ e2e-karat`, K-G3-6 `rust ‖ e2e-oracle`), process group
  per tahap, jendela eksklusif oracle, langkah akhir M4-D4 (a), dan uji runner `scripts/ci-parallel-test.sh`.
- Waktu per tahap dan per bagian tahap di `history.tsv` (`difftest:self-check`, `difftest:oracle-vs-karat`,
  `difftest:roundtrip`, `difftest:oracle-final`), durasi badan skenario per direktori di log dan di
  `difftest-summary.tsv` (oracle vs Karat).
- Reset tabel berubah dari DB pristine (`dbdiff::reset_db`) sudah dipakai 35 skenario `isolation: reset` di setiap run
  sejak M3 (H8) tanpa kegagalan reset di tiga run penutupan; mekanisme yang sama menjadi dasar O1.
- Preseden optimasi build tanpa melonggarkan: `[profile.dev.package.karat-difftest]` dan tiga dependency panas
  opt-level 2 (`Cargo.toml:103-118`, M2 S14).

### 4.2 Stub

Tidak ada baris `docs/stubs.md` di area ini (CI dan alat laporan bukan respons Karat). Optimasi di bagian 7 tidak
menghapus, memecah, atau menambah baris stub.

### 4.3 Yang salah, boros, atau belum ada

| # | Temuan | Dampak | Asal |
| --- | --- | --- | --- |
| C1 | Karat di difftest dan E2E adalah build debug; pbkdf2-sha256 29.000 iterasi tanpa optimasi membuat login 292 ms rata-rata | 146,8 dtk di oracle vs Karat run C | [CI] |
| C2 | Pemulihan penuh (`DROP` + impor 334 `CREATE TABLE`) dipakai 5 kali di jalur kritis walaupun reset DML dari pristine 0,4 dtk | ±200 dtk | [U][S] |
| C3 | `prepare_pair` memakai `FORCE=1 karat-env.sh` (salin ulang aset dan source app setiap run, pulihkan `karat_dev`), lalu `e2e-karat.sh` memulihkan `karat_dev` lagi | 37-42 dtk serial | [CI][S] |
| C4 | `wait_oracle_jobs` membayar dua `docker compose exec` + jeda 200 ms setiap panggilan (±750 panggilan per run), dan `db_check` ber-`settle` di langkah yang sama menunggu ulang walaupun tidak ada request baru sejak antrean terbukti idle | ±330 dtk total | [S][E] |
| C5 | Sisi oracle dan Karat dikerjakan berurutan di oracle vs Karat (request, login, reset, snapshot, langkah realtime) | waktu Karat ±370 dtk tidak tumpang tindih dengan oracle | [S][CI] |
| C6 | `END_PAUSE` 200 ms tetap per skenario | 107,6 dtk | [S] |
| C7 | Celah dbdiff MyISAM (bagian 2.4) | kebenaran, bukan waktu | [U] |
| C8 | Tidak ada cap waktu di `difftest.log`; biaya pemulihan, reset, dan tunggu job tidak tercatat terpisah, dan durasi per direktori self-check tidak masuk ringkasan TSV | analisis waktu harus direkonstruksi | [CI] |
| C9 | `reset_db` menolak tabel yang skemanya berubah (jumlah kolom beda membuat `INSERT … SELECT *` gagal) dan himpunan tabel yang berbeda | skenario DDL M5 tidak bisa di-reset (H-C1 customize) | [S] |
| C10 | Probe antrean job hanya untuk oracle; Karat belum punya worker | M5 menambah tunggu job Karat (jobs.md 5.5 butir 2) | [S] |

## 5. Kebutuhan M5

### 5.1 Wajib nyata

| # | Kebutuhan | Acuan |
| --- | --- | --- |
| W1 | `KARAT_MILESTONE=M5 scripts/ci.sh full` ≤ 55 menit (K-M5-60, 19 Des 2026; semula 45 menit) di **ketiga** run penutupan M5 (bukan rata-rata; dinilai terhadap run terlama) dan di gladi G4, tanpa skenario yang dilewati atau perbandingan yang dilonggarkan | K-GATE2-12, M4-D3 (revisi), K-M5-60 (ADR 0009 opsi C), laporan M4 bagian 8 dan 14 butir 12 |
| W2 | Tugas optimasi CI di awal M5 (O1, O2, O3, O7, penempatan tahap baru; bagian 7) dengan bukti tidak melonggarkan (uji negatif per optimasi) | K-GATE2-12 "tanpa mengurangi cakupan"; pola K29/K31 |
| W3 | Reset sadar-skema (`reset_db` menerima tabel yang skemanya berubah: rebuild `CREATE TABLE … LIKE` pristine + `INSERT … SELECT`), satu implementasi untuk H-C1 customize dan untuk pemulihan cepat O1 | acceptance 1 (`SPEC.md:558`), FR-DB-8 (`SPEC.md:290`), NFR-7 (`SPEC.md:466`), customize.md 5.5 H-C1 |
| W4 | Celah dbdiff MyISAM ditutup (bagian 2.4) sebelum skenario Error Log M5 masuk | FR-JOB-2 (`SPEC.md:368`), controller Error Log (`SPEC.md:411`) |
| W5 | Tunggu job Karat (`karat_jobs_idle`, jobs.md 5.5 butir 2) berjalan **serentak** dengan tunggu job oracle, bukan sesudahnya | FR-JOB-1/2; tanpa ini +90-170 dtk [E] |
| W6 | Uji acceptance 5 (backup dua arah) dan acceptance 3 (dua scheduler) ditempatkan di luar jalur kritis: acceptance 5 sebagai tahap baru berpasangan dengan `difftest` (tidak butuh oracle hidup, memakai container sekali pakai dari image oracle seperti `scripts/roundtrip.sh`), acceptance 3 di uji integrasi DB tahap `rust` (DB pribadi, Redis berprefiks uji) | `SPEC.md:560-562`; jobs.md 5.5 butir 5; cli.md |
| W7 | Rincian waktu yang cukup untuk laporan M5 bagian "Waktu CI": baris `history.tsv` baru untuk pemulihan, reset, tunggu job, dan durasi per direktori self-check di ringkasan TSV (C8) | plan M4 bagian 11 butir 4; laporan M4 bagian 8 |
| W8 | Data laporan M5 dikumpulkan per gelombang (5.6) dan alat biaya dipindah ke repo (7.8) | DoD CLAUDE.md "laporan singkat"; plan M4 bagian 11 |
| W9 | NFR-2 diukur ulang di penutupan M5 (`SPEC.md:592` "tiap milestone") dengan titik memori proses baru (5.7) | `SPEC.md:461`, E-20 |

### 5.2 Boleh ditunda

| Butir | Ke | Jangkar | Alasan |
| --- | --- | --- | --- |
| O4 konkurensi sisi A/B di oracle vs Karat | M5 gelombang tengah bila proyeksi G2 > 40 menit; selain itu M7 | `SPEC.md:552-562` tidak memintanya; K-GATE2-12 | Perubahan terbesar di `runner.rs` (4.639 baris); manfaat ±200-280 dtk baru perlu bila O1-O3 tidak cukup |
| O5 penghalang log pengganti `END_PAUSE` | M7 (atau M5 bila O4 tidak cukup) | `SPEC.md:463` (NFR-4 log JSON) | Butuh dukungan Karat (penanda/idle after-commit) dan uji negatif atribusi H5 |
| O6 oracle kedua untuk self-check paralel | Cadangan: hanya bila proyeksi M5 sesudah O1-O4 masih > 45 menit; butuh ADR | ADR 0001, M4-D4 | Mengubah topologi oracle dan memori host bersama layanan produksi |
| `cargo nextest` / paralel antar-biner uji | M7 | NFR-6 `SPEC.md:465` | Tahap `rust` tidak di jalur kritis sesudah O1 (pasangan dibatasi e2e-oracle) |
| Titik bench T11/T12 (Custom Field) | M5 bila fixture v5 memuat DocType ber-Custom Field; selain itu M6 | `SPEC.md:592` | Oracle hidup dilarang DDL, jadi Custom Field harus sudah ada di snapshot |

### 5.3 Baris stub

Tidak ada baris `docs/stubs.md` yang terhapus, terpecah, atau bertambah karena topik ini.

### 5.4 Kebutuhan fixture v5

- Snapshot tetap kecil (v4: 3,0 MB, ±7.630 baris): biaya reset DML sebanding jumlah tabel berubah, bukan ukuran DB,
  tetapi pemulihan penuh cadangan (fallback O1) dan `ensure_pristine_db` (36,6 dtk) tetap sebanding jumlah tabel.
  Setiap DocType baru = +1 `CREATE TABLE` (±0,1 dtk impor).
- `fixtures/verify-v5.sql`, `fixtures/files-v5.sha256`, dan manifest baru `fixtures/pristine-v5.sums` (checksum dan
  sidik skema per tabel DB pristine; dipakai O1 untuk memastikan DB pristine sendiri tidak tercemar).
- Penjaga oracle hidup (`karat-difftest counters`) ditambah jumlah Custom Field, Property Setter, dan sidik skema tabel
  `tabKT*` (customize.md H-C8); biayanya satu query `information_schema` ±30 ms.
- Bila customize memasukkan DocType ber-Custom Field/Property Setter ke fixture v5 (customize.md 5.4), titik bench T11
  memakainya (5.7).
- Tidak ada tabel MyISAM baru dari fixture (DocType Frappe selalu InnoDB kecuali `engine` diset).

### 5.5 Kebutuhan harness (ringkasan lintas topik, dengan biaya waktu)

| Kebutuhan | Pemilik riset | Biaya waktu CI [E] | Catatan desain CI |
| --- | --- | --- | --- |
| Reset sadar-skema (H-C1) | customize | +0,1-0,2 dtk per tabel ber-DDL per sisi | Sama dengan O1; satu fungsi `dbdiff::reset_db` diperluas |
| `db_check` skema (H-C2), `--check` menolak DDL tanpa reset (H-C3) | customize | ±0 | – |
| `scripts/schema-noop.sh` (H-C4, NFR-7) | customize | ±15 dtk | Gabungkan ke container `scripts/roundtrip.sh` yang sudah ada (satu start container, +±5 dtk) |
| Worker Karat di difftest dan E2E, atribusi log worker (H5/H9) | jobs | ±0 (proses tambahan) | `start_karat` menyalakan worker untuk DB yang sama; log worker ikut `DIFFTEST_KARAT_LOG` |
| `karat_jobs_idle` | jobs | +0..170 dtk | Serentak dengan `oracle_jobs_idle` (W5) |
| Uji hitam dua scheduler (acceptance 3) | jobs | ±40 dtk di tahap `rust` | Tahap `rust` tidak di jalur kritis selama ≤ e2e-oracle |
| Backup dua arah (acceptance 5) | cli | ±150-200 dtk | Tahap baru `backup-rt` berpasangan dengan `difftest` (W6) |
| Skenario `isolation: reset` baru ±55 (customize 19, users ±20, jobs ±6, auth ±8, timeline ±2) | semua | ±4-4,5 dtk per skenario reset (self-check 2 reset oracle berurutan + login ulang + 2 tunggu job ±2,8 dtk; oracle vs Karat reset dua sisi + segmen dbdiff penuh ±1,5 dtk) ≈ +220-250 dtk | O1-O4 menurunkan biaya per reset |
| Property password `--property-password N` | auth | ±75 dtk bila 200/1.000 kasus seperti property filter | Jalan di proses karat-difftest yang sama sesudah pemulihan |
| Spec E2E admin ±9 (customize 2, users 2, timeline 2-3, jobs 2, auth 1) | semua | +90-135 dtk di e2e-oracle (berpasangan dengan rust) dan e2e-karat (tersembunyi) | Pasangan `rust ‖ e2e-oracle` naik dari ±191 ke ±260 dtk |
| Celah MyISAM (W4) | ci | ±0 | – |

### 5.6 Data laporan M5 (bagian b)

Pola M4 (plan bagian 11, handoff-keputusan.md) terbukti cukup untuk laporan Gate 2 dan dipertahankan. Yang dicatat:

**Orchestrator, per gelombang dan gerbang** (di `docs/m5/handoff-keputusan.md`, struktur sama dengan M4 bagian 1):

1. ID workflow, ID task, jeda dan resume (batas pemakaian 5 jam, ganti akun), dicocokkan ke transkrip (jam WIB, UTC
   dalam kurung). Baris pertama M5: `wf_ce175b7a-ff8` (riset `riset5:*`, kritik, rencana, review, revisi; ditambah agen
   `catat Gate 2` yang tidak dihitung ke M5 menurut handoff-keputusan M4). Percobaan pertama riset terputus batas
   pemakaian 13 Des sore; journal mencatat 24 entri `started` untuk 15 label (setiap label `riset5:*` dan `catat
   Gate 2` dua kali) saat dokumen ini ditulis.
2. Stempel CI gerbang (`target/ci/history.tsv`), HEAD, dan hasil gerbang flake.
3. Insiden yang memengaruhi kecepatan atau data: batas pemakaian, ganti akun, izin `rm` ditolak, disk root, konflik
   port/DB antar-agen (contoh bagian 2.5), oracle yang dipulihkan di luar jadwal.
4. Keputusan kerja `K-*` dan rujukannya.

**Agen gerbang, per gerbang** (masuk handoff gelombang): tabel pemantauan ambang 3× (baris produksi per tahap vs plan),
**waktu CI per tahap dan per direktori** terhadap anggaran M5 55 menit (K-M5-60; semula 45 menit) (baru di M5:
dihitung di setiap gerbang, bukan hanya penutupan, dengan alat `scripts/report/ci-stats.py`, 7.8), dan biaya sementara
per gelombang (alat biaya, 7.8) supaya aturan 3× terlihat sebelum penutupan.

**Tahap penutupan (S-akhir M5)**: algoritma biaya bench.md 7.7 sampai titik potong commit stempel (usage sekali per
`message.id`, kompaksi per `requestId`, sesi orchestrator dan subagen lepas ikut, harga dibaca ulang dari skill
`claude-api` saat laporan), tabel per milestone M0-M5 dan per gelombang M5, keluaran (commit, baris produksi/uji,
skenario per direktori, uji Rust, spec), CI (jumlah run, lulus/gagal per penyebab, median/maks per tahap, tiga run
penutupan), mutu (temuan review per gerbang, nondeterminisme), NFR-2 (5.7), deviasi/errata/stub, perbandingan
perkiraan (proyeksi M5 5,1-10,1 H dari laporan M4 bagian 3.4 dan plan M5 bagian ukuran), "perkiraan ekor".

Aturan tetap: transkrip tidak disalin ke repo; yang masuk repo hanya angka agregat dan nama label/ID workflow.

### 5.7 NFR M5 (bagian c)

Dampak M5 terhadap NFR-2 dan memori [S][E]:

| Perubahan M5 | Jalur yang terdampak | Dampak pada titik T1-T10 | Usulan pengukuran |
| --- | --- | --- | --- |
| Custom Field/Property Setter digabung ke meta (`get_meta` menerapkan kustomisasi) | pembangunan meta (sekali per proses, lalu L1) | ±0 pada steady state (L1 hangat); cold start dan invalidasi sesudah DDL lebih mahal | T11 `getdoc` DocType ber-Custom Field (c = 1 dan 8), T12 `GET /api/resource` dengan kolom custom di `fields`; butuh fixture v5 (5.4) karena oracle hidup tidak boleh DDL |
| Invalidasi meta sesudah DDL (FR-META-3, `clear_cache(doctype)` dan bus Redis) | semua proses Karat | tidak terukur T1-T10 (bench tanpa DDL) | Uji kebocoran memori: 50 siklus tambah/hapus Custom Field di Karat pribadi, VmRSS sebelum/sesudah (titik M5d) |
| `enqueue_after_commit` pada tulisan (Version, notifikasi, `create_contact`, dsb.) | jalur tulis (+1 `RPUSH` Redis per job, ±0,1-0,3 ms) | tidak ada (T1-T10 baca saja) | Opsional T13 insert dokumen c = 8 (bukan kriteria NFR-2) |
| Worker dan scheduler sebagai proses (`karat worker`, `karat schedule`, `karat dev`) | proses baru | – | NFR-2 "memori idle < 150 MB **per proses**": titik M5a VmRSS `karat worker` idle, M5b `karat schedule` idle, M5c `karat dev` idle (web + worker + scheduler satu proses, FR-CLI-5) |
| Scheduler tick (baca SJT + kunci Redis tiap tick) | proses scheduler | tidak ada pada proses web | M5b sekaligus CPU idle scheduler (`/proc/<pid>/stat` selama 60 dtk) |

Titik bench baru: T11, T12 (bila fixture v5 memungkinkan), M5a-M5d; T1-T10 dan kriteria E-20 tetap. Protokol
`scripts/bench.sh` tetap (O/K/O/K/O/K, binary release di `/mnt`); M5a-M5c butuh flag baru untuk menyalakan proses
worker/scheduler release dari target `/mnt` yang sama.

## 6. Jebakan, kasus tepi, dan opsi yang melonggarkan

### 6.1 Jebakan optimasi

1. **Reset DML menggantikan impor (O1) hanya sah bila objek di luar isi tabel sama.** Diperiksa di snapshot v4 [U]:
   tidak ada kolom AUTO_INCREMENT (counter tabel tidak ikut `CHECKSUM TABLE`), 0 VIEW/TRIGGER/ROUTINE/EVENT, charset
   dan collation DB tidak berubah karena DB tidak di-DROP. Sequence sudah ditangani `ALTER SEQUENCE … RESTART`.
   Pemeriksa wajib gagal (lalu jatuh ke pemulihan penuh) bila: ada tabel di luar pristine, ada tabel pristine yang
   hilang, sidik skema tabel berubah di luar daftar yang boleh di-rebuild, ada objek non-tabel, atau checksum sesudah
   reset masih beda. Fixture v5 wajib dicek ulang dengan query yang sama.
2. **DB pristine menjadi titik tunggal.** Bila `karat_pristine` tercemar, setiap reset menyalin cemaran itu (sudah benar
   untuk 35 skenario reset sekarang, tetapi O1 memperluasnya ke semua pemulihan). Pagar: manifest
   `fixtures/pristine-v<n>.sums` (checksum + sidik skema per tabel, dibuat `ensure_pristine_db` saat membangun) dicek
   di awal setiap run (±50 ms) dan di `finalize_oracle`; tidak cocok = bangun ulang pristine dari snapshot (36 dtk).
3. **MyISAM tidak transaksional.** Reset `tabError Log`, `tabData Import Log`, `__global_search` tidak atomik terhadap
   pembaca lain; aman karena reset hanya di jendela eksklusif (oracle) atau DB pribadi (Karat).
4. **Kunci dan transaksi menggantung di oracle.** `DELETE` menunggu row lock dan rebuild DDL menunggu MDL dari koneksi
   oracle yang tidur dengan transaksi terbuka (`docs/m4/handoff-s01.md` catatan 1). `kill_idle_trx` tetap dipanggil
   sebelum reset; `lock_wait_timeout` sesi reset dibatasi seperti `ORACLE_DROP_WAIT`.
5. **Cache oracle sesudah reset.** `FLUSHALL` `redis-cache` oracle tetap dijalankan (sama dengan `restore_oracle` dan
   reset skenario sekarang); `ClientCache` worker ikut lewat `CLIENT TRACKING`.
6. **Memo "antrean idle" (O3) hanya sah sampai request berikutnya.** Setiap request HTTP ke sisi oracle, login, logout,
   reset, dan langkah realtime membatalkan memo. Job yang memicu job lain tidak mungkin muncul sesudah idle (idle =
   antrean kosong dan `rq:wip:*` kosong pada dua bacaan berjarak 200 ms). Jeda 200 ms tidak diperpendek (perlombaan
   `BLPOP` RQ 2.x, `oracle_jobs.rs` `JOBS_IDLE_GAP`).
7. **Probe persisten (O3) harus tetap baca saja.** Pakai `EVAL_RO` (Redis 7.2 di container `redis-queue` oracle) agar
   skrip tidak bisa menulis; bila proses `redis-cli` persisten mati atau macet > `DOCKER_TIMEOUT`, jatuh ke probe lama.
8. **O2 tidak boleh mengubah semantik.** `opt-level` saja; `debug-assertions` dan `overflow-checks` crate workspace tetap
   aktif. Hash pbkdf2 identik di semua opt-level (diuji: keluaran `8f0f…` sama di 243 ms, 110 ms, 68 ms, 19 ms, 18 ms).
   Generik `pbkdf2_hmac::<Sha256>` diinstansiasi di crate pemanggil (`karat-auth/src/password.rs:49,72`), jadi
   opt-level dependency kripto saja hanya memberi 109,6 ms; `karat-auth` ikut opt-level 2 untuk 17,9 ms [U].
9. **Konkurensi A/B (O4) hanya untuk oracle vs Karat.** Self-check memakai satu oracle untuk kedua sisi, jadi tetap
   berurutan (`run_sequential` untuk reset). Koneksi admin reset per sisi (sekarang satu `self.admin` bersama). Atribusi
   H5 tetap per langkah karena batas langkah tetap serial; hanya isi langkah yang serentak. Perebutan CPU oracle dan
   Karat bisa menggeser waktu langkah realtime `within_ms`: aturan K-G2-10 berlaku (tidak memendekkan jeda, hanya
   menjalankan serentak; ukur ulang flake dengan gerbang flake `--repeat 3`).
10. **Tunggu job Karat (W5)** harus memakai prefix DB sendiri (`<db>|karat:jobs:*`) dan Redis Karat saja; agen paralel
    tidak boleh saling menunggu antrean.
11. **Angka waktu bising.** Host dipakai Postiz, n8n, dtamu, dan agen lain: tiga run penutupan M4 berbeda 236 dtk
    (2.353-2.589). Anggaran dinilai terhadap run terlama dari tiga run penutupan; laporan memuat median dan maks.
12. **RAM host.** 15 GB, ±6 GB tersedia saat riset; M5 menambah proses worker Karat di difftest dan e2e-karat (Karat release
    100-190 MB per proses menurut laporan M4 bagian 5; build debug lebih besar). O6 menambah ±1,5-2 GB (stack oracle kedua) di host yang sama dengan
    Postiz, n8n, dan dtamu: alasan utama O6 cadangan.
13. **Disk root.** Tidak ada optimasi yang menambah artefak di disk root. O2 menambah ±beberapa MB objek di
    `target/debug` (/home). O6 (cadangan) menambah volume Docker oracle kedua di disk root (±1-2 GB): salah satu
    alasan menundanya.
14. **Celah MyISAM juga menyentuh skenario lama.** Skenario M3/M4 yang menulis Error Log (mis.
    `write/bulk/submit_error_log`) hanya dibandingkan di segmen dbdiff penuh; sesudah W4 dbdiff skenario ikut
    membandingkannya dengan aturan `tabError Log` yang sudah ada (DEV-37), dan bisa memunculkan selisih yang selama ini
    tidak terlihat. Itu bukan pelonggaran: perbandingannya baru benar-benar terjadi per skenario.

### 6.2 Opsi yang ditimbang dan ditolak karena melonggarkan

| Opsi | Hemat [E] | Kenapa melonggarkan |
| --- | --- | --- |
| Self-check hanya untuk skenario yang berubah sejak run lulus terakhir | ±800 dtk per run | Perubahan normalizer/runner/aturan dbdiff memengaruhi semua skenario; nondeterminisme oracle yang bergantung waktu (batas hari/minggu, awalan nama hash per jendela K29, `${uniq}`) hanya muncul di sebagian run, dan self-check satu-satunya pemisah "skenario tidak deterministik" dari "Karat salah". Juga tidak membantu anggaran: K-GATE2-12 menilai run gerbang, dan run gerbang tetap wajib self-check penuh |
| Memperpendek `DEFAULT_SUBSCRIBE_GAP_MS`/`DEFAULT_QUIET_MS` atau `within_ms` tanpa bukti latensi | ±40-70 dtk | Dilarang K-G2-10 tanpa bukti latensi kedua sisi dan uji negatif event terlambat |
| Mengurangi kasus property (200/1.000) | ±20-40 dtk | Mengurangi cakupan acceptance M2 |
| Melewati dbdiff penuh per segmen sebelum reset | ±50 dtk | Segmen menangkap tulisan di luar jendela skenario (job sesudah teardown, login/logout) |
| Uji paralel P2-P4 dilewati | ±10 dtk | Kecil dan mengurangi cakupan H9 |
| Memperpendek `JOBS_IDLE_GAP` 200 ms | ±75 dtk | Perlombaan RQ `BLPOP` → `rq:wip` belum diukur; tanpa bukti sama dengan melonggarkan |
| Berbagi sesi login antar-skenario user yang sama | ±100-150 dtk (login oracle dan Karat per skenario) | Setiap skenario mulai dari sesi baru (CSRF, cache `user_settings`, `tabSessions`/Activity Log di jendela dbdiff); berbagi sesi mengubah isolasi skenario |

## 7. Usulan desain

### 7.1 Daftar optimasi dan proyeksi

Semua penghematan dalam detik dinding per run `full`; "M4" = dihitung atas suite penutupan M4, "M5" = atas suite M5
yang diproyeksikan (5.5). Status: **wajib** = dikerjakan di awal M5 (W2), **bersyarat** = dikerjakan bila proyeksi
gerbang melewati ambang, **cadangan** = butuh ADR dan keputusan user.

| ID | Optimasi | Hemat M4 [E] | Hemat M5 [E] | Risiko | Status |
| --- | --- | --- | --- | --- | --- |
| O1 | Pemulihan cepat sadar-skema dari DB pristine (menggantikan impor penuh di `restore_oracle`/`restore_karat_db`, dengan cadangan impor penuh) | 170-190 (+35 di pasangan rust/e2e-oracle) | 170-210 | rendah; pagar manifest pristine (6.1 butir 1-2) | wajib (satu implementasi dengan H-C1) |
| O2 | Dependency kripto opt-level 3 + `karat-auth` opt-level 2 di `[profile.dev]` | ±110 (503 login × ±220 ms) | ±150 | sangat rendah | wajib |
| O3 | Probe antrean oracle persisten (`EVAL_RO` lewat satu `redis-cli` yang tetap hidup) + memo idle sampai request berikutnya | ±150-180 (±750 tunggu × ±0,24 dtk) | 200-340 | rendah | wajib |
| O7 | `prepare_pair` tanpa salin ulang aset bila penanda tag cocok, DB `karat_dev` lewat O1, tanpa pemulihan ganda | 30-35 | 30-35 | rendah | wajib |
| O8 | Tahap baru di luar jalur kritis: `backup-rt` (acceptance 5) berpasangan dengan `difftest`; acceptance 3 di tahap `rust` | – | menghindari +150-200 | sedang (perebutan CPU tiga tahap) | wajib (W6) |
| W5 | Tunggu job Karat serentak dengan tunggu job oracle | – | menghindari +90-170 | rendah | wajib |
| O4 | Konkurensi sisi A/B di oracle vs Karat (request, login, reset, snapshot, realtime) | 200-260 sesudah O2 | 250-330 | sedang (perebutan CPU, realtime) | bersyarat: proyeksi G2 > 40 menit |
| O2b | Profil Cargo `ciopt` (opt-level 2, `debug-assertions`/`overflow-checks` tetap aktif) untuk binary Karat difftest/e2e-karat, dibangun selama self-check | 60-90 sesudah O2 | 70-110 | sedang (waktu build, disk, nama profil) | bersyarat |
| O5 | Penghalang log pengganti `END_PAUSE` | 100-108 | ±128 | sedang (atribusi H5) | dikerjakan G3-fix-h (K-M5-58, 7.5b); terukur hemat 62,7-65,4 dtk per 298 skenario `read/` |
| O6 | Oracle kedua (compose proyek lain, image sama) untuk self-check, paralel dengan oracle vs Karat | 800-950 | 900-1.100 | tinggi (RAM 1,5-2 GB, disk root, topologi oracle) | cadangan, ADR |

Proyeksi waktu `full` M5 [E] (detik; suite M5 dari 5.5; ±10% karena derau host):

| Langkah | Total | Menit |
| --- | --- | --- |
| M4 sekarang (rata-rata tiga run penutupan) | 2.484 | 41,4 |
| M5 tanpa optimasi, W5 dan W6 sudah dipenuhi (oracle 8, `rust ‖ e2e-oracle` ±260, audit 3, `prepare_pair` 39, self-check ±1.335, oracle vs Karat ±1.605, roundtrip + schema-noop ±20, oracle-final 34) | ±3.305 | ±55,1 |
| M5 tanpa optimasi, W5 berurutan dan acceptance 5 serial | ±3.650 | ±60,8 |
| + O1 | ±3.135 | ±52,3 |
| + O2 | ±2.985 | ±49,8 |
| + O3 (nilai tengah −250) | ±2.735 | ±45,6 |
| + O7 | ±2.700 | **±45,0** (rentang 43-48) |
| + O4 | ±2.450 | **±40,8** |
| + O2b | ±2.370 | ±39,5 |
| + O5 | ±2.240 | ±37,3 |
| + O6 (cadangan, bukan rekomendasi) | ±1.350-1.650 | ±22-28 |

Rekomendasi: kerjakan set wajib (O1, O2, O3, O7, O8, W5) di gelombang pertama M5 dan ukur di G1; set wajib saja
diproyeksikan **di tepi anggaran** (43-48 menit), jadi O4 direncanakan sejak awal sebagai tahap bersyarat dengan ambang
"proyeksi G2 > 40 menit" (sisa 5 menit untuk derau host dan pertumbuhan skenario sesudah G2). O6 hanya bila sesudah O4
proyeksi masih > 45 menit.

### 7.2 O1: pemulihan cepat sadar-skema

- `crates/karat-difftest/src/dbdiff.rs`: `reset_db` dipecah menjadi `plan_reset(now, pristine) -> Vec<TableAction>`
  (fungsi murni; aksi `Skip`, `Dml`, `Rebuild`, `Sequence`, `Fail(alasan)`) dan eksekutor. Sidik skema per tabel dari
  `information_schema.COLUMNS` (nama, tipe, nullable, default, key, extra, urutan, collation) dan `STATISTICS`
  (index, non_unique, urutan, kolom, sub_part), engine dan row format dari `TABLES`. Tabel ber-sidik beda: `DROP TABLE`
  + `CREATE TABLE … LIKE <pristine>` + `INSERT … SELECT` (DDL meng-commit implisit, jadi rebuild di luar transaksi DML).
  Tabel di luar pristine, tabel hilang, atau objek non-tabel: `Fail` (DocType baru = M6). Sesudah eksekusi: checksum
  dan sidik semua tabel = pristine, atau error.
- Subperintah `karat-difftest reset-db --target <db> [--pristine <db>] [--verify-only] [--manifest <file>]` (koneksi
  root dari `DIFFTEST_ADMIN_DB`/`--oracle-db`, nama DB divalidasi seperti `_check_db_name`), dipakai skrip shell.
- `scripts/harness.sh`: `restore_oracle` = `kill_idle_trx` → `karat-difftest reset-db --target <db oracle>` →
  bila gagal: pemulihan penuh lama dan baris `history.tsv` `restore:cadangan <alasan>` → `reset_oracle_files` →
  `flush_oracle_cache`. `restore_karat_db` sama untuk DB Karat yang sudah ada (DB baru tetap lewat `karat-env.sh`).
  `ensure_pristine_db` menulis manifest checksum + sidik (`fixtures/pristine-v4.sums` dibangkitkan dan di-commit sekali;
  pemeriksaan di awal run membandingkan DB pristine dengan manifest).
- `scripts/ci.sh: finalize_oracle`: tambah `reset-db --verify-only` (sidik dan checksum DB oracle = pristine) di
  samping `verify-v4.sql`, counter, dan sha256 berkas. Ini lebih kuat dari sekarang (sekarang yang dibuktikan hanya
  "impor berjalan" + 92 cek `verify-v4.sql`).
- Bukti tidak melonggarkan: uji unit `plan_reset` (tabel sama, isi beda, skema beda, tabel ekstra, tabel hilang,
  sequence); uji integrasi `crates/karat-difftest/tests/dbdiff_db.rs` di DB pribadi (sisip baris, `ALTER TABLE ADD
  COLUMN`, tabel ekstra → dua yang pertama pulih, yang ketiga gagal dan memicu cadangan); uji mutasi (lewati satu tabel
  saat DML → `--verify-only` gagal).

### 7.3 O2 dan O2b: build Karat untuk difftest

- `Cargo.toml` (pola komentar `:103-107`): `[profile.dev.package.<p>] opt-level = 3` untuk `sha2`, `hmac`, `pbkdf2`,
  `digest`, `block-buffer`, `crypto-common`, `hybrid-array`, `cpufeatures`, `typenum`, dan
  `[profile.dev.package.karat-auth] opt-level = 2` (instansiasi generik `pbkdf2_hmac::<Sha256>` di
  `karat-auth/src/password.rs:49,72`). `cargo check` (NFR-6) tidak terdampak karena tanpa codegen; build `karat-auth`
  sedikit lebih lama, diukur saat implementasi. Efek samping baik: uji `auth_db.rs` (11,7 dtk di run B) dan uji lain yang
  login ikut lebih cepat.
- O2b (bersyarat): profil `[profile.ciopt]` `inherits = "dev"`, `opt-level = 2`, `debug-assertions = true`,
  `overflow-checks = true`. **Jangan beri nama `ci` atau `difftest`**: Cargo menaruh keluaran profil di
  `target/<nama>/`, yang bertabrakan dengan log CI `target/ci/` dan log serve `target/difftest/`. Dibangun dengan
  `nice -n 19 cargo build --profile ciopt -j 4 -p karat-cli` di latar belakang selama self-check (self-check tidak
  memakai Karat), lalu `KARAT_BIN=target/ciopt/karat` untuk oracle vs Karat dan e2e-karat; gagal build = gagal tahap.
  `scripts/prune-target.sh` (M4-D24) ikut memangkas `target/ciopt`.
- **Terpasang dan diukur ulang (G2-fix-c, 18 Des 2026) [U]**. Dipasang seperti di atas dengan dua beda: `-j` bawaan
  `CARGO_BUILD_JOBS` lalu 2 (`KARAT_CIOPT_JOBS`, catatan memori host), dan e2e-karat tetap `target/debug/karat`
  (tahap latar yang mulai bersamaan dengan self-check, sebelum build ciopt selesai). Rincian dan stamp basi:
  `docs/difftest.md` "Binary Karat profil `ciopt`". Build `-j 2` di server ini (8 CPU): dingin 636 dtk dinding /
  1.243 dtk CPU, RSS rustc maks 1,5 GB, `target/ciopt` 1,4 GB; ulang sesudah `karat-core` berubah 473 dtk dinding /
  931 dtk CPU; keduanya di bawah self-check ±1.045 dtk. Ukuran ulang OE vs Karat pribadi (OE `g2-fix-c`, O4 sisi
  serentak, Karat pool 4, binary dari tree yang sama; run kedua = cache hangat):

  | Subset | Request Karat | Jumlah durasi request Karat debug -> ciopt | Dinding debug -> ciopt |
  | --- | --- | --- | --- |
  | `read/perm`, `read/filter*`, `read/perm_manager` (94 skenario) | 1.023 | 19,9 -> 14,5 dtk (-27%) | 47,7 -> 47,5 dtk |
  | `read/meta`, `read/rest_v2`, `read/reportview`, `read/fields`, `read/client` (62) | 1.421 | 14,6 -> 9,5 dtk (-35%) | 43,6 -> 41,4 dtk |
  | `write/validate` (23) | 272 | 12,3 -> 7,0 dtk (-43%) | 47,7 -> 47,7/49,6 dtk |

  Bacaan: opt-level 2 memotong waktu sisi Karat 27-43%, tetapi sejak O4 (sisi A/B serentak) dinding langkah = sisi
  yang lebih lambat, dan pada subset ini sisi oracle (OE) yang lebih lambat, sehingga dinding hampir tidak berubah
  (0-5%). Proyeksi 7.1 (-70..-110 dtk) dihitung dengan model berurutan sebelum O4; penghematan nyata di `full`
  kemungkinan jauh lebih kecil, dan build ciopt merebut 2 CPU selama self-check. Angka resmi: G3 (run `full` dengan
  `KARAT_CI_PROFILE=ciopt` bawaan dibanding `KARAT_CI_PROFILE=dev`); bila selisihnya tidak berarti, kembali ke `dev`
  cukup dengan mengganti bawaan `ci.sh:ci_profile_init` (keputusan ORCH/G3).

### 7.4 O3: tunggu job oracle lebih murah

- `crates/karat-difftest/src/oracle_jobs.rs`: `JobsProbe::Persistent` menjalankan sekali `docker compose -p <proyek>
  exec -T redis-queue redis-cli` dengan stdin/stdout pipa, lalu per probe mengirim `EVAL_RO "<lua>" 0` (SCAN
  `rq:queue:*` + `LLEN` untuk list, SCAN `rq:wip:*` + `ZCARD` untuk zset; hanya perintah baca, dipaksa oleh `EVAL_RO`)
  dan membaca satu baris angka. Batas waktu `DOCKER_TIMEOUT`; proses mati/macet → kembali ke `JobsProbe::Docker` lama
  dan dicatat. `wait_idle` dan `JOBS_IDLE_GAP` tidak berubah.
- `runner.rs`: `jobs_idle_valid: bool` diset sesudah `wait_idle` sukses dan dibatalkan oleh setiap `send` ke sisi
  oracle, login/logout, reset, dan langkah realtime; `wait_oracle_jobs` langsung kembali bila masih sah.
- W5: `karat_jobs_idle` (topik jobs) dijalankan dengan `tokio::join!` bersama tunggu oracle; keduanya wajib sukses.
- Uji: probe tiruan yang menghitung panggilan (memo menghemat panggilan kedua di langkah yang sama; request di antara
  keduanya memaksa probe ulang), job tiruan yang muncul sesudah idle tetap ditunggu, proses persisten tiruan yang macet
  jatuh ke probe lama; skenario lama `write/harness/settle_job` tetap lulus di self-check gerbang.

### 7.5 O4: konkurensi sisi A/B (bersyarat)

- `run_scenario`/`run_step_inner`: bila `!self.cfg.self_check`, request kedua sisi dibangun lalu dikirim dengan
  `tokio::join!(exchange(A), exchange(B))`; reset kedua sisi serentak dengan dua koneksi admin (`self.admin` menjadi
  per sisi); login, snapshot dbdiff, `dbdiff_end`, dan logout teardown serentak. Self-check tetap berurutan.
- H5: offset log dicatat sebelum dan sesudah langkah seperti sekarang (batas langkah tetap serial).
- Flag `--serial-sides` (env `DIFFTEST_SERIAL_SIDES=1`) untuk kembali ke perilaku lama, dicatat di `history.tsv`
  (pola `CI_SERIAL`).
- Uji: server palsu yang menahan request sisi A sampai request sisi B tiba (membuktikan serentak); korpus replay
  (`self.replay`) yang hasil perbandingannya identik antara mode serentak dan berurutan; gerbang flake `--repeat 3`
  untuk `desk/realtime` dan `desk/limited` sebelum dipakai di gerbang.

### 7.5b O5: penghalang log pengganti `END_PAUSE` (G3-fix-h, K-M5-58)

Dikerjakan tahap G3-fix-h (K-M5-47, K-M5-58; ADR 0009 "Usulan O5" dan "Pengukuran O5"; rinci di docs/difftest.md
"Penghalang log H5 (O5)"). Bukan pengganti O6: K-M5-60 memilih opsi C (anggaran gerbang M5 55 menit), O5 dikerjakan
sebagai margin.

- Karat: `crates/karat-http/src/log_barrier.rs` + satu hunk `pipeline::handle`. Request ber-header
  `X-Karat-Log-Barrier` (hanya bila `karat serve` ber-env `KARAT_LOG_BARRIER=1`, diset `scripts/difftest.sh`) menunggu
  task terdaftar `karat_http::tasks` lain selesai (≤ 30 dtk) lalu menulis baris log `penghalang log` ber-id sebelum
  dijawab. Tidak terlihat dari API dan tidak mengubah perilaku tanpa env.
- Harness: `Runner::log_barrier` (`runner.rs`) mengirim penanda ke sisi Karat di akhir skenario, mencari barisnya di
  ekor log, lalu membaca antrean job Karat sekali (tunggu idle biasa hanya bila tidak nol; memo O3 dihormati). Penanda
  yang gagal = `GAGAL D4-LOG` tegas di langkah terakhir (gerbang ≥ M4, skenario bergerbang) lalu jatuh ke
  `END_PAUSE`. Skenario ber-langkah realtime tetap ditambah `END_PAUSE` (handler socket.io tidak terdaftar di
  `tasks`). Jalan kembali: `DIFFTEST_LOG_BARRIER=0`.
- H5 dan H9 tidak dilonggarkan: atribusi per langkah tidak berubah, baris yang dulu datang sesudah 200 ms kini juga
  tertangkap di skenario pemicunya (uji negatif `runner::tests::o5_baris_d4_terlambat_milik_skenario_pemicu`), dan
  skenario tanpa penanda gagal tegas (`o5_tanpa_penanda_gagal_tegas`). H9 (`e2e-karat.sh`, grep log utuh) tidak
  disentuh.
- Ukuran (OE `g3-fix-h` vs Karat pribadi debug, `--milestone M5 --only read/`, 298 skenario, status dan baris D-4
  identik di kedua mode): `END_PAUSE` 59,6 dtk diganti penghalang 1,2-1,3 dtk (±4 ms per skenario); badan run
  192,8/194,6 dtk -> 130,1/129,2 dtk (dua putaran, urutan mode dibalik di putaran kedua), hemat **62,7-65,4 dtk** per
  298 skenario. Proyeksi run `full` gerbang (oracle vs Karat ±659 skenario, `END_PAUSE` 131,8 dtk di G3): hemat
  ±120-128 dtk (sisa: penanda ±3 dtk dan `END_PAUSE` skenario realtime). Angka otoritatif diukur G4 (`ci-stats.py`,
  kunci TSV `end_pause_seconds`, `log_barrier_count`, `log_barrier_seconds`, `log_barrier_failures`).

### 7.6 W4: celah MyISAM

- `dbdiff.rs: Snapshot::begin`: baca engine per tabel (`information_schema.TABLES`), dan untuk tabel non-InnoDB ambil
  isi "sebelum" saat `begin` (seperti `seq_rows`). `checksum_all` tidak berubah.
- Uji integrasi `tests/dbdiff_db.rs`: sisip ke `tabError Log` di antara `begin` dan `finish` → selisih memuat baris itu
  (dengan kode lama: selisih kosong, uji gagal = mutasi tertangkap).
- Skenario: tidak perlu skenario harness baru; skenario Error Log topik jobs (`write/jobs/*`) dan 5xx tiruan oracle yang
  menulis Error Log menjadi cakupannya. Aturan `scenarios/write/dbdiff.yaml` untuk kolom acak Error Log (`trace_id`,
  traceback) ditulis bersama topik jobs (DEV J6 di `users.md`/`jobs.md`).

### 7.7 Rincian waktu untuk laporan (W7) dan penempatan tahap (O7, O8)

- `karat-difftest`: ringkasan TSV ditulis juga untuk self-check (`DIFFTEST_SUMMARY_OUT` kedua), dengan kunci baru
  `reset_count`, `reset_seconds`, `jobs_wait_count`, `jobs_wait_seconds`, `end_pause_seconds`, `full_dbdiff_seconds`,
  `property_seconds`; baris skenario di log diberi durasi (`=> LULUS (2,3 dtk)`).
- `scripts/ci.sh`: baris `history.tsv` `difftest:restore-oracle`, `difftest:restore-karat` (detik dan cara: `reset`
  atau `cadangan`), dan baris ringkasan di atas; `prepare:e2e-karat` sebagai baris sendiri (sekarang hanya terlihat
  sebagai selisih).
- O7: `prepare_pair` memanggil `karat-env.sh` tanpa `FORCE` (penanda tag aset/app tetap memaksa salin bila berubah)
  lalu `reset-db` untuk `karat_dev`; `e2e-karat.sh` dengan `E2E_KARAT_FORCE=0` tetap memulihkan lewat O1 (murah).
- O8: `run_pair` digeneralisasi menjadi satu tahap latar depan + N tahap latar belakang (`difftest` ‖ `e2e-karat` ‖
  `backup-rt`), log dan status terpisah, kegagalan salah satu menggagalkan CI; uji di `scripts/ci-parallel-test.sh`.
  `backup-rt` memakai DB pribadi dan container sekali pakai (pola `scripts/roundtrip.sh`, `--network host`, Redis
  sementara), tidak menyentuh oracle hidup, jadi tidak memegang jendela.

### 7.8 Alat laporan (bagian b)

Rekomendasi: **pindahkan alat biaya dan baris ke repo** sebagai `scripts/report/cost.py` dan `scripts/report/loc.py`,
ditambah `scripts/report/ci-stats.py` baru. Alasan:

1. Scratch tidak tahan lama: catatan lingkungan menyebut scratch bisa terhapus saat reboot, dan daftar tindakan manual
   K-G4-6 (laporan M4 bagian 12) memasukkan `m4-s18` dan `m4-s18b` untuk dihapus. Bila dihapus sebelum penutupan M5,
   algoritma harus ditulis ulang dari handoff-s18.
2. Laporan M4 menghitung ulang M0-M3 dengan skrip yang sama (selisih ≤ 0,01 jam); konsistensi antar-milestone butuh
   alat yang sama dan berversi.
3. Aturan "transkrip tidak disalin ke repo" tetap terpenuhi: alat hanya membaca transkrip di `~/.claude/projects/...`
   saat dijalankan dan menulis agregat ke `target/report/` (di-gitignore); yang masuk dokumen hanya angka.

Perubahan saat memindah:

- Hapus nilai lokal yang tertanam (`SESSION`, `PROJ`, `REPO`, batas `M3_M4`): diberikan lewat argumen/env
  (`--session`, `--projects-dir`, `--boundary`), karena repo saat ini terbaca publik (Gate 2 butir 15).
- Peta workflow → milestone dibaca dari tabel di repo (`docs/m5/workflows.tsv`, diisi orchestrator di setiap
  gelombang; baris M0-M4 dari `docs/m4/handoff-keputusan.md` bagian 1-2), bukan kamus di kode.
- Harga dari berkas `--prices <tsv>` yang diisi tahap penutupan dari skill `claude-api` saat laporan (tanggal dan
  sumber di kepala berkas), bukan tabel di kode.
- Uji `scripts/report/test-cost.sh` dengan JSONL sintetis buatan tangan (bukan transkrip): dedupe `message.id`,
  kompaksi per `requestId`, titik potong, gabungan interval jam aktif.
- `ci-stats.py`: dari `target/ci/history.tsv` dan `target/ci/<stamp>/difftest-summary.tsv`, cetak jumlah run per
  milestone, lulus/gagal per tahap, median/maks per tahap dan per direktori, dan proyeksi terhadap anggaran (M5: 55
  menit = 3.300 dtk, K-M5-60; semula 45 menit);
  dipakai agen gerbang (5.6) dan laporan.

### 7.9 Bench M5 (bagian c)

- `scripts/bench.sh`: titik T11/T12 bila fixture v5 memuat DocType ber-Custom Field; mode memori `--mem` untuk M5a
  (`karat worker` idle), M5b (`karat schedule` idle, ditambah CPU idle 60 dtk), M5c (`karat dev` idle), dari target
  release `/mnt` yang sama; M5d (siklus 50× tambah/hapus Custom Field, VmRSS proses web sebelum/sesudah) hanya di
  Karat pribadi, tidak di oracle.
- Putusan NFR-2 M5 memakai kriteria E-20 yang sama; titik memori baru dinilai terhadap "< 150 MB per proses".

### 7.10 Skenario difftest, E2E, dan uji unit topik ini

| Jenis | Nama | Isi | Isolasi |
| --- | --- | --- | --- |
| Uji integrasi | `crates/karat-difftest/tests/dbdiff_db.rs` (tambahan) | reset sadar-skema (sisip, ADD COLUMN, tabel ekstra), manifest pristine, snapshot MyISAM | DB pribadi |
| Uji unit | `dbdiff.rs` | `plan_reset` 6 kasus, sidik skema stabil terhadap urutan baris `information_schema` | – |
| Uji unit | `oracle_jobs.rs`, `runner.rs` | probe persisten (parse, macet, cadangan), memo idle, konkurensi A/B (bersyarat) | – |
| Uji runner | `scripts/ci-parallel-test.sh` | pasangan tiga tahap, baris `restore:cadangan`, kunci `history.tsv` baru | – |
| Uji alat | `scripts/report/test-cost.sh` | JSONL sintetis | – |
| Skenario | (tidak ada yang baru dari topik ini) | Skenario DDL customize (`write/customize/*`, `isolation: reset`) menjadi bukti O1 di sisi skema; skenario Error Log topik jobs menjadi bukti W4 | – |
| E2E | (tidak ada) | Durasi spec admin baru diukur untuk anggaran pasangan `rust ‖ e2e-oracle` | – |

### 7.11 Catatan gerbang G4 (gelombang 4)

- Penghalang log O5 (G3-fix-h `3ca8ca3`): kunci ringkasan `log_barrier_count`, `log_barrier_seconds`,
  `log_barrier_failures` kini ikut baris `difftest:rincian` di `target/ci/history.tsv` sebagai
  `log_barrier=<n>x/<detik>s/<gagal>gagal` (hanya bila ringkasan memuatnya; G4, K-M5-61 e; uji
  `scripts/ci-parallel-test.sh` kasus 8h). `end_pause=` tetap dicetak (sisa jeda skenario realtime).
- Uji DB `karat-doc` `scheduled_job_type::tests::*_db` (`next_execution_dari_snapshot_db`, `validate_seperti_oracle_db`,
  `skip_next_execution_menyimpan_cron_map_db`, `execute_dan_run_scheduled_job_db`) mengandaikan `last_execution`
  Scheduled Job Type sama dengan snapshot v5. DB yang pernah dilayani `karat worker`/`karat schedule` (scheduler
  menulis `last_execution`, `utils/scheduler.py:enqueue_events_for_site` -> `ScheduledJobType.enqueue`) membuatnya
  gagal; ini bukan regresi. Jalankan di DB yang baru dipulihkan (`FORCE=1 scripts/karat-env.sh`, atau `karat_citest`
  yang dipulihkan `ci.sh` sebelum tahap `rust`); dengan DB segar 342/342 lulus (handoff-g3fixh, K-M5-65 d).
- `karat-cli:admin` (S22, `admin_db`: backup lalu restore ke `<db>_a5ad`, ±47 dtk) masuk `CI_HEAVY_DB_TESTS` (tahap
  latar `rust-db`; K-M5-61 f, diputuskan G4 dari gladi `20261219T155714Z`): tahap `rust` 370 dtk adalah jalur kritis
  pasangan pertama (latar `e2e-oracle` 322 dtk), sedangkan `rust-db` (latar 210 dtk) jauh di bawah `difftest`
  (±2.700 dtk). Perkiraan hemat ±45 dtk per run `full`; `ci.sh rust` tanpa `rust-db` tetap menjalankannya di tahap
  `rust`. Uji DB `karat-http` `perm_two_appstate` (70 dtk) tetap di tahap `rust`: sesudah pemindahan, `rust` ±323 dtk
  setara `e2e-oracle`, jadi memindahkannya tidak lagi memendekkan jalur kritis.

### 7.12 Catatan G4-fix-h (gelombang 5; K-M5-73, K-M5-74, K-M5-77)

Rinci di `docs/difftest.md` (bagian dbdiff penuh, "Cache worker oracle dan penjaga tengah malam", "Uji paralel") dan
`docs/m5/handoff-g4fixh.md`.

- **Isolasi dbdiff penuh opt-in (K-M5-73 b)**: hanya skenario yang menyatakan `full_dbdiff: {isolate: DEV-NN, reason}`
  (divalidasi loader) diisolasi dari dbdiff penuh segmen; skenario lain yang meninggalkan selisih tetap menggagalkan
  titik segmen. Kini `write/auth/login_fail_cold_cache` (DEV-54), `write/file/remove_attach_non_str` (DEV-46), dan
  `write/timeline/add_comment_dev58` (DEV-58, ditambah gladi ulang G4).
  Jumlah, kegagalan, dan detiknya masuk ringkasan (`full_dbdiff_isolations`, `full_dbdiff_isolation_failures`,
  `full_dbdiff_isolation_seconds`) dan baris `difftest:rincian` (`isolasi=<n>x/<dtk>s/<gagal>gagal`). Biaya ±3 dtk per
  oracle vs Karat.
- **Pembersih cache worker oracle (K-M5-74, G4E-3)**: `scripts/difftest.sh` memanggil
  `oracle/scripts/oracle_cache_clear.sh --target live` sebelum self-check oracle dan sebelum oracle vs Karat, hanya di
  jendela oracle (di luar jendela dilewati dengan catatan; OE tidak). `clear_global_cache` menyiarkan
  `clear_persistent_cache` ke semua worker gunicorn; setiap worker wajib berpelanggan pubsub Redis sebelum dan sesudah
  jeda 3 dtk (worker tanpa pelanggan = GAGAL). Baris W7 `difftest:oracle-cache`. Biaya ±4 dtk per panggilan, ±8 dtk per
  run `full`.
- **Penjaga tengah malam (K-M5-74, G4E-5)**: `scripts/ci.sh full` menolak mulai (exit 75, baris `penjaga:tengah-malam
  harus diulang` dan `total harus diulang`, sebelum jendela oracle) bila proyeksi self-check atau oracle vs Karat
  melewati 00.00 WIB (offset p95 dari `target/ci/history.tsv` 10 run `full` terakhir milestone itu, baris baru
  `difftest:offset`, margin 300 dtk; `ci-stats.py tengah-malam`). Saat self-check dan oracle vs Karat mulai, proyeksi
  bagian itu diperiksa ulang; gagal = tahap berhenti dengan status 75 dan baris `harus diulang` (bukan lulus, bukan
  GAGAL biasa, kecuali ada GAGAL lain). `KARAT_CI_MIDNIGHT_GUARD=off` hanya untuk pengembangan: baris `total` run itu
  `tidak-sah`, jadi tidak sah untuk gerbang.
- **Pemanasan P1 (K-M5-77, G4E-4)**: terhadap Karat, insert pemanasan dan setiap ronde pemanasan serentak P1 ikut
  dinilai (wajib N/N 2xx); terhadap oracle tetap tidak dihitung (K-M5-55).
- **G4A-5 (K-M5-77)**: di gerbang >= M5 `stage_e2e-karat` gagal bila laporan JSON Playwright Karat tidak ada atau
  kosong (baris `e2e-karat:laporan` dan `acceptance:karat GAGAL ...`).

### 7.13 Batas waktu tahap latar dan override pembersih cache (G4-fix-h gelombang 5b; K-M5-82 c)

Gladi ulang G4 R3 menunjukkan `ci.sh` menunggu tahap latar tanpa batas: `backup-rt` macet 3.081 dtk dan menahan run
(handoff-wave4 13.2, 13.6, dan 13.14 butir 6). Sejak gelombang 5b:

- **Batas waktu keras setiap tahap latar** (`run_pair`: `e2e-oracle`, `e2e-karat`, `backup-rt`, `rust-db`). Batas
  dihitung `scripts/report/ci-stats.py batas-waktu --tahap <tahap> --milestone <gerbang>` (fungsi `bg_limit` ci.sh)
  saat tahap mulai, dari `target/ci/history.tsv`: p95 (peringkat terdekat) durasi tahap itu sendiri (baris
  `latar:<tahap>` berhasil `ok`, 10 sampel terakhir gerbang yang sama; tahap gagal, termasuk macet, tidak dihitung) x2,
  dibulatkan ke atas, dengan **lantai 600 dtk**. Bila sampel gerbang itu kurang dari 3, atau ci-stats.py gagal, dipakai
  **nilai tetap 1.200 dtk** (±3x durasi `ok` terlama gladi M5, `e2e-karat` 399 dtk). Batas yang berlaku dicetak di
  layar (`ci: batas waktu <tahap> <n>s (<sumber>; K-M5-82 c)`). Angka dari history 20 Des 2026 (gerbang M5):
  `e2e-oracle` 674 dtk, `e2e-karat` 798 dtk, `backup-rt` 712 dtk, `rust-db` 656 dtk; gerbang M4: 600 dtk (lantai)
  kecuali `backup-rt` 1.200 dtk (tetap, belum ada sampel).
- **Lewat batas**: penjaga `stage_watchdog` (process group sendiri, dimulai bersama tahapnya) menulis penanda
  `$logdir/<tahap>.batas-waktu`, mengirim SIGTERM ke seluruh process group tahap (trap EXIT skrip anak sempat berjalan),
  menunggu paling lama `CI_KILL_GRACE` (bawaan 10 dtk), lalu SIGKILL. Tahap dicatat `GAGAL batas-waktu` di baris
  tahapnya (apa pun status keluarnya, juga bila tahap menangkap SIGTERM lalu keluar 0) dan `latar:<tahap> GAGAL
  batas-waktu <batas>s (<sumber>)` dengan durasinya; run GAGAL (kegagalan keras, bukan `harus diulang`). Tahap yang
  sudah selesai sebelum batas tidak tersentuh walau belum di-reap, dan penjaganya dihentikan begitu tahapnya selesai.
  Tahap latar depan (`rust`, `difftest`) tidak diberi batas; macet di sana tetap terlihat sebagai run yang tidak
  selesai.
- **`DIFFTEST_ORACLE_CACHE_CLEAR=0`** (pembersih cache worker oracle K-M5-74 dilewati `scripts/difftest.sh`) di run
  yang memuat tahap `difftest` atau `difftest-self` dicatat baris `pembersih:oracle-cache override
  DIFFTEST_ORACLE_CACHE_CLEAR=0 (...)` dan membuat baris `total` run itu `tidak-sah`, pola yang sama dengan
  `KARAT_CI_MIDNIGHT_GUARD=off`; `scripts/check-m5-docs.sh --final` menolaknya lewat syarat `total ok`.
- Uji: `scripts/ci-parallel-test.sh` kasus 13 (gagal terhadap `ci.sh` sebelum perubahan ini: 21 cek), self-test
  `ci-stats.py` (`batas-waktu`). Biaya: satu panggilan `ci-stats.py` per tahap latar (±0,2 dtk per run `full`), satu
  proses `sleep` penjaga per tahap latar, dan ±3 dtk kasus 13 `ci-parallel-test.sh` di tahap `rust`; selama tidak ada
  tahap yang macet tidak ada tambahan lain.

## 8. Perkiraan ukuran dan urutan kerja

| Paket | Produksi (Rust/shell) | Uji | Catatan |
| --- | --- | --- | --- |
| O1 (di atas H-C1 customize: subperintah, manifest, cadangan, verify) | ±150-250 Rust + ±60-80 shell | ±150-250 | inti `plan_reset`/rebuild dihitung di customize H-C1 (500-700) |
| O2 | ±15 baris `Cargo.toml` + komentar | – | ukur login di log serve sesudahnya |
| O3 + W5 hook | ±200-300 | ±150-200 | |
| W4 MyISAM | ±40-60 | ±60-80 | |
| O7 + W7 | ±120-180 (Rust ringkasan + shell) | ±80-120 | |
| O8 | ±60-100 shell | ±60-100 | saat uji acceptance 3/5 ada |
| Alat laporan | ±600 Python (pindah + parameter + `ci-stats.py`) | ±120 | |
| **Wajib** | **±650-990 Rust/shell + ±600 Python** | **±620-870** | ±1,5-2,5 agen-jam |
| O4 (bersyarat) | ±350-550 | ±250-400 | ±1-1,5 agen-jam |
| O2b (bersyarat) | ±60 | ±30 | |
| O5 (bersyarat) | ±180-250 (Karat + harness) | ±150 | |

Jumlah skenario baru dari topik ini: 0 (cakupan lewat skenario customize dan jobs).

Urutan:

1. **Bootstrap M5 (ORCH)**: pindahkan alat laporan ke `scripts/report/` sebelum scratch M4 dibersihkan; buat
   `docs/m5/workflows.tsv` dan `docs/m5/handoff-keputusan.md` dengan baris `wf_ce175b7a-ff8`.
2. **Gelombang 1**: O2 (hari pertama; −110 dtk langsung, juga mempercepat uji), W4 (sebelum skenario Error Log), O1
   bersama H-C1 oleh satu pemilik `dbdiff.rs` (sebelum skenario DDL customize masuk), O3, O7, W7. Satu pemilik untuk
   `scripts/ci.sh`, `scripts/harness.sh`, `crates/karat-difftest/src/{dbdiff,oracle_jobs,runner,main}.rs` per gelombang
   (plan M4 bagian 9 "satu penulis per file bersama"); topik jobs menambah `karat_jobs_idle` lewat pemilik itu.
3. **G1**: ukur dengan `ci-stats.py` (tiga angka: total, per tahap, per direktori) dan bandingkan dengan tabel 7.1.
4. **Gelombang 2-3**: O8 saat uji acceptance 3 dan 5 ada; bila proyeksi G2 > 40 menit, O4 (lalu O2b).
5. **Gerbang berikutnya**: bila sesudah O4 proyeksi > 45 menit, draft ADR O6 (oracle kedua untuk self-check) untuk user;
   bila tidak, O5 ke M7.
6. **Penutupan M5**: tiga run `KARAT_MILESTONE=M5 scripts/ci.sh full` ≤ 55 menit masing-masing (K-M5-60; semula 45
   menit), tanpa baris `total harus diulang` atau `tidak-sah` (penjaga tengah malam, 7.12); laporan bagian
   "Waktu CI" dari `ci-stats.py`; biaya dari `scripts/report/cost.py` sampai titik potong commit stempel.

### 8.1 Perlu verifikasi di jendela gerbang

1. Biaya nyata `JOBS_SCRIPT` di `redis-queue` oracle (riset ini menirunya di Redis Karat supaya Redis oracle tidak
   disentuh): ukur dengan harness sendiri saat O3 diimplementasikan (cetak durasi probe di log difftest), lalu
   perbarui angka O3.
2. O1 terhadap DB oracle: `reset-db` di jendela, diikuti langkah akhir M4-D4 (a) lengkap (`verify-v4.sql`, counter,
   sha256 berkas) ditambah `--verify-only`; bandingkan durasi `restore_oracle` lama dan baru di `history.tsv`.
3. O2: rata-rata `duration_ms` login di `target/difftest/karat-serve.log` sesudah perubahan (sasaran ±60-70 ms dari
   291,9 ms).
4. O4 (bila dikerjakan): gerbang flake `--repeat 3` berpemulihan untuk `desk/realtime`, `desk/limited`, dan skenario
   ber-`settle` sebelum dipakai di run gerbang.
5. Waktu total M5 di setiap gerbang dengan `ci-stats.py` terhadap tabel proyeksi 7.1.

### 8.2 Pembersihan riset ini

Dihapus: DB `karat_m5r8`, `karat_m5r8_pristine`, `karat_m5r8_tmp`, user MariaDB `karat_m5r8`, `var/sites-karat_m5r8`,
kunci Redis Karat `karat_m5r8|*` (21 kunci), salinan binary `karat`/`karat-difftest` di scratch, log serve 5 MB di
scratch; semua proses `karat serve` yang dinyalakan sudah berhenti. Tidak ada dokumen `research-m5-` di oracle (riset ini
tidak menulis ke oracle). **Tidak terhapus karena izin `rm -rf` ditolak sesi** (tidak dicari jalan pintas):
direktori sumber uji mikro `/tmp/claude-1001/s/655688306844/scratchpad/m5-plan/ci/pbk` (±100 KB) dan target uji mikro
`/home/erpnext/karat/target/m5r8-pbk` (65 MB, di `/home`, bukan disk root). Sisa scratch lain hanya skrip dan teks kecil
(`run_kk.sh`, `lat.sh`, TSV durasi, `kk-run.log`).
