# Gate 1: laporan M1

Draft laporan Gate 1 (SPEC "M1: slice tipis sampai Desk"), ditulis tahap S9 pada 7 Desember 2026. Jam kerja (bagian
11) dan run CI penutupan diisi orchestrator. Angka di bawah diambil dari repo pada commit penutupan M1 dan dari
`target/ci/history.tsv`.

## 1. Ringkasan

- **Acceptance M1 terpenuhi secara teknis.** Playwright `e2e/tests/desk-slice.spec.ts` (login Administrator, list
  KT Simple, buat, simpan, buka lagi, ubah, simpan) lulus terhadap Karat dan terhadap oracle dengan bundle Desk asli
  v16.63.1, nol error console, dan nol respons 5xx. Difftest `--milestone M1` dan self-check hijau. Semua respons
  yang masih stub terdaftar di `docs/stubs.md` (87 baris) beserta milestone penghapusannya.
- **Slice tidak palsu, tetapi sempit.** Semua 18 endpoint backend di HAR Desk dan ketiga varian socket.io dilayani
  kode Rust yang membaca DB nyata. Yang tidak di-port menjawab D-4 (501 `NotImplementedError`), bukan respons
  karangan. Pengecualian yang disengaja dan dijaga guard: bagian boot DeskViews/sidebar/dock/workspace dan render
  Jinja page `desktop` diambil dari rekaman oracle (S-BOOT-01..16, S-MISC-02).
- **Ukuran nyata M1 sekitar empat kali daftar SPEC.** SPEC menyebut `getdoctype`, `getdoc`, `reportview.get`, dan
  `savedocs`. Alur Desk ternyata butuh 17 method API, 5 route halaman web, aset gaya nginx, socket.io, mesin query, dan
  lifecycle dokumen sampai Version.
- **Rekomendasi: lanjut ke M2**, dengan perkiraan M2–M6 direvisi naik (bagian 9) dan tiga keputusan dulu (bagian 10):
  kebijakan kesetaraan teks error Python, strategi controller Python (S-DOC-01), dan penjadwalan port workspace.

## 2. Yang selesai

Checklist acceptance M1 (SPEC):

| Acceptance | Status | Bukti |
| --- | --- | --- |
| Playwright terhadap Karat dengan bundle Desk asli: login, list, buat, simpan, buka lagi, ubah, simpan | Lulus | Tahap CI `e2e-karat` (bagian 6) |
| Nol error console dan nol 5xx | Lulus | `watchErrors` di `e2e/tests/helpers.ts`; spec gagal bila ada |
| Skenario yang sama lulus terhadap oracle | Lulus | Tahap CI `e2e-oracle` |
| Setiap respons stub terdaftar beserta milestone hapus | Lulus | `docs/stubs.md` 87 baris; setiap ID punya komentar `STUB` di kode dan sebaliknya (dicek dua arah dengan grep di S9; koreksi temuan review RULE-DOC-7: S-BOOT-02..10 dan S-BOOT-12 saat itu hanya tercakup komentar rentang `S-BOOT-01..10`, dan Lokasi S-QUERY-01/02 tidak lengkap. Sejak 8 Des 2026 aturan per-ID diuji `crates/karat-cli/tests/stub_registry.rs`) |
| Laporan Gate 1 | Draft ini | Menunggu keputusan (bagian 10) |

Definition of done (CLAUDE.md): `docs/stubs.md`, `docs/deviations.md`, `docs/upstream-map.md` mutakhir (S9:
koreksi C16, DEV-3 dicabut, tiga stub ber-milestone M1 dihapus); `CHANGELOG.md` memuat tabel FR M1; tidak ada
`TODO` tanpa nomor issue (grep: nol). Push dan CI untuk commit yang di-push menunggu keputusan orchestrator
(agen tidak push).

FR yang dikerjakan untuk slice (rincian di `CHANGELOG.md`): FR-SITE-1..4, FR-API-3..5, FR-API-6 (bagian
`/assets`), FR-AUTH-1, -2 (tanpa Redis), -4, -5, FR-META-1, FR-META-4, dasar FR-DB-1/3/4/5, dasar FR-DOC-1/3/7/9/10,
FR-DESK-1..4 sebatas slice, FR-RT-1, FR-CLI-1 (`karat serve`).

Kode: 14 crate, sekitar 39.600 baris Rust termasuk uji (terbesar: `karat-desk` 8.400, `karat-doc` 4.100,
`karat-difftest` 3.900, `karat-core` 3.900, `karat-db` 3.800, `karat-http` 3.700 + 1.200 baris uji). 349 uji Rust
(uji DB per crate ikut terhitung tetapi baru benar-benar menyentuh DB bila `KARAT_TEST_SITES` diset). 53 skenario difftest, 310 langkah. 5 test Playwright
(project `reach`, `www`, `desk`).

## 3. Cakupan: yang dilayani nyata vs stub

### 3.1 Endpoint alur Desk

| Kelompok | Nyata | Catatan stub |
| --- | --- | --- |
| Endpoint backend di HAR Desk (`docs/desk-contract.md`) | 18 dari 18 | Bagian dalam beberapa endpoint memakai stub ber-guard (boot, Jinja `desktop`) |
| Varian socket.io di HAR (polling GET/POST, upgrade websocket) | 3 dari 3 | Event tidak pernah di-emit (S-RT-01) |
| Request di luar HAR yang ditemukan S9 | 1 dari 2 | `route_history.deferred_insert` nyata sejak S9; `frappe.desk.desktop.get_desktop_page` (ikon desktop -> workspace) masih D-4 |

### 3.2 Method API terdaftar (17)

`login` (lapisan sesi, path `/api/method/login` dan `cmd=login`), `frappe.ping`, `frappe.handler.logout`,
`frappe.auth.get_logged_user`, `frappe.desk.form.load.getdoctype`, `frappe.desk.form.load.getdoc`,
`frappe.desk.form.save.savedocs`, `frappe.desk.listview.get_list_settings`,
`frappe.model.utils.user_settings.get`/`save`, `frappe.desk.reportview.get`/`get_list`/`get_count`,
`session_default_settings.get_session_default_values`, `frappe.desk.desk_page.getpage`,
`notification_log.get_notification_logs`, `route_history.deferred_insert`.

Upstream v16.63.1 punya sekitar 790 dekorator `@frappe.whitelist` di 220 file. Yang belum di-port dijawab oleh
S-HTTP-02: pesan 417/403 untuk path yang tidak ada ditiru dari source app, fungsi yang ada tetapi belum di-port
dijawab D-4.

### 3.3 Route non-API

`/login`, `/` (Guest), `/website_script.js`, `/desk`, `/desk/*`, redirect `website_redirects` dan
`route_redirects`; lapisan nginx (`/assets/**`, file publik site, rewrite slash/`.html`, header keamanan);
`/socket.io`. Path website lain: D-4 (S-WWW-01).

### 3.4 Stub per area dan milestone hapus

| Area | Jumlah | | Milestone hapus (paling awal) | Jumlah |
| --- | --- | --- | --- | --- |
| HTTP | 13 | | M2 | 30 |
| AUTH | 10 | | M3 | 10 |
| WWW | 12 | | M4 | 22 |
| BOOT | 24 | | M5 | 17 |
| META | 8 | | M6 | 3 |
| QUERY | 3 | | M7 | 3 |
| DOC | 11 | | Saat app baru di-port | 2 |
| RT | 2 | | | |
| MISC | 4 | | | |
| **Total** | **87** | | | **87** |

Stub yang paling menentukan perilaku: bypass permission hanya Administrator (S-QUERY-01, S-DOC-02, S-META-03/04),
boot dari rekaman (S-BOOT-01..16, dijaga sha256 keadaan DB oracle saat rekam), controller Python tidak dijalankan
(S-DOC-01: `getdoc`/`savedocs` hanya untuk DocType tanpa controller), dan state Redis diganti cache in-process
(D-1: S-HTTP-14, S-AUTH-10, S-META-01/02, S-MISC-04, S-BOOT-23..25).

## 4. Deviasi

15 deviasi aktif di `docs/deviations.md` (DEV-3 dicabut karena bertentangan dengan D-11):

| Kelompok | ID | Inti |
| --- | --- | --- |
| Bawaan M0 | DEV-1, DEV-2, DEV-4, DEV-5 | `exc` tanpa traceback, nilai acak, Server Script, payload job |
| Transport | DEV-6, DEV-10, DEV-13 | Nama site ilegal 404, nginx tanpa gzip/`Server`, detail protokol socket.io (socketioxide) |
| Keamanan | DEV-7, DEV-8 | Hash argon2 diverifikasi (oracle 500), `Session.update` tidak menghapus token CSRF request lain |
| Fitur non-goal | DEV-9 | Flow launcher tidak disisipkan (D-9); satu-satunya deviasi yang terlihat di difftest (`www/desk_boot` langkah 5) |
| Teks error Python | DEV-11, DEV-12, DEV-15, DEV-16 | Posisi dan pesan `JSONDecodeError` (`json`/`orjson`) diturunkan dari serde_json; kasus umum identik |
| Urutan `set()` Python | DEV-14 | Kolom `fields=["*"]` dan `user_info` notification log |

## 5. Uji yang dijalankan

- `make check` (fmt, clippy `-D warnings`, test workspace), `cargo deny check`, `cargo audit`.
- Uji DB per crate dengan DB pribadi (`KARAT_TEST_SITES`): auth, http pipeline, meta, desk (boot, misc), doc, db
  query, realtime.
- Difftest: self-check (oracle vs oracle) wajib hijau untuk semua skenario; oracle vs Karat setelah DB oracle dan
  Karat dipulihkan dari snapshot.
- Playwright: `reach` (G6 `karat.localhost` ke `::1`), `www`, `desk` (`desk-realtime`, `desk-slice`), terhadap
  oracle dan Karat.

## 6. Hasil difftest dan e2e

Baris `target/ci/history.tsv` (kolom: waktu UTC, commit, tahap, hasil, durasi):

```text
20261207T085453Z	381597e	rust	ok	3s
20261207T085453Z	381597e	audit	ok	3s
20261207T085453Z	381597e	oracle	ok	8s
20261207T085453Z	381597e	e2e-oracle	ok	22s
20261207T085453Z	381597e	difftest	ok	153s
20261207T085453Z	381597e	e2e-karat	ok	56s
20261207T092133Z	0820b3e	rust	ok	7s
20261207T092133Z	0820b3e	audit	GAGAL	3s
20261207T092133Z	0820b3e	oracle	ok	8s
20261207T092133Z	0820b3e	e2e-oracle	ok	22s
20261207T092133Z	0820b3e	difftest	ok	151s
20261207T092133Z	0820b3e	e2e-karat	ok	55s
20261207T092904Z	a769d1d	rust	ok	19s
20261207T092904Z	a769d1d	audit	ok	3s
20261207T092904Z	a769d1d	oracle	ok	8s
20261207T092904Z	a769d1d	e2e-oracle	ok	22s
20261207T092904Z	a769d1d	difftest	ok	160s
20261207T092904Z	a769d1d	e2e-karat	ok	65s
```

- `a769d1d` (commit penutupan, termasuk draft ini): `ci full` LULUS di semua tahap.

- `381597e` (akhir gelombang 2, sebelum S9): `ci full` LULUS. Ini run pertama `ci full` yang lengkap; satu-satunya
  baris sebelumnya (`20261207T073848Z 9afcdc7 difftest GAGAL`) adalah run gelombang 1 sebelum boot dan dokumen ada.
- `0820b3e` (kode S9 lengkap): semua tahap fungsional ok; `audit` gagal karena advisory serde_json
  RUSTSEC-2026-0649/0650 yang terbit 6 Des 2026. Diperbaiki di `564f002` (serde_json 1.0.157). Run penutupan
  `a769d1d` lulus (baris di atas).
- Difftest `0820b3e`: self-check 53 skenario, 310 langkah PASS. Oracle vs Karat: 53 skenario, 48 lulus, 5 gagal
  di luar gerbang M1 (`read/as_user_limited`, `read/as_user_perm`, `read/getpage_guest_not_found`,
  `read/lifecycle_type_errors` bermilestone M2; `write/insert_simple_mandatory` M3), langkah 301 PASS, 8 FAIL (semua
  di skenario M2/M3, dijawab 501 D-4), 1 DEV (DEV-9).
- Playwright (run `381597e`): 5 test lulus terhadap oracle (20,8 detik) dan Karat (21,8 detik); `desk-slice` 4,5
  detik (oracle) dan 4,8 detik (Karat). Run `0820b3e` juga 5/5 di kedua sisi.

Latensi Karat dari log `e2e-karat` (build debug, bukan benchmark NFR-2): `/desk` median 127 ms dengan 84–88 query,
`savedocs` 65 ms (36 query), `getdoc` 9 ms, `reportview.get` 6 ms, `login` 285 ms (PBKDF2 di build debug), aset
0,4 ms.

## 7. Uji manual tambahan S9

Skrip Playwright scratch (tidak di-commit) terhadap Karat (DB pribadi, port 18190) dan oracle: login, diam 30 detik
di `/desk`, klik ikon desktop, navigasi sidebar dari list KT Series ke KT Simple, reload list, buka form dari list,
diam 30 detik di form, reload form.

| Pemeriksaan | Oracle | Karat sebelum S9 | Karat sesudah S9 |
| --- | --- | --- | --- |
| Idle 30 detik di `/desk` (socket.io websocket tetap tersambung, tanpa error polling) | Lulus | Lulus | Lulus |
| Navigasi sidebar ke KT Simple, reload list | Lulus | Lulus | Lulus |
| Idle 30 detik di form | Lulus | **Gagal**: `route_history.deferred_insert` 501 + `TypeError` handler 501 `request.js` | Lulus (method di-port, skenario `desk/route_history`) |
| Reload form | Lulus | Lulus | Lulus |
| Klik ikon desktop "Framework" -> workspace `Build` | Lulus | **Gagal**: `frappe.desk.desktop.get_desktop_page` 501, dialog error | **Masih gagal** (FR-DESK-6, M4; lihat bagian 10) |

## 8. Kejutan

Dari `docs/m1/gaps.md` dan laporan tahap S0–S9:

1. **Ukuran slice**: daftar 4 endpoint SPEC menjadi 18 endpoint HAR, 17 method, socket.io, mesin query dua mode
   (compat untuk reportview, qb untuk `get_all`; gaps C10), dan lifecycle dokumen sampai Version dengan
   `fmt_money`/`format_date`.
2. **Boot Desk lebar dan rapuh**: 90 key, 17 list `user.can_*`, sekitar 84 query per `/desk`. `user.roles: []`
   gagal **senyap** (form baru tidak tampil tanpa error console). Key workspace/sidebar/dock terlalu besar untuk M1 dan
   akhirnya direkam dari oracle dengan guard.
3. **Desk v16 memakai method HTTP `QUERY`** untuk `reportview.get` dan `user_settings.save`.
4. **Tiga encoder JSON terlihat dari luar** (orjson untuk respons dan boot, `frappe.as_json` kompak terurut untuk
   `sessiondata`/`Version.data`, `json.dumps` default untuk `user_settings`/`last_known_versions`), ditambah dua
   decoder dengan teks error berbeda (`json` dan `orjson`/yyjson, DEV-16).
5. **GET `/desk` menulis dan meng-commit di tengah request**: token CSRF dibuat lalu `Session.update` commit, ikut
   meng-commit `last_known_versions` yang NULL di snapshot (gaps C6, G8).
6. **State oracle di Redis memengaruhi respons**: `user_settings`, cache `bootinfo` (`from_cache`, `change_log`,
   `user.recent`), sehingga difftest wajib memulihkan DB dan `FLUSHALL` Redis oracle.
7. **Urutan `set()` Python bocor ke API** (17 list `can_*`, kolom `*`, `user_info`): dibandingkan sebagai multiset
   atau dicatat DEV-14.
8. **Validasi pydantic dan teks CPython** (`FrappeTypeError` dengan nama tipe union, `TypeError: f() missing ...`,
   `'int' object is not iterable`) terlihat di body error dan harus ditiru.
9. **Panggilan Desk tersembunyi di luar HAR**: `route_history.deferred_insert` hanya terkirim 10 detik setelah route
   list (debounce `router_history.js`), jadi tidak muncul di HAR maupun di slice 5 detik; baru tertangkap uji idle
   S9. `get_desktop_page` muncul saat ikon desktop diklik.
10. **Oracle memakai mysqlclient, bukan pymysql** (C3): konverter tipe berasal dari `MySQLdb.converters`.
11. **Dua server realtime di v16** (Node `socketio.js` yang dipakai oracle dan Python `frappe/realtime/server.py`);
    nginx oracle menimpa `Origin` untuk socket.io (DEV-13).
12. **`karat.localhost` resolve ke `::1`** di server ini (G6): Karat bind dual-stack (D-10).
13. **Login paralel user yang sama 500** di oracle dan Karat (MariaDB 1020, J1): Playwright dan difftest wajib
    serial.
14. **`handle_does_not_exist_error`** mengubah 404 menjadi 403 untuk user tanpa hak baca DocType; berlaku umum dan
    butuh mesin permission (M2).
15. **Lingkungan**: disk root server dev sempat 99% penuh (S4), `chrono` ditolak karena unmaintained (diganti `time`
    + `jiff`), dan advisory serde_json baru muncul di tengah penutupan (S9).

## 9. Revisi perkiraan M2–M6

Dasar revisi: (a) permukaan nyata M1 sekitar 4× daftar SPEC; (b) 87 stub M1 yang penghapusannya tersebar ke
milestone berikutnya (M2 30, M3 10, M4 22, M5 17, M6 3); (c) biaya kesetaraan byte per endpoint (urutan key, tipe
int/float, teks error Python) ternyata dominan dibanding logika bisnisnya; (d) 164 dari 335 DocType inti punya
hook controller Python (`validate`, `on_update`, `autoname`, ...) yang belum bisa dijalankan (S-DOC-01).

Satuan usaha relatif terhadap M1 (**H = jam kerja M1**, diisi orchestrator), plus konversi ke minggu dengan asumsi
M1 = perkiraan SPEC 2–3 minggu:

| Milestone | SPEC | Revisi (× H) | Revisi (minggu) | Pendorong utama |
| --- | --- | --- | --- | --- |
| M2 Baca lengkap | 2–3 mgg | 1,5–2 H | 3–6 | Mesin permission penuh (FR-PERM 1–7) dan pencabutan bypass Administrator di empat tempat; Redis milik Karat (7 stub D-1); join/child/agregat/operator lanjutan mesin query (S-QUERY-02); REST v1/v2 baca; 150 skenario + property test 1.000 filter |
| M3 Tulis lengkap | 2–3 mgg | 2–2,5 H | 4–8 | Semua mode autoname, submit/cancel/amend/delete dengan cek link, simpan child table, `fetch_from`, sanitasi HTML (ammonia), pagar efek samping (S-DOC-08) jadi nyata; uji bolak-balik `bench migrate` |
| M4 Desk user biasa | 2–3 mgg | 2,5–3 H | 5–9 | Port workspace/sidebar/dock/DeskViews (`desktop.py` 751 baris, `sidebar.py`, `dock.py`) untuk mengganti rekaman boot S-BOOT-01..16; Jinja page `desktop`; event realtime; upload File; `search_link`; render website umum; e2e user terbatas |
| M5 Kustomisasi dan kolaborasi | 4–6 mgg | 3–4 H | 6–12 | Scheduler dan job (termasuk `save_to_db`, sync `user_settings`), DDL Customize Form, Activity Log/Comment/Assignment, backup/restore lintas implementasi |
| M6 Mandiri tanpa oracle | 6–10 mgg | 5–6 H | 10–18 | `new-site` dari DocType JSON berarti controller dan `after_install` inti harus di-port; SDK, CLI, app contoh |

Total M2–M6: SPEC 16–25 minggu, revisi sekitar 28–53 minggu (14–17,5 H). Angka ini perkiraan kasar dari satu
milestone; perbarui setelah M2 dengan jam nyata. Aturan CLAUDE.md (berhenti bila satu FR lebih dari 3× perkiraan)
sebaiknya diterapkan per milestone dengan H sebagai patokan.

## 10. Risiko dan rekomendasi

| Risiko | Dampak | Rekomendasi |
| --- | --- | --- |
| Permukaan Desk tersembunyi (panggilan karena waktu atau interaksi, seperti `deferred_insert` dan `get_desktop_page`) | User nyata melihat error yang tidak tertangkap acceptance | Rekam HAR yang lebih panjang (idle, ikon desktop, sidebar, reload); tambahkan e2e idle; hitung panggilan D-4 per method dari log `karat serve` di setiap run e2e |
| Workspace dari ikon desktop 501 di M1 | Jalur navigasi alami dari `/desk` menampilkan dialog error, walau URL langsung dan sidebar list berfungsi | Putuskan: port `get_desktop_page` lebih awal (awal M2, sekalian mengurangi rekaman boot) atau terima sampai M4 dan catat di catatan rilis Gate 1 |
| Stub rekaman ber-guard (S-BOOT-01..16, S-MISC-02) | Perubahan apa pun di DocType/Workspace/Sidebar/Print Settings oracle membuat `/desk` D-4 sampai direkam ulang dan Karat di-rebuild | Jadwalkan port di M4 lebih awal; selama itu `scripts/record-boot.sh` dan `record-page-desktop.sh` bagian dari prosedur naik tag |
| Controller Python (S-DOC-01) | Membuka form DocType inti mana pun (User, File, ...) 501; ini batas terbesar kegunaan Desk | Putuskan strategi port controller (urutan per DocType, kriteria cukup) sebelum M3; pertimbangkan ADR |
| Kesetaraan teks error Python (pydantic, CPython, json/orjson) | Deviasi terus bertambah (DEV-11/12/15/16); biaya tinggi untuk jalur yang tidak dipakai Desk | ADR kebijakan: teks identik untuk jalur yang dipakai Desk/REST resmi; selain itu cukup status + `exc_type`, dicatat satu deviasi umum |
| Tanpa Redis (D-1) | Satu proses saja; restart menghapus sesi cache, `user_settings` yang belum tersinkron, dan antrean deferred insert | Redis milik Karat di awal M2 (prasyarat FR-AUTH-2, FR-META-3) |
| Permission hanya Administrator | Semua user lain D-4 di jalur list/form | Inti M2; skenario `read/as_user_*` sudah ada dan menunggu |
| Lingkungan dev (disk root turun ke 3,6 GB sisa setelah run CI penutupan; 8,5 GB setelah `target/debug/incremental` dihapus; oracle bersama agen paralel) | Build gagal atau difftest berbeda karena data agen lain | Pantau disk di `ci.sh`; difftest gerbang hanya dengan pemulihan DB |
| Ketergantungan advisory baru | CI bisa merah tanpa perubahan kode (S9: serde_json) | Tetap jalankan `cargo audit` di CI; perbarui lock segera |
| Acceptance M4 "`docs/stubs.md` tidak lagi memuat stub dari M1" (ditambahkan setelah Gate 1, temuan review RULE-DOC-6) | 25 stub M1 (26 dengan S-MISC-05) dijadwalkan M5-M7 karena FR penahannya ada di sana menurut SPEC; acceptance M4 pasti gagal bila jadwal diikuti | Putuskan [ADR 0003](adr/0003-stub-m1-melewati-m4.md) sebelum perencanaan M3-M4 (rekomendasi: opsi B, ubah bunyi acceptance) |

Keputusan yang diminta untuk Gate 1:

1. Lanjut ke M2 dengan perkiraan bagian 9? (Rekomendasi: ya.)
2. Kapan `get_desktop_page`/workspace di-port (awal M2 atau tetap M4)?
3. Kebijakan kesetaraan teks error Python (draft ADR disarankan).
4. Strategi controller Python sebelum M3.
5. Konfirmasi keputusan harness yang masih terbuka dari gelombang 1: milestone gerbang difftest (`--milestone`),
   `Authorization` dua bagian dijawab D-4 (S-AUTH-07), argon2 (DEV-7, ADR sebelum M2).

## 11. Jam kerja

Semua tahap M1 dikerjakan agen dalam satu hari, 7 Desember 2026 (WIB), dengan beberapa agen paralel per gelombang.
Jam di bawah adalah **jam dinding** (wall-clock) dari jurnal workflow dan waktu commit, bukan jam-orang. Token adalah
total token subagen per workflow.

| Tahap | Isi | Waktu (WIB) | Jam | Agen | Token subagen |
| --- | --- | --- | --- | --- | --- |
| Riset dan keputusan | catatan `docs/m1/*.md`, `gaps.md`, D-1..D-14 (`cb4e3fa`) | 10.48–11.53 | 1,1 | 9 | 3,35 jt |
| S0–S4 (gelombang 1) | harness, fondasi, auth, www, meta | 11.56–14.37 | 2,7 | 5 | 2,84 jt |
| S5–S8 (gelombang 2) | boot, realtime + misc, query + reportview, dokumen (`381597e`) | 14.40–15.55 | 1,25 | 4 | 2,81 jt (S5–S9) |
| S9 | integrasi, penutupan, laporan ini (`a769d1d`) | 15.55–16.34 | 0,65 | 1 | (termasuk di atas) |
| Review manusia | belum; menunggu keputusan Gate 1 | | 0 | | |
| **Total M1 (H)** | | 10.48–16.34 | **5,7** | 19 | 9,0 jt |

Catatan untuk bagian 9: H = 5,7 jam dinding agen. Kolom "Revisi (minggu)" di bagian 9 tetap memakai asumsi SPEC
(M1 = 2–3 minggu tim manusia) dan tidak boleh dibaca sebagai jadwal agen. Dengan laju agen M1, M2 = 1,5–2 H berarti
sekitar 9–12 jam dinding. Laju ini dibatasi oracle bersama (difftest dan e2e harus serial), disk root server dev,
dan waktu review manusia, bukan oleh penulisan kode.

## 12. Keputusan Gate 1

Diputuskan 7 Desember 2026.

| # | Keputusan | Oleh | Isi |
| --- | --- | --- | --- |
| 1 | Lanjut ke M2 | User ("push nanti aja yang penting selesai dulu developmentnya") | Ya. Push ke remote ditunda sampai user memintanya; DoD "CI untuk commit yang di-push" dibaca sebagai `ci full` lulus untuk HEAD lokal sampai saat itu |
| 2 | `get_desktop_page`/workspace | Default orchestrator (bisa diubah user) | Tetap M4 sesuai SPEC (FR-DESK-6). Ikon desktop tetap dicatat sebagai batas yang diketahui |
| 3 | Kesetaraan teks error Python | Default orchestrator | Draft ADR 0002 ditulis di awal M2; sampai diterima, aturan rekomendasi bagian 10 berlaku sementara |
| 4 | Strategi controller Python | Default orchestrator | Draft ADR ditulis sebelum M3 dimulai |
| 5 | Harness gelombang 1 | Default orchestrator | `--milestone` dipertahankan; `Authorization` dikerjakan nyata di M2 (FR-AUTH-3); argon2 tetap DEV-7 (SPEC FR-AUTH-5 mewajibkan verifikasi argon2) |
