# Serah terima M5 tahap G2-fix-c (gelombang 3): CI dan harness

G2-fix-c memperbaiki temuan review G2 kelas CI dan harness serta menjalankan jalur bersyarat M5-D4 yang dipicu G2
(M5-D20, K-M5-30, K-M5-37, K-M5-38, K-M5-40; [review-g2.md](review-g2.md) bagian 2-4, [handoff-wave2.md](handoff-wave2.md)
bagian 6 dan 9-10), paralel dengan gelombang 3. Port 19523 (proses kedua 19528; OE 19797/19897/19997), DB `karat_m5g23`
(DB OE `karat_m5g23_oe`). Path pemilik: baris `G2-fix-c` di `docs/m5/owners.tsv` (ORCH `753026a`). Tahap ini dimulai
agen lanjutan 16 Des 2026 (agen pertama tidak pernah mulai; tidak ada proses, container, atau penahan yang tersisa).

Butir (urut prioritas, prompt tahap):

1. O2b profil Cargo `ciopt` (handoff-wave2 bagian 6, `ci.md` 7.1/7.3): `[profile.ciopt]` turunan `dev`, bawaan
   `KARAT_CI_PROFILE=ciopt` di `ci.sh full`, dibangun di latar selama self-check, binary basi ditolak (uji negatif),
   baris `history.tsv` `difftest:profil`, `prune-target.sh` menyertakan profil itu; ukur penghematan.
2. `write/jobs/scheduled_job_type_stop` (handoff-wave2 bagian 9 butir 5): paritas dan biaya ±158 dtk per run.
3. Runner: `DIFFTEST_ORACLE_SOCKETIO` (realtime terhadap OE) dan langkah `redis_check` (permintaan handoff-s09 bagian 3),
   lalu `write/jobs/error_log_insert_limited` memakai `redis_check`.
4. G2C-2: `desk/realtime/timeline_assign_events.yaml` menguji socket yang benar dan notifikasi ASSIGN dikonsumsi di
   langkah 1.
5. Kecil: `oracle-sandbox.sh` kelas `v` dan pola tahap `G<n>-fix-<x>`; rentang port OE TS dan Rust 19700-19999;
   `karat-env.sh FORCE=1` tidak mengganti `var/assets` bila tag sama; teks baris `difftest:myisam` menyebut mode.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | commit butir 5a |
| 5a teks `difftest:myisam` menyebut mode (handoff-wave2 bagian 9 butir 6) | selesai: `dbdiff::MyisamMode::key`, kunci ringkasan `myisam_mode`, baris runner `difftest:myisam <mode> (W4, S2): ...`, baris `history.tsv` `difftest:myisam <mode> <bagian> N skenario, M baris laporan` (ringkasan lama tanpa kunci = `?`); uji `baris_myisam_menyebut_mode`, `mode_myisam_dari_env`, `ci-parallel-test.sh` 8g/8m (126 lulus) | commit butir 5a |
| 5b rentang port OE Rust 19700-19999 (teks K-M5-20) dan kelas DB OE `v` di runner | selesai sisi Rust (`main.rs:OE_HTTP_PORTS`, `is_oe_db_name`); TS `e2e/tests/target-kind.ts` sudah 19700-19999 sejak ORCH pra-gelombang 2; uji `target_oe_eksplisit_dan_oracle_hidup_ditolak` (batas 19700/19999 diterima, 19699/20000 ditolak, `karat_m5v31_oe` diterima) | commit butir 5a |

## Antarmuka nyata

(diisi per butir)

## Registri

(diisi per butir)

## Lingkungan

- Lanjutan kedua (18 Des 2026): agen sebelumnya terhenti tanpa commit; perubahan belum di-commit (dbdiff.rs, main.rs,
  ci.sh, ci-parallel-test.sh, handoff ini) diperiksa, diuji ulang, dan di-commit sebagai butir 5a/5b. Worktree
  dipindah ke HEAD `a80f104` dengan perubahan dibawa.

- Worktree build `target/wt-g2fixc` (HEAD terlepas) dengan `CARGO_TARGET_DIR=target/wt-g2fixc-target`; `var` dan
  `reference` di worktree adalah symlink ke tree utama. Edit dan commit dari tree utama lewat `commit-own.sh`.
