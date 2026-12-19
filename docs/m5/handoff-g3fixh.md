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
| 0. Kerangka handoff | selesai | `93d1c70` |
| 1. G3A-2 (K-M5-51) | selesai. Akar dipastikan di OE: langkah 11 `dua Custom Field bernama sama` menjawab 417 `UniqueFieldnameError`, tetapi Custom Field `custom_e2e_dup` baris pertama tetap ter-commit (`CustomField.on_update` -> `frappe.db.updatedb` = DDL, commit implisit MariaDB sebelum `validate_fields_for_doctype` melempar), sehingga langkah `Custom Field bernama name (restricted)` menghapus `custom_code` dan `custom_e2e_dup` dalam satu `save_customization` (`customize_form.py:CustomizeForm.delete_custom_fields` mengiterasi `set`). Langkah baru 12 `baris ganda dibuang lalu disimpan ulang (custom_code dihapus sendiri)` = payload langkah 11 tanpa baris `E2E Dup 2` (idx sesudahnya digeser); kini setiap `save_customization` skenario menghapus paling banyak satu Custom Field (tabDeleted Document OE: `custom_code`, `custom_e2e_dup`, `custom_e2e_name` di tiga request berbeda). Urutan hapus Karat tidak diubah; tanpa aturan dbdiff baru, tanpa DEV. Bukti terhadap 5 OE (OE awal + 4 kali `down`/`serve` dengan seed gunicorn baru), Karat pribadi `karat_m5g34` biner HEAD `93d1c70`: skenario lama (dari `HEAD`, akar skenario scratch) OE vs Karat lulus di putaran 1, 2, 3, 5 dan **GAGAL di putaran 4** (`FAIL 18. dbdiff (isi DB)`: `tabComment.added[1].subject` oracle `custom_code` vs Karat `custom_e2e_dup`, `tabDeleted Document.added[1].deleted_name` tertukar, sama dengan G3A-2); skenario baru lulus self-check OE 5/5 (20/20 langkah) dan OE vs Karat 5/5 (20/20), termasuk OE putaran 4 | (commit ini) |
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
