# Errata SPEC

Selisih antara teks [SPEC.md](../SPEC.md) dan perilaku oracle atau source upstream yang ditemukan selama
pengerjaan. SPEC.md hanya diubah oleh user (keputusan U6, [docs/m2/decisions.md](m2/decisions.md)); sampai itu,
daftar ini yang dipakai pembaca SPEC. Urutan sumber kebenaran tetap seperti CLAUDE.md: oracle yang berjalan, lalu
`reference/frappe`, lalu SPEC. Kolom "Bukti" menyebut catatan riset, skenario, atau uji yang menunjukkannya; [O] =
diamati di oracle, [S] = dibaca dari source.

Status: E-1..E-13 **menunggu keputusan user**; E-14..E-21 **diterima user 13 Des 2026 (Gate 2)**
([docs/m4/report.md](m4/report.md) bagian 14); E-22 **usulan, diterapkan ORCH atas delegasi user (K-M5-1), menunggu
putusan final user** (U8 a, [docs/m5/decisions.md](m5/decisions.md); laporan [docs/m5/report.md](m5/report.md));
E-24, E-25, E-26, E-27, dan E-29 **diterima user 29 Des 2026** (K-M6-148), dengan arah yang sudah disetujui 22 Des 2026
(K-M6-3); E-28 tidak dipakai. Usulan teks pengganti ada di kolom terakhir. E-1..E-10 disusun
tahap S15 M2 (8 Desember 2026) dari [docs/m2/gaps.md](m2/gaps.md) G8 dan temuan tahap M2. E-11..E-15 ditambah tahap
S16 M3 (10 Desember 2026) dari [docs/m3/gaps.md](m3/gaps.md) G11, keputusan M3-D15 ([docs/m3/decisions.md](m3/decisions.md))
dan [ADR 0003](adr/0003-stub-m1-melewati-m4.md); orchestrator menerapkan E-14 dan E-15 sebagai keputusan kerja M3 atas
delegasi user 8 Desember 2026, dan user menerimanya di Gate 2 (13 Desember 2026).

E-16..E-21 ditambah tahap S18 M4 (penutupan M4, 13 Desember 2026) dari keputusan U2 dan U7
([docs/m4/decisions.md](m4/decisions.md) bagian "Keputusan user", K-G4-3, K-G4-5) dan catatan riset `docs/m4/*.md`.
E-16, E-17, E-18, E-19, dan E-21 diterapkan orchestrator sebagai keputusan kerja M4 atas delegasi user (U2, kolom
"Usulan" `docs/m4/plan.md` bagian 1); statusnya **usulan, menunggu Gate 2** sampai user memutuskannya. E-20 (revisi
angka NFR-2, U7) juga diusulkan untuk Gate 2, dan angkanya diambil dari bench resmi penutupan M4
([docs/bench.md](bench.md)). Di Gate 2 (13 Desember 2026) user menerima E-16..E-21 termasuk E-20, sehingga statusnya
kini **diterima user 13 Des 2026 (Gate 2)**. Nomor E-21 dipakai untuk perluasan jangkar karena E-20 sudah dicadangkan untuk NFR-2.

E-22 ditambah tahap S26a M5 (penutupan M5, 20 Desember 2026) dari keputusan U8 a ([docs/m5/plan.md](m5/plan.md)
bagian 1, K-M5-1) dan catatan riset [docs/m5/timeline.md](m5/timeline.md) 5.6. Acceptance 4 M5 diuji dengan bunyi
E-22 sejak S19 (`e2e/tests/desk-timeline.spec.ts`, lulus di oracle dan Karat). Tafsir acceptance 2, 3, dan 5 M5
(U8 b–d) dicatat sebagai tafsir di M5-D2 dan laporan M5 bagian 9, bukan errata; nomor **E-23** dicadangkan bila user
ingin tafsir itu menjadi errata.

E-24..E-29 ditambah tahap S1 M6 (22 Desember 2026) dan teksnya diselesaikan tahap S22a (27 Desember 2026). Arah E-24,
E-25, E-26, E-27, dan E-29 disetujui user lewat U6, U5, U3/U4, U18, dan U1 (K-M6-3,
`docs/m6/decisions.md`). E-28 tidak dipakai karena U3 disetujui.

| ID | Bagian SPEC | Teks SPEC | Kenyataan | Bukti | Usulan |
| --- | --- | --- | --- | --- | --- |
| E-1 | FR-DB-5 | "Urutan default mengikuti aturan v16: `creation desc`, kecuali meta menentukan `sort_field`." | Aturan itu hanya berlaku untuk jalur yang memakai sentinel urutan default (`frappe.desk.reportview.*`, `frappe.get_list`/`get_all` tanpa `order_by`, `frappe.db.get_value` dengan filter list). `frappe.client.get_list`, `/api/resource`, `/api/v2/document`, dan `frappe.client.get_value` tanpa `order_by` mengirim SQL **tanpa** `ORDER BY`, jadi urutannya rencana MariaDB (praktisnya urutan PK `name`) [O][S] | `docs/m2/query.md` 2.1 (`/api/resource/KT Simple` memberi seed-1, seed-2, seed-3), gaps.md FR-DB-5; skenario `read/order/*`, `read/rest_v1/*`, `read/rest_v2/*` | "Urutan default mengikuti aturan v16: jalur yang tidak menyebut `order_by` memakai `sort_field` meta (default `creation desc`) bila upstream memasang urutan default; jalur API yang upstream-nya tanpa ORDER BY juga tanpa ORDER BY." |
| E-2 | FR-PERM-3 | "User Permission, termasuk `applicable_for`, `apply_to_all_doctypes`, dan `ignore_user_permissions` per field." | `apply_to_all_doctypes` adalah field DocType User Permission yang **tidak pernah dibaca** kode permission v16.63.1; yang menentukan cakupan hanya `applicable_for` (kosong = semua DocType) [S] | `docs/m2/perm.md` 2.6, gaps.md FR-PERM-3; `crates/karat-perm/src/user_perm.rs` meniru pengabaian itu; `perm_db.rs` sama dengan oracle | "... termasuk `applicable_for` (kosong berarti semua DocType) dan `ignore_user_permissions` per field. Field `apply_to_all_doctypes` tidak berpengaruh, seperti upstream." |
| E-3 | Cara kerja difftest ("respons identik"), FR-API-2, FR-DB-1 | Respons dibandingkan identik setelah normalisasi | Beberapa urutan di oracle berasal dari iterasi `set` Python yang berubah antar proses (hash seed acak), sehingga oracle sendiri tidak stabil: urutan kolom `fields=["*"]` yang diteruskan ke `Engine` (v2 `document`, `*` bersama field lain), record `attach_expanded_links`, `user_info` `get_notification_logs`, dan header `Allow` 405 werkzeug [O][S] | DEV-14, DEV-18; M2-D11; opsi harness `unordered_keys` dan `headers.allow` himpunan (`docs/difftest.md`) | Tambahkan ke SPEC "Cara kerja difftest": "Urutan yang upstream turunkan dari `set` Python dibandingkan sebagai himpunan; Karat memakai urutan deterministik (meta atau rule)." |
| E-4 | Tipe inti (`Value`) | `Date(NaiveDate)`, `Datetime(NaiveDateTime)`, `Time(NaiveTime)` (chrono) | Kode memakai crate `time`/`jiff` (D-2) dan `Value::Time` berupa durasi, karena kolom `time` MariaDB dibaca upstream sebagai `datetime.timedelta` (bisa negatif dan lebih dari 24 jam) [O][S] | gaps M1 C7, `crates/karat-core/src/value.rs`, `karat_core::format_timedelta` | Perbarui contoh `Value`: `Date(time::Date)`, `Datetime(time::PrimitiveDateTime)`, `Time(Duration)` (timedelta) |
| E-5 | FR-API-2 | "REST v2 untuk semua rute di `frappe/api/v2.py`." | `api/v2.py` v16.63.1 juga memuat `/api/v2/mcp` (MCP, aktif bila `enable_mcp`) dan `/api/v2/discovery*` yang tidak disebut SPEC; keduanya bukan bagian REST dokumen | Keputusan U4 (mcp D-4 S-HTTP-19, M7 dinilai), S-HTTP-18 (discovery, M6) | "... semua rute dokumen dan method di `frappe/api/v2.py`; `mcp` dan `discovery` mengikuti milestone tersendiri (non-goal atau M6/M7)." |
| E-6 | FR-AUTH-3 | "`Authorization: token <api_key>:<api_secret>` dan `Basic`." | Upstream (`auth.py:validate_auth`) juga menerima `Bearer` (OAuth Bearer Token; token yang tidak ada diabaikan tanpa error) dan header `Frappe-Authorization-Source`; token API diabaikan bila request sudah membawa sesi login [S][O] | `docs/m2/auth.md`; `scenarios/auth/authorization_*`; S-AUTH-12 (Bearer dengan baris token, M7 sejalan non-goal OAuth) | Tambahkan: "`Bearer` tanpa token tersimpan diabaikan seperti upstream; `Bearer` OAuth M7." |
| E-7 | FR-META-3 dan FR-META-1 | Cache meta per site, invalidasi lewat pub/sub; meta sama dengan `frappe.get_meta()` | Upstream memakai L1 `ClientCache` + L2 Redis bersama; form meta yang dibangun `getdoctype` membocorkan tanda `added` pada baris `links` ke meta biasa di worker yang sama selama ≤ 600 detik, jadi `get_meta()` oracle tidak deterministik antar worker [O] | DEV-22; `read/meta/meta_v2_links` (S14: 8–9 dari 17 DocType ber-`links` membawa `added` di satu worker) | Tambahkan ke FR-META-1: "kecuali `added` yang bocor dari cache form meta upstream (DEV-22)." |
| E-8 | Cara kerja difftest ("Redis masing-masing dikosongkan") | Redis oracle dan Karat dikosongkan sebelum run | Satu server Redis Karat (`127.0.0.1:6320`) dipakai semua instans Karat di server dev; harness hanya menghapus prefix `<db>\|*` milik DB yang dipulihkan (SCAN + UNLINK), tidak pernah `FLUSHALL`. Redis oracle tetap `FLUSHALL` | M2-D1, M2-D2; `scripts/harness.sh:flush_karat_redis` | "Redis oracle dikosongkan; di Redis Karat semua kunci ber-prefix DB yang dipulihkan dihapus." |
| E-9 | Acceptance M2 butir 1 ("ketiga user, dan Guest") | Tiga user dan Guest | Fixture v2 menambah `user_website@example.com` (Website User) dan `user_disabled@example.com`; satuan "150 skenario" ditetapkan sebagai file YAML `scenarios/read/**` bermilestone ≤ M2, minimal 100 tulisan tangan (U5) | M2-D13, M2-D14; `karat-difftest --check` (penghitung `read/**`) | Sebut satuan skenario dan user fixture v2 di acceptance M2 |
| E-10 | Acceptance M2 butir 2 (property test) | "1.000 kombinasi filter valid menghasilkan baris yang sama dengan oracle" | "Valid" ditafsirkan: kasus yang di oracle dijawab 200. ±1–2% kombinasi yang dibangkitkan dijawab oracle 417/500 (nested set di grup `or` v2: 417; operator aritmetika di `or_filters`: 500) dan tidak dihitung; peringatan bila > 5%, gagal bila > 20% | M2-D15; `docs/difftest.md` "Property test" | Tulis definisi "valid" di acceptance |
| E-11 | FR-DOC-6 | "Child table: baris baru di-insert, baris hilang dihapus, `idx` diurutkan ulang." | Server tidak menomori ulang `idx` kiriman klien: `idx` disimpan apa adanya (juga bila ganda), baris dengan `idx` falsy mendapat `len(table)` saat `Document.append` (`model/document.py` 2460-2482). Penomoran ulang hanya di `Document.remove()` (dipakai `frappe.client.delete`/REST v2 DELETE baris child, `document.py` 2522-2531) dan `append(position=)` (`document.py` 2487-2489); Desk yang menomori `idx` di klien. Baris yang dibalik urutannya hanya berubah `idx` tanpa Version [O][S] | `docs/m3/lifecycle.md` 2.13, `docs/m3/naming.md` (pertanyaan terbuka 2), M3-D7; skenario `write/child/update_rows`, `write/child/client_insert_child`, `write/delete/child_rows` | "Child table: baris baru di-insert, baris hilang dihapus; `idx` disimpan seperti dikirim (baris tanpa `idx` mendapat posisinya), dan hanya penghapusan baris lewat server atau sisip berposisi yang menomori ulang `idx`." |
| E-12 | Strategi testing (tabel jenis uji, `SPEC.md:591`) | Uji bolak-balik skema (`bench migrate` di container oracle): "Tiap malam" | Tidak ada CI malam: CI adalah `make ci-full` lokal per push di server dev ([ADR 0001](adr/0001-ci-lokal.md)). Uji bolak-balik (`scripts/roundtrip.sh` terhadap DB `karat_difftest` setelah suite oracle vs Karat) menjadi langkah 7 tahap difftest `scripts/ci.sh` sejak gerbang `KARAT_MILESTONE=M3` (biaya ±1,5 menit) | `docs/m3/suite.md` 2.6, `docs/m3/gaps.md` (acceptance M3 butir 4, G11), `scripts/ci.sh:stage_difftest` | "Frekuensi: setiap `make ci-full` (CI lokal per push, ADR 0001) sejak gerbang M3." |
| E-13 | FR-DOC-4 | "Field yang tidak boleh ditulis user menurut permlevel dikembalikan ke nilai lama." | "Nilai lama" hanya untuk dokumen lama: `validate_higher_perm_levels` (`model/document.py` 1294-1317) lewat `reset_values_if_no_permlevel_access` (`document.py` 3610) mengembalikan field permlevel tanpa hak `write` ke `get_latest()` (nilai DB `FOR UPDATE`) untuk dokumen lama, ke **template default** `frappe.new_doc` untuk dokumen baru, ke template child untuk baris child baru dokumen lama; baris child lama tanpa padanan di DB tidak di-reset. Field ber-`mask` yang permlevel-nya tanpa hak `mask` **selalu** diambil dari DB (`_restore_masked_fields_from_db`, `document.py` 1262-1292, load biasa) sebelum cek izin `write`, termasuk placeholder `XXXXXXXX` dari klien. Semuanya tanpa error dan tanpa pesan; Administrator tidak terkena [O][S] | `docs/m3/validation.md` 2.13 dan ringkasan butir 5; skenario `write/perm/permlevel`, `write/perm/permlevel_no_read`, `write/perm/mask_restore` | "Field yang tidak boleh ditulis user menurut permlevel dikembalikan ke nilai referensi tanpa error: nilai DB untuk dokumen lama, template default untuk dokumen dan baris child baru; field ber-mask tanpa hak mask selalu diambil dari DB." |
| E-14 | FR-AUTH-6 (SPEC: M5, `SPEC.md:320`, `:329`, `:554`) | "Enkripsi dan dekripsi fieldtype Password." | Enkripsi `_save_passwords` adalah langkah `_validate` di **setiap simpan** DocType ber-Password (`model/document.py:1082` induk, `:1095` baris child), jadi jalur tulis M3 (FR-DOC-1) tidak lengkap tanpanya. Karat mengerjakan bagian enkripsi di M3 (keputusan U4, M3-D17): Fernet ke `__Auth` (`INSERT ... ON DUPLICATE KEY UPDATE`), kolom diganti `*`, nilai kosong menghapus baris `__Auth`; dekripsi sudah nyata sejak M2. Jalur tanpa `encryption_key`: upstream membangkitkan key dan menulis `site_config.json`, Karat menjawab `Exception` 500 dan tidak pernah menulis config (DEV-21). `flags.ignore_save_passwords` (`document.py` 3479-3484) belum ada; syarat promosi controller User (M5, ADR 0004) [O][S] | `docs/m3/validation.md` 2.7, `docs/m3/decisions.md` U4 dan M3-D17; `crates/karat-doc/src/validate.rs:save_passwords`, `crates/karat-auth/src/crypto.rs:fernet_encrypt`; skenario `write/validate/password` | "FR-AUTH-6 Enkripsi dan dekripsi fieldtype Password. Enkripsi saat simpan (`_save_passwords`) dikerjakan bersama FR-DOC-1 di M3; sisanya di M5." Status: diterima user 13 Des 2026 (Gate 2) |
| E-15 | M4 (`SPEC.md:542`) dan acceptance M4 (`SPEC.md:548`) | "... dan penghapusan semua stub M1."; "`docs/stubs.md` tidak lagi memuat stub dari M1." | SPEC sendiri menahan sebagian stub M1 melewati M4: daftar "Ditunda ke M7" (`SPEC.md:77-83`), FR-JOB di M5 (`SPEC.md:363`), spike Q1 di M6 (`SPEC.md:45`), dan tabel controller inti (`SPEC.md:404-412`). Keputusan [ADR 0003](adr/0003-stub-m1-melewati-m4.md) B+ (8 Desember 2026, atas delegasi user): aturan berlaku untuk **semua** baris registri apa pun asalnya, tanpa daftar silsilah. Baris yang bertahan melewati M4 beserta jangkar dan kelas guard-nya ada di tabel ADR 0003 bagian "Registri yang bertahan melewati M4"; S-DOC-13, S-DOC-15, dan S-DOC-20 diusulkan sebagai pengecualian biaya bernama (ADR 0003 bagian "Pengecualian biaya bernama"), diputuskan user di Gate 2 | ADR 0003 (hitungan mesin: lampiran skrip hitung); `docs/stubs.md` (pembukaan); `crates/karat-cli/tests/stub_registry.rs` (kolom "Dihapus di" wajib bertoken `M<n>` atau "Saat app", gerbang `KARAT_STUB_GATE=M<n>`) | Acceptance M4 lulus bila: 1. tidak ada baris yang kolom 'Dihapus di'-nya memuat milestone <= M4, dan bagian <= M4 dari baris campuran sudah dipecah atau dihapus; 2. setiap baris tersisa menyebut jangkar SPEC penahannya sebagai path:baris (FR + milestone > M4, daftar 'Ditunda ke M7' SPEC.md:79-83, Q1/D9, D-12, atau tabel controller SPEC.md:404-412); baris tanpa jangkar hanya boleh bertahan sebagai pengecualian biaya bernama di ADR 0003, yang diputuskan di Gate 2; 3. setiap baris diberi kelas guard: fail-closed D-4, atau 'diam di luar guard' yang dicantumkan sebagai risiko diterima. Syarat 'identik untuk site default' dibuang; 4. E2E user_limited M4 dan difftest desk/ nol 5xx (termasuk 501) dan nol log 'Karat M1:'. Status: diterima user 13 Des 2026 (Gate 2) |
| E-16 | FR-DESK-5 (`SPEC.md:353`) | "Link field: `search_link` dan `validate_link`." | Desk v16.63.1 memvalidasi Link lewat `frappe.client.validate_link_and_fetch` (`frappe/client.py:validate_link_and_fetch`, dipanggil `public/js/frappe/form/controls/link.js`), bukan `validate_link`. `frappe.client.validate_link` lama tidak dipanggil Desk; di Karat sudah identik dengan oracle sejak M3 (417), jadi errata ini tidak mengubah kode [S][O] | `docs/m4/list.md`, gaps V6; skenario `read/link/validate_link_and_fetch`, `read/link/validate_link_user_perm`, `desk/limited/link_search`; spec `desk-user-perm.spec.ts` | "Link field: `search_link`/`search_widget` dan `frappe.client.validate_link_and_fetch`." Status: diterima user 13 Des 2026 (Gate 2; usulan U2) |
| E-17 | FR-DESK-6 (`SPEC.md:354`) | "Sidebar dan desktop dari Workspace Sidebar dan Workspace." | DocType Workspace Sidebar adalah arsip yang tidak lagi dibaca Desk v16.63.1. Sidebar dibangun dari DocType `Sidebar` dan `Sidebar Item` dengan lapisan `Custom Sidebar` (situs dan user) dan `Dock` (`frappe/desk/doctype/sidebar/sidebar.py`, `custom_sidebar/custom_sidebar.py`, `dock/dock.py`, `frappe/desk/layers.py`), ditambah desktop/workspace dari `frappe/desk/desktop.py` dan `desk_views.py` [S][O] | `docs/m4/boot.md` (V12); skenario `desk/boot_fixture_v4_sidebar`, `desk/boot_fixture_v4_dock`, `desk/workspace_navigation`; spec `desk-perm-nav.spec.ts`, `desk-workspace.spec.ts` | "Sidebar dan desktop dari Workspace, Sidebar (+ Custom Sidebar), dan Dock." Status: diterima user 13 Des 2026 (Gate 2; usulan U2) |
| E-18 | Syarat (4) E-15 (acceptance M4, `SPEC.md:548`): "nol 5xx (termasuk 501) dan nol log `Karat M1:`" di E2E `user_limited` dan difftest `desk/` | Nol 5xx harfiah | Sebagian langkah difftest sengaja meniru respons 5xx oracle (exception Python upstream yang tidak tertangkap), dan peniruan itu bagian dari kesetaraan, bukan stub. Tafsir yang diterapkan: nol 501, nol log `Karat M1:` (H5, H9), dan nol 5xx **khusus Karat**; 5xx yang sama dengan oracle (tiruan) didaftar di laporan Gate 2. Keadaan akhir (gladi resik G4, lima run identik, H11): **501 Karat 9** (semuanya skenario berlabel M5 di luar gerbang), **5xx khusus Karat 0**, **5xx tiruan oracle 534 langkah di 143 skenario**; tiga run penutupan S18b (`20261213T062100Z`, `20261213T070415Z`, `20261213T074624Z`, `ede91dd`): **545 langkah di 145 skenario**, yaitu 534/143 ditambah 11 langkah tiruan G4-fix (`read/file/run_doc_method_file` #8–#15, `read/file/run_doc_method_file_admin` #1–#3), 501 Karat 9 dan 5xx khusus Karat 0 tetap. Suite `desk/`: **33 langkah tiruan di 7 dari 55 skenario**, semuanya warisan M1–M3 (`route_history` 11, `savedocs_shadow_keys` 7, `savedocs_errors` 4, `savedocs_link_types` 4, `savedocs_numbers` 4, `savedocs_db_errors` 2, `savedocs_datetime_types` 1). Langkah 5xx tiruan asal M4 dipindah ke `read/desk_5xx` (S16 `6e6ec6a`, G4 `8d1f288`). E2E: nol respons ≥ 500 di kedua target [O] | `docs/m4/handoff-wave4.md` bagian 6 (daftar per skenario dan nomor langkah); `docs/m4/acceptance.md` 2.7; `target/ci/history.tsv` baris `difftest:5xx` | Tambahkan pada syarat (4) E-15: "5xx yang identik dengan oracle (tiruan exception upstream) dikecualikan dan didaftar di laporan Gate 2; nol 501, nol log `Karat M1:`, dan nol 5xx khusus Karat." Status: diterima user 13 Des 2026 (Gate 2; usulan U2) |
| E-19 | FR-API-8 (`SPEC.md:343`) | "Empat endpoint wajib-POST di v16 menolak GET." | Himpunan endpoint wajib-POST yang terjangkau M4 bukan empat. Yang dipakai: semua fungsi whitelisted `allow_guest` dengan `methods=["POST"]` dalam lingkup M4, minimal `logout`, `web_logout`, `upload_file`, `send_login_link`, `reset_password`, dan `update_password` (dekorator `frappe/__init__.py:whitelist`, `frappe/handler.py`, `frappe/www/login.py`, `frappe/core/doctype/user/user.py`). OAuth, Flow, dan Studio di luar lingkup (non-goal `SPEC.md:73`, M7 `SPEC.md:81`). Sisi tolak GET keenamnya identik dengan oracle; sisi POST diskenariokan untuk `logout`, `web_logout`, dan `upload_file` (M4-D7: `send_login_link`, `reset_password`, `update_password` ber-`@rate_limit` atau mengganti password, jadi tidak diskenariokan sampai M6) [S][O] | `docs/m4/www.md` (V7); M4-D7; skenario `www/post_only_get_guest`, `www/post_only_get_user`, `www/web_logout`, `write/file/upload_errors`; S-AUTH-15 | "Endpoint whitelisted `allow_guest` + `methods=["POST"]` dalam lingkup milestone menolak GET (M4: `logout`, `web_logout`, `upload_file`, `send_login_link`, `reset_password`, `update_password`)." Status: diterima user 13 Des 2026 (Gate 2; usulan U2) |
| E-20 | NFR-2 (`SPEC.md:461`) | "Throughput `GET /api/resource/<DocType>` minimal 3× oracle pada mesin yang sama" | Kriteria 3× tercapai untuk list baca-saja (T1 c = 8, T2, T4, T5) tetapi tidak untuk dua titik yang terikat sumber daya di luar CPU aplikasi: **T3** (payload ±745 KB, `DocField` `fields=["*"]` `limit=500`; CPU Karat per request sebanding gunicorn) dan **T6** (sesi token: setiap request menulis DB dan menunggu `COMMIT`/fsync MariaDB × pool 8, B12). T1 c = 1 tidak stabil antar-run karena governor CPU `schedutil` (tanpa root), jadi dilaporkan sebagai rentang. Angka resmi penutupan (S18b, stempel `s18-20261212T225000Z`, git `af7961c`, `docs/bench.md` bagian 9–10): T3 **1,71×** (p99 51,28 vs 112,43 ms), T6 **1,52×** (p99 29,10 vs 68,61 ms), keduanya memenuhi sasaran sementara di bawah; list baca-saja T1 c = 8 6,01×, T2 6,13×, T4 5,79×, T5 6,82×; T1 c = 1 1,07×, rentang B0/S17/G3/S18b 1,01–2,44×. Angka G3 indikatif: T3 1,73×, T6 1,54× (B12 1,57×), T1 c = 1 1,01× [O] | [docs/bench.md](bench.md) bagian 7, 7.1, dan putusan NFR-2; `docs/m4/handoff-b12.md`; K-G1-1, K-G2-11, K-G3-9, K-G3-10, K-G4-3 | "Throughput list baca-saja ≥ 3× oracle (titik T1 c = 8, T2, T4, T5). Untuk payload besar (T3) dan sesi token yang menulis DB per request (T6): ≥ 1,5× dengan p99 < oracle. T1 c = 1 dilaporkan sebagai rentang." Angka pendamping T6 dengan pool 16/32 hanya informasi (menyimpang dari paritas pool K18). Status: **diterima user 13 Des 2026 (Gate 2)** (usulan U7, K-G4-3) |
| E-21 | Syarat (2) E-15: jangkar sah baris registri yang bertahan melewati M4 | Jangkar hanya FR + milestone > M4, "Ditunda ke M7", Q1/D9, D-12, atau tabel controller | Ada baris yang D-4 **permanen** karena SPEC sendiri menyatakannya non-goal atau NFR, bukan milestone lain: Studio dan Flow (non-goal `SPEC.md:73`), modul website di luar halaman login (non-goal `SPEC.md:74`, U3), dan SQL yang dirangkai dari input (NFR-1 `SPEC.md:460`). Untuk baris itu kolom "Dihapus di" berbunyi `Permanen (SPEC.md:<n>)` dengan n ∈ {73, 74, 460}, bukan token milestone palsu. Ditegakkan `crates/karat-cli/tests/stub_registry.rs` aturan 5 (S1 `e796b3b`) dan aturan 7 (S14). Dipakai enam baris: S-WWW-02 (Web Template kustom navbar/footer dan sidebar portal), S-WWW-12, S-QUERY-07, S-QUERY-08 bagian (2), S-DOC-08 (Flow Trigger/Automation Flow), dan S-PERM-01 (hook Flow*) | `docs/stubs.md` kolom "Dihapus di"; `docs/m4/plan.md` M4-D13 b; laporan Gate 2 `docs/m4/report.md` bagian 2 ("Status acceptance 3") | Tambahkan pada syarat (2) E-15: "atau non-goal/NFR permanen `SPEC.md:73`, `:74`, `:460`, ditulis `Permanen (SPEC.md:<n>)`." Status: diterima user 13 Des 2026 (Gate 2; usulan U2) |
| E-22 | Acceptance M5 butir 4 (`SPEC.md:561`) | "Comment, assignment, dan tag muncul di timeline." | Upstream tidak pernah menaruh tag di timeline form. `frappe/desk/doctype/tag/tag.py:add_tag` -> `DocTags.add`/`update` hanya menulis kolom `_user_tags` (`frappe.db.set_value(..., update_modified=False)`) dan Tag Link (`update_tags`), tanpa Comment atau Version, sehingga tidak ada baris timeline. Tag tampil di sidebar form (bagian Tags, dari `docinfo.tags`, `frappe/desk/form/load.py:get_docinfo` -> `get_tags`) dan di list view (kolom/filter `_user_tags`). Comment dan assignment (Comment `Assigned`, ToDo) memang muncul di timeline [O][S] | `docs/m5/timeline.md` 5.6 dan catatan [O 3.4]; U8 a (`docs/m5/decisions.md`); spec acceptance 4 `e2e/tests/desk-timeline.spec.ts` (tag seed `kt4-tag-a` di sidebar, sesudah reload, dan di kolom tag list view, tetapi tidak di timeline) lulus `TARGET=oracle` dan `TARGET=karat` (S19 `3bfafda`, gerbang G3/G4); `desk-timeline-two.spec.ts` dua proses | "Comment dan assignment muncul di timeline form; tag muncul di sidebar form (bagian Tags) dan list view." |
| E-24 | Kebijakan registri M6 (memperluas E-15 syarat 2 dan E-21) | Jangkar sah hanya FR + milestone, "Ditunda ke M7", Q1/D9, D-12, tabel controller (`SPEC.md:412`), atau `Permanen` `:73`, `:74`, `:460` | Tabel controller M6 (`SPEC.md:412`) hanya mendaftar DocType, Module Def, Workflow dan turunannya, Report, Print Format, Email Queue, Email Account, dan Patch Log. DocType bawaan lain diatur `SPEC.md:406` ("Logika itu di-port per milestone, hanya untuk DocType yang dibutuhkan"), misalnya Notification, Webhook, Assignment Rule, Milestone Tracker, User Type, Attachment Queue, dan Scheduler Event. App Python (`:71`) dan API Python `frappe.*` (`:72`) adalah non-goal. Isi S-BOOT-19 yang tersisa (`branch` dan `commit` kosong) permanen karena server tidak punya checkout git app (`:445`). Server Script tidak dijalankan (`:45`, ADR 0010). Sesudah gelombang 5, 8 baris registri memakai "Saat dibutuhkan" dan menyebut 12 kode `DR-*` | `crates/karat-cli/tests/stub_registry.rs` aturan 5, 7, dan 10; `crates/karat-cli/src/doctor/codes.rs`; `docs/stubs.md` S-HTTP-21, S-HTTP-24, S-AUTH-09, S-DOC-08, S-DOC-12, S-DOC-17, S-DOC-27, S-JOB-01 | Tambahkan pada syarat (2) E-15: "atau `Saat dibutuhkan (SPEC.md:406)` untuk DocType bawaan di luar tabel controller inti, wajib disertai kode cek `karat doctor` (`DR-*`) yang melaporkan data site yang membutuhkannya; atau `Permanen` `SPEC.md:45` (Server Script, ADR 0010), `:71`, `:72`, dan `:445` (hanya S-BOOT-19)." Status: **diterima user 29 Des 2026** (K-M6-148). Arahnya disetujui user 22 Des 2026 (U6, K-M6-3); jangkar `:45` mengikuti ADR 0010 yang diterima user 26 Des 2026 (K-M6-109 c). |
| E-25 | FR-CLI-2 (`SPEC.md:389`) | "`karat new-site` menghasilkan skema dan data awal setara `bench new-site`, dari DocType JSON modul inti upstream." | DocType JSON hanya menentukan skema dan baris DocType. Data awal lain dibuat kode Python (antara lain `frappe/utils/install.py`) dan impor berkas selain DocType. Karat memakai opsi B (U5). Skema dan baris DocType dibuat importer JSON. Module Def, Role, Scheduled Job Type, Patch Log, dan kata sandi ditulis kode Karat. Sisanya diisi dari benih `crates/karat-cli/src/install/seed.json` (42 tabel, 1.686 baris). Benih itu dibangkitkan `fixtures/newsite-v16.63.1/build.py` dari dump hasil `bench new-site` (`fixtures/doctor-v1/fresh.sql.gz`), dan harus dibangkitkan ulang setiap naik tag | `crates/karat-cli/src/install/seed.rs`; `docs/m6/handoff-s07b.md`; `crates/karat-cli/tests/m6s07_install_db.rs`; `scripts/m6-acceptance3.sh`: 295 tabel dan sequence sama, 1.395 dokumen terbaca (`20261226T060515Z`) | "`karat new-site` menghasilkan skema dan baris DocType dari DocType JSON modul inti upstream lewat importer. Data awal frappe lain ditulis kode Karat atau diisi dari benih yang dibangkitkan dari hasil `bench new-site` tag yang dipatok. Nilai yang berubah tiap pemasangan (waktu, nama hash, urutan role Administrator, tanggal kedaluwarsa `security.txt`) dihitung saat pemasangan." Status: **diterima user 29 Des 2026** (K-M6-148). Arahnya disetujui user 22 Des 2026 (U5, K-M6-3). |
| E-26 | FR-CLI-15 (`SPEC.md:402`) dan aturan pin (`SPEC.md:100`) | "Bundle Desk untuk tag yang dipatok di-build sekali di CI dan disematkan ke binary ..."; "`reference/` tidak di-commit dan tidak boleh diedit." | CI proyek ini lokal (ADR 0001). Bundle dikemas `scripts/vendor-upstream.sh --desk-bundle` dari hasil `bench build` menjadi satu direktori artefak dengan `MANIFEST.sha256` (sha256 tiap berkas). Artefak itu disematkan bila fitur `desk-bundle` dinyalakan dan `KARAT_DESK_BUNDLE` menunjuk direktorinya. Project dari `karat new` menyalakan fitur itu dari bawaan; crate `karat-cli` tidak. Rilis pertama akan dibagikan tanpa bundle (K-M6-114 c). Bundle memuat paket npm dan aset pihak ketiga, jadi notice-nya wajib. Tag, commit, dan daftar paket npm-nya dicatat di `PROVENANCE.tsv` oleh `scripts/gen-notices.py --provenance`. Build di luar repo juga butuh data upstream; salinannya ada di `crates/karat-upstream/data/` (2.908 berkas di `MANIFEST.sha256`, 6 berkas dikecualikan di `EXCLUDED`) dan hanya ditulis ulang oleh `scripts/vendor-upstream.sh` | `docs/m6/handoff-s17.md` (inventaris bundle); `scripts/gen-notices.py`; `crates/karat-cli/templates/new/Cargo.toml.in`; `THIRD_PARTY_NOTICES.md`; K-M6-11, K-M6-114 | FR-CLI-15: "Bundle Desk untuk tag yang dipatok di-build sekali, dikemas menjadi artefak dengan manifest sha256 per berkas, catatan asal (tag, commit, dan paket npm), dan notice lisensi, lalu disematkan ke binary yang dibangun dengan fitur `desk-bundle`, bersama JS per DocType milik app. Server tidak butuh Node." Aturan pin: "`reference/` tidak di-commit dan tidak boleh diedit; data upstream yang dibutuhkan build disalin ke crate ber-manifest sha256 dari tag yang sama." Status: **diterima user 29 Des 2026** (K-M6-148). Arahnya disetujui user 22 Des 2026 (U3 dan U4, K-M6-3). |
| E-27 | Acceptance M6 butir 1, 2, 3, 5, 6 (`SPEC.md:570-575`) dan NFR-3 (`SPEC.md:462`) | Lihat baris yang dirujuk | Bunyi acceptance tidak menetapkan lingkungan uji, bentuk pembanding, dan isi "binary" project. Tafsir M6-D2 menetapkannya (`docs/m6/plan.md` bagian 2.1). Beda pelaksanaan dari teks plan yang perlu dicatat: skenario biner ber-bundle di butir 1 dibandingkan dengan oracle sandbox, bukan oracle hidup; butir 2 memakai 12 skenario, bukan 9; pemeriksaan `bench execute` di butir 3 memakai `frappe.client.get`, karena `bench execute frappe.get_doc` tidak bisa dijalankan di v16.63.1 (semua dokumen tetap dibaca dengan `frappe.get_doc` oleh `scripts/roundtrip.sh`); dan `karat gen types` keluar dari butir 5 (K-M6-62) | `scripts/m6-acceptance1.sh`, `scripts/m6-acceptance3.sh`, `scripts/m6-acceptance5.sh`, `scripts/m6-acceptance6.sh`, `scripts/appcycle.sh`, `scripts/demo-parity.sh`, `e2e/tests/desk-demo-app.spec.ts`; semuanya `ok` di `20261226T060515Z`; [docs/m6/acceptance-map.md](m6/acceptance-map.md) bagian 2 | Butir 1: "`karat new-site` membuat site yang bisa dipakai (login, setup wizard, Desk, ToDo) di mesin tanpa Python, Node, dan jaringan." Butir 2: "App contoh dalam Rust dengan 3 DocType, 1 controller, 1 Script Report yang logikanya fungsi Rust, dan 1 workflow tanpa `condition` lulus E2E, dan hasilnya sama dengan app kembarannya di Frappe." Butir 3: "Site buatan Karat yang hanya berisi frappe lolos `bench migrate` di oracle tanpa DDL dan tanpa perubahan skema." Butir 5: "Project dari `karat new` dan `karat new-app` di luar repo ter-build tanpa jaringan sesudah `cargo vendor`, lalu `karat install-app` mengaktifkan app-nya di site." Butir 6: "Uji rilis: binary baru yang membawa satu patch dan satu field baru dipasang, `karat serve` menahan site yang tertinggal, lalu `karat migrate --all-sites` menyelesaikan dua site tanpa kehilangan data." NFR-3: "Satu binary per project, berisi Karat, app project itu, dan bundle Desk bila fiturnya dinyalakan." Status: **diterima user 29 Des 2026** (K-M6-148). Tafsirnya disetujui user 22 Des 2026 (U18, K-M6-3). Menurut teks ini keenam acceptance M6 lulus di ketiga run penutupan (`20261229T032702Z`, `20261229T042026Z`, `20261229T051214Z`). |
| E-28 | — | — | Tidak dipakai. Dicadangkan untuk acceptance 5 lewat `--karat-path` bila vendor data upstream (U3) ditolak; user menyetujui U3 pada 22 Des 2026 (K-M6-3) | `docs/m6/plan.md` bagian 6 | Tidak ada. Status: **tidak dipakai** |
| E-29 | Isi M6 yang dipindah ke M7 (`SPEC.md:566` dan baris FR di kolom berikut) | FR-CLI-14 (`:401`), NFR-8 (`:467`), FR-DESK-11 (`:359`), FR-DESK-12 (`:360`), FR-JOB-4 (`:370`), FR-SDK-3 (`:385`), dan FR-SDK-4 (`:386`) seluruhnya di M6 | Yang pindah ke M7 `SPEC.md:577`: (1) FR-CLI-14 `setup systemd` dan `setup nginx`; (2) gerbang NFR-8, sedangkan pengukurannya di M6 (U19); (3) FR-DESK-11: `condition` transisi dan `evaluate_as_expression` (S-DOC-24, U12); (4) FR-DESK-11: email workflow (S-DOC-24) dan `/confirm_workflow_action` (S-WWW-12 b); (5) Prepared Report (S-DESK-14, bagian S-PERM-01 dan S-JOB-01); (6) Custom Report (S-DESK-14) dan ekspor latar belakang (S-DESK-03 bagian 1, S-DESK-14). Ekspor Excel di-port S37; (7) Script Report frappe selain ToDo dan Permitted Documents For User (S-DESK-12); (8) editor Dock dan Sidebar (S-HTTP-02); (9) method frappe inti lain di S-HTTP-02, daftarnya di "Rincian E-29" di bawah; (10) `/api/v2/discovery*` (S-HTTP-18); (11) email ringkasan Document Follow dan Event, dan cetakan PDF sebagai lampiran email (S-JOB-01, S-DESK-10, S-DESK-11). Penulis email Desk di-port S38, dan Reminder S32; (12) carry-over M5: `prepare` per sisi (C-M5-1), View Log `read_only` (C-M5-2 #17), dan paritas baca-saja FR-CLI-12 (G13); (13) kaskade hapus User (S-DOC-21, U8); (14) tidak dipakai: Server Script tetap tidak dijalankan (ADR 0010, K-M6-109 c), jadi S-DOC-14 dan S-MISC-06 permanen (`SPEC.md:45`) dan bukan isi M7; (15) `karat gen types` (FR-SDK-4), potongan P-1; (16) report "User Doctype Permissions" (S-DESK-12), potongan P-4; (17) Jinja di luar subset di template milik site, yaitu Print Format, Letter Head, dan field HTML (S-DESK-10), Email Template (S-DOC-26), dan berkas templat email (S-DOC-28); (18) memasang `frappe` di atas DB yang sudah berisi data: `install-app frappe --force` dan `restore` atas backup tanpa `frappe` (S-CLI-07, FR-CLI-2 `:389`, FR-CLI-8 `:395`). DocType bawaan yang belum di-port, misalnya Notification dan Webhook, tidak lewat errata ini, melainkan E-24 | `docs/stubs.md` (14 baris yang merujuk E-29); `docs/m6/plan.md` bagian 0; U1, U8, U11, U12, U19; K-M6-3, K-M6-62, K-M6-109, K-M6-115 | `SPEC.md:566` dan baris FR di atas dibaca tanpa butir (1) sampai (13) dan (15) sampai (18); butir itu ditambahkan ke isi M7 (`SPEC.md:579`). Status: **diterima user 29 Des 2026** (K-M6-148). Lingkupnya disetujui user 22 Des 2026 (U1, K-M6-3); butir (15) dan (16) dipotong user 23 Des 2026 (K-M6-62); butir (9), (17), dan (18) diterima user 26 Des 2026 (K-M6-109). |

**Catatan E-15 (penutupan M4, R14).** Syarat (3) E-15 (kelas guard per baris) kini dicatat di kolom "Kelas"
`docs/stubs.md` (`D-4`, `diam`, `D-4+diam`; M4-D13 a, sumber kebenaran tunggal sejak bootstrap M4, dikoreksi S14).
Tabel ADR 0003 "Registri yang bertahan melewati M4" menjadi catatan historis penutupan M3 dan hanya merujuk kolom itu.
Syarat (1)–(3) ditegakkan `crates/karat-cli/tests/stub_registry.rs` (aturan 6 dengan `KARAT_STUB_GATE=M4`, aturan 7–9
tegas sejak gerbang M4), syarat (4) oleh H5, H9, dan H11 di `scripts/ci.sh` (tafsir E-18).

## Rincian E-29: method frappe inti yang belum di-port (S-HTTP-02)

Daftar final S1 M6 (22 Desember 2026), diminta `docs/m6/plan.md` 4.1 baris S-HTTP-02. Sumbernya: semua fungsi tingkat
modul ber-`@frappe.whitelist()` di `reference/frappe/frappe/**/*.py` tag v16.63.1 (645 fungsi, tanpa uji; method kelas
milik S-HTTP-21) dikurangi yang ditemukan `karat_cli::registry()` lewat `resolve_override` pada `7efb833` (166 fungsi).
Sisanya 479 fungsi, semuanya dijawab D-4 lewat S-HTTP-02 sampai di-port. Method yang di-port lebih awal oleh tahap mana
pun keluar dari daftar tanpa keputusan baru; menambah isi daftar butuh keputusan user. Tabel plan yang disetujui user (U1)
hanya menyebut lima contoh method. Pemindahan ke-255 method ke M7 diterima user 26 Desember 2026 (K-M6-109). Sesudah itu
104 di antaranya keluar di M6, yaitu 97 di gelombang 5 (S32 sampai S36 dan S38, K-M6-115; 93 di-port dan 4 dilayani sebagai query
Link) dan tujuh sesudah uji manual user (K-M6-126, K-M6-128).
Dari daftar kedua, empat method dipindah ke S14, yang sudah mem-port-nya, dan empat method kotak masuk di-port S38.

| Kelompok | Jumlah | Jangkar |
| --- | --- | --- |
| Flow, Studio, automation engine: `frappe.flow.*`, `frappe.studio.*`, `frappe.automation_engine.*`, `frappe.www.studio.*` | 75 | `Permanen (SPEC.md:73)` |
| Modul website: `frappe.website.*`, `frappe.www.contact.send_message`, `frappe.www.list.get_list_data`, `frappe.search.web_search`, `frappe.utils.global_search.web_search`, `frappe.templates.includes.comments.comments.add_comment` | 21 | `Permanen (SPEC.md:74)` |
| Query Link yang sudah dilayani registri query (`search::queries::QUERIES`), hanya panggilan langsungnya D-4: `user_query`, `role_query`, dan sejak S36 `frappe.contacts.address_and_contact.filter_dynamic_link_doctypes`, `frappe.contacts.doctype.address.address.address_query`, `frappe.contacts.doctype.contact.contact.contact_query`, `frappe.core.doctype.log_settings.log_settings.get_log_doctypes` | 6 | `SPEC.md:577` (E-29) |
| Milik tahap M6 (daftar pertama di bawah) | 142 | `SPEC.md:359-361`, `:370`, `:389`, `:399`, `:412`; S32 sampai S36, S38, dan uji manual `:406` (K-M6-115, K-M6-126, K-M6-128) |
| "Ditunda ke M7" menurut SPEC (daftar kedua) | 84 | `SPEC.md:79` (33), `:80` (2), `:81` (46), `:82` (3) |
| Ditunda ke M7 lewat E-29 (daftar ketiga) | 151 | `SPEC.md:577` (E-29) |

Milik tahap M6, ke-142-nya sudah di-port:

- **S2** (2): `frappe.core.doctype.server_script.server_script.{enabled, get_autocompletion_items}`.
- **S9** (1): `frappe.core.doctype.module_def.module_def.get_installed_apps`.
- **S12** (6): `frappe.email.doctype.email_account.email_account.set_email_password`,
  `frappe.email.doctype.email_queue.email_queue.{retry_sending, send_now, toggle_sending}`,
  `frappe.email.queue.unsubscribe`, `frappe.www.login.login_via_key`.
- **S13** (5): `frappe.desk.query_report.{export_query, get_script, run}`,
  `frappe.core.doctype.access_log.access_log.make_access_log` (dipanggil dialog ekspor report),
  `frappe.core.report.permitted_documents_for_user.permitted_documents_for_user.query_doctypes` (filter wajib report R6).
- **S14** (7): `frappe.printing.doctype.print_format.print_format.make_default`,
  `frappe.printing.doctype.print_settings.print_settings.{follow_print_settings_pdf_generator,
  is_print_server_enabled}`, `frappe.printing.page.print.print.{get_print_settings_to_show, get_print_styles}`,
  `frappe.utils.print_format.render_letterhead_for_print`, `frappe.www.printview.get_html_and_style`.
- **S15** (7): `frappe.model.workflow.{apply_workflow, bulk_workflow_approval, can_cancel_document,
  get_common_transition_actions, get_transitions}`, `frappe.workflow.doctype.workflow.workflow.{get_workflow_methods,
  get_workflow_state_count}`.
- **S17** (7): `frappe.apps.get_incomplete_setup_route`,
  `frappe.desk.page.setup_wizard.setup_wizard.{complete_app_setup, initialize_system_settings_and_user,
  load_languages, load_messages, load_user_details, setup_complete}`.
- **S18** (3): `frappe.utils.change_log.{get_versions, show_update_popup, update_last_known_versions}`.
- **S32** (12): `frappe.automation.doctype.reminder.reminder.create_new_reminder`, `frappe.desk.calendar.{get_events,
  update_event}`, `frappe.desk.doctype.event.event.{delete_communication, update_attending_status}`,
  `frappe.desk.doctype.note.note.{mark_as_seen, reset_notes}`, `frappe.desk.gantt.update_task`,
  `frappe.desk.treeview.{add_node, get_all_nodes, get_children}`, `frappe.utils.nestedset.rebuild_tree_for_doctype`.
- **S33** (29): `frappe.core.doctype.deleted_document.deleted_document.{bulk_restore, restore}`,
  `frappe.desk.doc_preview.get_preview`, `frappe.desk.doctype.kanban_board.kanban_board.{add_card, add_column,
  archive_restore_column, get_kanban_board_data, get_kanban_boards, get_kanban_column_page, get_kanban_group_values,
  quick_kanban_board, save_settings, set_indicator, update_column_order, update_order, update_order_for_single_card}`,
  `frappe.desk.doctype.list_filter.list_filter.{delete_list_filter, delete_list_layout, update_list_filter,
  update_list_layout}`, `frappe.desk.doctype.list_view_settings.list_view_settings.{get_default_listview_fields,
  save_listview_settings}`, `frappe.desk.form.linked_with.{delete_all_linked_docs, get, get_linked_docs_to_delete}`,
  `frappe.desk.form.load.get_filtered_attachments`, `frappe.desk.link_preview.get_preview_data`,
  `frappe.desk.search.awesomebar_search`, `frappe.utils.global_search.search`.
- **S34** (20): `frappe.desk.desktop.update_onboarding_step`,
  `frappe.desk.doctype.custom_html_block.custom_html_block.get_custom_blocks_for_user`,
  `frappe.desk.doctype.dashboard.dashboard.{get_permitted_cards, get_permitted_charts}`,
  `frappe.desk.doctype.dashboard_chart.dashboard_chart.{add_chart_to_dashboard, create_dashboard_chart,
  create_report_chart, get_charts_for_user, get_parent_doctypes}`,
  `frappe.desk.doctype.dashboard_chart_source.dashboard_chart_source.get_config`,
  `frappe.desk.doctype.dashboard_settings.dashboard_settings.save_chart_config`,
  `frappe.desk.doctype.form_tour.form_tour.{reset_tour, update_user_status}`,
  `frappe.desk.doctype.number_card.number_card.{add_card_to_dashboard, create_number_card, create_report_number_card,
  get_cards_for_user}`, `frappe.desk.doctype.onboarding_step.onboarding_step.get_onboarding_steps`,
  `frappe.onboarding.{get_onboarding_status, update_user_onboarding_status}`.
- **S35** (10): `frappe.desk.doctype.custom_workspace.custom_workspace.reset_workspace_customization`,
  `frappe.desk.doctype.workspace.workspace.{delete_page, get_assignable_modules, get_manageable_workspaces,
  get_workspace_settings, new_page, save_page, set_workspace_module, update_page, update_workspace_settings}`.
- **S36** (13): `frappe.contacts.address_and_contact.remove_link`,
  `frappe.contacts.doctype.address.address.{get_address_display, get_default_address}`,
  `frappe.contacts.doctype.address_template.address_template.get_default_address_template`,
  `frappe.contacts.doctype.contact.contact.{address_query, download_vcard, download_vcards, get_contact_details,
  invite_user}`, `frappe.core.doctype.log_settings.log_settings.has_unseen_error_log`,
  `frappe.desk.doctype.notification_type.notification_type.{enable_email_for_all_users, get_notification_types}`,
  `frappe.email.doctype.email_group.email_group.add_subscribers`.
- **S38** (13): `frappe.core.doctype.communication.email.{make, mark_email_as_seen, undo_email_send}`,
  `frappe.email.doctype.email_template.email_template.{get_email_template, get_email_templates}`,
  `frappe.email.{get_communication_doctype, get_contact_list, get_recipient_avatars, relink}`,
  `frappe.email.inbox.{mark_as_closed_open, mark_as_spam, mark_as_trash, move_email}`.
- **Uji manual** (7, K-M6-126 dan K-M6-128): `frappe.desk.doctype.system_health_report.system_health_report.get_job_status`,
  `frappe.core.doctype.system_settings.system_settings.load`,
  `frappe.desk.doctype.global_search_settings.global_search_settings.{get_global_search_field_options,
  reset_global_search_settings_doctypes, update_global_search_fields}`,
  `frappe.desk.doctype.notification_settings.notification_settings.get_emailable_notification_types`,
  `frappe.desk.doctype_settings.settings_map.has_settings_map`.

"Ditunda ke M7" menurut SPEC:

- **PDF, raw printing, Print Format Builder, `SPEC.md:79`** (33):
  `frappe.printing.doctype.network_printer_settings.network_printer_settings.get_network_printer_settings`,
  `frappe.printing.doctype.print_format.classic_converter.get_beta_layout`,
  `frappe.printing.doctype.print_format.print_format.{apply_draft, convert_to_builder, create_custom_format,
  delete_version, discard_draft, get_version_fields, get_versions, restore_classic_layout, restore_version, save_draft,
  save_version}`, `frappe.printing.page.print_format_builder_beta.print_format_builder_beta.get_google_fonts`,
  `frappe.utils.pdf.is_wkhtmltopdf_valid`, `frappe.utils.print_format.{download_multi_pdf, download_multi_pdf_async,
  download_pdf, download_report_pdf, print_by_server, render_report_jinja, report_to_pdf}`,
  `frappe.utils.print_format_generator.{check_conditions, download_builder_preview_pdf, download_pdf,
  get_formatted_field_values, get_page_size_mm, get_qr_code, render_builder_preview, render_jinja_template}`,
  `frappe.utils.weasyprint.download_pdf`, `frappe.utils.weasyprint_legacy.download_pdf`,
  `frappe.www.printview.get_rendered_raw_commands`.
- **Terjemahan, `SPEC.md:80`** (2): `frappe.translate.{get_all_languages, update_translations_for_source}`.
- **Data Import, email masuk, OAuth, social login, LDAP, 2FA (termasuk SMS), `SPEC.md:81`** (46):
  `frappe.core.doctype.data_import.data_import.{download_errored_template, download_import_log, download_skipped_rows,
  download_template, form_start_import, get_export_count, get_import_fields, get_import_log_count, get_import_logs,
  get_import_status, get_preview_from_template, stop_data_import}`,
  `frappe.core.doctype.sms_settings.sms_settings.{get_contact_number, send_sms}`,
  `frappe.desk.form.grid_import.{download_template, get_column_map, parse_file, parse_google_sheet, validate_rows}`,
  `frappe.email.doctype.email_account.email_account.{get_append_to, pull_emails}`,
  `frappe.email.inbox.create_email_flag_queue`,
  `frappe.integrations.doctype.connected_app.connected_app.{callback, has_token}`,
  `frappe.integrations.doctype.ldap_settings.ldap_settings.{login, reset_password}`,
  `frappe.integrations.google_oauth.callback`, `frappe.integrations.oauth2.{approve, authorize, get_token,
  introspect_token, openid_profile, register_client, revoke_token}`, `frappe.integrations.oauth2_logins.{custom,
  login_via_facebook, login_via_fairlogin, login_via_frappe, login_via_github, login_via_google, login_via_keycloak,
  login_via_office365, login_via_salesforce}`, `frappe.twofactor.reset_otp_secret`,
  `frappe.www.login.login_via_token`, `frappe.www.third_party_apps.delete_client`.
- **Rename, `SPEC.md:82`** (3): `frappe.client.rename_doc`, `frappe.model.rename_doc.update_document_title`,
  `frappe.rename_doc`.

Ditunda ke M7 lewat E-29. Selain method di bawah, E-29 juga memuat dua cabang method yang sudah terdaftar: parameter
`method` `upload_file`, dan query `search_widget` yang tidak terdaftar (S-DESK-02). Dua cabang lain sudah di-port:
`filters` pada `frappe.desk.doctype.event.event.get_events` (S32) dan cabang enqueue
`frappe.desk.form.linked_with.cancel_all_linked_docs` (`process_linked_docs_in_background`, S33).

- **Editor Dock dan Sidebar (K-b, M4-D19)** (23):
  `frappe.desk.doctype.custom_sidebar.custom_sidebar.{get_sidebar_layer, get_site_sidebar_layer,
  get_user_sidebar_layer, reset_site_sidebar, reset_to_standard, reset_user_sidebar, save_sidebar_customization,
  save_site_sidebar}`, `frappe.desk.doctype.dock.dock.{get_app_dock_layer, get_site_dock_layer, get_user_dock_layer,
  mark_as_standard, reset_dock_for_everyone, save_app_dock, save_site_dock, save_user_dock, unmark_as_standard}`,
  `frappe.desk.doctype.sidebar.sidebar.{get_app_sidebar_layer, mark_as_standard, reset_app_sidebar, save_app_sidebar,
  unmark_as_standard}`, `frappe.desk.doctype.sidebar_item_group.sidebar_item_group.get_reports`.
- **Desktop, layout, dan sisa penyunting workspace dan dashboard** (7):
  `frappe.desk.doctype.dashboard.dashboard.submit_insights_dashboards_prompt`,
  `frappe.desk.doctype.desktop_icon.desktop_icon.add_workspace_to_desktop`,
  `frappe.desk.doctype.desktop_layout.desktop_layout.{delete_layout, save_layout}`,
  `frappe.desk.doctype_settings.settings_map.get_settings_map`,
  `frappe.desk.page.workspace_restore.workspace_restore.{get_restorable_workspaces, restore_workspace_edits}`.
- **Report di luar R6, Custom Report, Prepared Report, print report** (15):
  `frappe.core.doctype.data_export.exporter.export_data`,
  `frappe.core.doctype.duckdb_sync.duckdb_sync.{is_data_sync_pending, start_data_sync}`,
  `frappe.core.doctype.prepared_report.prepared_report.{delete_prepared_reports, download_attachment,
  enqueue_json_to_csv_conversion, get_reports_in_queued_state, make_prepared_report, stop_prepared_report}`,
  `frappe.core.report.database_storage_usage_by_tables.database_storage_usage_by_tables.optimize_doctype`,
  `frappe.desk.query_report.{get_data_for_custom_field, get_print_format_data, save_report}`,
  `frappe.desk.reportview.get_filter_dashboard_data`, `frappe.utils.csvutils.send_csv_to_client`.
- **Digest, impor grup email, undangan, dan email workflow** (12): `frappe.core.api.user_invitation.{accept_invitation,
  cancel_invitation, get_pending_invitations, invite_by_email, resend_invitation}`,
  `frappe.email.doctype.auto_email_report.auto_email_report.{download, send_now}`,
  `frappe.email.doctype.email_group.email_group.import_from`,
  `frappe.email.doctype.notification.notification.get_documents_for_today`, `frappe.email.email_body.get_email_html`,
  `frappe.workflow.doctype.workflow_action.workflow_action.{apply_action, confirm_action}`.
- **Integrasi vendor (Frappe Cloud, Google, push, webhook)** (51): `frappe.integrations.frappe_providers.*` (39
  method), `frappe.integrations.doctype.geolocation_settings.geolocation_settings.autocomplete`,
  `frappe.integrations.doctype.google_calendar.google_calendar.{authorize_access, google_callback, sync}`,
  `frappe.integrations.doctype.google_contacts.google_contacts.{authorize_access, sync}`,
  `frappe.integrations.doctype.webhook.webhook.get_all_queues`, `frappe.push_notification.{auth_webhook, subscribe,
  unsubscribe}`, `frappe.utils.telemetry.pulse.client.{boot_config, get_debug_info}`.
- **Lain** (43): `frappe.apps.set_app_as_default`,
  `frappe.automation.doctype.assignment_rule.assignment_rule.bulk_apply`,
  `frappe.automation.doctype.auto_repeat.auto_repeat.{generate_message_preview, get_auto_repeat_doctypes,
  make_auto_repeat, update_reference}`, `frappe.concurrency_limiter.get_stats`,
  `frappe.core.doctype.installed_applications.installed_applications.{get_installed_app_order,
  update_installed_apps_order}`, `frappe.core.doctype.package.package.get_license_text`,
  `frappe.core.doctype.recorder.recorder.{add_indexes, optimize}`,
  `frappe.core.doctype.rq_job.rq_job.{remove_failed_jobs, stop_job}` (di-port di M7, K-M7-5),
  `frappe.core.doctype.user_type.user_type.{get_user_id,
  get_user_linked_doctypes}`,
  `frappe.desk.doctype.notification_settings.notification_settings.get_subscribed_documents`, `frappe.desk.doctype.route_history.route_history.frequently_visited_links`,
  `frappe.desk.doctype.system_console.system_console.{execute_code, show_processlist}`,
  `frappe.desk.form.activity.{get_activity_timeline, get_more_email_activities, get_more_milestone_activities}`,
  `frappe.desk.notifications.get_notifications`, `frappe.model.mapper.{make_mapped_doc, map_docs}`,
  `frappe.modules.utils.export_customizations`, `frappe.recorder.{delete, export_data, get, import_data, start, status,
  stop}`, `frappe.sessions.get_boot_assets_json`, `frappe.utils.diff.{get_version_diff, version_query}`,
  `frappe.utils.file_manager.add_attachments`, `frappe.utils.goal.get_monthly_goal_graph_data`,
  `frappe.utils.island.get_island_assets`, `frappe.utils.legacy_gravatar_cleanup.submit_gravatar_deletion_prompt`,
  `frappe.utils.new_navigation_nudge.submit_new_navigation_prompt`, `frappe.utils.sbom.generate_sbom`.

## Bukan errata

- FR-DB-2 ("string fungsi SQL mentah ditolak") sesuai mode qb `database/query.py:_validate_select_field`
  (`SQL functions are not allowed as strings in SELECT`), dan ditiru apa adanya; mode compat reportview memakai jalur
  `sql_metadata`/`extract_fieldnames` upstream yang juga di-port (S-QUERY-03 untuk bentuk yang belum).
- Teks error Python yang berbeda di jalur non-Desk (decoder JSON, teks SQL MariaDB) diatur kebijakan
  [ADR 0002](adr/0002-kesetaraan-teks-error.md) (Tier B, DEV-23), bukan kesalahan SPEC.
