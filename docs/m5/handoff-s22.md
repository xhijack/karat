# Serah terima M5 tahap S22 (gelombang 4): CLI II, perintah admin, `/backups`, acceptance 5

S22 mengerjakan CLI II M5 ([plan.md](plan.md) bagian 3.2 S22, M5-D4 tahap `backup-rt`, M5-D18, FR-CLI-9, FR-CLI-10,
acceptance 5; [cli.md](cli.md) 2.3, 2.5, 3.4-3.6, 3.9, 7.2-7.4; K-M5-47, K-M5-52, K-M5-53, K7): perintah admin
`karat set-admin-password`, `add-system-manager`, `set-config`, `clear-cache`, `set-maintenance-mode`, `drop-site`,
`version` (`crates/karat-cli/src/admin/`), rute `/backups*` dan metode page backups (`crates/karat-desk/src/backups.rs`,
hunk rute di `crates/karat-http/src/pipeline.rs`), job `delete_downloadable_backups` (status manifest Ported),
`scripts/acceptance5.sh` dan tahap `backup-rt` (`scripts/ci.sh`, `scripts/ci-parallel-test.sh`), uji
`crates/karat-cli/tests/admin.rs` (golden [C] cli.md 3.4-3.6), dan tujuh skenario `read/`, `write/`, `desk/backups`.
Port 19322 (proses kedua 19422), DB `karat_m5s22` dan `karat_m5s22_a5*`, OE `SANDBOX_STAGE=s22` 19722/19822/19922
(DB OE `karat_m5s22_oe`). Path pemilik: baris `S22` di `docs/m5/owners.tsv`.

Mulai sesudah G3-fix-j (K-M5-47): perubahan `restore.rs`/`mariadb.rs`/pagar slot scheduler (G3D-1, G3E-1..3) sudah di
HEAD; bukti acceptance 5 diambil atas HEAD itu. K-M5-52: perintah admin yang menyentuh User dan sesi
(`set-admin-password --logout-all-sessions`, `add-system-manager`) memeriksa D-4 apa pun sebelum commit tengah pertama.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | (commit ini) |
| 1. Skenario `read/backups/*`, `write/backups/route_traversal`, `desk/backups/*` (self-check oracle hidup untuk `read/`, OE untuk `desk/`/`write/`; gagal di Karat HEAD) | `read/backups/*` (3 skenario, 25 langkah): self-check oracle hidup lulus; oracle hidup vs Karat HEAD `bf19bff` 23 FAIL (501), sesudah butir 2 25/25 PASS. `desk/backups/*` (14 langkah) dan `write/backups/route_traversal` (reset, 3 langkah + dbdiff): self-check OE s22 lulus. Langkah `..` yang naik melewati akar dipindah dari `write/` ke `read/backups/route_admin_missing`: nginx oracle hidup menjawab 400 sebelum Frappe (OE tanpa nginx: 403 + Error Log), bagian Skenario | selesai (8125ae6, commit ini) |
| 2. `/backups*` (`utils/response.py:download_backup`) dan metode page backups (`desk/page/backups/backups.py`, `utils/backups.py:fetch_latest_backups`, `get_backup_encryption_key`), job `delete_downloadable_backups` Ported | `crates/karat-desk/src/backups.rs`: rute `/backups*` (hunk `pipeline.rs`: dispatch ke handler `WebMatch::Prefix("/backups")` seperti `/private/files/`), `get_backup_files`, `fetch_latest_backups`, job `delete_downloadable_backups` (manifest Ported, hunk `manifest.rs`); unit `backups::tests` 7. `get_backup_encryption_key`/`schedule_files_backup` belum (butir 4b) | (commit ini) |
| 4b. `get_backup_encryption_key`, `schedule_files_backup` + job `backup_files_and_notify_user` (email D-4 S-JOB-03) di `crates/karat-cli/src/admin/` (butuh `BackupGenerator`/pembangkit kunci karat-cli dan antrean Redis karat-jobs) | `admin/backups_page.rs` (closure: karat-cli tanpa dependensi langsung `serde_json`). OE s22 vs Karat: `desk/backups/*` + `write/backups/route_traversal` 18/18 PASS, 0 baris D-4. Asap Karat-saja (Bagian Cara uji): kunci sama dua kali dan tertulis sekali, `schedule_files_backup` "Queued..." lalu "already queued", job membuat 4 berkas lalu gagal `OutgoingEmailError` | selesai (45ef2d7, commit ini) |
| 3. Perintah admin `set-config`, `set-maintenance-mode`, `version`, `clear-cache` | `admin/{config_cmd,literal,version,mod}.rs` + unit (literal_eval subset, golden version 3.6) | selesai (45ef2d7) |
| 4. Perintah admin `set-admin-password`, `add-system-manager` (K-M5-52), `drop-site` | `admin/{user,drop_site,scheduled}.rs` + unit argumen; K-M5-52 diperiksa: tidak ada D-4 di jalur `set-admin-password` (tanpa controller User), `add-system-manager` tanpa commit tengah (bagian Notice) | selesai (45ef2d7) |
| 5. Uji `crates/karat-cli/tests/admin.rs` (golden [C] cli.md 3.4-3.6) | `golden_tanpa_db` dan `admin_db` (restore ke `karat_m5s22_a5ad`, 49 detik) lulus | selesai (959a5e9) |
| 6. `scripts/acceptance5.sh` (dua arah, uji negatif) lulus dua kali berturut-turut | lulus dua kali berturut-turut di OE s22 atas skrip `9b54d52`: 239 detik (`target/a5/s22-lulus-a`) dan 236 detik (`target/a5/s22-lulus-b`), `acceptance:5 ok ... 344 tabel, negatif 3x2`, pembersihan lengkap (bagian Cara uji) | selesai (9b54d52) |
| 7. Tahap `backup-rt` di `scripts/ci.sh` dan `scripts/ci-parallel-test.sh`, baris peta acceptance | `stage_backup-rt` (`acceptance5.sh --ci`), `prepare_pair backup-rt`, urutan `full` `... difftest e2e-karat backup-rt rust-db`; `ci-parallel-test.sh` kasus 11 (stage asli + `acceptance5.sh` tiruan, tahap latar berbeban CPU) dan 5f: 182 lulus. Baris peta acceptance 5 sudah ada sejak S3 (tidak diubah). Bukti `CI_PARALLEL_A5_REAL=1` belum | sebagian (commit ini) |
| 8. Registri (S-HTTP-06, S-HTTP-05 bagian `set-maintenance-mode`, S-JOB-03), `docs/difftest.md` bagian acceptance 5 | S-HTTP-06 kini hanya `.well-known` (M7), S-HTTP-05 hanya FR-CLI-12 (M6; komentar STUB `pipeline.rs:setup_maintenance` diselaraskan), S-JOB-03 Lokasi + `admin/backups_page.rs:backup_files_and_notify_user` (memperbaiki aturan 3 `stub_registry` yang patah sejak `45ef2d7`); bagian "Acceptance 5" `docs/difftest.md` | selesai (commit ini) |
| 9. Handoff lengkap, cek akhir, pembersihan | belum | |

## 1. Antarmuka nyata

(diisi saat butir selesai)

## 2. Cara uji

(diisi saat butir selesai)

## 3. Skenario

(diisi saat butir selesai)

## Registri

(diisi saat butir selesai)

## Notice

(diisi saat butir selesai)

## Upstream map

(diisi saat butir selesai)

## Ukuran

(diisi saat butir selesai)

## Lingkungan

- **Insiden probe oracle hidup (19 Des 15.32 WIB)**: saat memeriksa bentuk respons `/backups` untuk skenario `read/`,
  satu `curl` Administrator ke `/backups/../site_config.json` (yang menurut cli.md 3.9 menulis Error Log) ikut
  dijalankan. Akibatnya satu baris `tabError Log` (`2se3su8k63`, `Attempted Unauthorized File Access`, nama hash, tanpa
  counter atau sequence) tertulis di DB oracle. Baris itu dihapus dengan `DELETE ... WHERE name='2se3su8k63'` langsung,
  dan `CHECKSUM TABLE tabError Log` kembali 0 (tabel kosong, sama dengan sebelum probe dan catatan riset). Sesi login
  probe di-logout (`tabSessions` 0); antrean Redis oracle hanya bertambah Access Log/snapshot 5xx seperti skenario
  `read/` lain. Penjaga counter/seed sesudahnya: 94 entri sama.
- Mulai 19 Des 2026 ±15.20 WIB. Working tree bersama memuat WIP tahap lain yang belum di-commit (S23:
  `crates/karat-core/src/{lib.rs,pyre.rs}`, `crates/karat-desk/src/www/redirect.rs`, `crates/karat-doc/src/website_settings.rs`,
  `docs/stubs.md`); tidak disentuh S22.
