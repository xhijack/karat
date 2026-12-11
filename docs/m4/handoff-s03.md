# M4 S3: Harness I, serah terima

Tahap S3 gelombang 1 (docs/m4/plan.md 3.2 "S3 Harness I"; acceptance.md 7.1 H1/H2/H5/H6/H7/H11, 7.4; M4-D3, M4-D4,
M4-D12, M4-D21, M4-D24). Dikerjakan 11 Desember 2026. DB pribadi `karat_m4s03`, port 18303.

Commit (semua lewat `scripts/commit-own.sh -s S3`):

| Commit | Isi |
| --- | --- |
| `f539f26` | Kerangka titik panggil (M4-D1): `RealtimeStep`, `FsCheck`, `Multipart`, panggilan `sio::run_step` (S4) dan `fsrestore::reset_files` (S2) dengan stub "belum tersedia" |
| `44cf1d0` | H1 `multipart.rs`, H2 `fsdiff.rs`, validasi `--check`, pemulihan berkas lewat `fsrestore` di titik reset |
| `07a2a8c` | Penjaga oracle (M4-D21 a, c, d): `guard.rs`, subperintah `counters` dan `counter-doctypes`, daftar tolak `--check` |
| `30b96b8` | H5 `logattr.rs`, H6 parse body tanpa batas rekursi serde, H7 `<HTTPDATE>`/ETag, `traceback_html`, H11 ringkasan 5xx dan durasi per direktori |
| `3f041b4` | `scripts/difftest.sh`: kunci bersama oracle, penjaga counter tanpa pemulihan, `DIFFTEST_KARAT_LOG` |
| `a957f30` | Self-test `scenarios/write/harness/{multipart_echo,fs_check}.yaml` |
| `7ccd18a` | `docs/difftest.md` bagian format dan normalisasi |
| `49a1686` | Koreksi: masker ETag hanya untuk `/files/…` dan `/private/files/…`; body JSON kosong tanpa `PERINGATAN` |
| `3150791` | `scripts/ci.sh` M4, termasuk perbaikan bug lama `set -e` (bagian 6) |
| `2032934` | Uji runner `fs_check` dengan sumber palsu (acceptance.md 7.4) |

## 1. Antarmuka

Semua path relatif ke `crates/karat-difftest/src/`.

- **H1 multipart**: `multipart.rs: build(&Multipart, &Vars) -> Result<Encoded, MultipartError>` (template dirender,
  `content_hex` didekode), `encode(&[Part])`, `boundary_for` (boundary deterministik `BOUNDARY_BASE`, diberi
  akhiran angka bila muncul di isi), `escape_name` (escape nama berkas seperti browser: `"` → `%22`, CR → `%0D`,
  LF → `%0A`).
  Skema: `scenario.rs: Multipart { fields, files: [MultipartFile { field, filename, content | content_hex,
  content_type }], fields_first }` (bawaan: bagian berkas lebih dulu, seperti Desk). Dipanggil `runner.rs` saat
  membangun request; `Content-Type` diisi kecuali langkah menulis header itu sendiri.
- **H2 fs_check**: `fsdiff.rs: FsSource::{Local { site_dir }, OracleCompose { project, site_dir }, Fake(FakeFs)}`,
  `read_state(src, side, rel)` (sha256 atau `None`), `check_rel_path` (hanya di bawah `public/files/` atau
  `private/files/`, tanpa `..`, kutip tunggal, atau karakter kontrol), `compare(...)`. Runner:
  `Options.fs: [Option<FsSource>; 2]` (dipasang `main.rs`; oracle lewat `docker compose exec -T backend sha256sum`,
  hanya baca; Karat dari `--karat-sites`). Self-check merekam keadaan per sisi tepat setelah langkah sisinya.
- **H5 atribusi log D-4**: `logattr.rs: KaratLog { path, gate }`, `LogTail::{at_end, read_new}`, `Attribution`,
  `apply(steps, attr, strict) -> orphans`, `d4_summary`, `is_d4_line`, konstanta `D4_MARK = "Karat M1:"`,
  `END_PAUSE` 200 ms, `STRICT_FROM = 4`. Awalan baris: `GAGAL D4-LOG` (langkah bergerbang, gerbang ≥ M4),
  `D4-LOG (laporan)` (gerbang < M4 atau langkah di atas gerbang), `D4-LOG (dimaafkan …)` (langkah ber-`deviation`).
  CLI `--karat-log FILE` (env `DIFFTEST_KARAT_LOG`; `scripts/difftest.sh` mengisinya dengan log `karat serve`, `0`
  mematikan). Subperintah `parallel` tidak membaca log (atribusi berhenti selama uji paralel).
- **H6 body dalam**: `normalize.rs: json_depth` (iteratif), `parse_json` (`disable_recursion_limit`, batas
  `MAX_JSON_DEPTH = 2000`), `build_doc_checked -> (Value, Option<String>)` (baris `PERINGATAN <sisi>: body JSON gagal
  di-parse (…)`; body kosong tanpa peringatan), `on_big_stack(name, f)` (thread 64 MiB). `main.rs: main` menjalankan
  seluruh `dispatch` di thread itu (runtime `current_thread`).
- **H7**: HTTP-date header → `<HTTPDATE>` dengan `ts_tolerance`; `normalize.rs: is_site_file_path`,
  `mask_file_etag` (ETag nginx `"<mtime hex>-<ukuran hex>"` → `"<MTIME>-<ukuran>"`, hanya untuk request berkas
  unggahan; ETag `/assets/…` tetap dibandingkan utuh).
- **traceback_html**: `normalize.rs: TRACEBACK_HTML_RE` (blok `<div class="error-content hidden"><pre><code>…`) →
  `<TRACEBACK>` di `raw` dan body.
- **H11**: `report.rs: Http5xx { karat_501, karat_only, mimic }`, `Summary::{above_gate, d4_total, http5xx,
  render_d4, render_5xx}`, `DirDurations::{add, render, tsv}`; `--only desk/` (substring nama skenario). Ringkasan
  TSV run: `DIFFTEST_SUMMARY_OUT` (`main.rs: summary_tsv`, kunci `ok gate scenarios failed_gating above_gate
  above_gate_passed d4_lines karat_501 karat_only_5xx mimic_5xx seconds` plus baris `dir<TAB><dir><TAB>detik<TAB>n`).
- **Penjaga oracle** (M4-D21): `guard.rs: acquire_shared`/`acquire_from_env` (`File::lock_shared` pada
  `/tmp/karat-oracle.lock`, `ORACLE_LOCK_WAIT`, tidak mengambil kunci di dalam jendela `KARAT_ORACLE_WINDOW`),
  `read_counters`/`counter_drift` (subperintah `karat-difftest counters --out|--compare`), `read_registry`/
  `build_deny` (subperintah `counter-doctypes [--db URL] [--check]`), `deny_check` (dipanggil `--check`:
  skenario `isolation: shared` M4+ yang menyisip langsung ke DocType di `data/counter-doctypes.txt` ditolak; skenario
  sebelum M4 dicatat sebagai legacy, saat ini 21).
- **Shell**: `scripts/difftest.sh` (kunci bersama, penjaga counter bila `DIFFTEST_RESTORE` ≠ `all` dan oracle
  disentuh, log Karat ke `--karat-log`); `scripts/ci.sh` (`finalize_oracle`, `stage_oracle-final`, `run_stage`,
  `difftest_history`, `summary_get`, `history_line NAMA HASIL [DURASI]`).

## 2. Cara menguji

```sh
cargo test -p karat-difftest                                   # 211 uji lib + uji integrasi
cargo run -q -p karat-difftest -- --check scenarios            # skema + daftar tolak
# self-test harness terhadap oracle hidup (hanya File bernama hash, berkas e2e-, dihapus di langkah akhir):
scripts/difftest.sh --self-check --repeat 2 --only write/harness/multipart_echo --only write/harness/fs_check
# agen tahap: ci.sh dengan DB/port pribadi
CI_ALLOW_DIRTY=1 KARAT_MILESTONE=M3 KARAT_CI_DB=karat_m4sNN KARAT_CI_SITES_DIR=var/sites-karat_m4sNN \
  KARAT_CI_SMOKE_PORT=183NN KARAT_CI_SMOKE_SITES=var/sites-karat_m4sNN scripts/ci.sh rust
```

Uji unit acceptance.md 7.4 milik S3:

| Butir | Uji |
| --- | --- |
| encoder multipart deterministik, escape nama berkas | `multipart.rs`: `body_deterministik_berkas_dulu_seperti_desk`, `fields_first_dan_tipe_bawaan`, `escape_nama_berkas_seperti_browser`, `boundary_menghindari_isi`, `hex_dan_kesalahan` |
| atribusi log (offset, baris JSON tracing, di atas/bawah gerbang) | `logattr.rs`: `ringkasan_baris_json_dan_mentah`, `gerbang_tegas_hanya_m4_ke_atas_dan_bergerbang`, `ekor_log_per_langkah`, `atribusi_tegas_laporan_dan_dev`; `runner.rs`: `atribusi_log_d4_per_langkah_dan_gerbang` |
| body 300 dan 1.100 tingkat | `normalize.rs`: `kedalaman_json_iteratif`, `body_dalam_300_dan_1100_tingkat`; `runner.rs`: `body_dalam_dicapture_dan_dibandingkan` |
| `<HTTPDATE>`/ETag | `normalize.rs`: `etag_nginx_dan_httpdate_header`; `runner.rs`: `httpdate_header_dengan_toleransi` |
| `fs_check` dengan sumber palsu | `fsdiff.rs`: `path_sah_dan_ditolak`, `keluaran_skrip`, `perbandingan_kedua_sisi`, `sumber_lokal_membaca_berkas`; `runner.rs`: `fs_check_dengan_sumber_palsu` |
| penjaga (registri/skenario palsu) | `guard.rs`: `registri_palsu_menjadi_daftar_tolak`, `skenario_palsu_ditolak_atau_lulus`, `snapshot_counter_dan_pergeseran`, `kunci_bersama_dan_jendela`, `tunggu_kunci_dari_env`, `daftar_tercommit_terbaca` |
| ringkasan 5xx, D-4, di atas gerbang | `report.rs`: `ringkasan_5xx_d4_dan_di_atas_gerbang` |
| `traceback_html` | `normalize.rs`: `traceback_html_disamarkan` |

Pemindaian kedalaman 2.000 tingkat dan uji pemecah paket engine.io bukan milik S3 (engine.io: S4 `sio.rs`).

## 3. Skenario

- `write/harness/multipart_echo` (M4, Administrator): `frappe.client.get_list` lewat multipart; `upload_file`
  privat dengan nama berkas berkutip (`e2e-${uniq} "echo".txt`, Werkzeug mendekode `%22`); GET dan DELETE File.
- `write/harness/fs_check` (M4, Administrator): `upload_file` privat, `capture disk` dari `file_url`, `fs_check`
  private ada dan public tidak ada; DELETE File lalu berkas hilang (`_delete_file_on_disk` setelah commit).

Self-check: kedua sisi mengunggah isi yang sama, jadi `File.save_file` sisi B memakai ulang `file_url` sisi A
(duplikat `content_hash`); kedua sisi memeriksa berkas yang sama, dan berkas terhapus setelah File kedua dihapus.
Isi berkas memuat `${run_id}`, unik per run. Terhadap Karat keduanya gagal sampai controller File S10 (S-DOC-12,
FR-API-6). Keduanya `isolation: shared`, tanpa DocType ber-counter (lolos daftar tolak).

## 4. Hasil verifikasi (11 Desember 2026)

- `cargo test -p karat-difftest`: hijau (211 uji lib, plus `dbdiff_db`, `fsrestore_*`, `sio_*`). Clippy
  `-D warnings` dan `rustfmt --check` bersih untuk crate ini.
- Self-test `--self-check --repeat 2 --only write/harness/multipart_echo --only write/harness/fs_check` terhadap
  oracle hidup: 4 skenario, 12 langkah PASS, "counter oracle tetap: 8 entri"; tidak ada berkas `e2e-` tersisa di
  `public/files` dan `private/files` oracle. Baris `tabDeleted Document` (nama hash) dibiarkan, sesuai preseden B0.
- `karat-difftest --check scenarios`: rc 0.
- Penjaga counter diuji terhadap DB pribadi `karat_m4s03`: menaikkan `KT-` dan menyisipkan seri `E2E-` memberi
  rc 1 dengan kedua entri; dikembalikan, rc 0. Daftar tolak diuji dengan registri dan skenario palsu (uji unit).
- `fixtures/verify-v3.sql` dijalankan terhadap `karat_m4s03` dengan pengurai `finalize_oracle`: terbaca.
- Suite M1–M3 `read/`, `www/`, `auth/`, `desk/` oracle vs Karat pribadi (`DIFFTEST_RESTORE=karat`, `--milestone
  M3`, 285 skenario, 264 detik): 5 skenario bergerbang gagal, semuanya karena keadaan oracle hidup yang ditulis agen
  lain sebelum run ini, bukan perubahan harness:
  - `desk/form_new`, `read/getdoctype`, `read/meta/getdoctype_all_2` (langkah KT Simple dan KT Ref Doc):
    `user_settings` Administrator di oracle sudah berisi payload skenario (`updated_on` "Mon Dec 07…" dan
    "Fri Dec 11 2026 10:03:44"), sementara snapshot Karat `{}`; urutan key `last_view` berbeda karena dict lama;
  - `desk/list_view` (`get_count` 50 vs 43) dan `desk/savedocs` (51 vs 44 baris KT Simple, Version): 7 dokumen
    KT Simple ber-judul `e2e-difftest-*` (dibuat 18:53) dan `e2e-1796990316726381-v1u` (18:58, Playwright) milik
    agen lain masih ada di oracle.

  Penjaga counter: "counter oracle tetap: 8 entri". Di atas gerbang: 31 skenario, 25 lulus; 28 baris D-4
  (`D4-LOG (laporan)`), 28 jawaban 501, 0 5xx khusus Karat, 199 5xx tiruan oracle. Enam dokumen KT Simple yang dibuat
  run ini di oracle (`desk/savedocs*`) dihapus lewat `DELETE /api/resource/KT Simple/<nama>`; Version-nya ikut
  terhapus (`model/delete_doc.py: delete_references`).
- `scripts/ci.sh rust audit` (M3, DB/port pribadi): lihat bagian 7.

## 5. Registri

Tidak ada. S3 tidak menambah, mengubah, atau menghapus baris `docs/stubs.md` maupun `docs/deviations.md`.

## 6. Upstream map

Baris baru untuk `docs/upstream-map.md` (digabung G1, M4-D22 b):

| Subsistem | File | Catatan verifikasi |
| --- | --- | --- |
| Harness difftest M4 (`karat-difftest::{multipart, fsdiff, logattr, guard}`, tahap S3 M4) | `handler.py`, `core/doctype/file/file.py`, `www/error.html`, `website/page_renderers/error_page.py`, `database/sequence.py`, `model/naming.py`, `core/doctype/document_naming_rule/document_naming_rule.py` | ada. `handler.py::upload_file` (`files["file"]`, `is_private`, `folder`, `method`); `file.py` (`File.save_file` dengan dedupe `content_hash`, `save_file_on_filesystem`, `on_trash` → `_delete_file_on_disk` sesudah commit, dibiarkan bila File lain ber-`content_hash` sama, `validate_duplicate_entry`); `www/error.html` blok `error-content hidden` (`traceback_html`); `sequence.py` dan `naming.py` (`make_autoname`, `parse_naming_series`, `naming_series:`, `format:` ber-`#`) untuk daftar tolak counter; `contacts/doctype/address/address.py::Address.autoname` (alasan baris Address). Di luar reference: Werkzeug `formparser` (dekode `%22` nama berkas multipart) dan nginx `ngx_http_set_etag` (bentuk ETag) |

## 7. Catatan untuk tahap lain dan gerbang

- **ORCH, bug lama `ci.sh`**: tahap dulu dijalankan `if ( set -euo pipefail; stage ) …`. Bash mengabaikan `set -e`
  di seluruh perintah yang dievaluasi sebagai kondisi, termasuk di dalam subshell itu, jadi tahap hanya gagal bila
  perintah terakhirnya gagal. Contoh nyata: run `ci.sh rust` pertama S3 hari ini (sebelum perbaikan) tercatat `ok`
  walau `stub_registry::registri_dan_kode_sinkron_dua_arah` gagal (S-MISC-02, kerja S5a yang saat itu belum selesai),
  karena smoke ping di akhir lulus. Diperbaiki di `3150791` (`run_stage`). Pemindaian 25 direktori `target/ci/`
  terakhir tidak menemukan run `rust`/`audit` yang tertutupi bug ini, tetapi tahap yang dulu "ok" bisa jadi GAGAL
  sekarang bila ada perintah tengah yang gagal.
- **ORCH, M4-D24**: `scripts/prune-target.sh` kini hanya jalan dengan `CI_PRUNE=1`; tanpa itu `ci.sh` hanya
  memperingatkan bila sisa disk < 8 GB. Gerbang yang ingin memangkas: `CI_PRUNE=1 scripts/ci.sh …` atau
  `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh`.
- **G1 dan gerbang berikutnya**:
  - `ci.sh` membuka jendela oracle sendiri (`oracle_window_begin ci-<stempel>`) untuk `e2e-oracle`, `difftest`,
    `difftest-self`, dan `oracle-final` bila shell belum di dalam jendela, dan menutupnya di EXIT. Bila gerbang sudah
    membuka jendela dan mengekspor `KARAT_ORACLE_WINDOW`, `ci.sh` memakainya.
  - `finalize_oracle` memilih `fixtures/verify-v*.sql` terbaru (`sort -V`) dan `fixtures/files-v4.sha256`
    (`KARAT_FILES_SHA`). Setelah S2 meng-commit `verify-v4.sql`, oracle wajib berisi snapshot v4 sebelum `ci.sh
    difftest`, karena `restore_oracle` memulihkan `fixtures/snapshot.sql.gz` saat itu.
  - Bangkitkan ulang daftar tolak setelah fixture v4: `cargo run -p karat-difftest -- counter-doctypes` (DB hasil
    snapshot v4), lalu `counter-doctypes --check`. File-nya milik S3 di gelombang 1, G1 sesudahnya.
- **S2**: `restore_oracle`, `verify_files`, dan `ensure_pristine_db` kini berjalan di bawah `set -e` yang benar-benar
  aktif (di `stage_difftest` lewat subshell di luar kondisi). Perintah tengah yang gagal sekarang menggagalkan tahap.
- **S4**: `stage_e2e-karat` membaca `target/e2e-karat/m4-report.txt` (baris `kunci<TAB>nilai`): `mode`
  (`laporan`/`tegas`), `m4_passed`, `m4_failed`, `h9_mode`, `h9_issues`. Bila berkas itu tidak ada, history mencatat
  `e2e-karat:m4 tanpa ringkasan`.
- **S14**: `ci.sh` mengekspor `KARAT_STUB_REPORT=1` bila `KARAT_MILESTONE` < M4 dan menghapusnya dari env bila ≥ M4.
  `stub_registry` aturan 7–9 membacanya.
- **S10**: `write/harness/multipart_echo` dan `write/harness/fs_check` gagal terhadap Karat sampai `upload_file` dan
  controller File (S-DOC-12, FR-API-6) ada. Keduanya target integrasi S10.
- **Agen lain yang menulis oracle**: 7 dokumen KT Simple `e2e-difftest-*` (18:53) dan `e2e-1796990316726381-v1u`
  (18:58), plus `user_settings` Administrator untuk KT Simple dan KT Ref Doc, masih ada di oracle saat S3 selesai.
  Pemiliknya bukan S3; keadaan ini menggagalkan 5 skenario M1–M3 oracle vs Karat tanpa pemulihan (bagian 4).

Hasil `ci.sh rust audit` S3 untuk `2032934` (`KARAT_MILESTONE=M3`, `KARAT_CI_DB=karat_m4s03`, port smoke 18303,
stempel `20261211T121305Z`): `audit` ok (`cargo deny check`: advisories, bans, licenses, sources ok; `cargo audit`
hanya peringatan yang sudah diizinkan, RUSTSEC-2024-0449 `unsafe-libyaml`). `rust` **GAGAL** karena satu uji di luar
S3: `crates/karat-desk/tests/misc_db.rs: getpage_desktop_dengan_translation` (baris 271, `unwrap_err` atas `Ok`).
Uji itu masih mengharapkan 501 guard S-MISC-02 bila ada baris Translation `en`, padahal `1f9a4fe` (S5a N6)
menghapus S-MISC-02 dan merender page `desktop` lewat Jinja; uji ini perlu diperbarui pemiliknya (S5a, lewat ORCH).
Sisa langkah tahap dijalankan manual dengan env yang sama (`cargo test --workspace --no-fail-fast`, lalu `--check`,
`gen --check`, build, smoke): hanya uji itu yang gagal; `fmt --check`, clippy `-D warnings`, `stub_registry`
(`KARAT_STUB_GATE=M3`, `KARAT_STUB_REPORT=1`), `--check scenarios`, `gen --check`, dan smoke ping (`pong`) lulus.
Baris history `20261211T120025Z bdad223-dirty rust ok` adalah run S3 sebelum perbaikan `set -e`; hasil `ok`-nya
tertutupi bug itu (`stub_registry` gagal saat itu karena S-MISC-02 yang sedang dikerjakan S5a), jadi abaikan.

## 8. Batas yang diketahui

- Atribusi H5 per langkah memakai offset log sebelum dan sesudah langkah. Baris D-4 dari request agen lain ke
  proses `karat serve` yang sama ikut terhitung; proses Karat pribadi per tahap menghindarinya.
- `deny_check` hanya mengenali sisip langsung (`POST /api/resource/<DT>`, `/api/v2/document/<DT>`,
  `frappe.client.insert`/`insert_many`, `savedocs` dokumen baru). Sisip tak langsung (controller, hook) ditangkap
  penjaga counter runtime `difftest.sh`, bukan `--check`.
- `--only` mencocokkan substring nama skenario, jadi `--only desk/` juga memilih skenario lain yang namanya memuat
  `desk/`.
