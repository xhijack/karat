# Serah terima M5 tahap G4-fix-h (gelombang 5): harness dan CI

G4-fix-h memperbaiki temuan review G4 dan gladi G4 lajur harness dan CI (M5-D20, K-M5-66 butir 2, 3, 5 sebagaimana
direvisi K-M5-73, K-M5-74, K-M5-77; pembagian lajur K-M5-79; [review-g4.md](review-g4.md) bagian 2-4,
[handoff-wave4.md](handoff-wave4.md) bagian 6 dan 10). Port 19543 (proses kedua 19548; OE 19793/19893/19993), DB
`karat_m5g43` (DB OE `karat_m5g43_oe`, `SANDBOX_STAGE=g4-fix-h`). Path pemilik: baris `G4-fix-h` di
`docs/m5/owners.tsv` (ORCH pasca-G4 `d263012`). Lajur paralel: G4-fix-u (akun dan Desk).

Butir (urut prioritas, prompt tahap):

1. G4-A (K-M5-73; G4E-1, G4E-2): (a) dbdiff skema tingkat skenario membandingkan definisi dan posisi kolom
   `ColumnOnly`/`TableOnly`; (b) isolasi dari dbdiff penuh segmen hanya opt-in eksplisit per skenario yang divalidasi
   loader; (c) uji suite (i)-(v); (d) opt-in hanya untuk skenario W7b yang lulus dbdiff skema skenario yang
   diperkuat, teks DEV-49 dan komentar `rename_fieldname` dikoreksi, jumlah isolasi di log/TSV.
2. G4-B (K-M5-74; G4E-3, G4E-5): pembersih cache oracle `frappe.cache_manager.clear_global_cache()` lewat container
   backend (hanya di jendela) dan verifikasi kesegaran semua worker gunicorn sebelum self-check dan oracle vs Karat;
   penjaga tengah malam bentuk tolak-mulai di `ci.sh full` dan pemeriksaan ulang saat tahap mulai.
3. G4E-4 (K-M5-77): pemanasan P1 tidak menyembunyikan kegagalan sisi Karat.
4. G4E-6 (K-M5-77): putusan memori M5d `scripts/bench_summary.py` bergantung keabsahan siklus (`m5d_non2xx`).
5. G4A-5 bagian `scripts/ci.sh` (`stage_e2e-karat`/`acceptance_history karat` gagal tanpa JSON laporan) dan G4A-6
   (uji `stub_registry` aturan 7b jangkar `SPEC.md:381`).
6. G4E-7: `docs/m5/ci.md` 55 menit untuk M5, isolasi opt-in, penjaga tengah malam; hunk `docs/difftest.md` (termasuk
   asumsi memo O3 sesudah penanda O5, review-g4 4.5 E1).
7. K-M5-66 butir 5: `write/auth/login_lockout` langkah 20 di subset W8 (prioritas rendah).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | `19772fb` |
| 1. G4-A | (a)-(c) kode dan uji selesai; (d) skenario menunggu bukti OE | (a)-(c): commit ini |
| 2. G4-B | belum | |
| 3. G4E-4 | belum | |
| 4. G4E-6 | belum | |
| 5. G4A-5 (`ci.sh`), G4A-6 | belum | |
| 6. G4E-7, `docs/difftest.md` | belum | |
| 7. `login_lockout` langkah 20 | belum | |

## Antarmuka nyata

- Butir 1 (a): `crates/karat-difftest/src/schema.rs` `SchemaDelta::TableOnly { table, side, fingerprint, lines }` dan
  `SchemaDelta::ColumnOnly { table, column, side, detail }` (detail = `posisi <n> sesudah `<kolom>`: <definisi>`), plus
  `schema::delta_lines(&[SchemaDelta]) -> Vec<String>` (baris Display, dan untuk `TableOnly` setiap baris skema
  tabelnya). Dipakai dbdiff skema skenario (`runner.rs:SchemaDumpDiff::delta`, dibandingkan `schema_report` sebagai
  himpunan baris), dbdiff penuh (`dbdiff.rs`), dan `karat-difftest db schema --against`. `ColumnOrder` kini juga
  dilaporkan untuk urutan relatif kolom bersama bila himpunan kolom beda.
- Butir 1 (b): field YAML skenario `full_dbdiff: { isolate: DEV-NN, reason: <teks> }` (`scenario.rs:FullDbdiffSpec`,
  `deny_unknown_fields`). Loader (`validate_full_dbdiff`) menolak: DEV tidak ada di `docs/deviations.md` (atau berkas
  tak terbaca), `reason` kosong, skenario bukan `isolation: reset`, dan DEV yang tidak dinyatakan langkah
  (`deviation:`) atau `db_diff.deviation` skenario itu. `suite::drive` (hanya `--full-dbdiff`, skenario sampai gerbang):
  titik dbdiff penuh tepat sebelum skenario opt-in (putaran akhir), lalu sesudahnya `Exec::isolate` (`main.rs:LiveExec`:
  tunggu job oracle, dbdiff skema penuh oracle vs Karat, lalu `runner.rs:Runner::isolate_reset` memulihkan kedua DB)
  di setiap putaran; segmen berikutnya mulai sesudah skenario itu. Ringkasan `isolasi dbdiff penuh opt-in (K-M5-73
  b): N kali, X LULUS, Y GAGAL: ...`; kunci TSV `full_dbdiff_isolations`, `full_dbdiff_isolation_failures`,
  `full_dbdiff_isolation_seconds`; baris W7 menyebut `isolasi opt-in <n> kali <s> dtk`. Isolasi yang skemanya beda
  menggagalkan run.

## Registri

(diisi per butir)

## Upstream map

(diisi per butir)

## Skenario untuk jendela gladi ulang G4

(diisi per butir)

## Isu terbuka

(diisi per butir)

## Lingkungan

(diisi per butir)
