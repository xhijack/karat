# Serah terima M5 tahap G4-fix-j (gelombang 5): website, core, CLI

G4-fix-j memperbaiki temuan review G4 lajur website, core, dan CLI (M5-D20; K-M5-63 a dan c, K-M5-68, K-M5-76, pembagian
lajur K-M5-79; [review-g4.md](review-g4.md) bagian 2-4, [handoff-wave4.md](handoff-wave4.md) bagian 6 dan 10), sebelum
gladi ulang G4 (K-M5-67). Port 19542 (proses kedua 19547; OE 19792/19892/19992), DB `karat_m5g42` (DB OE
`karat_m5g42_oe`, `SANDBOX_STAGE=g4-fix-j`). Path pemilik: baris `G4-fix-j` di `docs/m5/owners.tsv` (ORCH pasca-G4
`d263012`). Lajur paralel: G4-fix-h (harness dan CI); G4-fix-u sudah selesai (`6e15d90`).

Butir (urut prioritas, prompt tahap):

1. G4A-1 = G4D-1 dan G4D-2 [K] (K-M5-68, S-WWW-13 dipilah ulang ke M5): (1) `validate_redirects` menerjemahkan dan
   membangun fancy-regex dengan batas yang sama dengan saat request (satu fungsi bersama), pola yang tidak bisa
   dievaluasi dijawab 501 D-4 S-WWW-13 sebelum tulisan; (2) subset diperluas: `(?i)` setara `re` Python (korpus emas,
   lipatan Unicode `ſ`, Kelvin, `ı`), grup penangkap di dalam pengulangan yang bisa kosong (`(a*)*foo`, `blog/(x|)+`),
   batas ukuran dinaikkan terukur (`[\w.-]{1,255}`, `slug/[\w-]{1,500}`); (3) cache terjemahan dan kompilasi (termasuk
   kegagalannya) per versi Website Settings (G4D-2); (4) baris lama hasil migrasi yang tetap tidak bisa dievaluasi:
   D-4 S-WWW-13 + peringatan log yang menyebut baris aturan dan cara pemulihan; (5) skenario `write/` baru OE vs Karat;
   (6) teks S-WWW-13 jujur.
2. K-M5-63 (a): tautan inline `[teks](url)` dan gambar `![alt](src)` markdown2 2.5.5 (`_do_links`/`_do_images`) dengan
   korpus emas; `read/timeline/docinfo_comments` ditambah komentar bertautan/bergambar; teks S-DESK-09 jujur.
3. K-M5-63 (c): `cint` i64 untuk teks bilangan bulat 310-4.300 digit dijawab D-4 S-DOC-20 (bukan 0 diam); escape
   `|x|` di baris S-DOC-20 (review-g4 4.5).
4. G4C-1 (K-M5-76 b): penanda job backup antre/berjalan sehingga `/backups` dan `schedule_files_backup` menjawab
   "Backup job is already queued" tanpa job kedua, juga sesudah `karat clear-cache`.
5. G4C-2 (K-M5-76 a): `karat set-config -p` fail-closed untuk int di luar i64/u64 dan non-finite; teks DEV-57.
6. G4C-3 (`set-admin-password --site all` bertanya per site), G4C-4 (prompt sandi jatuh ke stdin tanpa `/dev/tty`),
   komentar `config_cmd.rs:7-8` (`site_cache` ttl=60).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | (commit ini) |
| 1. S-WWW-13 regex redirect (K-M5-68) | belum | |
| 2. Tautan inline dan gambar markdown2 (K-M5-63 a) | belum | |
| 3. `cint` 310-4.300 digit D-4 S-DOC-20 (K-M5-63 c) | belum | |
| 4. G4C-1 penanda job backup (K-M5-76 b) | belum | |
| 5. G4C-2 `set-config -p` fail-closed, DEV-57 (K-M5-76 a) | belum | |
| 6. G4C-3, G4C-4, komentar `config_cmd.rs` (K-M5-76) | belum | |

## Antarmuka nyata

(diisi per butir)

## Registri

(diisi per butir)

## Upstream map

`docs/upstream-map.md` milik S26 (K-M5-79); entri untuk digabung S26a/S26b diisi per butir.

## Skenario untuk gladi ulang G4

(diisi per butir)

## Permintaan ke tahap lain

(diisi bila ada)

## Lingkungan

(diisi selama tahap)
