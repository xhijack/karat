# Serah terima M5 tahap G4-fix-h (gelombang 5): harness dan CI

G4-fix-h memperbaiki temuan review G4 dan gladi G4 lajur harness dan CI (M5-D20, K-M5-66 butir 2, 3, 5 sebagaimana
direvisi K-M5-73, K-M5-74, K-M5-77; pembagian lajur K-M5-79; [review-g4.md](review-g4.md) bagian 2-4,
[handoff-wave4.md](handoff-wave4.md) bagian 6 dan 10). Port 19543 (proses kedua 19548; OE 19793/19893/19993), DB
`karat_m5g43` (DB OE `karat_m5g43_oe`, `SANDBOX_STAGE=g4-fix-h`). Path pemilik: baris `G4-fix-h` di
`docs/m5/owners.tsv` (ORCH pasca-G4 `d263012`). Lajur paralel: G4-fix-u (akun dan Desk).

Butir (urut prioritas, prompt tahap):

1. G4-A (K-M5-73; G4E-1, G4E-2): (a) dbdiff skema tingkat skenario membandingkan definisi dan posisi kolom
   `ColumnOnly`/`TableOnly`; (b) isolasi dari dbdiff penuh segmen hanya opt-in eksplisit per skenario yang divalidasi
   loader; (c) uji suite (i)-(v); (d) opt-in hanya untuk skenario W7b yang lulus dbdiff skema skenario yang
   diperkuat, teks DEV-49 dan komentar `rename_fieldname` dikoreksi, jumlah isolasi di log/TSV.
2. G4-B (K-M5-74; G4E-3, G4E-5): pembersih cache oracle `frappe.cache_manager.clear_global_cache()` lewat container
   backend (hanya di jendela) dan verifikasi kesegaran semua worker gunicorn sebelum self-check dan oracle vs Karat;
   penjaga tengah malam bentuk tolak-mulai di `ci.sh full` dan pemeriksaan ulang saat tahap mulai.
3. G4E-4 (K-M5-77): pemanasan P1 tidak menyembunyikan kegagalan sisi Karat.
4. G4E-6 (K-M5-77): putusan memori M5d `scripts/bench_summary.py` bergantung keabsahan siklus (`m5d_non2xx`).
5. G4A-5 bagian `scripts/ci.sh` (`stage_e2e-karat`/`acceptance_history karat` gagal tanpa JSON laporan) dan G4A-6
   (uji `stub_registry` aturan 7b jangkar `SPEC.md:381`).
6. G4E-7: `docs/m5/ci.md` 55 menit untuk M5, isolasi opt-in, penjaga tengah malam; hunk `docs/difftest.md` (termasuk
   asumsi memo O3 sesudah penanda O5, review-g4 4.5 E1).
7. K-M5-66 butir 5: `write/auth/login_lockout` langkah 20 di subset W8 (prioritas rendah).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | `19772fb` |
| 1. G4-A | selesai. (a)-(c) uji unit `schema::tests::delta_satu_sisi_membawa_definisi_dan_posisi` (v), `suite::tests::isolasi_opt_in_hanya_untuk_skenario_yang_menyatakannya` (i)-(iv), `suite::tests::isolasi_opt_in_skema_putaran_dan_gerbang`, `scenario::tests::full_dbdiff_isolate_divalidasi_loader`; `cargo test -p karat-difftest` semua target lulus (lib 292 sebelum uji butir 7). (d) opt-in hanya `write/auth/login_fail_cold_cache` (DEV-54) dan `write/file/remove_attach_non_str` (DEV-46); `write/custom_field/rename_fieldname` diubah supaya tanpa residu (tanpa opt-in), `write/file/optimize_file` (DEV-35) tanpa opt-in dan lulus; teks DEV-49 final. Bukti OE di bagian "Bukti" | `ae50c94` (a)-(c); (d) commit ini |
| 2. G4-B | selesai. Pembersih `oracle/scripts/oracle_cache_clear.sh` (+ `.py`) dipanggil `scripts/difftest.sh` (`oracle_cache_step`) sebelum self-check dan sebelum oracle vs Karat, hanya oracle hidup di jendela; probe OE `oracle/scripts/oracle_cache_probe.py`; penjaga tengah malam `ci-stats.py tengah-malam` + `ci.sh` `midnight_guard` (tolak-mulai `full`, cek ulang saat self-check dan oracle vs Karat mulai, status 75 dan baris `harus diulang`, override dev `KARAT_CI_MIDNIGHT_GUARD=off` = `total tidak-sah`). Uji: `ci-stats.py --self-test` (kasus `tengah-malam`, jam palsu), `scripts/ci-parallel-test.sh` kasus 12 (226 lulus; dengan `ci.sh`/`difftest.sh` HEAD berhenti "ci_now tidak ditemukan"), bukti OE di bagian "Bukti butir 2" | commit ini |
| 3. G4E-4 | selesai: opsi "ronde pemanasan Karat ikut dinilai" (K-M5-77). `parallel.rs` `Plan::warmup_gated` (diisi `Plan::for_target(karat)`, hanya varian bergerbang P1 terhadap Karat), `judge` menambah kegagalan gerbang untuk insert pemanasan bukan 2xx dan setiap ronde serentak yang tidak N/N; baris laporan "pemanasan ... (dinilai, gerbang Karat)". Oracle tetap tidak dinilai (K-M5-55). Uji unit `parallel::tests::karat_warmup_rounds_are_gated`; bukti proksi di bagian "Bukti butir 3" | commit ini |
| 4. G4E-6 | selesai: `bench_summary.py` `m5d_cycle_invalid` + `mem_verdict(point, vmrss_kb, m5d_non2xx)`; `summary` meneruskan `m5d_non2xx` dari env.txt. M5d hanya "ya" bila `m5d_non2xx` = 0; tidak ada/bukan angka = "TIDAK (siklus M5d tidak terbukti ...)", > 0 = "TIDAK (siklus M5d tidak sah: N respons bukan 2xx)"; titik lain tidak berubah. `bench.sh` tidak berubah (sudah menulis `m5d_non2xx` ke env.txt sebelum `summary`). Uji `bench_summary.py selftest` (dengan `mem_verdict` lama gagal di assert 801). Bukti data gladi `s25m5d-20261219T094739Z` disalin: asli (`m5d_non2xx: 0`) "ya" lama dan baru; diubah 801: lama "ya", baru "TIDAK (siklus M5d tidak sah: 801 respons bukan 2xx)" | commit ini |
| 5. G4A-5 (`ci.sh`), G4A-6 | G4A-5 selesai: `stage_e2e-karat` di gerbang >= M5 gagal (status 1, kode bukan nol e2e-karat.sh tidak ditimpa) dengan baris `e2e-karat:laporan tidak ada atau kosong` bila JSON Playwright tidak ada atau kosong, `acceptance_history karat <json> bergerbang` mencatat `acceptance:karat GAGAL ...` dan status 1 (pemanggil berbasis log dengan REPORT kosong tidak terkena); uji `ci-parallel-test.sh` 12l-12o (dengan `ci.sh` HEAD 12l GAGAL "dapat [0] harap [1]"), `ci-e2e-report-test.sh` 105 lulus. G4A-6 selesai: `MILESTONE_BUTIR` `(381, 381, M5)` + `(382, 387, M6)` (judul SDK dan CLI menurut milestone terkecil butir yang masih dikerjakan, seperti JOBS `:363`); uji `milestone_butir_sesuai_spec` (`:381` M5, `:383` FR-SDK-1 M6), `aturan_7b_registri_uji` 3 kasus baru (`:381`, `:381-387` gagal sejak M5; `:383` sejak M6) dan baris negatif S-ZZZ-99. `KARAT_STUB_GATE=M5 cargo test -p karat-cli --test stub_registry` 15/15 lulus; dengan tabel lama 2 gagal. `check-m5-docs.sh` (milik S26, tidak diubah) mengurai tabel yang sama: salinan `git archive` HEAD + baris S-ZZZ-99 "M6 (`SPEC.md:381`)": tabel lama "0 aturan 7b", baru "1 baris aturan 7b (S-ZZZ-99)"; `--self-test` 61 lulus | G4A-5 `e95bb45`; G4A-6 commit ini |
| 6. G4E-7, `docs/difftest.md` | selesai: `docs/m5/ci.md` W1 (:371), :441, :735, :807 memakai 55 menit untuk M5 (K-M5-60; angka 45 menit lama disebut sebagai riwayat), bagian baru 7.12 (isolasi opt-in, pembersih cache, penjaga tengah malam, pemanasan P1, G4A-5). `docs/difftest.md`: probe `<CLIENT_IP>` (butir 7), "Isolasi opt-in dari dbdiff penuh", baris definisi/posisi kolom satu sisi di `dbdiff (skema)`, pemanasan P1 Karat dinilai, asumsi memo O3 sesudah penanda O5 (review-g4 4.5 E1, dengan syarat untuk port M6 yang menambah enqueue after-response), bagian baru "Cache worker oracle dan penjaga tengah malam". `check-m5-docs.sh` LULUS (7 peringatan bawaan mode kerangka, tidak berubah) | commit ini |
| 7. `login_lockout` langkah 20 | selesai: penyebab masker `<CLIENT_IP>` bergantung urutan skenario; probe login Administrator sebelum reset untuk skenario Guest ber-reset yang membandingkan isi DB (`runner.rs:probe_client_ips`), uji unit `runner::tests::probe_client_ip_hanya_guest_reset_tanpa_ip`, bukti OE gagal-sebelum/lulus-sesudah | commit ini |

## Bukti butir 1 dan 7 (20 Des 2026, OE `g4-fix-h`, Karat pribadi 19543/`karat_m5g43`)

Biner salinan `target/run-g4-fix-h` dibangun dari worktree `target/wt-g4-fix-h` (HEAD `19772fb` + berkas
`crates/karat-difftest/src` tahap ini; Karat tanpa WIP tahap lain). Skrip run di scratch tahap (`ovk.sh`: pulihkan DB
Karat, `karat serve` + `karat worker` dengan `KARAT_LOG_BARRIER=1`, `KARAT_JOBS_BACKEND=redis`, pool 4, lalu
`karat-difftest` dengan env OE seperti `scripts/difftest.sh` mode OE). Setiap run dbdiff penuh memakai OE segar
(`down --drop` + `serve`), karena DB OE tidak dipulihkan di awal run.

- **(a) pada kasus nyata**: `rename_fieldname` versi HEAD (langkah DEV-49 atas kolom Int `custom_e2e_ikut`) dengan biner
  baru GAGAL di langkah `dbdiff (skema)`: "kolom `tabKT Customize`.`custom_e2e_ikut` hanya di B, posisi 23 sesudah
  `custom_e2e_baru`: int(11) NULL default=NULL" (oracle) vs "... int(11) NOT NULL default=0" (Karat). Versi baru lulus
  (18 langkah, `dbdiff (isi DB)` dan `dbdiff (skema)` PASS).
- **Subset W8 (acuan gladi G4) `--milestone M5 --full-dbdiff`**, 8 skenario: **8/8 lulus**, 82 PASS, 0 FAIL, 5 DEV; titik
  segmen 5/5 LULUS; isolasi opt-in 2 kali, 2 LULUS (`login_fail_cold_cache`, `remove_attach_non_str`); dbdiff penuh
  akhir LULUS. `desk/boot_user_limited` lulus sesudah `socketio_port` site Karat pribadi disamakan dengan OE (lihat
  Lingkungan).
- **Kontrol negatif tanpa opt-in** (kedua YAML versi HEAD, subset dan OE segar yang sama): 7 titik segmen, **5 LULUS, 2
  GAGAL**: sesudah `login_fail_cold_cache` (`tabActivity Log` owner/modified_by "Administrator" oracle vs "Guest"
  Karat, DEV-54) dan sesudah `remove_attach_non_str` (`tabFile`, `tabComment`, `tabDeleted Document`, `tabUser`, DEV-46).
  Jadi kedua opt-in perlu, dan residu yang sama dengan W7b muncul juga di OE.
- **Run luas** `--only write/auth/ write/custom_field/ write/customize/ write/file/ write/user/ --milestone M5
  --full-dbdiff`: 54 skenario, 52 bergerbang lulus, 2 di atas gerbang gagal seperti biasa (M6 `*_outgoing` 501 Email
  Account); 558 PASS, 5 DEV; titik segmen **33/33 LULUS**; isolasi 2/2 LULUS; dbdiff penuh akhir LULUS;
  `write/file/optimize_file` (DEV-35) lulus tanpa opt-in.
- **Self-check OE** `--self-check --repeat 2 --milestone M5 --only write/harness/` + keempat skenario butir 1/7: **30/30**,
  188 PASS, 0 FAIL (2 menit 11 dtk).
- **Butir 7**: penyebab gagal W8 adalah masker `<CLIENT_IP>` yang hanya dipelajari dari login setup skenario ber-user yang
  punya dbdiff/`db_check` (`runner.rs:learn_client_ip`); di subset W8 tidak ada skenario seperti itu sebelum
  `login_lockout` (`desk/boot_user_limited` login tetapi tanpa dbdiff), jadi `tabActivity Log.ip_address` oracle hidup
  (gateway docker `10.0.2.1`) vs Karat (`127.0.0.1`) tidak dimasker. OE ber-network host melihat `127.0.0.1` juga, jadi
  bukti memakai Karat terikat `[::1]:19543`: biner lama GAGAL langkah 20 (`ip_address` oracle "127.0.0.1" vs karat
  "::1", 14 baris), biner baru mencetak `probe <CLIENT_IP> ...: oracle=127.0.0.1, karat=::1` dan lulus 20/20. Skenario
  tidak diubah; probe hanya untuk skenario Guest `isolation: reset` yang membandingkan isi DB bila IP sisi belum
  dipelajari, login-nya dipulihkan reset skenario.
- **Biaya ci full**: isolasi opt-in 2 kali total 1,7 dtk (run luas dan W8), ditambah 2 titik segmen baru (±0,5 dtk per
  titik, W7b 54,7 dtk/105 titik): **±3 dtk** per oracle vs Karat. Probe `<CLIENT_IP>` tidak berjalan di suite penuh bila
  IP sudah dipelajari skenario sebelumnya (satu login Administrator ±0,3 dtk bila berjalan).

## Bukti butir 2 (20 Des 2026, OE `g4-fix-h`)

- **Mekanisme** (dibaca dari `reference/frappe`): `frappe/cache_manager.py:clear_global_cache` ->
  `clear_doctype_cache()` -> `frappe/utils/redis_wrapper.py:ClientCache.erase_persistent_caches(doctype=None)` menerbitkan
  `clear_persistent_cache`; thread invalidator ClientCache tiap worker (`run_invalidator_thread`, langganan
  `__redis__:invalidate` dan `clear_persistent_cache`) menjalankan `_handle_persistent_cache_invalidation` ->
  `_SITE_CACHE.clear()` (`@site_cache`, mis. `frappe/utils/telemetry/__init__.py:site_age` ttl 12 jam).
  `frappe.clear_cache()` dan `bench clear-cache` TIDAK menyiarkannya ke worker lain. Pembersih hanya membaca/menghapus
  cache Redis, `frappe.db.rollback()` sebelum `frappe.destroy()` (tanpa commit).
- **Verifikasi worker** di oracle hidup (probe HTTP menulis DB lewat login, jadi hanya OE): pembersih memetakan socket
  setiap worker gunicorn (`/proc/<pid>/fd` + `/proc/net/tcp{,6}` ESTABLISHED) ke klien Redis `CLIENT LIST TYPE pubsub`;
  worker tanpa pelanggan (thread invalidator mati) = GAGAL (exit 1), worker tanpa koneksi Redis sama sekali = `tanpa-cache`
  (belum punya cache untuk dibasikan). Dicek sebelum siaran dan sesudah jeda (bawaan 3 dtk, `ORACLE_CACHE_CLEAR_DELAY`).
- **Bukti kesegaran OE** (`oracle_cache_probe.py`, 2 worker pid 13/14; setiap request `HDEL <db>|bootinfo
  Administrator` lalu `GET /desk`, worker diidentifikasi dari selisih tick `/proc`): awal `telemetry_site_age` 16 di
  kedua worker; sesudah `UPDATE tabUser Administrator creation` -1 hari tanpa pembersih tetap 16 di kedua worker (basi;
  pid 13 terlihat 4x, pid 14 16x); pembersih (3,87 dtk dinding, `clear_global_cache` 0,26 dtk) lalu 17 di kedua worker
  (segar). Dengan `--delay 0` dan probe langsung: 18 di kedua worker (siaran diproses < 1 dtk). Checksum semua tabel DB
  OE sebelum/sesudah pembersih SAMA. `--check-only --target live` di luar jendela: `TIDAK-DIJALANKAN`, exit 2.
- **Penjaga tengah malam**, `target/ci/history.tsv` nyata (p95 2 run full M5, margin 300 dtk): mulai 23.00 WIB `ok`
  (self-check 23:00:28-23:35:54, oracle vs Karat 23:23:49-23:49:29); mulai 23.25 WIB `harus diulang` (exit 3, kedua
  bagian melewati 00.00). Cek ulang saat bagian mulai: self-check 23.00 -> sampai 23:29:32, oracle vs Karat 23.00 ->
  23:20:40. Waktu hitung 0,04 dtk.
- **Biaya ci full**: pembersih 2 kali (sebelum self-check, sebelum oracle vs Karat) ±4 dtk masing-masing (jeda 3 dtk +
  `docker compose exec` + `frappe.connect`), penjaga 3 kali ±0,05 dtk: **±8 dtk** per `ci.sh full`.

## Bukti butir 3 (20 Des 2026, Karat pribadi 19543 di belakang proksi 19548)

Proksi uji (scratch tahap, Python) meneruskan ke Karat `karat_m5g43` (dipulihkan dari pristine) tetapi menjawab 500
`QueryDeadlockError` untuk POST `/api/resource/KT%20Series` ke-2..17 (seluruh ronde pemanasan 1), seperti bukti review
G4. `karat-difftest parallel --target karat --variant p1 --n 50 --karat-url http://127.0.0.1:19548`:

- Biner sebelum perbaikan: "pemanasan serentak (tidak dihitung): ronde 1 0/16, ronde 2 16/16 2xx", "2xx 50/50",
  "=> LULUS", **exit 0** (proksi menjawab 500 sebanyak 16).
- Biner baru: "pemanasan serentak (dinilai, gerbang Karat): ronde 1 0/16, ronde 2 16/16 2xx", "PELANGGARAN: pemanasan
  serentak ronde 1 hanya 0/16 2xx (gerbang pemanasan Karat: semua)", "=> GAGAL (gerbang varian)", **exit 1**.
- Biner baru tanpa gangguan proksi: ronde 1 16/16, ronde 2 16/16, 50/50, "=> LULUS", exit 0.
- Biaya: tidak ada request tambahan (pemanasan sudah dikirim ke Karat sebelumnya), hanya penilaian.

## Antarmuka nyata

- Butir 1 (a): `crates/karat-difftest/src/schema.rs` `SchemaDelta::TableOnly { table, side, fingerprint, lines }` dan
  `SchemaDelta::ColumnOnly { table, column, side, detail }` (detail = `posisi <n> sesudah `<kolom>`: <definisi>`), plus
  `schema::delta_lines(&[SchemaDelta]) -> Vec<String>` (baris Display, dan untuk `TableOnly` setiap baris skema
  tabelnya). Dipakai dbdiff skema skenario (`runner.rs:SchemaDumpDiff::delta`, dibandingkan `schema_report` sebagai
  himpunan baris), dbdiff penuh (`dbdiff.rs`), dan `karat-difftest db schema --against`. `ColumnOrder` kini juga
  dilaporkan untuk urutan relatif kolom bersama bila himpunan kolom beda.
- Butir 1 (b): field YAML skenario `full_dbdiff: { isolate: DEV-NN, reason: <teks> }` (`scenario.rs:FullDbdiffSpec`,
  `deny_unknown_fields`). Loader (`validate_full_dbdiff`) menolak: DEV tidak ada di `docs/deviations.md` (atau berkas
  tak terbaca), `reason` kosong, skenario bukan `isolation: reset`, dan DEV yang tidak dinyatakan langkah
  (`deviation:`) atau `db_diff.deviation` skenario itu. `suite::drive` (hanya `--full-dbdiff`, skenario sampai gerbang):
  titik dbdiff penuh tepat sebelum skenario opt-in (putaran akhir), lalu sesudahnya `Exec::isolate` (`main.rs:LiveExec`:
  tunggu job oracle, dbdiff skema penuh oracle vs Karat, lalu `runner.rs:Runner::isolate_reset` memulihkan kedua DB)
  di setiap putaran; segmen berikutnya mulai sesudah skenario itu. Ringkasan `isolasi dbdiff penuh opt-in (K-M5-73
  b): N kali, X LULUS, Y GAGAL: ...`; kunci TSV `full_dbdiff_isolations`, `full_dbdiff_isolation_failures`,
  `full_dbdiff_isolation_seconds`; baris W7 menyebut `isolasi opt-in <n> kali <s> dtk`. Isolasi yang skemanya beda
  menggagalkan run.
- Butir 2: `oracle/scripts/oracle_cache_clear.sh [--target live|oe] [--delay DTK] [--check-only]` (live:
  `require_oracle_window`, exit 2 di luar jendela; oe: `scripts/oracle-sandbox.sh exec`), keluaran baris
  `oracle-cache: ...`, exit 0 lulus, 1 worker tanpa pelanggan atau galat, 2 tidak dijalankan. `scripts/difftest.sh`
  `oracle_cache_step` (env `DIFFTEST_ORACLE_CACHE_CLEAR=0` melewati dengan catatan, hanya untuk pengembangan) dengan
  baris waktu W7 `difftest:oracle-cache`. `scripts/report/ci-stats.py tengah-malam --bagian full|self-check|oracle-vs-karat
  --now EPOCH [--history F] [--margin 300] [--milestone M5]` -> `tengah-malam\t<ok|harus diulang>\t<rincian>`, exit 0/3
  (2 bagian salah); offset dari baris `difftest:offset <bagian> mulai <n> selesai <n>` (baru, ditulis `stage_difftest`),
  atau diturunkan dari durasi tahap run lama. `scripts/ci.sh`: `ci_now`, `midnight_guard BAGIAN` (baris
  `penjaga:tengah-malam ok|harus diulang|override ...`, penanda `$logdir/harus-diulang` atau
  `$logdir/override-tengah-malam`), tolak-mulai `full` sebelum jendela (baris `total harus diulang`, exit 75), tahap
  `difftest`/`difftest-self` status 75 dan baris `difftest:<bagian> harus diulang (penjaga tengah malam)`,
  `report_stage` status 75 + penanda = baris tahap `harus diulang`; baris akhir `total harus diulang` (exit 75) hanya
  bila tidak ada GAGAL lain, override = `total tidak-sah`.

- Butir 3: `parallel::Plan` field baru `warmup_gated: bool` dan `Plan::for_target(self, karat: bool) -> Plan`
  (`main.rs:run_parallel` memanggilnya untuk setiap varian); `Verdict::gate` memuat baris `insert pemanasan <status>
  <exc> (gerbang pemanasan Karat: 2xx)` dan `pemanasan serentak ronde <r> hanya <ok>/<n> 2xx (gerbang pemanasan Karat:
  semua)`. `scripts/difftest.sh` tidak berubah (exit `parallel` sudah menentukan hasil).

## Registri

- `docs/stubs.md`: tidak ada baris yang berubah (`!docs/stubs.md` milik S26). Perubahan `MILESTONE_BUTIR` (G4A-6) hanya
  mengubah putusan aturan 7b untuk rujukan `SPEC.md:381`; tidak ada baris registri atau ADR 0003 yang memakainya
  (`grep -n 'SPEC.md:381' docs/stubs.md docs/adr/0003-*.md` kosong), jadi angka gerbang M5 tetap (`check-m5-docs`:
  "0 bertoken <= M5 dan 0 aturan 7b").
- `docs/deviations.md`: hanya teks final DEV-49 (`73c02b5`). Tidak ada DEV baru. Opt-in isolasi memakai DEV-54 dan
  DEV-46 yang sudah ada.

## Upstream map

Untuk S26 (`docs/upstream-map.md` milik S26): fungsi upstream yang dirujuk lajur ini.

- `frappe/cache_manager.py:clear_global_cache`, `clear_doctype_cache`; `frappe/utils/redis_wrapper.py`
  `ClientCache.erase_persistent_caches`, `run_invalidator_thread`, `_handle_persistent_cache_invalidation`;
  `frappe/utils/telemetry/__init__.py:site_age` -> `oracle/scripts/oracle_cache_clear.py`,
  `oracle/scripts/oracle_cache_probe.py` (harness, bukan port).
- `frappe/database/mariadb/database.py:rename_column` -> `crates/karat-difftest/src/schema.rs` (`delta_lines`, baris
  definisi kolom satu sisi; bukti DEV-49).
- `frappe/sessions.py:update_user_metadata` (`last_ip`) -> `crates/karat-difftest/src/runner.rs:probe_client_ips`.
- `frappe/model/naming.py:getseries` (P1, 500 1020 di worker dingin) -> `crates/karat-difftest/src/parallel.rs`
  (`Plan::for_target`, `judge`).

## Skenario untuk jendela gladi ulang G4

- Diubah: `write/custom_field/rename_fieldname` (langkah DEV-49 pindah ke Custom Field Data sekali pakai
  `custom_e2e_dev`, tanpa opt-in).
- Opt-in isolasi dbdiff penuh (field baru `full_dbdiff`): `write/auth/login_fail_cold_cache` (DEV-54),
  `write/file/remove_attach_non_str` (DEV-46). Periksa baris `isolasi dbdiff penuh opt-in (K-M5-73 b): 2 kali, 2 LULUS`
  dan kunci `full_dbdiff_isolations` ringkasan.
- Perilaku harness baru tanpa perubahan YAML: `write/auth/login_lockout` (probe `<CLIENT_IP>` di subset W8).
- Yang diperiksa agen gladi di log `ci.sh full` (baru, belum pernah berjalan terhadap oracle hidup karena butuh jendela):
  `penjaga:tengah-malam ok full: ...` sebelum jendela, `ok self-check: ...` dan `ok oracle-vs-karat: ...` saat bagian
  mulai; baris `difftest:offset self-check|oracle-vs-karat mulai <n> selesai <n>`; di `difftest.log` dua blok
  `oracle-cache: worker gunicorn sebelum siaran: pid … pelanggan, …` + `oracle-cache: LULUS …` (sebelum self-check dan
  sebelum oracle vs Karat; jumlah pid = worker gunicorn oracle hidup), baris W7 `difftest:oracle-cache`; P1 Karat
  `pemanasan serentak (dinilai, gerbang Karat): ronde 1 16/16, ronde 2 16/16 2xx`; `difftest:rincian` memuat
  `isolasi=2x/…/0gagal`. `boot.telemetry_site_age` `desk/boot_*` diharapkan sama oracle vs Karat tanpa aturan
  operasional (c).

## Isu terbuka

- Pembersih cache baru dibuktikan di OE (image dan topologi gunicorn sama; Redis OE di container sendiri ber-network
  host, oracle hidup di jaringan bridge). Target `live` belum pernah dijalankan karena hanya boleh di jendela; jalankan
  pertama di gladi ulang G4. Gagalnya tertutup: worker tanpa pelanggan, galat `frappe.connect`, atau `compose exec`
  gagal = `scripts/difftest.sh` exit 2 dan tahap `difftest` GAGAL, bukan dilewati.
- `DIFFTEST_ORACLE_CACHE_CLEAR=0` (pengembangan) hanya dicatat di log tahap, tidak di `history.tsv`; `ci.sh` tidak
  pernah mengisinya. Bila S26 ingin pemeriksa mesin menolaknya, baris history perlu ditambah (lajur CI).
- Permintaan ke S26 (pemilik `scripts/check-m5-docs.sh`): run gerbang yang sah wajib `total ok`; baris `total
  harus diulang` dan `total tidak-sah` (override `KARAT_CI_MIDNIGHT_GUARD=off`) sudah tertolak karena bukan `ok`, tetapi
  pemeriksa sebaiknya juga menolak run yang memuat `penjaga:tengah-malam override` secara eksplisit.

## Pemeriksaan penutup (20 Des 2026, HEAD kode `f2bc06c`)

Di worktree `target/wt-g4-fix-h` (HEAD `f2bc06c`, target `target/wt-g4-fix-h-target`; tree utama memuat WIP G4-fix-u):

- `scripts/heavy.sh make check`: lulus (fmt, clippy `-D warnings`, `cargo test --workspace` 2.038 lulus, 0 gagal, 4
  ignored; `karat-difftest` lib 294, bin 7, uji integrasi lulus).
- `CI_ALLOW_DIRTY=1 KARAT_MILESTONE=M5 KARAT_CI_DB=karat_m5g43 KARAT_CI_SITES_DIR=var/sites-karat_m5g43
  KARAT_CI_SMOKE_PORT=19548 scripts/heavy.sh scripts/ci.sh rust`: **LULUS** (682 dtk, `20261219T211613Z`, history
  worktree): `KARAT_STUB_GATE=M5` `stub_registry` 15/15, `cargo test` 2.038 lulus 0 gagal, `ci-parallel-test.sh` 226
  lulus, `ci-e2e-report-test.sh` 105 lulus, `check-m4-docs` final LULUS, `check-m5-docs --self-test` 61 lulus dan mode
  kerangka LULUS ("0 bertoken <= M5 dan 0 aturan 7b").
- `cargo deny check`: advisories ok, bans ok, licenses ok, sources ok.
- `python3 -I scripts/report/ci-stats.py --self-test`: 0 gagal; `python3 -I scripts/bench_summary.py selftest`: ok.
- Self-check harness OE `--self-check --repeat 2 --milestone M5 --only write/harness/` + `rename_fieldname`,
  `login_fail_cold_cache`, `remove_attach_non_str`, `login_lockout` dengan biner akhir: **30/30**, 188 PASS, 0 FAIL
  (110 dtk).
- Subset W8 OE vs Karat HEAD `--milestone M5 --full-dbdiff` di OE segar: **8/8**, 82 PASS, 0 FAIL, 5 DEV; segmen 5/5
  LULUS; isolasi opt-in 2/2 LULUS (2,8 dtk); dbdiff penuh akhir LULUS.
- Self-check penuh Karat vs Karat (`--self-check --self-check-target karat --milestone M5`, `DIFFTEST_RESET=karat`):
  **680/680 lulus**, 6.880 PASS, 0 FAIL, 0 DEV (1.297 dtk; reset 220 kali, penghalang log O5 680 kali 0 gagal).

Perkiraan tambahan waktu `ci.sh full` dari lajur ini: isolasi opt-in ±3 dtk, pembersih cache 2 x ±4 dtk, penjaga
tengah malam 3 x ±0,05 dtk, probe `<CLIENT_IP>` 0 dtk di suite penuh, pemanasan P1 Karat 0 dtk (hanya penilaian):
**±11 dtk** per run (anggaran 55 menit K-M5-60; gladi W7b 2.693 dtk).

## Lingkungan

- Build di worktree `target/wt-g4-fix-h` (target `target/wt-g4-fix-h-target`), biner salinan `target/run-g4-fix-h`;
  tree utama memuat WIP G4-fix-u (`crates/karat-desk`, `crates/karat-auth`), jadi Karat untuk bukti tidak dibangun dari
  tree utama.
- OE `g4-fix-h` (19793/19893/19993, DB `karat_m5g43_oe`, pristine `karat_m5g43_pristine`). OE menulis
  `socketio_port` = `SANDBOX_SOCKETIO_PORT` ke `common_site_config.json` (catatan handoff-g2fix dan handoff-s03b), jadi
  `common_site_config.json` site Karat pribadi `var/sites-karat_m5g43` disamakan ke 19993 untuk `desk/boot_*`
  (lingkungan tahap saja, bukan berkas repo).
- `ensure_pristine_db` memakai `KARAT_DIFFTEST_BIN` (biner salinan) karena `cargo` tidak ada di PATH shell
  `harness.sh` (tanpa itu manifest pristine tidak dicek).
- `ci.sh rust` di worktree memakai symlink `target` (ke `target/wt-g4-fix-h-target`), `var/assets`, `var/apps`, dan
  `e2e/node_modules` (ke tree utama). `karat-env.sh` mengganti symlink `var/assets` worktree dengan salinan (penanda tag
  worktree tidak ada); `var/assets` tree utama tidak tersentuh (135 MB, mtime tetap).

Pembersihan selesai (20 Des 2026): Karat serve/worker, proksi uji, dan Karat bukti sudah berhenti; OE `g4-fix-h`
`oracle-sandbox.sh down --drop` (DB `karat_m5g43_oe` dan user-nya dihapus, slot OE dilepas, `res-lock status` oe 1/2 dan
2/2 bebas); DROP DATABASE `karat_m5g43`, `karat_m5g43_pristine`, DROP USER `karat_m5g43`; `flush_karat_redis
karat_m5g43` (13 kunci); `var/sites-karat_m5g43`, `target/run-g4-fix-h`, worktree `target/wt-g4-fix-h` (symlink
di-unlink dulu, `git worktree remove`), dan `target/wt-g4-fix-h-target` (14 GB) dihapus. Sisa hanya scratch tahap di
luar repo.

## Gelombang 5b (perbaikan sesudah gladi ulang G4 dan verifikasi K-M5-83)

G4-fix-h gelombang 5b (20 Desember 2026, mulai ±11.10 WIB) mengerjakan butir yang dirute ke lajur harness/CI sesudah
gladi ulang G4 (handoff-wave4 bagian 13) dan verifikasi adversarial K-M5-83 ([review-g4.md](review-g4.md) bagian 6):
K-M5-82 b (E2, G4-C), K-M5-82 c (E3, batas waktu tahap latar `ci.sh` dan baris tidak sah
`DIFFTEST_ORACLE_CACHE_CLEAR=0`), dan K-M5-88 (VW-6, keabsahan siklus M5d). Port 19543 (proses kedua 19548; OE
`SANDBOX_STAGE=g4-fix-h`, `SANDBOX_DB=karat_m5g43_oe`, 19793/19893/19993), DB `karat_m5g43`. Path pemilik: baris
`G4-fix-h` di `docs/m5/owners.tsv` (ORCH pasca-gladi `e9e125d`, ORCH catat verifikasi `c3bc11f`). Lajur paralel
gelombang 5b: G4-fix-u (K-M5-84) dan G4-fix-j (K-M5-82 d, K-M5-85..K-M5-87), paling banyak satu agen lain serentak.

### Progres gelombang 5b

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka bagian gelombang 5b | selesai | `591af65` |
| 1. E2 K-M5-82 b: `write/user/self_settings` langkah 6 `db_check` ber-`settle` atas Contact `user_limited` | selesai: satu `db_check` `{ table: tabContact, where: "user = 'user_limited@example.com'", settle: 5000 }` di langkah 6 dan komentar alasan; asersi lain tidak berubah. Self-check berpemulihan OE 3/3; OE vs Karat 45/45 (bagian "Bukti butir 1 gelombang 5b"); versi HEAD tanpa settle gagal 5/30 di langkah 8 (tanda G4-C) | `0a589a1` |
| 2. E3 K-M5-82 c: batas waktu keras tahap latar `ci.sh`, baris tidak sah `DIFFTEST_ORACLE_CACHE_CLEAR=0` | selesai: `ci-stats.py batas-waktu` (p95 `latar:<tahap>` ok gerbang ini x2, lantai 600 dtk; < 3 sampel: tetap 1.200 dtk), `ci.sh` `bg_limit`, `stage_watchdog` (process group sendiri; TERM, `CI_KILL_GRACE`, KILL), `report_stage` `GAGAL batas-waktu`, baris `latar:<tahap> GAGAL batas-waktu <batas>s (<sumber>)`; `oracle_cache_override` (baris `pembersih:oracle-cache override ...`, total `tidak-sah`); `ci-parallel-test.sh` kasus 13 (34 cek, 21 gagal terhadap `ci.sh` HEAD), `docs/m5/ci.md` 7.13. Bukti di bagian "Bukti butir 2 gelombang 5b" | `fd488b8` |
| 3. VW-6 K-M5-88: `m5d_cycles` di `env.txt`, putusan M5d tidak sah bila siklus tidak ada atau < 50 | selesai: `bench.sh` menulis `idle_s`, `settle_s`, `m5d_cycles`, `port_b` di baris `env.txt` tersendiri, menolak `BENCH_M5D_CYCLES` 0 (exit 2; dulu diterima dan tetap menjalankan 1 siklus) dan memperingatkan < 50 bila `--mem M5d`; `bench_summary.py` `parse_env` (juga memecah baris gabungan lama), `m5d_cycle_invalid(m5d_non2xx, m5d_cycles)`, `mem_verdict(..., m5d_cycles)`, `M5D_MIN_CYCLES` 50; selftest baru (TSV dan Markdown). Bukti di bagian "Bukti butir 3 gelombang 5b" | `9aaadb1` |
| 4. Pemeriksaan penutup dan pembersihan | selesai: `make check` dan `ci.sh rust` gerbang M5 lulus untuk HEAD `bf0ea83`, `cargo deny` ok; OE, DB, Redis, berkas site, dan biner salinan dibersihkan (bagian "Pemeriksaan penutup gelombang 5b" dan "Lingkungan gelombang 5b") | commit ini |

### Bukti butir 1 gelombang 5b (20 Des 2026, OE `g4-fix-h`, Karat pribadi 19543/`karat_m5g43`)

Biner salinan `target/run-g4-fix-h`: `karat` = `target/ciopt/karat` (stamp rev `7b7fdac`, sha256 cocok stamp; crate
Karat tidak berubah antara `7b7fdac` dan HEAD `591af65`) dan `karat-difftest` = `target/debug/karat-difftest` (R3,
`7b7fdac`). Skrip `ovk.sh` sama dengan bagian "Bukti butir 1 dan 7" (pulihkan DB Karat, `karat serve` +
`karat worker` dengan `KARAT_LOG_BARRIER=1`, `KARAT_JOBS_BACKEND=redis`, pool 4; OE dengan worker dan socket.io).
Versi HEAD skenario dijalankan dari salinan pohon `scenarios/` di scratch dengan berkas `self_settings.yaml` dari HEAD.

| Run | Versi skenario | Hasil |
| --- | --- | --- |
| Self-check berpemulihan OE `--repeat 3` (reset 6 kali) | baru | 3/3 lulus, 39 PASS |
| OE vs Karat `--milestone M5 --repeat 5` | baru | 5/5 lulus, 65 PASS; tunggu antrean 15 kali 10,1 dtk |
| OE vs Karat `--repeat 10` | HEAD (tanpa settle) | **7/10**: 3 GAGAL langkah 8 `get_session_default_values sesudah`, oracle `"default": "kt-simple-seed-2"` vs Karat `"kt-simple-seed-1"` (tanda G4-C R3/W7b) |
| OE vs Karat `--repeat 20` | baru | 20/20 lulus, 260 PASS; tunggu antrean 60 kali 42,6 dtk |
| OE vs Karat `--repeat 20` | HEAD (tanpa settle) | **18/20**: 2 GAGAL langkah 8 (tanda sama) |
| OE vs Karat `--repeat 10`, worker OE `docker update --cpus 0.3` (job diperlambat) | HEAD | **6/10**: 4 GAGAL langkah 13 `dbdiff (isi DB)`: "antrean job oracle belum idle saat batas waktu habis (1 job)" (job menumpuk sampai akhir skenario) |
| sama, worker `--cpus 0.3` | baru | 10/10 lulus (tunggu antrean 30 kali 54,1 dtk; job ditunggu di langkah 6) |
| OE vs Karat `--repeat 10`, worker `--cpus 0.6` | HEAD / baru | 10/10 / 10/10 (job lambat jatuh sesudah langkah 8, ras tidak kena) |

Jadi tanpa settle ras G4-C muncul alami 5 dari 30 run OE vs Karat (16,7 %), sedangkan dengan settle 45 dari 45 lulus
(termasuk 20 run dengan job diperlambat). Memperlambat worker tidak memperlebar jendela ras langkah 7-8 (jendelanya
`_clear_cache` sampai commit request langkah 7), tetapi memperlihatkan bentuk kegagalan kedua versi HEAD (job yang
belum selesai saat dbdiff akhir) yang juga ditutup settle. Pembatas CPU worker OE dikembalikan (`--cpus 8`) sesudah
uji. Biaya ci full: tunggu antrean di langkah 6 menggeser tunggu yang tadinya jatuh di dbdiff akhir skenario; rata-rata
skenario 3,9 dtk (baru) vs 3,4-3,5 dtk (HEAD) di OE vs Karat, jadi **±0,5 dtk** per eksekusi, ±1 dtk per `ci.sh full`
(self-check dan oracle vs Karat).

### Bukti butir 2 gelombang 5b (E3, K-M5-82 c)

Perubahan (rinci di [ci.md](ci.md) 7.13 dan komentar kepala `scripts/ci.sh`):

- `scripts/report/ci-stats.py batas-waktu --tahap <tahap> [--milestone Mx] [--history F]` mencetak
  `batas-waktu<TAB><detik><TAB><sumber>`. Sampel = baris `latar:<tahap>` berhasil `ok` (durasi tahap latar itu sendiri,
  ditulis ci.sh sejak S3b) dari run bergerbang sama, 10 terakhir; tahap gagal (termasuk macet R3 3.081 dtk dan
  `GAGAL batas-waktu`) tidak dihitung. Batas = ceil(2 x p95 peringkat terdekat), lantai 600 dtk; sampel < 3 = nilai
  tetap 1.200 dtk.
- `scripts/ci.sh`: `bg_limit` (memanggil ci-stats; gagal = 1.200 dtk dengan catatan), `stage_watchdog` (dimulai
  `run_pair` lewat `start_group` tepat sesudah tahap latar, process group sendiri; sesudah batas, bila pemimpin group
  tahap masih hidup dan bukan zombie: penanda `$logdir/<tahap>.batas-waktu`, SIGTERM ke group, tunggu
  `CI_KILL_GRACE`, SIGKILL, tulis `.secs` bila trap EXIT tidak sempat), `run_pair` (cetak batas, hentikan penjaga
  begitu tahapnya selesai, biarkan penjaga yang sudah menembak selesai; baris `latar:` `GAGAL batas-waktu <batas>s
  (<sumber>)`), `report_stage` (penanda = `GAGAL batas-waktu`, `failed` dan `hard_failed`, apa pun status keluarnya),
  `oracle_cache_override` (dipanggil sesudah tolak-mulai tengah malam dan sebelum `install_traps`; hanya bila tahap
  run memuat `difftest`/`difftest-self`), dan ekor run: penanda `override-cache-oracle` = total `tidak-sah` (baris
  12g yang lama tetap), pesan menyebut override yang aktif.
- Batas dari `target/ci/history.tsv` 20 Des 2026 ±12.00: gerbang M5 `e2e-oracle` 674 dtk (p95 337, 8 sampel),
  `e2e-karat` 798 dtk (p95 399, 5 sampel), `backup-rt` 712 dtk (p95 356, 4 sampel), `rust-db` 656 dtk (p95 328, 5
  sampel); gerbang M4 600 dtk (lantai) kecuali `backup-rt` 1.200 dtk (tetap, 0 sampel). Macet R3 (`backup-rt` 3.081
  dtk) akan dimatikan di ±712 dtk sejak tahap itu mulai, jauh sebelum `difftest` (±2.360 dtk) selesai, jadi run gladi
  tidak lagi tertahan; tahap itu GAGAL dan run GAGAL (bukan `harus diulang`).
- Tafsir: "p95 x2" dipakai apa adanya dengan dua tambahan yang terdokumentasi, yaitu lantai 600 dtk (riwayat pendek
  yang kebetulan cepat, mis. `rust-db` M4 5-145 dtk, tidak boleh membunuh tahap yang wajar lebih lama di gerbang
  berikutnya) dan sampel hanya dari gerbang yang sama (suite M4 dan M5 berbeda). Tahap latar depan (`rust`,
  `difftest`) tidak diberi batas (di luar K-M5-82 c).
- Uji: `scripts/ci-parallel-test.sh` **260 lulus, 0 gagal** (dulu 226; kasus 13 baru 34 cek: macet `backup-rt` di
  `difftest e2e-karat backup-rt rust-db` dimatikan beserta cucu ber-penanda dan run selesai ±2 dtk, bukan 30 dtk; tahap selesai
  sebelum batas tetapi belum di-reap tidak tersentuh; penjaga batas 60 dtk tidak menahan run; tahap yang menangkap
  SIGTERM lalu keluar 0 tetap `GAGAL batas-waktu`; tahap dan cucu pengabai SIGTERM mati oleh SIGKILL sesudah
  `CI_KILL_GRACE` dengan durasi tetap tercatat; `report_stage`; `bg_limit` asli dengan ci-stats asli dan cadangan
  1.200; `oracle_cache_override`; ekor ci.sh asli untuk total `tidak-sah`). Terhadap `ci.sh` dan `ci-stats.py` HEAD
  (`9aaadb1`, pemeriksa nama fungsi dilonggarkan hanya untuk bukti ini): **21 dari 34 cek kasus 13 gagal** (13a run
  menunggu macet 30 dtk dan `backup-rt:ok`, 13c/13d `e2e-karat:ok`, 13e/13f/13g/13h tanpa penanda, batas, override, atau
  `tidak-sah`), kasus 1-12 tetap lulus. `python3 -I scripts/report/ci-stats.py --self-test`: 0 gagal (7 cek baru
  `batas-waktu`: p95 x2, lantai, 10 sampel terakhir, sampel kurang, gerbang lain, semua gerbang, tanpa history).
- Biaya ci full: empat panggilan `ci-stats.py batas-waktu` (0,17 dtk bersama untuk history 1.688 baris) di persiapan
  pasangan, jadi ±0,2 dtk per `ci.sh full`; penjaga hanya `sleep` (tanpa beban) dan dihentikan begitu tahapnya
  selesai. `ci-parallel-test.sh` (dijalankan tahap `rust`, jalur kritis pasangan `rust` ‖ `e2e-oracle`) bertambah
  ±3 dtk (48,7 -> 51,4 dtk; 13a-13d berjalan serentak). Total **±3 dtk** per `ci.sh full`. Kasus 13 lulus juga di
  bawah beban enam inti sibuk (load 10 pada 8 inti) dan diulang tiga kali.
- `scripts/check-m5-docs.sh` (S26) tidak perlu diubah: `GAGAL batas-waktu` membuat baris `total` `GAGAL`, dan
  override pembersih cache membuat `total tidak-sah`; keduanya ditolak syarat `total ok` mode final. Usulan opsional
  untuk S26b: pesan galat yang menyebut baris `pembersih:oracle-cache override` atau `GAGAL batas-waktu` secara
  eksplisit (seperti `penjaga:tengah-malam`).

### Bukti butir 3 gelombang 5b (VW-6, K-M5-88)

- `python3 -I scripts/bench_summary.py selftest`: `ok` (kasus baru: `m5d_cycles` tidak ada, bukan angka, 0, 1, 49,
  50, 200; gabungan dengan `m5d_non2xx`; `parse_env` baris tersendiri, baris gabungan lama, dan baris lain yang memuat
  `: ` tidak dipecah; ringkasan ujung ke ujung TSV dan Markdown untuk 1 siklus, baris gabungan lama 1 siklus, tanpa
  `m5d_cycles`, dan data nyata 200 siklus).
- Data gladi `target/bench/s25m5d-20261219T094739Z` (`env.txt` baris gabungan lama `idle_s: 60 settle_s: 5
  m5d_cycles: 200 port_b: 19425`, `m5d_non2xx: 0`) disalin ke scratch, `summary` dengan `runs` kosong: `bench_summary.py`
  HEAD dan baru sama-sama memberi M5d **ya** (data nyata tetap sah). Salinan yang diubah ke `m5d_cycles: 1` (catatan
  "1 siklus ... (5/5 respons 2xx)", repro review G4 6.3): HEAD **ya**, baru **TIDAK (siklus M5d tidak sah: 1 siklus,
  definisi M5d 50 siklus)** di kolom TSV `lt_150mb` dan kolom Markdown.
- `BENCH_M5D_CYCLES=0 BENCH_BIN=/bin/true scripts/bench.sh --dry-run --points none --mem M5d`: HEAD exit 0 (diterima);
  baru exit 2 "BENCH_M5D_CYCLES minimal 1 ..."; `00` juga exit 2; `1` exit 0 dengan `PERINGATAN: BENCH_M5D_CYCLES=1 <
  50: putusan memori M5d akan TIDAK`; `050` exit 0 tanpa peringatan; tanpa `--mem M5d` tanpa peringatan.
- Biaya ci full: 0 (`bench.sh` dan `bench_summary.py` tidak dijalankan `ci.sh`).
- Permintaan ke S26b (pemilik `docs/bench.md`): format `env.txt` tidak terdokumentasi per baris di `docs/bench.md`, jadi
  tidak ada teks format yang wajib diubah. Kalimat syarat M5d di bagian 11.8 ("M5d hanya \"ya\" bila siklusnya sah
  (`m5d_non2xx` = 0, G4E-6, K-M5-77)") sebaiknya ditambah "dan `m5d_cycles` >= 50 (K-M5-88)" supaya sama dengan
  pemeriksa. Bench resmi S26b memakai bawaan 50 siklus atau lebih.

### Antarmuka nyata gelombang 5b

- Butir 1: hanya YAML skenario. Langkah 6 `write/user/self_settings` (`get_session_default_values` sebelum
  `set_default`) mendapat `db_check: [{ table: tabContact, where: "user = 'user_limited@example.com'", settle: 5000 }]`;
  runner menunggu antrean job oracle dan Karat idle (dua bacaan nol, `docs/difftest.md` bagian `settle`) sebelum
  membandingkan baris Contact, sehingga job `create_contact` selesai sebelum langkah 7.
- Butir 2: `scripts/report/ci-stats.py batas-waktu --tahap <tahap> [--history F] [--milestone Mx]` ->
  `batas-waktu<TAB><detik><TAB><sumber>`, exit 0 (history tidak ada = nilai tetap); fungsi `bg_limit(runs, stage,
  milestone=None) -> (detik, sumber)`, konstanta `BG_LIMIT_SAMPLES` 10, `BG_LIMIT_MIN_SAMPLES` 3, `BG_LIMIT_MIN` 600,
  `BG_LIMIT_DEFAULT` 1200. `scripts/ci.sh`: `bg_limit B` (`<detik><TAB><sumber>`, cadangan 1200),
  `stage_watchdog B PGID BATAS`, penanda `$logdir/<B>.batas-waktu`, `oracle_cache_override TAHAP...`, penanda
  `$logdir/override-cache-oracle`. Baris `history.tsv` baru: tahap `<B>\tGAGAL batas-waktu\t<dtk>s`, `latar:<B>\tGAGAL
  batas-waktu <batas>s (<sumber>)\t<dtk>s`, `pembersih:oracle-cache\toverride DIFFTEST_ORACLE_CACHE_CLEAR=0 (...)\t-`,
  dan `total\ttidak-sah` untuk override itu. Layar: `ci: batas waktu <B> <n>s (<sumber>; K-M5-82 c)` per tahap latar
  dan `ci: LULUS untuk <rev>, TIDAK SAH untuk gerbang (<override ...>)`. Env uji `ci-parallel-test.sh`:
  `FAKE_BG_LIMIT`, `FAKE_BG_LIMIT_<tahap>`, `FAKE_SLEEP_<tahap>`.
- Butir 3: `env.txt` bench kini memuat `idle_s: N`, `settle_s: N`, `m5d_cycles: N`, dan `port_b: N` di baris
  tersendiri. `scripts/bench_summary.py`: `parse_env(lines) -> dict` (memecah baris gabungan lama
  `idle_s: ... port_b: ...` hanya bila semua tokennya pasangan kunci lama), `M5D_MIN_CYCLES` 50,
  `m5d_cycle_invalid(m5d_non2xx, m5d_cycles=None)` (alasan dipisah `; `, None bila sah), `mem_verdict(point,
  vmrss_kb, m5d_non2xx=None, m5d_cycles=None)`. `scripts/bench.sh`: `BENCH_M5D_CYCLES` < 1 exit 2; < 50 dengan
  `--mem M5d` mencetak `PERINGATAN`.

### Registri gelombang 5b

- `docs/stubs.md` dan `docs/deviations.md`: tidak berubah (tidak ada stub, DEV, atau respons Karat baru; ketiga butir
  hanya harness, skenario, dan skrip CI/bench).

### Upstream map gelombang 5b

Untuk S26 (`docs/upstream-map.md` milik S26); butir 1 adalah bukti harness, bukan port:

- Ras G4-C (calon laporan bug upstream di laporan M5 bersama K-M5-65 f, K-M5-82 b):
  `frappe/core/doctype/user/user.py:User.on_update` (enqueue `create_contact`, `enqueue_after_commit`) dan
  `create_contact`; `frappe/model/document.py:Document._set_defaults`;
  `frappe/model/create_new.py:set_user_and_static_default_values` -> `frappe/defaults.py:get_defaults` (mengisi
  `client_cache` `defaults::<user>`); `frappe/defaults.py:set_default` -> `add_default` -> `_clear_cache(parent)`
  sebelum commit request di `frappe/app.py:sync_database`. Jendela ras: dari `_clear_cache` langkah 7 sampai commit
  request langkah 7; job yang membaca default di jendela itu menyimpan nilai lama, dan langkah 8 membaca global
  default `kt-simple-seed-2` di oracle.
- Butir 2 dan 3 tidak menyentuh perilaku upstream.

### Skenario untuk jendela gladi ulang ke-2

- Diubah: `write/user/self_settings` (langkah 6 menunggu antrean job; di log runner terlihat tunggu antrean di langkah
  itu, ±0,5 dtk per eksekusi). Tidak ada skenario baru.
- Yang diperiksa agen gladi di `ci.sh full`: empat baris layar `ci: batas waktu <tahap> <n>s (p95 ... x2 dari N
  sampel latar:<tahap> ok gerbang M5; K-M5-82 c)` (perkiraan 674/798/712/656 dtk, berubah mengikuti history); tidak
  ada baris `pembersih:oracle-cache` (run gerbang tidak boleh mengisi `DIFFTEST_ORACLE_CACHE_CLEAR=0`); baris
  `latar:<tahap> ok`. Tahap latar yang `GAGAL batas-waktu` di gladi berarti macet nyata (bukan kebetulan lambat:
  batasnya dua kali p95), lihat log tahap itu (`ci: GAGAL batas-waktu: ...` lalu ekor log).

### Isu terbuka gelombang 5b

- Penjaga batas waktu belum pernah berjalan di `ci.sh full` nyata (butuh jendela oracle); jalur `run_pair` +
  `stage_watchdog` diuji `ci-parallel-test.sh` kasus 13 dengan fungsi yang diambil apa adanya dari `ci.sh`. Pertama
  kali nyata di gladi ulang ke-2.
- Tahap latar depan (`rust`, `difftest`, juga `oracle`, `audit`) tetap tanpa batas waktu (di luar K-M5-82 c).
- Isu terbuka gelombang 5 "`DIFFTEST_ORACLE_CACHE_CLEAR=0` hanya dicatat di log tahap" **ditutup** butir 2
  (`fd488b8`).
- Permintaan ke S26b (dari butir 2 dan 3, tidak memblokir): kalimat `docs/bench.md` 11.8 "dan `m5d_cycles` >= 50
  (K-M5-88)"; opsional pesan `check-m5-docs.sh --final` yang menyebut `pembersih:oracle-cache override` dan
  `GAGAL batas-waktu` secara eksplisit (keduanya sudah tertolak lewat `total ok`).

### Pemeriksaan penutup gelombang 5b (20 Des 2026, HEAD `bf0ea83`)

Di tree utama (bersih; worktree dengan target terpisah tidak dipakai karena sisa disk root 11 GB, M5-D24). `bf0ea83`
memuat ketiga butir lajur ini dan commit G4-fix-u sampai saat itu.

- `scripts/heavy.sh make check`: lulus (fmt, clippy `-D warnings`, `cargo test --workspace` 2.061 lulus, 0 gagal, 4
  ignored).
- `KARAT_MILESTONE=M5 KARAT_CI_DB=karat_m5g43 KARAT_CI_SITES_DIR=var/sites-karat_m5g43 KARAT_CI_SMOKE_PORT=19548
  scripts/heavy.sh scripts/ci.sh rust`: **LULUS** (`20261220T053319Z`, 526 dtk, `total ok`): `KARAT_STUB_GATE=M5`
  `stub_registry` 15/15, `cargo test` 2.061 lulus 0 gagal, `ci-parallel-test.sh` 260 lulus 0 gagal,
  `ci-e2e-report-test.sh` 105 lulus, `check-m4-docs` final LULUS, `check-m5-docs --self-test` 77 lulus dan mode draf
  LULUS ("gerbang M5 0 bertoken <= M5 dan 0 aturan 7b"), `acceptance:3 ok`.
- `scripts/heavy.sh cargo deny check`: advisories ok, bans ok, licenses ok, sources ok.
- `python3 -I scripts/report/ci-stats.py --self-test`: 0 gagal; `python3 -I scripts/bench_summary.py selftest`: ok;
  `bash -n` `scripts/ci.sh`, `scripts/ci-parallel-test.sh`, `scripts/bench.sh`.
- Skenario yang diubah (`write/user/self_settings`): self-check berpemulihan OE dan OE vs Karat `--repeat` 5/20/10
  lulus (bagian "Bukti butir 1 gelombang 5b"); `karat-difftest --check` valid (681 skenario saat itu).

Perkiraan tambahan waktu `ci.sh full` dari gelombang 5b: butir 1 ±1 dtk (tunggu antrean langkah 6, self-check dan
oracle vs Karat), butir 2 ±3 dtk (kasus 13 `ci-parallel-test.sh` di tahap `rust` dan empat panggilan
`ci-stats.py batas-waktu`), butir 3 0 dtk: **±4 dtk** per run (anggaran 55 menit K-M5-60).

### Lingkungan gelombang 5b

- OE `g4-fix-h` (19793/19893/19993, DB `karat_m5g43_oe`, pristine `karat_m5g43_pristine`) dengan worker dan socket.io,
  penjaga detak `heartbeat` lewat skrip scratch; Karat pribadi 19543 (`karat serve` + `karat worker`, pool 4) atas DB
  `karat_m5g43`, hanya hidup selama setiap run bukti.
- Biner salinan `target/run-g4-fix-h`: `karat` = `target/ciopt/karat` (stamp rev `7b7fdac`) dan `karat-difftest` =
  `target/debug/karat-difftest` (R3 `7b7fdac`); crate Karat dan `karat-difftest` tidak berubah dari `7b7fdac` sampai
  commit butir 1 (lajur ini tidak mengubah Rust; commit G4-fix-u sesudahnya tidak dipakai di bukti OE vs Karat butir 1).
- `ensure_pristine_db` dijalankan dengan `PATH` berisi `~/.cargo/bin` dan `KARAT_DIFFTEST_BIN` biner salinan (tanpa itu
  manifest pristine tidak dicek); manifest cocok `fixtures/pristine-v5.sums`.
- Bukti ras butir 1 memakai `docker update --cpus 0.3` lalu `0.6` atas container worker OE milik lajur ini sendiri
  (memperlambat job `create_contact`), dikembalikan ke `--cpus 8` (semua inti host; `--cpus 0` ditolak docker untuk
  menghapus batas) sebelum container itu dibuang `oracle-sandbox.sh down`. Tidak ada container lain yang disentuh.
- Uji `ci-parallel-test.sh` versi baru dan versi HEAD (bukti gagal-sebelum) dijalankan di salinan `scripts/` di scratch;
  uji ketahanan sekali di bawah enam busy-loop (load 10 pada 8 inti) lulus.

Pembersihan selesai (20 Des 2026 ±12.50): penjaga detak dihentikan; OE `g4-fix-h` `oracle-sandbox.sh down --drop`
(DB `karat_m5g43_oe` dan user-nya dihapus, slot OE dilepas, `res-lock status` oe 1/2 dan 2/2 bebas, container
`karat-m5-g4-fix-h-oe-*` tidak ada); Karat serve/worker tidak hidup (port 19543/19548 bebas); DROP DATABASE
`karat_m5g43` dan `karat_m5g43_pristine`, DROP USER `karat_m5g43` (`%` dan `10.0.2.1`); `flush_karat_redis
karat_m5g43` (14 kunci); `var/sites-karat_m5g43`, `target/run-g4-fix-h`, dan kunci `pristine-karat_m5g43_pristine`
dihapus; salinan uji di scratch dihapus. Sisa hanya log kecil di scratch tahap di luar repo.
