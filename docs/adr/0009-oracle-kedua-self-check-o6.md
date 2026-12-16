# ADR 0009: Oracle kedua untuk self-check (O6)

- Status: **opsi A diterima user 16 Desember 2026** (K-M5-40, `docs/m5/decisions.md`); keputusan atas opsi B atau C
  ditunda ke G3: bila proyeksi G3 sesudah opsi A masih > 45 menit, ORCH bertanya lagi ke user. Draf awal ditulis agen
  gerbang G2 M5 untuk ORCH, 15 Desember 2026 (M5-D4 "Cadangan").
- Konteks keputusan: M5-D4 (anggaran CI 45 menit, dinilai terhadap run terlama dari tiga run penutupan), `docs/m5/ci.md`
  bagian 7.1 (O6) dan 6.1, `docs/m5/handoff-wave2.md` bagian 6 (angka G2).

## Konteks

M5-D4 menetapkan jalur bersyarat: bila proyeksi G2 dengan O4 melewati 42 menit, `G2-fix-c` (gelombang 3) menyiapkan
O2b (profil Cargo `ciopt`) dan ORCH menulis draft ADR O6. G2 mengukur:

- `KARAT_MILESTONE=M4 scripts/ci.sh full` run `20261215T130939Z` (HEAD `6e2d6c3`, 596 skenario, O4 bawaan): **2.138
  dtk (35,6 menit)**. Jalur kritis `difftest` 1.928 dtk = self-check oracle 1.045 dtk + oracle vs Karat 857 dtk +
  paralel/roundtrip/`oracle-final`. Pasangan `rust ‖ e2e-oracle` 196 dtk.
- Biaya per skenario baru dengan O4 (badan skenario, self + oracle vs Karat): shared ±1,7 dtk, `isolation: reset` ±11,7
  dtk (termasuk dua reset per sisi dan segmen dbdiff penuh), realtime ±18 dtk.
- Sisa skenario M5 (gelombang 3-4, perkiraan `ci.md` 5.5 dikurangi yang sudah masuk): reset ±35-45, shared ±25-40,
  realtime 0-10; property password di CI ±25-75 dtk; pasangan `rust ‖ e2e-oracle` naik ≤ 64 dtk.
- **Proyeksi gerbang M5: ±2.615-3.051 dtk (±43,6-50,9 menit)**, di atas ambang 42 menit dan, di tengah rentang, di
  atas anggaran 45 menit. Rincian di handoff-wave2 bagian 6.

Self-check (oracle sisi A dan B = oracle yang sama) dan oracle vs Karat kini berurutan di satu oracle karena keduanya
memulihkan dan menulis oracle hidup. Dengan oracle kedua, self-check bisa berjalan serentak dengan oracle vs Karat,
sehingga jalur kritis `difftest` menjadi kira-kira `max(self-check, oracle vs Karat)` alih-alih jumlahnya.

## Opsi

1. **A. Tanpa O6: O2b + perbaikan skenario + O5 bila perlu.** O2b (`G2-fix-c`) hemat ±70-110 dtk (`ci.md` 7.1);
   perbaikan paritas `write/jobs/scheduled_job_type_stop` oleh pemilik S11 (dua tunggu kunci 50 dtk di oracle,
   handoff-wave2 bagian 9 butir 5) hemat hingga ±150 dtk; O5 (penghalang log pengganti `END_PAUSE`, terukur 119 dtk di
   run G2) hemat ±100-120 dtk. Proyeksi sesudah ketiganya ±38-44,6 menit. Risiko rendah-sedang; tidak menambah
   topologi.
2. **B. O6: oracle kedua (compose proyek lain, image `karat-oracle:v16.63.1` yang sama) khusus self-check.** Hemat
   ±850-1.150 dtk (setara durasi oracle vs Karat yang kini berurutan). Biaya dan risiko:
   - RAM: stack oracle sekarang ±2,6 GB (MariaDB 1,7 GB, backend 0,7 GB; `docker stats` 15 Des), host 16 GB dengan
     `MemAvailable` ±9,3 GB dan swap terpakai ±5,8 GB selama run G2; oracle kedua menambah ±1,5-2,6 GB pada host
     yang sama dengan layanan produksi (`res-lock` menahan slot bila `MemAvailable` < 3 GiB).
   - Disk: volume MariaDB dan berkas site oracle kedua harus di `/mnt/01DBBA1D2B3C1F60` (187 GB bebas), bukan disk
     root (9,9 GB bebas, ambang berhenti build 6 GB).
   - Topologi: port, nama DB, Redis cache/queue, socket.io, dan pemulihan cepat (`restore_oracle`, manifest pristine)
     berlipat dua; penjaga counter dan `finalize_oracle` harus memeriksa kedua oracle; skenario realtime self-check
     memakai socket.io oracle kedua.
   - Determinisme: dua oracle dari snapshot yang sama harus menghasilkan respons identik; perbedaan konfigurasi
     container menjadi sumber selisih baru di self-check.
3. **C. Mengubah anggaran M5-D4** (mis. 50 menit untuk gerbang M5). Keputusan user; tidak mengurangi waktu.
4. Opsi yang melonggarkan perbandingan (self-check parsial, jeda realtime dipendekkan tanpa bukti, kasus property
   dikurangi) tetap ditolak (`ci.md` 6.2, M5-D4).

## Rekomendasi (untuk ORCH dan user)

Opsi A dulu: `G2-fix-c` mengerjakan O2b di gelombang 3, pemilik S11 memperbaiki `scheduled_job_type_stop`, lalu G3
mengukur ulang dengan suite nyata gelombang 3. O5 hanya bila proyeksi G3 sesudah O2b masih > 45 menit (M5-D4). O6
(opsi B) baru diputuskan bila proyeksi G3 sesudah A tetap > 45 menit; sebelum itu cukup disiapkan rencana topologi di
`/mnt` tanpa menjalankannya. Opsi C hanya bila user memilih tidak menambah topologi.

## Konsekuensi bila B dipilih

Tahap baru yang menyalakan oracle kedua di awal `ci.sh full` (atau oracle kedua yang selalu hidup), `scripts/harness.sh`
dengan fungsi jendela dan pemulihan per oracle, `scripts/difftest.sh` yang menjalankan self-check terhadap oracle kedua
serentak dengan oracle vs Karat, uji negatif bahwa self-check tetap membandingkan dua sisi oracle, dan baris
`history.tsv` per oracle. Perkiraan kerja: L (satu tahap gelombang 3 atau 4).
