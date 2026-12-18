# Serah terima gelombang 3 M5 (gerbang G3)

Agen gerbang G3 (workflow `wf_a27a395f-ba5`), 18 Desember 2026, mulai 17.13 WIB. Port 19530 (proses kedua 19535; OE
19793/19893/19993), DB `karat_m5g30` (DB OE `karat_m5g30_oe`). Acuan: [plan.md](plan.md) bagian 3.3 baris G3, M5-D3,
M5-D4, M5-D5 (a, k), M5-D7 d, M5-D22, keputusan K-M5-1..K-M5-46 ([decisions.md](decisions.md)), dan handoff tahap
gelombang 3 (`handoff-s16.md`..`handoff-s21.md`, `handoff-g2fix.md`, `handoff-g2fixb.md`, `handoff-g2fixc.md`,
`handoff-keputusan.md` bagian 12-13 untuk ORCH pra-gelombang 3 dan ORCH pra-G3).

Dokumen ini merangkum gelombang 3 (S16-S21, G2-fix, G2-fix-b, G2-fix-c, ORCH pra-gelombang 3, ORCH pra-G3) dan hasil
G3. Review adversarial G3 dan regenerasi `owners.tsv` dijalankan orchestrator sesudah dokumen ini (tidak dikerjakan
agen gerbang).

Agen pertama terbunuh systemd-oomd pukul 17.39 WIB di butir (1) (kompilasi uji `make check`, bersama seluruh sesi VS
Code). Agen lanjutan G3 mulai 20.48 WIB: HEAD `ae62422`, satu perubahan belum di-commit milik G3 (`interfaces.md`, butir
5), DB `karat_m5g30` dan `var/sites-karat_m5g30` pendahulu masih ada (dipakai ulang lewat `karat-env.sh`), tanpa proses,
container, penanda `.dirty`/`.window`, atau penahan res-lock. Sejak catatan ORCH 20.50 setiap perintah berat dijalankan
lewat pembungkus scope systemd `heavy.sh` (MemoryHigh 7G, MemoryMax 9G, `CARGO_BUILD_JOBS=2`).

Memori host (catatan ORCH 18 Des): `CARGO_BUILD_JOBS=2`, satu build besar atau satu `cargo test --workspace` pada satu
waktu, Karat/worker/Playwright/OE dimatikan segera sesudah dipakai, `free -m` diperiksa sebelum build besar.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| (0) Tree bersih, tanpa agen tahap, tanpa `.dirty`, penahan res-lock yatim | selesai 17.15: HEAD `5f9c3ec` bersih, tanpa proses tahap atau container `karat-m5-*`, tanpa `/tmp/karat-oracle.lock.dirty`/`.window`; semua slot res-lock bebas; tidak ada DB/user `karat_m5*`, `var/sites-karat_m5*`, worktree tambahan, atau `target/wip/`; prune awal `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh`: `target/debug` 15 GB -> 6,4 GB, `/` 11 GB bebas, `/home` 72 GB bebas | |
| (1) `make check`, `cargo deny`, `commit-own-test`, `stub_registry`, `res-lock --self-test`, self-test harness `--repeat 2`, permintaan handoff ke G3 | lanjutan 20.50-21.10 (pendahulu terbunuh oomd di sini 17.39): `heavy.sh make check` rc 0 (1.938 lulus, 0 gagal, 3 diabaikan; satu peringatan manifest `unused dependency fancy-regex` karat-desk, bukan galat), `cargo deny` ok, `KARAT_STUB_GATE=M4 stub_registry` 13/0, `oracle_methods` 4/0, `commit-own-test` 874/0, `res-lock --self-test` 40/0, `check-m4-docs` dan `--final` LULUS, `ci-parallel-test.sh` 156/0; 7 kunci Redis bocor uji (`karat_test_s11mm_*` dari uji DB `karat-desk misc::scheduler` yang gagal di tengah sebelum pembersihan, `karat_test_jobs_*` 2,9 hari) dihapus per kunci; permintaan S21 ke pemilik `ci.sh`: `ci_db_test_env` mengekspor `KARAT_TEST_DB_ROOT_PASSWORD` sehingga `backup_restore::bolak_balik_db` tidak lagi dilewati di CI (commit ini); permintaan registri/Notice/uji integrasi pendahulu di `fd8b171`, `ae62422`; self-test harness `--repeat 2` di jendela (W2) | `fd8b171`, `ae62422`, commit ini |
| (2) Di luar kunci: uji acceptance 3 x3, spec 1/2/4 `TARGET=karat --repeat-each=3` dua proses, self-check Karat-vs-Karat, penutup S18 | Karat-saja selesai 21.31 (bagian 2): spec acceptance 1, 2, 4 `TARGET=karat` dua proses (A 19530, B 19535, worker; `KARAT_MILESTONE=M5`) `--repeat-each=3` **27/27 lulus** (5,7 menit), spec `@M5` lain (`desk-password`, `desk-jobs-scheduler`, `error-log`) **15/15**, 0 `Karat M1:`/0 5xx di log A, B, worker; penutup S18 (`desk-user-role` + `desk-my-settings` 9/9); self-check Karat-vs-Karat penuh `--milestone M4` **659/659 lulus**, 6.671 PASS, 0 FAIL (1.567 dtk badan, 26 menit). Uji acceptance 3 x3 dijalankan berpasangan dengan e2e-oracle di jendela (W5) karena tahap e2e-oracle menulis oracle | commit ini |
| (3) Jendela `G3-wave3` | belum | |
| (4) Notice, registri multi-tahap (termasuk AREA CLI), Upstream map | selesai 17.55 (bagian 5): `THIRD_PARTY_NOTICES.md` (BeautifulSoup pindah ke `karat-core/src/html/soup.rs`, bagian markdown2 2.5.5 diperiksa ulang dari image oracle), `docs/stubs.md` (AREA CLI; S-AUTH-13, S-DOC-08, S-DOC-12, S-DOC-15, S-HTTP-02, S-HTTP-21, S-HTTP-24, S-PERM-01), `docs/deviations.md` (DEV-37 S17, DEV-14 disegarkan), `docs/upstream-map.md` (enam baris S16-S21) | commit ini |
| (5) `interfaces.md` dicocokkan dengan HEAD | selesai 20.58 (bagian 13 baru `interfaces.md`): 165 nama aditif gelombang 3 (G2-fix, G2-fix-b, G2-fix-c, S16-S21, ORCH pra-G3) ada di `crates/` (skrip grep `pub`), 97 nama blok kode bagian 1-10 ada; satu-satunya signature lintas tahap yang berubah `SiteQueue::truncate_failed(limit, now_ms)` (G2-fix-b); `run_onload` dibuang (K-M5-43); `root_params`, `make_new_doc`, `FreshRead`/`Fill` privat sesuai teks | commit ini |
| (6) Butir unchecked review G2 (review-g2.md 4.3) | belum | |
| (7) Pemantauan ambang 3x dan proyeksi milestone | belum | |
| (8) Handoff gelombang 3 lengkap | belum | |
| (9) Pembersihan | belum | |

## Progres jendela

Ditulis sebelum dan sesudah setiap langkah (M5-D7 d). Agen pengganti yang menemukan jendela setengah jalan atau
penanda `/tmp/karat-oracle.lock.dirty` memulai dari langkah pemulihan (handoff-s04.md 4.1 langkah 3), lalu mengambil
alih token lewat `export KARAT_ORACLE_WINDOW="$(oracle_window_token)"`.

| Langkah | Mulai | Selesai | Hasil |
| --- | --- | --- | --- |
| (jendela belum dibuka) | | | |
