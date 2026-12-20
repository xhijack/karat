# Serah terima S26 (S26a ke S26b)

Tahap S26a (gelombang 5, dokumen penutupan, paralel dengan lajur G4-fix; K-M5-66 butir 6, K-M5-67, K-M5-78, K-M5-79),
20 Desember 2026, mulai 04.59 WIB. Port 19326 dan DB `karat_m5s26` dicadangkan (hanya bila perlu). Acuan:
[plan.md](plan.md) bagian 3.2 S26 dan bagian 11, M5-D3, M5-D23; [decisions.md](decisions.md) K-M5-60..K-M5-81;
[handoff-wave4.md](handoff-wave4.md) bagian 6, 9-12; [review-g4.md](review-g4.md) bagian 3-4; handoff lajur
gelombang 5 ([handoff-g4fixh.md](handoff-g4fixh.md), [handoff-g4fixu.md](handoff-g4fixu.md),
[handoff-g4fixj.md](handoff-g4fixj.md)). S26a dan S26b sama-sama commit dengan `-s S26` (owners.tsv baris S26).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | `cd340a6` |
| 1. `scripts/check-m5-docs.sh` K-M5-78 (G4A-3, G4A-4, G4A-5 `check_history`, permintaan G4-fix-h penjaga override) | selesai. G4A-3: `removed_row` (padanan `stub_registry.rs:bertanda_dihapus`), angka `exc` dan pembebasan aturan 7b hanya baris AKTIF tabel ADR 0003 (HEAD: 10 aktif, 4 bertanda "baris dihapus" S23); ringkasan kini `... 10 pengecualian aktif ...`. G4A-4: `check_stamp_diff` di mode final menjalankan `git rev-parse --show-toplevel` (harus = `--root`), `rev-parse --verify <rev_ci>^{commit}`, `merge-base --is-ancestor <rev_ci> HEAD`, lalu `git diff --name-only <rev_ci> HEAD`: gagal bila ada path di luar `docs/`, `CHANGELOG.md`, `CLAUDE.md` atau bila himpunannya beda dengan daftar path ber-backtick di butir `- `git diff --name-only ...`` bagian 13. G4A-5: `acceptance_rows_ok` membaca `scripts/ci-acceptance-map.tsv`: setiap baris `acceptance:*` (termasuk `acceptance:karat GAGAL ...`) wajib `ok`; acceptance ber-`spec` wajib punya `ok oracle` DAN `ok karat` bergerbang (baris berakhiran `(laporan)` tidak dihitung), ber-`log` wajib punya baris uji. Permintaan G4-fix-h: setiap run wajib punya baris `penjaga:tengah-malam` dan semuanya `ok` (override/`harus diulang` ditolak). `--self-test` 61 -> 77 kasus (repo git sementara untuk kasus final: commit kode = `rev_ci`, laporan = commit stempel), 77 lulus; mutasi (keempat pemeriksaan dimatikan) 13 gagal. Mode final tetap opt-in (`--final` atau `Status dokumen: final`); bawaan dan pemanggilan `ci.sh` tidak berubah (S26b) | `29ad1b7` |
| 2. Draf `docs/m5/report.md` (status "draf") | selesai (draf). 13 bagian wajib plus "Rekomendasi" dan "Status acceptance M5" (acceptance 1 lulus, 4 lulus dengan E-22, 2/3/5 "lulus menurut tafsir U8 b–d, menunggu user", masing-masing dengan isian stempel tiga run); data gelombang 1-4 dari handoff-wave1..4, review G0-G4 (7.1), workflow per gelombang (handoff-keputusan bagian 1), `loc.py snapshot` `9f123c9` vs HEAD, `ci-stats.py`; baris `Angka registri`/`Gerbang registri M5` cocok hitungan mesin; daftar periksa review G4 4.4 (10 butir, kolom status isian `gelombang5` untuk gladi ulang/S26b) dan catatan 4.5; daftar 5xx tiruan M5 (7.4, 60 langkah di 30 skenario); calon laporan bug upstream (7.5, tujuh butir termasuk K-M5-65 f, path upstream diperiksa di `reference/frappe`); keputusan user yang menunggu (U8 a-d, U3 informasi, GHSA 01..11, E-1..E-13, Q1, Q2, push); tindakan manual. `check-m5-docs.sh` mode draf: 0 peringatan, 69 isian S26b (bench 10, gelombang5 19, stempel 40) | `2da7a2b` |
| 3. `CHANGELOG.md` bagian M5 | selesai (draf). Bagian `### M5` sebelum M4: tabel 13 FR (FR-DESK-7..9, FR-DB-8, FR-JOB-1..3, FR-AUTH-6/7, FR-CLI-1 U7, FR-CLI-5/9/10) plus baris controller inti `SPEC.md:411` (14 controller dan promosi M5-D17), contoh commit diperiksa `git log 9f123c9..HEAD --grep`; stub M5 (12 dihapus, 11 baru, dihitung dari `docs/stubs.md` `9f123c9` vs HEAD; tidak ada baris yang lahir dan hilang di dalam M5), DEV-46..58, E-22, ADR 0007-0009, infrastruktur. Dua isian: `stempel` (status penutupan) dan `gelombang5` (angka akhir sesudah G4-fix-j) | (commit ini) |
| 4. `CLAUDE.md` Status M5, fixture v5, port, angka registri dan DEV | selesai (draf). Butir M5 ditulis ulang (gelombang 1-4, G1-G3, G4 PARTIAL, gelombang 5, CI bawaan masih M4 sampai S26b, U7, U8, port M5-D6, `heavy.sh`/`res-lock.sh`); butir Stub: 66 baris (D-4 62, diam 1, D-4+diam 3), M5 -12/+11, 10 pengecualian aktif, DEV-1..58 (56 baris), E-1..E-22; butir M4 "masih terbuka": visibilitas repo dijawab ADR 0007; tabel Perintah: baris `check-m5-docs.sh` dan `heavy.sh`, `commit-own.sh` memakai `docs/m5/owners.tsv`. Paragraf fixture v5 dan port tidak berubah (sudah benar). `check-m5-docs.sh` kerangka: 0 peringatan. S26b mencocokkan ulang angka sesudah G4-fix-j dan menulis status final | (commit ini) |
| 5a. `docs/spec-errata.md` E-22 (U8 a) dan ADR 0003 (K-M5-70) | selesai. E-22: baris tabel (bunyi U8 a, bukti `frappe/desk/doctype/tag/tag.py:DocTags.add`/`update` tanpa Comment/Version, `frappe/desk/form/load.py:get_docinfo` `tags`, spec `desk-timeline.spec.ts`), status "usulan, menunggu putusan final user", E-23 dicadangkan. ADR 0003: judul bagian aturan umum "(K-M5-52, diperluas K-M5-70)", subbagian "Perluasan K-M5-70" (pagar S-DOC-08 berbasis konfigurasi: Notification/Webhook/Server Script/Automation Flow atas User, Notification standar Error Log, User Type non-standar, Activity Log; prapemeriksaan tanpa dokumen; penegakan G4-fix-u `ce6bc47`, `3416072`, `3bf847b`), dua sisa gelombang 4 ditandai sudah diperbaiki, status M5 tabel pengecualian (10 aktif, 4 "baris dihapus" S23) | `ae7a98b` |
| 5b. `docs/m5/gaps.md` (K-M5-64) dan kerangka putusan bench | selesai. Baris owners `S26 docs/m5/gaps.md` lewat `-s ORCH` (izin prompt gelombang 5; `commit-own-test.sh` kasus 9: S26 15 baris, gaps.md diterima S26, 815 lulus 0 gagal). `docs/m5/gaps.md` bagian baru "Celah penutupan M5": C-M5-1 langkah persiapan per sisi (K-M5-64, M6; lima skenario M6 dan uji DB `g3fixu_*`/`g4fixu_*` yang menutupinya, usulan field `prepare`/`site_config` per sisi), C-M5-2 dua belas celah harness/CI lain (E4 `DdlSnapshot` M6, A9 M7, `DIFFTEST_ORACLE_CACHE_CLEAR=0` tanpa baris history, pembersih cache live pertama di gladi ulang, rekaman method campuran, E11, E6, B3 DEV-48, Submission Queue, controller Document Naming Rule, biaya DEV-50, `check_path_safety`). `docs/bench.md` 11.8: tiga baris `- **Putusan M5 ...**` berisi isian `{{diisi S26b:bench: ...}}` (peringatan check-m5-docs jadi isian S26b) | `d3aeadb` |
| 5c. `docs/upstream-map.md`, notice/deps, calon laporan bug upstream, daftar 5xx tiruan | selesai untuk HEAD saat ini. `docs/upstream-map.md`: baris "Perbaikan review G4 (G4-fix-u M5, gelombang 5)" dan "Harness review G4 (G4-fix-h M5, gelombang 5; harness, bukan port)" dari bagian "Upstream map" `handoff-g4fixu.md`/`handoff-g4fixh.md` (setiap fungsi Karat dan upstream yang dirujuk diperiksa ada dengan `grep`), paragraf penutup gelombang 5; entri G4-fix-j (masih berjalan) untuk S26b. `THIRD_PARTY_NOTICES.md` diperiksa tanpa perubahan: bagian zxcvbn-python, zxcvbn Dropbox, RQ, croniter, pytz, markdown2, python-dateutil, sqlparse, Pygments, CPython (port `pyre`, `dateutil/iso.rs`) dan inventaris K-GATE2-14 lengkap untuk port M5 di HEAD. `docs/deps.md` (milik ORCH) diperiksa: crate baru di `Cargo.lock` sejak stempel M4 `9f123c9` (`rpassword`, `rtoolbox`, `fancy-regex`, `bit-set`, `bit-vec`; `karat-zxcvbn` crate workspace) semuanya punya baris. Calon laporan bug upstream dan daftar 5xx tiruan ditulis di laporan bagian 7 (butir 2) | `bb2830f` |
| 6. Pemeriksaan akhir (check-m5-docs draf, `KARAT_STUB_GATE=M5` `stub_registry`) | selesai untuk HEAD `2da7a2b` (commit laporan draf): `scripts/check-m5-docs.sh` mode draf LULUS, 0 peringatan, 69 isian S26b (bench 10, gelombang5 19, stempel 40); `--self-test` 77 lulus 0 gagal; `PATH=~/.cargo/bin:$PATH KARAT_STUB_GATE=M5 scripts/heavy.sh cargo test -p karat-cli --test stub_registry` 15 lulus 0 gagal (build 1 m 08 dtk; pohon kerja memuat WIP G4-fix-j di `karat-core`, `docs/stubs.md` tidak berubah dari HEAD); `git diff --check` bersih | (commit ini) |

## Data

Sumber dan perintah (semua ringan, tanpa oracle, OE, DB, atau port):

- `python3 -I scripts/report/ci-stats.py --milestone M5` dan `--since 20261213T090000Z`: sejak stempel M4 37 run
  (gerbang M4 29: 9 full, 22 lulus, 7 gagal; gerbang M5 8: 2 full, 3 lulus, 5 gagal). Penyebab lima run M5 gagal:
  `admin_db` (`b4b5e9f`, `28390e7`, diperbaiki G4 `274c046`), W7 binary `ciopt` basi, W7b G4-A/B/C (laporan 7.2).
- `python3 -I scripts/report/loc.py snapshot` di `9f123c9` dan HEAD `bb2830f`: produksi 114.719 -> 171.245 (harness
  16.642 -> 22.583), uji 58.297 -> 97.531, uji Rust 1.420 -> 2.052, skenario 540 -> 682, spec E2E 14 -> 24; 627
  commit `9f123c9..bb2830f`.
- Stub M5: ID baris `docs/stubs.md` di `9f123c9` vs HEAD (12 dihapus, 11 baru), ditambah gabungan ID dari setiap
  commit yang menyentuh `docs/stubs.md` sejak `9f123c9` (78 ID; tidak ada baris yang lahir dan hilang di dalam M5).
- Waktu per workflow: [handoff-keputusan.md](handoff-keputusan.md) bagian 1 (enam workflow selesai, dijumlah S26a):
  201 entri agen, jam aktif ±51,9 (±9,1 H), agen-jam ±124,7. `wf_abcae2f0-6ad` (gelombang 5) belum dihitung.
- Biaya: hanya biaya sementara G1 ($618, handoff-wave1 bagian 6) yang tercatat; G2-G4 tidak mencatat biaya sementara.
  S26a tidak menjalankan `scripts/report/cost.py` (titik potong = commit stempel S26b).
- Review: bagian "Ringkasan" review-g1..g4 dan bagian 3 review-g0 (laporan 7.1).
- Rasio ukuran per gelombang: handoff-wave1..4 bagian 7 (1,35x, 1,29x, 1,39x, 1,47x; kumulatif 1,36x).

## Isian yang menunggu S26b

Hitungan `check-m5-docs.sh` mode draf di HEAD S26a: 69 isian (bench 10, gelombang5 19, stempel 40): laporan 64 (bench
7, gelombang5 18, stempel 39), `docs/bench.md` 11.8 tiga (bench), `CHANGELOG.md` dua (stempel 1, gelombang5 1).
Mode pra-stempel hanya membolehkan `stempel`; mode final tanpa isian.

Catatan untuk S26b:

1. **Bagian 13 laporan, bentuk yang dibaca mode final** (`check_history`, `check_stamp_diff`): baris
   `- HEAD kode akhir (`rev_ci`): `<hash>`` (hash dalam backtick, 7-40 hex); butir `- Tiga run ...` dengan tepat tiga
   stempel CI (run full `KARAT_MILESTONE=M5` berturut-turut, rev sama dengan `rev_ci`, total <= 3.300 dtk, tanpa
   `rust:uji-db dilewati`, semua baris `acceptance:*` `ok`, acceptance ber-spec punya `ok oracle` dan `ok karat`,
   `penjaga:tengah-malam` ada dan `ok`, `rust:check-m5-docs` bukan kerangka dan LULUS); butir
   `- `git diff --name-only <rev_ci>..HEAD`: ...` berisi path ber-backtick yang himpunannya sama persis dengan keluaran
   `git diff --name-only <rev_ci> HEAD` saat `ci.sh rust` commit stempel berjalan, dan semuanya di `docs/`,
   `CHANGELOG.md`, `CLAUDE.md`.
2. **Status acceptance**: selama U8 b-d belum diputuskan user, sel 2/3/5 wajib tetap berawalan "lulus menurut tafsir U8
   b–d, menunggu user"; sesudah diputuskan, frasa "menunggu user" ditolak. Sel 4 yang lulus wajib menyebut E-22.
3. **Daftar periksa review G4 4.4** di laporan 7.1 (B6, B8, B9, B11, E7, E9, E10, E13, E14, E15): status diisi dari
   hasil gladi ulang G4 (agen gerbang menulisnya di handoff-nya; laporan milik S26) dan pemeriksaan S26b.
4. **Teks registri review G4 4.5 lensa A**: sel S-DOC-20 `|x|` tanpa escape dan kalimat S-AUTH-13 belum disentuh S26a,
   karena G4-fix-j sedang mengerjakan S-DOC-20 (K-M5-63 c); pemeriksaan akhir registri S26b sesudah G4-fix-j.
5. **Angka**: registri, DEV, upstream map, dan `CLAUDE.md`/`CHANGELOG.md` dicocokkan ulang sesudah G4-fix-j (isian
   `gelombang5`); `CLAUDE.md` butir M5 ditulis ulang menjadi "selesai" dengan stempel, gerbang CI bawaan M5.
6. **Biaya dan waktu**: `cost.py` dan hitungan jam aktif semua workflow M5 sampai titik potong commit stempel, termasuk
   `wf_abcae2f0-6ad`; tabel 3.1, 3.2, 3.4, dan bagian 4 laporan.
7. **Bench**: `docs/bench.md` 11.8 tiga baris `- **Putusan M5 ...**` wajib merujuk `target/bench/<stempel>/` yang
   ringkasannya ada di `docs/bench/` (mode pra-stempel dan final).

## Permintaan ke tahap lain

1. **ORCH** (`docs/deps.md`, `Cargo.toml` milik ORCH, M5-D22 e): pohon kerja saat S26a memuat WIP G4-fix-j yang
   menambah `fancy-regex.workspace = true` ke `crates/karat-core/Cargo.toml` (`pyre::PyRegex` dipindah dari
   `karat-desk`). Bila itu di-commit, baris `fancy-regex` di `docs/deps.md` ("tetap dependency karat-desk, K-M5-54")
   perlu kolom "Dipakai di" `karat-core`. Juga berkas baru `crates/karat-core/src/pyre_case.rs`/`pyre_regex.rs`: bila
   memuat port perilaku CPython di luar yang sudah disebut, bagian CPython `THIRD_PARTY_NOTICES.md` (S26 memeriksa ulang
   di S26b).
2. **G4-fix-j**: bagian "Upstream map" handoff-nya untuk digabung S26b ke `docs/upstream-map.md` (paragraf penutup sudah
   menyebut entri G4-fix-j menunggu S26b), dan ringkasan stub/DEV yang diubah untuk isian `gelombang5` laporan.
3. **Agen gladi ulang G4**: status butir review-g4 4.4 (B6, B8, B9, B11, E7, E9, E10, E13, E14, E15) dan apakah G4-C
   berulang, ditulis di handoff-nya supaya S26b menyalinnya ke laporan 7.1 dan 7.3.
4. **ORCH** (informasi): baris owners `S26 docs/m5/gaps.md` ditambah lewat `-s ORCH` di `8d58df0` atas izin prompt
   gelombang 5; `commit-own-test.sh` kasus 9 diperbarui (815 lulus, 0 gagal).

## Lingkungan

- Sumber daya: tidak memakai oracle hidup, OE, slot `res-lock`, port (19326 tidak dipakai), DB (`karat_m5s26` tidak
  dibuat), maupun Redis. Satu perintah berat: `scripts/heavy.sh cargo test -p karat-cli --test stub_registry` (1 m 08
  dtk). Percobaan pertama gagal `Failed to find executable cargo` karena `cargo` tidak ada di PATH scope systemd
  `heavy.sh` (sama dengan catatan G4 di handoff-wave4 bagian 2); diulang dengan `PATH=$HOME/.cargo/bin:$PATH`.
- Agen lain di pohon kerja yang sama: G4-fix-j (WIP di `crates/karat-core`, `crates/karat-desk/src/www/redirect.rs`,
  `crates/karat-doc/src/website_settings.rs`, `oracle/scripts/gen_redirect_regex_corpus.py`, `Cargo.lock`, berkas baru
  `pyre_case.rs`/`pyre_regex.rs`); S26a tidak menyentuhnya dan hanya meng-commit path miliknya lewat `commit-own.sh`.
  Skrip bersama (`scripts/check-m5-docs.sh`, `scripts/commit-own-test.sh`, `docs/m5/owners.tsv`) dipasang dengan berkas
  baru lalu `mv` atomik di bawah `flock` `target/locks/<nama>.lock` (M5-D22 f). Tidak ada `ci.sh full` yang berjalan
  saat S26a meng-commit.
- Scratch `m5-S26a` (±444 KB: pesan commit, salinan uji `check-m5-docs.sh` dan `commit-own-test.sh`, salinan laporan,
  log uji; tanpa biner atau rahasia) dihapus S26a sesudah commit terakhirnya; hasilnya di laporan akhir S26a ke
  orchestrator.
- `bash -n scripts/check-m5-docs.sh` tidak dipakai sebagai bukti: berkas itu
  sengaja berisi Python sesudah `exit` (sama dengan aslinya), jadi `bash -n` gagal oleh rancangan.

## S26b (penutupan M5: bawaan M5, bench resmi, tiga run, commit stempel)

Tahap S26b (gelombang 5b, sesudah gladi ulang G4 ke-2 LULUS `00c0ffe`; K-M5-66 butir 6, K-M5-82 a, K-M5-89 a),
20 Desember 2026, mulai 15.10 WIB, satu-satunya agen yang berjalan. Port 19326 (proses kedua 19426), DB `karat_m5s26`;
jendela eksklusif oracle dan pemulihan oracle seperti agen gerbang. Commit `-s S26` untuk path S26 dan `-s G5` untuk
perbaikan integrasi kecil (baris owners `G5 *`). Selama `ci.sh full` berjalan catatan ditulis di scratch `m5-s26b/`
dan di-commit sesudah run. Acuan: plan bagian 3.2 S26 dan bagian 11 "Prosedur" S26b, M5-D3, M5-D23 a/c, K-M5-60,
K-M5-82..K-M5-89, handoff-wave4 bagian 11, 13, 14, review-g4 bagian 6.

### Progres S26b

| Butir | Status | Commit |
| --- | --- | --- |
| 1. Bawaan `KARAT_MILESTONE`/`KARAT_STUB_GATE` M5 (`scripts/ci.sh`), cabang mode laporan `@M5` dihapus (`e2e/scripts/run-tagged.sh`, batas H9 `@M5` `scripts/e2e-karat.sh`, uji runner), `check-m5-docs.sh` mode final terpasang (kerangka selalu GAGAL; override, `pembersih:oracle-cache`, `GAGAL batas-waktu`, `harus diulang`, `tidak-sah`) | kode selesai 15.20: `check-m5-docs.sh --self-test` 86/0 (77 -> 86; mutasi: tanpa pengecualian `NOT_RUN` 2 gagal, tanpa cek `pembersih:oracle-cache` 1 gagal, tanpa cek `batas-waktu` 1 gagal, kerangka diterima 4 gagal), `ci-e2e-report-test.sh` 130/0 (105 -> 130), `ci-parallel-test.sh` 260/0. **Selesai 15.31**: `scripts/heavy.sh make check` rc 0 (68 dtk; 2.069 lulus, 0 gagal, 4 diabaikan); `KARAT_CI_DB=karat_m5s26 KARAT_CI_SITES_DIR=var/sites-karat_m5s26 KARAT_CI_SMOKE_PORT=19326 scripts/heavy.sh scripts/ci.sh rust` LULUS `20261220T082159Z` (`68f9440`, 559 dtk; baris `gerbang M5 rust` tanpa `KARAT_MILESTONE`, `rust:check-m5-docs draf ... 69 isian S26b ... LULUS`, `rust:m4-docs` final LULUS, acceptance 3 ok I0 10,0 dtk) | `a4161cc`, `68f9440` |
| 2. Bench resmi (build release `/mnt`, T1-T12, M1-M4, M5a-M5d, E-20) | **selesai 16.16** (rc 0): `BENCH_BUILD=1 BENCH_DB=karat_m5s26 BENCH_PORT=19326 BENCH_STAMP=s26-20261220T083204Z make bench ARGS="--points all --mem m5,M3,M4"`, HEAD `68f9440`, binary `/mnt/01DBBA1D2B3C1F60/karat-release/release/karat` sha256 `715f7592...51f87be8`; build release 15.32-15.41, tiga putaran mulai 15.41 (tunda penjaga beban 15/60/75 dtk). Beban awal 15.31: load average 1,15/1,79/1,64, `MemAvailable` ±7,8 GiB, swap terpakai ±8,4 GiB, `docker ps` hanya oracle hidup, `karat-redis-cache-1`, Postiz, Temporal, n8n; container `youthful_noyce` tidak ada (K-M5-82 i, E10). Hasil: semua kriteria NFR-2/E-20 lulus (T1 c = 8 5,86x, T3 1,70x, T6 1,54x, T12 6,07x; p99 getdoc di bawah oracle; idle 95,1 MB, M5d 129,0 MB sah 50 siklus, `m5d_non2xx` 0); margin T6 2,7 % (struktural, sama dengan G3 1,54x) dilaporkan ke orchestrator karena K-M5-82 i menyebut "margin < 10 %" untuk bench saat container hidup. Putusan di `docs/bench.md` 11.8 dan laporan bagian 5; ringkasan `docs/bench/s26-20261220T083204Z.tsv` | (commit pra-stempel) |
| 3. Laporan pra-stempel, HEAD kode akhir dibekukan, jendela dan tiga run `ci.sh full` | **selesai** 18.50: tiga run `20261220T092501Z` 2.873 dtk (47,9 menit); `20261220T101419Z` 2.829 dtk (47,1 menit); `20261220T110252Z` 2.837 dtk (47,3 menit) LULUS untuk `rev_ci` `98db3a4` (rincian di bawah). Laporan pra-stempel: isian `bench` dan `gelombang5` terisi (gabungan upstream-map G4-fix-j 5a dan 5b ketiga lajur, teks registri S-DOC-20/S-HTTP-05/DEV-29/DEV-46, gaps.md C-M5-2 18 baris, laporan 7.1 dan 7.5, notice CPython 5b, `docs/bench.md` 11.8, `docs/difftest.md` catatan `--repeat`); `check-m5-docs.sh --mode pra-stempel` LULUS. Commit pra-stempel `98db3a4` = HEAD kode akhir (`rev_ci`); tiga run dicatat di scratch lalu di commit stempel | `c22d767`, `98db3a4` |
| 4. Biaya (`cost.py`, perkiraan dan final) | perkiraan 16.17 (titik potong 2026-12-20T09:17:43Z): total semua label $6.622 setara API, M5 $2.609 (workflow $2.499, orchestrator $84, kompaksi $26), 218 entri agen di delapan workflow M5. **Final** (titik potong 2026-12-20T11:52:01Z = tanggal commit stempel): M5 $2.641, semua label $6.654 (laporan bagian 4) | (commit stempel) |
| 5. Laporan final, commit stempel, `ci.sh rust` HEAD akhir, `check-m5-docs.sh --final` | laporan final dan commit stempel (commit ini); sebelum commit `check-m5-docs.sh --mode final` di pohon kerja hanya boleh gagal di pemeriksaan `git diff --name-only <rev_ci> HEAD` (HEAD belum maju). `scripts/check-m5-docs.sh --final` dan `ci.sh rust` (tahap `rust` menjalankannya dalam mode final) untuk commit stempel dijalankan sesudahnya; hasilnya di `target/ci/history.tsv` dan laporan akhir S26b ke orchestrator | (commit stempel) |
| 6. Pembersihan | jendela oracle ditutup 18.50 sesudah langkah akhir M5-D5 a (oracle pristine, `.dirty` dihapus); DB, site, dan Redis `karat_m5s26*` dibersihkan sesudah `ci.sh rust` commit stempel (laporan akhir S26b) | |

### Tiga run penutupan (M5-D23 a)

Jendela eksklusif `S26b-m5` dibuka 16.24 (`ORACLE_WINDOW_MAX=14400`). Pemulihan pembuka (`restore_oracle`, 36,8 dtk):
`reset-db` 2 DML (sisa login bench resmi ke oracle hidup), 6 berkas site dipulihkan; sesudahnya `verify-v5` JUMLAH BEDA
0, counter sama dengan DB pristine pribadi `karat_m5s26_pristine` (94 entri: `tabSeries` '' 12, `KT-` 2,
`KT-SER-2026-` 3, `KTS-` 7; DNR `kt-rule-naming` 0; Dashboard Settings 0), berkas cocok `fixtures/files-v4.sha256`,
`reset-db --verify-only` cocok `fixtures/pristine-v5.sums`, `tabSessions` 0. Setiap run dijalankan lewat
`scripts/heavy.sh <scratch>/ci-run.sh full`, yaitu `scripts/ci.sh full` dengan `KARAT_MILESTONE`, `KARAT_STUB_GATE`,
`DIFFTEST_PRISTINE_DB`, `KARAT_DB_MAX_CONNECTIONS`, `DIFFTEST_ORACLE_CACHE_CLEAR`, dan `KARAT_CI_MIDNIGHT_GUARD` dikosongkan
(gerbang bawaan M5), `KARAT_ORACLE_WINDOW` dari jendela, dan penanda `.dirty` ditulis ulang sebelum run. Tree bersih
dan HEAD `98db3a4` di ketiga run; tidak ada commit selama run.

| Run | WIB | Stempel | Total | Beban awal (load 1/5/15; MemAvailable) | Rincian |
| --- | --- | --- | --- | --- | --- |
| R1 | 16.25-17.12 | `20261220T092501Z` | 2.873 dtk | 3,26/1,84/2,36; 7,7 GiB | rust 392; self-check 1488; oracle vs Karat 954; acceptance 3 I0 9,3 dtk, 13/13 slot, enqueue 16 = SJL 16; acceptance 5 312 dtk; `difftest:5xx` 501=8 khusus-karat=0 tiruan-oracle=606; `d4-log` tegas 8 baris; h9 tegas 0 isu |
| R2 | 17.14-18.01 | `20261220T101419Z` | 2.829 dtk | 1,80/2,14/2,22; 7,8 GiB | rust 378; self-check 1456; oracle vs Karat 958; acceptance 3 I0 10,0 dtk, 13/13 slot, enqueue 16 = SJL 16; acceptance 5 303 dtk; `difftest:5xx` 501=8 khusus-karat=0 tiruan-oracle=606; `d4-log` tegas 8 baris; h9 tegas 0 isu |
| R3 | 18.02-18.50 | `20261220T110252Z` | 2.837 dtk | 1,91/2,35/2,27; 6,3 GiB | rust 380; self-check 1452; oracle vs Karat 969; acceptance 3 I0 9,7 dtk, 12/12 slot, enqueue 16 = SJL 16; acceptance 5 292 dtk; `difftest:5xx` 501=8 khusus-karat=0 tiruan-oracle=606; `d4-log` tegas 8 baris; h9 tegas 0 isu |

Di ketiga run: baris `gerbang M5 oracle rust e2e-oracle audit difftest e2e-karat backup-rt rust-db`, penjaga tengah
malam `ok` (full, self-check, oracle vs Karat), pembersih cache oracle `clear_global_cache` sebelum self-check dan oracle
vs Karat, `rust:check-m5-docs` pra-stempel LULUS (40 isian stempel), `rust:m4-docs` final LULUS, acceptance 1/2/4
`ok oracle` dan `ok karat`, isolasi opt-in 3/3 LULUS, P1-P4 kedua sisi `ok`, `difftest:roundtrip ok`,
`difftest:di-atas-gerbang 0/6` (tidak bergerbang). G4-C (`write/user/self_settings`) tidak berulang. E-18: daftar
langkah 5xx tiruan per skenario identik di ketiga run dan sama dengan gladi ulang ke-2 (M5 61 langkah di 31 skenario).
Container `youthful_noyce` tidak ada di ketiga run.

Langkah akhir M5-D5 a sesudah R3: penanda `.dirty` ditulis ulang, `restore_oracle`, verifikasi yang sama dengan
pemulihan pembuka (semuanya cocok), `.dirty` dihapus, jendela ditutup 18.50; tidak ada `.window`/`.dirty` tersisa.

### Biaya dan waktu

Perkiraan sebelum stempel dan angka final: laporan bagian 3 dan 4 (titik potong = tanggal commit stempel, pola M4).
Jam aktif dihitung ulang dengan aturan handoff-keputusan bagian 1 (skrip kecil di scratch, tidak di-commit).

### Lingkungan S26b

- Satu-satunya agen sepanjang S26b; layanan produksi host (Postiz, Temporal, n8n, Redis/MariaDB oracle, Redis Karat)
  tetap hidup. Disk root sisa ±11 GB; target build release `/mnt/01DBBA1D2B3C1F60/karat-release` 8,0 GB (7,6 GB sebelum build ulang S26b)
  (dibiarkan untuk bench berikutnya, bukan disk root).
- Tidak ada izin yang ditolak sampai commit stempel. Tidak ada `docker stop/kill/rm`, `FLUSHALL`, atau push.
- Commit G5 `c22d767`: commit pertama lewat `commit-own.sh` (`ba87fff`) memakai berkas pesan tanpa baris kosong
  sesudah judul, sehingga judulnya memuat seluruh badan. Commit itu dibangun ulang sebelum commit lain dengan tree yang
  sama (`git commit-tree` + `git update-ref` CAS, mekanisme yang sama dengan `commit-own.sh`); `ba87fff` tidak dipakai.
- `check-m5-docs.sh --mode final` di pohon kerja sebelum commit stempel hanya boleh gagal di pemeriksaan `git diff --name-only <rev_ci> HEAD` (HEAD belum maju); hasil `--final` dan `ci.sh rust` sesudah commit di laporan akhir S26b ke orchestrator.

### Pembersihan

Sesudah `ci.sh rust` commit stempel (dicatat di laporan akhir S26b ke orchestrator, karena tidak bisa dimuat di commit
yang diperiksanya): DB `karat_m5s26` dan `karat_m5s26_pristine` beserta user `@'%'` dan `@'10.0.2.1'`,
`var/sites-karat_m5s26`, kunci Redis `karat_m5s26|*`, proses di port 19326/19426, dan scratch S26b. Target release di
`/mnt` dibiarkan.

### Untuk orchestrator

1. **Push**: S26b tidak push. `rev_ci` `98db3a4` dan commit stempel siap di-push orchestrator sesudah konfirmasi user.
2. **NFR-2 T6** (K-M5-82 i): T6 1,54x, margin 2,7 % di atas ambang E-20, di bench bersih (container `youthful_noyce`
   tidak hidup). S26b tidak mengulang bench karena syarat K-M5-82 i terkait container itu; putusan bench ulang di
   orchestrator/user (laporan bagian 11).
3. **Perkiraan**: rasio akhir M5 terhadap revisi Gate 1 dan proyeksi M6 di laporan bagian 3.4 dan 11; ujung atas
   proyeksi M6 melewati kriteria berhenti yang diusulkan, jadi keputusan lanjut ke M6 dan perkiraannya di user.
4. Menunggu user: U8 b-d, E-22, Q1, E-1..E-13, GHSA, calon laporan bug upstream (laporan bagian 11).
