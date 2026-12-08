# M3: kritik kelengkapan catatan riset dan celah

Pemeriksaan silang enam catatan riset M3 (`docs/m3/{lifecycle,validation,naming,delete,writeapi,suite}.md`) terhadap
SPEC "M3: tulis lengkap", `docs/stubs.md` (13 baris bermilestone M3), `docs/gate1.md` bagian 10 dan 12 (keputusan 4),
`docs/m2/{decisions,interfaces,report}.md`, kode Karat HEAD `2c216b3`, dan oracle v16.63.1 yang berjalan. Ditulis
8 Des 2026 sekitar 09.50–10.40 WIB. Rencana kerja yang dibangun dari kritik ini ada di [plan.md](plan.md); draft
strategi controller Python di [ADR 0004](../adr/0004-strategi-controller.md).

Label:

- **[O]**: dicek ulang ke oracle saat menulis catatan ini lewat HTTP (`127.0.0.1:8020`, `Host: oracle.localhost`;
  token `user_limited`, satu sesi cookie `user_limited` untuk CSRF). Dokumen `research-syn-*`, semuanya sudah dihapus.
- **[O-konsol]**: `bench console` oracle dalam transaksi yang di-rollback.
- **[O-DB]**: `SELECT` hanya-baca ke DB oracle.
- **[M]**: eksperimen dua koneksi di DB pribadi `karat_m3syn` pada server MariaDB oracle (setelan server sama dengan
  DB Karat), lalu DB-nya di-drop.
- **[K]**: membaca kode Karat HEAD `2c216b3` (binary tidak dijalankan untuk kritik ini).
- **[S]**: dari membaca `reference/frappe` (path relatif ke `reference/frappe/frappe/`).
- **[N]**: klaim catatan lain yang tidak saya ulang.

## 0. Ringkasan

1. **Setiap FR M3 punya catatan pemegang**, tetapi enam catatan saling tumpang tindih: amend dibahas tiga catatan,
   transisi `docstatus` dua, revert seri dua, reset permlevel (FR-DOC-4) dua, `frappe.client` tulis dua, endpoint
   hapus dua. Usulan skenario memakai lima tata letak berbeda (datar `write/lifecycle_*`, `write/validate_*`,
   `write/delete_*`, `write/rest_*`, dan subdirektori `write/naming/`). Rencana menetapkan satu pemilik per file
   (plan.md bagian 3 dan 5).
2. **13 klaim berisiko dicek ulang ke oracle** (bagian 3.2, V1–V13). Sebelas cocok dengan catatan. Dua pengecekan
   (V11, V12) membuktikan tiga klaim catatan salah:
   - validation.md (lampiran, 2.16): "Version **tidak** dihapus saat dokumen dihapus". Salah. Job
     `delete_dynamic_links` menghapusnya secara asinkron dalam ±3 detik [O V12].
   - lifecycle.md 2.10: "worker oracle sudah selesai sebelum SELECT pertama". Tidak dijamin: 0,15 detik setelah 202,
     Version masih ada [O V12]. Harness wajib punya `settle`.
   - lifecycle.md 2.19: `DoesNotExistError` dari hapus membawa `_server_messages` [S]. Salah: body hanya
     `{"exc_type":"DoesNotExistError"}` [O V11]. delete.md dan writeapi.md benar.

   Selain itu, risiko writeapi.md ("login Administrator agen lain mengusir sesi skenario") tidak berlaku:
   `deny_multiple_sessions = 0` di oracle, jadi login tidak pernah menghapus sesi lain [S][O-DB V14]. Pertanyaan
   lifecycle.md tentang CSRF user terbatas sudah dijawab writeapi.md dan terbukti [O V10]: sesi cookie tanpa `/desk`
   tidak punya token, jadi tidak dicek.
3. **Acceptance butir 3 (50 insert paralel) menuntut perubahan di luar topik naming.** `innodb_snapshot_isolation=1`
   adalah setelan server, sehingga berlaku juga untuk DB Karat. Consistent read apa pun di transaksi request sebelum
   `getseries` membuat `SELECT … FOR UPDATE` gagal 1020 di bawah konkurensi [M V7]. Jalur insert Karat sekarang
   membaca DB sebelum penamaan di tiga sampai empat tempat [K 3.3]. Hanya naming.md yang menandainya. Tidak ada
   catatan yang memegang cache lintas request untuk roles, defaults, dan konfigurasi pagar (M2-D4 menundanya ke M3).
4. **Acceptance "13 stub M3 terhapus" tidak bisa dipenuhi tanpa penjadwalan ulang.** Tujuh baris (S-HTTP-17,
   S-AUTH-09, S-DOC-01, -04, -05, -06, -07) memuat bagian yang SPEC tempatkan di M4–M7: File, Comment penuh,
   Notification, rename, virtual, Phone, Code Python, terjemahan. Ini keputusan user (plan.md U2).
5. **Fixture v2 tidak menjangkau sebagian FR M3.** Empat catatan meminta fixture v3 sendiri-sendiri dan belum ada yang
   menyatukannya. Tanpa v3, bagian berikut hanya bisa diuji lewat unit/DB test:
   - `fetch_from`, default dinamis (FR-DOC-5);
   - autoincrement, UUID, Document Naming Rule, `format:` ber-`{field}` (FR-DOC-7);
   - UAS yang diizinkan, cancel yang ditahan link, pesan "You can disable";
   - restore mask lewat share write.

   Celah baru [O-DB V15]: **KT Types `track_changes = 0`**, jadi format Version untuk Datetime, Time, Duration, dan
   Currency ber-`options` (S-DOC-06) tidak terjangkau HTTP sama sekali.
6. **Perkiraan ukuran di catatan memakai satuan campuran.**
   - lifecycle (1,7 H), delete (1,3 H), dan suite (1,35 H) memakai H gaya jam dinding.
   - validation (7,7–9 H), naming (3,5–4,5 H), dan writeapi (5–7 H) memakai usaha agen serial.
   - Jumlahnya ±21–25 "H", padahal revisi laporan M2 hanya 2,5–3 H.
   - Dinormalisasi lewat jumlah baris (plan.md bagian 7): ±17–20 ribu baris produksi, ±2,2–2,8 H dengan laju M2.
7. **Strategi controller**: lifecycle.md 6.1 dan suite.md 6.3 sepakat pada opsi "registri Rust, port per kebutuhan,
   fail-closed per event". Jalur tulis M3 pada fixture hanya menyentuh empat controller inti yang sempit (Version,
   Deleted Document, Comment `Deleted`, Activity Log). Draft ADR 0004 ditulis bersama kritik ini.
8. **Risiko terbesar** (bagian 5):
   - paritas 1020 di uji paralel;
   - jendela fixture v3 yang menghentikan oracle bersama;
   - paritas byte ammonia/html5ever;
   - job asinkron oracle yang membuat `db_check` setelah hapus tidak deterministik;
   - lingkup controller yang melebar;
   - commit paralel yang saling menimpa (pelajaran M2).

## 1. Sumber yang dibaca

- Catatan M3: keenam `docs/m3/*.md` (bagian 0, 2, 4, 5, 6, 7 dibaca rinci; bagian 3 dicek per klaim).
- SPEC.md: D1–D14, Q1–Q5, Kontrak 1–2, Deviasi, FR-DOC-1..11, FR-PERM, FR-API, "Controller inti yang di-port",
  M3 acceptance, Strategi testing (bolak-balik "tiap malam"), Aturan suite.
- `docs/{stubs,deviations,difftest,spec-errata,gate1}.md`, `docs/m2/{plan,gaps,decisions,report}.md`,
  `docs/adr/{0002,0003}`.
- Kode Karat [K]:
  - `crates/karat-doc/src/{lib,save,controller,guard}.rs`;
  - `crates/karat-core/src/{ctx,tx}.rs`;
  - `crates/karat-http/src/pipeline.rs` (`unported_endpoint` 456–483, `sync_database` 690–705);
  - `crates/karat-sdk/src/hooks/mod.rs:site_hooks`;
  - graf dependency `crates/*/Cargo.toml` (`core ← db ← http ← sdk ← meta ← perm ← auth ← doc ← desk`).
  - Selama penulisan, HEAD bergeser ke `c3af727` karena perbaikan review M2 (antara lain stub baru S-QUERY-09, M4).
    Registri menjadi 83 baris, dan baris ber-"Dihapus di" M3 tetap 13.

Upstream yang dibuka untuk memutus konflik [S]:

| Path: fungsi | Baris | Untuk |
| --- | --- | --- |
| `model/document.py: run_method`, `hook` (`compose`, `composer`) | 1562–1583, 1937–1985 | Urutan controller → `doc_events[dt]` → `doc_events["*"]`, komposisi nilai kembali, `_disable_transaction_control` |
| `auth.py: validate_csrf_token` | 86–102 | Tanpa `csrf_token` di sesi, cek dilewati |
| `auth.py: clear_active_sessions` | 255–266 | Keluar dini bila `deny_multiple_sessions` 0 |
| `sessions.py: get_sessions_to_clear` | 68–95 | `simultaneous_sessions` hanya dipakai bila pembersihan jalan |
| `client.py: set_value` | 183–218 | `if not value:` → `fieldname` sebagai JSON, lalu `{fieldname: ""}` |
| `core/doctype/comment/comment.py: Comment.validate` | 69–74 | `comment_email`, `sanitize_html(content, always_sanitize=True)` |
| `core/doctype/file/utils.py: attach_files_to_document` | 339– | Hanya field Attach yang **berubah** dan bernilai `/files`, `/private/files`, `http://`, `https://` |
| `database/mariadb/database.py` | 33 | 1020 (snapshot isolation) diperlakukan sebagai deadlock |

## 2. (a) Cakupan acceptance dan FR M3

### 2.1 Acceptance M3 → catatan → celah

| Acceptance | Catatan pemegang | Celah |
| --- | --- | --- |
| Suite `write/` lulus 100%: respons sama **dan** selisih isi DB kosong setelah normalisasi | suite (H1–H8, dbdiff 2.4), plus usulan skenario lima topik lain (±75 file) | (1) Harness hari ini hanya membandingkan tabel yang disebut `db_check`. Tulisan ke tabel lain (Deleted Document, Comment) tidak terlihat [N suite G2]. (2) Urutan dump child tidak deterministik (G1). (3) IP klien, `sha256(sid)`, dan token Fernet butuh masker per sisi. (4) Job asinkron oracle butuh `settle` [O V12]. (5) Self-check di oracle hidup butuh `${uniq}` dan `volatile`. (6) SPEC tidak mendefinisikan "selisih isi DB kosong". Definisi dbdiff suite 2.4 diambil sebagai M3-D13. (7) Skenario yang ada, `write/insert_simple_mandatory`, memakai `db_check` tabel penuh `[tabKT Simple, tabVersion]`. Itu rapuh di self-check oracle hidup dan harus difilter |
| Jalur error: mandatory, Link tidak valid, duplikat, konflik `modified`, transisi `docstatus` ilegal, permission ditolak | lifecycle 2.19, validation 2.17, naming 2.9–2.10, delete 2.5, writeapi 2.8.3 | Semua bentuk error terverifikasi [O][N]. Teks `exception` DuplicateEntryError butuh repr tuple Python (V5). `_server_messages` LinkExistsError butuh ammonia (V4). Skenario permlevel tanpa `read` dan restore mask butuh fixture v3 |
| 50 insert paralel ke `KT Series` tanpa nama ganda | naming 2.7 (8 run [O]), suite 2.5 | SPEC hanya menuntut "tanpa nama ganda". Oracle jalur sesi Administrator 50/50 sukses. Paritas menuntut transaksi Karat tanpa consistent read sebelum `getseries` [M V7]. Karat sekarang membaca DB sebelum penamaan [K 3.3]. Alat uji paralel (`karat-difftest parallel`) belum ada. `user_limited` hanya punya `read` di KT Series, jadi uji memakai Administrator [N] |
| Uji bolak-balik: DB hasil Karat lolos `bench migrate` di oracle tanpa perubahan skema | suite 2.6 (pilot [OE] lulus) | `scripts/roundtrip.sh` dan tahap CI belum ada. Perlu akses `docker run`, folder `logs`, dan `chmod` dari dalam container. `kill_idle_connections` membunuh koneksi DB yang sama, jadi Karat harus dihentikan dulu. Sisa container pilot masih jalan (G12). SPEC menyebut "tiap malam", padahal CI di sini lokal per push (errata E-12) |
| Stub bermilestone M3 (13 baris) terhapus | suite 4.3 (tabel lengkap); topik lain sebagian | Tujuh baris harus dipecah (U2). S-AUTH-09 tidak punya bagian M3 sama sekali |
| Prasyarat Gate 1 keputusan 4: ADR strategi controller sebelum M3 | lifecycle 6.1, suite 6.3 | Draft ADR 0004 (ditulis bersama kritik ini) |

### 2.2 FR M3 → catatan → celah

| FR | Catatan | Celah atau catatan kritik |
| --- | --- | --- |
| FR-DOC-1 operasi | lifecycle 2.3–2.10, delete 2.2/2.14–2.16 | Lengkap untuk insert/save/submit/UAS/cancel/discard/amend/delete. `queue_in_background`/Submission Queue dan lock file (`check_if_locked`) belum punya baris stub setelah S-DOC-11 hilang. `rename` tetap M7 (SPEC) |
| FR-DOC-2 urutan hook dan `doc_events` | lifecycle 2.2 | Urutan terverifikasi [O-konsol V1]. `karat_fixtures` tidak punya `doc_events` [S], jadi "termasuk `doc_events` dari app" hanya teruji lewat registri uji Rust dan rekaman `hook_order.oracle.txt`. Handler `*` frappe no-op hanya selama pagar S-DOC-08 lolos. Hubungan ini harus ditulis per handler (ADR 0004) |
| FR-DOC-3 validasi | validation 2.2–2.12, naming 2.9–2.10 | Phone dan Code Python tetap D-4 (stub baru). Fixture tanpa `set_only_once` kustom, `non_negative`, `precision`, `ignore_xss_filter`, maupun opsi Data Name/URL/IBAN [N]. Bug Karat: Link ke Single menerima nilai apa pun, dan `docstatus` memakai `cint` [K] |
| FR-DOC-4 permlevel tulis | validation 2.13, writeapi 2.8.6 | Terverifikasi [O][N] di kedua catatan. Restore mask terverifikasi lewat `frappe.share.add` [N writeapi], tetapi difftest butuh fixture v3 atau port `share.add`. Dua catatan mengusulkan modul yang sama dengan pemilik berbeda (C6) |
| FR-DOC-5 `fetch_from` dan default | validation 2.9, 2.14 | Fixture **tanpa satu pun** `fetch_from` [N]. Default `Today`/`now`/`__user`/`:DocType` hanya diuji di konsol dengan meta tambalan. Tanpa fixture v3 hanya unit test. Default User Permission `is_default` bisa di-difftest (`user_perm` + KT Parent) |
| FR-DOC-6 child table | naming 2.12–2.15, lifecycle 2.13 | `idx` tidak dinomori ulang server [O V8]: errata E-11. Bug yang terlihat (baris hilang, baris induk lain dipindah, dict parsial) perlu putusan tiru/deviasi (U5) |
| FR-DOC-7 mode autoname | naming 2.2–2.9 | `hash`, `naming_series:`, `format:`, `field:`, `Prompt`, `.####`, amend bisa di-difftest. autoincrement, UUID, Document Naming Rule, dan `format:` ber-`{field}`/`{YYYY}` tidak ada di fixture [N] |
| FR-DOC-8 locking `tabSeries` | naming 2.7, suite 2.5 | SQL persis dan mekanisme 1020 terverifikasi [N][M V7]. Pemilik perubahan "tanpa consistent read sebelum `getseries`" belum ada (G1) |
| FR-DOC-9 Version | lifecycle 2.16 | Bentuk `data` terverifikasi [O V2, V5]. Format Datetime/Time/Duration/Currency ber-`options` tidak terjangkau HTTP (KT Types `track_changes=0` [O-DB V15]). Judul Link (`show_title_field_in_link`) juga tidak ada di fixture |
| FR-DOC-10 `flt`/`cint`/`rounded`/presisi | validation 2.15 | Sudah di-port M1 (`num.rs`). Base Document tidak membulatkan saat simpan [N]. Int di luar i64 belum diputus (stub baru) |
| FR-DOC-11 cek link sebelum hapus | delete 2.3–2.5 | Pesan terverifikasi [O V4]. Cancel yang ditahan link dan varian "disable" hanya [O-konsol] berinjeksi (fixture v3). `get_link_fields` tanpa ORDER BY: Karat harus mengirim SQL yang sama |
| FR-PERM jalur tulis | writeapi 2.8, validation 2.13 | Titik cek per endpoint lengkap [N]. `amend` tidak pernah dicek server [S][N]. Share write dan mask butuh fixture v3 (C11) |
| FR-API-1/2 tulis | writeapi 2.3–2.4 | Bentuk respons terverifikasi [O V9]. Body mentah di `Ctx` belum ada |
| FR-API-3/4 registry tulis | writeapi 2.6 | Divergensi Karat yang **belum terdaftar**: `/api/method/run_doc_method` dijawab 403 "not whitelisted", sedangkan oracle tidak mengecek whitelist untuk fungsi itu [N writeapi K/O]. Ini bug M2 dan butuh skenario regresi |
| `frappe.client.*` tulis | writeapi 2.5, lifecycle 2.1 | `set_value` falsy bergantung transport [O V3]: JSON `0` berbeda hasil dengan form `0`. `bulk_update.failed_docs[*].exc` adalah traceback (perluasan DEV-1). `rename_doc` (M7) dan `attach_file` (M4) tetap D-4 lewat S-HTTP-02 |

## 3. (b) Klaim yang bertentangan dan pengecekan ulang

### 3.1 Konflik antar catatan

| ID | Klaim A | Klaim B | Bukti | Putusan |
| --- | --- | --- | --- | --- |
| C1 | validation 2.16 + lampiran: hapus tidak menghapus Version (`umv75k0a0b` "tersisa") | lifecycle 2.10, delete 2.10: job `delete_dynamic_links` menghapus Version; "worker sudah selesai sebelum SELECT pertama" | [O V12]: Version masih ada 0,15 detik setelah 202, hilang setelah 3 detik. `umv75k0a0b` kini tidak ada [O-DB] | **lifecycle/delete benar soal isi, salah soal waktu.** `settle` wajib di harness (M3-D12). Karat menjalankan job setelah commit sebelum respons (DEV-29) |
| C2 | lifecycle 2.19: `DoesNotExistError` hapus membawa `_server_messages` [S] | delete 0.7, writeapi 0.6: tanpa pesan [O] | [O V11]: v1 `{"exc_type":"DoesNotExistError"}`, v2 `{"errors":[{"type":"DoesNotExistError"}]}`, `frappe.client.delete` sama dengan v1 | **delete/writeapi** |
| C3 | lifecycle Q: skenario user terbatas bersesi cookie terhalang CSRF (G9), pakai token? | writeapi 0.8: sesi tanpa `/desk` tidak punya token, tidak dicek | [S] `auth.py:validate_csrf_token` 92; [O V10] | **writeapi.** Skenario `as:` user terbatas aman tanpa token. CSRF non-Administrator setelah `/desk` baru bisa di-difftest di M4 (`/desk` non-Administrator Karat masih D-4, S-BOOT-01) |
| C4 | writeapi risiko 1 dan jebakan 21: login Administrator agen lain mengusir sesi skenario (`simultaneous_sessions=2`) | — | [S] `clear_active_sessions` keluar dini; [O-DB] `deny_multiple_sessions=0` | **Tidak berlaku** di oracle ini. Risiko sesi tetap ada dari logout/`FLUSHALL` (restore), bukan dari login |
| C5 | lifecycle, delete, suite: total ±4,35 H | validation, naming, writeapi: total ±16–20,5 H | Satuan H campuran (jam dinding paralel vs usaha serial) | Normalisasi lewat baris (plan.md bagian 7) |
| C6 | validation W3: `perm_write` (reset permlevel, restore mask) milik topik validasi | writeapi W2: modul yang sama, plus `copy_with_fieldlevel_read_permissions` | — | **Satu pemilik**: plan tahap S9 (`karat_doc::perm_write`) |
| C7 | lifecycle, validation, delete, writeapi: skenario datar `write/<topik>_*.yaml` | naming, suite: subdirektori `write/<area>/` | Skenario M2 `read/` sudah bersubdirektori | **Subdirektori** dengan pemilik tahap (plan bagian 5) |
| C8 | lifecycle `lifecycle_amend_delete`, naming `naming/amend`, delete `submit_cancel_amend_delete` | — | Tiga skenario amend | Alur amend → delete (S12). Rantai nama `-1`/`-2`/Default Naming → naming (S7). lifecycle tidak menulis amend |
| C9 | lifecycle `lifecycle_docstatus_errors` | validation `validate_docstatus` | Isi hampir sama | Satu file `write/lifecycle/docstatus_errors` (S6) |
| C10 | naming `delete_revert` | delete (revert di `delete_rest_basic`/`child_rows`) | — | Revert seri → naming (S7). delete hanya memanggil |
| C11 | validation 2.13: restore mask tidak bisa diuji tanpa fixture v3 | writeapi 0.4: terverifikasi lewat DocShare write (`frappe.share.add`) | Oracle bisa, difftest tidak: Karat belum punya `share.add` | Fixture v3 dengan DocShare write (U1). Bila ditolak, skenario ber-milestone M5 |
| C12 | delete 4.2: `delete_items` > 10 dijalankan setelah commit, atau stub | suite H13: job after-commit umum | Upstream meng-enqueue `delete_bulk` dan langsung menjawab | Stub baru S-DESK-01 (M5). Tidak memperluas DEV-29 ke bulk |
| C13 | lifecycle 4.2: `follow_created_documents` di-port bila murah, atau stub M5 | suite 6.3: `Internal: follow` opsional | Semua user uji bernilai 0 [O-DB], jadi tidak ada cakupan difftest | Pagar D-4 dipertahankan (stub baru S-DOC-19, M5) |
| C14 | Registri: S-AUTH-09 dihapus di M3 | suite T2: pindah ke M6 (Email Queue/Account) | Notification butuh `safe_eval` (Q1) dan Email Queue (M6) | Tulis ulang ke M6 (U2), seperti S-HTTP-13 di M2 |
| C15 | naming 6.4: opsi harness `self_check_volatile` atau `restore_only` | suite 6.1: `volatile` dan `isolation: reset`; delete 6.6: `restore_only` | Tiga nama untuk dua fitur | Nama suite (`volatile`, `isolation: reset`). `isolation: reset` berarti `TIDAK-DIJALANKAN` di self-check tanpa pemulihan, jadi `restore_only` tidak perlu |
| C16 | Laporan M2 12: `write/insert_simple_mandatory` berhenti di S-DOC-02 | suite 6.4: berhenti di S-HTTP-16 | [K] `pipeline.rs:unported_endpoint` 458–466 menjawab `V1Create` sebelum lifecycle | **suite** |
| C17 | validation 4.2: `get_datetime` non-ISO → M7 | Registri: S-QUERY-05 dan S-META-09 (`dateutil`) → M5 | Satu port `dateutil` | Disamakan **M5** (S-DOC-15) |
| C18 | validation 4.2: Link ke DocType virtual → M6 | SPEC "Ditunda ke M7: Virtual DocType"; gaps M2 C17 | — | **M7** (S-DOC-16) |

### 3.2 Klaim berisiko yang dicek ulang ke oracle

Skrip: `scratchpad/m3-sintesis/{hooks.py,http_syn.py}`, log `out_syn.json`. Secret, `__frappe_exc_id`, dan
traceback disamarkan.

| # | Klaim (catatan) | Hasil |
| --- | --- | --- |
| V1 | Urutan hook (lifecycle 2.3–2.10) | **Cocok** [O-konsol, KT Submittable dan KT Parent, rollback]. Insert: `before_insert, before_naming, autoname, before_validate, validate, before_save, INSERT, after_insert, on_update, save_version, on_change`. Update: `before_validate, validate, before_save, UPDATE, on_update, save_version` (Version menjalani lifecycle insert penuh), `on_change`. Submit: `…, before_submit, UPDATE, on_update, on_submit, Version, on_change`. Cancel: `before_cancel, UPDATE, on_cancel, Version, on_change`. Delete: `on_trash, on_change, after_delete`, lalu `Deleted Document.db_insert` (`before_naming`/`autoname` dipanggil **dari dalam** `db_insert`), lalu `Comment` lifecycle penuh. KT Parent: `KT Child.before_naming/autoname` per baris sebelum `before_validate`; INSERT induk lalu tiap child |
| V2 | Bentuk `tabVersion.data` (lifecycle 2.16) | **Cocok** [O]. v1 PUT judul, `qty` 9→0, `rate` 5→7,5: `{"added":[],"changed":[["title","research-syn-a","research-syn-a2"],["qty","9",0],["rate","Rp 5,00","Rp 7,50"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}`. Nilai truthy diformat, falsy mentah; kompak, `sort_keys` |
| V3 | `frappe.client.set_value` falsy (writeapi 0.10) | **Cocok dengan tambahan** [O]. JSON `"value": 0` → `{qty: ""}` → DB `qty=0`, Version `["qty",0,""]`. Form `value=0` adalah string `"0"` (truthy) → Version `["qty","9","0"]`. Skenario harus menguji kedua transport |
| V4 | Pesan `LinkExistsError` (delete 2.5) | **Cocok** [O]. v1 DELETE dan `frappe.client.delete` KT Simple yang dirujuk KT Parent → 417. `exception`: `… Cannot delete or cancel because KT Simple <a href="http://oracle.localhost/desk/kt-simple/<n>"><n></a> is linked with KT Parent <a href="http://oracle.localhost/desk/kt-parent/KTP-00016">KTP-00016</a> ` (spasi di akhir). `_server_messages` menambah `rel="noopener noreferrer"`, `raise_exception: 1` |
| V5 | `DuplicateEntryError` dan Version amend (naming 2.10, delete 0.6) | **Cocok** [O]. Amend kedua dari `KTS-00008` → 409. `exception`: `frappe.exceptions.DuplicateEntryError: ('KT Submittable', 'KTS-00008-1', IntegrityError(1062, "Duplicate entry 'KTS-00008-1' for key 'PRIMARY'"))`. `_server_messages` satu entri `{"message":"KT Submittable <strong>KTS-00008-1</strong> already exists","as_table":false,"title":"Duplicate Name","indicator":"red"}` tanpa `raise_exception`. Version amend: `[["amended_from","","KTS-00008"],["name","KTS-00008","KTS-00008-1"],["docstatus",2,0]]` |
| V6 | `TimestampMismatchError` (lifecycle 2.11) | **Cocok** [O]. `frappe.client.save` dengan `modified` basi → 417, `_server_messages` merah `raise_exception: 1` dengan `__frappe_exc_id`, teks `Error: <n> (KT Simple) has been modified after you have opened it. Please refresh to get the latest document.` |
| V7 | Locking `tabSeries` dan 1020 (naming 2.7, suite 5.7) | **Cocok** [M]. Server MariaDB oracle (`innodb_snapshot_isolation=1`, `REPEATABLE-READ`). Koneksi A: consistent read pada tabel **lain**, koneksi B menaikkan baris seri lalu commit, A `SELECT … FOR UPDATE` → `ERROR 1020 Record has changed since last read`. Tanpa baca sebelumnya → lolos. `READ COMMITTED` → lolos. Baca baris yang sama lalu `FOR UPDATE` → 1020. Uji 50 paralel tidak diulang (naming 8 run [O][N]) |
| V8 | `idx` child tidak dinomori ulang (lifecycle 0.5, naming 2.12) | **Cocok** [O, O-konsol]. v1 POST KT Parent baris `idx` kosong, 7, kosong → DB 1, 7, 3. `creation` baris = induk. Respons membawa `"__unsaved": 1` per baris baru |
| V9 | Bentuk respons tulis (writeapi 0.1) | **Cocok** [O]. v2 POST/PATCH `{"data": …}` dengan `null` (`posting_date: null`). v1 PUT `data` tanpa null. v2 DELETE 202 `{"data":"ok"}`. `frappe.client.delete` 200 `{}` |
| V10 | CSRF user terbatas (writeapi 0.8) | **Cocok** [O]. Login cookie `user_limited` lalu `frappe.client.insert` tanpa token → 200. Setelah `GET /desk` → 400 `{"exc_type":"CSRFTokenError","_server_messages":"[…Invalid Request…]"}` tanpa `exception`. Dengan header token → 200 |
| V11 | Hapus dokumen yang tidak ada (C2) | Lihat C2 [O]. Untuk `user_limited` (punya `read`) |
| V12 | Waktu `delete_dynamic_links` (C1) | KT Parent ber-1 Version: 0,15 detik setelah v2 DELETE 202 masih 1 baris, setelah 3 detik 0. KT Simple ber-5 Version: segera setelah `frappe.client.delete` 200 masih 5, setelah 3 detik 0. `Deleted Document.owner` = user; satu Comment `Deleted` per dokumen |
| V13 | `savedocs` Cancel membalas "Saved" (lifecycle 2.7, hanya [O-konsol]) | **Cocok** [O]. Save → "Saved" (hijau, `localname` ada); Submit → "Submitted"; Cancel → **"Saved"** hijau, dan `docs[0]` **tanpa** `localname` (dokumen dimuat ulang dari DB). Detail `localname` belum dicatat lifecycle |
| V14 | Pengusiran sesi (C4) | Lihat C4 [S][O-DB] |
| V15 | Jangkauan Version per DocType fixture | [O-DB] `track_changes`: KT Simple 1, KT Parent 1, KT Submittable 1, lainnya 0 (KT Types, KT Single, KT Series, KT Tree, KT Owned, KT Public). KT Types punya Datetime/Time/Duration/Currency/Phone/Code/Attach/Password, tetapi tanpa Version |

### 3.3 Temuan Karat HEAD [K]

- **Baca DB sebelum penamaan** di `karat-doc/src/save.rs:insert`, urut kemunculan:
  1. `guard::check_save` sebagai statement pertama: `site_hooks` → `globals::installed_apps` (L1 ber-epoch), lalu
     `GUARD_SQL` (UNION delapan tabel konfigurasi, selalu ke DB);
  2. `defaults::new_doc_template` (`tabDefaultValue`, M2-D4 per request);
  3. `karat_perm::check_permission` untuk non-Administrator (roles per request);
  4. stub DNR di `naming.rs` (`SELECT … tabDocument Naming Rule`).

  Akibatnya, di bawah konkurensi Karat akan menjawab 1020 di jalur sesi, padahal oracle tidak. Bandingkan V7 dan
  naming 6.3.
- `save.rs:docstatus` memakai `num::cint`, dan pesan transisi tidak sah `"Invalid docstatus"`. Upstream memakai
  `int()` Python dan tuple `('Invalid docstatus', N)` [N validation].
- `save.rs:validate_links`: Link ke Single selalu dianggap ada (`(Some(link_meta.name), 0)`), apa pun nilainya
  [N validation: oracle 1146 500].
- `guard.rs:check_save` menolak setiap DocType ber-field Attach/Attach Image. Upstream hanya bertindak untuk field
  yang berubah dan bernilai URL file [S `file/utils.py` 339–]. Akibatnya semua skenario insert KT Types D-4 tanpa
  alasan.
- `pipeline.rs:sync_database` (690–705) hanya `commit_and_chain`/`rollback_and_chain`. Belum ada antrean
  after-commit. `Tx::commit_and_chain` dipanggil juga di tengah request (`karat-auth`, `rest/v2.rs`), jadi antrean
  harus menempel ke titik commit, bukan hanya ke akhir request.
- `karat-jobs` masih kosong (3 baris). Semua job after-commit M3 harus dijalankan tanpa worker.
- Graf crate: `karat-doc → karat-auth` (Fernet `crypto.rs` bisa dipakai enkripsi), `karat-doc → karat-sdk`. Trait
  controller tidak bisa di `karat-sdk` tanpa siklus [N lifecycle 6.1].

## 4. (c) Celah yang belum dipegang siapa pun

| ID | Celah | Dampak | Usulan |
| --- | --- | --- | --- |
| G1 | **Cache sisi tulis (lanjutan M2-D4)** untuk roles, user permissions, defaults, `masked_fields`, peta Document Naming Rule, dan hasil `GUARD_SQL`. Hanya naming.md yang menyebutnya, dan tanpa pemilik | Uji paralel gagal 1020 (V7). Tanpa cache lintas request, setiap insert membaca empat sampai enam query konfigurasi | M3-D5 dan M3-D14: baca konfigurasi lewat cache ber-epoch dengan miss dari koneksi lepas (`Tx::pool`). Pemilik: S6 (guard, hooks), S9 (perm, defaults), S7 (DNR, uji "statement pertama") |
| G2 | **Alat audit statement transaksi** untuk membuktikan bahwa statement pertama insert KT Series adalah `SELECT current … FOR UPDATE` | Regresi 1020 baru terlihat saat uji paralel di CI | `Tx` mencatat statement saat uji (S1), dan uji DB di S7 |
| G3 | **Fixture v3 gabungan**. validation (KT Validate), naming (autoincrement/UUID/DNR/`format:{field}`), delete (`allow_on_submit`, KT Ref Doc, `disabled`), dan writeapi (DocShare write) mengusulkan isi sendiri-sendiri | Empat jendela oracle, atau cakupan FR-DOC-5/7/9/11 tanpa difftest | Satu revisi fixture v3 di satu jendela (U1, plan S2), termasuk DocType ber-`track_changes` dengan Datetime/Time/Duration/Currency ber-`options` (V15) |
| G4 | **Penjadwalan ulang 13 stub** | Acceptance M3 tidak bisa hijau tanpa menarik pekerjaan M4–M7 | U2: pecah tujuh baris ke ID baru (plan bagian 4), S-AUTH-09 ditulis ulang ke M6 |
| G5 | **Divergensi `run_doc_method` 403** tidak ada di stub maupun skenario [N writeapi] | Desk memanggil method dokumen lewat jalur ini (`request.js:56`), jadi D-4 tersamar sebagai 403 | Skenario regresi `write/api/run_doc_method` dan perbaikan di S13 |
| G6 | **Format Version untuk Datetime/Time/Duration/Currency ber-`options`** (S-DOC-06) tidak terjangkau HTTP (V15) | Stub bisa "dihapus" tanpa bukti difftest | Fixture v3 (G3). Bila ditolak: corpus golden `format_value` dari konsol oracle sebagai uji unit wajib |
| G7 | **Antrean after-commit dengan commit di tengah handler** (`delete_bulk`, login, CSRF `/desk`). Hanya delete.md yang menyebutnya | Job item yang di-rollback ikut jalan, atau job item yang sudah commit hilang | M3-D4: antrean menempel ke `Tx`. `commit_and_chain` memindahkan yang tertunda ke daftar siap, dan `rollback_and_chain` membuang yang tertunda. Pemilik S1 (antrean dan eksekusi), pemakai S6 dan S12 |
| G8 | **Respons dibangun dari dokumen di memori.** Aturan ini hanya ada di jebakan writeapi | Implementasi yang membaca ulang DB memberi `0.0` alih-alih `0`, kehilangan `__unsaved`, atau `modified` child yang beda | M3-D10, dipegang semua tahap endpoint |
| G9 | **Skenario tulis yang ada** (`write/insert_simple_mandatory`) memakai `db_check` tabel penuh | Gagal di self-check oracle hidup dan dbdiff | Filter `where title like 'e2e-difftest-%'` (S3) |
| G10 | **`docs/upstream-map.md`** belum punya baris untuk `model/delete_doc.py`, `model/naming.py`, `core/doctype/version/version.py`, `utils/html_utils.py`, `client.py` (tulis), `api/v1.py`/`v2.py` (tulis), `model/create_new.py` | DoD milestone | Tiap tahap menambah barisnya, S16 memeriksa |
| G11 | **Errata SPEC** dari riset: FR-DOC-6 `idx` (E-11), bolak-balik "tiap malam" vs CI lokal (E-12), FR-DOC-4 "nilai lama" (dokumen baru memakai template default, mask selalu dari DB; E-13), FR-AUTH-6 M5 vs `_save_passwords` di jalur simpan M3 (E-14) | Pembaca SPEC menguji perilaku yang tidak ada | `docs/spec-errata.md` (S16). SPEC.md tidak diubah (pola U6 M2) |
| G12 | **Sisa lingkungan riset**: container `m3suite-eph-oracle` dan `m3suite-rt-redis` masih jalan (dicek 09.55 WIB); direktori `scratchpad/m3-suite/rt-sites` sebagian milik uid 1000; DB `karat_m3wa` dan `var/sites-karat_m3wa` masih ada; ±30 DB pribadi M2 (`karat_m2s*`, `karat_rf*`, `karat_rv*`, `karat_rw*`) | Disk root 87% (14 GB sisa); container sementara terhubung ke jaringan oracle | Bersihkan sebelum gelombang 1 oleh pemegang izin docker (`docker stop m3suite-eph-oracle m3suite-rt-redis`), drop DB pribadi lama (plan bagian 8) |
| G13 | **Pergantian tahun** ke 2027: kunci default KT Series menjadi `KT-SER-2027-` | Skenario yang menulis angka tahun atau mengandalkan kunci yang ada berubah | M3-D19: skenario bergerbang memakai `KT-.####` atau nama tangkapan |
| G14 | **Waktu CI.** `write/` di dua mode, dbdiff per skenario, uji paralel, dan bolak-balik menambah ±12–18 menit [N suite] di atas tahap difftest M2 (473–494 detik) | Iterasi lambat, `ci full` > 25 menit | Ukur di S15. Self-check `write/` tanpa `--repeat 2` di CI, dbdiff hanya untuk `write/**` |

## 5. (d) Risiko terbesar

| Risiko | Dampak | Mitigasi |
| --- | --- | --- |
| Paritas 1020 di uji paralel. Karat benar-benar paralel, dan setiap baca konfigurasi di transaksi sebelum `getseries` memicu 1020 (V7, 3.3) | Acceptance butir 3 gagal atau pola sukses berbeda dari oracle (50/50) | M3-D5/D14, uji DB "statement pertama" (S7), P1 bergerbang 50/50, dan varian informatif `user_limited` sesi KT Submittable (oracle 50/50 [N]) |
| Jendela fixture v3: restart dan rebuild oracle, snapshot baru, rekam ulang boot (sha guard S-BOOT-01 berubah karena `tabDocType` bertambah), dan pembangkitan ulang `read/meta/getdoctype_all_*` | Agen lain gagal, dan skenario M2 bisa berubah | Jendela eksklusif di gelombang 1 (S2) dengan `ci full` di akhir, seperti S2 M2 |
| Paritas byte sanitasi (nh3 0.3.7 = ammonia 4.1.4 + html5ever 0.39.0 [N validation]) | `_server_messages` dan nilai tersimpan beda di setiap pesan ber-`&`, `<`, dan HTML | Patok versi persis, corpus golden dari oracle (±200 masukan), uji jumlah allowlist |
| Job asinkron oracle (`delete_dynamic_links`) | `db_check` dan dbdiff setelah hapus flaky | `settle` berbatas waktu + tunggu antrean RQ oracle idle (hanya baca), dan Karat sinkron (DEV-29) |
| Lingkup controller melebar: membuka DocType inti "tanpa hook" atau menarik controller M5 ke M3 | Rentang atas perkiraan lewat 3× (aturan CLAUDE.md) | ADR 0004: promosi eksplisit dengan skenario, bukan otomatis; status `Unported` tetap D-4 di jalur simpan |
| Kerja paralel di satu working tree: commit lewat index sementara + `update-ref` tanpa nilai lama pernah menimpa tahap lain (laporan M2 bagian 9 butir 1) | Riwayat tidak konsisten, dan hunk tahap lain hilang atau terbalik | Skrip commit dengan `flock` dan `update-ref <ref> <new> <old>` (CAS), plus pemeriksaan path (plan bagian 8) |
| Bug upstream yang menyentuh keamanan (baris child induk lain dipindah UPDATE `WHERE name`) | Meniru berarti membuka celah tulis lintas dokumen | U5: deviasi (DEV-25) dengan skenario ber-`deviation`, atau tiru bila user memilih |
| Oracle dipakai bersama: counter `KTS-`/`''` bergerak, sesi, dan data `research-` agen lain | Self-check tidak stabil | `${uniq}`, `volatile`, `isolation: reset` hanya di run berpemulihan, dan P1 hanya di jendela CI |
| Perilaku khusus Python 3.14 (`email.utils.getaddresses` strict, `uuid7`, `json.loads` menerima `NaN`/`Infinity`) | Naik tag atau naik image oracle menggeser teks | Corpus dari interpreter oracle, dijalankan ulang saat naik tag (pola uji `cast_oracle.rs`) |

## Data yang ditulis ke oracle selama kritik ini

- Dibuat lalu dihapus lewat HTTP (token `user_limited`): KT Simple `sv19mni73m`, `t1lm6rhhkf`, `t1nti63n03`;
  KT Parent `KTP-00016` (3 baris KT Child); KT Submittable `KTS-00008`, `KTS-00008-1`, `KTS-00009`. Semua berjudul
  `research-syn-*`.
- Efek samping wajar hapus: 7 baris `tabDeleted Document` dan 7 `tabComment` `Deleted`. Version dokumen-dokumen itu
  sudah dihapus job oracle.
- `tabSeries`: `KTS-` 7 → 8 (`KTS-00009` di-revert, `KTS-00008` bukan nomor terakhir saat dihapus) dan `''` 15 → 16
  (`format:` tidak pernah revert). Pengembalian bersyarat (`UPDATE … WHERE current=…`) ditolak pengaman izin sesi ini,
  jadi counter dibiarkan. Nilai snapshot tetap `('',12) ('KT-',2) ('KT-SER-2026-',3) ('KTS-',7)`.
- Satu sesi cookie `user_limited`: login, `/desk` (token CSRF dibuat), lalu logout. Activity Log Login/Logout.
- Satu skrip `bench console` (`/tmp/m3syn_hooks.py` di container backend), seluruhnya di-rollback.
- DB pribadi `karat_m3syn` di server MariaDB oracle dibuat untuk V7 lalu di-drop. Seed tidak disentuh.
