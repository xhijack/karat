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
| 2. Draf `docs/m5/report.md` (status "draf") | belum | |
| 3. `CHANGELOG.md` bagian M5 | selesai (draf). Bagian `### M5` sebelum M4: tabel 13 FR (FR-DESK-7..9, FR-DB-8, FR-JOB-1..3, FR-AUTH-6/7, FR-CLI-1 U7, FR-CLI-5/9/10) plus baris controller inti `SPEC.md:411` (14 controller dan promosi M5-D17), contoh commit diperiksa `git log 9f123c9..HEAD --grep`; stub M5 (12 dihapus, 11 baru, dihitung dari `docs/stubs.md` `9f123c9` vs HEAD; tidak ada baris yang lahir dan hilang di dalam M5), DEV-46..58, E-22, ADR 0007-0009, infrastruktur. Dua isian: `stempel` (status penutupan) dan `gelombang5` (angka akhir sesudah G4-fix-j) | (commit ini) |
| 4. `CLAUDE.md` Status M5, fixture v5, port, angka registri dan DEV | selesai (draf). Butir M5 ditulis ulang (gelombang 1-4, G1-G3, G4 PARTIAL, gelombang 5, CI bawaan masih M4 sampai S26b, U7, U8, port M5-D6, `heavy.sh`/`res-lock.sh`); butir Stub: 66 baris (D-4 62, diam 1, D-4+diam 3), M5 -12/+11, 10 pengecualian aktif, DEV-1..58 (56 baris), E-1..E-22; butir M4 "masih terbuka": visibilitas repo dijawab ADR 0007; tabel Perintah: baris `check-m5-docs.sh` dan `heavy.sh`, `commit-own.sh` memakai `docs/m5/owners.tsv`. Paragraf fixture v5 dan port tidak berubah (sudah benar). `check-m5-docs.sh` kerangka: 0 peringatan. S26b mencocokkan ulang angka sesudah G4-fix-j dan menulis status final | (commit ini) |
| 5a. `docs/spec-errata.md` E-22 (U8 a) dan ADR 0003 (K-M5-70) | selesai. E-22: baris tabel (bunyi U8 a, bukti `frappe/desk/doctype/tag/tag.py:DocTags.add`/`update` tanpa Comment/Version, `frappe/desk/form/load.py:get_docinfo` `tags`, spec `desk-timeline.spec.ts`), status "usulan, menunggu putusan final user", E-23 dicadangkan. ADR 0003: judul bagian aturan umum "(K-M5-52, diperluas K-M5-70)", subbagian "Perluasan K-M5-70" (pagar S-DOC-08 berbasis konfigurasi: Notification/Webhook/Server Script/Automation Flow atas User, Notification standar Error Log, User Type non-standar, Activity Log; prapemeriksaan tanpa dokumen; penegakan G4-fix-u `ce6bc47`, `3416072`, `3bf847b`), dua sisa gelombang 4 ditandai sudah diperbaiki, status M5 tabel pengecualian (10 aktif, 4 "baris dihapus" S23) | `ae7a98b` |
| 5b. `docs/m5/gaps.md` (K-M5-64) dan kerangka putusan bench | selesai. Baris owners `S26 docs/m5/gaps.md` lewat `-s ORCH` (izin prompt gelombang 5; `commit-own-test.sh` kasus 9: S26 15 baris, gaps.md diterima S26, 815 lulus 0 gagal). `docs/m5/gaps.md` bagian baru "Celah penutupan M5": C-M5-1 langkah persiapan per sisi (K-M5-64, M6; lima skenario M6 dan uji DB `g3fixu_*`/`g4fixu_*` yang menutupinya, usulan field `prepare`/`site_config` per sisi), C-M5-2 dua belas celah harness/CI lain (E4 `DdlSnapshot` M6, A9 M7, `DIFFTEST_ORACLE_CACHE_CLEAR=0` tanpa baris history, pembersih cache live pertama di gladi ulang, rekaman method campuran, E11, E6, B3 DEV-48, Submission Queue, controller Document Naming Rule, biaya DEV-50, `check_path_safety`). `docs/bench.md` 11.8: tiga baris `- **Putusan M5 ...**` berisi isian `{{diisi S26b:bench: ...}}` (peringatan check-m5-docs jadi isian S26b) | `d3aeadb` |
| 5c. `docs/upstream-map.md`, notice/deps, calon laporan bug upstream, daftar 5xx tiruan | selesai untuk HEAD saat ini. `docs/upstream-map.md`: baris "Perbaikan review G4 (G4-fix-u M5, gelombang 5)" dan "Harness review G4 (G4-fix-h M5, gelombang 5; harness, bukan port)" dari bagian "Upstream map" `handoff-g4fixu.md`/`handoff-g4fixh.md` (setiap fungsi Karat dan upstream yang dirujuk diperiksa ada dengan `grep`), paragraf penutup gelombang 5; entri G4-fix-j (masih berjalan) untuk S26b. `THIRD_PARTY_NOTICES.md` diperiksa tanpa perubahan: bagian zxcvbn-python, zxcvbn Dropbox, RQ, croniter, pytz, markdown2, python-dateutil, sqlparse, Pygments, CPython (port `pyre`, `dateutil/iso.rs`) dan inventaris K-GATE2-14 lengkap untuk port M5 di HEAD. `docs/deps.md` (milik ORCH) diperiksa: crate baru di `Cargo.lock` sejak stempel M4 `9f123c9` (`rpassword`, `rtoolbox`, `fancy-regex`, `bit-set`, `bit-vec`; `karat-zxcvbn` crate workspace) semuanya punya baris. Calon laporan bug upstream dan daftar 5xx tiruan ditulis di laporan bagian 7 (butir 2) | `bb2830f` |
| 6. Pemeriksaan akhir (check-m5-docs draf, `KARAT_STUB_GATE=M5` `stub_registry`) | belum | |

## Data

(diisi per butir)

## Isian yang menunggu S26b

(diisi per butir)

## Permintaan ke tahap lain

(diisi bila ada)

## Lingkungan

(diisi selama tahap)
