# Serah terima M5 tahap G1-fix-b (gelombang 2): harness, registri, port kecil

G1-fix-b mengerjakan sisa temuan review G1 kelas harness, registri, dan port kecil (M5-D20, K-M5-21;
[review-g1.md](review-g1.md) bagian 2-4, [handoff-wave1.md](handoff-wave1.md) bagian 8), paralel dengan gelombang 2.
Port 19512 (proses kedua 19517; OE 19793/19893/19993), DB `karat_m5g1b`. Path pemilik: baris `G1-fix-b` di
`docs/m5/owners.tsv`.

Butir:

1. K-M5-19: port `frappe/geo/country_info.py:get_country_timezone_info` (data dari `frappe/geo` terpatok, MIT);
   skenario read baca saja; spec `@M5` `desk-password.spec.ts` TARGET=karat lulus.
2. K-M5-8: `Atom::Tuple` di `crates/karat-http/src/registry.rs` (param `user_data: tuple | None`, handoff-s06
   Registri) dan uji.
3. K-M5-17: uji pemilik membuang tabel probe `karat_probe`/`karat_lock_probe`/`karat_detached_probe` di akhir (juga
   saat gagal); bukti `scripts/ci.sh rust` tanpa baris `restore:cadangan karat_citest`.
4. G1A-1: paritas `get_open_count` fieldname None (urutan upstream `get_meta` sebelum TypeError; varian DocType tidak
   ada). G1A-2: skenario `scenarios/write/file/remove_attach_non_str.yaml` (reset, DEV-46, bukti OE).
5. G1B-1 `ci-stats.py`, G1C-2 notice filelock (K-M5-26), G1C-3 galat CLI tunggal, G1D-5 komentar
   `login_fail_cold_cache`, G1E-2 guard S-META-09, G1E-3 penjaga seed v5 (K-M5-28) dan `seed-docs.txt`.
6. Dokumen kecil review-g1 bagian 4.4: `CLAUDE.md` kt5-comm (E15), `check-m4-docs --stamp-rev` (B11), dok kepala
   `perm_two_appstate.rs` (A10).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | (commit ini) |
| 1. K-M5-19 `get_country_timezone_info` | selesai: self-check oracle hidup `--repeat 2` 6 PASS; oracle vs Karat 3 PASS, 0 baris D-4; respons byte-identik (sha256 sama); spec `desk-password.spec.ts` TARGET=karat 1 passed, 0 baris `Karat M1:` | (commit ini) |
| 2. K-M5-8 `Atom::Tuple` | selesai di `registry.rs` (uji `tuple_atau_none_seperti_pydantic`; perilaku oracle dicek ulang 15 Des 13.40 WIB, lihat Registri); pemakaian di `password_policy.rs` dikerjakan G1-fix `b38b27d` (Permintaan lintas tahap 1) | (commit ini) |
| 3. K-M5-17 tabel probe | kode selesai: `with_probe` di keempat uji (buat lewat koneksi lepas, `DROP` sesudah badan, juga bila panik; uji `tabel_probe_dibuang_walau_uji_panik`); `lock_db` 3, `detached_db` 4, `after_commit` 8, `db_pipeline` 3 lulus di `karat_m5g1b`, sesudahnya 0 tabel `karat%`. `db_pipeline` memanaskan site dan satu koneksi pool di `setup_with` (tanpa itu `query_di_luar_transaksi_dihitung_dan_dicatat_lambat` gagal: hitungan query request kedua +1). Bukti `scripts/ci.sh rust`: baris "3b" | (commit ini) |
| 3b. Bukti `scripts/ci.sh rust` tanpa `restore:cadangan` | selesai (dengan catatan): `scripts/ci.sh rust` di worktree `target/wt-g1b` (`KARAT_CI_DB=karat_m5g1b`, `DIFFTEST_PRISTINE_DB=karat_m5g1b_pristine`, smoke 19517) untuk `c73fbf5` (`20261215T101724Z`): pemulihan awal jalur cepat `reset-db karat_m5g1b <- karat_m5g1b_pristine: 0 DML` tanpa `restore:cadangan` (`restore.tsv` kosong); run sebelumnya `20261215T101421Z` (`6857ea6`) juga jalur cepat (2 DML) tetapi GAGAL di `cargo fmt --check` (`guard.rs` butir 5f, diperbaiki `c73fbf5`). Run `c73fbf5` GAGAL di `cargo test --workspace` pada uji milik tahap lain `client_write::tests::db::bulk_update_tidak_menelan_d4` (Isu terbuka 1), jadi `after_commit`/`db_pipeline` tidak sempat jalan di run itu; keempat uji pemilik dijalankan langsung sesudahnya (`after_commit` 8, `db_pipeline` 3, `detached_db` 4, `lock_db` 3 lulus), 0 tabel `karat%` tersisa, lalu `restore_db_fast karat_m5g1b` (setara langkah awal run berikutnya) jalur cepat 5 DML, rc 0, tanpa baris `restore:cadangan`. `cargo test --workspace --no-fail-fast` (`KARAT_STUB_GATE=M4`): 1751 lulus, 1 gagal (uji yang sama) | (commit ini) |
| 4a. G1A-1 `get_open_count` fieldname None | selesai: `none_fieldname_external_links` mengikuti urutan upstream (`get_child_doctypes_with_field(d, None)` = `get_meta` induk dan child dulu, lalu `get_doc_count`: virtual -> jalur list, Single -> `ProgrammingError` `get_table_columns`, selain itu `TypeError`); 4 langkah baru `read/misc/get_open_count` (ToDo, KT Parent, KT Nonexistent 404, System Settings): self-check oracle hidup 14 PASS (kunci bersama, penjaga 94 entri tetap); oracle vs Karat pribadi 14 PASS, 0 baris `Karat M1:`; biner HEAD tanpa perbaikan 10 PASS 4 FAIL (langkah 13 404/500); uji DB `item_tanpa_fieldname_dashboard_db` (4 varian, exc dan pesan) + `misc::notifications` 8 lulus | (commit ini) |
| 4b. G1A-2 skenario `remove_attach_non_str` | selesai: `scenarios/write/file/remove_attach_non_str.yaml` (M5, `isolation: reset`, `db_diff: {mode: off, deviation: DEV-46}`): `fid` `true`/`1` dan `get_count` sebelum `fid` `0` tegas, langkah `fid` `0` dan `get_count` sesudahnya ber-`deviation: DEV-46` dengan `db_check` seluruh `tabFile` dan Deleted Document File. Self-check OE `karat_m5g12_oe` (slot oe, worker OE wajib: reset antarfase menunggu antrean idle) 5 PASS; OE sesudahnya `tabFile` 7, Deleted Document File 1 (`0f4e7d4f28`), cocok review G1. OE vs Karat pribadi (biner `c73fbf5`) 3 PASS 2 DEV, LULUS, 0 baris `Karat M1:`; Karat `tabFile` 24, Deleted Document 0, 3 baris log DEV-46. Karat sudah fail-safe sejak S1 (`file_api.rs:remove_attach` -> `delete_doc` -> `name_comparable`), jadi skenario tidak bisa gagal di Karat sebelum kode (yang diuji adalah deviasinya); baris DEV-46 menyebut `remove_attach` (S14 `b8872f4`) | (commit ini) |
| 5a. G1B-1 `ci-stats.py` | selesai: spec peta hilang = `belum ada`, spec yang semua test-nya dilewati = `dilewati`, `GAGAL` menang; dua kasus self-test baru (laporan rakitan reviewer); `ci-stats --self-test` 0 gagal, `ci-e2e-report-test.sh` 105/0 | (commit ini) |
| 5b. G1C-2 notice filelock (K-M5-26) | selesai: 4.2.12 MIT di `THIRD_PARTY_NOTICES.md` (bagian yang ada), ADR 0006, handoff-s05; diverifikasi dari dist-info image oracle (sandbox `--rm --network none`) | (commit ini) |
| 5c. G1C-3 galat CLI tunggal | selesai: `CliError` tanpa `source()` (Display tiap varian sudah memuat galat dalam; `main.rs` mencetak `{e:#}`); uji `galat_cli_tercetak_sekali` (Backend, Config Invalid ber-`source` serde_json, LockTimeout, Io: tiap pesan dalam tepat sekali); binary: `KARAT_JOBS_BACKEND=rq karat serve` satu baris `Error: ...`, rc 1 (dulu dua kali); karat-cli `--lib` 17 lulus | (commit ini) |
| 5d. G1D-5 komentar `login_fail_cold_cache` | selesai: komentar kepala dikoreksi (alasan dbdiff off = baris Activity Log langkah 1 beda owner; langkah 3-4 juga menulis Activity Log Login/Logout, `tabSessions`, `tabUser.last_*` lewat `sessions.py:Session.start`, tidak dibandingkan dbdiff; dijaga `write/auth/login_lockout`). db_check langkah 3-4 tidak ditambah (butuh bukti OE; opsional menurut review) | (commit ini) |
| 5d2. G1D-5 `db_check` langkah 3-4 | selesai (dengan OE yang sama): Activity Log Administrator (`subject`, `operation`, `status`, `user`, `owner`, `modified_by`) dan `tabSessions` (`user`, `status`; kolom `device` tidak ada di v16) di langkah 3 dan 4. Self-check OE 4 PASS (percobaan pertama dengan kolom `device` gagal di kedua fase: kolom tidak ada, diperbaiki); OE vs Karat pribadi 3 PASS 1 DEV (DEV-54 langkah 1, seperti sebelumnya), LULUS; kedua DB sesudahnya Login + Logout Administrator dan 0 `tabSessions` | (commit ini) |
| 5e. G1E-2 guard S-META-09 | selesai: "Snapshot v5: 10 Property Setter, semuanya di KT Customized (F2), Check 2/Data 6/Text 2" (dihitung di DB pristine v5) | (commit ini) |
| 5f. G1E-3 penjaga seed v5 (K-M5-28) | selesai: `SEED_EXTRA_TABLES` + Comment, Communication, Document Follow, ToDo, Version, User Group, User Group Member, Session Default; `seed-docs.txt` dibangkitkan dari `karat_m5g1b_pristine` (cocok `pristine-v5.sums`): 431 dokumen, 47 tabel (dulu 371/39); `seed-docs --check` di oracle hidup (kunci bersama, baca) sama; `counters` oracle hidup 94 entri (dulu 86), `--compare` langsung sesudahnya sama; uji negatif di `karat_m5g1b` (tujuh mutasi review E5 lewat jalur bergaya Frappe: simpan memperbarui `modified`, hapus) -> 7 entri `seed` bergeser, lalu DB dipulihkan; `UPDATE` SQL tanpa `modified` di luar jangkauan (sama dengan `tabKT*`, dicatat di `docs/difftest.md`); uji `guard` 13 lulus. `global-setup.ts` membaca daftar tabel dari berkas, tidak perlu diubah | (commit ini) |
| 6. Dokumen kecil 4.4 | selesai: `CLAUDE.md` `kt5-comm-1`..`kt5-comm-3` (E15, dicek di DB pristine v5); `check-m4-docs.sh --stamp-rev` hanya dengan `CHECK_M4_DOCS_SELF_TEST=1` yang diisi kasus self-test, di luar itu kode 2 (B11; self-test 50/0 termasuk kasus baru, run repo LULUS; diedit baca-ubah-mv di bawah `flock target/locks/check-m4-docs.lock`); dok kepala `perm_two_appstate.rs` (A10: kunci bersama yang disentuh, jendela deskripsi KT Simple, interleaving dibuktikan uji antrean) | (commit ini) |
| Cek akhir, pembersihan | selesai: HEAD `f70442f` di worktree tahap: `cargo fmt --check` bersih, `cargo clippy --workspace --all-targets -D warnings` bersih (hanya peringatan manifest `fancy-regex` lama, handoff-wave1 bagian 8 butir 9), `KARAT_STUB_GATE=M4` `stub_registry` 13 lulus, `karat-difftest --check scenarios` rc 0; `cargo deny check` ok (advisories, bans, licenses, sources); `gen --check`, `ci-parallel-test` 125/0, `ci-e2e-report-test` 105/0, `target-kind-selftest` 43/0 (dari working tree utama: worktree tanpa `e2e/node_modules`), `check-m4-docs --self-test` 50/0, `check-m4-docs` LULUS; `cargo test --workspace --no-fail-fast` di `c73fbf5` 1751 lulus, 1 gagal (Isu terbuka 1, bukan path G1-fix-b). Pembersihan: Karat 19512/19517 dihentikan, OE `down --drop` (DB `karat_m5g12_oe` dan user-nya, `target/oe/g1b`, slot oe dilepas), `flush_karat_redis karat_m5g1b`, DROP DATABASE `karat_m5g1b` dan `karat_m5g1b_pristine`, DROP USER `karat_m5g1b`@`%`/`10.0.2.1`, `var/sites-karat_m5g1b`, worktree `target/wt-g1b` dan `target/wt-g1b-target` (15 GB) dihapus; oracle hidup tanpa sesi tersisa (`tabSessions` 0), tanpa dokumen e2e-/research-m5- (tidak ada tulisan ke oracle hidup); berkas kunci kecil `target/locks/pristine-karat_m5g1b_pristine.lock` dibiarkan | (commit ini) |

## Registri

- Butir 1: `frappe.geo.country_info.get_country_timezone_info` tidak lagi D-4 (sebelumnya jatuh ke S-HTTP-02 umum; tidak
  ada baris stub khusus, jadi `docs/stubs.md` tidak berubah). Upstream map (untuk agen gerbang): `geo/country_info.py`
  (`get_country_timezone_info`, `_get_country_timezone_info`, `get_all`) dan `utils/momentjs.py::get_all_timezones`
  di `crates/karat-desk/src/misc/country_info.rs`.

## Notice

- Butir 1: `crates/karat-desk/data/country_info.json` salinan byte-identik `frappe/geo/country_info.json` (Frappe
  Framework, MIT, sudah tercakup bagian Frappe di `THIRD_PARTY_NOTICES.md`; uji `data_byte_identik` membandingkan
  sha256 dengan `var/apps`). Tidak butuh bagian notice baru.

## Permintaan lintas tahap

1. **Selesai oleh G1-fix `b38b27d`** (+ rustfmt `b9efdc9`): binding `user_data` kini `ParamType::Union(&[Atom::Tuple])`.
   Teks permintaan semula: **G1-fix (pemilik `crates/karat-auth/src/password_policy.rs`), atau ORCH bila G1-fix sudah
   selesai**: `Atom::Tuple`
   kini ada di `karat_http::registry` (K-M5-8). Ganti `Param::optional("user_data", ParamType::Any)` di
   `password_policy.rs:register` menjadi `Param::optional("user_data", ParamType::Union(&[Atom::Tuple]))` (pesan
   `tuple | None` dari binding); `user_data_type_error` di handler boleh tinggal sebagai pertahanan, tetapi tidak
   terjangkau lagi. Beda yang tertutup (diulang di oracle hidup, Guest, baca): `POST json {"user_data": "x"}` tanpa
   `new_password` oracle **417** `{"exc_type":"FrappeTypeError"}`, Karat HEAD **500** `{"exc_type":"TypeError"}`
   (validasi tipe `typing_validations.py:transform_parameter_types` mendahului panggilan fungsi). Usul langkah skenario
   di `scenarios/read/auth/password_strength.yaml` (pemilik G1-fix): `json: {user_data: "x"}` dan
   `json: {user_data: ["x"]}` (oracle 500 TypeError), keduanya `expect_same: [status, body]`.

## Skenario untuk jendela G2 (oracle hidup)

Skenario `isolation: reset` milik G1-fix-b tidak pernah dijalankan ke oracle hidup di luar jendela (pagar runner). Agen G2 di jendela:

```text
karat-difftest --self-check --only-exact write/file/remove_attach_non_str --only-exact write/auth/login_fail_cold_cache
karat-difftest --only-exact write/file/remove_attach_non_str --only-exact write/auth/login_fail_cold_cache
```

Harapan: self-check 5 PASS dan 4 PASS; oracle vs Karat `remove_attach_non_str` 3 PASS 2 DEV (DEV-46: oracle `tabFile` 24 -> 7, Karat 24) dan `login_fail_cold_cache` 3 PASS 1 DEV (DEV-54). `remove_attach_non_str` menghapus 17 File dan berkasnya di oracle, jadi pemulihan oracle (`restore_oracle`, `reset_oracle_files`) wajib sesudahnya; runner melakukannya untuk `isolation: reset` di dalam jendela. Worker oracle harus jalan (reset antarfase menunggu antrean idle).

## Isu terbuka

1. **`client_write::tests::db::bulk_update_tidak_menelan_d4` gagal di HEAD** (`crates/karat-desk/src/client_write.rs:1237`, `bulk_update_docs(...).await.err().unwrap()` = None; deterministik, juga sendirian): uji mengandalkan D-4 "KT Types.attach" dari lampiran URL `https://example.com/a.png`, sedangkan `9566f0d` (S9, S-DOC-17) mengubah insert File yang gagal di `attach_files_to_document` menjadi `log_error("Error Attaching File")` dan simpan tetap berhasil seperti upstream. Uji butuh pemicu D-4 lain sesudah `db_update` dokumen kedua. `client_write.rs` tanpa baris `owners.tsv` M5: permintaan ke ORCH (atau S9). Selama belum diperbaiki `scripts/ci.sh rust` dan `make check` dengan uji DB gagal untuk semua tahap.

## Lingkungan

- Build dan uji di worktree pribadi `target/wt-g1b` (detached HEAD) dengan target dir `target/wt-g1b-target`
  (symlink `target/wt-g1b/target`, supaya `scripts/ci.sh` di worktree menemukan `target/debug/karat`); `var` worktree
  = symlink ke `var/` utama. Edit dan commit dari working tree utama lewat `commit-own.sh`.
- DB pribadi `karat_m5g1b` (+ `karat_m5g1b_pristine` dari `fixtures/snapshot.sql.gz`, cocok `pristine-v5.sums`),
  `var/sites-karat_m5g1b`, Karat pribadi 19512 (`KARAT_JOBS_BACKEND=inline`, bind 127.0.0.1 dan ::1 untuk spec).
- Insiden 13.47 WIB: patch `--patch` commit `4981e33` dibangkitkan dari `git diff THIRD_PARTY_NOTICES.md` sesudah
  G1-fix menambah hunk bagian zxcvbn di working tree, sehingga hunk G1-fix ikut ter-commit. Dibalik di HEAD saja
  oleh `073a3bb` (index sementara; working tree tidak disentuh, hunk G1-fix kembali belum di-commit milik G1-fix).
  Sesudahnya patch berkas bersama disaring per hunk (penyaring di scratch tahap, menolak hunk tanpa penanda).
- Pesan commit `54f65f5` keliru menyebut FR-DESK-8 (FR itu milik S13); FR yang tepat untuk K-M5-19 tidak ada
  (S-HTTP-02, method D-4 umum).
- Pesan commit `55b49bc` (butir 4a) keliru menyebut FR-DESK-5 (Link field); `get_open_count` adalah dashboard form
  (FR-DESK-3). Komentar `STUB S-QUERY-04` baru di `notifications.rs:none_fieldname_external_links` dari commit itu
  membuat `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` gagal (aturan sinkron dua arah: kolom
  Lokasi baris S-QUERY-04 belum menyebut berkasnya); S11 memperbaikinya di `6857ea6` (baris S-QUERY-04 milik S11).
  Sejak itu `stub_registry` dijalankan sebelum setiap commit kode G1-fix-b.
- Lanjutan keempat (15 Des sesudah reboot): worktree `target/wt-g1b` disinkronkan ke HEAD dengan `checkout -f --detach`
  (hanya salinan berkas G1-fix-b yang sudah di-commit yang dibuang); slot `oe` 2/2 dipegang S10 dan S3b (s27) sejak
  16.42 WIB, `oracle-sandbox.sh serve` G1-fix-b pertama habis waktu menunggu slot (`timeout 600`, rc 124, tanpa
  container atau slot yang tertinggal). OE G1-fix-b: `SANDBOX_STAGE=g1`, `SANDBOX_DB=karat_m5g12_oe` (pola
  `karat_m5g[0-9]{2}_oe` skrip; `karat_m5g1b_oe` ditolak), `SANDBOX_WORK=target/oe/g1b`,
  `SANDBOX_KARAT_SITES=var/sites-karat_m5g1b`, port 19793/19893/19993.
- Pembersihan: `rm -rf` direktori scratch tahap `/tmp/claude-1001/s/655688306844/scratchpad/m5-g1b` (169 MB di disk root:
  salinan biner `karat` dan `karat-difftest`, log run) ditolak izin sesi; tindakan manual user (hapus direktori itu).
