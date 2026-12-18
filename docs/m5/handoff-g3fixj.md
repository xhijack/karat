# Serah terima M5 tahap G3-fix-j (gelombang 4): CLI, scheduler, core

G3-fix-j memperbaiki temuan review G3 lajur CLI, scheduler, dan core (M5-D20, K-M5-47, K-M5-53, K-M5-54;
[review-g3.md](review-g3.md) bagian 2-4), paralel dengan gelombang 4. Port 19533 (proses kedua 19538; OE
19795/19895/19995), DB `karat_m5g33` (DB OE `karat_m5g33_oe`). Path pemilik: baris `G3-fix-j` di `docs/m5/owners.tsv`
(ORCH pasca-G3 `9917a61`, `6e17c8a`).

Butir (urut prioritas, prompt tahap):

1. G3D-1 [major] (K-M5-53): pagar slot scheduler dengan semantik upstream; restore/partial-restore membersihkan
   `<db>|karat:sched:slot:*`; uji `FixedClock` untuk job yang gagal sebelum Start dan `last_execution` mundur sesudah
   restore; acceptance 3 tetap lulus.
2. Paket `mariadb.rs`/`restore.rs`: G3E-3 (SIGINT/SIGTERM/SIGHUP, berkas opsi di direktori pribadi 0700), G3E-1
   (escape `"` berkas opsi DEV-51), G3E-2 (paritas `SameFileError` `frappe/installer.py:extract_files`).
3. G3A-1: `cint` untuk teks > 4.300 digit (konstanta bersama `PY_INT_MAX_STR_DIGITS`); jalur kedua S-DOC-20.
4. K-M5-45 (e): `sha2.workspace` di `crates/karat-doc/Cargo.toml` menggantikan SHA-224 tulisan sendiri.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | (commit ini) |
| 1. G3D-1 | dikerjakan | – |
| 2. G3E-1/2/3 | belum | – |
| 3. G3A-1 | belum | – |
| 4. K-M5-45 (e) | belum | – |

Catatan untuk S22 (K-M5-47: S22 mulai sesudah G3-fix-j): perubahan `crates/karat-cli/src/restore.rs` dan
`crates/karat-cli/src/mariadb.rs` yang dipakai `scripts/acceptance5.sh` ditulis di baris butir 1 dan 2 beserta
commit-nya; bukti acceptance 5 diambil sesudah keduanya masuk.

## Antarmuka nyata

(diisi sesudah butir selesai)

## Registri

(diisi sesudah butir selesai)

## Lingkungan

(diisi selama dan sesudah kerja)
