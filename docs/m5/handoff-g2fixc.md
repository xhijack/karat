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
| 1a O2b profil `ciopt` (kode, uji) | selesai: `[profile.ciopt]` (hunk `Cargo.toml`: `inherits = "dev"`, `opt-level = 2`, `debug-assertions`/`overflow-checks` true, `incremental = false`); `scripts/difftest.sh` `KARAT_CI_PROFILE` (`dev` bawaan, `ciopt`), `--ciopt-build` (nice -n 19, `KARAT_CIOPT_JOBS`, bawaan `CARGO_BUILD_JOBS` lalu 2) menulis stamp `karat.stamp` (rev HEAD saat build mulai, sha256 binary, detik), `ciopt_stale_reason` menolak binary basi (stamp hilang, rev lain, isi binary berubah, sumber dep-info `karat.d` atau manifest Cargo lebih baru/hilang) dengan exit 2 sebelum kunci dan pemulihan; `scripts/ci.sh` `ci_profile_init` (bawaan `ciopt` untuk `full`, `dev` lainnya, KARAT_CI_PROFILE dihapus dari env tahap lain), `stage_difftest` membangun ciopt di latar selama self-check lalu oracle vs Karat dengan `KARAT_CI_PROFILE=ciopt`, baris `difftest:profil ciopt <ok\|GAGAL> tunggu <n>s <build>s` (`ciopt_history`), gagal build = gagal tahap; `prune-target.sh` memangkas `target/ciopt` (hash build, incremental, `cargo clean --profile ciopt` sebelum dev). Uji: `ci-parallel-test.sh` kasus 10 (156 lulus: 10a profil, 10b sebelas kasus basi/segar dengan berkas tiruan, 10c-10e alur stage_difftest dengan difftest.sh tiruan: build serentak dengan self-check, oracle vs Karat sesudah build, gagal build, profil dev); ujung ke ujung dengan dep-info Cargo nyata di worktree: tanpa stamp ditolak, sesudah `--ciopt-build` diterima, sumber `karat-core/src/lib.rs` disentuh ditolak, profil `release` ditolak. Build dingin `-j 2` (dari nol, semua dependency): 636 dtk dinding, 1.243 dtk CPU, RSS rustc maks 1,5 GB, artefak `target/ciopt` 1,4 GB (di `/home`). e2e-karat tetap `target/debug/karat` (latar, mulai bersamaan dengan self-check sebelum build ciopt selesai, tidak di jalur kritis) | commit butir 1a |
| 5c `oracle-sandbox.sh` kelas `v` dan tahap `G<n>-fix[-<x>]` (review-g2 bagian 4.4, K-M5-37) | selesai: `sandbox_check_db` menerima `karat_m5(s\|g\|r\|v)NN_*`, `sandbox_check_stage` menerima `g<n>-fix`, `g<n>-fix-<huruf>`, `vNN` (mis. `SANDBOX_STAGE=g2-fix-c`, `v31`); DB tahap `G<n>-fix-<x>` tetap kelas `g` dua digit (`karat_m5g23_oe`). Self-test 79 lulus, 0 gagal; dengan regex lama 6 kasus baru gagal (`karat_m5v31_oe`, `g2-fix`, `g2-fix-c`, `g5-fix-a`, `v31`, `v01`); kasus prefix: `sandbox_alive_names karat-m5-g2-oe` tidak memungut `karat-m5-g2-fix-c-oe-7` | commit butir 5c/5d |
| 5d `karat-env.sh FORCE=1` tidak mengganti `var/assets` bila tag sama (handoff-wave2 bagian 9 butir 4) | selesai: `copy_needed` (FORCE_ASSETS=1, direktori tidak ada, atau penanda beda tag); FORCE=1 kini hanya memulihkan DB dan berkas site; salin paksa lewat `FORCE_ASSETS=1` (OE hidup harus `down` dulu). `scripts/karat-env.sh --self-test` 7 lulus (dipanggil tahap `rust` `ci.sh`); dengan logika lama (`FORCE=1 \|\| tag beda`) 2 kasus gagal ("FORCE=1 dan tag sama", "FORCE_ASSETS=1") | commit butir 5c/5d |

## Antarmuka nyata

(diisi per butir)

## Registri

(diisi per butir)

## Lingkungan

- Lanjutan ketiga (18 Des 2026 ±15.07 WIB): agen lanjutan kedua meng-commit `f06ef77` pukul 10.01 lalu terputus
  karena systemd-oomd membunuh seluruh sesi VS Code pukul 10.04.15 (journal: `app-com.microsoft.VSCode-*.scope:
  systemd-oomd killed 175 process(es)`; Chrome ikut 10.04.30). Tidak ada proses, container OE, atau penahan res-lock
  G2-fix-c yang tersisa; worktree `target/wt-g2fixc` masih membawa salinan perubahan `f06ef77` belum di-commit
  (identik, diperiksa `cmp`) dan dipindah ke HEAD `b1694f6`. Build memakai `CARGO_BUILD_JOBS=2` (catatan memori host
  ORCH 18 Des).
- Lanjutan kedua (18 Des 2026): agen sebelumnya terhenti tanpa commit; perubahan belum di-commit (dbdiff.rs, main.rs,
  ci.sh, ci-parallel-test.sh, handoff ini) diperiksa, diuji ulang, dan di-commit sebagai butir 5a/5b. Worktree
  dipindah ke HEAD `a80f104` dengan perubahan dibawa.

- Worktree build `target/wt-g2fixc` (HEAD terlepas) dengan `CARGO_TARGET_DIR=target/wt-g2fixc-target`; `var` dan
  `reference` di worktree adalah symlink ke tree utama. Edit dan commit dari tree utama lewat `commit-own.sh`.
