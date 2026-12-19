# Serah terima M5 tahap G3-fix-h (gelombang 4): harness dan CI

G3-fix-h memperbaiki temuan review G3 lajur harness dan CI (M5-D20, K-M5-47, K-M5-51, K-M5-54, K-M5-58;
[review-g3.md](review-g3.md) bagian 2-4), paralel dengan gelombang 4. Port 19534 (proses kedua 19539; OE
19796/19896/19996), DB `karat_m5g34` (DB OE `karat_m5g34_oe`, pristine `karat_m5g34_pristine`). Path pemilik: baris
`G3-fix-h` di `docs/m5/owners.tsv` (ORCH pasca-G3 `9917a61`).

Butir (urut prioritas, prompt tahap):

1. G3A-2 (K-M5-51): langkah `write/customize/validation_errors` dipecah sehingga setiap `save_customization` menghapus
   paling banyak satu Custom Field non-standar (`customize_form.py:CustomizeForm.delete_custom_fields` mengiterasi
   `set`, urutan hash per interpreter). Bukti lulus self-check dan OE vs Karat terhadap >= 3 OE segar.
2. O5 (K-M5-58, ADR 0009 "Usulan O5"): penghalang log pengganti jeda `END_PAUSE` H5; uji negatif atribusi baris D-4
   yang ditulis terlambat dan skenario tanpa penghalang yang gagal tegas; ukur penghematan.
3. K-M5-45 (d): `DdlSnapshot` membaca isi "sebelum" dari pristine untuk tabel yang kembali ke skema pristine (P3
   handoff-s16); `write/customize/unique_orphan` boleh membandingkan langkah yang dulu dilewati.
4. Usulan G3-fix-b (A9, K-M5-9): penjaga `Drop` supaya uji DB `karat_test_*` membuang kunci Redis-nya di jalur gagal.
5. Catatan E11: `ciopt_stale_reason` ikut memeriksa `rust-toolchain.toml` dan `.cargo/config(.toml)`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | (commit ini) |
| 1. G3A-2 | belum | – |
| 2. O5 | belum | – |
| 3. K-M5-45 (d) | belum | – |
| 4. G3-fix-b | belum | – |
| 5. E11 | belum | – |

## Antarmuka nyata

(diisi sesudah butir selesai)

## Registri

(diisi sesudah butir selesai)

## Skenario untuk jendela G4

(diisi sesudah butir selesai)

## Isu terbuka

(diisi sesudah butir selesai)

## Lingkungan

(diisi sesudah butir selesai)
