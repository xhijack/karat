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

**Status tahap (18 Des 2026 ±16.30 WIB): semua butir 1-5 selesai.** Terbuka untuk G3: tiga skenario di bagian
"Jendela G3" (oracle hidup, jendela ±5 menit) dan angka resmi O2b (run `full` `ciopt` vs `dev`, baris 1b). Tidak ada
stub baru; deviasi baru hanya DEV-56. Tidak ada permintaan path ke tahap lain.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `f06ef77` |
| 5a teks `difftest:myisam` menyebut mode (handoff-wave2 bagian 9 butir 6) | selesai: `dbdiff::MyisamMode::key`, kunci ringkasan `myisam_mode`, baris runner `difftest:myisam <mode> (W4, S2): ...`, baris `history.tsv` `difftest:myisam <mode> <bagian> N skenario, M baris laporan` (ringkasan lama tanpa kunci = `?`); uji `baris_myisam_menyebut_mode`, `mode_myisam_dari_env`, `ci-parallel-test.sh` 8g/8m (126 lulus) | `f06ef77` |
| 5b rentang port OE Rust 19700-19999 (teks K-M5-20) dan kelas DB OE `v` di runner | selesai sisi Rust (`main.rs:OE_HTTP_PORTS`, `is_oe_db_name`); TS `e2e/tests/target-kind.ts` sudah 19700-19999 sejak ORCH pra-gelombang 2; uji `target_oe_eksplisit_dan_oracle_hidup_ditolak` (batas 19700/19999 diterima, 19699/20000 ditolak, `karat_m5v31_oe` diterima) | `f06ef77` |
| 1a O2b profil `ciopt` (kode, uji) | selesai: `[profile.ciopt]` (hunk `Cargo.toml`: `inherits = "dev"`, `opt-level = 2`, `debug-assertions`/`overflow-checks` true, `incremental = false`); `scripts/difftest.sh` `KARAT_CI_PROFILE` (`dev` bawaan, `ciopt`), `--ciopt-build` (nice -n 19, `KARAT_CIOPT_JOBS`, bawaan `CARGO_BUILD_JOBS` lalu 2) menulis stamp `karat.stamp` (rev HEAD saat build mulai, sha256 binary, detik), `ciopt_stale_reason` menolak binary basi (stamp hilang, rev lain, isi binary berubah, sumber dep-info `karat.d` atau manifest Cargo lebih baru/hilang) dengan exit 2 sebelum kunci dan pemulihan; `scripts/ci.sh` `ci_profile_init` (bawaan `ciopt` untuk `full`, `dev` lainnya, KARAT_CI_PROFILE dihapus dari env tahap lain), `stage_difftest` membangun ciopt di latar selama self-check lalu oracle vs Karat dengan `KARAT_CI_PROFILE=ciopt`, baris `difftest:profil ciopt <ok\|GAGAL> tunggu <n>s <build>s` (`ciopt_history`), gagal build = gagal tahap; `prune-target.sh` memangkas `target/ciopt` (hash build, incremental, `cargo clean --profile ciopt` sebelum dev). Uji: `ci-parallel-test.sh` kasus 10 (156 lulus: 10a profil, 10b sebelas kasus basi/segar dengan berkas tiruan, 10c-10e alur stage_difftest dengan difftest.sh tiruan: build serentak dengan self-check, oracle vs Karat sesudah build, gagal build, profil dev); ujung ke ujung dengan dep-info Cargo nyata di worktree: tanpa stamp ditolak, sesudah `--ciopt-build` diterima, sumber `karat-core/src/lib.rs` disentuh ditolak, profil `release` ditolak. Build dingin `-j 2` (dari nol, semua dependency): 636 dtk dinding, 1.243 dtk CPU, RSS rustc maks 1,5 GB, artefak `target/ciopt` 1,4 GB (di `/home`). e2e-karat tetap `target/debug/karat` (latar, mulai bersamaan dengan self-check sebelum build ciopt selesai, tidak di jalur kritis) | `9d3391c` |
| 1b O2b ukur ulang (OE vs Karat pribadi, debug vs ciopt dari tree yang sama) | selesai, angka sementara (resmi di G3): sisi Karat turun 27-43% (jumlah durasi request: `read/perm`+`read/filter*` 94 skenario 19,9 -> 14,5 dtk; `read/meta`/`rest_v2`/`reportview`/`fields`/`client` 62 skenario 14,6 -> 9,5 dtk; `write/validate` 23 skenario 12,3 -> 7,0 dtk), tetapi dinding hampir tidak berubah (47,7 -> 47,5; 43,6 -> 41,4; 47,7 -> 47,7/49,6 dtk) karena sejak O4 sisi serentak dan sisi OE yang lebih lambat. Proyeksi -70..-110 dtk (`ci.md` 7.1, model berurutan sebelum O4) kemungkinan tidak tercapai; rincian `docs/m5/ci.md` 7.3. **Usulan ke G3/ORCH**: run `full` bawaan (`ciopt`) dibanding `KARAT_CI_PROFILE=dev`; bila selisih tidak berarti, ganti bawaan `ci.sh:ci_profile_init` ke `dev` (build ciopt merebut 2 CPU selama self-check) | `759ac1d` |
| Pemeriksaan akhir (HEAD `759ac1d` di worktree, DB pribadi `karat_m5g23`, `CARGO_BUILD_JOBS=2`) | `scripts/ci.sh rust` (`KARAT_CI_DB=karat_m5g23`, smoke 19528): GAGAL hanya di `oracle_methods` (fail-fast `cargo test`), jadi langkah sisanya dijalankan terpisah: `cargo test --workspace --no-fail-fast` 1.931 lulus, 6 gagal, semuanya di luar path G2-fix-c dan sudah merah sebelum tahap ini: `karat-cli` `oracle_methods` (urutan registri `karat_jobs::manifest`, S20), `stub_registry` (penanda STUB S-AUTH-13/S-DOC-08/S-DOC-12 tanpa kolom Lokasi, S16/S17), `karat-db` `schema::ddl::tests::tidak_ada_ddl_di_luar_sql_ddl` (`karat-cli/src/restore.rs`, S21), `karat-doc` `d4_paths` (2 kasus), `karat-meta` `dbutil_db` (`get_singles_dict` System Settings). Lulus: `cargo fmt --check`, clippy `--workspace --all-targets -D warnings` (di dalam `ci.sh rust`), `karat-difftest --check` (659 skenario) dan `gen --check`, `ci-parallel-test.sh` 156/0, `ci-e2e-report-test.sh` 105/0, `karat-env.sh --self-test` 7/0, `target-kind-selftest.ts` 43/0 (dari tree utama; worktree tanpa `node_modules`), `oracle-sandbox.sh --self-test` 79/0, `check-m4-docs.sh --self-test` 50/0 dan mode final LULUS, `cargo deny check` ok, smoke `karat serve` ping `pong` | commit penutupan |
| Pembersihan | OE `down --drop` (slot res-lock dilepas, DB OE dihapus), Karat pribadi dan worker dihentikan, loop detak OE dihentikan; sesudah commit `e187d38`: DROP DATABASE `karat_m5g23` dan `karat_m5g23_pristine`, DROP USER `karat_m5g23`@`%` (tidak ada `@10.0.2.1`), `var/sites-karat_m5g23` dihapus, `flush_karat_redis karat_m5g23` (14 kunci), salinan binary di scratch dihapus, worktree `target/wt-g2fixc` dilepas (`git worktree remove`, symlink `var`/`reference` di-unlink lebih dulu). **Tersisa: `target/wt-g2fixc-target` (14 GB di `/home`, artefak build worktree)**: `rm -rf` ditolak pemeriksa izin mode otomatis; perlu dihapus user/ORCH (`rm -rf target/wt-g2fixc-target`, tidak dipakai tahap lain) | `e187d38`, catatan sisa di commit ini |
| 5c `oracle-sandbox.sh` kelas `v` dan tahap `G<n>-fix[-<x>]` (review-g2 bagian 4.4, K-M5-37) | selesai: `sandbox_check_db` menerima `karat_m5(s\|g\|r\|v)NN_*`, `sandbox_check_stage` menerima `g<n>-fix`, `g<n>-fix-<huruf>`, `vNN` (mis. `SANDBOX_STAGE=g2-fix-c`, `v31`); DB tahap `G<n>-fix-<x>` tetap kelas `g` dua digit (`karat_m5g23_oe`). Self-test 79 lulus, 0 gagal; dengan regex lama 6 kasus baru gagal (`karat_m5v31_oe`, `g2-fix`, `g2-fix-c`, `g5-fix-a`, `v31`, `v01`); kasus prefix: `sandbox_alive_names karat-m5-g2-oe` tidak memungut `karat-m5-g2-fix-c-oe-7` | `4d2b7bc` |
| 5d `karat-env.sh FORCE=1` tidak mengganti `var/assets` bila tag sama (handoff-wave2 bagian 9 butir 4) | selesai: `copy_needed` (FORCE_ASSETS=1, direktori tidak ada, atau penanda beda tag); FORCE=1 kini hanya memulihkan DB dan berkas site; salin paksa lewat `FORCE_ASSETS=1` (OE hidup harus `down` dulu). `scripts/karat-env.sh --self-test` 7 lulus (dipanggil tahap `rust` `ci.sh`); dengan logika lama (`FORCE=1 \|\| tag beda`) 2 kasus gagal ("FORCE=1 dan tag sama", "FORCE_ASSETS=1") | `4d2b7bc` |
| 2 `write/jobs/scheduled_job_type_stop` paritas dan biaya (handoff-wave2 bagian 9 butir 5) | selesai: akar ±158 dtk/run = kunci baris oracle tertahan. Upstream `frappe/api/v1.py:update_doc` menyimpan `cron_format` `0 0 31 2 *` (lolos `scheduled_job_type.py:ScheduledJobType.validate`), lalu `frappe/app.py:application` menyerialisasi respons lewat orjson `default=json_handler` -> `Document.__json__`/`as_dict` -> properti `next_execution` -> `croniter.get_next` `CroniterBadDateError` (orjson menjadikannya `TypeError`); `handle_exception` gagal lagi sehingga pengecualian lolos sebelum `frappe.db.rollback`/`frappe.destroy`: gunicorn 500 HTML dan transaksi worker tetap terbuka memegang kunci baris sampai `dbdiff.rs:kill_idle_trx` pada reset berikut, jadi langkah tulis berikut atas baris itu menunggu `innodb_lock_wait_timeout`. Karat menjawab 500 JSON `exc_type` `CroniterBadDateError` dan me-rollback: **DEV-56** (beda yang terlihat dari luar: body HTML vs JSON; status 500 sama). Skenario: langkah "Cron sah baru" dipindah sebelum langkah tanggal-tak-ada; langkah itu `expect_same: [status, body.exc_type]` + `deviation: DEV-56` (tanpa `db_check` yang terkunci; koreksi ORCH pasca-G3, review G3 E13, K-M5-56: klaim semula "status tetap dibandingkan" tidak tepat, karena `deviation` memaafkan seluruh selisih langkah termasuk status (`scenario.rs:Step::deviation`, `runner.rs` `excused`); commit yang salah tetap tertangkap `db_check` langkah berikutnya); langkah baru "sesudah cron tanpa tanggal berikut tidak ada tulisan yang ter-commit" (`db_check` baca konsisten `tabScheduled Job Type` name/cron_format/modified dan `tabVersion` di kedua sisi). Bukti: self-check OE versi lama LULUS 106,6 dtk (langkah 7/8 500/500 menunggu kunci); versi baru self-check OE LULUS 5,1 dtk (21 PASS), OE vs Karat pribadi LULUS 3,2 dtk (20 PASS, 1 DEV-56: `body.exc_type: oracle=<tidak ada> karat="CroniterBadDateError"`). Penghematan per run CI ±100-158 dtk (angka resmi di G3) | `4a40e0f` |
| 3 runner `DIFFTEST_ORACLE_SOCKETIO` dan `redis_check` (handoff-wave2 bagian 9 butir 2, handoff-s09 bagian 3) | selesai: `http::Target::socketio_addr`/`socketio_target` (klien socket.io sisi OE ke port socket.io OE, pemicu tetap ke HTTP OE), `main.rs:oe_socketio_addr` (hanya `127.0.0.1`/`localhost`, port 19900-19999, hanya `DIFFTEST_ORACLE_KIND=oe`, oracle hidup exit 2); langkah `redis_check` (`scenario.rs:RedisCheck`, `RedisKind` list/zset, `RedisDelta` same/angka, `validate_redis_check`; `runner.rs:RedisSource` Tcp/OracleCompose/Fake, `Options.redis`, pembacaan `LLEN`/`ZCARD` mengapit request, `compare_redis`; `oracle_jobs.rs:redis_int_tcp`/`redis_int_compose`, oracle hidup hanya di dalam jendela). Uji: `runner::tests::redis_check_selisih_per_sisi`, `compare_redis_galat_baca_dilaporkan`, `scenario::tests::redis_check_divalidasi`, `target_oe_eksplisit_dan_oracle_hidup_ditolak` (nilai socketio sah/tidak sah, oracle hidup ditolak); `cargo test -p karat-difftest` 280 + uji integrasi lulus, clippy `-D warnings` bersih, `--check` 659 skenario. Bukti OE: `desk/realtime/timeline_assign_events` tanpa variabel = 3 FAIL `socket oracle: handshake: status 404`, dengan variabel LULUS; `write/jobs/error_log_insert_limited` `redis_check` `delta: 1` LULUS (self-check OE 0,5 dtk; OE vs Karat 0,7 dtk, Karat menulis `karat_m5g23\|insert_queue_for_Error Log`), uji negatif `delta: 0` GAGAL `selisih oracle=1 oracle#2=1, harap 0`. **Pengumuman untuk S19/S20 (dan tahap realtime lain): realtime terhadap OE kini bisa** dengan `DIFFTEST_ORACLE_SOCKETIO=http://127.0.0.1:<socketio=>` dari `oracle-sandbox.sh status` (proses `oracle-sandbox.sh socketio`) | `4a40e0f` |
| 4 G2C-2 `desk/realtime/timeline_assign_events.yaml` (review-g2 G2C-2) | selesai: langkah assign menunggu `docinfo_update` DAN `notification` (ASSIGN dikonsumsi di langkahnya sendiri, tidak bocor ke jendela langkah CLOSE), tanpa `match` (berlaku untuk semua event, `sio.rs:EventFilter::keeps`); langkah CLOSE dan assign diperkuat `db_check` `tabNotification Log` ber-settle 5000; langkah self-assign kini OLEH user_limited (token `ktlimitedkey001`) diamati socket user_limited dengan `forbid: [notification]` (dulu Administrator self-assign diamati socket user_limited, sehingga `forbid` tidak menguji apa pun). Bukti: self-check OE LULUS 14,9 dtk (versi lama juga LULUS 13,0/12,9 dtk, artinya versi lama tidak menangkap beda yang dicari), OE vs Karat pribadi LULUS 8,5 dtk | `4a40e0f` |

## Antarmuka nyata

- `KARAT_CI_PROFILE` (`dev` bawaan; `ciopt` bawaan `scripts/ci.sh full`), `KARAT_CIOPT_JOBS`, `scripts/difftest.sh
  --ciopt-build`; stamp `${CARGO_TARGET_DIR:-target}/ciopt/karat.stamp` tiga baris `rev=<HEAD saat build mulai>`,
  `sha256=<binary>`, `secs=<lama build>`; binary basi = exit 2. Baris `target/ci/history.tsv`: `difftest:profil ciopt
  <ok|GAGAL> tunggu <n>s` (kolom durasi = lama build) atau `difftest:profil dev`.
- `DIFFTEST_ORACLE_SOCKETIO=http://127.0.0.1:<199NN>` (hanya dengan `DIFFTEST_ORACLE_KIND=oe`; port 19900-19999);
  `karat_difftest::http::Target { socketio_addr: Option<String> }`, `Target::socketio_target()`.
- Skema langkah `redis_check: [{ key, kind: list|zset (bawaan list), delta: same|<bilangan bulat> (bawaan same) }]`;
  kunci tanpa awalan DB (runner menambah `<db_name>|`); `runner::RedisSource {Tcp {addr, db}, OracleCompose {project,
  db}, Fake}`, `runner::Options.redis: [Option<RedisSource>; 2]` (dipasang `main.rs`; tanpa sumber = beda "sumber Redis
  sisi ini tidak dikonfigurasi"), `runner::compare_redis`, `oracle_jobs::redis_int_tcp`/`redis_int_compose` (hanya
  `LLEN`/`ZCARD`).
- `scripts/karat-env.sh`: `FORCE_ASSETS=1` (salin ulang `var/assets`/`var/apps`), `--self-test`.
- `scripts/oracle-sandbox.sh`: `SANDBOX_STAGE` `g<n>-fix`, `g<n>-fix-<huruf>`, `vNN`; DB OE kelas `v`.

## Registri

- `docs/deviations.md`: **DEV-56** (dialokasikan `docs/m5/decisions.md` untuk G2-fix-c) dipakai untuk
  `write/jobs/scheduled_job_type_stop` langkah 8. DEV lain dan stub: tidak ada perubahan (tidak ada stub baru atau
  dihapus).

## Jendela G3

Skenario tulis/desk G2-fix-c yang sudah lulus self-check pertama di OE (plan 3.2 langkah 1) dan oracle vs Karat pribadi,
untuk diserahkan ke jendela G3 (oracle hidup, eksklusif):

| Skenario | Isolasi | OE self-check | OE vs Karat | Harapan di oracle hidup |
| --- | --- | --- | --- | --- |
| `write/jobs/scheduled_job_type_stop` | reset | LULUS 5,1 dtk (21 PASS) | LULUS 3,2 dtk (20 PASS, 1 DEV-56) | self-check LULUS; oracle vs Karat LULUS dengan DEV-56 di langkah 8 (`body.exc_type` oracle tidak ada) |
| `write/jobs/error_log_insert_limited` | shared | LULUS 0,5 dtk | LULUS 0,7 dtk | LULUS; `redis_check` membaca `redis-cache` oracle lewat `docker compose exec` (hanya di dalam jendela, token `KARAT_ORACLE_WINDOW`) |
| `desk/realtime/timeline_assign_events` | shared | LULUS 14,9 dtk (dengan `DIFFTEST_ORACLE_SOCKETIO`) | LULUS 8,5 dtk | LULUS (oracle hidup lewat nginx 8020, tanpa variabel socket.io) |

Prosedur (di dalam jendela G3, sesudah pemulihan bawaan run gerbang): `export KARAT_ORACLE_WINDOW="$(oracle_window_token)"`,
lalu `scripts/difftest.sh --self-check --only-exact write/jobs/scheduled_job_type_stop --only-exact
write/jobs/error_log_insert_limited --only-exact desk/realtime/timeline_assign_events`, kemudian oracle vs Karat dengan
daftar yang sama (keduanya juga ikut otomatis di `ci.sh full`). Perkiraan jendela: ±5 menit (satu pemulihan untuk
skenario reset ±1-2 menit, badan skenario ±25 dtk per mode, sisanya tunggu job dan penjaga). Catatan: selisih
`redis_check` stabil karena scheduler site oracle tidak aktif (`enable_scheduler` 0 di snapshot, `save_to_db` tidak
mengosongkan antrean); skenario reset `scheduled_job_type_stop` mengaktifkannya (`activate_scheduler`) dan menurut
urutan path berjalan sesudah `error_log_insert_limited`. Angka O2b resmi: lihat baris 1b.

Pengamatan lain dari run OE ini (bukan milik G2-fix-c, dicatat untuk G3): `read/filter_shape/between_non_ascii` 501
(M5 di atas gerbang, S-QUERY-05, S23); `read/rest_v2/routing` langkah 11/13 beda di OE karena OE tanpa nginx;
`write/validate/review_email_recursion*` `RecursionError` oracle vs 417 Karat di OE (batas rekursi lingkungan OE);
`read/meta/getdoctype_all_2` langkah 63 (KT Owned `__kanban_column_fields` oracle `null` vs Karat `[]`) beda di kedua run
binary debug dan lulus di kedua run ciopt (Karat dinyalakan ulang sebelum tiap pasangan); penyebab belum diperiksa
(kandidat: FormMeta oracle ter-cache lintas user, `frappe/desk/form/meta.py:FormMeta.load_kanban_column_fields`
melewatkan atribut saat PermissionError), perlu dicek pemilik read/meta sebelum menyimpulkan beda profil.

## Lingkungan

- Lanjutan ketiga, penutupan (18 Des 2026 ±16.10 WIB): OE `g2-fix-c` (DB `karat_m5g23_oe`, HTTP 19797, Redis 19897,
  socket.io 19997, worker hidup, smoke OK) dipakai untuk semua bukti butir 2-4 dan ukur O2b, lalu `oracle-sandbox.sh
  down --drop` (slot res-lock dilepas, DB OE dan user-nya dihapus). Karat pribadi 127.0.0.1:19523 (`KARAT_DB_MAX_CONNECTIONS=4`,
  worker) dengan DB `karat_m5g23` dan `var/sites-karat_m5g23`; pristine OE `karat_m5g23_pristine` (`ensure_pristine_db`).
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
