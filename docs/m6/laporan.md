# M6: laporan penutupan

Status dokumen: final

Tanggal: 29 Desember 2026. Upstream: frappe v16.63.1. Ini ringkasan untuk pemakai dan kontributor. Laporan kerja lengkapnya,
termasuk keputusan `K-M6-*` dan catatan per tahap, tidak dimuat di repo ini ([README.md](README.md)).

## 1. Ringkasan

M6 ("mandiri", `SPEC.md:564-575`) membuat Karat bisa dipakai tanpa Frappe: site dibuat, diisi app Rust, dinaikkan versinya, dan
diperiksa hanya dengan satu binary. Milestone ini dikerjakan 22 sampai 29 Desember 2026.

- **Keenam acceptance lulus** di tiga run CI penuh berturut-turut untuk kode akhir M6: `20261229T032702Z`, `20261229T042026Z`,
  dan `20261229T051214Z` (3.192, 3.099, dan 3.082 dtk).
- **Yang bisa dilakukan sekarang**: membuat site dan menyelesaikan setup wizard, membuat DocType dari Desk, menulis app dalam Rust,
  menjalankan workflow dan report, mencetak HTML, mengirim email lewat SMTP, dan menaikkan versi banyak site sekaligus.
- **DocType bawaan**: Event, kalender, Kanban, dashboard, editor Workspace, ekspor Excel, penulis email, dan DocType master
  berfungsi. DocType bawaan yang belum bisa disimpan tinggal 113 dari 210; hampir semuanya milik fitur yang memang belum ada.
- **Performa**: bench resmi lulus untuk throughput, p99, dan memori (bagian 3).

Pekerjaan sesudah M6 (M7, pengerasan) dicatat di [CHANGELOG.md](../../CHANGELOG.md) dan
[docs/m7/decisions.md](../m7/decisions.md). Beberapa batas di bagian 5 sudah berubah sejak itu dan ditandai.

## 2. Acceptance

Teks acceptance ada di `SPEC.md:570-575`. Peta acceptance ke spec, skenario, dan uji ada di
[acceptance-map.md](acceptance-map.md); baris yang diperiksa mesin ada di `scripts/ci-acceptance-map-m6.tsv`.

| # | Status | Catatan |
| --- | --- | --- |
| 1 | lulus | `karat new-site` di container tanpa Python, Node, dan jaringan selesai dalam 87 dtk; 295 tabel dan sequence sama dengan rujukan. Desk di site baru diuji `desk-newsite.spec.ts` (3 test) dan 21 skenario |
| 2 | lulus | App contoh `karat_demo`: `desk-demo-app.spec.ts`, 12 skenario, siklus pasang dan lepas app 9 langkah, dan banding skema serta isi DB dua kali |
| 3 | lulus | Site buatan `karat new-site` diterima `bench migrate` tanpa perubahan skema; 1.395 dokumen terbaca `get_doc` |
| 4 | lulus | `karat doctor` melaporkan Server Script aktif di site hasil `karat restore`, dan keluar 0 di site segar; 6 skenario `write/server_script` |
| 5 | lulus | Project dan app dari scaffold ter-build dalam 1.166 dtk (2 job) dan app aktif sesudah `install-app` |
| 6 | lulus | Dua site naik versi lewat satu `karat migrate --all-sites` (19 dtk); setiap titik gagal diuji atas dua site; `desk-maintenance.spec.ts` (1 test) |

| Run penutupan | 1: `new-site` di container | 3: total | 5: build project dan app | 6: `migrate --all-sites` dua site |
| --- | --- | --- | --- | --- |
| `20261229T032702Z` | 71 dtk | 338 dtk | 1.208 dtk | 28 dtk |
| `20261229T042026Z` | 71 dtk | 341 dtk | 1.218 dtk | 15 dtk |
| `20261229T051214Z` | 61 dtk | 339 dtk | 1.245 dtk | 16 dtk |

Batas yang berlaku:

- **Acceptance 1.** Skema dibandingkan dengan dump `bench new-site` di `fixtures/newsite-v16.63.1/`. Skenario dan spec
  dibandingkan dengan Frappe di container terpisah, bukan dengan oracle hidup. Rilis pertama tidak membawa bundle Desk;
  pengguna membuatnya sendiri (README).
- **Acceptance 2.** Workflow app contoh tidak memakai kondisi, `evaluate_as_expression`, atau email (E-29 butir 3 dan 4).
- **Acceptance 3.** Hanya berlaku untuk site yang berisi app `frappe` saja. Site dengan app Rust tidak bisa
  di-`bench migrate` (M6-D2 butir 3).
- **Acceptance 4.** Server Script dilaporkan, tidak dijalankan ([ADR 0010](../adr/0010-server-script.md)).
- **Acceptance 5.** Tanpa `karat gen types`. FR-SDK-4 pindah ke M7 (E-29 butir 15).

## 3. Performa

### 3.1 Bench

Protokolnya `scripts/bench.sh` seperti di M5, ditambah T13, T14, dan M6a sampai M6c ([bench.md](../bench.md) bagian 12).
Kriterianya NFR-2 dengan kelonggaran E-20 untuk T3 dan T6.

Identitas run: `s22-20261228T125613Z`, git `8b707763`, `karat` rilis sha256 `f0c4b419…d0f47f`,
[s22-20261228T125613Z.tsv](../bench/s22-20261228T125613Z.tsv). Tiga putaran, 10 detik per titik, pool 8, 28 Des 2026 pukul 20.26 sampai 21.01 WIB. Semua jawaban
200, dan isi jawaban T1 sampai T12 sama md5-nya dengan oracle

| Yang dinilai | Syarat | Hasil |
| --- | --- | --- |
| Daftar baca-saja: T1 c 8, T2, T4, T5, T10, T12 | 3x oracle | **Lulus.** T1 5,86x; T2 6,37x; T4 5,77x; T5 6,65x; T10 16,45x; T12 6,23x. T1 c 32 11,54x |
| T3 dan T6 | E-20: 1,5x, p99 di bawah oracle | **Lulus.** T3 1,78x, p99 48,4 lawan 114,3 ms. T6 1,52x, p99 30,7 lawan 70,9 ms; margin T6 1 % |
| p99 `getdoc`: T7, T8, T9, T11 | tidak lebih lambat dari oracle | **Lulus.** c 8: T7 9,9 lawan 52,9 ms; T8 9,6 lawan 53,2; T9 10,4 lawan 55,7; T11 9,5 lawan 51,8. c 1: 19,0 sampai 21,2 lawan 43,5 sampai 58,2 ms |
| T13 (T1 di site yang memasang `karat_demo`) | tanpa ambang, dibanding T1 | 1,00x di c 8 (4.234 lawan 4.250 rps); 0,94x di c 1, satu koneksi, tidak dinilai |
| T14 (`getdoc` DocType buatan Desk) | tanpa ambang, dibanding T7 | 1,05x di c 8, 1,08x di c 1 |
| Memori idle, M5a sampai M5d | di bawah 150 MB per proses | **Lulus.** Idle 115,1 MB; M5a 26,9; M5b 24,1; M5c 34,8; M5d 124,6 sesudah 50 siklus Custom Field |
| M6a (`serve` ber-bundle), M6b (`karat-demo serve`), M6c (dua site) | di bawah 150 MB per proses | **Lulus.** 100,0; 91,2; dan 90,2 MB |

### 3.2 Banyak site dalam satu proses (NFR-8)

Seratus site dengan binary rilis (`8b707763`, 29 Desember 2026, delapan klien, 30 detik per fase,
[m6s22-nfr8-20261229.tsv](../bench/m6s22-nfr8-20261229.tsv)):

| Yang diukur | `max_connections` 400 (bawaan skrip) | `max_connections` 1.000 |
| --- | --- | --- |
| Hasil | **tidak sah** | sah |
| Bergiliran di 100 site | 3.388 rps, p99 3,93 ms, tanpa jawaban salah | 3.096 rps, p99 4,74 ms, tanpa jawaban salah |
| Satu site, 99 lainnya diam | 43.052 dari ±103.000 jawaban berupa galat 500 | 3.064 rps, p99 7,05 ms, tanpa jawaban salah |
| Sesi satu site ditolak site lain | 100 dari 100 | 100 dari 100 |
| VmRSS sesudah 100 site hangat, dan sesudah beban | 216,0 dan 226,8 MB | 216,2 dan 226,7 MB |
| Puncak koneksi DB, dan sesudah 60 detik diam | 401 dan 401 (penuh) | 410 dan 410 |

Pada run pertama koneksi diam milik 99 site memenuhi batas MariaDB, dan galatnya diteruskan sebagai 500. **Diperbaiki di M7**
(K-M7-2, DEV-123): koneksi diam ditutup sesudah 10 detik, dan koneksi yang ditolak dicoba lagi. Seratus site dengan
`max_connections` 400 kini tanpa jawaban yang salah ([hasil](../bench/m7-nfr8-100x400-after-20261229.tsv)).

## 4. Beda dari SPEC

Yang sudah menjadi errata hanya disebut intinya; teksnya di [spec-errata.md](../spec-errata.md).

- **Lingkup.** `karat gen types` dan report User Doctype Permissions pindah ke M7.
- **Isi yang pindah ke M7** (E-29): `setup systemd` dan `setup nginx`, gerbang NFR-8, `condition` dan email workflow, Prepared
  Report, Custom Report, ekspor report selain CSV dan Excel, Script Report frappe selain dua yang di-port, editor Dock dan Sidebar,
  method inti yang belum di-port, `/api/v2/discovery*`, digest email, Jinja di luar subset, dan pasang ulang
  `frappe`. Yang tersisa 151 method di Rincian E-29 ([spec-errata.md](../spec-errata.md)); yang
  sudah di-port antara lain papan Kanban, List Settings, ekspor Excel, dan penulis email.
- **Isi yang ditambahkan**. M6 juga mem-port DocType bawaan yang tidak ada di tabel controller `SPEC.md:412`,
  karena dibutuhkan untuk memakai Desk sehari-hari (`SPEC.md:406`).
- **Server Script**. Tidak dijalankan, dan itu permanen ([ADR 0010](../adr/0010-server-script.md)).
- **Site baru** (E-25). Karat tidak menyusun data awal dari JSON DocType saja; data itu dibekukan dari `bench new-site` di versi
  yang dipatok.
- **Bundle Desk** (E-26). Bundle dibuat dari bench atau checkout sendiri, lalu disematkan ke binary. Repo hanya memuat berkas
  data yang dibaca server.
- **Tafsir acceptance dan NFR-3** (E-27). App project menghasilkan binary sendiri, jadi "satu binary" berarti satu per project.
- **NFR-2 T6**. Sampai penutupan T6 dinilai berpasangan terhadap biner acuan, bukan dari rasio terhadap oracle.
- **Template buatan user**. Print Format, Letter Head, dan Email Template dirender di proses anak yang berumur pendek.
  Server tetap satu proses.
- **Batas masukan** (DEV-82, DEV-83). SPEC tidak meminta batas ukuran. Karat memasangnya karena satu proses melayani
  semua site.
- **Bahasa** (`SPEC.md:80`). Terjemahan tetap milik M7. Yang berubah di M6: bahasa selain Inggris tidak lagi
  dijawab 501.
- **Crate** (`SPEC.md` bagian struktur repo). App memakai crate fasad `karat` di `crates/karat-sdk/karat`; `karat-upstream` dan
  `karat-email` adalah crate baru.
- **Distribusi**. App mengambil Karat lewat git tag. Terbit di crates.io milik M7.
- **Migrate yang gagal**. Tidak ada rollback otomatis. Site itu hanya bisa dibaca, dan perintah restore-nya dicetak.
- **CI.** Self-check oracle berjalan di oracle sekali pakai, bukan di oracle hidup
  ([ADR 0009](../adr/0009-oracle-kedua-self-check-o6.md)). Anggarannya tetap 55 menit.

## 5. Batas yang diketahui

Bagian ini untuk orang yang mau memakai Karat. Fitur yang belum ada menjawab 501 `NotImplementedError`, bukan hasil yang salah.
Sepuluh fitur yang belum lengkap tidak menampilkan galat; yang terasa pengguna adalah teks yang tetap berbahasa Inggris, salinan
email yang tidak masuk folder Sent, dan job terjadwal yang dilewati. Selain itu ada perbedaan yang disengaja, semuanya tercatat
di [deviations.md](../deviations.md).

Untuk site yang sudah ada, jalankan `karat doctor` lebih dulu. Perintah itu melaporkan bagian site yang tidak akan jalan.
Nomor `S-` di dalam kurung merujuk ke [stubs.md](../stubs.md), dan nomor `DEV-` ke deviations.md.

### 5.1 Yang tidak akan ada

- App Python, termasuk ERPNext, dan API Python `frappe.*`. App untuk Karat ditulis dalam Rust.
- SQLite. Postgres belum ada dan dibahas lagi di M7; sekarang hanya MariaDB.
- Server Script. Semua yang memicunya dijawab 403, sama seperti Frappe dengan Server Script mati. Pindahkan logikanya ke app
  Rust, dan matikan skripnya, sebelum memakai Karat (DEV-4). Client Script yang sudah ada tetap jalan di browser.
- Website publik: Web Page, Web Form, blog, portal, dan halaman kontak (S-WWW-12).
- Flow dan Studio (S-DOC-08, S-HTTP-02).

### 5.2 Yang belum jalan di Desk

| Yang dicoba | Yang terjadi sesudah M6 |
| --- | --- |
| Unduh PDF, raw printing, Print Format Builder | 501. Cetak dari browser jalan (S-DESK-11) |
| Print Format, Letter Head, atau Email Template dengan Jinja yang jarang dipakai, atau yang membaca DB dari template | 501 dengan nama bentuk yang tidak didukung (S-DESK-10, S-DOC-26, S-DOC-28) |
| Report bawaan Frappe selain ToDo dan Permitted Documents For User | 501. Query Report dan report dari app Rust jalan (S-DESK-12) |
| Prepared Report dan Custom Report | 501. Melepas centang Prepared Report membuat report-nya bisa dijalankan langsung (S-DESK-14) |
| Ganti nama dokumen, gabung dokumen, Data Import | 501 (S-DOC-12, S-HTTP-02) |
| Hapus User | 501. Nonaktifkan user-nya (S-DOC-21) |
| Mengisi field bertipe Phone | simpan dijawab 501. Field Data beropsi Phone jalan (S-DOC-13) |
| Field Code berisi Python atau Python Expression | simpan dijawab 501 (S-DOC-14) |
| Workflow aktif dengan `condition`, nilai berupa ekspresi, atau email per state | simpan, submit, dan cancel dokumennya 501 (S-DOC-24) |
| Tugas transisi Workflow berupa Webhook, hook app, atau yang asinkron | hanya transisi itu yang 501 (S-DOC-27) |
| Notification, Webhook, Assignment Rule, Milestone Tracker, atau Automation Flow yang aktif | simpan dokumen DocType yang bersangkutan 501 (S-DOC-08) |
| User dengan User Type buatan sendiri | simpan User-nya 501 (S-DOC-08) |
| Mengubah Dock dan Sidebar dari Desk | 501 (S-HTTP-02) |
| Mengisi label DocType di Customize Form | 501; kosongkan labelnya. Form itu juga 501 bila nama DocType-nya sudah punya Translation (S-DESK-08) |
| Daftar DocType virtual selain System Health Report | 501 (S-QUERY-04). RQ Job dan RQ Worker jalan sejak M7 (DEV-124) |
| Audit Trail dan Security Settings | perbandingan dokumen di Audit Trail 501; Security Settings tidak terbuka |
| Menyimpan DocType, Report, atau Print Format standar dengan `developer_mode` menyala | 501; Karat tidak menulis berkas app (S-DOC-23, S-DESK-13) |
| Komentar dengan markdown yang jarang dipakai | 501 saat dokumennya dibuka (S-DESK-09) |
| Desk dalam bahasa selain Inggris | tampil dalam bahasa Inggris, ditambah Translation buatan site (S-DESK-07) |

Bagian berikut ditambahkan di akhir M6.

| Bagian | Keadaan |
| --- | --- |
| Event, kalender, Note, Reminder, tampilan pohon | jalan, termasuk geser acara di kalender dan DocType pohon buatan sendiri. Sinkron Google Calendar 501; kalender ToDo tidak ada |
| Kanban, setelan list, tautan dokumen, pencarian | jalan, termasuk hapus beserta perujuknya dan pulihkan dari Deleted Document |
| Number Card, Dashboard Chart, Dashboard | jalan |
| Editor Workspace | jalan: buat, ubah, susun, ganti nama, dan hapus halaman |
| Master dan setelan, antara lain Address dan Client Script | jalan. User Type, Email Group dengan email sambutan, dan pemangkasan log harian belum |
| Ekspor report ke Excel; CSV sudah jalan | jalan. Ekspor di latar belakang 501 |
| Mengirim email dari halaman dokumen | jalan, termasuk balas, teruskan, dan urungkan. Melampirkan cetakan PDF 501: lepas centang "Attach Document Print" |
| DocType bawaan lain yang belum bisa disimpan | 113 dari 210, antara lain Notification, Webhook, Assignment Rule, Auto Repeat, Web Page, Web Form, Data Import, dan Flow |

### 5.3 Masuk, akun, dan email

- Login dengan kata sandi, API key, dan tautan email jalan, begitu juga pendaftaran sendiri.
- Login lewat Google atau penyedia lain dan LDAP belum ada; selama salah satunya aktif, halaman `/login` menjawab 501 (S-WWW-11).
  Verifikasi dua langkah juga belum ada: user yang terkena tidak bisa login (S-AUTH-11), dan System Settings menolak
  menyalakannya (S-HTTP-24). Token OAuth tidak diterima (S-AUTH-12).
- Server Script, Notification, atau otomasi lain yang aktif atas Activity Log menahan login semua user.
  `karat doctor` menampilkannya paling atas; matikan di Frappe sebelum pindah. Notification aktif untuk DocType User juga membuat
  login 501 (S-AUTH-09).
- Email keluar hanya lewat SMTP biasa. Email masuk, Frappe Mail, dan akun ber-OAuth ditolak saat disimpan. Salinan ke folder
  Sent tidak dibuat (S-DOC-25).
- Email dikirim oleh `karat worker` (atau `karat dev`). Tanpa worker yang hidup, email lupa sandi tidak pernah keluar (DEV-71).
- Tautan di email memakai `host_name` dari config site. Isi `host_name`, terutama bila site dibuka lewat port selain 80 atau 443.
- Server SMTP harus punya sertifikat yang sah; tidak ada opsi untuk melewatinya (DEV-70).

### 5.4 Pekerjaan terjadwal

`karat schedule` tidak menjalankan 29 dari 42 job bawaan Frappe (S-JOB-01). Yang paling terasa:

- Log Settings: tabel log tidak dipangkas sendiri, jadi pantau ukurannya.
- Auto Repeat, Notification berjadwal, dan ringkasan email tidak berjalan.
- Tidak ada pemberitahuan versi baru (S-JOB-02).

Reminder dikirim (`send_reminders`).

### 5.5 Memasang dan mengoperasikan

- **Versi.** Karat hanya cocok dengan Frappe v16.63.1. Site dari versi lain harus dinaikkan dengan `bench migrate` di Frappe
  v16.63.1 lebih dulu; `karat migrate` tidak menjalankan patch Python (S-CLI-02).
- **App.** Site yang memasang app di luar binary tidak dilayani sama sekali dan menjawab 503 (DEV-72). `karat migrate`
  menolaknya juga (S-CLI-03).
- **Website Theme.** Site dengan tema selain `Standard` ditolak saat migrate (S-CLI-05).
- **MariaDB.** Koneksi TLS belum ada. Karat menolak menyambung bila `db_ssl_ca`, `db_ssl_cert`, atau `db_ssl_key` terisi
  (S-MISC-07).
- **Config.** `monitor`, `enable_frappe_logger`, dan `read_from_replica` membuat semua request dijawab 501. Hapus ketiganya
  (S-HTTP-13).
- **Frappe Cloud.** Config `fc_*` atau `pilot_*` membuat Desk menjawab 501, begitu juga telemetri Pulse. Hapus dari config
  (S-BOOT-29).
- **Pasang ulang.** `install-app frappe --force` ditolak. Restore backup yang daftar app-nya tidak memuat `frappe` gagal sesudah
  impor, dan site itu tidak dilayani (S-CLI-07).
- **Layanan sistem.** Unit systemd dan konfigurasi nginx ditulis sendiri.
- **Migrate gagal.** Site hanya bisa dibaca dan job-nya berhenti sampai operator mengulang migrate atau menjalankan perintah
  restore yang dicetak (DEV-74).
- **App yang dilepas paksa.** Sesudah `remove-from-installed-apps`, dokumen DocType yang tertinggal masih bisa dibaca (DEV-93).
- **Bundle Desk.** Rilis pertama tidak membawanya. Sejak M7 `scripts/build-desk-bundle.sh` membuatnya dengan Node saja, tanpa
  bench (README).

### 5.6 Batas satu proses

- SQL report dihentikan sesudah 120 detik, atau sesudah `http_timeout` site (DEV-67).
- Ukuran dan kedalaman masukan dibatasi (DEV-82, DEV-83), dan simpan yang saling memicu berhenti di 24 tingkat (DEV-80).
- Memori proses tidak turun kembali sesudah report yang sangat besar. Sediakan ruang untuk puncaknya, atau batasi
  baris report.
- Pool DB bawaan 16 per site. Sejak M7 koneksi diam ditutup sesudah 10 detik dan koneksi yang ditolak MariaDB dicoba lagi
  (DEV-123).

## 6. Stempel penutupan

- HEAD kode akhir M6: `9e827387`. Commit stempel: `5c78f98b`, yang hanya mengubah `docs/`, `CHANGELOG.md`, dan `CLAUDE.md`.
  Kedua commit itu ada di riwayat kerja, bukan di riwayat repo ini.
- `scripts/check-m6-docs.sh` membaca dokumen penutupan pada commit stempel. Di repo ini skrip itu tidak memeriksa apa pun, karena
  riwayat kerja M6 tidak dimuat.
