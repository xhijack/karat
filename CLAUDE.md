# CLAUDE.md — Karat

Karat: implementasi ulang server Frappe Framework v16 dalam Rust. Spec lengkap dan mengikat: [SPEC.md](SPEC.md).
Baca SPEC.md (minimal section yang relevan dengan FR yang dikerjakan) sebelum menulis kode.

## Status

- **M7** (pengerasan) dimulai 29 Desember 2026 atas izin user, dengan perbaikan koneksi database sebagai pekerjaan pertama
  (K-M7-2, DEV-123). Urutan isi selebihnya menunggu keputusan user. Keputusan
  [docs/m7/decisions.md](docs/m7/decisions.md) (K-M7-1..8). `scripts/check-m6-docs.sh` membaca dokumen penutupan M6 pada commit
  stempel `5c78f98b` (K-M7-1). Kerja memakai port `213NN` dan DB `karat_m7sNN`.
- **M6** (mandiri tanpa oracle, `SPEC.md:564-575`) dimulai 22 Desember 2026 dan **selesai 29 Desember 2026** (K-M6-148).
  Tiga run penutupan `KARAT_MILESTONE=M6 scripts/ci.sh full` berturut-turut untuk HEAD kode akhir `9e827387` lulus
  (`20261229T032702Z`, `20261229T042026Z`, `20261229T051214Z`); bench resmi `s22-20261228T125613Z` lulus. Laporan
  [docs/m6/laporan.md](docs/m6/laporan.md) final; peta bukti [docs/m6/acceptance-map.md](docs/m6/acceptance-map.md). Rencana,
  keputusan (K-M6-NN), dan serah terima tahap M6 tidak ikut di repo ini ([docs/m6/README.md](docs/m6/README.md)). M6 dan awal M7
  diterbitkan sebagai satu commit, jadi hash commit M6 dan M7 yang disebut di dokumen berasal dari riwayat kerja. Pool DB untuk
  banyak site diperbaiki di M7 (K-M6-149). Gerbang CI bawaan M6 sejak K-M6-135. `scripts/check-m5-docs.sh` membaca dokumen
  penutupan M5 pada commit stempel `c333aec` (K-M6-4). Port kerja paralel tahap `203NN` (proses kedua `204NN`, OE
  `207NN`–`209NN`), DB `karat_m6sNN` (M6-D6).
- **M5** (kustomisasi dan kolaborasi, `SPEC.md:552-562`) dimulai 13 Desember 2026 sesudah Gate 2 dan **selesai 20
  Desember 2026**: tiga run `KARAT_MILESTONE=M5 scripts/ci.sh full` berturut-turut untuk HEAD kode akhir `98db3a4`
  lulus (`20261220T092501Z`, `20261220T101419Z`, `20261220T110252Z`); commit stempel sesudahnya hanya menyentuh `docs/`, `CHANGELOG.md`,
  dan `CLAUDE.md`, lalu `scripts/ci.sh rust` untuk HEAD akhir (M5-D23 c). Laporan [docs/m5/report.md](docs/m5/report.md)
  (final; rekomendasi lanjut ke M6 sesudah keputusan user U8 b-d, E-22, Q1, dan revisi perkiraan M6). Bench resmi
  `s26-20261220T083204Z`: NFR-2 M5 lulus menurut E-20 (T6 1,54x, margin tipis). Sampai M5 site tetap dibuat oracle (`bench new-site`, `SPEC.md:133`); Q1–Q5 tetap default
  kecuali Q4 (ADR 0007: open source MIT, repo publik, K-M5-2). Rencana [docs/m5/plan.md](docs/m5/plan.md) revisi 1
  diterima (K-M5-1); keputusan [docs/m5/decisions.md](docs/m5/decisions.md) (M5-D1..D24, K-M5-1..89, U1–U9); kontrak
  [docs/m5/interfaces.md](docs/m5/interfaces.md); kepemilikan `docs/m5/owners.tsv` (bawaan `scripts/commit-own.sh`).
  Gelombang 1–4 (S1–S25 dan lajur perbaikan review G1-fix sampai G3-fix-*) serta Gerbang 1–3 selesai (G1 14 Des,
  fixture v5, ADR 0008/DEV-54; G2; G3 19 Des); serah terima `docs/m5/handoff-wave1..4.md`, review
  `docs/m5/review-g0..g4.md`. **Gerbang 4 PARTIAL** (`f351af9`, K-M5-66): gladi resik `KARAT_MILESTONE=M5
  scripts/ci.sh full` W7b `20261219T163102Z` 2.693 dtk (44,9 menit, di dalam anggaran 55 menit K-M5-60) GAGAL di
  oracle vs Karat (G4-A dbdiff penuh skenario ber-DEV, G4-B `telemetry_site_age` lewat tengah malam, G4-C sekali).
  Gelombang 5 (K-M5-79): G4-fix-h (harness dan CI, `8717d0f`), G4-fix-u (akun dan Desk, `6e15d90`), G4-fix-j
  (website, core, CLI, `fd96564`), S26a (dokumen penutupan, [docs/m5/report.md](docs/m5/report.md)), gladi ulang G4
  (PARTIAL, K-M5-82), gelombang 5b sesudah verifikasi adversarial K-M5-83 (review-g4 bagian 6; K-M5-84..89: G4-fix-u
  `8b7f3f0`, G4-fix-h `bc38873`, G4-fix-j `e5b9377`), gladi ulang ke-2 **LULUS** (`20261220T070046Z`, 2.915 dtk,
  handoff-wave4 bagian 14), lalu S26b (bench resmi, tiga run penutupan, commit stempel; `docs/m5/handoff-s26.md`). **Gerbang CI bawaan M5**
  sejak S26b (`a4161cc`: `KARAT_MILESTONE`/`KARAT_STUB_GATE` bawaan M5, cabang mode laporan `@M5` dihapus);
  `scripts/check-m5-docs.sh` berjalan di tahap `rust`. Acceptance 2/3/5 ditulis "lulus menurut tafsir
  U8 b–d, menunggu user" (M5-D23 a); acceptance 4 lewat E-22 (U8 a). FR-CLI-1 (`karat worker`, `karat schedule`)
  ditarik ke M5 (U7). Kerja paralel M5 (M5-D6): port tahap `193NN` (proses kedua `194NN`, OE `197NN`-`199NN`),
  gerbang `195N0`, reviewer `196NN`, DB `karat_m5sNN`/`karat_m5gN`/`karat_m5rNN`; perintah berat hanya lewat
  `scripts/heavy.sh`, sumber daya host lewat `scripts/res-lock.sh`, paling banyak dua agen serentak (K-M5-47).
- **M4** (Desk untuk user biasa, Gate 2) selesai 13 Desember 2026: tiga run `KARAT_MILESTONE=M4 scripts/ci.sh full`
  berturut-turut untuk HEAD kode akhir `ede91dd` lulus (`20261213T062100Z`, `20261213T070415Z`, `20261213T074624Z`),
  commit stempel `9f123c9`, `scripts/ci.sh rust` untuk commit stempel lulus (`20261213T082820Z`). Laporan
  [docs/m4/report.md](docs/m4/report.md); acceptance 3 **lulus**. **Gate 2 diputuskan user 13 Desember 2026: lanjut ke
  M5** (laporan bagian 14): U1–U7 dikonfirmasi; errata E-14..E-21 diterima, termasuk E-20 (NFR-2); 13 pengecualian
  biaya bernama disetujui; U4a dikonfirmasi; risiko realtime U6 diterima; `delete_items` item `true` tidak ditiru lagi
  (DEV-46, awal M5); anggaran CI 45 menit ditambah tugas optimasi CI di M5; review G4 A-2 tidak diperluas; ADR 0006
  diterima. Push `main` `9f123c9` ke remote dilakukan orchestrator 13 Desember 2026 (hook `pre-push` lulus).
  - CI: gerbang bawaan `scripts/ci.sh` M4 sejak S18 (H8) sampai S26b M5: aturan registri 7–9, H5 (`FAILED D4-LOG`), H9 kedua proses
    (8021 dan 8023), dan semua spec termasuk `@M4` bergerbang; tahap `rust` menjalankan `scripts/check-m4-docs.sh`.
    Gladi resik G4 `KARAT_MILESTONE=M4 scripts/ci.sh full` lulus untuk `65affbf` (`20261212T195456Z`, 41,5 menit;
    K-G4-2 menerima > 35 menit tanpa memotong suite; anggaran sejak Gate 2: 45 menit). Tiga run penutupan berturut-turut (K31) untuk HEAD kode akhir
    `ede91dd` lulus (`20261213T062100Z`, `20261213T070415Z`, `20261213T074624Z`); commit stempel sesudahnya hanya
    menyentuh `docs/`, `CHANGELOG.md`, dan `CLAUDE.md`, lalu `scripts/ci.sh rust` untuk HEAD akhir (M4-D23 c,
    `target/ci/history.tsv`).
  - Fixture v4 (U1, snapshot sejak G1, rincian di bawah); Karat proses kedua untuk E2E dua proses di port 8023
    (`KARAT_URL_B`, `scripts/e2e-karat.sh`).
  - Keputusan [docs/m4/decisions.md](docs/m4/decisions.md) (M4-D1..D24, K-G1..K-G4, bagian "Keputusan Gate 2"); kontrak
    [docs/m4/interfaces.md](docs/m4/interfaces.md); rencana [docs/m4/plan.md](docs/m4/plan.md); serah terima
    `docs/m4/handoff-*.md`; review `docs/m4/review-g1..g4.md`; ringkasan FR `CHANGELOG.md` bagian M4.
  - Masih terbuka sesudah Gate 2 (laporan bagian 14): pengiriman laporan GHSA ke Frappe oleh user (DEV-25, DEV-42,
    DEV-45, dan bug `delete_items` item `true`/DEV-46; draf disiapkan orchestrator di luar repo); visibilitas repo
    GitHub (dijawab user 14 Des 2026: open source MIT, repo publik, ADR 0007/K-M5-2; push hanya oleh orchestrator di
    titik gerbang);
    tindakan manual pembersihan (K-G4-6, laporan bagian 12); Q2 (pilot) dengan default SPEC (`SPEC.md:705`).
  - Kerja paralel M4 (M4-D5): port tahap `183NN` (proses kedua `184NN`), gerbang `185N0`, reviewer `186NN`, DB
    `karat_m4sNN`/`karat_m4gN`/`karat_m4rNN`, `KARAT_DB_MAX_CONNECTIONS=4`; commit hanya lewat `scripts/commit-own.sh`
    dengan kepemilikan `docs/m4/owners.tsv` (bawaan skrip sejak bootstrap M4). Oracle hidup: hanya baca atau dokumen
    `e2e-`/`research-m4-` ber-nama hash (M4-D4, M4-D21); jendela eksklusif lewat `scripts/harness.sh`.
- **M3** (tulis lengkap) selesai 10 Desember 2026 dan tetap selesai setelah gelombang 5 dan 6 (K25–K31): HEAD akhir
  gelombang 6 `774ece3` lulus `KARAT_MILESTONE=M3 scripts/ci.sh full` tiga kali berturut-turut (`20261211T012120Z`,
  `20261211T014313Z`, `20261211T020147Z`). Laporan `docs/m3/report.md`; keputusan
  [docs/m3/decisions.md](docs/m3/decisions.md); kontrak [docs/m3/interfaces.md](docs/m3/interfaces.md); ringkasan FR
  `CHANGELOG.md` bagian M3. Sisa 22 butir review L1 dipilah ke M4/M7 (K32, `docs/m3/handoff-keputusan.md` Adendum 6).
- **M2** (baca lengkap) selesai 8 Desember 2026: `KARAT_MILESTONE=M2 scripts/ci.sh full` lulus (baris
  `target/ci/history.tsv`). Laporan [docs/m2/report.md](docs/m2/report.md). Ringkasan FR: `CHANGELOG.md` bagian M2; keputusan
  [docs/m2/decisions.md](docs/m2/decisions.md); kontrak [docs/m2/interfaces.md](docs/m2/interfaces.md); errata SPEC
  [docs/spec-errata.md](docs/spec-errata.md).
- M1 selesai 7 Desember 2026 (`scripts/ci.sh full` lulus untuk `a769d1d`); Gate 1 diputuskan lanjut
  ([docs/gate1.md](docs/gate1.md) bagian 12). M0 selesai 7 Desember 2026.
- Stub: [docs/stubs.md](docs/stubs.md) (72 baris: kelas D-4 62, diam 4, D-4+diam 6; 66 baris di stempel M5, yang menghapus
  12 baris dan menambah 11; tidak ada yang ber-"Dihapus di" M5 atau lebih awal dan tidak ada pelanggaran aturan 7b, diperiksa
  `KARAT_STUB_GATE=M5 cargo test -p karat-cli --test stub_registry`; pengecualian biaya bernama di ADR 0003: 10 aktif,
  4 di-port S23 dan bertanda "baris dihapus", S-DOC-21 disetujui user K-M5-42; aturan E-15/E-21, K-M5-52/K-M5-70).
  Deviasi: [docs/deviations.md](docs/deviations.md) (DEV-1..124, 119 baris; 56 baris
  sampai DEV-58 di stempel M5; nomor yang tidak dipakai: 21, 26, 38, 76, 89). Errata SPEC: [docs/spec-errata.md](docs/spec-errata.md) (E-1..E-22, E-24..E-29;
  E-14..E-21 diterima user di Gate 2, E-22 usulan M5 menunggu putusan final user, E-1..E-13 menunggu user, E-24..E-27 dan E-29 diterima user 29 Des 2026, K-M6-148).
- Keputusan dan kontrak M1: [docs/m1/decisions.md](docs/m1/decisions.md). Catatan riset per area: `docs/m1/*.md`,
  `docs/m2/*.md`, `docs/m3/*.md`, `docs/m4/*.md`, `docs/m5/*.md`.
- Upstream dipatok: lihat [UPSTREAM.md](UPSTREAM.md). Source ada di `reference/frappe` (read-only, di-gitignore).

## Perintah

| Perintah | Fungsi |
| --- | --- |
| `make check` | fmt, clippy `-D warnings`, test |
| `make ci` / `make ci-full` | CI lokal (ADR 0001): tahap cepat / plus oracle dan e2e (`full`: `oracle`, `rust ‖ e2e-oracle`, `audit`, `difftest ‖ e2e-karat ‖ backup-rt ‖ rust-db`; `CI_SERIAL=1` serial). Wajib bersih untuk HEAD. Gerbang `KARAT_MILESTONE` bawaan M6 sejak K-M6-135 (diekspor ke tahap; M5 sejak S26b, M4 sejak penutupan M4): dbdiff penuh dengan isolasi opt-in ber-DEV (K-M5-73), pembersih cache oracle dan penjaga tengah malam (K-M5-74), batas waktu keras tahap latar (K-M5-82 c), uji paralel P1–P4 (P1 bergerbang), uji bolak-balik, H5/H9 tegas, semua spec termasuk `@M5` bergerbang (cabang mode laporan `@M5` dihapus S26b), `KARAT_STUB_GATE` (bawaan = `KARAT_MILESTONE`) dengan aturan 7–9 dan 7b tegas, `scripts/check-m4-docs.sh` dan `scripts/check-m5-docs.sh`, anggaran 55 menit (K-M5-60). Tahap `rust` menjalankan uji integrasi DB terhadap `karat_citest` yang dipulihkan dari snapshot; di gerbang ≥ M4 `KARAT_CI_DB_TESTS=0` ditolak kecuali `KARAT_CI_ALLOW_NO_DB_TESTS=1` (dicatat `target/ci/history.tsv`). Tahap yang menulis oracle memegang jendela eksklusif |
| `make redis-up` / `make redis-down` | Redis milik Karat: container `karat-redis` di `127.0.0.1:6320` (M2-D1), dipakai bersama semua instans Karat di server ini |
| `make hooks` | Pasang hook `pre-push` yang menjalankan `make ci` |
| `make serve` | `karat serve` di 127.0.0.1:8021 |
| `KARAT_DB_MAX_CONNECTIONS=N karat serve` (atau `--db-max-connections N`) | Ukuran pool DB per site (bawaan 16, nol/bukan angka ditolak saat start). Harness difftest mengisinya dengan `workers × threads` gunicorn oracle (8, K18) |
| `KARAT_STUB_GATE=M<n> cargo test -p karat-cli --test stub_registry` | Gerbang registri stub (E-15): gagal bila ada baris `docs/stubs.md` yang "Dihapus di"-nya memuat milestone ≤ n; sejak n ≥ 4 aturan 7–9 (jangkar atau pengecualian biaya bernama, kelas guard, tanpa "dinilai") tegas (di bawahnya hanya dicetak dengan `KARAT_STUB_REPORT=1`) |
| `scripts/check-m4-docs.sh [--final] [--self-test]` | Pemeriksa dokumen penutupan M4 (M4-D23 b): bagian wajib dan status acceptance 3 `docs/m4/report.md`, angka registri (sesudah Gate 2 bersama status `CLAUDE.md` dibaca pada commit stempel M4 `9f123c9`, K-M5-5), putusan `docs/bench.md`, errata, `CLAUDE.md`, isian "diisi S18b" menurut baris `Status dokumen` (draf, pra-stempel, final), dan keputusan Gate 2 (bagian 14 laporan, sel bagian 11, errata, ADR 0003, `CLAUDE.md`) |
| `scripts/check-m5-docs.sh [--mode auto\|skeleton\|draft\|pre-stamp\|final] [--final] [--self-test]` | Pemeriksa dokumen penutupan M5 (M5-D23 b, K-M5-78), dijalankan tahap `rust`: bagian wajib dan status acceptance `docs/m5/report.md` (U8 b–d), angka registri (pengecualian biaya bernama aktif saja), gerbang registri M5 dan aturan 7b, putusan M5 `docs/bench.md`, E-22, `CLAUDE.md`, `CHANGELOG.md` bagian M5, deps/notice G8, dan isian S26b berkategori (`bench`, `gelombang5`, `stempel`) menurut baris `Status dokumen`; mode final memeriksa tiga run `history.tsv` (≤ 55 menit, bukti acceptance per target, penjaga tengah malam `ok`; run ber-override, `cleaner:oracle-cache`, `FAILED time-limit`, total `must be rerun`/`invalid` ditolak, K-M5-82 c) dan `git diff --name-only <rev_ci> HEAD` commit stempel; mode skeleton selalu gagal sejak S26b |
| `scripts/heavy.sh <perintah>` / `HEAVY_NOLOCK=1 scripts/heavy.sh <proses hidup lama>` | Perintah berat (cargo build/test/clippy, `make check`, `ci.sh`, difftest, Playwright) di scope systemd `--user` berbatas memori dan kunci giliran `target/locks/heavy.lock` (M5, K-M5-47); exit 137: ulangi sekali dengan `CARGO_BUILD_JOBS=1` |
| `scripts/bench.sh` / `make bench ARGS="--points all"` | Bench NFR-2 oracle vs Karat release (`docs/bench.md`; `oha` terpatok di `target/tools/oha`, binary release di `/mnt/01DBBA1D2B3C1F60/karat-release`, penjaga beban; `--dry-run`) |
| `scripts/build-desk-bundle.sh [--docker] <keluaran>` | Bangun berkas Desk (artefak `KARAT_DESK_BUNDLE`) dari source Frappe terpatok dengan Node saja, tanpa bench (K-M7-8); folder kerja `target/desk-build` (±5 GB) tidak dihapus skrip |
| `make karat-env` | Siapkan `var/`: aset, source app, DB `karat_dev` dari snapshot, config site `karat.localhost` |
| `make oracle-up` | Build image + jalankan oracle di http://oracle.localhost:8020 (Administrator/admin). Idempoten |
| `make oracle-down` / `make oracle-reset` | Hentikan oracle / hapus beserta volume |
| `make e2e` | Playwright Desk, `TARGET=oracle` (default) atau `TARGET=karat` |
| `make record-har` | Rekam HAR Desk dari oracle, tulis ulang `docs/desk-contract.md` |
| `make difftest` | Oracle vs Karat: pulihkan DB, Karat di :8022, jalankan `scenarios/` (`ARGS=--only ...`) |
| `make difftest-self` / `make difftest-check` | Self-check skenario terhadap oracle / validasi skema tanpa server |
| `make e2e-karat` | Pulihkan `karat_dev`, nyalakan Karat :8021 (proses A, `KARAT_URL`) dan :8023 (proses B, `KARAT_URL_B`), Playwright `TARGET=karat`, lalu H9 atas log kedua proses. Agen paralel: `E2E_KARAT_PORT`, `E2E_KARAT_PORT_B`, `E2E_KARAT_DB`, `E2E_KARAT_SITES_DIR`, `E2E_KARAT_FORCE=0`, `E2E_KARAT_LOG_DIR` |
| `scripts/e2e-oracle-local.sh [argumen playwright]` | Playwright `TARGET=oracle` di luar CI: kunci bersama oracle, kunci Playwright, penjaga counter/seed aktif (M4-D21) |
| `make upstream TAG=v16.x.y` | Patok ulang upstream (naik tag = tugas tersendiri) |
| `KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh` | DB dan config site pribadi dari snapshot (`FORCE=1` memulihkan ulang); lalu `KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p <crate>` untuk uji integrasi DB |
| `bash -c 'source scripts/harness.sh; flush_karat_redis <db>'` | Hapus kunci `<db>\|*` di Redis Karat (jangan pernah `FLUSHALL`) |
| `karat-difftest --property N [--seed HEX] [--property-only]` | Property test filter (M2-D15) oracle vs Karat, atau `--self-check`; seed selalu dicetak |
| `karat-difftest gen [--check]` | Bangkitkan skenario dari `crates/karat-difftest/matrix/` (`read/filter/`, `read/meta/getdoctype_all_*`, `meta_v2_*`); `--check` dipakai CI |
| `karat-difftest parallel --target oracle\|karat --variant p1..p4 [--n 50] [--in-flight K]` | Uji paralel H9 (M3-D13 butir 3; dipanggil `scripts/difftest.sh` dengan `DIFFTEST_PARALLEL`); `--in-flight K` (env `DIFFTEST_PARALLEL_IN_FLIGHT`) membatasi request terbuka sekaligus seperti antrean gunicorn oracle (K19) |
| `karat-difftest counters [--out F \| --compare F]` / `karat-difftest seed-docs [--check]` | Penjaga counter dan seed oracle hidup (M4-D21 c, review G3 A-5): snapshot `tabSeries`, counter Document Naming Rule, sequence, jumlah Dashboard Settings/User Permission, dan ringkasan dokumen seed; `seed-docs` membangkitkan `crates/karat-difftest/data/seed-docs.txt` |
| `bash -c 'source scripts/harness.sh; oracle_window_begin <nama>'` / `oracle_window_end` / `oracle_lock_shared` | Jendela eksklusif oracle (pemulihan, skenario `reset`, spec ber-seri; hanya agen yang diizinkan) dan kunci bersama (M4-D21 a) |
| `scripts/res-lock.sh run <oe\|playwright\|release> [--label L] -- <perintah>` / `hold` + `release <token>` / `status` / `--self-test` | Semafor sumber daya host M5 (`docs/m5/plan.md` bagian 9 "Sumber daya host", M5-D24): `flock` di `target/locks/`, OE ≤ 2, Playwright ≤ 2, build release eksklusif; slot hanya diberi bila `MemAvailable` ≥ 3 GiB dan laju swap-in ≤ 512 halaman/detik (selisih `pswpin` `/proc/vmstat` dalam sampel 2 detik; swap terpakai hanya dicetak, K-M5-4), menunggu ≤ 15 menit (`RES_LOCK_WAIT`) lalu gagal kode 3 (lapor ORCH); `mem` memeriksa sekali. `hold` untuk slot lintas panggilan shell (OE `serve`..`down`) |
| `scripts/commit-own.sh -s <tahap> -m <file-pesan> -- <path>...` | Commit kerja paralel (M4-D5, M5-D22): hanya path milik tahap menurut `docs/m5/owners.tsv` (bawaan sejak M5; `COMMIT_OWN_OWNERS` untuk tabel lama), CAS `update-ref`; `--patch` untuk hunk file bersama |

Buka oracle lewat `oracle.localhost`, bukan `127.0.0.1`: socket.io menolak bila Host beda dari Origin.
Setelan build per mesin di `oracle/local.env` (contoh: `oracle/local.env.example`). Di server ini
`ORACLE_BUILD_DIR` menunjuk disk `/mnt/01DBBA1D2B3C1F60` karena disk root sempit; build oracle di
disk root butuh ~9 GB sementara.
Port: oracle HTTP 8020, oracle MariaDB 127.0.0.1:3320 (root/karat-oracle), Karat 8021 (`make serve`, proses A
`make e2e-karat`), Karat difftest 8022, Karat proses B `make e2e-karat` 8023 (`KARAT_URL_B`, H9), Redis Karat 127.0.0.1:6320 (container `karat-redis`; `redis_cache` wajib eksplisit di
`common_site_config.json`, ditulis `scripts/karat-env.sh`). Jangan menyentuh Redis lain di server ini (6379, 6380,
11000, 13000) maupun Redis oracle. Konvensi kerja paralel: M4 di butir Status M4 (M4-D5); sebelumnya M2 `181NN`/`karat_m2sNN` (M2-D21) dan M3
`182NN`/`karat_m3sNN`.
User uji oracle: `user_limited@example.com` dan `user_perm@example.com`, password `Karat#Test1`, role `KT User`.
`user_perm` dibatasi User Permission ke `KT Simple` = `kt-simple-seed-1` (semua DocType), ditambah fixture v2:
`kt-simple-seed-3` hanya untuk KT Parent, `kt-m2-002` (`is_default`), KT Tree `tree-a` dan `tree-c` (`hide_descendants`).
Fixture v2 juga punya `user_website@example.com` (Website User) dan `user_disabled@example.com` (KT User, nonaktif),
password sama. API key (`Authorization: token <key>:<secret>`): `user_limited` `ktlimitedkey001:ktlimitedsec001`,
`user_perm` `ktpermkey000001:ktpermsec000001`, `user_disabled` `ktdisabledkey01:ktdisabledsec01`; `encryption_key` oracle
tetap (`a2FyYXQtZml4dHVyZS12Mi1lbmNyeXB0aW9uLWtleSE=`). Fixture v3 (M3-D16): `user_limited` punya DocShare `write` atas
KT Owned `kto-admin-4` dan KT Types `ktt-shared-1`; DefaultValue global `kt_simple` = `kt-simple-seed-2`; Document
Naming Rule `kt-rule-naming` (KT Rule, prefix `KTR-` 4 digit, kondisi `category = Rule`).
DocType uji (app `oracle/apps/karat_fixtures`, tanpa logika controller): KT Simple, KT Parent + KT Child, KT Submittable,
KT Single, KT Series (Custom DocPerm), dan sejak fixture v2 KT Types + KT Types Tag (semua fieldtype, permlevel 2, mask),
KT Tree (nested set), KT Owned (`if_owner`, DocShare), KT Public (Guest read). Fixture v3: KT Validate + KT Validate Row +
KT Validate Tag (submittable, `track_changes`, `fetch_from`, default dinamis, `set_only_once`, `non_negative`, opsi Data,
permlevel 1/2, mask, `allow_on_submit`), KT Titled (`show_title_field_in_link`), KT Disable (`disabled`), KT Ref Doc + KT
Ref Doc Item (submittable, Link ke KT Submittable dan KT Disable), KT AutoInc (autoincrement), KT UUID (UUID), KT Format
(`format:KTF-{YYYY}-{category}-{code}`), KT Rule (hash + Document Naming Rule). Fixture v4 (M4 U1, snapshot sejak G1
11 Des 2026, modul `Karat Fixtures V4`, seed `kt4-*`): 21 DocType bernama hash (kecuali KT Json Name `format:` tanpa
`#` dan Single KT Single V4), antara lain KT Restricted (hanya System Manager), KT Attach/KT Attach Public (lampiran,
`max_attachments` 3 penuh di `kt4-attach-1`), KT Sub Hash (kembaran KT Submittable bernama hash, bawaan
`E2E_SUBMITTABLE` di oracle hidup), KT Sub NoSubmit, KT Link V4, KT Owned Export, KT Read Only, KT Rule V4/Err/Col/Comma
(+ DNR `kt4-dnr-*`, counter 0), KT Time Parent, KT V4 Misc, KT Json Name, KT Search Parent; workspace/Sidebar `KT
Sidebar`/layer/Dock/Report/Number Card/Dashboard/Custom Icon; 6 berkas site di `fixtures/files.tar` (cek
`fixtures/files-v4.sha256`). User v4 (password sama): `user_perm2@example.com` (KT User, User Permission KT Submittable
`KTS-00004` dan KT Titled `kt-titled-1`, `block_modules` Website, layer sidebar sendiri) dan
`user_nosettings@example.com` (tanpa Notification Settings; `GET /desk` pertamanya menulis dan meng-commit
Notification Settings, jadi hanya dipakai di skenario `isolation: reset` atau jendela gerbang, M4-D4 g). DB dan berkas
site pribadi v4: `FORCE=1 KARAT_DB=<db> KARAT_SITES_DIR=var/sites-<db> scripts/karat-env.sh`. Isi snapshot dan nama
seed: `docs/difftest.md` bagian "Data fixture"; cek isi `fixtures/verify-v4.sql` (92 cek, `TOTAL DIFF` 0).
Fixture v5 (M5 U1, snapshot sejak G1 M5 14 Des 2026, image label `karat.fixture-hash` `4787cfecbdb580c0`, modul
`Karat Fixtures V5`, seed `kt5-*`, manifest pristine `fixtures/pristine-v5.sums`): 7 DocType bernama hash, yaitu KT
Customize + KT Customize Row (`code` ganda `KT5-DUP`, `description` 175 karakter; acceptance 1), KT Customized + KT
Customized Row (Property Setter dan Custom Field `custom_note`/`custom_score`/`custom_grade`/`custom_row_note`), KT Perm
Target (hanya System Manager, `secret` permlevel 1, tanpa `track_changes`), KT Timeline (`kt5-timeline-1/-2` dengan
Comment, Like, ToDo, DocShare, Version, Communication `kt5-comm-1`..`kt5-comm-3` di `kt5-timeline-2` + File URL
remote), KT Queued Submit (`queue_in_background`, draf `kt5-queued-1`); KT Types `kt5-badtoken` (token Fernet key
lain, `get_password` 417); role
`KT Manager`, `KT Custom Role`; Role Profile `KT Profile`; User Group `kt5-group`; Session Default `kt5-session-default-1`
(KT Simple); Document Follow `kt5-follow-1`. User v5 (password sama): `user_sysmgr@example.com` (System Manager + KT
User, API key `ktsysmgrkey0001:ktsysmgrsec0001`), `user_follow@example.com` (follow semua, Daily),
`user_nonotif@example.com` (Notification Settings `enabled` 0), `user_lockout@example.com` (KT User, hanya skenario
`isolation: reset` atau jendela gerbang, M5-D5 c). `user_sysmgr`, `user_follow`, dan `user_nonotif` boleh login ke
oracle hidup: G1 membuktikan login pertamanya hanya menulis `tabActivity Log` dan `tabUser` seperti `user_limited`
(M5-D5 h, K-M5-11). Tidak ada berkas site baru (`fixtures/files.tar` dan `files-v4.sha256` tetap). Cek isi
`fixtures/verify-v5.sql` (132 cek, `TOTAL DIFF` 0; `ci.sh` memilihnya lewat `sort -V`).

## Aturan kerja (dari SPEC.md)

Aturan ini disalin ke `CLAUDE.md` di M0 dan berlaku untuk setiap sesi.

### Urutan sumber kebenaran

1. Perilaku oracle yang sedang berjalan.
2. Source di `reference/frappe` pada tag yang dipatok.
3. Dokumen ini.
4. Dokumentasi resmi Frappe.

Perilaku Frappe tidak boleh ditulis dari ingatan. Buka file upstream-nya dulu, lalu sebut path dan nama fungsinya di pesan commit.

### Alur per fitur

1. Baca kode upstream untuk FR yang dikerjakan.
2. Tulis skenario difftest. Pastikan gagal terhadap Karat dan lulus terhadap oracle.
3. Implementasikan sampai lulus.
4. Tambah unit test untuk logika yang bercabang.
5. Perbarui `docs/` yang terdampak.

Satu commit mencakup satu FR atau satu kelompok skenario, dan menyebut ID FR di pesannya.

### Yang dilarang

- Mengubah apa pun di `reference/`.
- Menghapus, melonggarkan, atau men-skip skenario supaya suite hijau.
- Respons hardcode yang tidak terdaftar di `docs/stubs.md`.
- `unsafe`, serta `unwrap()` atau `expect()` di luar test.
- Dependency baru tanpa entri di `docs/deps.md`.
- Menyalin kode dari ERPNext atau app berlisensi GPL ke repo ini.
- Mengerjakan milestone berikutnya sebelum acceptance milestone berjalan terpenuhi.

### Gaya port

- Kode berbahasa Inggris (K-M6-135): nama fungsi, variabel, tipe, uji, dan berkas; komentar; pesan galat, log, dan bantuan CLI;
  skrip, skenario, spec E2E, aplikasi contoh, dan pesan commit. Dokumen di `docs/` tetap berbahasa Indonesia.
- Struktur kode boleh idiomatik Rust. Nama konsep tetap mengikuti Frappe: DocType, DocField, `docstatus`, `permlevel`.
- Bila upstream punya bug yang terlihat dari luar, tiru. Bila memilih berbeda, catat di `docs/deviations.md`.
- Frappe Framework berlisensi MIT. Sertakan teks lisensi dan copyright-nya di `THIRD_PARTY_NOTICES.md`, disalin dari file `LICENSE` di checkout.

### Kapan harus berhenti dan bertanya

- Pekerjaan menyentuh pertanyaan terbuka Q1–Q5.
- Keputusan D1–D14 perlu diubah.
- Oracle dan source upstream tampak bertentangan.
- Satu FR ternyata butuh lebih dari tiga kali perkiraan.

Dalam kasus itu, tulis draft ADR di `docs/adr/NNNN-judul.md` berisi opsi dan rekomendasi, lalu tunggu jawaban.

### Definition of done per milestone

- [ ] Semua acceptance lulus di CI, bukan hanya di lokal. CI = `make ci-full` di server dev untuk commit yang
      di-push, tercatat di `target/ci/history.tsv` (ADR 0001). Tidak memakai GitHub Actions.
- [ ] `docs/stubs.md`, `docs/deviations.md`, dan `docs/upstream-map.md` mutakhir.
- [ ] `CHANGELOG.md` mencatat FR yang selesai.
- [ ] Tidak ada `TODO` tanpa nomor issue.
- [ ] Laporan singkat dikirim: yang selesai, yang berbeda dari spec, dan pertanyaan.

### Struktur repo

```text
karat/
├── CLAUDE.md
├── SPEC.md                  # ekspor dokumen ini
├── UPSTREAM.md              # tag dan SHA upstream
├── Cargo.toml               # workspace
├── rust-toolchain.toml
├── Makefile                 # oracle-up, difftest, e2e, bench
├── crates/
│   ├── karat-core/  karat-db/  karat-meta/  karat-doc/  karat-perm/
│   ├── karat-auth/  karat-jobs/  karat-realtime/  karat-http/  karat-desk/
│   └── karat-sdk/  karat-macros/  karat-cli/  karat-difftest/
├── oracle/                  # docker compose, app karat_fixtures
├── fixtures/                # snapshot.sql.gz
├── scenarios/               # read/, write/, desk/
├── e2e/                     # Playwright
├── scripts/
├── reference/               # checkout upstream, di-gitignore
└── docs/                    # adr/, upstream-map, desk-contract, stubs, deviations, deps, bench
```

