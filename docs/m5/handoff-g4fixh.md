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
| 2. G4-B | belum | |
| 3. G4E-4 | belum | |
| 4. G4E-6 | belum | |
| 5. G4A-5 (`ci.sh`), G4A-6 | belum | |
| 6. G4E-7, `docs/difftest.md` | belum | |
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

## Registri

(diisi per butir)

## Upstream map

(diisi per butir)

## Skenario untuk jendela gladi ulang G4

- Diubah: `write/custom_field/rename_fieldname` (langkah DEV-49 pindah ke Custom Field Data sekali pakai
  `custom_e2e_dev`, tanpa opt-in).
- Opt-in isolasi dbdiff penuh (field baru `full_dbdiff`): `write/auth/login_fail_cold_cache` (DEV-54),
  `write/file/remove_attach_non_str` (DEV-46). Periksa baris `isolasi dbdiff penuh opt-in (K-M5-73 b): 2 kali, 2 LULUS`
  dan kunci `full_dbdiff_isolations` ringkasan.
- Perilaku harness baru tanpa perubahan YAML: `write/auth/login_lockout` (probe `<CLIENT_IP>` di subset W8).

## Isu terbuka

(diisi per butir)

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
