# Handoff G2-fix — perbaikan temuan review G2 (M4 gelombang 3)

Dasar: [review-g2.md](review-g2.md) (catatan review, ditulis tahap ini di `9125864`; status per temuan di bagian 5),
keputusan K-G2-10 dan K-G2-13 ([decisions.md](decisions.md)). Port pribadi 18512 (proses kedua 18612), DB
`karat_m4g2f`, prefix Redis `karat_m4g2f`. Mulai 12 Des 2026 14:52 WIB.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Catatan lengkap review G2 (`docs/m4/review-g2.md`) | selesai (bagian 5 diisi di akhir) | `9125864` |
| A-1: `to_symbol` iteratif, pohon terlalu dalam `RecursionError` -> SessionBootFailed | selesai | `e8a2421` |
| E-1: pasangan nama File 10 angka hanya untuk objek File | selesai | lihat `git log` |
| C-1, C-3, C-4: bom dekompresi, format gambar dari isi, nama PDF ber-escape; DEV-35/36 | selesai | `96daf76` |
| C-2: jumlah ukuran deklarasi ZIP tanpa overflow | selesai | lihat `git log` |
| A-5: memo `module_placement` per request | selesai | lihat `git log` |
| B-2: `get_doc` Single mempertahankan nama yang diminta | selesai | lihat `git log` |
| E-2: spec `www-website-user`, `www-session-expired` menutup sesi di `afterEach` | selesai | lihat `git log` |
| K-G2-10: `e2e-karat` paralel dengan `difftest` di `scripts/ci.sh`; `difftest_bin` | selesai (run pembanding: G3) | lihat `git log` |
| K-G2-10: analisis waktu tunggu realtime `sio.rs` | belum | - |
| B-3: kasus negatif izin `get_link_title`, `validate_link_and_fetch`, cancel tertaut | belum | - |
| Catatan G1 bagian 6: `get_image_field` tanpa `.quiet()`, `--only` substring | belum | - |

(Dokumen ini dimutakhirkan di akhir tahap.)
