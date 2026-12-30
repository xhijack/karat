# ADR 0009: Oracle kedua untuk self-check (O6)

- Status: **opsi A diterima user 16 Desember 2026** (K-M5-40, `docs/m5/decisions.md`); keputusan atas opsi B atau C
  ditunda ke G3: bila proyeksi G3 sesudah opsi A masih > 45 menit, ORCH bertanya lagi ke user. Draf awal ditulis agen
  gerbang G2 M5 untuk ORCH, 15 Desember 2026 (M5-D4 "Cadangan"). **G3 (19 Desember 2026): proyeksi sesudah opsi A
  tetap > 45 menit** (±48-51 menit, bagian "Pengukuran G3"); usulan O5 ditulis, keputusan B atau C kembali ke ORCH dan
  user (agen gerbang tidak memutuskan).
  **Diputuskan user 19 Desember 2026 (K-M5-60): opsi C, anggaran gerbang M5 55 menit; O6 tidak diambil; O5 tetap
  dikerjakan (G3-fix-h, K-M5-58).**
  **Diputuskan user 22 Desember 2026 untuk M6 (U2, K-M6-3): self-check pindah ke OE serentak dengan oracle vs Karat
  (O9), anggaran tetap 55 menit; lihat "Adendum M6".**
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

## Pengukuran G3 (19 Desember 2026)

Opsi A sudah dikerjakan: O2b (`G2-fix-c` `9d3391c`, profil `ciopt` bawaan `ci.sh full`) dan perbaikan
`write/jobs/scheduled_job_type_stop` (`G2-fix-c`, DEV-56; dua tunggu kunci 50 dtk hilang). Dua run
`KARAT_MILESTONE=M4 scripts/ci.sh full` gerbang G3 untuk `811124a` (suite 659 skenario, gelombang 3 masuk; keduanya
GAGAL hanya karena uji paralel P1 sisi oracle dan, di run kedua, satu uji Rust; durasi tetap sah,
`docs/m5/handoff-wave3.md` bagian 6):

| Bagian | `20261218T160317Z` | `20261218T165509Z` | `20261218T182316Z` (LULUS) | G2 `20261215T130939Z` |
| --- | --- | --- | --- | --- |
| total | 2.869 dtk (47,8 menit) | 2.960 dtk (49,3 menit) | **3.100 dtk (51,7 menit)** | 2.138 dtk |
| `rust` ‖ `e2e-oracle` | 242 | 217 (rust merah 118) | 367 (termasuk kompilasi uji `karat-difftest` 126 dtk sesudah perubahan kode G3-fix-d) | 196 |
| self-check | 1.445 (build `ciopt` dingin 752 dtk di latar) | 1.546 (`ciopt` segar, 1 dtk) | 1.538 (`ciopt` segar) | 1.045 |
| oracle vs Karat (`ciopt`) | 1.142 (badan 1.097: `END_PAUSE` 131,8, tunggu job 200,6, reset 81,1, dbdiff penuh 25,4) | 1.157 (badan 1.113) | 1.156 (`END_PAUSE` 131,8, tunggu job 203,5, reset 80,9, dbdiff penuh 24,9) | 857 (`dev`) |
| paralel, roundtrip, `oracle-final` | ±26 | ±28 | ±27 (P1 dengan ronde pemanasan serentak, G3-fix-d) | ±26 |

Run ketiga (`20261218T182316Z`, HEAD `6105dda`, kode akhir `0862187`, lanjutan ke-2 G3) LULUS. `ci-stats.py --full-only
--since 20261218T160000Z`: median 2.960, maks 3.100 dtk; tanpa kompilasi satu kali 126 dtk di tahap `rust` run itu
±2.975 dtk. Proyeksi di bawah tidak berubah arah (tetap > 45 menit).

- **O2b resmi**: oracle vs Karat penuh profil `dev` di jendela G3 (W4, kode Karat sama, tanpa dbdiff penuh) badan 1.162
  dtk vs `ciopt` badan 1.071-1.088 dtk tanpa dbdiff penuh: **-74..-90 dtk (-6..-8%)**, di rentang proyeksi `ci.md` 7.1
  (-70..-110). Build `ciopt` dingin 752 dtk berjalan di latar selama self-check tanpa perlambatan self-check yang
  terukur (selisih antar-run ±100 dtk adalah derau host; run dengan build lebih cepat).
- Pertumbuhan sejak G2: self-check +400-500 dtk (70 skenario gelombang 3, sebagian besar `isolation: reset`:
  `write/customize` 112, `write/timeline` 87, `write/user` 85 dtk; `desk/realtime` 151 -> 192 dtk) dan oracle vs Karat
  +285-300 dtk.
- **Proyeksi gerbang M5** (sisa gelombang 4: S22 `backup-rt` di latar, skenario S23 ±10-20 shared, proyek spec S24,
  gerbang `@M5`/H5/H9 tanpa tambahan waktu): ±2.890-3.040 dtk (**±48-51 menit**), di atas anggaran 45 menit dan ambang
  42 menit M5-D4.
- Dengan **O5** (penghalang log pengganti `END_PAUSE`, terukur 131,8 dtk per run): ±-100..-120 dtk -> ±2.770-2.940 dtk
  (±46-49 menit), **masih di atas 45 menit**. Dengan **O6** (opsi B): jalur kritis `difftest` menjadi kira-kira
  max(self-check, oracle vs Karat) = ±1.550 dtk, hemat ±1.100-1.160 dtk -> ±1.750-1.900 dtk (±29-32 menit). Opsi C:
  anggaran gerbang M5 minimal ±52 menit (maks terukur + pertumbuhan + derau ±3%).

**Usulan O5 (G3, untuk ORCH)**: ganti jeda tetap `END_PAUSE` 200 ms per skenario oracle vs Karat
(`crates/karat-difftest/src/logattr.rs`) dengan penghalang log: harness mengirim request penanda (mis. `GET
/api/method/ping` ber-header `X-Karat-Barrier: <id>`) ke Karat di akhir skenario dan menunggu baris log JSON request itu
(NFR-4, `SPEC.md:463`) muncul di `karat-serve.log`, sehingga semua baris H5 milik skenario sebelumnya pasti sudah
tertulis (log satu aliran berurutan per proses); worker Karat memakai penanda yang sama lewat antrean. Uji negatif
wajib: baris D-4 yang ditulis terlambat (sesudah respons, misalnya after-commit) tetap teratribusi ke skenario yang
benar, dan skenario tanpa penghalang tetap gagal tegas. Perkiraan ±180-250 baris Karat + harness (`ci.md` bagian 8),
hemat ±100-120 dtk; pemilik `logattr.rs`/`runner.rs` + `karat-http` (penanda log), gelombang 4 atau tahap G3-fix. O5
saja tidak cukup untuk 45 menit; nilainya bergantung pada pilihan B atau C.

## Pengukuran O5 (G3-fix-h, 19 Desember 2026)

O5 dikerjakan tahap G3-fix-h (K-M5-58) sebagai margin anggaran opsi C (K-M5-60); rinci di `docs/difftest.md`
"Penghalang log H5 (O5)" dan `docs/m5/ci.md` 7.5b. Beda dengan usulan di atas: header `X-Karat-Log-Barrier`; Karat
menulis baris penanda sendiri (`karat_http::log_barrier`, hanya dengan env `KARAT_LOG_BARRIER=1`) sesudah menunggu
semua task terdaftar `karat_http::tasks` (siklus request lain dan after-response) selesai, bukan sekadar baris request
penanda; worker tidak memakai penanda lewat antrean, karena satu pembacaan antrean Karat bernilai nol sesudah penanda
sudah membuktikan semua baris job tertulis (dequeue memindahkan job ke `started` secara atomik, dan worker menulis
baris galatnya sebelum ack). Skenario ber-langkah realtime tetap ditambah `END_PAUSE` (handler socket.io tidak
terdaftar di `tasks`). Uji negatif wajib ada (`runner::tests::o5_*`): baris D-4 yang ditulis 500 ms (task
sesudah respons) atau 400 ms (worker) sesudah respons terakhir milik skenario pemicunya, sedangkan dengan `END_PAUSE`
baris yang sama jatuh ke skenario berikutnya; server tanpa penanda, `idle=false`, dan server mati gagal tegas.

Pengukuran tahap (bukan angka otoritatif; G4 mengukur run `full`): OE `g3-fix-h` vs Karat pribadi profil `dev`,
`karat-difftest --milestone M5 --only read/` (298 skenario), dua putaran dengan urutan mode dibalik; status langkah,
6 skenario gagal karena lingkungan OE (berkas lewat nginx, `socketio_port`), dan baris D-4 identik di kedua mode.

| Putaran | `DIFFTEST_LOG_BARRIER=0` (`END_PAUSE`) | `DIFFTEST_LOG_BARRIER=1` (penghalang) | Hemat |
| --- | --- | --- | --- |
| 1 (0 lalu 1) | badan 192,8 dtk, `END_PAUSE` 59,6 dtk | badan 130,1 dtk, penghalang 298 kali 1,3 dtk | 62,7 dtk |
| 2 (1 lalu 0) | badan 194,6 dtk, `END_PAUSE` 59,6 dtk | badan 129,2 dtk, penghalang 298 kali 1,2 dtk | 65,4 dtk |

Biaya penanda ±4 ms per skenario. Proyeksi run `full` gerbang (oracle vs Karat ±659 skenario, `END_PAUSE` 131,8 dtk di
G3): hemat ±120-128 dtk, sisa ±3 dtk penanda dan ±4 dtk `END_PAUSE` skenario realtime. Proyeksi G3 ±2.890-3.040 dtk
menjadi ±2.770-2.920 dtk (±46-49 menit), di bawah anggaran opsi C 55 menit.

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

## Adendum M6 (22 Desember 2026): O9, self-check di OE (U2, K-M6-3)

O6 di atas menuntut stack oracle kedua lengkap dengan MariaDB sendiri. O9 mengambil manfaat yang sama lebih murah: OE
(`scripts/oracle-sandbox.sh`, image oracle yang sama, MariaDB bersama, DB dan Redis sendiri) menjalankan self-check,
sementara oracle hidup dipakai oracle vs Karat. Rinci di `docs/m6/ci.md` 7.1.

- **Topologi.** Langkah latar `self-check` `scripts/ci.sh full` di OE-1 (port 20080-20082, DB `karat_citest_m6oe`,
  slot `oe` yang dipesan di awal run). DB OE wajib `JUMLAH BEDA` 0 terhadap `fixtures/verify-v<n>.sql` sebelum dan
  sesudah self-check, dan sesudahnya direset lalu dicocokkan dengan manifest pristine. Skenario, kasus property, dan
  pembandingnya sama dengan self-check di oracle hidup.
- **OE yang gagal naik menggagalkan run.** Tidak ada jalan kembali otomatis ke oracle hidup.
- **Syarat sah.** O9 menjadi bukti gerbang hanya bila di G1 self-check OE dan self-check oracle hidup atas HEAD yang
  sama memberi himpunan skenario, putusan, dan status per langkah yang identik (`scripts/report/ci-stats.py setara`,
  selisih 0). Selisih apa pun = O9 belum sah sampai sebabnya ditutup.
- **Anggaran 55 menit**, dinilai terhadap run terlama. G2 berhenti dan bertanya ke user bila proyeksinya > 50 menit
  (M6-D4).
- **Cadangan (b').** Bila O9 tidak sah atau proyeksinya melewati anggaran: anggaran 90 menit dengan self-check di oracle
  hidup, `KARAT_CI_SELF_ON_LIVE=1 scripts/ci.sh full` (tercatat `self-check:sumber`). Hanya berlaku sesudah G1 atau G2
  memutuskannya dan mencatatnya di `docs/m6/decisions.md`.
- **Tidak berubah.** Opsi yang melonggarkan perbandingan tetap ditolak: self-check tidak dipindah ke `nightly`, jumlah
  skenario dan kasus property tidak dikurangi.

Proyeksi saat adendum ditulis (`ci-stats.py proyeksi`, tiga run penutupan M5): 33-37 menit untuk suite M5, 43-50 menit
dengan skenario M6 menurut `docs/m6/ci.md` 5.2. Self-check di oracle hidup dengan suite yang sama: 48-49 dan 63-66 menit.
