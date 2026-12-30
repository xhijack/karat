# Peta bukti acceptance dan FR M6

Ditulis S21. Diperiksa ulang 26 Desember 2026 terhadap `main` `9ea5033f`, sesudah S11a,
S11b, S12, S14, S15, dan S19 digabung.

Bagian 2 adalah salinan terbaca dari `scripts/ci-acceptance-map-m6.tsv`. `scripts/check-m6-docs.sh` menggagalkan tahap
`rust` bila keduanya berbeda, jadi ubah keduanya dalam satu commit.

## 1. Cara bukti dinilai

Di akhir setiap run, `scripts/ci.sh` memanggil `scripts/report/ci-stats.py acceptance-m6` dan mencatat satu baris
`acceptance-m6:<n>` di `target/ci/history.tsv`. Hasilnya `ok` hanya bila semua sumber acceptance itu `ok`.

| Jenis | Dibaca dari | `ok` bila |
| --- | --- | --- |
| `spec` | `<langkah>.json` (laporan Playwright) | spec ada, tidak ada test yang gagal, dan sedikitnya satu test berjalan |
| `log` | `<langkah>.log`, baris `acceptance-m6:<n><TAB><sumber><TAB>ok` | sedikitnya satu baris `ok` dan tidak ada `GAGAL` |
| `skenario` | `<langkah>.log`, putusan oracle lawan Karat berawalan `<sumber>/` | sedikitnya satu skenario dan semuanya LULUS |

- `GAGAL` menggagalkan run di gerbang mana pun. `belum ada` dan `dilewati` menggagalkan `ci.sh full` di gerbang M6
  (M6-D3).
- Langkah yang kosong atau melewati batas waktu tidak pernah `ok`.

## 2. Bukti per acceptance

| # | Jenis | Sumber | Langkah | Yang dibuktikan |
| --- | --- | --- | --- | --- |
| 1 | spec | `desk-newsite.spec.ts` | `desk-newsite` | Setup wizard, workspace, dan ToDo di Karat ber-bundle tanpa `var/` |
| 1 | spec | `desk-newsite.spec.ts` | `newsite-oe` | Spec yang sama di `bench new-site` (`SPEC.md:616`) |
| 1 | skenario | `newsite` | `newsite-oe` | Login, boot, setelan, daftar awal, dan ToDo di site baru |
| 1 | skenario | `write/setup_wizard` | `newsite-oe` | Tulisan, izin, dan galat setup wizard |
| 1 | skenario | `read/setup_wizard` | `newsite-oe` | Slide wizard dan Guest |
| 1 | log | `m6-acceptance1` | `newsite` | `new-site`, wizard, Desk, dan `doctor` di container tanpa Python, Node, dan jaringan; skema sama dengan `bench new-site` |
| 2 | spec | `desk-demo-app.spec.ts` | `desk-demo-app` | Form, controller, workflow, report, dan method app contoh di Karat |
| 2 | spec | `desk-demo-app.spec.ts` | `app` | Spec yang sama di OE dengan app kembaran Python |
| 2 | skenario | `app` | `app` | 12 skenario app contoh, OE lawan Karat |
| 2 | log | `appcycle` | `app` | `install-app`, `list-apps`, `uninstall-app`, dan `remove-from-installed-apps` lawan `bench` |
| 2 | log | `demo-parity` | `app` | Skema dan isi DB sesudah `install-app`, `getdoctype`, report, method, dan transisi workflow |
| 3 | log | `m6-acceptance3` | `newsite` | Skema tidak berubah oleh `bench migrate`, tanpa DDL dan patch, semua dokumen terbaca `get_doc` |
| 4 | log | `doctor_acceptance4` | `rust-db` | Backup `bench` ber-Server Script dipulihkan, `doctor` keluar 3 dan menyebut kodenya, DB tidak berubah |
| 4 | skenario | `write/server_script` | `scenarios-oe` | Perilaku Server Script lawan Frappe |
| 5 | log | `m6-acceptance5` | `scaffold` | Project dan app baru ter-build di luar repo tanpa jaringan, lalu app aktif sesudah `install-app` |
| 6 | log | `m6-acceptance6` | `release` | Dua site naik versi dengan `migrate --all-sites` tanpa kehilangan data |
| 6 | log | `release` | `rust-cli` | Migrasi yang gagal di setiap titik, lalu diulang |
| 6 | spec | `desk-maintenance.spec.ts` | `release` | Site yang tertahan terbuka baca saja di Desk |

### Hasil terakhir

Run terakhir yang `total ok` saat peta ini ditulis: `20261226T060515Z` (rev `f84bf91a`, gerbang M6, 3.224 detik), atas kode gelombang 4 lengkap. Tiga
run penutupan ada di [laporan.md](laporan.md) bagian 2.
Keenam baris `ok`, tanpa test yang dilewati.

| # | Hasil | Catatan |
| --- | --- | --- |
| 1 | `ok` | 3 test per target; 6 + 13 + 2 skenario; 295 tabel dan sequence sama; `new-site` 87 detik, RSS puncak `serve` 113 MiB |
| 2 | `ok` | 1 test per target; 12 skenario; `appcycle` 9 langkah; skema dan isi DB sama dua kali |
| 3 | `ok` | 295 tabel dan sequence sama, 1.395 dokumen terbaca |
| 4 | `ok` | Dua uji, 6 skenario |
| 5 | `ok` | Build 1.166 detik dengan dua job, bersamaan dengan lajur lain |
| 6 | `ok` | Dua site, `migrate` 19 detik, setiap titik gagal diulang, 1 test spec |

### Bukti yang berjalan tetapi tidak masuk peta

Bukti ini hanya menggagalkan langkahnya, bukan baris `acceptance-m6`.

- Acceptance 1: `scenarios/read/meta/getdoctype_*`, `scenarios/www/assets.yaml`, dan
  `scenarios/read/lifecycle_unknown_method.yaml` terhadap biner ber-bundle, di langkah `newsite-oe`. Pembandingnya OE,
  sedangkan plan 2.1 menulis oracle hidup.
- Acceptance 2: `scripts/appcycle.sh --self-test` dan `scripts/demo-parity.sh --self-test` di tahap `rust`.
- Acceptance 4: `scenarios/write/server_script/methods.yaml` tidak bertanda `oracle: oe`, jadi berjalan di `difftest`.

## 3. Bukti per FR

`acceptance-m6` tidak membaca FR. Bukti di bawah bergerbang lewat keberhasilan langkahnya. Uji Rust tanpa keterangan
berjalan di tahap `rust`; skenario tanpa keterangan di `self-check` dan `difftest`. Skenario `oracle: oe` berjalan di
`scenarios-oe`, termasuk self-check-nya (K-M6-104). Spec tanpa keterangan berjalan di `e2e-oracle` dan `e2e-karat`.

| FR | Bukti | Status 26 Des |
| --- | --- | --- |
| FR-SDK-1 | `m6s06_app_min` (`rust-db`), `m6s16_app_min` (`rust-cli`), `scenarios/read/sdk`, `scenarios/write/sdk`, acceptance 2 | ada di `main` |
| FR-SDK-2 | `crates/karat-upstream/tests/md5.rs`, `scenarios/app/getdoctype_demo.yaml` | ada di `main` |
| FR-SDK-3 | `m6s06_app_min`, `scenarios/app/method_hello.yaml` | ada di `main` |
| FR-SDK-4 | Pindah ke M7 (E-29 butir 15, K-M6-62) | — |
| FR-SDK-5 | `m6s10_migrate_db` (`rust-db`), `m6s16_app_min`, acceptance 6 | ada di `main` |
| FR-CLI-2 | Acceptance 1 dan 3, `m6s07_newsite_db`, `m6s07_install_db` (`rust-db`) | ada di `main` |
| FR-CLI-3 | `m6s10_migrate_db` (`rust-db`), `scenarios/read/migrate`, `scenarios/write/migrate`, `scripts/migrate-parity.sh` (hanya `nightly`) | ada di `main`, lihat 4.2 |
| FR-CLI-4 | Acceptance 4; `doctor` di acceptance 1 | ada di `main` |
| FR-CLI-6, FR-CLI-7 | Acceptance 5, `m6s20_scaffold` | ada di `main` |
| FR-CLI-8 | `appcycle` (langkah `app`), `m6s07_install_app_db` (`rust-db`), `m6s16_apps_db` (`rust-cli`) | ada di `main` |
| FR-CLI-11 | Acceptance 6 | ada di `main` |
| FR-CLI-12 | Acceptance 6, `crates/karat-http/tests/maintenance.rs`, `m6s16_gate` | ada di `main` |
| FR-CLI-13 | `crates/karat-cli/tests/execute.rs`, `crates/karat-cli/tests/db_console.rs` | ada di `main` |
| FR-CLI-14 | Pindah ke M7 (E-29 butir 1) | — |
| FR-CLI-15 | Acceptance 1 dan 5, `scenarios/www/assets.yaml` lawan biner ber-bundle | ada di `main` |
| FR-DESK-10 | `desk-doctype.spec.ts` (3 test), `scenarios/write/doctype` (26 M6), `scenarios/read/doctype` (4), `m6s09_doctype_db`, `m6s09_dnr_ps_db`, `m6s09_nested_db` (`rust-db`) | ada di `main` |
| FR-DESK-11 | `desk-workflow.spec.ts` (1 test), `scenarios/write/workflow` (2, `oracle: oe`), `m6s15_workflow_db` (`rust-db`), `m6s15_workflow_method_db` | ada di `main` |
| FR-DESK-12 | `desk-report.spec.ts` (1 test), `scenarios/read/report` (6), `scenarios/write/report` (15 M6, `oracle: oe`), `m6s13_query_report_db` (`rust-db`), `scenarios/app/report_run.yaml` | ada di `main` |
| FR-DESK-13 | `desk-print.spec.ts` (1 test), `scenarios/read/print` (3), `scenarios/write/print` (5, `oracle: oe`), `scenarios/newsite/settings.yaml` (`newsite-oe`), `m6s14_print_db`, `m6s14_render_child_db`, `m6s14_print_import_db` (`rust-db`), template acak `crates/karat-desk/tests/data/print_jinja_random.json` | ada di `main`, lihat 4.2 |
| FR-JOB-4 | `desk-email.spec.ts` (2 test, hanya Karat), `scenarios/write/email` (5), `scenarios/read/email` (1), `scenarios/write/user/*_outgoing.yaml` (2), `m6s11_smtp`, `m6s11_account_db`, `m6s12_worker_kill`, `m6s12_queue_db` dan `m6s12_account_db` (`rust-db`), `m6s14_render_child_db` dan `m6s14_template_sources` (template) | ada di `main` |
| NFR-7 | Acceptance 3, `appcycle`, `demo-parity`, dbdiff skema di setiap skenario tulis | ada di `main` |
| NFR-8 | Pengukuran di bench penutupan; gerbangnya M7 (E-29 butir 2) | ada angka ([laporan.md](laporan.md) 3.2) |

## 4. Bukti yang lemah atau belum ada

### 4.1 Belum ada

1. **NFR-8 dengan 100 site** diukur sesudah daftar ini ditulis; hasilnya di [laporan.md](laporan.md) bagian 3.2.
2. **Spec email di sisi Frappe.** `desk-email.spec.ts` dilewati di oracle hidup dan tidak punya langkah OE, jadi CI tidak
   pernah menjalankannya terhadap Frappe. Perilakunya dijaga skenario `write/email` dan `read/email`.

### 4.2 Lemah

1. **Jumlah skenario tidak dikunci.** Satu skenario yang lulus cukup untuk `ok`. Skenario `oracle: oe` dan `site: fresh`
   yang ada tetapi tidak dijadwalkan ditangkap `jadwal-oe`, sedangkan berkas yang dihapus hanya terlihat di diff.
2. **Test yang dilewati** tidak mengubah `ok` selama satu test berjalan. `check-m6-docs.sh` mode `final` menolak
   baris `acceptance-m6` yang jumlah dilewatinya bukan 0.
3. **Acceptance 4** cukup dengan satu dari dua ujinya. Uji yang gagal tetap menggagalkan `rust-db`, tetapi uji yang
   berganti nama tidak ketahuan. Mode `final` mewajibkan kedua namanya.
4. **`migrate-parity.sh`** membandingkan `karat migrate` dengan `bench migrate`, tetapi hanya di `nightly` atau
   `ci.sh migrate-oe`. Hasil `ok` terakhir `20261225T224450Z` (rev `6bbad688`, 7 kasus, 351 dtk). `crates/` masih
   berubah sesudahnya (K-M6-110 sampai K-M6-112, lalu gelombang 5).
5. **Acceptance 3** hanya untuk site berisi frappe. Site dengan app Rust tidak bisa di-`bench migrate` (M6-D2 butir 3).
6. **FR-DESK-13, template buatan user.** Yang berjalan di CI hanya korpus tetap 300 template. Gerbang template acak dengan
   benih baru (K-M6-101, K-M6-103) dijalankan dengan tangan, terakhir atas kode K-M6-116 (benih 261226 dan 261227: 13.997
   template, 11.281 sah di Jinja2, beda 0). Bentuk template di luar daftar
   yang terbukti dijawab D-4 (S-DESK-10), jadi bukti ini berlaku untuk bentuk yang dilayani saja.
