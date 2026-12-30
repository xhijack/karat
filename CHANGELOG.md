# Changelog

## Unreleased

### M0
- Workspace Cargo 14 crate, `karat serve` menjawab `/api/method/ping` (FR-CLI-1, sebagian).
- Upstream dipatok ke frappe v16.63.1 (`scripts/fetch-upstream.sh`, UPSTREAM.md).
- Oracle docker compose + app `karat_fixtures`.
- Kerangka `karat-difftest`: memuat skenario YAML, melaporkan pending.
- `karat serve`: log JSON dengan satu span per request (NFR-4), berhenti rapi pada SIGINT/SIGTERM (NFR-3).
- Playwright: skenario slice Desk M1 dan perekam HAR; `scripts/har-to-contract.py`.
- Oracle hidup (`make oracle-up`, idempoten), `fixtures/snapshot.sql.gz`, `docs/desk-contract.md`
  dari HAR (208 request, 18 endpoint backend, socket.io). Slice Desk M1 lulus terhadap oracle.

### M7 (pengerasan; dimulai 29 Desember 2026)

Keputusan: [docs/m7/decisions.md](docs/m7/decisions.md).

- **NFR-8**: satu proses dengan banyak site tidak lagi menjawab 500 bila MariaDB mencapai batas koneksinya. Koneksi diam
  ditutup sesudah 10 detik, dan koneksi yang ditolak dicoba lagi (K-M7-2, DEV-123).
- **FR-DESK**: isian yang sedang diketik di rupa Grafit bercincin lembut di keempat sisinya (K-M7-3).
- **FR-DESK**: halaman Flow Tool dan Flow Agent terbuka tanpa galat (`unavailable_tools`, K-M7-4).
- **FR-DESK**: bentuk baru untuk kedua rupa: tab dokumen seperti map arsip, sudut lebih bulat, isian lebih lega (K-M7-6).
- **FR-DESK**: tombol dan saringan daftar 32 px, isian dan tombol dialog 36 px, dari 28 dan 32 px (K-M7-7).
- **FR-CLI-15**: berkas Desk dibangun dari source Frappe dengan Node saja, tanpa bench (`scripts/build-desk-bundle.sh`, K-M7-8).
- **FR-JOB-3**: daftar dan form RQ Job dan RQ Worker, hapus dan hentikan pekerjaan, dan Remove Failed Jobs (K-M7-5, DEV-124).

### M6 (mandiri tanpa oracle; selesai 29 Desember 2026, ditutup atas permintaan user, K-M6-148)

Karat kini membuat site, memasang app Rust, memigrasikan, dan melayani Desk tanpa Python dan Node di server. Di akhir
M6, DocType bawaan yang dibutuhkan untuk memakai Desk sehari-hari ikut di-port. Run penutupan untuk kode akhir `9e827387`, lulus berturut-turut:
`20261229T032702Z` (3.192 dtk), `20261229T042026Z` (3.099 dtk), dan `20261229T051214Z` (3.082 dtk). Bench resmi:
`s22-20261228T125613Z`, NFR-2 lulus (T6 1,52x). NFR-8 dengan 100 site: 3.096 rps bergiliran, 0 jawaban salah, 410 koneksi DB, dengan
`max_connections` 1.000; dengan 400 satu site yang ramai dijawab 500 (K-M6-149).

Laporan: [docs/m6/laporan.md](docs/m6/laporan.md). Bukti per FR:
[docs/m6/acceptance-map.md](docs/m6/acceptance-map.md) bagian 3. M6 dan awal M7 diterbitkan sebagai satu commit; hash commit
lain yang disebut di dokumen berasal dari riwayat kerja. Yang pindah ke M7, termasuk FR-SDK-4 dan FR-CLI-14, tercatat di E-29
([docs/spec-errata.md](docs/spec-errata.md)).

App dan project:

- **FR-SDK-1, FR-SDK-3**: satu crate Rust mendaftarkan modul, DocType, controller, hook, job, report, dan patch lewat
  `karat::app!`, dan method lewat `#[karat::whitelist]`. Contohnya `examples/karat_demo`. Hook yang belum dijalankan Karat
  membuat app ditolak saat start.
- **FR-SDK-2**: berkas DocType JSON dari Frappe dipakai tanpa diubah. Controller Python-nya tidak ikut dan harus ditulis
  dalam Rust.
- **FR-CLI-6, FR-CLI-7**: `karat new` membuat project dan `karat new-app` menambahkan app ke dalamnya. App baru aktif
  sesudah binary project dibangun ulang dan app dipasang dengan `karat install-app` (DEV-90).
- **FR-CLI-8**: `install-app`, `uninstall-app`, `list-apps`, dan `remove-from-installed-apps` bekerja per site.
  `uninstall-app` membuat backup baru lebih dulu, kecuali dengan `--no-backup`. Site yang memasang app di luar binary tidak
  dilayani (DEV-72, DEV-73, DEV-88, DEV-93).

Site dan rilis:

- **FR-CLI-2**: `karat new-site` membuat site yang skemanya sama dengan `bench new-site`, lalu setup wizard di Desk
  menyelesaikannya. Site berisi frappe saja lolos `bench migrate` tanpa perubahan skema. Memasang `frappe` di atas database
  yang sudah berisi data belum bisa (S-CLI-07).
- **FR-CLI-3, FR-SDK-5**: `karat migrate` menyinkronkan DocType dan menjalankan patch. Patch app adalah fungsi Rust yang
  dicatat di Patch Log. Patch Python yang belum tercatat menghentikan perintah sebelum ada data yang diubah (S-CLI-02,
  DEV-75).
- **FR-CLI-11, FR-CLI-12**: `karat migrate --all-sites` menutup, mem-backup, memigrasikan, dan membuka lagi setiap site. Site
  yang gagal tidak menghentikan site berikutnya. Sampai dimigrasikan, site yang versinya tertinggal dari binary dilayani
  baca-saja (DEV-74).
- **FR-CLI-4, FR-CLI-13**: `karat doctor` melaporkan isi site yang tidak didukung dengan kode `DR-*`. Kode keluarnya 3 bila
  ada temuan kelas `UNSUPPORTED`, `PERMANENT`, atau `M7`, dan 1 bila site atau salah satu cek tidak bisa dibaca.
  `karat execute` menjalankan fungsi yang terdaftar di binary, tanpa ekspresi Python (DEV-63). `karat db-console` membuka
  klien MariaDB.
- **FR-CLI-15**: bundle Desk disematkan ke binary lewat fitur `desk-bundle` dan `KARAT_DESK_BUNDLE` (DEV-64). Project hasil
  `karat new` menyalakan fitur itu dari bawaan. Rilis pertama Karat akan dibagikan tanpa bundle; README project
  menjelaskan cara membuatnya dari bench sendiri (K-M6-114).

Desk dan email:

- **FR-DESK-10**: System Manager membuat dan mengubah DocType dari Desk, termasuk tabel dan kolomnya di database (DEV-78,
  DEV-79). DocType dengan halaman web (`has_web_view`) dan penulisan berkas app lewat `developer_mode` ditolak (S-DOC-23).
- **FR-DESK-11**: Workflow berjalan dengan state, transisi, dan aksi dari form maupun massal dari list (DEV-68, DEV-95,
  DEV-101). `condition` transisi dan email workflow belum di-port (S-DOC-24). Transition Tasks berupa webhook, hook app, atau
  tugas asinkron juga belum (S-DOC-27).
- **FR-DESK-12**: SQL Query Report dan Script Report yang ditulis dalam Rust berjalan di Desk, dengan ekspor CSV (DEV-67,
  DEV-81). Dari report bawaan frappe, yang di-port adalah ToDo dan Permitted Documents For User. Custom Report dan Prepared
  Report belum (S-DESK-12, S-DESK-14). List (Report view) dan Query Report bisa diekspor ke
  Excel (DEV-103).
- **FR-DESK-13**: dokumen dicetak sebagai HTML lewat `/printview` dengan Print Format, Letter Head, Print Settings, dan Print
  Style (DEV-66, DEV-99). Template buatan user hanya dilayani untuk bentuk yang terbukti sama dengan Jinja2; bentuk
  lain dijawab 501 (S-DESK-10). PDF, raw printing, dan Print Format Builder ada di M7 (S-DESK-11).
- **FR-JOB-4**: Email Queue mengirim lewat SMTP dari Email Account (DEV-69, DEV-70, DEV-71, DEV-94, DEV-96). Yang
  dikirim adalah email lupa sandi, selamat datang, tautan login, pendaftaran, Security Alert, Notification Log, dan backup.
  Email lupa sandi dan selamat datang bisa memakai Email Template dari System Settings, dan tautan berhenti berlangganan
  berfungsi. Email masuk dan akun OAuth ada di M7 (S-DOC-25), begitu juga template dengan sintaks Jinja yang belum didukung
  (S-DOC-26, S-DOC-28). Penulis email Desk juga berfungsi (DEV-117).
- **Bahasa**: bahasa selain Inggris bisa dipilih, tetapi teksnya tetap Inggris kecuali Translation buatan site
  (S-DESK-07, K-M6-116).

Gelombang 5 (K-M6-115), DocType bawaan yang "di-port saat dibutuhkan" (`SPEC.md:406`). Method yang di-port keluar dari
"Rincian E-29" di `docs/spec-errata.md`.

- S31: aksi massal Workflow tidak diulang sesudah worker mati (DEV-47); satu site yang rusak tidak menghentikan `dev`, `worker`, dan
  `schedule` untuk site lain; dialog 501 berbahasa Inggris; peringatan `host_name` untuk tautan email; `karat doctor` melaporkan field HTML
  ber-Jinja (DR-PR-04).
- S32: Event, tampilan kalender dan gantt, Calendar View, Note, Reminder (`send_reminders`), dan DocType custom "Is Tree" (nested set dan
  tampilan pohon). Sinkron Google Calendar dijawab 501.
- S33: papan Kanban, layout list tersimpan, List Settings, menu Links, hapus beserta perujuknya (di atas 50 dokumen lewat job), kartu
  pratinjau, galeri lampiran, pencarian isi dokumen, dan pulihkan dari Deleted Document.
- S34: Number Card, Dashboard Chart, Dashboard, Custom HTML Block, Module Onboarding, dan Form Tour bisa dibuat dan diubah dari Desk; app
  yang membawa kartu, chart, atau dashboard bisa dipasang. Izinnya di DEV-106 dan DEV-107; tawaran papan Insights
  tidak dikirim (DEV-105).
- S35: editor Workspace: buat, ubah, susun ulang, ganti nama, dan hapus halaman, setelan akses, dan susunan pribadi (Custom Workspace).
  Ganti nama lewat Karat baru untuk Workspace.
- S36: Address, Address Template, vCard dan undangan User dari Contact, Document Naming Settings, Role Profile, Module Profile, Custom Role,
  Role Permission for Page and Report, Client Script, Translation, Language, Country, Currency, Log Settings, Domain Settings, Notification
  Type, Email Group, dan DocType setelan kecil lain. Seri ganda: DEV-112. User Type masih 501.
- S37: ekspor Excel untuk list (Report view) dan Query Report: penulis XLSX port sebagian xlsxwriter, isi HTML lewat port markdownify
  (FR-DESK-4, FR-DESK-12). Beda kecil: DEV-103. Ekspor latar belakang tetap 501.
- S38: penulis email Desk: New Email, Reply, Reply All, Forward, Undo, Relink, Mark as Spam, dan Move To Trash, dengan saran penerima, Email
  Template, tanda tangan, dan lampiran (DEV-117). Cetakan PDF sebagai lampiran masih 501.

Perbaikan dari uji manual user:

- Workspace Flow terbuka untuk System Manager dan user lain: hook izin `frappe/flow/permissions.py` di-port, jadi tiap user hanya melihat
  Flow Session, Flow Run, dan Flow Agent Memory miliknya sendiri (K-M6-124).
- Logo, ikon tab, dan nama app bawaan site baru adalah Karat (DEV-118, K-M6-125). README menjelaskan cara memasang Karat.
- System Settings, Notification Settings, dan tab Global Search di dialog setelan DocType terbuka tanpa galat: enam method yang dipanggil
  Desk sendiri saat layar itu dibuka di-port, termasuk daftar zona waktu dan pengaturan field Global Search (K-M6-126).
- System Health Report terbuka: job latar, worker, scheduler, email, galat, ukuran database dan berkas, cache, dan user (DEV-119, K-M6-128).
- Desk, login, dan halaman akun memakai tema Karat dengan font Karat Sans, terang dan gelap. Ada dua rupa: Graphite (bawaan) dan
  White Paper. Tiap user memilih di Switch Theme; bawaan site diatur dengan `karat --site <site> set-config karat_theme paper`,
  dan `0` mengembalikan tampilan Frappe (DEV-120, DEV-122, K-M6-129, K-M6-131, K-M6-132,
  [docs/design-system.md](docs/design-system.md)).
- Menu Studio tidak tampil lagi, karena editornya tidak ada di Karat (DEV-121, K-M6-130).
- Pesan, log, dan bantuan CLI Karat berbahasa Inggris, begitu juga nama dan komentar di kodenya (K-M6-135).
- Sambungan realtime Desk tidak lagi sesekali putus lalu tersambung ulang saat halaman dibuka di server yang sibuk
  (K-M6-141).

Lainnya:

- **Controller inti (`SPEC.md:412`)**: DocType, Module Def, Workflow dan turunannya, Report, Print Format, Email Queue, Email
  Account, dan Patch Log di-port. DocType bawaan lain di-port saat dibutuhkan (E-24).
- **Q1**: Server Script tidak dijalankan, permanen ([ADR 0010](docs/adr/0010-server-script.md), K-M6-109).
- **NFR-8**: `scripts/nfr8.sh` mengukur satu proses yang melayani banyak site. Dengan 10 site tidak ada jawaban yang salah
  atau tertukar (`20261226T070642Z`). Dengan 100 site juga tidak, asalkan `max_connections` MariaDB cukup (K-M6-149). Gerbangnya ada
  di M7.

Registri stub: 72 baris (D-4 62, D-4+diam 6, diam 4), dari 66 di M5. Dihapus 13: S-AUTH-13, S-AUTH-15,
S-BOOT-14, S-BOOT-16, S-BOOT-27, S-DESK-04, S-HTTP-05, S-JOB-03, S-META-05, S-META-08, S-META-10, S-MISC-01, S-PERM-02. Baru
19: S-CLI-02..07, S-DESK-10..14, S-DOC-23..28, S-MISC-06, S-MISC-07. Deviasi baru: DEV-59..75, DEV-77..88, DEV-90..122; DEV-21
dihapus. `docs/deviations.md` berisi 117 baris saat M6 ditutup.

Errata baru: E-24..E-27 dan E-29; E-28 tidak dipakai. Kelimanya diterima user 29 Desember 2026
(K-M6-148). ADR baru: 0010 dan
[0011](docs/adr/0011-titik-henti-m6-di-g2.md) (titik henti di G2; user memilih melanjutkan, K-M6-62). ADR 0005 (versi
`ammonia`) dan ADR 0009 (oracle sandbox) mendapat adendum.

Infrastruktur dan alat uji M6:

- Crate baru: `karat` (`crates/karat-sdk/karat`, dipakai penulis app), `karat-upstream` (data Frappe yang dipatok,
  ber-manifest sha256), dan `karat-email`. Dependency baru: `lettre`, `nix`, `html5ever`, `syn`, `quote`, dan
  `proc-macro2`, serta `tokio-rustls` hanya untuk uji (`docs/deps.md`).
- Acceptance: `scripts/m6-acceptance{1,3,5,6}.sh`, `scripts/appcycle.sh`, dan `scripts/demo-parity.sh`. App ujinya
  `examples/karat_demo` dengan kembaran Python di `oracle/oe-apps/karat_demo`, dan `examples/karat_release_probe`.
- CI: gerbang `KARAT_MILESTONE=M6` dengan anggaran 3.300 detik, skenario yang dijalankan di oracle sandbox, `ci.sh nightly`
  dengan `scripts/migrate-parity.sh`, dan `scripts/check-m6-docs.sh`.
- E2E: delapan spec fitur bertanda `@M6` dan satu spec sapuan (`e2e/tests/desk-sweep-m6.spec.ts`).

### M5 (kustomisasi dan kolaborasi; selesai 20 Des 2026, menunggu keputusan user U8 b-d, E-22, Q1)

Gelombang 1–4 (S1–S25, plus lajur perbaikan review G1-fix sampai G3-fix-*) dan gerbang G1–G3 selesai; Gerbang 4
berstatus PARTIAL (`f351af9`, K-M5-66: gladi resik `KARAT_MILESTONE=M5 scripts/ci.sh full` W7b
`20261219T163102Z` 2.693 dtk, di dalam anggaran 55 menit K-M5-60, tetapi oracle vs Karat GAGAL oleh G4-A/B/C).
Gelombang 5: G4-fix-h (harness dan CI), G4-fix-u (akun dan Desk), G4-fix-j (website, core, CLI), S26a (dokumen
penutupan), gladi ulang G4, lalu S26b (bawaan `KARAT_MILESTONE` M5, bench resmi, tiga run penutupan, commit stempel).
Status penutupan: gerbang CI bawaan M5 sejak S26b (`a4161cc`); tiga run `KARAT_MILESTONE=M5 scripts/ci.sh full`
berturut-turut untuk HEAD kode akhir `98db3a4` lulus (`20261220T092501Z` 2.873 dtk, `20261220T101419Z` 2.829 dtk, `20261220T110252Z` 2.837 dtk; `target/ci/history.tsv`), lalu
commit stempel yang hanya menyentuh `docs/`, `CHANGELOG.md`, dan `CLAUDE.md`, dan `scripts/ci.sh rust` untuk HEAD
akhir (M5-D23 c). Bench resmi NFR-2 M5 `s26-20261220T083204Z` lulus menurut E-20 (`docs/bench.md` 11.8).
Laporan: [docs/m5/report.md](docs/m5/report.md) (final). Keputusan dan kontrak:
[docs/m5/decisions.md](docs/m5/decisions.md), [docs/m5/interfaces.md](docs/m5/interfaces.md); rencana
[docs/m5/plan.md](docs/m5/plan.md) (revisi 1 diterima, K-M5-1). Rentang commit M5: `git log 9f123c9..HEAD`. Kolom
"Commit" berisi contoh; daftar lengkap `git log 9f123c9..HEAD --grep <FR>`.

| FR | Status M5 | Commit (contoh) |
| --- | --- | --- |
| FR-DESK-7 | Timeline dan docinfo: DocShare, `frappe.share`, ToDo dan `assign_to` (S14), Notification Log, follow, Comment `Ported` penuh dengan mention, port markdown2 2.5.5 (tautan inline dan gambar ditambah G4-fix-j, K-M5-63 a), Tag (`add_tag`, `get_tagged_docs` tersaring izin DEV-50), Like, `get_docinfo` lengkap, `get_next` (fail-safe DEV-45 diperluas), View Log `deferred_insert` di mode baca-saja (G4-fix-u). Acceptance 4 lewat E-22 (tag di sidebar dan list view, U8 a) | `b8872f4`, `d7b0612`, `3bfafda`, `2cd08e1` |
| FR-DESK-8 | Customize Form, Custom Field, Property Setter `Ported` dengan DDL langsung (S16), validasi DocType 31 pemeriksaan (S13), izin write Customize Form per langkah (DEV-48), `rename_fieldname` fail-safe (DEV-49); acceptance 1 (`desk-customize`, `desk-custom-field`) | `1143416`, `881234e`, `6847edc`, `1dd339d` |
| FR-DESK-9 | User, Role, Has Role, Contact, impersonate (S17), Custom DocPerm dan Permission Manager tulis (S15), User Permission, akun dan password, `/update-password` (S18), `get_open_count`, invalidasi cache lintas proses (DEV-55); acceptance 2 (`desk-user-role`, `desk-my-settings`) | `3d84124`, `fcba1f0`, `8dcd834`, `2655311` |
| FR-DB-8 | Schema sync: `type_map` MariaDB, `DBTable.validate`/`alter`, `describe`, `updatedb`, `trim_table`, index dan unique, golden `get_definition` dari oracle (S12); DDL hanya di `sql_ddl` (uji grep) | `163ac7a`, `0cc928b`, `d678503`, `19171ec` |
| FR-JOB-1 | `enqueue` ke antrean Redis nyata (`short`/`default`/`long`, timeout, dedup `job_id`, `enqueue_after_commit`; kontrak J0 S5), `update_global_search` nyata, Submission Queue dan `queue_in_background`; DEV-29 menyempit ke callback `after_commit` in-process | `76d6d30`, `dd4fb9d`, `b58bda6`, `1f991d5` |
| FR-JOB-2 | Worker at-least-once dengan lease visibility timeout (DEV-47), kegagalan ke Error Log, jembatan `jobs_bridge` `karat-http` | `3f63665`, `6745337`, `5f60e8a` |
| FR-JOB-3 | Scheduler `scheduler_events` dan Scheduled Job Type: port croniter 6.0.0, `get_next_execution`, controller Scheduled Job Type `Ported`, Scheduled Job Log, lease pemimpin Redis per site (DEV-53), `CroniterBadDateError` (DEV-52, DEV-56); acceptance 3 (dua proses scheduler) | `fc0b2cf`, `4d645fe`, `f5bc519`, `3ad86f3` |
| FR-AUTH-6 | Fieldtype Password: `get_password`, `frappe.client.get_password`, `update_password`, token Fernet key lain (417); kebijakan password di atas port zxcvbn-python 4.5.0 (`karat-zxcvbn`) | `1051386`, `addb6c3`, `c881f0f`, `f831a20` |
| FR-AUTH-7 | `LoginAttemptTracker` per IP dan per user mengikuti System Settings, `@rate_limit`, `send_login_link`; request pertama sesudah cache kosong tidak sebagai Administrator (ADR 0008, DEV-54) | `225712f`, `93ee19c`, `37b811b`, `a72d6de` |
| FR-CLI-1 | `karat worker` dan `karat schedule` ditarik ke M5 (U7): worker terpisah seperti `bench worker`, WARN `karat serve` tanpa heartbeat worker | `8764c24`, `cbaa075`, `f2f2e94` |
| FR-CLI-5 | `karat dev`: web, worker, dan scheduler dalam satu proses; dasar uji acceptance 3 dua proses | `f2f2e94`, `471b30e`, `574830d` |
| FR-CLI-9 | `karat backup`, `restore`, `partial-restore` dengan format dan penamaan bench (gzip dua member, biner client MariaDB, DEV-51), mode baca-saja; acceptance 5 dua arah (`scripts/acceptance5.sh`, tahap CI `backup-rt`) | `bffb207`, `4984408`, `b4b12a4`, `817266a` |
| FR-CLI-10 | Perintah admin site `set-admin-password`, `add-system-manager`, `set-config` (DEV-57), `clear-cache`, `scheduler enable`/`disable`, `set-maintenance-mode`, `drop-site`, `version`, halaman `/backups` | `45ef2d7`, `5cd0a37`, `8ced768` |
| Controller inti kelompok M5 (`SPEC.md:411`) | 14 controller SPEC (User, Role, Has Role, Custom DocPerm, User Permission, DocShare, Custom Field, Property Setter, Customize Form, Comment, ToDo, Tag, Error Log, Scheduled Job Type) di-port, ditambah promosi M5-D17 (antara lain Contact sempit, Notification Log, Scheduled Job Log, Submission Queue S-DOC-18, System Settings dan Website Settings bagian M5; laporan bagian 9) | lihat FR di atas |

Stub M5: 12 baris dihapus (S-AUTH-03, S-AUTH-10, S-BOOT-18, S-DOC-15, S-DOC-18, S-DOC-19, S-HTTP-12, S-META-02,
S-META-09, S-MISC-04, S-QUERY-05, S-WWW-09), 11 baris baru (S-CLI-01, S-DESK-08, S-DESK-09, S-DOC-21, S-DOC-22,
S-HTTP-24, S-JOB-01..03, S-META-10, S-WWW-13); registri 66 baris (D-4 62, diam 1, D-4+diam 3) tanpa token ≤ M5 dan
tanpa pelanggaran aturan 7b (`KARAT_STUB_GATE=M5`). Pengecualian biaya bernama: 10 aktif (4 di-port S23: S-DOC-15,
S-META-09, S-QUERY-05, S-WWW-09), termasuk S-DOC-21 (hapus User, disetujui user K-M5-42). Deviasi baru: DEV-46..DEV-58;
berubah: DEV-14, DEV-29 (menyempit, M5-D9 a), DEV-37, DEV-45 (diperluas `get_next`). Errata baru: E-22 (acceptance 4,
U8 a; usulan, menunggu putusan final user). ADR baru: 0007 (open source MIT), 0008 (DEV-54), 0009 (oracle kedua O6,
opsi C: anggaran gerbang M5 55 menit); ADR 0003 diperluas K-M5-52 dan K-M5-70 (D-4 sebelum commit tengah).
Angka akhir sesudah G4-fix-j, gelombang 5b, dan gladi ulang G4 tidak berubah: tidak ada baris stub atau DEV yang
ditambah atau dihapus (teks S-WWW-13, S-DESK-09, S-DOC-20, S-DOC-08, dan DEV-57 diperbarui; ADR 0003 "Perluasan
K-M5-70" memuat jalur simpan User K-M5-84), tidak ada errata baru selain E-22. Gelombang 5b: tulisan sampingan simpan
User diperiksa sebelum titik commit pertama (K-M5-84), regex redirect VW-1..VW-3 dan nilai Int/Check di luar i64
pada jalur baca Single D-4 S-DOC-20 (K-M5-82 d, K-M5-85, K-M5-86), `set-config -p` dict berkunci non-str fail-closed
(K-M5-87, DEV-57), `settle` Contact di `write/user/self_settings` (G4-C, K-M5-82 b), batas waktu keras tahap latar
`ci.sh` dan run `tidak-sah` untuk `DIFFTEST_ORACLE_CACHE_CLEAR=0` (K-M5-82 c), keabsahan siklus M5d bench (K-M5-88).

Infrastruktur dan alat uji M5:
- Fixture v5 (U1): 7 DocType bernama hash (KT Customize, KT Customized, KT Perm Target, KT Timeline, KT Queued Submit,
  dan child-nya), user `user_sysmgr`, `user_follow`, `user_nonotif`, `user_lockout`, role dan Role Profile KT;
  `fixtures/verify-v5.sql` (132 cek), manifest `fixtures/pristine-v5.sums`.
- Harness: oracle sandbox OE (`scripts/oracle-sandbox.sh`), uji bolak-balik skema (`roundtrip.sh`), worker dan
  tunggu job di difftest, penghalang log O5, isolasi opt-in skenario ber-DEV dari dbdiff penuh dan dbdiff skema per
  sisi (K-M5-73), pembersih cache oracle sebelum oracle vs Karat dan penjaga tengah malam (K-M5-74).
- CI: gerbang M5 (`KARAT_MILESTONE=M5`): tahap `rust-db` dan `backup-rt`, binary `ciopt`, optimasi O1–O5, aturan
  registri 7b, `scripts/check-m5-docs.sh`, `scripts/res-lock.sh` (semafor host), `scripts/heavy.sh`; anggaran 55 menit
  (K-M5-60).
- E2E: tag `@M5`, sepuluh spec baru (acceptance 1–4, password, jobs/scheduler, error log), audit method
  `e2e/tests/data/oracle-methods-m5.json` (64 method).
- Dependency baru (`docs/deps.md`): `rpassword` (U6 b), `fancy-regex` (U3/U6 b), crate workspace `karat-zxcvbn`; biner
  eksternal `mariadb-dump`/`mariadb`, `tar`, `gpg` (U6 a). Notice baru (ADR 0006): zxcvbn-python, zxcvbn Dropbox, RQ,
  croniter, pytz, markdown2, python-dateutil, sqlparse, Pygments.
- Repo publik berlisensi MIT (ADR 0007, K-M5-2).

### M4 (Desk untuk user biasa; selesai 13 Des 2026, Gate 2 diputuskan lanjut ke M5)

Semua tahap rencana (S1–S17) dan gerbang G1–G4 selesai; penutupan S18 (S18a dokumen dan CI, S18b bench resmi dan tiga
run CI). Gerbang CI bawaan kini M4 (`scripts/ci.sh`: aturan registri 7–9, H5 `GAGAL D4-LOG`, H9 dua proses, semua spec
termasuk `@M4` bergerbang; `scripts/check-m4-docs.sh` di tahap `rust`). Gladi resik `KARAT_MILESTONE=M4 scripts/ci.sh
full` lulus untuk `65affbf` (`20261212T195456Z`, 41,5 menit); tiga run penutupan untuk HEAD kode akhir:
HEAD kode akhir `ede91dd`, `20261213T062100Z`, `20261213T070415Z`, `20261213T074624Z` (`target/ci/history.tsv`). Laporan penutupan dan Gate 2:
`docs/m4/report.md` (status acceptance 3 "lulus" sesudah keputusan user di Gate 2 13 Des 2026, bagian 14; sebelumnya
"lulus bersyarat E-15, E-21, dan U4a/U4b", K-G4-5). Keputusan dan kontrak:
[docs/m4/decisions.md](docs/m4/decisions.md), [docs/m4/interfaces.md](docs/m4/interfaces.md). Rentang commit M4:
`git log 2db826c..HEAD` (rencana diterima di `988e013`). Kolom "Commit" berisi contoh; daftar lengkap
`git log 988e013..HEAD --grep <FR>`.

| FR | Status M4 | Commit (contoh) |
| --- | --- | --- |
| FR-DESK-1 | `/login` dan `/desk` untuk semua user: boot non-Administrator nyata (rekaman S-BOOT-01..13 dihapus saat N5), boot web, `SessionBootFailed`, website minimum (`NotFoundPage`, `NotPermittedPage`, `ErrorPage`, halaman `message`, `/me`, `web_logout`, `TemplatePage` sempit; path lain D-4 S-WWW-12 per bagian: `/update-password` M5, print view M6, `/qrcode`/`/third_party_apps`/`/complete_signup` M7, sisanya permanen, review G4 A-2, U3/E-21, DEV-31, DEV-32), Website User `/desk` HTML | `c4d1eb2`, `ab6a83d`, `97a0cb9`, `6f30820` |
| FR-DESK-2 | Boot payload lengkap untuk user biasa: hook izin Desk tujuh DocType, `NavCtx`/DeskViews, widget workspace Number Card, Dashboard Chart, Dashboard Settings (K-a), Notification Settings untuk user baru; nol error console di E2E kedua target | `6c48a22`, `ddf0b97`, `d0d6ece`, `5308f63` |
| FR-DESK-3 | Form dan docinfo: `get_docinfo`, Comment non-`Comment` lewat `add_comments`, hook izin Comment, `get_user_info_for_viewers`, `get_submitted_linked_docs`, `cancel_all_linked_docs`, submit/cancel `KT Submittable` sebagai `user_limited` | `6afb2b3`, `9d9118a`, `7860202`, `0e4f059` |
| FR-DESK-4 | List dan Report Builder: `reportview` sisa cabang, `_link_titles`, hitungan group-by sidebar, aksi massal (`delete_items` > 10, `submit_cancel_or_update_docs`, DEV-29 diperluas, Error Log DEV-37), ekspor CSV (`export_query`; Excel S-DESK-03 U4b), controller Report sempit (Report Builder non-standar), masker field ber-mask menurut kolom sumber juga untuk alias, agregat, dan `*` di semua jalur list/report (DEV-45, K-G4-1, review G4 D-1) | `77ecfea`, `bd89f4f`, `d3fd353`, `100a1fd` |
| FR-DESK-5 | `search_link`/`search_widget` penuh (relevansi, `relevance_sorter`, query kustom terdaftar; S-DESK-02 untuk query lain) dan `frappe.client.validate_link_and_fetch` (E-16) | `bd89f4f`, `c0bf525`, `a9d5fc1`, `25082b6` |
| FR-DESK-6 | Desktop, workspace, sidebar (`Sidebar`/`Custom Sidebar`/layer), dock, shell, Custom Icon (E-17, DEV-43) | `a025a7c`, `ddf0b97`, `d0d6ece`, `5308f63` |
| FR-API-6 | `/files/**` dan `/private/files/**` dengan cek izin (tiruan X-Accel nginx, tabel `mimetypes` dari oracle dengan uji drift, Access Log `deferred_insert`), aset `node_modules` daftar izin (DEV-39); berkas privat hanya untuk `file_url` persis (DEV-42) | `8a39b61`, `a08b680`, `c25ef9f`, `a957f30` |
| FR-API-7 | `upload_file` multipart (parser gaya Werkzeug tanpa crate, batas 1.000 bagian dan 413 nginx 50 MiB), controller File `Ported` (`FsUndo` tiga cabang `on_rollback`, hapus berkas sesudah commit, DEV-44), gambar lewat crate `image` (DEV-35), pemindai PDF (fail-closed dan linear, review G4 B-1/B-2) dan ZIP (DEV-36), `File.optimize_file` lewat `run_doc_method` dan tombol Optimize form File (review G4 A-1), Comment `Attachment`/`Attachment Removed` | `c25ef9f`, `9d9118a`, `b02d76c`, `6f30820` |
| FR-API-8 | Endpoint wajib-POST menolak GET untuk himpunan E-19 (`logout`, `web_logout`, `upload_file`, `send_login_link`, `reset_password`, `update_password`); POST `send_login_link` D-4 S-AUTH-15 | `6785115`, `7e0a3ca`, `bdad223`, `ab6a83d` |
| FR-RT-1..4 | `/socket.io` (socketioxide) dengan autentikasi `sid`, room dan event upstream (`doc_update`, `list_update`, `docinfo_update`, `doc_viewers` per proses DEV-33, Flow DEV-34), `publish_realtime` sekarang dan sesudah commit (flush per commit), bridge Redis pub/sub antar-proses (uji dua proses `crates/karat-realtime/tests/two_process.rs`, spec `desk-realtime-two` di port 8021/8023), method HTTP `frappe.realtime.has_permission`/`get_user_info` (DEV-41) | `ed23448`, `17f7b2d`, `4b76aac`, `9284c3d`, `7f536a0`, `0127c2a` |
| Controller File (`SPEC.md:410`) | `Ported` di `karat-doc/src/file/*` beserta hook izin File (`get_permission_query_conditions`, lampiran berlingkup) | lihat FR-API-6/7 |
| NFR-2 | `scripts/bench.sh` (oha terpatok, O/K/O/K/O/K, akuntansi CPU, memori M1–M4); jalur panas B5, B7, B8, B9, B11 (S17); putusan resmi `docs/bench.md` bagian 10 (bench S18b `s18-20261212T225000Z`): throughput list baca-saja ≥ 3× (T1 c = 8 6,01×, T2/T4/T5 5,8–6,8×), p99 getdoc lulus (T7 c = 1 18,56 vs 43,78 ms), memori idle 103,3 MB lulus, T3 1,71× dan T6 1,52× di bawah 3×; usulan E-20 untuk T3 dan T6 | `8e20f49`, `1a010b2`, `bec157b`, `b81ac89` |

Stub M4: 28 baris dihapus (S-BOOT-01..13, S-BOOT-22, S-BOOT-26, S-DESK-01, S-DOC-09, S-HTTP-03, S-HTTP-04, S-HTTP-08,
S-HTTP-20, S-MISC-02, S-RT-01, S-RT-02, S-WWW-01, S-WWW-04, S-WWW-07, S-WWW-10), 13 baris baru (S-AUTH-15, S-BOOT-27..30,
S-DESK-02..07, S-HTTP-23, S-WWW-12); registri 67 baris tanpa token ≤ M4, setiap baris berjangkar, permanen E-21, atau
pengecualian biaya bernama (13, disetujui Gate 2), dengan kolom "Kelas" (D-4 57, diam 6, D-4+diam 4). Deviasi baru:
DEV-31..37 dan DEV-39..45 (DEV-38 cadangan U6 tidak dipakai); diperluas: DEV-13, DEV-29, DEV-35, DEV-36. Errata baru:
E-16..E-19 dan E-21 (usulan U2), E-20 (usulan NFR-2, K-G4-3); E-14..E-21 diterima user di Gate 2 (13 Des 2026).

Infrastruktur dan alat uji M4:
- Fixture v4 (U1): 21 DocType bernama hash, workspace/sidebar/dock/dashboard KT, berkas site `fixtures/files.tar`,
  `user_perm2`, `user_nosettings`; snapshot v4 sejak G1; `fixtures/verify-v4.sql` (92 cek).
- Harness: multipart dan `fs_check` (H1, H2), pemulihan berkas (H3), klien socket.io polling dan langkah realtime
  `require`/`expect_none`/`forbid` (H4), atribusi log D-4 (H5), ringkasan 5xx `desk/` (H11), penjaga counter dan seed
  oracle hidup, kunci dan jendela oracle (M4-D21), normalizer nama hash seluruhnya angka.
- E2E: tag `@M4`, proses Karat kedua (port 8023, H9), sembilan spec baru, audit method G12 (`oracle_methods.rs`).
- CI: `e2e-karat ‖ difftest` dan `rust ‖ e2e-oracle` paralel (K-G2-10, K-G3-6), process group per tahap, gerbang bawaan
  M4 (S18), `scripts/check-m4-docs.sh`. Perbaikan integrasi G5 (S18b): aturan dbdiff `tabDeleted Document` sempit untuk
  File hasil `optimize_file` (DEV-35), spec `desk-realtime-two` menunggu muatan list pertama, nama baris child
  seluruhnya huruf di JSON tertanam dikenali normalizer, tes `boot_db` ber-cache bootinfo berurutan, item `true`
  `delete_items` bernilai 1 seperti pymysql (skenario reset baru), flake uji runner
  nama hash, `commit-own-test.sh` menghapus
  direktori kerja bawaannya, dokumentasi kunci `history.tsv`.
- Registri: aturan 5 (`Permanen (SPEC.md:73|74|460)`), aturan 7–9 (jangkar, kelas guard, tanpa "dinilai"),
  `todo_registry.rs`, `d4_paths.rs`.
- Dependency baru (`docs/deps.md`): `sha1` dan `md-5` (S1, M4-D6/M4-D9), `image` dan `zip` (S1, U5), `roxmltree`
  (K-G1-2), `flate2` langsung di `karat-doc` (K-G3-1).

### M3 (selesai 10 Desember 2026)

Acceptance M3 lulus di CI lokal (`KARAT_MILESTONE=M3 scripts/ci.sh full`, ADR 0001; gerbang CI kini M3, tahap `rust`
mengekspor `KARAT_STUB_GATE`). Baris `target/ci/history.tsv` HEAD kode akhir: `20261210T072122Z` `0e4b029` (oracle 8s,
rust 99s, audit 2s, e2e-oracle 22s, difftest 1016s dengan `difftest:parallel-p1..p4-{oracle,karat}` dan
`difftest:roundtrip` ok, e2e-karat 58s); run sesudah commit dokumen ini dicatat di laporan penutupan. Suite
`scenarios/write/**` 98 file (tanpa `dbdiff.yaml`): 97 skenario bergerbang M3 lulus 100% oracle vs Karat setelah
pemulihan, respons sama dan dbdiff skenario serta dbdiff penuh kosong (termasuk 10 segmen sebelum reset, L7-04), dua kali
dengan hasil identik; satu skenario berlabel M4 (`write/api/csrf_user_desk`, `/desk` non-Administrator S-BOOT-01) di
luar gerbang. Jalur error per pintu masuk (`write/errors/`, K20); 50 insert paralel `KT Series` (P1) lulus di kedua sisi
dengan pool setara (K18); uji bolak-balik `bench migrate` atas DB Karat; tidak ada stub ber-"Dihapus di" M3
(`KARAT_STUB_GATE=M3`); ADR 0004 diterima (varian D+). Laporan penutupan: `docs/m3/report.md` (K9; ditulis Gerbang 4,
disalin orchestrator). Keputusan dan kontrak: [docs/m3/decisions.md](docs/m3/decisions.md),
[docs/m3/interfaces.md](docs/m3/interfaces.md) (final); errata SPEC E-11..E-15 ([docs/spec-errata.md](docs/spec-errata.md),
`3a302f9`; E-14 dan E-15 menunggu persetujuan user). Commit dihitung dari `git log 5cca9ae..HEAD`. Sesudah gelombang 5
(K25–K27), HEAD kode `ab56efe` LULUS CI penuh (`20261210T205459Z`), dan suite `write/**` 111 file (110 bergerbang M3)
lulus dua kali dengan hasil identik; rincian di butir "Gelombang 5" di bawah. Sesudah gelombang 6 (K28–K31), HEAD kode
`7844168` LULUS CI penuh (`20261211T003031Z`), dan suite `write/**` 121 file (120 bergerbang M3) lulus dua kali dengan
hasil identik; rincian di butir "Gelombang 6".

| FR | Status M3 | Commit |
| --- | --- | --- |
| FR-DOC-1 | `get_doc`, `new_doc` (`ops::new_doc_with`), `insert`, `save`, `submit`, `cancel`, `discard`, `delete`, amend (`validate_amended_from`, "Amendment Not Allowed"), `db_set`, `update_single`; nilai list/dict sebagai nilai kolom (K13); update after submit meng-cast Time klien; `load_from_db` jalur cepat `str | int` tanpa `ORDER BY` (nama int cocok numerik: baris pertama urutan pindai, temuan Gerbang 4). Stub S-DOC-01 dan S-DOC-07 dihapus; controller inti yang belum di-port D-4 (S-DOC-12) | `98d7ca3`, `fe9dad2`, `73a0281`, `1b10670`, `dbb2351`, `b6e682e`, `fa02ff4`, `0e4b029`; skenario `ad8a48d`, `c4f2127`, `0a93790`, `e0b1429`, `5b25221`, `f507ca3` |
| FR-DOC-2 | Dispatcher `run_method`/`hook`/`_return_value`, registri controller ADR 0004 varian D+ (manifest `core_controllers.v16.63.1.json` dengan `init`, `class_attrs`, `properties`, sidik jari; `internal_with`, `DocFlags::internal_use`, controller Comment sempit), 12 handler `doc_events["*"]` no-op bersyarat, urutan hook dibandingkan rekaman oracle | `fe9dad2`, `55566bf`, `bd89d23`, `a3afa7d`, `296bdd1`, `0c8e460` |
| FR-DOC-3 | Mandatory, opsi Data (Email, Name, Phone, URL, IBAN; port validator CPython 3.14), Select, non-negative, panjang (1406), unique (1062: `DuplicateEntryError` 409, `UniqueValidationError` 417), Link dan Dynamic Link (`get_invalid_links`, `CancelledLinkError`), `set_only_once`, transisi `docstatus` (tabel 3x4, M3-D6), `check_if_latest`, sanitasi HTML `_sanitize_content` dan form Guest (K7). Tepi tertunda: S-DOC-13, S-DOC-14, S-DOC-15, S-DOC-16, S-DOC-20 | `c1670c8`, `83ca1c9`, `29f6085`, `f2dd676`, `99a8067`, `fe9dad2`, `2d8d021`, `13583f8`; skenario `b041bbc`, `d50d093`, `c058eba`, `9eccf87`, `5fb0110`, `3c6b795`, `a479ced`, `a950c8e`, `b6f16ed`, `41cd748`, `8eb91d0` |
| FR-DOC-4 | `validate_higher_perm_levels`, `reset_values_if_no_permlevel_access` (referensi = nilai DB untuk dokumen lama, template untuk dokumen baru; E-13), `_restore_masked_fields_from_db`; mask di respons `frappe.client`. Stub S-DOC-02 dihapus | `85ec471`, `bd89d23`, `5ec1b87`; skenario `ce2b0bf` |
| FR-DOC-5 | `fetch_from` (`set_fetch_from_value`, `fetch_if_empty`), default statis, dinamis, per user, dan berbasis field lain (`get_new_doc` dengan `parent_doc`), template baris child | `83ca1c9`, `85ec471`, `c587af4`; skenario `ce2b0bf` |
| FR-DOC-6 | Child table: insert baris baru, hapus baris hilang (`DELETE ... NOT IN`), UPDATE baris lama berfilter induk (DEV-25), `idx` kiriman klien disimpan apa adanya (E-11), `remove` menomori ulang; `__Auth` baris child asing tidak disentuh | `6661958`, `45007f1`, `eb41fa4`, `d8d30e0`, `93747ed`, `a4fee90`, `53e1c48`, `7af9050`; skenario `7b30892` |
| FR-DOC-7 | Semua mode `autoname` (`field:`, `naming_series:`, `format:`, `hash`, `Prompt`, autoincrement, UUID `uuid7` DEV-2, pola `.####`, Document Naming Rule), `InvalidNamingSeriesError`/`InvalidUUIDValue`. Stub S-DOC-03 dihapus | `a5632d4`, `76551f4`; skenario `47c97ed`, `6fb3bee` |
| FR-DOC-8 | `getseries` dengan SQL dan locking upstream (`SELECT ... FOR UPDATE`, UPDATE/INSERT), statement pertama setara oracle, baca di luar transaksi (`karat_db::detached`), uji `getseries` paralel 20 (`naming_db.rs`); pool DB difftest setara oracle (K18). Acceptance 50 insert paralel `KT Series` (P1) lulus Gerbang 4 di kedua sisi: 50/50 oracle dan Karat tanpa nama ganda (CI `20261210T072122Z`, dua run suite `write/` berpemulihan) | `a5632d4`, `bf06f27`, `ee0a47e`, `d30336b`, `9c68534`, `7918d37`, `1061646`, `56905ba`, `3a1747f` |
| FR-DOC-9 | `save_version` dan `get_diff` penuh (child table, amendment, judul Link), `format_value` semua fieldtype yang dicapai diff (corpus golden 2325 kasus). Stub S-DOC-06 dihapus; locale selain en: S-MISC-05. Commit S14 `5ec1b87`/`542df7a` berlabel FR-DOC-9 untuk `savedocs`; isinya dicatat di FR-API-3 | `eb919d6`; skenario `f61bf1b` |
| FR-DOC-10 | `flt`/`cint`/`rounded` sudah di M1 (`karat-doc::num`); M3 menambah koersi nilai di jalur simpan (serializer `get_valid_dict`). Angka di luar i64: S-DOC-20 (M7) | `f2dd676`; skenario `9eccf87` |
| FR-DOC-11 | `delete_doc` lengkap (lock `NOWAIT`, izin, tolak submitted, `on_trash`, cek link statis dan dinamis, Deleted Document, feed Comment), `check_no_back_links_exist` saat cancel, `delete_bulk`; job `delete_dynamic_links` setelah commit (DEV-29). Stub S-DOC-04 dihapus (sisa Link ke DocType virtual ke S-DOC-16) | `1b10670`, `39b216e`, `41d623c`, `3f8455e`, `e641409`; skenario `5b25221` |
| FR-PERM jalur tulis | Izin tulis/submit/cancel/delete dan transisi, cache Redis roles, `user_permissions`, `masked_fields`, `defaults`; `clear_default` menandai request `cache::bypass`; DocShare `write` lewat REST v1 | `85ec471`, `34babe8`, `4387ae3`, `ab85211`, `c87b5c5`, `97dae6a`, `bd89d23`; skenario `ce2b0bf`, `e73c3ed`, `4939e5b`, `427644b` |
| FR-AUTH-6 (sebagian) | Enkripsi Password di jalur simpan (`_save_passwords`, Fernet; E-14, U4), dekripsi tetap dari M2; `ignore_save_passwords` M5. Beberapa pesan commit menyebutnya FR-DOC-10 | `8e20a02`, `f2dd676`, `a4fee90`, `53e1c48`; skenario `87b76f5` |
| FR-API-1 (tulis) | REST v1 `POST`/`PUT`/`DELETE` `/api/resource`, `execute_doc_method` dan `run_doc_method` atas dokumen di memori, sanitasi form Guest nyata. Stub S-HTTP-11, S-HTTP-16, S-HTTP-17 dihapus; sisa tepi: S-HTTP-21 | `73a0281`, `ffb62fb`, `1a239fc`, `c1a992b`, `2d8d021`, `5a80b0e`; skenario `3f789ce`, `4939e5b` |
| FR-API-2 (tulis) | REST v2 `create_doc` (`flags.name_set`), `update_doc`, `delete_doc` (202), `execute_doc_method` (`PERMISSION_MAP`), `run_doc_method` | `73a0281`, `ffb62fb`, `1a239fc`, `c1a992b`; skenario `3f789ce`, `a479ced`, `b6f16ed` |
| FR-API-3 (tulis) | `frappe.client` `insert`, `insert_many`, `save`, `set_value`, `submit`, `cancel`, `delete`, `bulk_update` (DEV-1); `savedocs` Save/Submit/Update/Cancel, `frappe.desk.form.save.cancel`/`discard`, `delete_items` ≤ 10 item. Stub S-DOC-11 dihapus; `delete_items` > 10 item: S-DESK-01 (M4) | `5ec1b87`, `4275181`, `3f8455e`, `1061646`; skenario `b5a4b1f`, `466d89e`, `90af77f`, `779884d`, `c7c9ea6`, `8af553f`, `427644b`, `542df7a`, `e0b1429` |
| FR-API-5 | `msgprint` `clean_html` lewat ammonia (DEV-27), batas rekursi `is_json` (DEV-28), kelas error baru (`frappe.model.naming`, `RuntimeError`, `RecursionError`, `OverflowError`). Stub S-HTTP-15 dihapus | `99a8067`, `1afb015`, `cf94e76`, `3c0895c`, `62159ea`, `76551f4`, `b6e682e` |

Stub M3: 12 baris dihapus (S-DOC-01..07, S-DOC-11, S-HTTP-11, S-HTTP-15, S-HTTP-16, S-HTTP-17), 11 baris baru
dengan milestone M4–M7 (S-DOC-12..20, S-HTTP-21, S-DESK-01), S-AUTH-09 ditulis ulang ke M6; registri 82 baris tanpa
token M3 (E-15, gerbang `KARAT_STUB_GATE`, `e641409`, `06ccbc1`; tabel ADR 0003 `0aff4f0`). Deviasi baru: DEV-25,
DEV-27, DEV-28, DEV-29, dan DEV-30 (gelombang 6, `f92923b`); diperluas: DEV-1, DEV-2, DEV-21, DEV-28 (gelombang
6); DEV-26 dicadangkan dan tidak dipakai.

Infrastruktur dan alat uji M3:
- Fixture dan snapshot v3 (M3-D16): KT Validate, KT Ref Doc, KT Titled, KT Disable, DocType penamaan, DocShare
  `write`, Document Naming Rule; meta dan golden dibangkitkan ulang (`e8c546a`, `5f9c1e5`, `9e6c4f5`, `8f863df`,
  `fc5b082`).
- Antrean after-commit di `Tx`, runner di pipeline, body mentah `RequestBody`, perekam statement, `karat_db::detached`
  (M3-D4, M3-D5, M3-D11; `dd22867`, `fe0406c`, `912a65b`); job after-commit sinkron jadi DEV-29 (`52317d9`).
- Dependency ammonia `=4.1.9` dengan pengecualian MPL-2.0 sempit (M3-D8, ADR 0005; `2180401`); serde 1.0.230
  (`82d70f9`). `karat serve` membaca `KARAT_DB_MAX_CONNECTIONS` (`56905ba`).
- Harness difftest M3 (M3-D12, M3-D13): masker per sisi, `${uniq}`, volatile, settle, decrypt, dbdiff skenario dan
  penuh, `isolation: reset` dari DB pristine, eksekusi paralel, gerbang milestone dan urutan skenario, uji bolak-balik
  `scripts/roundtrip.sh`, `listdir_order` (`e693e3e`, `b718ccc`, `5b8675f`, `46eb5ca`, `9e853b1`, `ef0ba78`, `f50ee94`,
  `d5d688c`, `c0a4c84`, `da6fc00`, `a1094f0`, `3a1747f`, `ad11f96`).
- Kerja paralel (M3-D18): `scripts/commit-own.sh` dan `docs/m3/owners.tsv` (`425d367`, `d49cf22`, `2f0ecd0`).
- Dokumen penutupan S16: errata E-11..E-15, registri stub dan `stub_registry.rs`, ADR 0003, `interfaces.md` final,
  `validation.md`/`lifecycle.md`, `upstream-map.md` (gaps G10), `deviations.md` (`3a302f9`, `e641409`, `06ccbc1`,
  `0aff4f0`, `a63cf5d`, `5a7100d`, `b1b86d2`, `4286e85`).
- Gelombang 4 (Adendum orchestrator 3, K17–K24):
  - S15: dbdiff penuh tepat setelah kelompok bergerbang (K17, `a1094f0`), pool DB Karat difftest = `workers × threads`
    gunicorn oracle lewat `KARAT_DB_MAX_CONNECTIONS` (K18, `56905ba`, `3a1747f`, `967cb5e`), `parallel --in-flight K`
    dan P1 dingin (K19, `647decd`, `61de118`), `move_row` konvergen dan teks DEV-25 (K3/K4, `7af9050`), anotasi
    `listdir_order` (K21, `ad11f96`).
  - S19: suite `write/errors/` untuk celah jalur error per pintu masuk dan user terbatas (K20; `3c6b795`, `a479ced`,
    `a950c8e`, `b6f16ed`, `41cd748`, `8eb91d0`, `debaf8b`).
  - S20/S21: perbaikan temuan review adversarial K22 (22 terkonfirmasi dari 24): `d1c05dd`, `7f700c8`, `1ef49bd`,
    `f66b711`, `1aeb78c`, `766ddab`, `9d396c7`, `b3d4665`, `966de1b` (S20); `bf7a47c`, `40e854b`, `a95f4c8`, `d2a68f4`,
    `4ca2254`, `8faf19c` (S21); sembilan skenario `review_*.yaml`.
  - Gerbang 4: `scripts/ci.sh` bergerbang M3 dan meneruskan `KARAT_STUB_GATE` (`6bc1a82`); temuan review harness
    L7-05 (cek pergeseran timestamp di dbdiff) dan L7-04 (dbdiff penuh per segmen sebelum reset), skenario L7-01/L7-03
    diperketat (`4113bca`, `9ee875e`); temuan integrasi CI: `load_from_db` jalur cepat `str | int` tanpa `ORDER BY` dan
    langkah `dn` int deterministik (`0e4b029`); dokumen penutupan `e81ebc1` dan commit dokumen akhir Gerbang 4.
- Gelombang 5 (Adendum orchestrator 4, K25–K27): lensa review L1 diulang dalam lima sub-lensa, L1a..L1e, dua putaran
  (`docs/m3/report.md` bagian 7). Hasilnya 24 temuan, semuanya terkonfirmasi dan diperbaiki S22, dengan 13 skenario
  `review_*.yaml` baru. Tidak ada DEV, ID stub, atau dependency baru; baris S-DOC-08, S-DOC-12, dan S-DOC-20 diperbarui.
  - FR-DOC-1/FR-API-3: `load_from_db` meniru dispatch tipe nama `get_value` (float `ValueError`, bool 0/1, dict/list D-4)
    dan nama Single yang diminta (L1a-01, L1e-02, `63fa8b4`).
  - FR-DOC-1/FR-DOC-3: `docstatus` di luar i64 baru gagal di `check_docstatus_transition` (L1a-22, `93969b4`).
  - FR-DOC-3: update after submit memakai `cast_fieldtype` dan `str()` Python (L1b-21, L1b-22, L1d-01, `ece49b1`).
    Label field NULL dicetak `None` (L1b-03, `ca9bb2d`). Angka JSON u64 diikat `BIGINT UNSIGNED`, integer di luar 64-bit
    dijawab D-4, dan literal `-0` menjadi int 0 (L1e-01, L1d-02, L1d-23, `38fc557`).
  - FR-DOC-3/FR-DOC-5: `_get_link_values` lewat port `frappe.db.get_value`: nama DocType target, bool, cast Single
    (L1b-01, L1b-02, L1b-04, `6178ce8`).
  - FR-DOC-3/FR-DOC-4: default `:DocType` lewat port `get_value` (dispatch tipe, filter list/dict, Single di-cast), dan
    template child `_set_defaults` untuk setiap tabel (L1d-03, L1d-04, L1d-21, L1d-22, L1e-21, `e7ee8af`).
  - FR-DOC-5: pagar global search S-DOC-08 juga memeriksa DocType child (L1a-21, `29f66d9`).
  - FR-DOC-6: `raise_no_permission_to` mencetak nama falsy sebagai teks kosong (L1a-23, `6bc7bb1`).
  - FR-DOC-7: `NAMING_SERIES_PATTERN`/`BRACED_PARAMS_PATTERN` memakai `\w` Python (L1c-01, `723bcba`), digit Unicode
    di validasi UUID (L1c-02, `9f31f32`), nama u64 sebagai int Python (`NameError`, L1c-21, `f1bbb5d`), dan atribut
    instance `_action`/`_doc_before_save`/`_original_modified` di bagian seri (L1c-22, `c71fd74`).
  - Gerbang 5 (K26):
    - HEAD kode S22 `38fc557` LULUS `scripts/ci.sh full` (`20261210T194304Z`), tanpa perbaikan integrasi kode.
    - CI commit dokumen pertama `c6a2beb` (`20261210T203002Z`) GAGAL di `difftest` karena dua nondeterminisme skenario:
      - `write/perm/mask_restore`: `posting_dt` default `now` di Version berpresisi detik. Diperbaiki `ab56efe` dengan
        mematok `posting_date`/`posting_dt` seperti `write/version/*`; asersi tetap.
      - Nama hash oracle yang seluruhnya angka tidak ditokenkan normalizer (`desk/savedocs_errors`). Dicatat sebagai
        isu terbuka, harness tidak diubah.
    - CI commit dokumen kedua `8e7d349` (`20261210T213833Z`) GAGAL karena pola normalizer yang sama: nama hash tanpa
      angka di kedua sisi, dalam teks exception `write/validate/mandatory`.
    - HEAD kode `ab56efe` LULUS (`20261210T205459Z`: oracle 8s, rust 87s, audit 3s, e2e-oracle 22s, difftest 1082s
      dengan `difftest:parallel-p1..p4-{oracle,karat}` dan `difftest:roundtrip` ok, e2e-karat 59s).
    - Suite `scenarios/write/**` (111 file, 110 bergerbang M3) berpemulihan lulus dua kali dengan hasil identik, baik di
      `38fc557` maupun di `ab56efe`. Setiap run: respons sama; dbdiff skenario dan dbdiff penuh kosong, termasuk 10
      segmen sebelum reset; P1 50/50 kedua sisi.
    - Self-check `write/ --repeat 2` berpemulihan: 222/222 di kedua HEAD.
    - Pemulihan oracle mengembalikan counter `''` yang dinaikkan S22 (12 -> 22) ke 12.
- Gelombang 6 (Adendum orchestrator 5, K28–K31): sisa cakupan review L1 diperiksa dalam putaran 3 dan 4 per
  sub-lensa (`docs/m3/report.md` bagian 7). Hasilnya 24 temuan, semuanya terkonfirmasi dan diperbaiki S24 dalam 10
  commit dengan 10 skenario `review_*.yaml` baru dan langkah tambahan di `write/validate/list_dict`. Tidak ada ID stub
  atau dependency baru; DEV-30 baru, DEV-28 diperluas; baris S-DOC-15, S-DOC-20, S-META-09, dan S-HTTP-21 diperbarui.
  - FR-DOC-1: `get_valid_dict` di urutan shadow INSERT sesudah `_sanitize_content` (L1a-32, `48edf2a`). Key klien yang
    menutupi method `Document` diperiksa per jalur masuk dan bentuk dokumen (Table, Single, Attach, Password, Prompt,
    `__temporary_name`, `get_formatted`); key baris child dijawab D-4 S-HTTP-21 (L1a-31, L1a-41, L1a-42, `7844168`).
    Format `bytes % mapping` CPython dan batas `max_allowed_packet` dari panjang statement teks mysqlclient (L1e-31,
    L1e-32, L1e-33, L1e-41, L1e-42, `f92923b`, DEV-30).
  - FR-DOC-3: `get_datetime` memakai port `datetime.fromisoformat` CPython 3.14; teks yang ditolak dijawab D-4 S-DOC-15
    (L1b-32, L1b-41, L1b-42, `d82772a`). Batas RecursionError parser alamat email per jalur pemanggil (L1b-31,
    `472edd9`). Default `:DocType` dengan `reference_name` date/datetime/timedelta melempar `ValueError` (L1d-42,
    `783871a`).
  - FR-DOC-7: kondisi Document Naming Rule membaca `__dict__`, cast teks dengan `repr`, dan `sanitize_column` (L1c-31,
    L1c-41, L1c-43, L1c-44, `e9ecfa3`; sisa `sqlparse.format` D-4 S-META-09). Nama int/bool pada DocType UUID: int kecil
    diikat LONG sehingga pesan MariaDB sama (L1c-42, `d2071b5`, juga FR-DB-4).
  - FR-API-1: `orjson_dumps` jatuh ke `json.dumps` untuk nilai lebih dalam dari 254 kontainer (L1d-32, `8128af7`).
  - FR-API-3: `json.loads` stdlib di `savedocs`, `frappe.client.*` (termasuk `set_value`), dan `delete_items` lewat port
    pemindai Python: nesting 128..1024 nyata; NaN/Infinity/1e400/surrogate, integer di luar 64-bit, dan nesting
    1025..52145 D-4 S-DOC-20; `reject_big_int` juga di `set_value` (L1d-31, L1d-41, L1a-33, L1d-43, `ef421cf`, DEV-28
    diperluas).
  - Harness difftest (K29, S23, temuan integrasi Gerbang 5 G5-INT-2): nama hash v16 yang seluruhnya angka atau tanpa
    angka dikenali hanya dengan bukti di kedua sisi, termasuk awalan waktu `_get_timestamp_prefix` yang cocok dengan
    jendela request yang diukur runner (`4d50959`, `bccbed5`, `d3804eb`); dua angka 10 digit dan kata biasa tetap
    literal.
  - Gerbang 6 (K31):
    - Tidak ada perubahan S23/S24 yang belum di-commit, dan integrasi tidak membutuhkan perbaikan kode, harness, atau
      skenario.
    - HEAD kode `7844168` LULUS `scripts/ci.sh full` (`20261211T003031Z`: oracle 8s, rust 90s, audit 2s, e2e-oracle
      23s, difftest 1140s dengan `difftest:parallel-p1..p4-{oracle,karat}` dan `difftest:roundtrip` ok, e2e-karat
      59s). Run akhir Gerbang 5 `d0b2e03` juga LULUS (`20261210T220120Z`).
    - Suite `scenarios/write/**` (121 file, 120 bergerbang M3) berpemulihan lulus dua kali dengan hasil identik:
      respons sama; dbdiff skenario dan dbdiff penuh kosong, termasuk 11 segmen sebelum reset; P1 50/50 kedua sisi.
    - Self-check `write/ --repeat 2` berpemulihan: 242/242.
    - Skenario reset baru `write/lifecycle/review_shadow_single_submit` lulus terhadap oracle berpemulihan.
    - Tiga run CI penuh berturut-turut untuk commit dokumen gelombang 6 (K31) dilaporkan di luar commit.

### M2 (selesai 8 Desember 2026)

Acceptance M2 lulus di CI lokal (`KARAT_MILESTONE=M2 scripts/ci.sh full`, ADR 0001; gerbang CI kini M2): suite
`scenarios/read/**` 201 file ≤M2 (155 tulisan tangan, 46 dibangkitkan) lulus 100% oracle vs Karat setelah
pemulihan DB, property test 1.000 kombinasi filter sama dengan oracle (self-check 200), login user uji dengan
password buatan oracle (`scenarios/auth/`, cookie sama), tidak ada stub bermilestone M2, D-1 berakhir (sesi dan
state di Redis milik Karat `127.0.0.1:6320`). Laporan penutupan: laporan tahap S15 ke orchestrator (acceptance
dengan bukti, beda dari SPEC, stub per milestone, kejutan, perkiraan M3, pertanyaan). Keputusan dan kontrak:
[docs/m2/decisions.md](docs/m2/decisions.md), [docs/m2/interfaces.md](docs/m2/interfaces.md); errata SPEC:
[docs/spec-errata.md](docs/spec-errata.md).

| FR | Status M2 | Tahap |
| --- | --- | --- |
| FR-META-1 | Loader meta lengkap; helper meta murni `DocMeta` (`model/meta.py`: link/select/search/title/list fields, `get_permlevel_access`, `get_masked_fields`, `get_valid_columns` special doctype dari kolom tabel, QRY-1); `getdoctype` 344 DocType snapshot v2 identik dengan oracle (`read/meta/getdoctype_all_*`); REST v2 `doctype/<dt>/meta` | S1, S9, S11, S14 |
| FR-META-2 | Konstanta `frappe.model` di `karat_core::model` (golden dari oracle); semua fieldtype `model/__init__.py` di `KT Types` (fixture v2) kecuali `Long Int` | S1, S2 |
| FR-META-3 | Cache meta, form meta, `is_table`, kolom tabel, Single, `installed_apps`, lingkungan www di L1 per proses ber-epoch + bus pub/sub `<db>\|karat:invalidate` di Redis Karat; `clear_doctype_cache` lintas proses, `metadata_version`, `_user_settings` di Redis (DEV-22). Pemanggil dari jalur tulis M3 | S3, S13 |
| FR-META-4 | `getdoctype` per user: `masked_fields` dan `__kanban_column_fields` lewat `PermBridge` (`read/meta/getdoctype_user_*`) | S9 |
| FR-DB-1 | Mesin query async lewat `QueryEnv` (AST subset pypika, join child/link, mode compat dan qb), `DatabaseQuery.execute` lengkap termasuk `run` falsy (halaman 500 gunicorn seperti oracle), `as_list`/`pluck`/`debug` (DEV-19) | S5, S6, S14 |
| FR-DB-2 | Field kolom, `tabX.f`, child/link (`child.f`, `link.f`), dict agregat, 17 fungsi SQL, aritmetika, label ekspresi gaya pypika, `ChildQuery`; string fungsi mentah ditolak dengan error oracle | S6 |
| FR-DB-3 | Semua operator `database/operator_map.py`, filter list/dict/bersarang/`or_filters`, IFNULL compat, `timespan`, `between`, nested set; teks tanggal non-ISO D-4 (S-QUERY-05, M5) | S7 |
| FR-DB-4 | Nilai selalu terikat; kolom dicocokkan ke `table_columns` sebelum SQL dikirim, tiruan error MariaDB 11.8 (1054 per klausa, tabel tidak ada), kelas MySQLdb dari errno (M2-D8) | S5 |
| FR-DB-5 | Urutan default meta (`sort_field`, `creation desc`), eksplisit, alias, link/child; jalur API tanpa ORDER BY bila upstream juga tanpa (errata) | S6 |
| FR-DB-6 | `frappe.db` `sql`/`get_value`/`get_values`/`get_single_value`/`get_singles_dict`/`exists`/`count`/`set_value`/`set_single_value`/`delete` (`karat_db::query::dbutil`, 80 kasus golden oracle) | S7 |
| FR-DB-7 | `Tx::{savepoint, rollback_to, release_savepoint}` dan `value_cache` | S7 |
| FR-PERM-1..7 (jalur baca) | `karat-perm`: DocPerm/Custom DocPerm, `permlevel`, `if_owner`, User Permission (`applicable_for`, strict, `is_default`, `ignore_user_permissions`), DocShare, kondisi list di mesin query (`PermEnv`), hook `has_permission`/`permission_query_conditions` User, Notification Log, Kanban Board, ToDo, Note dan registri hook app Rust, Administrator/Guest/role otomatis. Dipakai reportview, Notification Log, `getdoc`/docinfo, form meta, boot user, `frappe.client`, REST v1/v2. Hook frappe lain D-4 (S-PERM-01), Server Script Permission Query D-4 (S-PERM-02), jalur tulis M3 (S-DOC-02) | S8, S9 |
| FR-AUTH-1 | Login lengkap: hook `on_login`/`on_session_creation`/`on_logout` frappe, Activity Log, `restrict_ip`, `deny_multiple_sessions`, `home_page`/`get_apps`, `redirect_after_login`; 2FA M7 (S-AUTH-11), aksi ber-email M6 (S-AUTH-13), hook kode app lain M6 (S-AUTH-14) | S12 |
| FR-AUTH-2 | Sesi di hash Redis Karat `<db>\|session` + `tabSessions` (D-1 berakhir); `clear_user_cache`; cache `bootinfo`, `notes`, deferred insert di Redis; `clear_expired_sessions` scheduler M5 (S-AUTH-10) | S12, S13 |
| FR-AUTH-3 | `Authorization: token` dan `Basic` (base64 non-strict CPython), dekripsi Fernet `api_secret` (DEV-21), `Frappe-Authorization-Source`, `last_active`; Bearer OAuth M7 (S-AUTH-12) | S12 |
| FR-AUTH-4 | Tetap seperti M1; CSRF non-Administrator tidak bisa di-difftest selama `/desk` non-Administrator tertahan S-BOOT-01 (gaps G9) | — |
| FR-AUTH-5 | `passlibctx.needs_update` lalu hash ulang `pbkdf2_sha256` 29000 putaran (DEV-7) | S12 |
| FR-API-1 (baca) | `/api/resource` list (`limit`, `fields`, `filters`, `order_by`, `as_dict`, `debug`, `expand`) dan read; tulis M3 (S-HTTP-16) | S11 |
| FR-API-2 (baca) | Router werkzeug (`Rule._parse_rule`, `StateMachineMatcher.match`) untuk semua rule `api/v2.py`: `document` list (qb, `has_next_page`)/read/copy, `doctype/<dt>/meta`/`count`, `method/<m>`, `method/<doctype>/<m>`, `ping`, `login`, `logout`; tulis M3 (S-HTTP-16), method dokumen M3/M6 (S-HTTP-17), discovery M6 (S-HTTP-18), mcp M7 (S-HTTP-19), `upload_file` M4 (S-HTTP-20) | S11 |
| FR-API-3 | `ParamType::Union` (smart union pydantic), `MethodSpec::call_bind` (`frappe.call`), `frappe.client` baca (`get_list`, `get_count`, `get`, `get_value`, `get_single_value`, `has_permission`, `get_doc_permissions`, `get_time_zone`, `is_document_amended`) | S11 |
| FR-API-4 | v2 `Failed to get method X with Y`; resolusi modul `method/<doctype>/<m>` | S11 |
| FR-API-5 | Kelas MySQLdb, `ImportError`, `IndexError`, werkzeug `HTTPException`; `handle_does_not_exist_error`; error v2 bertaut `_server_messages`; halaman 500 gunicorn untuk exception yang lolos dari `app.py:application` (`FrappeError::uncaught`); teks Tier B DEV-23 (ADR 0002) | S1, S5, S11, S14 |

Infrastruktur dan alat uji M2:
- Fixture v2 (M2-D13): DocType `KT Types` (+ `KT Types Tag`), `KT Tree`, `KT Owned`, `KT Public`, seed deterministik,
  data permission, API key, `user_website`, `user_disabled`, `encryption_key` tetap; snapshot v2 (S2).
- Redis milik Karat: container `karat-redis` (`scripts/redis/compose.yaml`, `make redis-up`/`redis-down`,
  `127.0.0.1:6320`), harness hanya mengosongkan prefix `<db>|` (M2-D1, M2-D2; S3). Dependency `redis`, `proptest`,
  `aes`/`cbc`/`hmac` (Fernet) dicatat di `docs/deps.md`.
- `karat-difftest` (S4, S10, S14): masker v2, `unordered_keys`, `headers.allow` himpunan, langkah HEAD, path virtual
  `error_shape`, rujukan deviasi dicek, penghitung `read/**`; property test `--property N [--seed HEX]`
  (`scenarios/property/filters.yaml`, M2-D15); generator `karat-difftest gen [--check]` dari
  `crates/karat-difftest/matrix/` (`read/filter/` 40 file, `read/meta/getdoctype_all_*`, `meta_v2_*`).
- CI (S15): gerbang `KARAT_MILESTONE` bawaan M2; tahap `rust` menjalankan uji integrasi DB (`KARAT_TEST_SITES`)
  terhadap DB `karat_citest` yang dipulihkan dari snapshot bila oracle jalan; jembatan `karat-http` yang belum
  terpasang menjawab error internal, bukan D-4 tak terdaftar.
- Stub: 30 baris M2 diselesaikan (dihapus, dipersempit, atau dijadwal ulang dengan alasan; S-HTTP-13 ke M5,
  S-BOOT-22 ke M4–M6, gaps G11); stub baru S-HTTP-16..20, S-AUTH-11..14, S-QUERY-04..08, S-PERM-01..02, S-META-09.
  Deviasi baru DEV-18..23; DEV-7, DEV-14 diperluas, DEV-15 sebagian dicabut.

### Perbaikan review M2

Temuan review M2 yang diverifikasi (batch 1), satu butir per temuan atau kelompok:

- RULE2-1, QRY2-6 (FR-DB-3): nilai `between` non-ASCII pada `creation`/`modified`/Datetime (mis. `"2026W1é"`,
  `"2026W€"`, `"2026-01-01 1é1"`) tidak lagi membuat `parse_iso_date`/`parse_iso_time` panik (pemotongan per byte,
  halaman 500 HTML, terjangkau Guest). Bentuk ISO hanya ASCII seperti `date.fromisoformat`; teks lain D-4
  S-QUERY-05 (dateutil, M5). Skenario M5 `read/filter_shape/between_non_ascii`.
- STATE-1 (FR-AUTH-2, FR-META-3): jeda `RETRY_AFTER` 1 detik di `RedisBackend` dihapus. Satu koneksi yang putus
  ke Redis yang sehat dulu membuat HDEL sesi saat logout dan HSET `csrf_token` saat `/desk` dilewati diam-diam (sid
  yang sudah logout tetap hidup dari salinan Redis, cek CSRF mati untuk sesi itu). Kini setiap perintah mencoba
  Redis, dan koneksi yang putus disambung ulang lalu perintahnya dikirim sekali lagi (redis-py
  `ConnectionPool.get_connection`). Batas waktu sambung 1 detik/balasan 3 detik dicatat sebagai DEV-24. Uji
  integrasi `cache_redis.rs:dropped_connection_healthy_redis_commands_still_arrive` (proxy TCP yang memutus koneksi).
- QRY2-1 (FR-API-3, FR-API-2): hasil method `null` tidak lagi dikirim sebagai `{"message": null}`/`{"data": null}`
  (`handler.py:handle`, `api/__init__.py:handle` `if data is not None`): `frappe.client.get_value` as_dict falsy
  dengan kolom NULL dan `get_single_value` field kosong kini `{}` seperti oracle. Skenario `read/client/null_values`.
- RULE2-8 (FR-DESK-4): `doctype` reportview bukan string (body JSON) tetap D-4, kini terdaftar di S-QUERY-03
  (komentar STUB di `doctype_of`, M4). Skenario M4 `read/reportview/doctype_non_str` merekam cabang oracle (403,
  500 `TypeError`/`ValueError`).
- RULE2-7 (FR-PERM-1..7, D-6): SQL dinamis `karat-perm` (nama tabel `tab<DocType>`, `ORDER BY` default meta, kolom
  hak DocShare, `IN` role, `LIMIT`) kini dibangun `sea_query` lewat `karat_db::qb`, bukan `format!`/`push_str`;
  komentar `sql.rs` yang mengklaim "teks SQL statis" dikoreksi. Uji `sql::tests::no_concatenated_sql` menjaga crate
  ini. Pola yang sama dari M1 di karat-doc/karat-desk/karat-meta belum diubah.
- RULE2-6 (NFR-6): kolom "Dipakai di" `docs/deps.md` dimutakhirkan (karat-perm: indexmap, sea-query, serde_json,
  time, tokio dev; karat-auth: getrandom) dan kini diuji `crates/karat-cli/tests/deps_registry.rs` terhadap
  `Cargo.toml` setiap crate.
- RULE2-5 (FR-AUTH-3): `Frappe-Authorization-Source` yang gagal `TABLE_NAME_PATTERN` kini satu pesan
  `Invalid DocType: X` seperti `query_builder/builder.py:validate_doctype` (dulu dua pesan `not found`), dan lookup
  `api_key`/`user` pada tabel dari header dibangun sea-query (D-6). Skenario `auth/authorization_source_pattern`, uji
  DB `auth_db.rs:authorization_source_fails_with_one_message_pattern` (header non-ASCII).
- RULE2-4 (FR-API-2): `/api/v2/document` memakai `cint` tanpa batas untuk `start`/`limit` dan `limit + 1` tanpa
  saturasi (`PyInt::plus_one`); nilai di atas 2^64-1 ditulis literal ke LIMIT/OFFSET sehingga 500
  `ProgrammingError` seperti oracle (dulu 200). Skenario `read/rest_v2/list_big_limits`.
- RULE2-3 (FR-DESK-4, FR-DB-1): `update` reportview dengan key bukan str tetap D-4, kini terdaftar sebagai stub baru
  S-QUERY-09 (M4; baris Karat hanya berkey teks, upstream key Python/orjson `OPT_NON_STR_KEYS`). Skenario M4
  `read/reportview/update_non_str_keys`.

Batch 2:

- RULE2-0, RULE2-2 (FR-META-1, FR-API-2, difftest): skema langkah difftest mendapat `ignore: [{ path, deviation }]`
  (`karat-difftest::ignore`): key body yang disebut dibuang dari kedua sisi, juga dari teks `raw`, di semua mode
  termasuk self-check; `--check` mewajibkan baris DEV yang menyebut path itu. `read/meta/meta_v2_links` kini memakai
  `ignore: body.data.links[*].added` (DEV-22) alih-alih `deviation: DEV-22`, sehingga self-check tidak lagi gagal acak
  dalam 600 detik setelah run berpemulihan dan status/sisa body/raw 17 v2 meta DocType ber-`links` dibandingkan ketat.
- PERM-3 (FR-API-3, FR-PERM-1): `frappe.client.get_doc_permissions` dengan DocType tak dikenal kini 200
  `{"permissions": {}}` dengan pesan "DocType X not found" seperti oracle (dulu 500 `ImportError`):
  `rest::get_lazy_doc` meneruskan `DoesNotExistError` dari `get_meta` seperti `model/document.py:get_lazy_controller`.
  Skenario `read/perm/doc_permissions_unknown_doctype`.
- PERM-2 (FR-PERM-1): `karat_perm::check::get_lazy_doc` membaca `tabSingles` untuk DocType Single apa pun nama yang
  diminta (`Document.load_from_db` `if not is_doctype and self.meta.issingle`), sehingga
  `frappe.client.has_permission` KT Single dengan nama `foo`/`kt single` diputuskan atas dokumen Single (dulu 500
  `ProgrammingError` 1146 `tabKT Single`). Skenario `read/perm/has_permission_single_name`.
- PERM-1 (FR-PERM-1, FR-API-3): docname falsy mengikuti truthiness `permissions.py:has_permission` (`if doc:`):
  `Target::Name("")` diperlakukan tanpa dokumen (Single memakai `meta.name`, DocType biasa cek tingkat DocType, parent
  child yatim `''` juga), dan `frappe.client.has_permission` dengan JSON `docname: 0` tidak memuat dokumen `"0"`
  (dulu 404/500). Skenario `read/perm/has_permission_falsy_name`, uji DB
  `perm_db.rs:falsy_name_and_single_with_any_name` (child yatim di transaksi uji).
- QRY2-7 (FR-API-2): `/api/v2/document/<doctype>` menjalankan padanan `get_controller(doctype)` sesudah `get_query`
  dan sebelum query (`api/v2.py:document_list`), sehingga nama DocType beda huruf (`kt simple`, `user`) kini 500
  `ImportError` seperti oracle, bukan `ProgrammingError` 1146 yang memuat nama DB Karat. Skenario
  `read/rest_v2/list_doctype_case`.
- QRY2-4 (FR-API-2): sudah tertutup oleh RULE2-4 batch 1 (`read/rest_v2/list_big_limits`, 2^64-1, 1e20, 2^64);
  diverifikasi ulang terhadap oracle, tanpa perubahan kode.
- QRY2-2 (FR-DB-1, FR-DB-6): kolom `DATETIME` bertanggal `0001-01-01` (jam berapa pun, juga hasil `TIMESTAMP()`,
  `MIN`/`MAX`) kini didekode `null` seperti `mysqlclient.py:CONVERSION_MAP` `DATETIME: get_datetime` ->
  `is_invalid_date_string` (dulu teks `"0001-01-01 00:00:00"`); `DATE` dan `TIMESTAMP` tidak berubah. Uji DB
  `query_db.rs:datetime_0001_01_01_becomes_null` (nilai oracle dari `bench console`) dan uji unit `decode.rs`.
  Belum ada skenario difftest: snapshot tidak memuat nilai `0001-01-01` dan data seed tidak boleh diubah.
- QRY2-5 (FR-DESK-4, FR-DB-2): `extract_fieldname` (tiruan `desk/reportview.py:extract_fieldnames`) membuang
  whitespace ASCII di tepi field seperti `sql_metadata`, sehingga `["name", " title"]`, `"name "`, `"name\t"` di
  `frappe.client.get_list`/`get_value`, `/api/resource`, dan `reportview.get` kini 200 seperti oracle (dulu D-4 501
  yang lebih luas dari baris S-QUERY-03). Skenario `read/fields/edge_whitespace`.
- QRY2-3 (FR-DESK-4, FR-DB-2): field reportview yang diawali kata kunci SQL tidak lagi menghasilkan error karangan
  (`DataError ... : distinct`). Menurut `sql_metadata` oracle (700 kata `information_schema.KEYWORDS`):
  DISTINCT/ALL/CASE/NOT/WHERE/LIKE/... dilewati sehingga mesin qb menolak bentuknya seperti
  `database/query.py:_validate_select_field` (403 `PermissionError`), SELECT/FROM/NULL/... memberi IndexError 500
  (`extract_fieldnames(field)[0]`), kata kunci lain tetap dibaca sebagai kolom; bentuk yang tidak seragam D-4
  S-QUERY-03. Skenario `read/fields/edge_keywords` (M2) dan `read/fields/edge_keywords_irregular` (M4).

Batch 3:

- SEC2-1 (FR-DB-3): sudah tertutup oleh RULE2-1/QRY2-6 batch 1 (`34ec93c`, teks non-ASCII ditolak sebelum
  pemotongan per byte di `parse_iso_date`/`parse_iso_time`). Diverifikasi ulang terhadap Karat HEAD dan oracle:
  `"2024W1é"`, `"2024-01-01 1é1"`, `"2024-01-01 NT(é)"` (Guest, KT Public) kini D-4 S-QUERY-05, bukan 500 HTML;
  465 masukan fuzz reviewer tanpa panik. Masukan reviewer ditambahkan ke uji unit
  `dates.rs:non_ascii_does_not_panic` (jam `"(é)"` lewat pemisah `T`), tanpa perubahan kode.
- SEC2-3 (FR-PERM-1, FR-API-3): sudah tertutup oleh PERM-1 batch 2 (`c54fabd`, `Target::truthy` dan JSON
  `docname: 0` tanpa dokumen di `frappe.client.has_permission`, seperti `permissions.py:has_permission` `if doc:`).
  Diverifikasi ulang terhadap Karat HEAD dan oracle (token user_limited): GET `docname=` KT Simple/KT Owned dan POST
  JSON `docname: 0`/`""` kini 200 sama dengan oracle (dulu 404 `DoesNotExistError`). Skenario
  `read/perm/has_permission_falsy_name` mendapat tiga langkah koersi pydantic `str | int` (`false`, `0.0` falsy;
  `true` menjadi dokumen `1`), tanpa perubahan kode.

### M1 (selesai 7 Desember 2026; Gate 1 diputuskan lanjut)

Acceptance M1 lulus di CI lokal (`scripts/ci.sh full`, ADR 0001): Playwright `desk-slice` terhadap Karat dan
oracle dengan nol error console dan nol 5xx, difftest `--milestone M1` dan self-check hijau. Laporan:
[docs/gate1.md](docs/gate1.md).

FR yang selesai untuk slice M1 (penuh atau sebatas slice; sisanya terdaftar sebagai stub per milestone):

| FR | Status M1 |
| --- | --- |
| FR-SITE-1, FR-SITE-2, FR-SITE-3, FR-SITE-4 | Selesai (config TTL 60 detik: S-HTTP-14) |
| FR-API-3, FR-API-4, FR-API-5 | Selesai untuk v1; v2 dan modul Python yang tidak di-port D-4 (S-HTTP-02, S-HTTP-09) |
| FR-API-6 | Bagian `/assets/**` dan file publik site; `/private/files` M4 (S-HTTP-06) |
| FR-AUTH-1, FR-AUTH-4, FR-AUTH-5 | Login, cookie, CSRF, verifikasi pbkdf2/argon2 (DEV-7); hook login dan Activity Log stub (S-AUTH-01..10) |
| FR-AUTH-2 | `tabSessions` + cache in-process (D-1, D-14); Redis di M2 |
| FR-META-1, FR-META-4 | Loader meta dan `getdoctype` identik dengan oracle (339 DocType); cache tanpa invalidasi lintas proses (S-META-01) |
| FR-DB-1, FR-DB-3, FR-DB-4, FR-DB-5 | Dasar mesin query satu tabel (compat/qb); join, child, operator lanjutan M2 (S-QUERY-02) |
| FR-DOC-1, FR-DOC-3, FR-DOC-7, FR-DOC-9, FR-DOC-10 | `get_doc`/`insert`/`save` dokumen tanpa controller, validasi dasar, autoname hash, Version, `flt`/`cint`/`rounded`; submit/cancel/delete dan autoname lain M3 (S-DOC-01..11) |
| FR-DESK-1, FR-DESK-2 | `/login`, `/desk`, boot (key DeskViews/sidebar/dock dari rekaman ber-guard S-BOOT-01..16) |
| FR-DESK-3 | `getdoctype`, `getdoc`, `savedocs` aksi Save; Submit/Cancel/Update M3 (S-DOC-11) |
| FR-DESK-4 | `reportview.get/get_list/get_count`, `get_list_settings`, `user_settings`; group-by sidebar dan Report Builder M4 |
| FR-RT-1 | `/socket.io` namespace per site dan autentikasi cookie; event M4 (S-RT-01) |
| FR-CLI-1 | `karat serve` (bind ganda, graceful shutdown); `worker`/`schedule` M5 |

Tahap S9 (integrasi dan penutupan):
- `frappe.desk.doctype.route_history.route_history.deferred_insert` (FR-DESK-1): Desk memanggilnya 10 detik setelah
  route list (`router_history.js`), jadi user yang diam di list atau form sebelumnya mendapat 501 dan error console.
  Port `route_history.py:deferred_insert` + `deferred_insert.py` (antrean in-process tanpa `save_to_db`, S-MISC-04),
  `karat_core::json::{orjson_loads, parse_json}` (`utils/data.py:parse_json`, DEV-16), `ExcType::OrjsonJSONDecodeError`,
  `ParamType::StrOrListOfDict`. Skenario `desk/route_history`.
- Stub ber-milestone M1 dihapus: S-HTTP-01 (`GuestSession`; `SessionLayer` kini wajib), S-HTTP-07 (fallback D-4
  halaman web; renderer `WebMatch::Any` kini wajib), S-BOOT-21 (boot memakai serializer `karat-doc`).
- Registri stub dan kode sinkron dua arah (komentar `STUB` untuk S-HTTP-13/14/15); DEV-3 dicabut (D-11);
  `docs/upstream-map.md` dikoreksi (C16); `docs/deps.md` dirapikan.

### M2 (berjalan): perbaikan temuan review M1, batch 1

- RF2-1 (FR-SITE-3): cache Single dan `installed_apps` yang dingin dibaca lewat transaksi request; satu request
  tidak lagi memegang dua koneksi pool (16 request bersamaan setelah restart dulu macet 30 detik lalu 500).
- SEC-2, SEC-1 (FR-API-5, FR-API-3): `clean_html`, `has_html_tags`, dan `make_form_dict` linear (DoS CPU Guest).
- DOC-3, DOC-1 (FR-DOC-10): `flt`/`cint` menerima digit dan spasi Unicode seperti `float()`/`int()` Python;
  float tak hingga/NaN ditolak 500 `MySQLdb.ProgrammingError` seperti `Float2Str`. Skenario `desk/savedocs_numbers`.
- QRY-2 (FR-DB-1, FR-PERM-5): child table dengan `parent_doctype` dijawab D-4 (S-QUERY-01), bukan kolom dibuang
  diam-diam. Skenario M2 `read/reportview_parent_doctype`.
- RF2-3 (FR-API-5): deadlock dan lock wait timeout menjadi `QueryDeadlockError`/`QueryTimeoutError`; error DB lain
  stub S-HTTP-16.
- RF2-2, SEC-5 (FR-SITE-3): siklus request di task sendiri (klien putus tidak me-rollback), server hyper dengan
  batas waktu header/body/respons seperti nginx oracle (DEV-17).
- SEC-4 (FR-DESK-1): `route_history.deferred_insert` mengiterasi malas; antrean `deferred_insert` dibatasi byte.
- Susulan batch 1 (ID dari putaran review yang sama, bukan temuan batch 2 yang bernomor serupa): span NFR-4 untuk
  semua request dan query di luar transaksi (DOC-8, NFR-4); `home_page` login menurut `creation DESC` Role (DOC-5,
  FR-AUTH-1); guard S-BOOT-01..16 dihitung ulang setiap boot (DOC-2/BOOT-1, FR-DESK-2); guard S-MISC-02 memeriksa
  baris Translation (DOC-1, FR-DESK-1); `getdoc` `name` divalidasi `str | int` seperti pydantic (DOC-10, FR-DESK-3).

### M2 (berjalan): perbaikan temuan review M1, batch 2

Sisa 17 temuan (`target/review-m1-remaining.json`); QRY-1, QRY-4, DOC-8 (kelas error MySQLdb) dibawa ke tahap S1/S5.

- RF2-5, RF2-6 (FR-API-3): body form urlencoded dengan UTF-8 rusak diabaikan seperti parser silent Werkzeug; body
  JSON diterima sampai 1024 tingkat seperti `orjson.loads` (`karat_core::json::loads_depth_limited`, thread
  ber-stack besar untuk teks dalam). Skenario `read/lifecycle_body_depth`.
- SEC-3 (FR-AUTH-2): lapisan nginx menimpa `X-Forwarded-For` dengan `$remote_addr` (realip hanya dari
  `127.0.0.1`), jadi `session_ip`/`last_ip` tidak bisa dipalsukan klien.
- SEC-6 (FR-API-6): file statis dialirkan per 64 KiB (Range dan GET penuh), memori tetap seperti `sendfile` nginx.
- RF2-4 (NFR-3): `serve` menunggu siklus request dan pekerjaan after-response (`Session.update`) sebelum keluar,
  paling lama 30 detik seperti `graceful_timeout` gunicorn (`karat_http::tasks`).
- RULE-DOC-4 (FR-SITE-3): `rate_limit` di config site dijawab D-4 (S-HTTP-13), bukan dilayani tanpa batas;
  `SiteConfig::truthy` mengikuti `bool()` Python.
- QRY-3, QRY-5 (FR-DB-1, FR-DESK-4): `cint` tanpa saturasi untuk LIMIT/OFFSET (di atas 2^64-1 D-4 S-QUERY-02, kelas
  MySQLdb milik S5); filter integer 2^63..2^64-1 diikat `BIGINT UNSIGNED`. Underscore dan digit Unicode sudah
  tertutup DOC-3. Skenario `read/reportview_big_ints`.
- DOC-4 (FR-DOC-6): `str.strip()` Python (`pystr::py_strip`, termasuk `\x1c`-`\x1f`) untuk mandatory, Select,
  unique, `validate_name`. Skenario `desk/savedocs_strip`.
- DOC-6 (FR-DOC-6): `get_datetime` nilai bukan teks seperti upstream (None, list `TypeError`), bukan D-4. Skenario
  `desk/savedocs_datetime_types`.
- DOC-9 (FR-DOC-1): key klien yang menutupi method `Document` atau event `run_method` dijawab `TypeError` di posisi
  panggilan upstream (`karat_doc::shadow`, urutan direkam dari oracle). Skenario `desk/savedocs_shadow_keys`.
- DOC-2 (FR-DESK-3): nama DocType beda huruf/spasi dijawab `ImportError` seperti `import_controller`. Skenario
  `read/getdoc_doctype_case`. Test `form::load::tests::name_dari_argumen` yang gagal sejak DOC-10 diperbaiki.
- DOC-7 (FR-DOC-6): nilai Link bukan `str | int` dijawab `AssertionError` dengan `str()` Python; urutan Link lalu
  Dynamic Link. Skenario `desk/savedocs_link_types`.
- DOC-5 (disputed, FR-API-5): pesan respons untuk bahasa selain `en` didaftarkan stub S-MISC-05 (M7, SPEC menunda
  terjemahan) dengan WARN; perilaku tidak berubah.
- RULE-DOC-7 (disputed, D-5): komentar `STUB` per ID untuk S-BOOT-01..16, Lokasi S-QUERY-01/02 dilengkapi, test
  `karat-cli/tests/stub_registry.rs` memeriksa registri dan kode dua arah.
- RULE-DOC-6: draft [ADR 0003](docs/adr/0003-stub-m1-melewati-m4.md) untuk 26 stub M1 yang dijadwalkan melewati
  acceptance M4 (menunggu keputusan user).
- RULE-SEC-1: sudah tertutup SEC-4 (antrean `deferred_insert` dibatasi 64 MiB per DocType; dicek ulang: 60 POST 5 MB
  membuat RSS mendatar di ±220-280 MB, tidak naik linear).

### M1 (riwayat tahap)
- Siklus request `frappe/app.py:application` di `karat-http` (FR-SITE-2, FR-SITE-3, FR-SITE-4, FR-API-3,
  FR-API-4, FR-API-5): resolusi site (`X-Frappe-Site-Name` lalu Host, 404 HTML Werkzeug), `form_dict` persis
  `make_form_dict`, cabang `cmd`, method registry (MethodSet dengan QUERY, `allow_guest`, binding argumen
  `get_newargs` + validasi tipe), amplop respons, body error v1/v2, `Cache-Control` default, flush cookie,
  OPTIONS, batas body 25 MiB, transaksi per request dengan `commit_and_chain` (D-13), titik pasang
  `SessionLayer` dan halaman web. Stub `S-HTTP-01..15`, deviasi DEV-6.
- `karat-core`: encoder `orjson_dumps`/`as_json_compact`/`as_json`/`py_json_dumps` (D-11) dan
  `format_timedelta` diuji terhadap fixture Python oracle; `ExcType` dari `frappe/exceptions.py`; `msgprint`/
  `throw`/`_server_messages`; `Ctx`; `Clock` dengan zona IANA (`jiff`, D-2); `CookieManager`; `AppFiles` (D-3).
- `karat serve --bind` berulang + `KARAT_BIND` (default `127.0.0.1:8021` dan `[::1]:8021`, D-10), `--sites`,
  `--assets`, `--apps`; composition root memanggil `register()`/`routes()` crate fitur.
- `karat-auth` (FR-AUTH-1, FR-AUTH-2, D-7, D-14, tahap S2): `SessionLayer` nyata menggantikan stub
  S-HTTP-01 di `karat serve`. Login `POST /api/method/login` (JSON, form, `cmd=login` di path mana pun, juga
  GET) dengan urutan `LoginManager` upstream, `find_by_credentials`, verifikasi passlib, 401 tanpa cookie;
  sesi `tabSessions` (sid sha256, `sessiondata` `as_json_compact`) + cache in-process, resume cache lalu DB,
  `session_expired`, `Session.update` setelah respons (ambang 600 detik, `_update_in_cache`); cookie
  `sid`/`system_user`/`full_name`/`user_id`/`user_image`/`user_lang` dengan dedup dan sliding `Max-Age`;
  CSRF (`validate_csrf_token`, `get_or_create_csrf_token` untuk `/desk`); logout nyata
  (`frappe.handler.logout`); `frappe.auth.get_logged_user`; `get_language`. Stub `S-AUTH-01..10`, deviasi
  DEV-7, DEV-8. Skenario `scenarios/auth/` (login, sesi kedaluwarsa, logout Guest, CSRF).
- Hooks app sebagai manifest statis (D-12, gaps G3, tahap S3): `karat-sdk::hooks` berisi port `hooks.py`
  frappe dan karat_fixtures, digabung seperti `frappe/__init__.py:_load_app_hooks`/`append_hook`, diuji sama
  persis (nilai, tipe, urutan key) dengan dump `frappe.get_hooks()` oracle. `override_whitelisted_methods`
  dipasang ke `Registry`.
- Lapisan nginx dan aset statis (FR-API-6 bagian `/assets`, www §2.13, tahap S3): `karat_http::nginx`
  (`/assets/**` dari `KARAT_ASSETS`, rewrite slash akhir/`.html`/`index.html` 301, `/protected/` 404, file
  publik site, `Content-disposition` `/files/*.html|svg|xml`, lima header keamanan) dan
  `karat_http::static_files` (MIME `mime.types`, `ETag`, `Last-Modified`, 304 exact, 412, Range 206/416 dan
  multipart, HEAD, 405). Deviasi DEV-10 (gzip, `Server`, reason phrase).
- Halaman web (FR-DESK-1, tahap S3): `karat_desk::www` merender template upstream dari `KARAT_APPS` dengan
  minijinja (override `templates/web.html`), `/login` (Guest: HTML identik byte demi byte dengan oracle, boot
  web, `Link` preload; sudah login: 301 `sanitize_redirect`), `/` Guest, `/website_script.js` (heuristik
  `Cache-Control: public` 10 menit), `/desk` dan `/desk/*` (Guest: 301 ke `/login?redirect-to=`; user:
  shell `www/desk.html` + CSRF dengan commit, boot menunggu tahap boot), redirect `website_redirects`
  `/app*` dan `route_redirects`. Stub `S-WWW-01..13`, deviasi DEV-9 (Flow launcher, D-9). Skenario
  `scenarios/www/` (7 skenario, 34 langkah) dan project Playwright `www`.

- Meta (FR-META-1, FR-META-4, sebagian FR-DESK-3, tahap S4): `karat-core::meta` (`DocMeta`, `MetaRow`,
  `_serialize`) dan `karat-meta` (loader `Meta.process`: lima child table, Custom Field, Property Setter + `cast`,
  `sort_fields`, Custom DocPerm, link/action/state custom + `*_order`, `is_large_table`; `FormMeta` dengan
  `__js`/`__css`/`__list_js`/... dari `KARAT_APPS`, regional, hook `doctype_js`, `render_include`, `__templates`,
  Client Script, Print Format, Workflow, `form_grid_templates`, `__dashboard`, Kanban; cache per site D-1).
  `get_meta_bundle` identik byte demi byte dengan oracle untuk 339 DocType. Method `getdoctype`,
  `get_list_settings`, `user_settings.get/save` (QUERY, `json.dumps` Python, merge dangkal). SQL dinamis lewat
  sea-query (`karat_db::qb`, D-6). Registry: `ParamType::IntOrBool`, `Param::with_default`. Stub
  `S-META-01..08`, `S-DESK-01`, deviasi DEV-11. Skenario `read/getdoctype_variants`, `read/user_settings`,
  `read/meta_guest`.
- Mesin query list dan list view Desk (FR-DESK-4 bagian list, dasar FR-DB-1, FR-DB-3, FR-DB-4, FR-DB-5, tahap
  S7): `karat_db::query` port `database/query.py:Engine.get_query` (mode compat dan qb, gaps C10; field kolom,
  alias, `` `tabX`.`f` ``; filter list/dict/skalar dengan `= != < > <= =< >= => like not like in not in is
  between`, IFNULL compat, `_assign` LIKE ber-ESCAPE, `or_filters`; ORDER BY default meta/eksplisit/kosong,
  GROUP BY kolom, LIMIT/OFFSET, DISTINCT) dan `model/qb_query.py:DatabaseQuery.execute` (argumen lama,
  `_comment_count`, `frappe.get_all`), SQL sea-query dengan nilai bind. Method `frappe.desk.reportview.get`
  (`compress`, `user_info`), `get_list`, `get_count` (`SET STATEMENT max_statement_time`, `Cache-Control`
  private) dengan `get_form_params` persis (`parse_json`, `validate_fields` dengan port bentuk kolom
  `sql_metadata`, `validate_filters`). Stub `S-QUERY-01..03`, deviasi DEV-12. Skenario
  `read/reportview_filters`, `read/reportview_options`, `read/reportview_errors`; `desk/list_view`,
  `read/reportview_get`, `read/get_list`, `read/get_count` lulus terhadap Karat.

- Boot payload dan shell `/desk` (FR-DESK-1, FR-DESK-2, tahap S5): `karat_desk::boot` port `sessions.py:get` dan
  `boot.py:get_bootinfo` (urutan key upstream, encoder `orjson_dumps`): `user` dengan `roles` dan 17 list
  `build_permissions`, `defaults`/`sysdefaults` (`get_defaults_for`, `is_setup_complete`), `user_info`, `docs`
  (Print Settings, meta Page + Has Role, Country, Currency), `navbar_settings`/`notification_settings`
  (`as_dict(no_nulls)`), config, hooks, `assets_json`/`ui_islands`, `versions`, cabang `last_known_versions`
  NULL (gaps C6, ter-commit bersama CSRF), dan key kondisional lain dihitung dari DB. Key DeskViews/sidebar/
  dock/workspace, `__messages`, `timezone_info`, `print_css` dari rekaman oracle ber-guard
  (`scripts/record-boot.sh`, S-BOOT-01..16). `/desk` Administrator identik dengan oracle setelah normalisasi
  boot (selisih hanya urutan list `set()`). Stub `S-BOOT-01..16`, `S-BOOT-18..26`; `S-WWW-12` dihapus.
  karat-difftest: akar `boot`/`shell` dan `db_check.columns`. Skenario `www/desk_boot`; `auth/csrf` kini lulus
  terhadap Karat.
- Realtime dan endpoint pendukung Desk (FR-DESK-1, D12 SPEC, tahap S6): `karat-realtime` memasang `/socket.io`
  (socketioxide 0.19.1: engine.io v4 polling + upgrade websocket, handshake seperti socket.io 4.8.4 oracle) dengan
  namespace dinamis `/<site>`, middleware CONNECT port `realtime/middlewares/authenticate.js` (teks penolakan
  persis, Origin gaya `frappe/realtime/auth.py`), identitas dari lapisan sesi `karat-auth`, room `user:`/`website`/
  `all`; event client diterima tanpa emit (S-RT-01). Method nyata `get_session_default_values` (string JSON),
  `frappe.desk.desk_page.getpage` (Page + `roles` + cek role + aset file page, `Frappe UI`, hook `page_js`; Jinja
  `desktop` dari rekaman ber-guard) dan `get_notification_logs` (`frappe.get_list` + `add_user_info`). Stub
  `S-RT-01..02`, `S-MISC-01..03`, deviasi DEV-13, DEV-14. Skenario `read/getpage_variants`, `read/misc_guest`,
  `read/notification_logs_variants`, `read/session_default_values_variants`, `read/getpage_guest_not_found` (M2);
  `desk/after_desk_load`, `desk/login` langkah 3 kini lulus terhadap Karat. Playwright `desk-realtime.spec.ts`.
- Dokumen dan form Desk (FR-DESK-3, dasar FR-DOC-1/3/6/7/9/10, tahap S8): crate `karat-doc` dengan serializer
  umum `get_valid_dict`/`as_dict` (urutan `valid_fields`, koersi per fieldtype, `no_nulls` untuk `getdoc`, null
  dipertahankan untuk `savedocs`, child table, Single), `load_from_db`, `Document.insert`/`_save` (template
  `new_doc`, `set_user_and_timestamp` zona sistem 6 digit mikrodetik, `check_if_latest` `FOR UPDATE`,
  `_validate_links` dengan kanonisasi, autoname hash persis, mandatory/Select/panjang/non-negative/set-once,
  D-8, `db_insert`/`db_update` sea-query dengan ulang tabrakan hash), Version (`get_diff` semantik Python,
  `format_value`/`fmt_money`/`format_date`, `as_json_compact`), `flt`/`cint`/`rounded`. Method
  `frappe.desk.form.load.getdoc` (docinfo 23 key dari query nyata, `_link_titles`, `name=new` -> `[]`) dan
  `frappe.desk.form.save.savedocs` (action Save, `localname`, pesan "Saved"). `get_list_settings` memakai
  serializer umum (`S-DESK-01` dihapus). Stub `S-DOC-01..11`, deviasi DEV-15. Skenario `desk/savedocs_values`,
  `desk/savedocs_errors`, `read/getdoc_variants`; `desk/savedocs`, `read/getdoc` lulus terhadap Karat termasuk
  `db_check` `tabKT Simple` dan `tabVersion`, dan Playwright `desk-slice` lulus terhadap Karat.
### Infrastruktur
- `serde_json` 1.0.156 -> 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650, terbit 6 Des 2026; tahap CI `audit`
  gagal sejak advisory DB diperbarui).
- CI lokal menggantikan GitHub Actions (ADR 0001): `scripts/ci.sh`, `make ci`, `make ci-full`, hook
  `pre-push` lewat `make hooks`. `.github/workflows/ci.yml` dihapus.
- M1 S0: runner difftest nyata (`karat-difftest`: login per sisi, normalisasi SPEC + gaps §6, `db_check`,
  self-check, milestone gerbang), suite `scenarios/desk` dan `scenarios/read` untuk endpoint slice,
  `scripts/difftest.sh` (pulihkan snapshot, Karat :8022), `scripts/e2e-karat.sh` (Karat :8021 dual-stack,
  Playwright `reach` + `desk`), tahap CI `difftest` dan `e2e-karat`. Lihat `docs/difftest.md`.

### Catatan M0 untuk M1
- Desk v16.63 memanggil `frappe.desk.reportview.get` dan `frappe.model.utils.user_settings.save`
  dengan HTTP method `QUERY`, bukan GET/POST. Router Karat harus menerima method ini.
- Route form memuat prefix modul: `/desk/karat-fixtures/kt-simple/<name>`.
- Setup wizard harus selesai di site, kalau tidak Desk membelokkan semua rute ke setup-wizard.
