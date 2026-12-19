# Serah terima M5 tahap G4-fix-u (gelombang 5): akun dan Desk

G4-fix-u memperbaiki temuan review G4 lajur akun dan Desk (M5-D20; K-M5-63 b/d, K-M5-69, K-M5-70, K-M5-71, K-M5-72,
K-M5-75, K-M5-79; [review-g4.md](review-g4.md) bagian 2-4), sebelum gladi ulang G4 (K-M5-67). Port 19541 (proses kedua
19546; OE 19791/19891/19991), DB `karat_m5g41` (DB OE `karat_m5g41_oe`, tahap OE `g4-fix-u`). Path pemilik: baris
`G4-fix-u` di `docs/m5/owners.tsv` (ORCH `d263012`).

Butir (urut prioritas, prompt tahap; keamanan dulu):

1. G4B-3 [K] (K-M5-69): `get_next` fail-safe DEV-45 tidak bisa dilewati dengan huruf besar atau lipatan Unicode
   (`MASKED_NOTE`, `maſked_note`, `HIDDEN_AMOUNT`, `hıdden_amount`): kanonikalisasi `sort_field` menurut pencocokan
   identifier MariaDB.
2. G4B-1 [K] (K-M5-69, K-M5-70): `reset_password` tanpa enumerasi untuk pagar S-DOC-08 berbasis konfigurasi
   (Notification atas User, Notification standar "Error Log", User Type non-standar): prapemeriksaan guard User untuk
   `db_set` dan guard Error Log untuk insert.
3. G4B-2 (a) [K] (K-M5-69) dan K-M5-63 b: endpoint `update_password` memeriksa pagar S-DOC-08 atas User (dan D-4
   S-AUTH-14 sesudah `login_as`) sebelum commit `clear_sessions`; `getdoc` Error Log tidak meng-commit `seen=1` sebelum
   D-4 S-DESK-09.
4. G4B-4 [K] (K-M5-71, DEV-58): `add_comment` lewat semua pintu `run_doc_method`/`execute_doc_method` untuk pemanggil
   selain Administrator: `comment_email`/`comment_by` dipaksa user sesi, `comment_type` selain "Comment" ditolak.
5. G4A-2 (K-M5-72): `sign_up` cabang `disable_signup` di-port; cabang lain D-4 S-HTTP-02 berjangkar M6 `SPEC.md:412`.
6. handoff-wave4 bagian 10 butir 6 (K-M5-79): `view_log.deferred_insert()` di mode baca-saja (S-DOC-10).
7. K-M5-63 d: skenario `write/naming/*` Document Naming Rule bersyarat untuk Property Setter (K-M5-45 b).
8. G4B-2 (b) (K-M5-75): sesi yatim saat login dengan pagar Activity Log/User Type, bila <= ±1 jam.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | (commit ini) |

## Sapuan D-4 sesudah commit tengah (K-M5-52, diperluas K-M5-70)

Diisi sesudah butir 2-3 dan 8.

## Antarmuka nyata

Diisi per butir.

## Registri

Diisi per butir.

## Upstream map

Diisi per butir.

## Skenario untuk gladi ulang G4

Diisi per butir.

## Permintaan ke tahap lain

Belum ada.

## Lingkungan

Diisi saat bekerja.
