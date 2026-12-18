# Serah terima M5 tahap G3-fix-u (gelombang 4): akun dan Desk

G3-fix-u memperbaiki temuan review G3 lajur akun dan Desk (M5-D20, K-M5-47..K-M5-54; [review-g3.md](review-g3.md)
bagian 2-4), paralel dengan gelombang 4. Port 19532 (proses kedua 19537; OE 19794/19894/19994), DB `karat_m5g32` (DB OE
`karat_m5g32_oe`, tahap OE `g3-fix-u`). Path pemilik: baris `G3-fix-u` di `docs/m5/owners.tsv` (ORCH `9917a61`,
`6e17c8a`).

Butir (urut prioritas, prompt tahap):

1. G3B-1 dan G3B-2 [major, keamanan] (K-M5-52): `reset_password` tanpa enumerasi (D-4 S-AUTH-13 sesudah rate limit,
   sebelum `get_user_doc`); D-4 Security Alert sebelum commit tengah apa pun; sapuan controller M5 untuk pola D-4
   sesudah commit tengah.
2. G3C-2 [major] (K-M5-48): subset markdown2 diperlebar dengan korpus emas; `read/timeline/docinfo_comments` ditambah
   komentar teks polos; teks S-DESK-09 jujur.
3. K-M5-45 (a) [keamanan]: `run_doc_method` meneruskan argumen ke method controller; (c) saran CPython
   `. Did you mean: '<kandidat>'?` di `getattr_whitelisted`.
4. G3C-1 (K-M5-49): `get_next` fail-safe untuk `sort_field` ber-mask/permlevel tak terbaca; DEV-45 diperluas.
5. Usulan G3-fix-a [keamanan]: race isi-sesudah-buang `karat-perm/src/fields.rs:masked_fields`.
6. G3C-3 (K-M5-50): tiru cache `users_for_mentions`/`user_groups`.
7. K-M5-45 (b): `autoname` sesudah Document Naming Rule dan Single; buang `flags.name_set`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | (commit ini) |
| 1. G3B-1/G3B-2 | mulai | – |
| 2. G3C-2 | belum | – |
| 3. K-M5-45 (a), (c) | belum | – |
| 4. G3C-1 | belum | – |
| 5. G3-fix-a | belum | – |
| 6. G3C-3 | belum | – |
| 7. K-M5-45 (b) | belum | – |

## Antarmuka nyata

(diisi per butir)

## Registri

(baris `docs/stubs.md` dan `docs/deviations.md` yang berubah)

## Skenario untuk jendela G4

(daftar skenario write/reset yang perlu oracle hidup, prosedur, perkiraan menit)

## Permintaan ke tahap lain

(diisi)

## Lingkungan

(diisi)
