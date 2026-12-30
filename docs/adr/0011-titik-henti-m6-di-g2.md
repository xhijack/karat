# ADR 0011: Titik henti M6 di Gerbang 2

- Status: **Diterima, opsi A** (user, 23 Desember 2026, K-M6-62).
- Penulis: ORCH, 23 Desember 2026, sesudah G2 (`docs/m6/review-g2.md`).
- Aturan: M6-D25 dan jawaban user U1b (`docs/m6/plan.md`): proyeksi di atas 18 H berarti berhenti, menulis draf ADR, dan
  bertanya. H = 5,7 jam aktif.

## Ringkasan

G2 lulus. Install site, migrate, membuat DocType lewat Desk, dan `karat doctor` bekerja dan cocok dengan Frappe. Yang perlu
diputuskan adalah apakah biayanya masih masuk akal untuk melanjutkan ke gelombang 3.

| Ukuran per 23 Des 2026 pukul 15.42 | Nilai |
| --- | --- |
| Jam aktif terpakai | 29,0-30,6 jam = 5,08-5,37 H |
| Biaya setara API | $1.562 |
| Proyeksi (a), menurut pola M5 | 17,5-18,5 H |
| Proyeksi (b), menurut sisa baris kode | 12,1-13,9 H |

Aturannya memakai angka terbesar, yaitu (a), dan ujung atasnya melewati 18 H.

**Rekomendasi: pilihan A.** Proyeksi (a) menganggap baru 29 % pekerjaan selesai. Itu tidak cocok dengan keadaan sekarang:
kode gelombang 3 (S13, S16, S17, S18, S20) sudah ditulis dan ditinjau, dan jamnya sudah termasuk di angka terpakai. Yang
belum adalah perbaikan sesudah tinjauan, kompilasi, dan pengujiannya. Proyeksi (b) menghitung gelombang 3 penuh sebagai sisa
dan tetap di bawah 15 H.

## Pilihan

| | Isi | Hasil di akhir |
| --- | --- | --- |
| **A** | Lanjut ke gelombang 3 dengan potongan P-1 (`karat gen types`) dan P-4 (laporan "User Doctype Permissions") ke M7. Hitung ulang di G3. Gelombang 4 tidak dimulai tanpa jawaban user, seperti B′ | Sesudah G3: acceptance 1, 3, 4, 5, dan 6 terbukti: setup wizard, app Rust sendiri, `karat new`, dan `migrate --all-sites` |
| **B** | Seperti A, tetapi M6 ditutup di G3. Gelombang 4 (email, cetak, workflow, app contoh di Desk) menjadi milestone sendiri | Lebih murah sekarang. Acceptance 2 belum terpenuhi, jadi M6 ditutup dengan errata |
| **C** | Berhenti di sini | Karat bisa memasang dan memigrasikan site, tetapi belum bisa dipasang tanpa repo ini, dan site baru belum punya setup wizard. Kode gelombang 3 tersimpan tanpa pernah diuji |

## Pagar bila A dipilih

- Jam aktif kumulatif di G3 paling banyak 9,18 H (18 H x 0,51). Bila terlewati, berhenti dan tanya user.
- P-2 (CSS email) dan P-6 (cetak P5) dinilai lagi di G3.
- `ci.sh full` diproyeksikan menjadi sekitar 50 menit sesudah semua tahap masuk. Itu tepat di ambang M6-D4 dan masih di bawah
  anggaran 55 menit. Pilihan A berarti menerimanya; bila di G3 terukur di atas 55 menit, topologinya diperbaiki dulu.

## Yang tetap berjalan selama menunggu

Hanya pengerasan batas masukan gelombang 2 (K1 dan K2 kelompok B) dan dokumen. Gelombang 3 tidak dikompilasi.
