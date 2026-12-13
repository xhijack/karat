# M5: catatan workflow orchestrator (data laporan M5)

Catatan orchestrator untuk [plan.md](plan.md) bagian 11 butir 1: orchestrator mencatat ID workflow, ID task, mulai,
selesai, jeda, dan resume setiap gelombang dan gerbang di sini, dengan peta workflow → milestone di
[workflows.tsv](workflows.tsv). Dokumen ini ditulis Bootstrap ORCH bagian A pada 14 Des 2026; baris berikutnya
ditambahkan ORCH di setiap gerbang. Keputusan orchestrator ada di "Riwayat revisi" [plan.md](plan.md) dan, sesudah S1,
di `decisions.md`. Penulisnya hanya ORCH (plan bagian 9 "Satu penulis per file bersama").

Sumber dan cara baca mengikuti [docs/m4/handoff-keputusan.md](../m4/handoff-keputusan.md) bagian "Sumber dan cara
baca":

- **Data orchestrator** mencakup ID task, jeda, resume, dan hasil gerbang. Jam yang bisa dicek dicocokkan dengan
  transkrip.
- **Mulai dan selesai**: timestamp baris pertama paling awal dan baris terakhir paling akhir di antara
  `agent-*.jsonl` di `~/.claude/projects/-home-erpnext/<sesi>/subagents/workflows/<id>/`. Sesi orchestrator:
  `29f46c08-90ff-4805-979d-54bdb854c2a3`. Jam ditulis WIB (UTC+7), UTC dalam kurung.
- **Agen**: jumlah entri `started` di `journal.jsonl`, dengan jumlah entri `result` dalam kurung.
- **Jam aktif** adalah gabungan interval [timestamp pertama, terakhir] per agen. **Agen-jam** adalah jumlah durasi
  agen.
- Angka di sini indikatif: dihitung Bootstrap ORCH dengan skrip kecil di scratch dari timestamp dan label saja, tanpa
  token dan biaya. S26 menghitung ulang semuanya dengan `scripts/report/cost.py` sampai titik potong (plan bagian 11
  butir 2 dan 8).
- Isi transkrip tidak disalin ke repo. Repo ini publik (K-M5-2): tidak ada data pribadi atau identitas akun.

## 1. Workflow M5

| Workflow | Isi | Task, jeda, dan resume | Mulai (dari transkrip) | Selesai (dari transkrip) | Agen | Jam aktif | Agen-jam | Hasil |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `wf_ce175b7a-ff8` (script `karat-gate2-m5-plan-wf_ce175b7a-ff8.js`) | Fase "Gate 2": pencatatan keputusan Gate 2 oleh agen `catat Gate 2`, tidak dihitung ke M4 maupun M5. Perencanaan M5: riset delapan area (`riset5:timeline`, `customize`, `users`, `jobs`, `auth`, `cli`, `acceptance`, `ci`), `kritik M5`, `rencana M5`, review tiga lensa (`review:acceptance`, `review:feasibility`, `review:fidelity`), dan `revisi M5` | **Percobaan pertama**: 15 agen mulai 13 Des 16.03 (09:03Z). Terputus batas pemakaian mingguan akun (data orchestrator) pukul 16.23–16.24 (09:23–09:24Z). `catat Gate 2` berhenti sesudah enam commit (terakhir `56f6f30`, 16.22), dan lima agen riset pertama berhenti tanpa hasil. Sembilan entri sesudahnya (`riset5:cli`, `acceptance`, `ci`, kritik, rencana, tiga review, revisi) tercatat `started` pada 16.23–16.24 tanpa kerja (16 baris transkrip per agen, durasi < 1 menit). **Resume** 22.00 (15:00Z), dengan script yang sama diperbarui pukul 22.00, sebagai 15 entri baru. Sesudah resume tanpa jeda: riset 22.00–23.03, kritik 23.03–23.24, rencana 23.24–00.03, review 00.03–00.24, revisi 00.24–00.54 | 13 Des 16.03 (09:03Z) | 14 Des 00.54 (13 Des 17:54Z) | 30 (15); tanpa `catat Gate 2`: 28 (14) | 3,25 (tanpa `catat Gate 2`: 3,25) | 9,17 (tanpa `catat Gate 2`: 8,45; `catat Gate 2` sendiri 0,73) | Pencatatan Gate 2 selesai (`10a376d`, `8ebe1aa`, 13 Des 22.04). Draft rencana revisi 1. ORCH meng-commit riset, kritik, dan rencana sebagai `481c844` dan ADR 0007 sebagai `60c4855` (14 Des 04.45), lalu menerima rencana (K-M5-1) sesudah user menjawab U9 (K-M5-2) |
| `wf_85420bf3-f50` (script `karat-m5-wave1-wf_85420bf3-f50.js`) | Menurut label script: fase "Bootstrap" (`bootstrap M5 A`, `bootstrap M5 B`), "Review pembuka" (`review pembuka A`, `B`), gelombang 1 (S1–S8), dan "Gerbang 1". Bootstrap ORCH bagian A berjalan sendirian; agen lain menunggu | Bootstrap ORCH bagian A (agen `bootstrap M5 A`): mulai 14 Des 04.51 (13 Des 21:51Z). Sisanya diisi ORCH | 14 Des 04.51 (13 Des 21:51Z) | berjalan | 1 (0) saat ditulis | – | – | Bootstrap A: `f26b598` (rencana diterima), `37e3857` (`owners.tsv`, `commit-own.sh`), `921087c` (kepala `review-g0.md`), dan commit dokumen ini |

**ID workflow ini.** Aturannya: direktori terbaru di `subagents/workflows/` yang `journal.jsonl`-nya memuat label
"bootstrap M5". Saat dokumen ini ditulis, direktori itu adalah `wf_85420bf3-f50`, satu-satunya yang memuat label
`bootstrap M5 A` (fase "Bootstrap"); direktori itu juga yang terbaru (14 Des 04.51).

## 2. Peta workflow → milestone

Peta lengkap M0–M5 ada di [workflows.tsv](workflows.tsv). Baris M0–M4 berasal dari
[docs/m4/handoff-keputusan.md](../m4/handoff-keputusan.md) bagian 1–2. Jumlah direktori per milestone: M0 1, M1 4
(satu tanpa agen), M2 4, M3 9, M4 7, dan M5 2 sampai titik ini. Satu baris berlabel menimpa milestone workflow:
agen `catat Gate 2` di `wf_ce175b7a-ff8` diberi `Gate2`. Pencatatan Gate 2 berlangsung sesudah titik potong biaya M4
(2026-12-13T08:26:31Z) dan menurut plan bagian 11 butir 1 tidak masuk M5, jadi dilaporkan terpisah.

## 3. Transkrip orchestrator dan subagen lepas

- **Sesi orchestrator**: `~/.claude/projects/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3.jsonl` masih sesi
  yang sama sejak M0 dan masih berjalan. Usulan pembagian untuk S26 (alat biaya menerima batas lewat argumen, U9):
  - M4 sampai titik potong 2026-12-13T08:26:31Z (commit stempel M4);
  - rentang sesudahnya sampai peluncuran `wf_ce175b7a-ff8` (entri agen pertama 2026-12-13T09:03:52Z) adalah penyajian
    dan keputusan Gate 2, sehingga masuk `Gate2`;
  - M5 dimulai sejak entri itu.
  Batas M3/M4 tetap 2026-12-11T02:32Z ([docs/m4/handoff-keputusan.md](../m4/handoff-keputusan.md) bagian 3).
- **Subagen lepas** (`29f46c08…/subagents/agent-*.jsonl`): tetap tiga transkrip bertanggal 8 Des (rentang M3), jadi
  belum ada subagen lepas di M5. Panggilan kompaksi `subagents/model-calls/calls.jsonl.record` terakhir berubah 12 Des
  (rentang M4).
- **Sesi lain** di `~/.claude/projects/-home-erpnext/*.jsonl` tidak bertambah sejak catatan M4 (empat berkas lain,
  semuanya sebelum 9 Des).

## 4. Kejadian yang memengaruhi kecepatan dan biaya

- **Batas pemakaian mingguan** memutus `wf_ce175b7a-ff8` pada 13 Des 16.23–16.24. Jeda tanpa agen berlangsung ±5,6 jam
  (resume 22.00). Token percobaan pertama ikut terhitung di biaya, sedangkan jeda tidak masuk jam aktif.

## 5. Progres Bootstrap ORCH bagian A (14 Des 2026)

Butir dari prompt ORCH (plan bagian 3.2 "Pra-gelombang: bootstrap ORCH"). Bootstrap bagian B mengerjakan sisanya:
`scripts/report/`, `scripts/res-lock.sh`, pembersihan G11, dan cek tree bersih.

- [x] **1. Rencana diterima** (`f26b598`): status dokumen "diterima", entri "Riwayat revisi" K-M5-1..3, dan kolom
  "Status putusan (14 Des 2026)" di bagian 1 untuk U1–U9.
- [x] **2. Kepemilikan** (`37e3857`): `docs/m5/owners.tsv` (baris `*`, ORCH, S1..S8 dari butir "Pemilik" plan bagian
  3.2 ditambah `handoff-sNN.md`, G1), bawaan `scripts/commit-own.sh` ke tabel M5, dan `scripts/commit-own-test.sh`
  (267 lulus, 0 gagal; kasus 9 terikat tabel M5, kasus S3b).
- [x] **3. Kepala `docs/m5/review-g0.md`** (`921087c`): daftar periksa lensa A (15 butir) dan lensa B (15 butir),
  aturan reviewer, serta bagian kosong "Temuan mentah" dan "Verifikasi".
- [x] **4. Dokumen ini dan `docs/m5/workflows.tsv`** (commit yang sama dengan butir ini).
- Syarat selesai: `make check` hijau (14 Des, sesudah `37e3857`), `scripts/commit-own-test.sh` hijau, dan
  `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` hijau. Tree bersih untuk path yang disentuh.

**Lingkungan.** Run pertama `scripts/commit-own-test.sh` dengan dua ekspektasi uji yang salah (sudah diperbaiki
sebelum commit) meninggalkan direktori kerja bawaan `/tmp/commit-own-test.jR3ySn`. Skrip hanya menghapusnya sendiri
bila semua kasus lulus, dan perintah `rm -rf` agen untuk direktori itu ditolak izin, jadi direktori itu masuk daftar
tindakan manual (pola K-G4-6). Run berikutnya memakai `TMPDIR` scratch, dan direktorinya terhapus sendiri.

## 6. Progres Bootstrap ORCH bagian B (14 Des 2026)

Butir dari prompt ORCH (plan bagian 3.2 "Pra-gelombang: bootstrap ORCH"), berjalan paralel dengan dua reviewer review
pembuka (baca saja, port 19601/19602, DB `karat_m5r01`/`karat_m5r02`) dan S4. Mulai 05.08 WIB (13 Des 22:08Z).

- [x] **2. `scripts/res-lock.sh`** (commit yang sama dengan butir ini): semafor `flock` di `target/locks/`
  (`res-<kelas>-<n>.lock`): `oe` 2 slot, `playwright` 2 slot, `release` 1 slot. Sebelum memberi slot (semua kelas)
  skrip memeriksa `MemAvailable` ≥ 3 GiB dan swap terpakai < 6 GiB dari `/proc/meminfo`, menunggu ≤ 900 detik
  (`RES_LOCK_WAIT`), lalu gagal kode 3 dengan penyebab terakhir (pemegang slot atau angka memori). Mode `run` (slot
  selama perintah; fd tidak diwariskan), `hold`/`release <token>` (penahan `setsid` di latar untuk slot lintas
  panggilan shell, umur maksimum bawaan 4 jam), `status`, `mem`, dan `source` (`res_lock_acquire`/`res_lock_release`).
  Ambang tidak bisa diubah lewat env. `--self-test` 32 lulus, 0 gagal (tiga run berturut-turut; meminfo palsu dan
  direktori kunci sementara). Baris tabel Perintah di `CLAUDE.md`.
- [ ] **1. `scripts/report/{cost.py,loc.py,test-cost.sh}`**.
- [ ] **3. Pembersihan sisa riset G11** dan container `karat-m4-s02-fx-redis`.
- [ ] **4. Cek bersih plan bagian 9** ("Mulai dari tree bersih").
