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
  Ambang tidak bisa diubah lewat env. Mode `source` aman di skrip `set -euo pipefail` (perbaikan commit kedua).
  `--self-test` 33 lulus, 0 gagal (meminfo palsu dan direktori kunci sementara). Baris tabel Perintah di `CLAUDE.md`.
- [x] **1. `scripts/report/`** (commit yang sama dengan butir ini). Dipindah dari skrip S18 M4 dan gerbang M4 di scratch
  (`m4-s18/cost.py`, `m4-s18/loc.py`, `m4-gate4/loc2.py`), tanpa nilai lokal tertanam:
  - `cost.py`: path transkrip lewat `--session-jsonl` (atau env `KARAT_COST_SESSION_JSONL`), harga lewat `--prices`
    (berkas JSON bertanggal, `scripts/report/prices-20261103.json` dari skill `claude-api` cache 3 Nov 2026), peta
    workflow dari `docs/m5/workflows.tsv` (label override), batas sesi orchestrator lewat `--orch-period ISO=LABEL`.
    Keluaran: Markdown, TSV per tahap, dan `--json`. Kode 2 untuk model tanpa harga atau workflow aktif tanpa peta.
  - `loc.py snapshot [REV]` dan `loc.py stages RANGE`. `--repo` bawaannya repo skrip. Tahap dibaca dari judul commit,
    dan `stages` membandingkan tanpa deteksi rename.
  - `test-cost.sh` (66 lulus): JSONL sintetis (dedupe `message.id` dan `tool_use.id`, kompaksi per `requestId`, titik
    potong, gabungan interval, `<synthetic>`, harga fast, label override, periode orchestrator, kegagalan bertipe),
    repo git sintetis untuk `loc.py`, dan grep tanpa path home, UUID sesi, alamat email, atau nama pengguna host.
  - Verifikasi atas data nyata (baca saja, keluaran di scratch): angka laporan M4 bagian 3–4 terulang persis.
    - Workflow M4: 118 agen, 17.316 panggilan, 17.859 tool call, jam aktif 36,13, agen-jam 68,98, $1.591.
    - Orchestrator M4: 219 panggilan, $40. Kompaksi M4: 42 panggilan, $13. M0–M3: $2.340.
    - `loc.py snapshot ede91dd`: produksi 114.719, uji 58.297, uji Rust 1.420, skenario 540, spec 14 (sama dengan
      skrip S18). `loc.py stages 2db826c..9f123c9` sama per tahap dengan `m4-gate4/loc2.py`.
    - Perintah M4: `--cutoff 2026-12-13T08:26:31Z --orch-first M0-M3 --orch-period 2026-12-11T02:32:00Z=M4`.
  - Usulan argumen untuk S26 (batas bagian 3): `--orch-first M0-M3 --orch-period 2026-12-11T02:32:00Z=M4
    --orch-period 2026-12-13T08:26:31Z=Gate2 --orch-period 2026-12-13T09:03:52Z=M5 --focus M5`.
- [x] **3. Pembersihan sisa riset G11** (M5-D8; 14 Des 05.12–05.16 WIB). Hanya sisa riset; DB, `var/sites`, kunci
  Redis, dan proses reviewer review pembuka (`karat_m5r01`, `karat_m5r02`) yang sedang berjalan tidak disentuh.
  - Dihapus: `var/sites-karat_m5r5`, `var/sites-karat_m5r6`, `var/sites-m5orchci` (masing-masing 60 KB), dan
    `target/m5r8-pbk` (65 MB).
  - Redis Karat DB 2: tiga kunci probe riset (`rq:job:karat.localhost||dcd2cc20-…` bertanggal 13 Des 15:17Z,
    `rq:queue:home-frappe-frappe-bench:default`, `rq:queues`) dihapus dengan `DEL` per kunci. DB 2 kini kosong.
  - Tidak ada sisa lain: DB dan user MariaDB `karat_m5r[1-9]*`/`karat_m5orch*` (termasuk `@'10.0.2.1'`), kunci Redis
    `karat_m5r[1-9]*|*`/`karat_m5orch*|*`, dan DB situs `rt*.localhost` di MariaDB oracle semuanya tidak ada.
  - Container `karat-m5r6-rt`, `karat-m5r6-rt-redis`, `karat-m5r7-oe`, dan `karat-m5r7-oe-redis` sudah tidak ada
    (`docker ps -a`). Port 18798/18799 tidak lagi mendengar, jadi salinan oracle di `0.0.0.0:18798` tidak perlu
    dilaporkan sebagai tindakan segera.
  - Ditolak izin (bagian 7): `docker stop karat-m4-s02-fx-redis` (dicoba sekali), dan penghapusan scratch riset
    `m5-plan/cli/rt/`.
- Syarat selesai (14 Des, sesudah `562c30c`): `make check` hijau (1.419 lulus, 0 gagal, 2 diabaikan), `cargo deny
  check` ok, `scripts/report/test-cost.sh` 66/0, `scripts/res-lock.sh --self-test` 33/0. Tree bersih untuk path yang
  disentuh (sisa working tree milik S4).
- [x] **4. Cek bersih plan bagian 9** ("Mulai dari tree bersih"), 14 Des 05.18 WIB, sesudah butir 3:
  - `SHOW DATABASES LIKE 'karat%'`: `karat_citest`, `karat_dev`, `karat_difftest`, `karat_pristine`, ditambah
    `karat_m5r01`/`karat_m5r02` milik reviewer yang berjalan. User MariaDB `karat_m5*` hanya `karat_m5r01@'%'` dan
    `karat_m5r02@'%'` (reviewer); tidak ada `@'10.0.2.1'`.
  - `var/sites-*`: `citest`, `difftest`, `karat_m5r01`, `karat_m5r02` (reviewer). Kunci Redis `karat_m5*|*` hanya
    milik `karat_m5r01` dan `karat_m5r02`.
  - Counter oracle (kueri baca saja ke `_3e181f3821d6dfc2`): `tabSeries` `'' 12`, `KT- 2`, `KT-SER-2026- 3`,
    `KTS- 7`; DNR `kt-rule-naming` dan tujuh `kt4-dnr-*` 0; Dashboard Settings 0 (cocok dengan snapshot). Tidak ada
    penanda `/tmp/karat-oracle.lock.dirty` atau `.window`.
  - Proses: tidak ada `karat (worker|schedule|dev)`. Yang berjalan hanya `karat serve` dua reviewer (port 19601,
    19602). Port 8024, 8025, dan 16398 bebas.
  - Container: `docker ps --filter name=karat-m` masih memuat `karat-m4-s02-fx-redis` (Up 2 hari, tindakan manual
    bagian 7). Tidak ada `karat-m5-*`.
  - `free -m`: available 6.370 MiB (≥ 3 GiB), swap terpakai 5.617 MiB (< 6 GiB, sisa ±0,5 GiB). `df -h /` 11 GB
    (≥ 8 GB). `git worktree list` hanya worktree utama.

## 7. Tindakan manual user (ditolak izin agen, pola K-G4-6)

Daftar ini ditambah ORCH dan agen gerbang. Pembersihan yang ditolak izin sesi agen tidak dicarikan jalan pintas
(M5-D8).

| Sisa | Asal | Isi dan risiko | Status |
| --- | --- | --- | --- |
| Container `karat-m4-s02-fx-redis` | S2 M4 (laporan M4 bagian 12) | Redis sementara, masih berjalan sejak 11 Des. Tidak ada port host. Membuat cek `docker ps --filter name=karat-m` tidak kosong | `docker stop` ditolak izin (Bootstrap B, 14 Des) |
| `/tmp/commit-own-test.jR3ySn` | Bootstrap ORCH A | Repo uji `commit-own-test.sh` dari run dengan ekspektasi salah | `rm -rf` ditolak izin (Bootstrap A) |
| `/tmp/res-lock-test.GLsyL1` | Bootstrap ORCH B | Direktori uji `res-lock.sh --self-test` dari run pertama yang gagal (berkas kunci dan meminfo palsu, tanpa proses) | `rm -rf` ditolak izin (Bootstrap B) |
| Scratch `m5-plan/cli/rt/` (732 KB) | Riset `riset5:cli` (gaps G11) | `site_config.json` situs sandbox `rt*.localhost` yang sudah dihapus: `db_password` DB sandbox dan `encryption_key` yang sama dengan kunci fixture publik di `CLAUDE.md`. Tidak ada rahasia produksi | `rm -rf` ditolak izin (Bootstrap B) |
| Scratch tahap M4 dan sisa lain laporan M4 bagian 12 | M4 | Lihat `docs/m4/report.md` bagian 12 | Masih terbuka (keputusan Gate 2 butir 16) |

## 8. Progres ORCH pasca-gelombang 1 (14 Des 2026)

Agen "ORCH pasca-gelombang 1" (workflow `wf_af18f0f5-f41`, mulai 09.06 WIB), berjalan sendirian sebelum penutupan
gelombang 1 dan G1. Keputusan yang diterapkan: `decisions.md` bagian "Keputusan ORCH sesudah gelombang 1 (14 Des
2026)" (K-M5-4..K-M5-14).

- [x] **1. K-M5-4 `scripts/res-lock.sh`** (commit yang sama dengan butir ini): kriteria memori kini `MemAvailable`
  ≥ 3 GiB dan laju swap-in ≤ 512 halaman/detik (selisih `pswpin` `/proc/vmstat` dalam sampel 2 detik, dibandingkan
  sebagai selisih ≤ 1.024 supaya 512,5 ditolak). Swap terpakai hanya dicetak. Env uji `RES_LOCK_VMSTAT` dan
  `RES_LOCK_VMSTAT2` hanya mengganti berkas sumber; ambang dan jarak sampel tetap. Vmstat tak terbaca, tanpa `pswpin`,
  atau `pswpin` menurun = galat kode 1. Skrip ditulis ke berkas baru lalu `mv` atomik di bawah `flock
  target/locks/res-lock.sh.lock` (plan bagian 9). `--self-test` 40 lulus, 0 gagal (kasus baru: avail 3071/3072, laju
  512/513 dan 512,5, swap penuh laju 0 lulus, vmstat tak terbaca, tanpa RES_LOCK_VMSTAT2 tidur 2 detik, ambang kebal
  env, swap thrash menolak `hold`). Host nyata 14 Des 09.11 WIB: `scripts/res-lock.sh mem` kode 0, "MemAvailable 8331
  MiB (ambang >= 3072), laju swap-in 7 halaman/detik (sampel 2 detik, ambang <= 512), swap terpakai 7691 MiB
  (informasi, tidak menahan slot)"; `status` semua slot bebas. Teks diperbarui: plan bagian 9 ("Sumber daya host",
  "Mulai dari tree bersih", butir baru A9 K-M5-9), M5-D24 (plan dan `decisions.md`), butir bootstrap bagian 3.2, baris
  risiko RAM bagian 10, "Riwayat revisi" (K-M5-4..K-M5-14), dan baris `res-lock.sh` tabel Perintah `CLAUDE.md`.
- [x] **2. K-M5-5 `scripts/check-m4-docs.sh`** (commit yang sama dengan butir ini): bila laporan M4 punya "## 14.
  Keputusan Gate 2", butir 3 (angka registri: baris stub per kelas, pengecualian ADR 0003, jumlah dan nomor tertinggi
  DEV) dan cek bagian Status `CLAUDE.md` (butir M4, port 8023, tanpa M3-D18, `DEV-1..N`, `N baris`) dibaca pada commit
  stempel M4 `9f123c9` lewat `git show`. Stempel tak terbaca = galat. Cek Gate 2 butir 9 (errata, ADR 0003 tanpa
  "menunggu Gate 2", `CLAUDE.md` tanpa "menunggu keputusan Gate 2") tetap atas working tree, karena keputusan Gate 2
  di-commit sesudah stempel. Sebelum bagian 14 perilaku lama (working tree). Argumen `--stamp-rev` hanya untuk
  `--self-test`, yang kini membuat repo git sementara per kasus dengan commit stempel. Ditulis ke berkas baru lalu `mv`
  atomik di bawah `flock target/locks/check-m4-docs.sh.lock`. Bukti di HEAD `2755d73` + perubahan ini: `--self-test`
  49 lulus, 0 gagal (10 kasus baru: registri HEAD bertambah baris M5 dengan stempel cocok lulus; stempel = HEAD, baris
  stub atau DEV stempel tidak cocok, `CLAUDE.md` stempel tanpa `DEV-1..3`/butir M4/8023, stempel tak terbaca,
  `CLAUDE.md` HEAD masih "menunggu keputusan Gate 2", dan registri working tree sebelum bagian 14 tetap ditolak);
  `--final` LULUS (sebelumnya 6 galat: baris 67 vs 66, diam 6 vs 5, dev 43 vs 44, devmax 45 vs 46, `CLAUDE.md`
  tanpa `DEV-1..46` dan `66 baris`). Baris tabel Perintah `CLAUDE.md` menyebut K-M5-5.
- [x] **3. `decisions.md`** (commit yang sama dengan butir ini): bagian baru "Keputusan ORCH sesudah gelombang 1 (14
  Des 2026)" memuat K-M5-4..K-M5-14 (tabel ID, keputusan, rujukan R0A-2/R0A-5/R0B-1..3/A9 dan handoff, terdampak),
  ditambah dua entri "Perubahan keputusan" (K-M5-4 atas M5-D24, K-M5-9 atas plan bagian 9).
