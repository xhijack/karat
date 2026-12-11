# M4: kritik kelengkapan catatan riset dan celah

Pemeriksaan silang tujuh catatan riset M4 (`docs/m4/{boot,www,list,files,realtime,bench,acceptance}.md`) terhadap
SPEC "M4: Desk untuk user biasa (Gate 2)" (`SPEC.md:540-550`), `docs/stubs.md` (82 baris; 27 bertoken <= M4 dan 4
campuran), errata E-15 dan [ADR 0003](../adr/0003-stub-m1-melewati-m4.md) (empat syarat B+), K32
(`docs/m3/handoff-keputusan.md` Adendum 6, 22 butir sisa review L1), `docs/m3/report.md` bagian 7 dan 11,
`docs/gate1.md` bagian 9 dan 10, kode Karat HEAD `2db826c`, dan oracle v16.63.1 fixture v3 yang berjalan. Ditulis
11 Des 2026 sekitar 10.15–10.55 WIB. Format mengikuti [docs/m3/gaps.md](../m3/gaps.md); rencana kerja M4 dibangun dari
kritik ini dan belum ditulis.

Label:

- **[O]**: dicek ulang ke oracle saat menulis catatan ini lewat HTTP (`127.0.0.1:8020`, `Host: oracle.localhost`;
  token `user_limited` dan `user_perm`, sesi cookie Administrator, `user_limited`, `user_perm`, `user_website`).
  Dokumen `research-m4-gap-*`, semuanya sudah dihapus (bagian akhir).
- **[O-sock]**: klien socket.io transport polling (Python, skrip scratch) ke oracle, dua socket bertoken.
- **[O-DB]**: `SELECT` hanya-baca ke DB oracle.
- **[K]**: binary `target/debug/karat` HEAD `2db826c` di `127.0.0.1:18398`, DB pribadi `karat_m4r8` dari snapshot
  (DB, user DB, `var/sites-karat_m4r8`, dan kunci Redis-nya sudah dihapus, proses sudah dimatikan).
- **[S]**: dari membaca `reference/frappe` (path relatif ke `reference/frappe/`).
- **[R]**: dari dokumen atau berkas repo Karat (dibaca, tidak dijalankan).
- **[N]**: klaim catatan lain yang tidak saya ulang.

## 0. Ringkasan

1. **Setiap FR M4 punya catatan pemegang**, tetapi enam wilayah dipegang lebih dari satu catatan dengan usulan berbeda:
   - Comment `Attachment`/`Attachment Removed`, `notify_change`, docinfo ber-Comment, dan hook Comment: empat catatan
     (files, list, realtime, acceptance).
   - `get_docinfo` dan `get_user_info_for_viewers`: tiga catatan.
   - S-BOOT-26 (`SessionBootFailed`): boot W12 dan www W10.
   - `delete_items` > 10 dan event-nya: list W10 dan realtime R9.
   - harness multipart, klien socket.io polling, dan pemulihan berkas: files, realtime, dan acceptance.
   - spec E2E `desk-realtime-two.spec.ts`: dua versi berbeda dengan nama file sama (acceptance 7.3, realtime 7.4).

   Rencana wajib menetapkan satu pemilik per wilayah (bagian 3.1).
2. **16 klaim berisiko dicek ulang** (bagian 3.2, V1–V16). Dua belas cocok. Empat membuktikan klaim catatan salah
   atau tidak lengkap:
   - acceptance 2.3 butir 4: "hapus File → `doc_update` induk". Salah: hanya dua `docinfo_update` [O-sock V4].
   - acceptance 7.3 spec 3 langkah d: "lampiran tampil di sidebar B" lewat realtime. Salah: `docinfo_update` hanya
     menyegarkan timeline (`form.js:2447-2478`) [S V16]; files.md benar.
   - acceptance 7.3 spec 3 langkah c: `doc_viewers` memuat kedua user saat A dan B ada di **dua proses** Karat.
     Bertentangan dengan keputusan realtime 5 (viewer dihitung per proses), jadi langkah ini pasti gagal di Karat (C6).
   - www 2.9 dan SPEC FR-API-8: "empat endpoint wajib-POST". Himpunan empat itu tidak unik: `reset_password` dan
     `update_password` juga `allow_guest` + POST dan menolak GET identik di oracle dan Karat [O][K][S V7].
3. **Jalur kritis acceptance 1 adalah boot non-Administrator.** `GET /desk` sebagai `user_limited` 501 dan token CSRF
   tidak pernah dibuat [K V2]. Semua E2E (list, files, realtime, www, `write/api/csrf_user_desk`) menunggu port boot
   ±5.000 baris (boot.md bagian 8).
4. **31 baris registri <= M4 punya pemilik**, tetapi baris yang ADR 0003 tandai "masuk rencana M4" atau "dinilai di
   rencana M4" sebagian tidak dipegang siapa pun: S-HTTP-08, bagian non-`rate_limit` S-HTTP-13, ekor S-MISC-01,
   setup wizard S-AUTH-13, `as_csv` S-HTTP-21, kata "dinilai" di S-QUERY-07/08, dan hook Notification Settings/Event
   di S-PERM-01 (G1). Dua catatan memakai ID stub baru yang sama (S-DESK-02, C4), dan nomor errata baru saling
   berebut (E-16, C5).
5. **Fixture v4 diusulkan enam catatan dengan definisi yang saling bertabrakan**: `KT Restricted` vs `KT Admin Only`,
   dua definisi `KT Attach`, dan dua perubahan atas `user_perm` (User Permission baru dan `block_modules`) yang
   mengubah perilaku `user_perm` di skenario M2/M3 dan ekspektasi E2E `desk-user-perm` (C13).
6. **Celah tanpa pemilik** (bagian 4), antara lain:
   - aset `node_modules` runtime (`ace-builds` dan lima paket lain) 404 di Karat [O][K V14];
   - form "My Settings" (User) user terbatas 501 di Karat karena child table virtual `active_sessions` [K V9];
   - sisa L5-02 `karat-db` (`docs/m3/report.md` bagian 11);
   - anggaran waktu CI M4;
   - butir DoD (`docs/upstream-map.md`, `CHANGELOG.md`, `TODO`);
   - pemilik penulisan laporan Gate 2.
7. **NFR-2 belum punya protokol yang disepakati.** Dua catatan mengukur titik yang sama dengan baseline oracle yang
   berbeda 2,3× (263 vs 586–665 rps, C11). Di build debug, p99 `getdoc` c=1 Karat sedikit lebih lambat dari oracle
   di kedua catatan. Memori kasus terburuk 177–191 MB (debug). Build release butuh izin orchestrator.
8. **Ukuran**: jumlah perkiraan produksi tujuh catatan sekitar 17–20 ribu baris Rust setelah harness ganda dibuang,
   ditambah ±1.000 baris bila K-a (widget data) masuk. Dengan laju M3 (±23,8 ribu baris dalam 4,2 H) itu sekitar
   3–3,5 H, di atas revisi Gate 1 (2,5–3 H) tetapi di bawah ambang 3× CLAUDE.md. Keputusan K-a/K-b (boot), K-1/K-3
   (list), PIL/PDF/ZIP (files), dan lingkup mesin website (www Q-W1) bisa mendorongnya ke atas.
9. **Risiko terbesar** (bagian 5): port boot di jalur kritis, jendela fixture v4 eksklusif, E2E di oracle hidup
   (counter `KTS-`, berkas di disk, flake `ECONNRESET` subscribe), target 3× yang belum terbukti, dan pelebaran lingkup
   (Comment ditarik dari M5, Report dari M6, mesin website umum vs non-goal `SPEC.md:74`).

## 1. Sumber yang dibaca

- Catatan M4: ketujuh `docs/m4/*.md` (bagian 0, 2, 4, 5, 6, 7, 8 dibaca rinci; bagian 3 dicek per klaim).
- SPEC.md: Scope dan Non-goals (`:59-75`), "Ditunda ke M7" (`:77-83`), FR-API (`:332-343`), FR-DESK (`:345-361`),
  FR-RT (`:372-379`), tabel controller (`:404-412`), NFR (`:454-467`), M4 (`:540-550`), strategi testing (`:592`).
- `docs/stubs.md` (82 baris), `docs/spec-errata.md` E-15, ADR 0003 (tabel "Registri yang bertahan melewati M4" dan
  "Pengecualian biaya bernama"), `docs/m3/handoff-keputusan.md` Adendum 6 (K32), `docs/m3/report.md` bagian 7 dan 11,
  `docs/gate1.md` bagian 9–10, `docs/deps.md`, `scenarios/desk/` (17 file; 7 memuat langkah yang oracle jawab 500).

Upstream yang dibuka untuk memutus konflik [S]:

| Path: fungsi | Baris | Untuk |
| --- | --- | --- |
| `realtime/handlers.js`: `socket.has_permission`, `doctype_subscribe`, `doc_subscribe`, `doc_close` | 14–29, 35–39, 60–64, 87–101 (`filter` tanpa `return` 93) | izin subscribe: `name \|\| ""` berarti cek level DocType |
| `frappe/realtime/__init__.py`: `emit_via_redis`, `has_permission`, `get_user_info` | 107–122, 126–128, 151– | kanal `events` di `redis_queue`; `has_permission(doctype, doc=name, throw=True)` |
| `frappe/permissions.py: has_permission` | 135–152, `false_if_not_shared` 179–207 (201) | tanpa `doc`, satu share bertipe sama sudah cukup |
| `frappe/handler.py`: `logout`, `web_logout`, `upload_file`, `check_write_permission` | 116–131, 244–258 | FR-API-8; izin upload tanpa `docname` |
| `frappe/core/doctype/user/user.py`: `update_password`, `reset_password` | 1129, 1415 | `allow_guest` + `methods=["POST"]` di luar "empat" |
| `frappe/www/desk.py: get_context` | 48–65 | token CSRF dibuat sesudah `frappe.sessions.get()` |
| `frappe/public/js/frappe/form/form.js` (`docinfo_update`) | 2447–2478 | hanya `docinfo[dt][dn][key]` dan `timeline.refresh()` |
| `frappe/core/doctype/file/file.py`: `on_trash`, `add_comment_in_reference_doc` | 319–326, 1034–1040 | hapus File tidak mengirim `doc_update` induk |
| `frappe/desk/form/utils.py: remove_attach` | 21–24 | hanya `frappe.delete_doc("File", fid)` |
| `frappe/desk/doctype/workspace_sidebar/workspace_sidebar.py` | docstring 4–15, `validate` 44–60 | "inert archive", baris baru ditolak |
| `frappe/public/js/frappe/ui/toolbar/awesome_bar.js` | 183–184, 352–356 | `awesomebar_search` hanya bila `boot.has_awesomebar_search` |
| `frappe/hooks.py` (`permission_query_conditions`, `has_permission`) | 135–205 | daftar DocType ber-hook izin, termasuk Flow Agent/Model/Run/Session/Skill |

## 2. (a) Cakupan acceptance dan FR M4

### 2.1 Acceptance M4 → catatan → celah

| Acceptance | Catatan pemegang | Celah |
| --- | --- | --- |
| 1. E2E user terbatas: hanya DocType diizinkan yang terlihat, Link autocomplete, submit dan cancel KT Submittable, upload lampiran | boot (W1–W11), www (W1, W13), list (W1–W3, W11–W12, W15), files (5.1), realtime (R8), acceptance (A1–A6, A14, spec 7.3 butir 1–2) | (1) Semua bergantung pada boot non-Administrator [K V2]; list 5.5 dan files 5.1 menyebutnya prasyarat. (2) Bukti negatif "hanya DocType diizinkan" di modul fixture butuh DocType KT yang tidak terbaca KT User; dua usulan berbeda (C13). Fixture v3 hanya membuktikannya lewat DocType inti [O V1]. (3) Upload menarik controller Comment sempit dan pecahan S-DOC-10, padahal SPEC menaruh Comment di M5 (`SPEC.md:411`); empat catatan memegangnya (C1). (4) KT Submittable di oracle hidup menggeser counter `KTS-` (C15, Q-A2). (5) Form User "My Settings" 501 di Karat [K V9]; spec tidak boleh membukanya, atau ini dicatat di Gate 2. (6) Form KT Validate memuat `ace-builds` yang 404 di Karat [O][K V14], jadi muncul error console. (7) Ketik di awesomebar aman selama `boot.has_awesomebar_search` palsu; `awesomebar_search` sendiri 501 di Karat (oracle 200 `[]`) [O][K][S] |
| 2. Dua browser: perubahan di satu sisi muncul di sisi lain lewat realtime | realtime (R1–R13), acceptance (A7–A8, spec 7.3 butir 3) | (1) Dua versi `desk-realtime-two.spec.ts` (C9). (2) Langkah `doc_viewers` lintas proses bertentangan dengan keputusan per proses (C6). (3) Asersi sidebar lampiran B salah (C7, V16). (4) `get_user_info_for_viewers` wajib terbit bersamaan dengan `doc_viewers` (realtime 0.4). (5) Klien socket.io polling harness diusulkan dua kali: realtime ±600 baris dan acceptance H4 (G8). (6) Flake `ECONNRESET` loopback oracle saat subscribe beruntun [N realtime] menuntut jeda antar-subscribe di spec dan skenario |
| 3. `docs/stubs.md` tanpa stub M1 (dibaca menurut E-15) | acceptance 5.3–5.4 (tabel 82 baris), tiap topik bagian 5.3 | (1) Baris "masuk rencana M4"/"dinilai" tanpa pemilik implementasi (G1). (2) Tabrakan ID S-DESK-02 (C4). (3) Aturan `stub_registry` 7–9 (jangkar, kelas guard, larangan "dinilai") belum ada; gerbang M4 sekarang gagal di 31 baris [N acceptance]. (4) Syarat (4) "nol 5xx" bertentangan dengan suite `desk/`: 7 dari 17 file memuat langkah yang oracle jawab 500 [R] (Q-A1, errata usul C5). (5) Kolom "Dihapus di" 49 baris lewat M4 harus ditulis ulang dengan `path:baris` (tahap "acceptance (kolom)") |
| 4. `docs/bench.md` hasil NFR-2 | bench (B1–B10), acceptance 5.8 | (1) Build release butuh izin orchestrator dan target di `/mnt` (B1, Q-A7). (2) Titik ukur belum disepakati: sesi vs token, Administrator vs `user_limited`; rasio debug berkisar 1,2–1,76× tergantung titik [N bench 3.1]. (3) Baseline oracle dua catatan berbeda 2,3× (C11). (4) p99 `getdoc` c=1 Karat 1,02–1,13× lebih lambat di debug. (5) Definisi memori idle belum tertulis; kasus terburuk 177–191 MB debug. (6) Oracle bawaan 2 worker × 4 thread; pembanding yang disetel butuh keputusan user |
| 5. Laporan Gate 2: kecepatan, biaya, deviasi, rekomendasi | bench 3.2, 7.6–7.7; acceptance 5.6 (data K32) | (1) Tidak ada pemilik penulis laporan (orchestrator). (2) Metrik "token subagen" laporan sebelumnya salah ukur (konteks panggilan terakhir, bukan konsumsi; ±70×) [N bench]; laporan Gate 2 harus memakai metode 7.7. (3) Daftar keputusan user yang menumpuk untuk Gate 2: pengecualian bernama tambahan (Q-A3, Q-W2), PIL/PDF/ZIP (files), Excel (K-3), K-b, non-goal website (Q-W1), tafsir syarat (4) (Q-A1) |
| DoD: CI full hijau HEAD, docs mutakhir, CHANGELOG, tanpa `TODO` tanpa issue | acceptance H8 (`KARAT_MILESTONE=M4`); sebagian topik menyebut `docs/upstream-map.md` (boot, files, realtime, www) dan `CHANGELOG.md` (realtime) | (1) Tidak ada perkiraan waktu CI M4 (G9). (2) `upstream-map.md` untuk modul list/search, aksi list, dan harness tidak disebut. (3) Aturan `TODO` tidak disebut siapa pun. (4) Nomor DEV baru (website non-goal, cache HTML, Flow/`open_in_editor`, `doc_viewers` per proses, PIL, ZIP, Error Log bulk, perluasan DEV-29) belum dibagi (G6) |

### 2.2 FR M4 → catatan → celah

| FR | Catatan | Celah atau catatan kritik |
| --- | --- | --- |
| FR-DESK-1 shell `/login`, `/desk`, `/desk/*` | www (W1–W5, W9–W13), boot | Shell `user_limited` sudah identik dengan oracle kecuali Flow launcher [N www]; penghalang tunggal boot [K V2]. Lingkup "mesin website umum" (W2/W3: `/me`, 404, error, message, logout) bertentangan dengan non-goal `SPEC.md:74` (C16). Respons Website User `/desk` Karat sekarang JSON untuk XHR, oracle selalu HTML [O][K V15] |
| FR-DESK-2 boot lengkap tanpa error console | boot (W1–W11) | Isi boot terverifikasi per user [O V1]. Guard S-BOOT-14/16 harus bebas user. Titik invalidasi `bootinfo` (DocShare, User Permission, `clear_cache`) belum punya daftar uji. `get_notification_settings` menulis dan commit di `GET /desk` untuk user tanpa Notification Settings (W9); jalurnya hanya teruji dengan user fixture v4 baru |
| FR-DESK-3 form `getdoctype`/`getdoc`/`savedocs` (Save, Submit, Cancel, Update) | list (W11–W12), files (Comment), acceptance | Cancel Desk rusak sejak M3 karena `get_submitted_linked_docs` 501 [K V13]. `getdoc` dokumen ber-Comment apa pun (Shared, Attachment) 501 [K V9]; `get_docinfo` tanpa satu pemilik (C2). Form User "My Settings" 501 (child table virtual, jangkar M7) tidak dicatat siapa pun (G5) |
| FR-DESK-4 list, `get_count`, list settings, group-by sidebar, Report Builder | list (W4–W10, W14) | Report View gagal untuk user mana pun bila ada kolom Link berjudul [K V13]. Report Builder Save butuh controller Report (M6, `SPEC.md:412`, K-1). Excel tanpa jangkar (K-3). `submit_cancel_or_update_docs` 20..500 dan `delete_items` > 10 berjalan sinkron tanpa worker (K-6, perluasan DEV-29) |
| FR-DESK-5 `search_link`, `validate_link` | list (W1–W3) | Nama v16 `validate_link_and_fetch` [O V6], errata E-16. Hasil untuk `user_perm` bergantung `reference_doctype` lewat `applicable_for` [O V6]. `search_link` dengan `query` tak valid menjawab HTML 404 lewat `respond_as_web_page`, jadi bergantung www W5. Regex IGNORECASE Python vs crate `regex` di jalur `translated_doctype` belum diuji untuk non-ASCII |
| FR-DESK-6 sidebar dan desktop | boot (W1–W12, K-a..K-d) | Teks SPEC "Workspace Sidebar" menunjuk DocType arsip mati [O-DB][S V12] (errata). K-a (widget data) dan K-b (editor navigasi) belum diputus. Tiruan bug 1064 PQC Number Card [O V11]. Dependency `sha1`. Urutan tie MariaDB pada item sidebar menuntut SQL berbentuk identik |
| FR-API-6 `/assets`, `/files`, `/private/files` | files (5.1), www (404 `/files` hilang), list (catatan `ace-builds`) | `/private/files` dan izinnya terverifikasi [O V5]. **Aset `node_modules` runtime tidak punya pemilik** (G2, V14). `/files` yang hilang menjawab halaman 404 website, jadi bergantung www. Tabel `mimetypes` Python dibangkitkan dari container dan harus dibangkitkan ulang saat naik image |
| FR-API-7 `upload_file` multipart → File | files | Keputusan PIL/PDF/ZIP tanpa jangkar SPEC. Guest `POST` multipart: oracle 403, Karat 501 [O][K V5]. Parser multipart gaya Werkzeug ditulis sendiri (tanpa crate). Body sampai 25 MiB dibaca ke memori per request |
| FR-API-8 empat endpoint wajib-POST menolak GET | www (W6–W8) | Penolakan GET sudah setara untuk keempatnya dan dua endpoint guest POST lain [O][K V7]. Himpunan "empat" tidak unik di source. Belum ada skenario. Sisi POST `web_logout`/`send_login_link` masih D-4 |
| FR-RT-1 `/socket.io` per site, auth `sid` | realtime (R5, R6, R10) | Identitas dibaca ulang setiap subscribe (sid mati = Guest) [N]. Namespace anak socketioxide tidak dibersihkan (R10). Karat mengirim `ping` sebelum ack CONNECT dan memakai sid socket = sid engine [N acceptance] |
| FR-RT-2 room dan event upstream | realtime (R5) | Izin penerima ditetapkan saat subscribe dan `list_update` membocorkan nama dokumen ke `user_perm` [O-sock V3]; harus ditiru. Bug Node (`doc_close`, `doc_open` ganda) diusulkan ditiru |
| FR-RT-3 `publish_realtime` dengan opsi after-commit | realtime (R1, R4, R9) | Jalur segera (`progress`, `msgprint` di `delete_bulk`) harus emit di tengah handler, bukan diantrekan ke akhir request (C10). Klausa `clear_cache` S-DOC-09 bertabrakan dengan cache User bench B7 (C17) |
| FR-RT-4 antar-proses lewat Redis pub/sub | realtime (R2, R3, R12) | `redis_queue` adalah key config baru (eksplisit seperti M2-D1), kanal `<db_name>\|events`. `doc_viewers` per proses menjadi DEV, dan itu bertentangan dengan E2E acceptance (C6) |
| Controller File (`SPEC.md:410`) | files | Prasyarat lintas topik: Comment sempit (C1), `AfterRollback` aksi berkas, tempat atribut non-field biner di `DocState` [N files 4]. Pecahan S-DOC-17 dan S-DOC-12 |
| NFR-2 (acceptance 4) | bench | Lihat acceptance 4 di 2.1 dan C11 |

## 3. (b) Klaim yang bertentangan dan pengecekan ulang

### 3.1 Konflik antar catatan

| ID | Klaim A | Klaim B | Bukti | Putusan usul |
| --- | --- | --- | --- | --- |
| C1 | files 5.1: Comment `after_insert`/`on_update` untuk `Attachment` dan docinfo ber-Comment adalah prasyarat lintas topik | list W12/W13 (`add_comments` tipe non-`Comment`, `get_document_comments`, hook Comment); realtime R9 (`notify_change`); acceptance A5 (pemilik files) | [O-sock V4]: upload memicu Comment `Attachment` dan dua `docinfo_update`. `SPEC.md:411` menaruh controller Comment di M5 | **Satu pemilik**: tahap files untuk controller Comment sempit (`Attachment`, `Attachment Removed`), dipromosikan lewat ADR 0004 varian D+ seperti K6 dan dicatat di "Beda dari SPEC". list memegang pembacaan docinfo (`add_comments`, hook Comment), realtime hanya API `publish_realtime` |
| C2 | files 5.1: `get_docinfo` whitelisted | realtime R8: `get_user_info_for_viewers`; acceptance A6: "files / realtime" | Keduanya dipanggil Desk di alur acceptance [N acceptance 3.1] | Satu tahap "form/docinfo" bersama C1 (`frappe.desk.form.load.*`) |
| C3 | boot W12: S-BOOT-26 (`SessionBootFailed`) | www W10: S-BOOT-26 | Registri menulis "M5 (FR-CLI migrate)", ADR 0003: "tanpa jangkar, masuk rencana M4" | **www** (butuh ErrorPage); boot hanya menyediakan titik bungkus di `session_boot`. Kolom registri yang basi dikoreksi saat baris dihapus |
| C4 | boot 5.3: S-DESK-02 = `get_desktop_page` workspace tidak ada (Error Log M5) | list 5.3: S-DESK-02 = `search_widget` dengan `query` tak terdaftar | Tabrakan ID | Rencana membagi nomor: S-DESK-02 list (`query`), S-DESK-03/04 list (Excel, `save_report`), S-DESK-05 boot |
| C5 | list K-5: errata E-16 = `validate_link` → `validate_link_and_fetch` | boot K-d: errata baru "Workspace Sidebar" tanpa nomor; acceptance Q-A1 (tafsir syarat 4 E-15) dan Q-A6 (= E-16) | V6, V12, V7 | Usul urutan: E-16 FR-DESK-5, E-17 FR-DESK-6, E-18 tafsir syarat (4) E-15, E-19 FR-API-8 (himpunan endpoint). User memutuskan |
| C6 | acceptance 7.3 spec 3: konteks A ke Karat proses 1, B ke `KARAT_URL_B` (proses 2); langkah c: `doc_viewers` memuat kedua user | realtime 5.1 keputusan 5: viewer dihitung per proses (adapter lokal), lintas proses = DEV/M7 | [S] `handlers.js` `notify_subscribed_doc_users` membaca `socket.nsp.adapter.rooms` lokal | Langkah `doc_viewers` dijalankan dalam satu proses. FR-RT-4 dibuktikan lewat `doc_update`/`list_update` antar-proses (realtime 7.4 opsional, R12) |
| C7 | acceptance 7.3 spec 3 langkah d: "lampiran tampil di sidebar B" | files 2.1/surprise: sidebar lampiran browser lain tidak diperbarui | [S V16] `form.js:2447-2478` | **files**. Asersi diganti: entri `attachment_logs` di timeline B |
| C8 | acceptance 2.3 butir 4: hapus File → dua `docinfo_update` **ditambah `doc_update` induk** | files, realtime: hanya `docinfo_update` | [O-sock V4], [S] `file.py:319-326` | **files/realtime** |
| C9 | acceptance 7.3 spec 3 (A membuat dokumen, B di list/form, viewer, lampiran) | realtime 7.4 (dua form baru, `qty`, A dirty → `__needs_refresh`, list) | Nama file sama `e2e/tests/desk-realtime-two.spec.ts` | Satu file milik realtime; langkah gabungan dari kedua catatan setelah C6 dan C7 |
| C10 | list W10/K-6: `delete_items` > 10 lewat job after-commit, sinkron sebelum respons | realtime 0.5, 2.1, R9: `progress` dikirim segera (bukan after-commit), urutan `progress(1), list_update(1), …`; Karat yang flush di akhir request akan berbeda urutan | [N realtime e3] | `publish_realtime(after_commit=False)` Karat menerbitkan ke Redis saat dipanggil; antrean after-commit di-flush per `commit_and_chain` (M3-D4). Keduanya kontrak tahap realtime yang dipakai list |
| C11 | acceptance 0.11/5.8: list KT Simple c=8 oracle 263 rps, Karat 471 (1,8×); p99 `getdoc` c=1 24,8 vs 26,7 ms; "NFR-2 belum punya pemilik" | bench 3.1: titik sama oracle 586–665 rps, Karat 738–835 (1,2–1,3×); p99 21–22 vs 22,4–24,9 ms | Dua pengukuran berbeda tanpa protokol bersama | **bench** pemilik dan protokolnya (oha, tiga ulangan berselang-seling, jendela sepi). Selisih 2,3× pada oracle = derau host atau beda titik; laporkan sebagai risiko |
| C12 | bench B2: oha alat, tidak masuk `docs/deps.md` | acceptance 5.8: catat di `docs/deps.md` bagian alat | — | **bench** (aturan deps untuk crate Cargo); versi dan sha256 di `docs/bench.md` |
| C13 | acceptance F1 `KT Restricted`; F2 `KT Attach` (Link `restricted`, Link `tree`, `masked_amount`, tanpa child); F3 `KT Attach Public` `max_attachments=1` | realtime 5.4 `KT Admin Only`; files 5.4 `KT Attach` (Link `simple`, child `KT Attach Row`, `max_attachments=3`, `protect_attached_files=1`) dan `KT Attach Public` tanpa batas; list 5.4 butir 9 (User Permission `user_perm` atas KT Submittable/KT Titled) dan boot 5.4 butir 9 (`block_modules` `user_perm`); list butir 5 (`_user_tags` "pada beberapa KT Simple") | [O V6]: E2E `desk-user-perm` dan skenario M2/M3 bergantung pada himpunan User Permission `user_perm` sekarang | Satu DocType terlarang; satu `KT Attach` gabungan. Variasi izin baru memakai **user uji baru** (`user_perm2`), bukan mengubah `user_perm`. Seed baru berawalan `kt4-` (aturan acceptance), tidak menyentuh seed lama |
| C14 | ADR 0003: S-HTTP-08 "dijadikan fail-closed bila `log_api_requests=1`" | www 5.3, acceptance butir 6: port ±15 baris lewat `deferred_insert` | Upstream `api/__init__.py:47-56` [N www] | Port (setara oracle yang scheduler-nya mati, antrean ikut S-MISC-04). Pemilik belum ada (G1) |
| C15 | acceptance 7.3 dan Q-A2: E2E memakai KT Submittable asli, `afterAll` mengembalikan counter `KTS-` | list 5.4 butir 10: KT Submittable kedua bernama hash untuk oracle hidup | Teks acceptance SPEC menyebut `KT Submittable` | KT Submittable asli di run berpemulihan. Di oracle hidup menunggu Q-A2; revert gagal bila agen lain membuat `KTS-` di sela run |
| C16 | www W2/W3: mesin website umum (`TemplatePage`, `/me`, 404, error, message, logout) | `SPEC.md:74` non-goal "Hanya halaman login yang dibuat"; Gate 1 bagian 9 "render website umum" di M4; registri S-WWW-01 M4 | — | Keputusan user (www Q-W1). Usul minimum: NotFound, NotPermitted, Error, dan message yang dicapai jalur M4 (S-HTTP-04, `/files` hilang, Website User `/desk`, `web_logout`, `search_link` query tak valid). `/me` dan TemplatePage umum dinilai biayanya |
| C17 | realtime 5.3: klausa `clear_cache`/`clear_document_cache` S-DOC-09 dihapus bila Karat tanpa cache dokumen | bench B7: cache info User membuat `clear_document_cache` nyata | — | Klausa baru dihapus setelah keputusan B7. Bila B7 diambil, pemiliknya bench |
| C18 | acceptance tabel 5.3 menulis "Gate 2 (Q-A4)" untuk pengecualian bernama; 5.7 menulis Q-A5 untuk `unbounded_depth`; A3 dan A11 "belum ada pemilik" | Daftar pertanyaan acceptance: Q-A3 = pengecualian, Q-A4 = `unbounded_depth`, Q-A5 = pemilik Link/cancel; list W1/W3/W11 dan bench.md sudah memegangnya | [R] | Rencana memakai nomor daftar pertanyaan. A3, A11, dan Q-A5 terjawab: list dan bench |

### 3.2 Klaim berisiko yang dicek ulang

Skrip di `/tmp/claude-1001/s/655688306844/scratchpad/m4-plan/gaps/` (`boot.py`, `probes.py`, `post_only.py`,
`kprobe.py`, `rt.py`, `csrf.py`, `jsonkey.py`, `web.py`, `userdoc.py`). Cookie, token CSRF, dan secret disamarkan.

| # | Klaim (catatan) | Hasil |
| --- | --- | --- |
| V1 | Isi boot user terbatas (boot 0.3, 2.12; acceptance 2.1) | **Cocok** [O]. 90 key untuk ketiga user. `user_limited` dan `user_perm` identik untuk semua key navigasi: `can_read` 69 (17 KT), `page_info` 7, `allowed_reports` 0, `workspaces.pages` 7 (Build, Website, Integrations, Automation, Printing, System, Email; `has_access` false, `has_create_access` true), `module_sidebars` 13, `canonical_shell` DocType 69/Report 0/Page 3/Dashboard 0, `home_shell` Build, `app_data` dua app `on_apps_screen` false, key `desktop_icons` absen. Administrator: 229, 15, 9, 9 workspace, 15 shell, 229/9/9/0, `frappe` `on_apps_screen` true. HTML `/desk` 100.679 / 101.326 / 173.732 byte |
| V2 | `/desk` non-Administrator dan CSRF (boot 0.1; www 0.3, 2.8) | **Cocok** [O][K][S `www/desk.py:58-65`]. Oracle, sesi cookie `user_limited`: `POST frappe.client.get_count` tanpa token sebelum `/desk` → 200; sesudah `/desk` → 400 `CSRFTokenError`; dengan header token → 200. Karat: `/desk` 501 (111 byte), token tidak dibuat, POST sesudahnya tetap 200. `write/api/csrf_user_desk` lulus begitu boot nyata, tanpa kode CSRF baru |
| V3 | Izin penerima realtime dan kebocoran `list_update` (realtime 0.2, 2.3–2.4) | **Cocok** [O][O-sock][S]. HTTP `frappe.realtime.has_permission` token `user_perm`: KT Simple `name=""` → 200 `true`; `kt-simple-seed-2` → 403. Socket `user_perm` `doctype_subscribe` KT Simple, lalu `user_limited` insert/update/hapus `p0drjgurvi`: `user_perm` menerima tiga `list_update` berisi nama yang tidak boleh ia baca; `doc_subscribe`-nya ditolak (tanpa `doc_update`). Socket `user_limited`: `doc_update` lalu `list_update` (urutan sesuai), hapus mengirim `doc_update` dengan `modified` lama. Event tiba sebelum atau bersamaan dengan respons HTTP penulis |
| V4 | Event lampiran (files 0.5; realtime 2.4; acceptance 2.3) | **Sebagian** [O-sock][S]. Upload privat ke KT Simple: `docinfo_update` `add` lalu `update` (`comment_type: Attachment`, `"__unsaved": 1`) ke room dokumen. `DELETE /api/resource/File/<n>`: `docinfo_update` `add` lalu `update` (`Attachment Removed`), **tanpa `doc_update` induk**; `doc_update` berikutnya baru muncul saat KT Simple dihapus 1,5 detik kemudian. acceptance 2.3 butir 4 salah |
| V5 | `upload_file` dan izin File (files 2.3, 2.5; acceptance 2.2) | **Cocok** [O][K][S]. Token `user_limited` mengunggah privat ke dokumennya → 200, File `is_private` 1, `file_type` TXT, `folder` Home/Attachments. `GET /private/files/<n>`: pemilik 200 `text/plain`, `Cache-Control: private,max-age=3600,stale-while-revalidate=86400`; `user_perm` 403 HTML `no-store,no-cache,must-revalidate,max-age=0`; Guest 403. List File `user_perm` (filter `attached_to_name`) → `[]`. List Comment `user_limited` → 403 (KT User tanpa DocPerm Comment), padahal docinfo memuat `attachment_logs`. Guest `POST` multipart: oracle 403, Karat 501. Upload tanpa `docname` lolos bila user punya satu share `write` bertipe sama (`permissions.py:201`), cocok dengan files |
| V6 | `search_link` dengan User Permission (list 2.2; acceptance 2.6) | **Cocok dengan tambahan** [O]. Token `user_perm`, KT Simple: `reference_doctype=KT Validate` → `kt-m2-002`, `kt-simple-seed-1`; tanpa `reference_doctype` → dua yang sama; `reference_doctype=KT Parent` → tiga (`+kt-simple-seed-3`, `applicable_for` KT Parent). `user_limited` → 20 baris (`page_length` 20). `ignore_user_permissions=1` untuk field tanpa flag → 417 `ValidationError`. `validate_link_and_fetch` `kt-simple-seed-2`: `user_limited` `{"name":…}`, `user_perm` `{}`. `frappe.client.validate_link` → 417 "has no attribute 'validate_link'". Skenario dan E2E `user_perm` wajib memvariasikan `reference_doctype` |
| V7 | FR-API-8: empat endpoint wajib-POST (www 0.1, 2.9) | **Cocok untuk keempatnya, tetapi himpunannya tidak unik** [O][K][S]. GET Guest ke `logout`, `web_logout`, `upload_file`, `frappe.www.login.send_login_link` → 403 `PermissionError` "Not permitted" di oracle dan Karat. `frappe.core.doctype.user.user.reset_password` dan `update_password` (`user.py:1415`, `:1129`, keduanya `allow_guest` + POST) memberi 403 identik di kedua sisi. Source memuat 15 fungsi guest POST-only (termasuk OAuth ×4, Flow ×4, Studio ×1) dan 72 deklarasi POST-only di luar Flow/Studio. Yang non-guest (`update_document_title`, `unzip_file`) dijawab "You are not permitted to access this resource" untuk Guest di kedua sisi. Usul: rencana menetapkan himpunan (errata usul E-19), dan skenario FR-API-8 mencakup semua guest POST-only dalam scope (minimal enam) |
| V8 | Kecukupan izin fixture untuk E2E (acceptance 2.6) | **Cocok** [O-DB]. `tabDocPerm` KT User: KT Submittable dan KT Ref Doc read/write/create/submit/cancel/delete/amend = 1; KT Simple read/write/create/delete (submit 0) plus satu baris read-only; KT Disable read/write/create/delete; File role All read/write/create/delete. DocShare `user_limited`: `kto-admin-4` write, `ktt-shared-1` write, `kto-admin-1` read; `kto-admin-2` everyone read |
| V9 | Dokumen ber-Comment di Karat (list 0.6; files 0.5) | **Cocok dan lebih luas** [O][O-DB][K]. `tabComment` oracle: Attachment KT Types 12, Shared KT Owned 3, Shared KT Types 1, Shared User 4 (ditambah Deleted dari agen lain). `getdoc` `kto-admin-4` dan `ktt-shared-1` sebagai `user_limited`: oracle 200, Karat 501 "docinfo.comments berisi baris". **Baru**: `getdoc User user_limited@example.com` (form "My Settings") oracle 200, Karat 501 "child table virtual User.active_sessions" (S-DOC-12 bagian virtual, jangkar M7). Tidak disebut catatan mana pun |
| V10 | Key klien `__json__` (acceptance 5.6 L1a-3) | **Cocok** [O][K]. Token `user_limited`, `POST /api/resource/KT Simple` `{"title":…,"__json__":"x"}`: oracle 500 HTML, tanpa baris; Karat 200 dan baris tersisip (sudah dihapus dari DB pribadi) |
| V11 | Bug 1064 PQC Number Card dan `get_desktop_page` tanpa cek role (boot 0.6) | **Cocok** [O]. `GET /api/resource/Number Card` token `user_limited` → 500 `ProgrammingError` 1064. `get_desktop_page` workspace `Users` (ber-role System Manager) → 200, ketujuh daftar widget kosong |
| V12 | "Workspace Sidebar" arsip mati (boot K-d) | **Cocok** [O-DB][S]. `tabWorkspace Sidebar` 0, `tabSidebar` 14, `tabSidebar Item` 165, `tabCustom Sidebar` 0, `tabDock` 1, `tabWorkspace` 9. Docstring "The v16 sidebar store, kept as an inert archive", `validate` menolak baris baru |
| V13 | Report View dan Cancel Desk rusak di Karat (list 0.3–0.4) | **Cocok** [O][K]. `QUERY reportview.get` KT Validate (kolom Link ber-judul `titled`) `with_link_titles=1` token `user_limited`: oracle 200 `keys`/`values`; Karat 501 "reportview with_link_titles". Hasil kosong (KT Ref Doc) 200 `[]` di kedua sisi. `get_submitted_linked_docs` `KTS-00004`: oracle `{"docs":[],"count":0,"truncated":false}`, Karat 501 |
| V14 | Aset `ace-builds` 404 (list 0.12) | **Cocok dan lebih luas** [O][K][S]. `ace.js` oracle 200 (439.741 byte), Karat 404. `public/js` merujuk enam paket `node_modules` (ace-builds, frappe-gantt, html5-qrcode, js-sha256, photoswipe, qz-tray). `node_modules` oracle 409 MB/390 paket, jadi butuh daftar izin, bukan salin penuh |
| V15 | Website User dan halaman web (www 0.4–0.5) | **Cocok untuk oracle; Karat menyimpang lebih jauh** [O][K]. Oracle `/desk` dengan `Accept: application/json` + XHR → 403 `text/html` `X-Page-Name: message` 10.855 byte; `/me` 200; `/files/<tidak ada>` 404 HTML. Karat: `/desk` 403 **`application/json`** 324 byte (www.md menulis HTML 152 byte, itu untuk request tanpa Accept JSON), `/me` 501, `/files/<tidak ada>` 501 |
| V16 | Sidebar lampiran di browser lain (files 2.1 vs acceptance 7.3) | **files benar** [S]. `form.js:2447-2478` hanya mengubah `frappe.model.docinfo[dt][dn][key]` (`key` = `attachment_logs`) lalu `timeline.refresh()`. `docinfo.attachments` (sidebar) tidak disentuh |

### 3.3 Temuan Karat HEAD [K]

- `/desk` `user_limited` 501 (111 byte) dan token CSRF tidak dibuat. `frappe.realtime.has_permission`,
  `get_submitted_linked_docs`, `awesomebar_search`, `reportview.get` `with_link_titles` berisi, `/private/files`, `/me`,
  dan `/files/<tidak ada>` 501. Guest `POST upload_file` multipart 501 (oracle 403).
- `getdoc` dokumen ber-Comment apa pun (Shared/Attachment) dan `getdoc` User (child table virtual `active_sessions`)
  501.
- Divergensi diam `__json__` (V10): satu-satunya divergensi diam yang ditemukan. Sisanya fail-closed.
- GET ke enam endpoint guest POST-only dan dua POST-only non-guest identik dengan oracle (V7). FR-API-8 sisi tolak
  tidak butuh kode baru, hanya registrasi eksplisit (www W7) dan skenario.
- Website User `/desk` untuk XHR dijawab JSON, bukan HTML (V15). Mesin website harus memaksa HTML untuk exception yang
  terjadi di dalam renderer (`website/serve.py:handle_exception`).

## 4. (c) Celah yang belum dipegang siapa pun

| ID | Celah | Dampak | Usulan |
| --- | --- | --- | --- |
| G1 | **Baris registri tanpa pemilik implementasi.** ADR 0003 "masuk rencana M4": S-HTTP-08 (C14), ekor S-MISC-01 (`frappe.scrub(None)` untuk Session Default tanpa `ref_doctype`; acceptance menunjuk boot, boot.md tidak menyebutnya). "Dinilai di rencana M4": S-HTTP-13 selain `rate_limit` (CORS, `monitor`, logger, replica), S-HTTP-21 `as_csv`, setup wizard S-AUTH-13, S-QUERY-07/08 (kata "dinilai" dilarang aturan 9 usulan). S-PERM-01: hook Notification Settings dan Event (terbaca `user_limited`) belum bermilestone; hook Flow Agent/Model/Run/Session/Skill (`hooks.py`) bahkan tidak tercantum di teks baris (perilaku tetap D-4 lewat manifest) | Syarat (1)–(3) E-15 tidak bisa hijau | Tahap "registri dan pipeline" milik acceptance mengambil semuanya. Flow* diberi jangkar non-goal `SPEC.md:73` atau DEV non-goal yang sama dengan website (Q-W1) |
| G2 | **Aset `node_modules` runtime** (V14). Hanya list.md yang mencatat, sebagai "topik aset" | Error console di form ber-Code/Markdown Editor, galeri gambar (photoswipe), dan Gantt; E2E `watchErrors` gagal | `karat-env.sh` menyalin daftar izin paket yang dirujuk `public/js` (diturunkan dengan grep saat naik tag), dengan uji drift. Pemilik: files (FR-API-6) |
| G3 | **Sisa L5-02 `karat-db`**: L1 Single bersama bisa memuat nilai belum commit (`docs/m3/report.md` bagian 11, pemilik `karat-db` M4/M5) | Pembacaan Single basi lintas request di jalur tulis paralel | Putuskan di rencana: M4 (bila tahap bench B7–B9 menyentuh cache) atau jangkar M5 |
| G4 | **±21 jalur D-4 di `karat-doc` tanpa skenario yang mencapainya** (catatan S20, report 11) | Syarat (4) hanya membuktikan nol D-4 di E2E dan `desk/`, bukan kelengkapan registri | Daftar jalur dengan uji DB Karat-only "fail-closed + log `Karat M1:`" saat menulis ulang kolom registri |
| G5 | **Form User "My Settings" 501 untuk user terbatas** (V9, child table virtual `active_sessions`, jangkar M7 `SPEC.md:83`) | Aksi Desk umum user biasa dari menu navbar. E2E harus menghindarinya, dan Gate 2 harus menyebutnya | Laporkan di Gate 2 sebagai batas yang diketahui, atau port `active_sessions` (virtual, sumber `tabSessions`) bila murah |
| G6 | **Penomoran ID baru**: DEV-31 dst. (website non-goal, cache HTML 404, Flow/`open_in_editor`, `doc_viewers` per proses, PIL, ZIP/PDF, Error Log bulk, perluasan DEV-29), errata E-16..E-19 (C5), stub S-DESK-02..05 (C4), S-WWW-12, S-AUTH-15, S-BOOT-27..29 | Commit paralel saling menimpa nomor | Rencana mengalokasikan nomor per tahap sebelum gelombang 1 |
| G7 | **Isi fixture v4 gabungan** dari boot (B1–B13), www (W1–W2), list (10 butir), files (3 DocType, 2 seed), realtime (1 DocType), acceptance (F1–F13) belum disatukan; urutannya terhadap port boot belum diputus (sebelum port berarti rekam ulang boot, sesudahnya berarti port diuji tanpa fixture) | Dua jendela eksklusif oracle, atau cakupan FR-DESK-6/File tanpa difftest | Satu daftar (C13 diselesaikan), satu jendela, sesudah N1–N3 boot bila memungkinkan |
| G8 | **Harness ganda**: multipart (files 7.2 dan acceptance H1), socket.io polling (realtime ±600 baris dan acceptance H4), pemulihan berkas (files 5.5 dan acceptance H3). Pemulihan berkas oracle lewat `docker compose exec` butuh izin (files: pertanyaan terbuka) | Dua implementasi bersaing di `karat-difftest`; determinisme nama berkas | Satu pemilik (acceptance, tahap harness), antarmuka dipakai topik. Izin `exec` dan isi `fixtures/files.tar` diputus orchestrator |
| G9 | **Anggaran waktu CI M4**: tiga spec E2E di dua target, proses Karat kedua, skenario socket dengan jeda antar-subscribe, pemulihan tar berkas, dan gerbang stub baru tidak diperkirakan siapa pun | `ci full` M3 median 1.097 detik [N bench]; M4 bisa melewati 25 menit | Ukur di tahap harness; jeda socket dipusatkan di runner |
| G10 | **Dependency baru belum diputus**: `sha1` (boot), `md-5` (files), fitur `serde_json/unbounded_depth` (acceptance), opsional `image`, `lopdf`/`zip`, penulis XLSX, `fancy-regex` | DoD (`docs/deps.md`, `deny.toml`), NFR-6 | Keputusan orchestrator di rencana; opsional mengikuti keputusan user Gate 2 |
| G11 | **K32 (22 butir)**: acceptance 5.6 memilah semuanya (M4 12, termasuk 5 tutup administratif; M7 10) dan cocok dengan daftar `docs/m3/report.md` bagian 7. Tetapi pemilik "L1-sisa" bukan topik yang ada, lima "tutup" bergantung pada gerbang M4, dan L1a-2, L1c-2, L1c-4, L1b-03/04, L1d-21, L1d-42, L1e-02, L1c-31/41/43/44 bergantung pada fixture v4 (F2, F5–F12) | Aturan K32: tiap butir wajib tercatat di rencana M4 dengan tujuan dan alasannya | Rencana menyalin tabel acceptance 5.6 dan menetapkan tahap "L1-sisa" (termasuk perbaikan `__json__` V10 sebagai divergensi diam yang dikerjakan lebih dulu) |
| G12 | **Pencarian global** (`frappe.utils.global_search.search`, Enter "Search for X" di awesomebar) dan `awesomebar_search` (bagian 3.3) | Tidak di alur acceptance; 501 bila E2E atau user menekan Enter | Daftar method Desk user biasa yang keluar dari S-HTTP-02 (ADR 0003 tabel) diaudit terhadap rekaman Playwright oracle, termasuk interaksi awesomebar |
| G13 | **DoD dokumen**: baris `docs/upstream-map.md` untuk `desk/search.py`, `desk/reportview.py` (aksi list), `desk/form/linked_with.py`, `website/serve.py`, `realtime/handlers.js`, `core/doctype/file/*`; `CHANGELOG.md` M4; aturan `TODO` | DoD milestone | Tiap tahap menambah barisnya, tahap penutup memeriksa |
| G14 | **Penulis laporan Gate 2** dan masukan K32 (konvergensi 13/11/11/13, biaya per gelombang) | Acceptance 5 | Orchestrator; data dari bench 7.6–7.7 |

## 5. (d) Risiko terbesar dan asumsi yang belum terbukti

| Risiko | Dampak | Mitigasi |
| --- | --- | --- |
| Port boot (±5.000 baris, urutan tie MariaDB di sidebar dan workspace) di jalur kritis semua E2E | Topik lain selesai tetapi acceptance 1–2 tidak bisa dibuktikan | Boot di gelombang 1 dengan prioritas; tahap lain memakai difftest dan uji DB sampai boot masuk |
| Jendela fixture v4: rebuild oracle, snapshot dan tar berkas baru, rekam ulang boot bila port belum masuk | Agen paralel gagal; skenario M2/M3 dan E2E literal berubah | Satu jendela eksklusif dengan `ci full` di akhir; perubahan izin lewat user uji baru (C13) |
| E2E di oracle hidup: counter `KTS-`, berkas di disk, cache HTML 404 Redis yang dibagi lintas user, event agen lain di socket, flake `ECONNRESET` | CI flaky atau oracle bergeser | Q-A2; nama dan isi berkas `${uniq}`; filter event per nama yang ditangkap; jeda antar-subscribe |
| Target NFR-2 3×: release belum diukur; margin tipis di host 4 core fisik bersama MariaDB, load generator, dan produksi; baseline oracle tidak stabil (C11); p99 `getdoc` sekarang lebih lambat di debug; memori kasus terburuk > 150 MB | Acceptance 4 gagal, atau angka tidak bermakna | Protokol bench; B7–B9 bila < 3×; batas L1 meta (B5); usul revisi angka NFR-2 (`SPEC.md:456`) di Gate 2 |
| Lingkup melebar: Comment dari M5, Report dari M6, mesin website umum vs non-goal, K-a/K-b, PIL/Excel/ZIP | Rentang atas lewat 3× (aturan CLAUDE.md) | Promosi controller sempit lewat ADR 0004; keputusan user diminta sebelum tahap terkait dimulai |
| Kebocoran nama lewat `list_update` dan socket yang tetap di room lama setelah logout ditiru (V3) | Perilaku tidak aman ikut terbawa | Tiru (sumber kebenaran pertama), catat sebagai risiko diterima di laporan Gate 2 bersama catatan GHSA DEV-25 |
| Kerja paralel di file bersama (`karat-desk` registry method, `docs/stubs.md`, `docs/deps.md`, `docs/deviations.md`) | Commit saling menimpa | `scripts/commit-own.sh` dengan tabel kepemilikan M4 dan nomor ID dibagi di muka (G6) |

Asumsi yang belum terbukti:

- Build release mencapai 3× oracle untuk `GET /api/resource/<DocType>` (bench: perkiraan 5–15× pemangkasan CPU Karat,
  belum diukur).
- `socketioxide` bisa diberi dekoder argumen variadik dan pembersihan namespace anak tanpa fork (realtime: perlu spike).
- `minijinja` dengan `DebugUndefined`, escape MarkupSafe, dan `repr` dict Python menghasilkan byte yang sama dengan
  Jinja untuk `desktop.html`/`desktop_icons.html` di konteks selain rekaman (boot W10).
- Tabel `mimetypes` hasil generator stabil selama image oracle tidak naik (files).
- Semantik IGNORECASE crate `regex` sama dengan Python untuk jalur `translated_doctype` (list).
- Harness boleh mengosongkan `public/files` dan `private/files` container oracle saat pemulihan (files, acceptance H3).
- User menerima tafsir syarat (4) E-15 (Q-A1), himpunan endpoint FR-API-8 (V7), dan errata FR-DESK-5/6 (C5).
- Hasil `information_schema.TABLE_ROWS` (`incomplete_dependencies`) sama di DB oracle dan DB Karat untuk data uji
  yang jauh dari ambang nol (boot).

## Data yang ditulis ke oracle selama kritik ini

- Dibuat lalu dihapus lewat HTTP (token `user_limited`): KT Simple `p0drjgurvi` (judul
  `research-m4-gap-1796960359`, satu update `qty`), dan File `6a7fc74e7b` (`research-m4-gap-1796960359.txt`, privat,
  terlampir ke dokumen itu) yang dihapus lewat `DELETE /api/resource/File/6a7fc74e7b`. Direktori `private/files` dan
  `public/files` container dicek kosong dari berkas `research-m4-gap*`; `tabFile` dan `tabKT Simple` tanpa baris
  `research-m4-gap*`.
- Efek samping wajar hapus: 2 baris `tabDeleted Document` (`p2ip1p4uh3` File, `p31tlkn5dt` KT Simple) dan satu
  Comment `Deleted`. Comment `Attachment`/`Attachment Removed` ikut terhapus bersama dokumen; Version 0.
- `POST /api/resource/KT Simple` dengan key `__json__` dijawab 500 tanpa baris tersimpan (dicek).
- `tabSeries` tidak bergeser: `('' 12, KT- 2, KT-SER-2026- 3, KTS- 7)`. Seed, DocShare, dan konfigurasi tidak disentuh.
  Redis oracle tidak disentuh langsung.
- Sesi login/logout Administrator, `user_limited`, `user_perm`, dan `user_website` (Activity Log, `tabSessions`,
  `last_login`/`last_active`); request bertoken memperbarui `last_active`. Dua koneksi socket.io untuk observasi.
- GET ke endpoint POST-only ditolak di `is_valid_http_method` sebelum fungsi dipanggil, jadi tidak ada job atau
  penghitung rate limit yang bergerak.

## Catatan koreksi (11 Desember 2026, revisi rencana M4)

Dua klaim di atas terbukti tidak tepat saat rencana direvisi; teks aslinya dibiarkan.

1. Bagian 2.1, acceptance 3 butir (5): "49 baris lewat M4". Hitungan ulang atas `docs/stubs.md` (82 baris; kolom
   terakhir "Dihapus di") memberi 27 baris ≤ M4, 4 baris campuran (S-BOOT-22, S-QUERY-03, S-DOC-12, S-PERM-01), dan
   51 baris > M4. Dari 51 itu, 46 tidak memuat `SPEC.md:`; 3 di antaranya "Saat app" (jangkar D-12), jadi **43 baris**
   yang perlu jangkar ditulis ulang.
2. G10: fitur `serde_json/unbounded_depth` bukan dependency atau fitur baru. `cargo tree -p karat-difftest -e features
   -i serde_json` menunjukkan fitur itu sudah aktif di graf `karat-difftest` lewat `karat-core` (transitif dari
   `karat-auth`), sehingga Q-A4 tidak perlu keputusan. `sha1` dan `md-5` 0.11.0 juga sudah ada di `Cargo.lock`
   (transitif); M4 hanya menjadikannya dependency langsung dengan entri `docs/deps.md` (S1).
