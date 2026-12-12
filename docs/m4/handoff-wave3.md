# Serah terima gelombang 3 M4 (gerbang G3)

Agen gerbang G3, 12 Desember 2026. Port 18530 (proses kedua 18630), DB `karat_m4g3` (dibersihkan di akhir). Acuan:
[plan.md](plan.md) bagian 3.3 baris G3, M4-D3 (gerbang flake), M4-D4 (a), M4-D15, M4-D20, M4-D22, serta keputusan
orchestrator K-G2-10..13 dan K-W3-1..9 ([decisions.md](decisions.md)). G3 satu-satunya agen yang berjalan.

Dokumen ini merangkum gelombang 3 (S9, S11, S14, S15, S17, ditambah G2-fix) dan hasil G3. Rincian per tahap tetap di
`handoff-<tahap>.md`. Review adversarial gelombang 3 tidak dijalankan G3 (orchestrator yang menjalankannya).

## 1. Syarat lanjut G3

| Syarat (plan 3.3 G3 dan tugas) | Hasil |
| --- | --- |
| `KARAT_MILESTONE=M3 scripts/ci.sh full` lulus | **Lulus**, `185344f`, stempel `20261212T120745Z`, "ci: LULUS untuk 185344f", dengan `e2e-karat` paralel (K-G2-10). Run pertama (`20261212T112930Z`, `4b52c7b`) gagal hanya di `e2e-karat` karena bug runner paralel (bagian 3.6), sudah diperbaiki. Commit sesudah `185344f` hanya uji runner CI, dokumen, dan bench; tahap cepat `scripts/ci.sh` di HEAD akhir: `KARAT_MILESTONE=M3 scripts/ci.sh` (rust + audit) **LULUS untuk `5fb0fd9`** (stempel `20261212T135914Z`, 127 dtk; memuat perbaikan `74562d8`) |
| Laporan aturan 7–9 (`stub_registry`, `KARAT_STUB_REPORT=1`) tanpa pelanggaran, kecuali baris yang menunggu U4b | **0 pelanggaran** (sebelum G3: 5, semuanya baris multi-pemilik S-DOC-12, S-HTTP-02, S-HTTP-21, S-MISC-04, S-PERM-01; diterapkan `af2f293`). Registri 67 baris (sesudah S-WWW-04 dihapus), kelas D-4 57, diam 6, D-4+diam 4; 13 pengecualian biaya bernama (U4b) di tabel ADR 0003. `KARAT_STUB_GATE=M4` juga lulus (tidak ada baris ber-"Dihapus di" M4) |
| Tidak ada hasil berbeda antar-ulangan yang belum punya pemilik | **Ya.** Skenario M4 `--self-check --repeat 3` berpemulihan 447/447. Spec @M4 `--repeat-each=3`: oracle 30/30; Karat 29/30 di run pertama (satu ulangan `www-user-limited` gagal karena race di spec, pemilik G3, diperbaiki `0aae4ba`), lalu 30/30. Bagian 3.3 |

## 2. Commit G3

Semua lewat `scripts/commit-own.sh -s G3` (baris `G3 *` di `owners.tsv`).

| Commit | Isi |
| --- | --- |
| `44ee2ea` | K-W3-4: titik panggil `EmailFrames::RunDocMethod`/`RunDocMethodV2` di `handler.rs` (permintaan R1 S15); `write/validate/review_email_recursion_paths` 25/25 |
| `590e292` | Permintaan 1, 2, 4 S9: `clear_doctype_notifications` Error Log, `make_perm_log` Report, global search Report diam; uji DB `log_error_membersihkan_notification_count_db` |
| `6918ef9` | K-W3-5: titik panggil `www/settings.rs:header_footer_items` (U4a S14), baris S-WWW-04 dihapus |
| `d09c44b` | Titik panggil B7 (`login.rs:login_manager` → `get_user_info_cached`), asersi `auth_db.rs` |
| `1e746a3` | K-W3-7: `scripts/gen-mimetypes.sh --check` di tahap `rust` CI; komentar STUB S-HTTP-13 `response.rs` |
| `567e07c` | K-G2-12: langkah realtime tanpa `require`/`expect_none` ditolak validasi skema; `expect_none` wajib `within_ms` ≥ 500 |
| `449030a` | K-W3-1..9 di `decisions.md`; `owners.tsv` K-W3-2/K-W3-3 |
| `b6c3454` | K-W3-1: DEV-42 |
| `af2f293` | Registri multi-pemilik gelombang 3 (M4-D22 a) |
| `af4b844` | Upstream map gelombang 3 (M4-D22 b) |
| `1f1cc07` | Verifikasi tulis B-2: update Single mempertahankan nama yang diminta; skenario `write/lifecycle/single_named_write` |
| `e50aba9` | `interfaces.md` dicocokkan dengan HEAD (bagian 13 baru) |
| `0aae4ba` | Gerbang flake: `www-user-limited.spec.ts` menunggu login ulang lewat pathname |
| `b1fa017` | Gerbang flake: `e2e/scripts/run-tagged.sh` tidak keluar 1 pada mode bergerbang yang lulus; uji `ci-e2e-report-test.sh` kasus 3 |
| `4b52c7b` | Hasil verifikasi tulis review G2 di `review-g2.md` bagian 7 |
| `185344f` | K-G2-10: `run_pair` memulihkan `karat_dev` dengan `ALLOW_KARAT_DEV=1` |
| `74562d8` | K-G2-10: `ci-parallel-test.sh` tidak mewarisi `CI_SERIAL` |
| `5fb0fd9` | Bench ulang: `docs/bench.md` bagian 7, `docs/bench/20261212T133213Z.tsv` |
| (commit ini) | `docs/m4/handoff-wave3.md` |

## 3. Jendela G3 (`G3-wave3`)

Dibuka 10:36:51Z (token `w20261212T103651-1717335-155824872`, penahan pid 1717348, batas 14.400 detik). Semua langkah
oracle eksklusif G3 berjalan di jendela ini. `tabSessions` oracle saat dibuka: 26 baris (Administrator, user_limited,
user_perm; 6 baris 15:32–16:19 WIB dari run sebelum perbaikan teardown `13eb95d`, sisanya 16:42–16:54 WIB dari run
tahap gelombang 3), semuanya hilang di pemulihan pertama. Oracle juga masih memuat jejak insiden S9 (seed
`kt4-report-limited`, `tabVersion` `1f4278ol48`, handoff-s09.md "Insiden"); jejak itu hilang di pemulihan pertama dan
dicek lagi di langkah akhir (bagian 3.7).

### 3.1 Skenario `isolation: reset` gelombang 3 (langkah 2a)

Lima belas skenario (S9 4, S14 1, S15 8 + 2 lama yang langkah realtime-nya diberi `require`; S11, S17, G2-fix tidak
punya), `DIFFTEST_RESTORE=all`, DB pristine `karat_m4g3_pristine`:

| Run | Hasil |
| --- | --- |
| Self-check oracle | **15/15 lulus**, 133 PASS, 0 FAIL, 0 DEV; 165 dtk |
| Oracle vs Karat (`karat_m4g3`, `--milestone M4`) | **13/13 bergerbang lulus**; 2 skenario M5 gagal di luar gerbang sesuai label: `write/naming/review_dnr_sanitize_column_upper` (S-META-09, langkah 1 501) dan `write/www/login_footer_topbar` (simpan Website Settings D-4 S-DOC-12, langkah 1 501, langkah 2 ikut beda karena footer tidak tersimpan) |

Skenario: `desk/limited/submit_cancel`, `write/bulk/{submit_cancel, submit_error_log}`,
`write/lifecycle/review_single_without_name`, `write/linked/cancel_all_submittable`, `write/naming/{review_autoname_json,
review_dnr_docstatus_typeerror, review_dnr_json_repr, review_dnr_sanitize_column, review_dnr_sanitize_column_upper,
review_dnr_table_condition}`, `write/perm/review_mask_all_fieldtypes`, `write/report/{save_report_admin,
save_report_limited}`, `write/www/login_footer_topbar`. Skenario reset baru G3: `write/lifecycle/single_named_write`
(B-2, bagian 3.2). Tidak ada kegagalan bergerbang yang dikembalikan ke pemilik. `write/bulk/submit_error_log` dan kedua
skenario reset W8 lulus berkat titik panggil G3 (`590e292`).

### 3.2 Verifikasi tulis temuan review G2 (langkah 2b)

Rincian di [review-g2.md](review-g2.md) bagian 7.

| Temuan | Putusan | Tindakan |
| --- | --- | --- |
| B-2 (jalur tulis Single bernama lain) | CONFIRMED | Diperbaiki G3 `1f1cc07` (`ops.rs:get_doc_for_update`); skenario reset baru 6/6 di kedua run, biner lama gagal 5/6 |
| B-3 (c) cancel tertaut ditolak | CONFIRMED, perbaikan G2-fix `eff0f40` terverifikasi | Lulus gerbang flake berpemulihan dan CI |
| C-5 batas body `upload_file` | CONFIRMED, perbaikan S14 `36bdcf5` terverifikasi | Oracle dan Karat sama di System Settings 30 (26 MiB → 200) dan 1 (2 MiB → 413) |
| C-6 berkas yatim sesudah rollback | CONFIRMED | Tidak diperbaiki (butuh perubahan kontrak `FsUndo`); M7/G3-fix, kandidat DEV (bagian 8) |
| C13 (butir unchecked) | dicakup CI | dbdiff `write/file/*` (17 skenario) dan dbdiff penuh lulus di CI `20261212T120745Z` |

Status semua 21 temuan review G2 sesudah gelombang 3 dan G3 (rincian [review-g2.md](review-g2.md) bagian 5 dan 7):

| Status | Temuan |
| --- | --- |
| Diperbaiki | A-1 (`e8a2421`; ambang 990 vs ±996 kandidat DEV, bagian 8), A-3 (S14 `fc096f2`), A-4 (`06e7c50`), A-5 (`b81ac89`), B-2 (`8660ef2` baca, G3 `1f1cc07` tulis), B-3 (`eff0f40`, terverifikasi G3), C-1 (`96daf76`), C-2 (`286be96`), C-4 (`96daf76`), C-5 (S14 `36bdcf5`, terverifikasi G3), C-7 (`8938ef7`), C-8 (`f7f03e2`), D-1 (`97f1373`), D-2 (`3ab3dc4`), E-1 (`cf4f8e4`), E-2 (`f886a24`) |
| Sebagian | C-3 (`96daf76`: nama `#xx` didekode; `/JS` di `/ObjStm` terkompresi masih negatif palsu, menunggu keputusan ORCH soal `flate2`); B-1 (kalimat registri `a018854`, kode M7) |
| Tertunda (M7/G3-fix) | B-4 (`table_name` untuk nama berawalan `__`), C-6 (CONFIRMED G3, butuh perubahan kontrak `FsUndo` atau DEV) |
| Ditolak | A-2 (tiruan bug izin Heatmap upstream; butir opsional laporan Gate 2) |

### 3.3 Gerbang flake (langkah 2d, M4-D3)

Skenario M4 (149 skenario berlabel M4, `DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --repeat 3`, HEAD
`1f1cc07`): **447/447 lulus, 4.242 PASS, 0 FAIL, 0 DEV**, 1.254 dtk (20,9 menit; G2: 282 dalam 14,4 menit).
`tabSessions` oracle sesudahnya 0 baris (perbaikan teardown G2-fix `13eb95d` terbukti di tiga ulangan).

Spec @M4 (`--project=www --project=desk --grep @M4 --repeat-each=3`; 10 tes × 3):

| Target | Run | Hasil |
| --- | --- | --- |
| oracle (`scripts/e2e-oracle-local.sh`) | HEAD `e50aba9` | **30/30**, 214 dtk, penjaga counter tidak bergeser, `tabSessions` 0 |
| Karat (`scripts/e2e-karat.sh`, `karat_m4g3`, 18530/18630, `KARAT_MILESTONE=M4`) | HEAD `e50aba9` | 29/30: ulangan ke-3 `www-user-limited.spec.ts` gagal "/me 403" |
| Karat | sesudah `0aae4ba` | **30/30**, H9 bersih (0 baris `Karat M1:`, log B memuat `/socket.io` dan `getdoc`) |

Satu hasil berbeda antar-ulangan, pemilik G3, diperbaiki: log Karat mencatat `GET /me` (Guest, 403) 254 ms
**sebelum** `POST /api/method/login`. `formLogin` menunggu `waitForURL(/\/desk\/.*kt-simple/)` atas URL utuh, padahal
`/login?redirect-to=/desk/kt-simple` sudah cocok di query, jadi tab `/me` bisa dibuka sebelum login terkirim
(tergantung waktu, berlaku juga untuk oracle). `0aae4ba` mencocokkan pathname; `--repeat-each=5` lulus 5/5 di kedua
target.

Temuan runner (bukan flake, pemilik G3, diperbaiki `b1fa017`): `scripts/e2e-karat.sh` dengan `KARAT_MILESTONE=M4`
selalu keluar 1 walau semua tes lulus. `run-tagged.sh:write_report` memuat `[ "$1" = laporan ] && summary` yang bernilai
1 pada mode bergerbang di bawah `set -e`. CI sekarang (M3, mode laporan) tidak terdampak, tetapi gladi resik G4
`KARAT_MILESTONE=M4 scripts/ci.sh full` akan merah tanpa perbaikan ini.

### 3.4 Kerangka berjalan (langkah 2e)

Semua dengan `TARGET=karat` (`karat_m4g3`, dua proses), bagian dari run @M4 `--repeat-each=3` di atas, 3/3 lulus di
kedua run Karat dan di tahap `e2e-karat` CI `20261212T120745Z` (mode laporan, 10/10):

- `desk-realtime-two.spec.ts` (langkah a–b dan seterusnya: `list_update`, `doc_update`, `doc_viewers` satu proses,
  lampiran): lulus;
- `desk-user-limited.spec.ts` a–d dan e–h (submittable, lampiran privat, Link, submit, cancel): lulus (pemilik
  kegagalan G2, S11, sudah menutupnya);
- `desk-attach.spec.ts` (FileUploader sidebar, berkas privat, hapus, field Attach): lulus.

### 3.5 K-G2-12: `--check` fatal (langkah 2c)

Sebelum perubahan `karat-difftest --check scenarios` melaporkan "realtime tanpa asersi per sisi: 0 langkah" (S15
`db75bc6`). `567e07c` memindahkan aturan itu ke `scenario.rs:validate_realtime`, jadi `--check` dan setiap run menolak
langkah tanpa `require`/`expect_none`. Saran lensa D review G2 ikut dipasang: `expect_none` wajib `within_ms` ≥
`sio::DEFAULT_QUIET_MS` (500 ms; kedelapan langkah `expect_none` yang ada memakai 1.500–2.500 ms). Uji negatif: salinan
`scenarios/` dengan satu `require` dihapus dari `desk/realtime/connect` langkah 2 → "realtime tanpa asersi per sisi …
(K-G2-12)", exit 2; uji unit `realtime_require_and_expect_none_rules` (tiga bentuk tanpa asersi ditolak, `within_ms` 1
ditolak, 500 diterima). Usulan `forbid` S15 R2 tetap K-W3-8 (G3-fix).

### 3.6 CI penuh dan run pembanding K-G2-10 (langkah 2f)

| Run | Stempel | HEAD | Mode | Hasil |
| --- | --- | --- | --- | --- |
| 1 | `20261212T112930Z` | `4b52c7b` | paralel | GAGAL hanya di `e2e-karat`: "menolak memulihkan karat_dev (ALLOW_KARAT_DEV=1 untuk memaksa)" tanpa menjalankan Playwright. `run_pair` (G2-fix) memanggil `stage_e2e-karat` dengan `E2E_KARAT_FORCE=0`, sehingga `e2e-karat.sh` memakai `restore_karat_db`, yang menjaga `karat_dev`. Diperbaiki `185344f` (uji `ci-parallel-test.sh` gagal terhadap versi lama). `difftest` sendiri lulus (1.971 dtk) |
| 2 | `20261212T120745Z` | `185344f` | paralel | **LULUS**, total 2.242 dtk |
| 3 | `20261212T124529Z` | `185344f` | serial (`CI_SERIAL=1`) | Run pembanding. GAGAL hanya di `rust`: `scripts/ci-parallel-test.sh` mewarisi `CI_SERIAL=1` sehingga kasus paralelnya berjalan serial (8 gagal; diperbaiki `74562d8`, uji lulus dengan dan tanpa `CI_SERIAL`). Semua tahap lain ok, hasil difftest sama dengan run 2 (149/155 M4+, 6 gagal berlabel M5); total 2.558 dtk |

Baris `target/ci/history.tsv` run 2 (HEAD `185344f`):

| Tahap | Hasil | Durasi |
| --- | --- | --- |
| `oracle` | ok | 8 dtk |
| `rust` | ok (stub_registry aturan 7–9: 0 pelanggaran; `gen-mimetypes --check` ok) | 121 dtk |
| `audit` | ok | 2 dtk |
| `e2e-oracle` | ok (15 tes) | 127 dtk |
| `difftest:self-check` | ok (529 skenario lulus, 5.250 PASS) | 834 dtk |
| `difftest:oracle-vs-karat` | ok (523 lulus, 0 gagal bergerbang, 6 gagal di luar milestone gerbang; dbdiff penuh 337 tabel beda 0; 11 segmen sebelum reset LULUS; P1–P4 ok) | 1.069 dtk |
| `difftest:roundtrip` | ok | 15 dtk |
| `difftest:m4` | laporan 149/155 lulus (keenam yang gagal berlabel M5) | – |
| `difftest:d4-log` | laporan 9 baris (semuanya dari skenario M5) | – |
| `difftest:5xx` | 501=9, khusus-karat=0, tiruan-oracle=531 | – |
| `difftest:oracle-final` | ok | 32 dtk |
| `difftest` | ok | 1.950 dtk |
| `e2e-karat:m4` | laporan 10 lulus 0 gagal | – |
| `e2e-karat:h9` | laporan 0 isu | – |
| `e2e-karat` | ok (paralel; Playwright selesai ±200 dtk sesudah mulai, menunggu `difftest`) | 1.984 dtk |

Enam skenario gagal di luar gerbang (semuanya `milestone: M5`, laporan): `read/filter_shape/between_non_ascii`
(S-QUERY-05/S-DOC-15 `dateutil`), `read/perm/if_owner_shared` dan `read/perm/website_shared` (form User, G5/K-G2-8),
`write/guard/review_global_search_child` (S-DOC-08), `write/naming/review_dnr_sanitize_column_upper` (S-META-09),
`write/www/login_footer_topbar` (simpan Website Settings, S-DOC-12). Tidak ada lagi skenario M4 yang gagal (G2: 3
skenario M4 milik S11 dan 3 milik S9; semuanya kini lulus).

Durasi (jumlah tahap di `history.tsv`, detik):

| Run | oracle | rust | audit | e2e-oracle | difftest (self-check + oracle vs Karat) | e2e-karat | Total |
| --- | --- | --- | --- | --- | --- | --- | --- |
| G2 `20261212T061211Z` (serial) | 9 | 125 | 3 | 128 | 1.677 (674 + 954) | 133 | **2.075 (34,6 menit)** |
| G3 run 2 `20261212T120745Z` (paralel) | 8 | 121 | 2 | 127 | 1.950 (834 + 1.069) | paralel (±200 dtk di dalam 1.984 dtk dinding pasangan) | **2.242 (37,4 menit)** |
| G3 run 3 `20261212T124529Z` (serial) | 9 | 125 | 3 | 121 | 2.166 (905 + 1.211) | 134 | **2.558 (42,6 menit)** |

Kenaikan dari G2 hampir seluruhnya `difftest`: skenario bergerbang M3 tetap, skenario berlabel M4/M5 yang dijalankan
dalam mode laporan naik dari 97 ke 155 (self-check +160 dtk, oracle vs Karat +115 dtk; terbesar `desk/realtime` 140 dtk,
`write/delete` 82–85 dtk, `write/naming` 64–70 dtk per sisi run). Mode paralel menyembunyikan `e2e-karat` (±134–200
dtk). Selisih `difftest` run 2 vs run 3 (216 dtk) adalah variasi beban host, bukan efek paralel (run 3 justru serial).
Langkah realtime tidak flake di mode paralel: `desk/realtime` dan `desk/limited/realtime_*` lulus di kedua run dan
waktunya sama (`desk/realtime` self-check/oracle vs Karat: run 2 paralel 140,7/138,2 dtk, run 3 serial 140,5/143,2 dtk; G2 125,0/131,3 dtk dengan skenario lebih sedikit). **Keputusan: tetap paralel** (bawaan `ci.sh`). Karena total tetap
> 35 menit, G3 melapor ke ORCH (bagian 8 butir 2).

### 3.7 Langkah akhir M4-D4 (a) (langkah 2g)

Dijalankan G3 sesudah semua run oracle, di jendela yang sama, 13:28:25–13:29:05Z:

- `restore_oracle` (DB dari `fixtures/snapshot.sql.gz` dan 6 berkas dari `fixtures/files.tar`);
- `fixtures/verify-v4.sql`: 92 cek, **`JUMLAH BEDA 0`**;
- `karat-difftest counters --compare` terhadap rekaman sebelum jendela (18 entri): **sama**; `karat_pristine` = rekaman
  sebelum jendela: `tabSeries` `''` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7; DNR `kt-rule-naming` dan ketujuh
  `kt4-dnr-*` 0; Dashboard Settings 0; Notification Settings `user_nosettings` 0; `MAX(Dashboard Chart.last_synced_on)`
  `2026-03-06 12:38:48.424157`; sequence `kt_autoinc_id_seq` 3, `flow_knowledge_chunk_id_seq` 1,
  `web_form_list_column_id_seq` 1;
- `verify_files oracle`: cocok; `files_manifest oracle | sha256sum` = sha256 `fixtures/files-v4.sha256`
  (`dd91a9f7…`); berkas yatim C-6 (`private/files/g3-c6-dupB.txt`) ikut hilang;
- `tabSessions` 0 baris; jejak insiden S9 hilang (`kt4-report-limited.modified` `2026-12-01 21:00:22.000022`,
  `tabVersion` `1f4278ol48` tidak ada);
- `oracle_window_end` rc 0, 13:29:05Z (penahan pid 1717348 berhenti sendiri).

Bench (bagian 6) berjalan sesudah jendela ditutup terhadap oracle hidup yang baru dipulihkan; keadaannya sesudah bench
dicatat di bagian 10.

## 4. Perbaikan integrasi G3 dan keputusan K-W3

| Butir | Tindakan G3 |
| --- | --- |
| K-W3-1 | DEV-42 ditulis di `docs/deviations.md` (teks handoff-s11.md) dan tabel alokasi `decisions.md`; komentar kode `file_read.rs` merujuk DEV-42 (`b6c3454`). Masuk daftar laporan GHSA yang menunggu user bersama DEV-25 (bagian 8) |
| K-W3-2 | `crates/karat-http/src/mimetypes.rs` dihapus dari baris S11 dan pengecualian G2-fix di `owners.tsv` (`449030a`); symlink `/private/files` paritas oracle tanpa DEV |
| K-W3-3 | Baris `owners.tsv` S14 untuk `scenarios/www/cors_well_known.yaml` dan `scenarios/read/perm/hooks_misc*.yaml` disahkan; dua pola tanpa berkas (`write/api/log_api_requests*`, `write/desk/session_default_no_ref*`) dan pengecualian G2-fix-nya dihapus. `commit-own-test.sh` 160 lulus |
| K-W3-4 | S9 belum memasang R1; G3 memasangnya (`44ee2ea`). `write/validate/review_email_recursion_paths` oracle hidup vs Karat **25/25** (sebelumnya 21/25), juga lulus di CI |
| K-W3-5 | Patch `settings.rs:header_footer_items` diterapkan, baris S-WWW-04 dihapus, ADR 0003 bertanda "baris dihapus G3" (`6918ef9`). `/login` dengan baris Top Bar Item di DB pribadi 200 (dulu 501). `www/` (22 skenario) lulus di CI; `write/www/login_footer_topbar` self-check oracle lulus, sisi Karat M5 (bagian 3.1) |
| K-W3-6 | `hooks/mod.rs` memuat keenam submodul (`comment`, `contact`, `core`, `desk`, `file`, `misc`) dan entri `SUBMODULES`-nya; setiap baris yang ditambah `fd146e7` (S11), `a944763` dan `e35903d` (S14/S11), `8a967f8` (S17 B9), dan `bbb7a96` (S9) ada di HEAD (0 hilang, dicek per baris). Uji `karat-perm` `hooks::` lulus di `make check` dengan DB. Tidak ada yang perlu dipulihkan |
| K-W3-7 | `scripts/gen-mimetypes.sh --check` dipasang di tahap `rust` `scripts/ci.sh` (dilewati dengan PERINGATAN bila oracle tidak jalan); komentar STUB S-HTTP-13 di `response.rs:process_response` diganti teks S14, sel Lokasi menyesuaikan (`1e746a3`) |
| K-W3-8 | Tidak dikerjakan (bagian 8): `forbid` realtime (S15 R2), batas nginx `client_max_body_size 50m`. `d4_paths.rs` G4 sudah diselesaikan agen lanjutan S14 (`dbf64e9`, 29 uji) |
| K-W3-9 | Laporan akhir tahap yang dijalankan ulang dipakai. S9 dan S15 berstatus partial hanya karena titik panggil di path lain; semuanya dipasang G3 (R1, permintaan 1, 2, 4). Sisa yang tidak menghalangi syarat lanjut dicatat di bagian 8 dengan pemilik G3-fix/ORCH/M7 |
| Titik panggil B7 (permintaan S17) | `d09c44b`: `login.rs:login_manager` memakai `get_user_info_cached`; asersi baru di `auth_db.rs:user_info_resume_lewat_koneksi_lepas`. Beda "login membuang cache" (S17 isu 1) dinilai G3 **tanpa DEV**: hanya terlihat bila kolom `tabUser` diubah SQL langsung, tidak ada jalur HTTP Karat yang menulis kolom `UserInfo` |
| Permintaan S9 (1, 2, 4) | `590e292`: `clear_doctype_notifications` Error Log (`delete_notification_count_for`), `make_perm_log` Report, pagar global search melewati Report. Permintaan 3 (`ExcType` `_csv.Error`) dan 5 (`json_loads` posisi) tidak dikerjakan (ORCH/M7) |
| Temuan G3 lain | B-2 sisa tulis (`1f1cc07`); spec `www-user-limited` (`0aae4ba`); `run-tagged.sh` (`b1fa017`); `run_pair` `ALLOW_KARAT_DEV` (`185344f`); `ci-parallel-test.sh` `CI_SERIAL` (`74562d8`) |

`make check` (dengan `KARAT_TEST_SITES`/`KARAT_TEST_REDIS` DB pribadi, `KARAT_STUB_GATE=M3`, `KARAT_STUB_REPORT=1`) di
`567e07c`: 1.384 lulus, 0 gagal, 2 diabaikan. `cargo deny check` ok. `scripts/commit-own-test.sh` 160 lulus.
`KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry` 13 lulus.

## 5. Ringkasan per tahap

### S9: list, Report Builder, aksi massal ([handoff-s09.md](handoff-s09.md))

- Antarmuka: `karat-desk/src/listview.rs` (`get_list_settings`, `set_list_settings`, `get_group_by_count`,
  `get_sidebar_stats`, `get_stats`, `scrub_user_tags`); `export.rs` (`CsvWriter`, `to_csv`, `export_query`, `Filters`,
  `can_export`, `make_access_log`); `bulk.rs:submit_cancel_or_update_docs`; `delete_items.rs` dan
  `karat-doc/src/delete.rs:delete_bulk_items`; `karat-doc/src/error_log.rs:{register, log_error}`;
  `karat-doc/src/report.rs` (`ReportController`, `make_perm_log`, `insert_perm_log`); `reportview.rs` (`save_report`,
  `delete_report`, `validate_group_by_args`); `karat-perm/src/hooks/contact.rs`.
- Cara uji: `cargo test -p karat-desk --lib listview export`, `cargo test -p karat-perm --lib hooks::contact`,
  `cargo test -p karat-doc --test core_controllers`, `KARAT_TEST_SITES=… cargo test -p karat-doc --lib report::`.
- Skenario: 23 baru (handoff-s09 "Skenario"); reset: `write/bulk/{submit_cancel, submit_error_log}`,
  `write/report/{save_report_limited, save_report_admin}`; `desk/realtime/delete_items_progress`.
- Stub/DEV: S-DESK-01, S-QUERY-09 dihapus; S-DESK-03, S-DESK-04, S-DESK-06 baru; DEV-37 baru, DEV-29 diperluas;
  multi-pemilik diterapkan G3.

### S11: penyajian berkas, hook izin File, aset ([handoff-s11.md](handoff-s11.md))

- Antarmuka: `karat-http/src/files.rs` (`send_private_file`, `accel_redirect`, `AccelRedirect`, `parse_unsafe_uri`);
  `karat-perm/src/hooks/file.rs` (`split_readable`, `desk_user_condition`); `karat-desk/src/file_read.rs:register`;
  `scripts/gen-mimetypes.sh`.
- Cara uji: `cargo test -p karat-http --lib files::`, `KARAT_TEST_SITES=… cargo test -p karat-perm --lib hooks::`,
  `cargo test -p karat-desk --lib file_read`, `scripts/gen-mimetypes.sh --check`.
- Skenario: `read/file/{private_serve, traversal, perm_list, perm_list_website, node_modules}` (shared; tanpa reset).
- Stub/DEV: S-HTTP-06 dipecah (`/backups` M5, `/.well-known` M7); DEV-39; DEV-42 (nomor G3).

### S14: registri, pipeline, web block ([handoff-s14.md](handoff-s14.md))

- Antarmuka: `pipeline.rs:{max_content_length, before_request, log_api_request}`, `cors.rs`, `hooks/misc.rs`,
  `www/env.rs:{web_block, modify_header_footer_items}`, `stub_registry.rs` aturan 7–9, `todo_registry.rs`,
  `karat-doc/tests/d4_paths.rs` (G4, 29 uji).
- Cara uji: `KARAT_STUB_REPORT=1 KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry -- --nocapture`,
  `cargo test -p karat-http --lib`, `KARAT_TEST_SITES=… cargo test -p karat-doc --test d4_paths`.
- Skenario: `www/cors_well_known`, `read/perm/hooks_misc{,_admin}`; reset `write/www/login_footer_topbar` (M5).
- Stub: S-HTTP-08 dihapus, S-HTTP-13 dipecah, S-WWW-02 dipersempit, S-WWW-04 dihapus G3, jangkar ±33 baris, U4b di
  ADR 0003.

### S15: sisa L1 dan asersi realtime ([handoff-s15.md](handoff-s15.md))

- Antarmuka: `karat-db/src/singles.rs:get` (`Tx::has_writes`), `karat-doc/src/validators.rs:EmailFrames::{RunDocMethod,
  RunDocMethodV2}`.
- Cara uji: `KARAT_TEST_SITES=… cargo test -p karat-db --lib singles`, `cargo test -p karat-doc --lib validate::tests`.
- Skenario: 17 baru; 37 langkah realtime diberi asersi; reset: 8 skenario `write/naming`, `write/lifecycle`,
  `write/perm` (bagian 3.1).
- Stub/DEV: tidak ada perubahan.

### S17: bench dan jalur panas ([handoff-s17.md](handoff-s17.md))

- Antarmuka: `karat-auth/src/user.rs:{get_user_info_cached, clear_user_info_cache}` (titik panggil G3),
  `karat-meta/src/cache.rs:FormEntry`, `karat-perm/src/rights.rs:doctype_ptype_map`, `karat-db/src/decode.rs`,
  `scripts/bench.sh`, `scripts/bench_summary.py`, `make bench`.
- Cara uji: `KARAT_TEST_SITES=… cargo test -p karat-auth --lib user::`, `cargo test -p karat-meta --lib cache::`,
  `make bench ARGS="--dry-run"`.
- Skenario: `read/bench/{points, points_limited, points_perm, payload_big}` (shared).
- B11 dihentikan sesuai K-G2-11 (±59 menit, +180/−45 baris; tanpa hotspot ≥ 15%); B10 tidak dikerjakan.

### G2-fix: perbaikan review G2 ([handoff-g2fix.md](handoff-g2fix.md))

- 10 temuan M4 dan 6 temuan M7 kecil diperbaiki; C-3 `/ObjStm` menunggu keputusan `flate2` (ORCH).
- K-G2-10: `ci.sh` paralel (`84102ff`; dua bug runner ditemukan G3 di bagian 3.6); waktu tunggu realtime `sio.rs`
  diukur dan tidak diubah.
- Teardown logout harness membawa token CSRF (`13eb95d`): terbukti 0 sesi tertinggal di semua run G3.

## 6. Bench ulang NFR-2 (langkah 3, M4-D15)

Stempel `20261212T133213Z`, git `74562d8` (titik panggil B7 aktif), ringkasan
[../bench/20261212T133213Z.tsv](../bench/20261212T133213Z.tsv), tabel lengkap di [docs/bench.md](../bench.md)
bagian 7, data mentah `target/bench/20261212T133213Z/`. Sesudah jendela ditutup dan oracle dipulihkan; binary release
dibangun di `/mnt/01DBBA1D2B3C1F60/karat-release` (163 dtk); `BENCH_DB=karat_m4g3 BENCH_PORT=18530 scripts/bench.sh
--points all --mem-m4`, 3 putaran × 10 dtk, topologi (a), pool 8, penjaga beban 2,5 aktif (beberapa putaran ditunda);
1.499 dtk. Body semua titik identik (md5).

| Ukuran | B0 (`fd85af8`) | S17 indikatif (`3174540` + B7) | **G3** (`74562d8`) |
| --- | --- | --- | --- |
| T1 c=1 | 1,21× | 2,44× | **1,01×** (295 vs 291 rps) |
| T1 c=8 | 3,68× | 5,99× | **5,94×** (4.378 vs 737 rps) |
| T1 c=32 | 6,42× | – | 11,60× |
| T2/T4/T5 c=8 | – | – | 6,22× / 5,78× / 6,79× |
| T3 c=8 | 0,98× | 1,74× | **1,73×** (p99 49,5 vs 115,8 ms) |
| T6 c=8 (token) | – | – | **1,54×** |
| T7 c=1 p99 | 16,60 vs 26,88 ms | 8,85 vs 18,71 ms | **18,25 vs 43,64 ms** (2,18×) |
| T7 c=8 | 3,92× | 4,52× | 4,64× |
| T8/T9 c=8 | – | – | 4,41× / 4,45× (p99 c=1 lebih cepat dari oracle) |
| Memori idle | 141,7 MB | 90,9 MB | **99,8 MB** |
| Memori M4 | 243,7 MB | 150,7 MB | **152,1 MB** |

Putusan (indikatif untuk Gate 2; resmi S18): throughput list ≥ 3× di c ≥ 8 untuk T1, T2, T4, T5; p99 getdoc lebih
cepat dari oracle di semua titik; memori idle < 150 MB. Di bawah 3×: **T3** (payload ±745 KB, 1,73×; usulan E-20 S17
tetap), **T6** (token, 1,54×; titik baru, setiap request menulis DB dan mendekripsi `api_secret`, belum diprofil), dan
**T1 c=1** (1,01×). T1 c=1 tidak stabil antar-run (B0 346, S17 642–660, G3 295 rps; oracle 271–291): durasi server per
request di log Karat sama di c=1 dan c=8 (median 1,5–3,3 ms vs 1,6 ms), jadi c=1 didominasi latensi bangun CPU
(governor `schedutil` 0,8–3,9 GHz, `intel_idle`); host sepi (B0, G3) lebih lambat daripada host yang sibuk (S17).
Sisa B-item untuk G4/S18 dengan usulan E-20: (1) T3 encoder streaming dari baris DB (M7) atau target sementara
≥ 1,5× dengan p99 < oracle; (2) profil T6 `validate_api_key_secret` dan tulisan per request; (3) laporkan T1 c=1
sebagai rentang (atau ukur dengan governor `performance`, butuh root). B10 tetap tidak dikerjakan.

## 7. Pemantauan ambang 3× (langkah 6)

Cara hitung sama dengan handoff-wave2.md bagian 6: baris `crates/**/*.rs` tanpa `tests/`, `data/`, `benches/`, per
tahap dari tag judul commit; "produksi" di luar modul `#[cfg(test)]` (baris sesudah `#[cfg(test)]` pertama di berkas);
harness = `crates/karat-difftest`. Skrip G3 menghasilkan angka gelombang 1–2 yang sama dengan G2 kecuali S1 (+889 vs
+583: skrip G3 ikut menghitung pemindahan `hooks.rs` ke `hooks/{mod,core}.rs` di `7627a50`) dan S8 (+3.785 vs +3.855).

| Tahap | Produksi (+/−) | Uji di src | Harness | Plan | Rasio (+ / batas atas; / batas bawah) | Tanda |
| --- | --- | --- | --- | --- | --- | --- |
| S9 | +3.922 / −240 | 629 | 0 | 2.100–2.500 | 1,57× ; 1,87× | |
| S11 | +1.059 / −14 | 704 | 0 | 1.100–1.400 | 0,76× ; 0,96× | |
| S14 | +1.546 / −49 | 971 (+ `stub_registry.rs` 703, `todo_registry.rs` 154, `d4_paths.rs` 665 di `tests/`) | 0 | 1.200–1.600 | 0,97× ; 1,29× | |
| S15 | +35 / −5 | 244 | 0 | 150–500 | 0,07× ; 0,23× | |
| S17 | +516 / −66 (+ skrip 819) | 619 | 0 | 0–600 Rust (+ 450–800 skrip) | 0,86× (skrip 1,02×) | |
| G2-fix | +424 / −157 | 408 | +406 / −31 | – (perbaikan review) | – | |
| G3 | +55 / −23 | 44 (+ `auth_db.rs` +20 di `tests/`) | +42 | – (integrasi) | – | |

Jumlah produksi tahap gelombang 3 (S9, S11, S14, S15, S17): **+7.078** baris, dibanding plan 4.550–6.600 (tanpa skrip
S17): **1,07× batas atas, 1,56× batas bawah**. Tidak ada tahap > 2× atau > 3×; S9 tertinggi (1,57×/1,87×, dilaporkan
sendiri ±1,6×), karena W8 jalur tulis Report dan Permission Log lebih besar dari perkiraan riset.

Kumulatif M4 sampai G3: produksi semua tahap (S1–S17 tanpa S16/S18) **+31.828** baris (dengan angka S1 G2: +31.522),
plan 19.150–24.100: **1,31–1,32× batas atas, 1,65–1,66× batas bawah**, di dalam faktor koreksi galat M3 (1,22–1,44×
terhadap batas atas). Ditambah perbaikan gerbang/review (G1, G1-fix, G2, G2-fix, G3) +649 produksi (G1 27, G1-fix 114, G2 29, G2-fix 424, G3 55) dan harness
+6.831. Sisa rencana: S16 300–800, S18 ±100.

## 8. Isu terbuka

1. **GHSA (menunggu user)**: DEV-25 (bug `update_child_table`, M3) dan **DEV-42** (kebocoran berkas privat lewat
   varian huruf `file_url`, K-W3-1) diusulkan dilaporkan ke Frappe. Keduanya fail-safe di Karat.
2. **Waktu CI > 35 menit** (K-G2-10, untuk ORCH): run paralel lulus 2.242 dtk (37,4 menit), serial 2.558 dtk (42,6 menit), keduanya > 2.100 dtk.
   Paralel tetap bawaan (tanpa flake realtime). Kenaikan dari G2 berasal dari skenario M4/M5 mode laporan (97 → 155).
   Usulan tanpa melewati skenario: (a) jalankan `e2e-oracle` paralel dengan `rust` (tidak berbagi DB site; hemat
   ±120 dtk, menjadi ±35,4 menit); (b) di G4 (`KARAT_MILESTONE=M4`), skenario M4 menjadi bergerbang tanpa tambahan
   waktu, tetapi spec S16 menambah `e2e-oracle`/`e2e-karat`; (c) jeda realtime `sio.rs` tidak bisa dipendekkan tanpa
   melonggarkan (G2-fix `74df30f`). Keputusan ORCH.
3. **C-6** (review G2): rollback unggahan menghapus berkas baru walau `content_hash` dipakai File lain; oracle
   meninggalkan berkas yatim (diverifikasi G3). Butuh varian `FsUndo` yang membaca DB sesudah rollback (kontrak
   `karat_core::after_commit` terkunci) atau DEV. Pemilik: G3-fix/M7; nomor DEV dari ORCH bila dipilih DEV.
4. **Kandidat DEV tanpa nomor** (ORCH): ambang kedalaman Custom Icon `MAX_DEPTH` 990 vs upstream ±996
   (handoff-g2fix.md "Registri"). G3 tidak punya alokasi nomor selain DEV-42.
5. **K-W3-8 (G3-fix)**: opsi skema `forbid` untuk langkah realtime (S15 R2, 8 langkah di handoff-s15.md); batas nginx
   `client_max_body_size 50m` untuk upload (System Settings `max_file_size` > 50: oracle 413 nginx, Karat menerima).
6. **ORCH**: `flate2` sebagai dependency langsung `karat-doc` untuk `/ObjStm` (C-3 sisa, G2-fix); `ExcType` `_csv.Error`
   (S9 permintaan 3); cakupan S-DESK-03 di luar Excel (U4b atau M7, S9); penggabungan S-DESK-04 ke S-DOC-12 (S9).
7. **M7**: P4 S13 (`parse_json`), `user_settings.rs:json_loads` posisi `line 1 column 0` (S9 permintaan 5), B-4, B-1
   kode, Report `global_search_queue` (port `update_global_search` bila ORCH tidak mau bagian "diam").
8. **E-20** (U7): T3 (payload ±745 KB) tetap di bawah 3× (bagian 6); keputusan Gate 2 (S18).
9. **Container sisa S2**: `karat-m4-s02-fx-redis` masih berjalan (26 jam; plan bagian 9 meminta S2 menghapus container
   sementaranya). G3 tidak menyentuh docker selain baca; ORCH yang menghapus.
10. **Disk**: `/` sisa 9,9 GB (di atas batas lapor 8 GB, di bawah anjuran 15 GB), `/home` 84 GB; `target/` 5,2 GB sesudah `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh` di awal G3 (19 GB → 5,2 GB). Target release `/mnt/01DBBA1D2B3C1F60/karat-release` dibiarkan untuk S18

## 9. Untuk gelombang 4 (S16) dan 5 (S18)

**S16 (integrasi acceptance, gladi resik G4)**:

- Gladi resik `KARAT_MILESTONE=M4 scripts/ci.sh full` kini bisa hijau dari sisi runner: `run-tagged.sh` tidak lagi
  keluar 1 pada mode bergerbang (`b1fa017`), `run_pair` memulihkan `karat_dev` (`185344f`), dan `CI_SERIAL=1` tidak
  merusak uji runner (`74562d8`). Dengan M4 bergerbang, H5 (`GAGAL D4-LOG`) dan H9 tegas; di CI G3 kedua log Karat
  E2E bersih dan d4-log hanya 9 baris dari skenario M5.
- Skenario M4: 149 lulus oracle vs Karat; gerbang M4 akan mengecualikan keenam skenario M5 (label).
- Spec @M4 lulus 30/30 di Karat dan oracle; flake `user_limited` K-G1-6: tidak teramati di G3 (oracle eksklusif,
  `--repeat-each=3` dan 5).
- Langkah realtime baru wajib `require`/`expect_none` (kini ditolak skema bila tidak), `expect_none` `within_ms` ≥ 500.
- Rute penting gelombang 3 untuk E2E: `/private/files` (X-Accel), `download_file`, `export_query` CSV, aksi massal
  `submit_cancel_or_update_docs`, `save_report`/`delete_report`, `set_list_settings`, `get_group_by_count`.

**S18 (penutupan, laporan Gate 2)**:

- Angka bench G3 (bagian 6) indikatif untuk Gate 2; angka resmi S18. E-20 untuk T3.
- Butir laporan: GHSA DEV-25 dan DEV-42; U4a (footer dan top bar di-port; navbar pemilih bahasa ditunda bersama
  terjemahan, S-WWW-02); U4b 13 pengecualian; U6 risiko diterima; K-G2-8 `active_sessions`; waktu CI (bagian 3.6).
- `docs/spec-errata.md`, `CHANGELOG.md`, `CLAUDE.md` (status M4, jumlah stub 67 baris, DEV sampai 42).

## 10. Lingkungan dan pembersihan

- Proses: tidak ada `karat serve`, `oha`, Playwright, atau `karat-difftest` yang tersisa (Karat pribadi 18530/18630
  dimatikan skrip dan G3).
- DB `karat_m4g3` dan `karat_m4g3_pristine` di-DROP, user `karat_m4g3`@`%` di-DROP; `var/sites-karat_m4g3` dihapus.
  Sisa gelombang 3 lain: `var/sites-karat_m4s09` (rm S9 ditolak izin) dihapus G3 di awal; tidak ada DB/sites
  `karat_m4s*`, `karat_m4r*`, atau `karat_m4g2f`. `karat_dev`, `karat_difftest`, `karat_citest`, `karat_pristine` hanya
  dipakai CI.
- Redis Karat: 18 kunci `karat_m4g3|*` dihapus; tidak ada kunci `karat_m4*` lain; `socketio_auth_secret` di-`DEL`
  (K-G2-9) sesudah semua proses Karat berhenti.
- Oracle: dipulihkan ke snapshot v4 di akhir jendela (bagian 3.7), lalu bench (bagian 6) berjalan terhadapnya: counter
  sesudah bench tetap sama dengan rekaman sebelum jendela (18 entri), `tabSessions` 0 baris (bench me-logout semua
  user); jejak bench yang wajar: 6 baris Activity Log login/logout dan `last_active` `user_limited` (T6 token).
- MariaDB `Max_used_connections` 51 (< 120; `max_connections` 151).
- Scratch `/tmp/claude-1001/s/655688306844/scratchpad/m4-gate3/`: salinan biner dihapus, `e2e/test-results` (artefak
  Playwright run G3) dihapus; log teks G3 (±0,8 MB) tetap.
