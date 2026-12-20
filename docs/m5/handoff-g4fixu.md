# Serah terima M5 tahap G4-fix-u (gelombang 5): akun dan Desk

G4-fix-u memperbaiki temuan review G4 lajur akun dan Desk (M5-D20; K-M5-63 b/d, K-M5-69, K-M5-70, K-M5-71, K-M5-72,
K-M5-75, K-M5-79; [review-g4.md](review-g4.md) bagian 2-4), sebelum gladi ulang G4 (K-M5-67). Port 19541 (proses kedua
19546; OE 19791/19891/19991), DB `karat_m5g41` (DB OE `karat_m5g41_oe`, tahap OE `g4-fix-u`). Path pemilik: baris
`G4-fix-u` di `docs/m5/owners.tsv` (ORCH `d263012`).

Butir (urut prioritas, prompt tahap; keamanan dulu):

1. G4B-3 [K] (K-M5-69): `get_next` fail-safe DEV-45 tidak bisa dilewati dengan huruf besar atau lipatan Unicode
   (`MASKED_NOTE`, `maſked_note`, `HIDDEN_AMOUNT`, `hıdden_amount`): kanonikalisasi `sort_field` menurut pencocokan
   identifier MariaDB.
2. G4B-1 [K] (K-M5-69, K-M5-70): `reset_password` tanpa enumerasi untuk pagar S-DOC-08 berbasis konfigurasi
   (Notification atas User, Notification standar "Error Log", User Type non-standar): prapemeriksaan guard User untuk
   `db_set` dan guard Error Log untuk insert.
3. G4B-2 (a) [K] (K-M5-69) dan K-M5-63 b: endpoint `update_password` memeriksa pagar S-DOC-08 atas User (dan D-4
   S-AUTH-14 sesudah `login_as`) sebelum commit `clear_sessions`; `getdoc` Error Log tidak meng-commit `seen=1` sebelum
   D-4 S-DESK-09.
4. G4B-4 [K] (K-M5-71, DEV-58): `add_comment` lewat semua pintu `run_doc_method`/`execute_doc_method` untuk pemanggil
   selain Administrator: `comment_email`/`comment_by` dipaksa user sesi, `comment_type` selain "Comment" ditolak.
5. G4A-2 (K-M5-72): `sign_up` cabang `disable_signup` di-port; cabang lain D-4 S-HTTP-02 berjangkar M6 `SPEC.md:412`.
6. handoff-wave4 bagian 10 butir 6 (K-M5-79): `view_log.deferred_insert()` di mode baca-saja (S-DOC-10).
7. K-M5-63 d: skenario `write/naming/*` Document Naming Rule bersyarat untuk Property Setter (K-M5-45 b).
8. G4B-2 (b) (K-M5-75): sesi yatim saat login dengan pagar Activity Log/User Type, bila <= ±1 jam.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | `8e2933d` |
| 1. G4B-3 `get_next` ejaan identifier (K-M5-69) | selesai. `form_utils.rs:readable_sort_field`: kolom standar persis -> jalur upstream; field meta persis -> aturan K-M5-49; selain itu `hidden_identifier_match` membiarkan MariaDB sendiri menyelesaikan identifier `sort_field` terhadap tabel turunan berkolom nama field yang tersembunyi bagi session user (`SELECT <sf> FROM (SELECT 1 AS <f1>, ...) t LIMIT 0`; 1054 = tidak cocok, galat lain diteruskan), lalu `creation` bila cocok. Bukti pencocokan MariaDB 11.8.9 di DB `karat_m5g41` (`SELECT <ident> FROM tabKT Types`): `MASKED_NOTE`, `maſked_note`, `HIDDEN_AMOUNT`, `hıdden_amount` diterima; `másked_note`, Kelvin U+212A, `hİdden_amount` (U+0130), dan spasi di akhir 1054, sama dengan kolasi `utf8mb3_general1400_as_ci` (bukan `general_ci` `information_schema`, yang juga mencocokkan `másked_note` dan spasi di akhir, jadi tidak dipakai). Uji `karat-desk --test g3fixu_get_next_db` `g4fixu_get_next_ejaan_identifier_mariadb` (user_limited lima ejaan -> `creation`, `TITLE` = `title`, `másked_note`/spasi akhir 1054, user_sysmgr ejaan lain = urutan asli) GAGAL dengan kode lama (`MASKED_NOTE` -> `ktt-006`, hunk sumber dibalik `git apply -R`) dan LULUS. Skenario `read/timeline/get_next` +6 langkah (4 ber-`deviation: DEV-45`, 2 kontrol user_sysmgr): self-check oracle hidup 30/30 PASS (kunci bersama, baca saja), oracle hidup vs Karat 19541 24 PASS + 6 DEV. Baris DEV-45 diperbarui (catatan rencana diganti keterangan perbaikan) | `c1b28b1` |
| 2. G4B-1 `reset_password` tanpa enumerasi pagar S-DOC-08 (K-M5-69, K-M5-70) | selesai. `account.rs:reset_password_d4_precheck` dipanggil sesudah rate limit dan sebelum `get_user_doc`, tanpa bergantung pada user yang dituju: (1) `karat_doc::dispatch::precheck_db_set(User)` menelusuri `before_change` lalu `on_change` dengan urutan `run_method` (pagar controller, `doc_events` tanpa handler -> D-4, `evaluate_milestone` dengan Milestone Tracker aktif, `after_hooks` Notification/Webhook/Server Script/Automation Flow); (2) `password_reset_mail_d4` (S-AUTH-13) seperti G3-fix-u; (3) bila bukan mode baca-saja, `karat_doc::guard::precheck_save(Error Log, Use::InternalInsert)` (pagar status + semua sumber `GUARD_SQL`, termasuk User Type non-standar global dan Notification standar "Error Log"), karena `OutgoingEmailError` atau galat lain berujung `log_error` insert Error Log. Di mode baca-saja `log_error` lewat `deferred_insert` tanpa pagar simpan, jadi langkah (3) dilewati. Uji `karat-desk --test g4fixu_account_db` `g4fixu_reset_password_tanpa_enumerasi_pagar_s_doc_08`: tiga konfigurasi (Notification atas User event Save; Notification standar "Error Log" di-enable; User Type non-standar) x empat masukan (`user_limited`, user tidak ada, `user_disabled`, Administrator) -> jawaban identik (501 dengan pesan pagar yang sama), `reset_password_key` `user_limited` tetap kosong, jumlah Error Log tetap; kontrol tanpa konfigurasi: `user_limited` dan user tidak ada sama-sama `None`. GAGAL dengan kode lama (hunk `account.rs` dibalik: user tidak ada, nonaktif, dan Administrator `Ok(None)` vs `user_limited` Err di ketiga konfigurasi) dan LULUS. Bukti OE vs Karat sebagai skenario tidak layak: Karat tidak bisa membuat atau meng-enable Notification/User Type lewat HTTP (controller belum di-port, D-4 S-DOC-12), dan difftest tidak punya persiapan SQL per sisi (sama dengan K-M5-64); perilaku upstream sudah dibuktikan verifikator review G4 di OE `v92` (ketiga user body generik identik 200). Baris S-AUTH-13 diperbarui (kalimat review-g4 4.5 dan prapemeriksaan G4B-1). Catatan: ID FR di judul commit `ce6bc47` (FR-AUTH-5) kurang tepat; jalurnya endpoint akun FR-DESK-9 | `ce6bc47` |
| 3. G4B-2 (a) `update_password` dan K-M5-63 b (K-M5-69, K-M5-70) | selesai. (a) `account.rs:update_password_d4_precheck` dipanggil sesudah user ditentukan dan sebelum `_update_password` (tulisan `__Auth`, `clear_sessions(force=True)` yang meng-commit per sesi): `user_type_d4_precheck` (G3-fix-u), `guard::precheck_save(User, Save)` (pagar `reset_user_data`), `precheck_save(Version, InternalInsert)` bila User `track_changes`, `precheck_save(Activity Log, InternalInsert)` (`logout_feed`/`login_feed`), lalu, bila `login_as` akan jalan (`should_run_2fa` kini dihitung lebih dulu, hanya baca), `karat_auth::login::login_as_d4_precheck` (hook `on_login`, Notification User S-AUTH-09, `session_creation_d4_precheck`). (b) K-M5-63 b S-AUTH-14: fungsi syarat murni `hooks.rs:trigger_d4_precheck`, `apps.rs:hooks_d4_precheck`, `home.rs:hooks_d4_precheck` (pesan sama dengan jalur nyata, sengaja lebih luas); `login.rs:session_creation_d4_precheck` juga dipanggil `post_login` sebelum commit `Session.start` (login, `impersonate`, `update_password`) dan logout sebelum commit `delete_session` (sapuan K-M5-70). (c) K-M5-63 b Error Log: `error_log.rs:onload_commits` (syarat commit `seen=1`) dan `docinfo.rs:get_docinfo_d4_precheck` (markdown Comment S-DESK-09 lewat fungsi yang sama dengan `add_comments`, hook `additional_timeline_content` S-DOC-10) dipanggil `getdoc` sebelum `run_onload`. Uji `karat-desk --test g4fixu_account_db`: `g4fixu_update_password_pagar_s_doc_08_sebelum_commit` (Notification atas User + 2 sesi; Notification atas Activity Log tanpa sesi, jembatan `AuthEvents` dan login manager terpasang; `logout_all_sessions` 0 dengan `logout_on_password_reset` 1 bawaan) -> 501 pagar, `__Auth`/`tabSessions` tetap, tanpa Activity Log; `g4fixu_getdoc_error_log_d4_sebelum_commit_seen` (Comment berisi tabel markdown2) -> 501 "tabel", `seen` tetap 0; kontrol tanpa Comment -> lulus, `seen=1` ter-commit. Keduanya GAGAL dengan kode lama (hunk `account.rs` dan `load.rs` dibalik: User -> sesi 0 dari 2, sandi berganti, 2 Activity Log; Activity Log -> sesi yatim 1, sandi berganti; Error Log `seen`=1) dan LULUS. Cabang D-4 fungsi syarat S-AUTH-14 tidak teruji DB: kondisinya hook app selain frappe/karat_fixtures (manifest D-12), jadi hanya jalur no-op yang dilalui uji `karat-auth`/`karat-desk` penuh (semua lulus). Baris S-AUTH-14 diperbarui | `3416072` |
| 4. G4B-4 DEV-58 `add_comment` (K-M5-71) | selesai. OE 20 Des (butir 7): self-check 8/8 PASS, OE vs Karat 2 PASS + 6 DEV-58 sesudah langkah kontrol dipindah ke posisi 2 (di posisi 4 nomor `<Hn>`/`<TSn>` bergeser karena Karat tidak membuat Comment di langkah yang ditolak). `ops.rs:add_comment_author` dipanggil `add_comment_method` (satu titik semua pintu `run_method_on`; grep 20 Des: tidak ada pintu lain) sesudah validasi tipe/key upstream dan sebelum insert: selain Administrator, `comment_type` != "Comment" -> `frappe.throw` PermissionError "Not permitted to add a comment of type {comment_type}"; `comment_email` = user sesi, `comment_by` = `get_fullname` user sesi. Uji `karat-desk --test g4fixu_add_comment_db`: `g4fixu_add_comment_semua_pintu_dev58` (router lengkap, token `user_limited`, empat pintu: v1 `run_doc_method` KT Series baca saja, v2 `run_doc_method`/REST v1/REST v2 KT Timeline; Assigned -> 403 tanpa baris; Comment palsu -> tersimpan atas nama `user_limited`/"User Terbatas"; Comment dan `_comments` dipulihkan) GAGAL dengan kode lama di keempat pintu (200, Comment Assigned atas nama `user_sysmgr`) dan LULUS; `g4fixu_add_comment_administrator_paritas` (nilai klien dipakai). Skenario baru `write/timeline/add_comment_dev58` (`user_limited`, `isolation: reset`, 6 langkah `deviation: DEV-58`, 1 langkah kontrol klien jujur tanpa deviation, `db_diff` off ber-deviation DEV-58), `--check` lulus. Baris DEV-58 diisi (lokasi, pesan, uji, skenario), catatan S-HTTP-21 dan `users.md` 2.2 | `f712fef` |
| 5. G4A-2 `sign_up` (K-M5-72) | selesai. OE 20 Des (butir 7): self-check 3/3 PASS, OE vs Karat 3/3 PASS (417, 417, 500). `account.rs:sign_up` terdaftar (`allow_guest`, tanpa batas metode HTTP, tiga argumen wajib `str`): `website_settings` `disable_signup` truthy -> `frappe.throw` ValidationError "Sign Up is disabled" judul "Not Allowed" (indikator merah); selain itu D-4 S-HTTP-02 `// STUB S-HTTP-02` (signup aktif). Uji `g4fixu_account_db` `g4fixu_sign_up_disable_signup`: fixture -> 417 tanpa User; Website Settings `disable_signup` 0 di transaksi uji -> 501, tanpa User (kode lama: method tidak terdaftar, uji panik di `reg.get`). Skenario baru `auth/sign_up_disabled` (Guest, 3 langkah: POST email baru, GET email user yang ada, argumen kurang), `--check` lulus. Baris S-HTTP-02 (lokasi, kalimat, jangkar M6 `SPEC.md:412` tanpa token milestone lain di kolom "Dihapus di"; `KARAT_STUB_GATE=M5`/`M4` `stub_registry` 15/15) dan `users.md` bagian 5.2 (baris `sign_up` dipisah, jangkar M6 `SPEC.md:412`) dikoreksi | `c559942` |
| 6. S-DOC-10 `view_log.deferred_insert()` mode baca-saja (K-M5-79) | selesai. `load.rs:add_viewed` (kini `async`) di mode baca-saja (`ctx.flags.read_only`, upstream `model/document.py:Document.add_viewed`) membangun DocState View Log (`viewed_by`, `reference_doctype`, `reference_name`) lalu `karat_doc::error_log::deferred_insert` (`Document.deferred_insert`: `set_new_name`, `owner`/`creation`, `get_valid_dict` tanpa kunci `doctype`, `RPUSH` ke `insert_queue_for_View Log`); cabang D-4 lama dihapus, cabang biasa (`commit_after_response`) tetap. Uji `karat-desk --test g4fixu_view_log_db` `g4fixu_getdoc_read_only_view_log_deferred_insert` (Event `track_views` di transaksi uji, `read_only` = true): `getdoc` Ok, tanpa baris View Log, request tidak ditandai commit, antrean +1 dengan record berisi `viewed_by` Administrator, `reference_doctype` Event, `reference_name`, `owner`, `creation` dan tanpa kunci `doctype`; antrean dipulihkan. GAGAL dengan kode lama (hunk `load.rs` dibalik: D-4 "add_viewed: deferred_insert View Log (read_only)") dan LULUS. Skenario tidak ditambah: mode baca-saja butuh `maintenance_mode`/`read_only` di config site (sama dengan S-HTTP-05, tanpa persiapan per sisi). Baris S-DOC-10 diperbarui (kalimat sisa D-4, jalur Error Log butir 3, kolom "Dihapus di") | `2cd08e1` |
| 7. K-M5-63 d skenario Document Naming Rule + Property Setter (K-M5-45 b) | selesai sebagai skenario M6 (bukan gerbang M5). Skenario baru `write/naming/dnr_property_setter` (Administrator, `isolation: reset`, 3 langkah `frappe.client.insert`: Document Naming Rule bersyarat `value = ${t}-cocok` untuk Property Setter dengan prefix ber-`${uniq}`, Property Setter yang cocok, Property Setter yang tidak cocok; `db_check` aturan dan Property Setter). Self-check OE 4/4 PASS (oracle: yang cocok bernama `<prefix>001`, yang tidak cocok `KT Simple-title-label`, counter aturan 1; `model/naming.py:set_new_name` 182-187). OE vs Karat: "gagal di luar milestone gerbang": insert Document Naming Rule lewat HTTP di Karat D-4 S-DOC-12 ("simpan Document Naming Rule (controller Python)"; controller `validate`/`on_update`/`on_trash` `Unported`, M6 `SPEC.md:412`), jadi langkah 2-3 dan dbdiff berbeda turunannya (tanpa aturan, Property Setter pertama bernama `autoname`). Karena itu `milestone: M6` (pola `write/user/change_password_outgoing`); sisi Karat tetap dibuktikan uji DB `karat-doc --test g3fixu_autoname_db` (aturan di-commit langsung ke DB). Port controller Document Naming Rule di M5 di luar path lajur ini (lihat "Permintaan ke tahap lain"). Skenario `write/timeline/add_comment_dev58` ikut diubah: langkah kontrol dipindah ke posisi 2 (OE vs Karat, butir 4) | `a79eed4` |
| 8. G4B-2 (b) sesi yatim login (K-M5-75) | selesai (dikerjakan, bukan M6). Perkiraan awal ±1 jam (batas K-M5-75); nyata ±35 menit kode dan uji. `karat_http::AuthEvents` mendapat method bawaan `precheck_authentication_log` (bawaan Ok, jembatan uji tanpa `karat-doc`), diimplementasikan `karat_doc::activity_log::precheck_authentication_log` (`guard::precheck_save` Activity Log `InternalInsert`, pagar yang sama dengan `add_authentication_log`); `karat_auth::feed::login_feed_d4_precheck` (kecuali Guest) dipanggil `hooks::trigger_d4_precheck` di posisi hook `login_feed` (urutan `on_session_creation` sama dengan jalur nyata), jadi `session_creation_d4_precheck` (login, `impersonate`, `login_as` dari `update_password`) menjawab D-4 pagar Activity Log sebelum commit `Session.start` (`auth.py:LoginManager.post_login` -> `make_session`, `sessions.py:Session.start` commit, lalu `feed.py:login_feed`). Uji `karat-desk --test g4fixu_login_activity_log_db` `g4fixu_login_pagar_activity_log_tanpa_sesi_yatim` (router lengkap, `POST /api/method/login` `user_limited`; Notification atas Activity Log, lalu User Type non-standar): 501 "simpan Activity Log ...", sesi, Activity Log, dan `last_login`/`last_ip`/`last_active` User tetap. GAGAL dengan kode lama (hunk `hooks.rs` dibalik: kedua konfigurasi meninggalkan sesi baru dan `last_login` ter-commit; baris dipulihkan uji) dan LULUS. Hunk `crates/karat-http/src/bridge.rs` (satu method trait bawaan) memakai baris `G4 *` karena tidak ada baris lajur untuk `karat-http` (lihat "Permintaan ke tahap lain"). Baris S-DOC-08 diperbarui (prapemeriksaan G4B-1, G4B-2, K-M5-75) | `3bf847b` |
| 9. Bukti sisi oracle G4B-1 dan G4B-2 (a) di OE (K-M5-69, pola K-M5-64) | selesai. Dua skenario baru `milestone: M6`, `isolation: reset`, tanpa `as:` (token per langkah): `write/user/reset_password_guard_s_doc_08` (System Manager token `user_sysmgr` insert Notification atas User event Save lewat `frappe.client.insert`, lalu `reset_password` Guest `user_limited`, user tidak ada, `user_disabled`, dan System Manager atas Administrator) dan `write/user/update_password_guard_s_doc_08` (Notification yang sama, lalu `update_password` token `user_limited` dengan `old_password`). Self-check OE: 6/6 dan 3/3 PASS (oracle: keempat `reset_password` 200 body generik identik; `update_password` 200). OE vs Karat: "gagal di luar milestone gerbang" di langkah 1 (insert Notification D-4 S-DOC-12 "simpan Notification (controller Python)", M6), langkah sesudahnya PASS (Karat tanpa Notification) dan dbdiff beda hanya karena baris Notification. Sisi Karat dengan konfigurasi itu: uji DB butir 2, 3, 8. Percobaan pertama `update_password` memakai `as: user_limited` + token System Manager: langkah token 403 di oracle (sesi cookie menang), jadi diganti token per langkah | (commit ini) |

## Sapuan D-4 sesudah commit tengah (K-M5-52, diperluas K-M5-70)

Pembaruan tabel `handoff-g3fixu.md` (bagian "Sapuan D-4 sesudah commit tengah") untuk pagar S-DOC-08 berbasis konfigurasi
(K-M5-70: Notification, Webhook, Server Script, Automation Flow atas User; Notification standar "Error Log"; User Type
non-standar; Activity Log). Titik commit tengah produksi diperiksa ulang 20 Des 2026 (`grep commit_and_chain`
`crates/*/src`); baris G3-fix-u yang tidak berubah (`updatedb`, `custom::commit`, `truncate`, bulk, job) tidak diulang.

| Titik commit tengah | D-4 yang bisa menyusul | Status |
| --- | --- | --- |
| `reset_password` (tanpa commit tengah; masalahnya enumerasi, K-M5-52) | pagar `db_set` User, pagar insert Error Log, S-AUTH-13 | diperbaiki butir 2 (`reset_password_d4_precheck`) |
| `update_password` endpoint: `clear_sessions(force=True)` -> `delete_session_hash` (commit per sesi) | pagar simpan User `reset_user_data` (semua sumber `GUARD_SQL`), insert Version, insert Activity Log (`logout_feed` sesi kedua dan seterusnya tidak berbeda dari yang pertama) | diperbaiki butir 3 (`update_password_d4_precheck`) |
| `update_password` endpoint: `login_as` -> `Session.start` (commit) | Activity Log `login_feed`, hook `on_session_creation`, `get_default_path`/`get_home_page` (S-AUTH-14) | diperbaiki butir 3 (pagar Activity Log + `login_as_d4_precheck`) |
| `post_login` login biasa dan `impersonate`: `Session.start` (commit) | hook `on_session_creation`, `home_page` `set_user_info` (S-AUTH-14) | diperbaiki butir 3 (`session_creation_d4_precheck` sebelum `make_session`) |
| sama | pagar Activity Log `login_feed` (Notification/Webhook/... atas Activity Log, User Type non-standar global) | diperbaiki butir 8 (K-M5-75, `feed::login_feed_d4_precheck` di urutan hook `on_session_creation`) |
| `impersonate`: insert Activity Log "Impersonate" dan Notification Log sebelum `login_as` | pagar insert keduanya | aman (sebelum commit pertama); pagar Activity Log `login_feed` sesudah commit sama dengan pagar insert "Impersonate" yang sudah lolos |
| logout (`logout_inner`): `delete_session` (Activity Log `logout_feed`, commit) lalu `post_login` Guest | S-AUTH-14 `on_session_creation`/`home_page` Guest | diperbaiki butir 3 (`session_creation_d4_precheck(Guest)` sebelum `delete_session`); pagar Activity Log `logout_feed` jatuh sebelum commit |
| `error_log.rs:onload` (`seen=1` + commit, `getdoc` Error Log) | S-DESK-09 markdown Comment, S-DOC-10 hook `additional_timeline_content` di `get_docinfo` | diperbaiki butir 3 (`get_docinfo_d4_precheck`); `link_titles` Error Log tidak punya Link ber-`show_title_field_in_link` (Link ke DocType), `add_viewed`/`add_seen` tidak berlaku (tanpa `track_views`/`track_seen`) |
| `login_manager_check_password` (Activity Log `Failed`, commit) | – (langsung `AuthenticationError`); pagar insert Activity Log jatuh sebelum commit | aman |

## Antarmuka nyata

| Antarmuka | Path | Butir |
| --- | --- | --- |
| `async fn readable_sort_field(..)` (kini kanonik menurut identifier MariaDB) + `async fn hidden_identifier_match(ctx, ident, names) -> FrappeResult<bool>` (privat) | `crates/karat-desk/src/timeline/form_utils.rs` | 1 |
| `pub async fn precheck_save(ctx, meta: &DocMeta, use_: Use) -> FrappeResult<()>` (status controller + semua sumber `GUARD_SQL`, tanpa dokumen) | `crates/karat-doc/src/guard.rs` | 2 |
| `pub async fn precheck_db_set(ctx, meta: &DocMeta) -> FrappeResult<()>` (`before_change`/`on_change` urutan `run_method`) | `crates/karat-doc/src/dispatch.rs` | 2 |
| `reset_password_d4_precheck`, `update_password_d4_precheck(ctx, user, login_as)` (privat) | `crates/karat-desk/src/user_admin/account.rs` | 2, 3 |
| `pub async fn trigger_d4_precheck(ctx, event, lm_user)` | `crates/karat-auth/src/hooks.rs` | 3, 8 |
| `pub async fn hooks_d4_precheck(ctx)` (dua: `get_apps`/`get_default_path` dan `get_home_page`) | `crates/karat-auth/src/apps.rs`, `crates/karat-auth/src/home.rs` | 3 |
| `pub async fn session_creation_d4_precheck(ctx, user)`, `pub async fn login_as_d4_precheck(ctx, user)` | `crates/karat-auth/src/login.rs` | 3 |
| `pub fn onload_commits(ctx: &Ctx, doc: &Document) -> bool` | `crates/karat-doc/src/error_log.rs` | 3 |
| `pub async fn get_docinfo_d4_precheck(ctx, doc: &Document) -> FrappeResult<()>` | `crates/karat-desk/src/form/docinfo.rs` | 3 |
| `pub fn add_comment_type_denied(comment_type: &str) -> String` ("Not permitted to add a comment of type {t}"), `async fn add_comment_author(..)` (privat) | `crates/karat-doc/src/ops.rs` | 4 |
| method `frappe.core.doctype.user.user.sign_up` (`allow_guest`, tiga argumen wajib `str`) | `crates/karat-desk/src/user_admin/account.rs` | 5 |
| `async fn add_viewed(ctx, doc, meta)` (kini `async`, mode baca-saja -> `karat_doc::error_log::deferred_insert`) | `crates/karat-desk/src/form/load.rs` | 6 |
| `AuthEvents::precheck_authentication_log(&self, ctx) -> BoxFuture<FrappeResult<()>>` (method bawaan, Ok) | `crates/karat-http/src/bridge.rs` | 8 |
| `pub async fn precheck_authentication_log(ctx)` (+ impl untuk `ActivityLogEvents`) | `crates/karat-doc/src/activity_log.rs` | 8 |
| `pub async fn login_feed_d4_precheck(ctx, user)` | `crates/karat-auth/src/feed.rs` | 8 |

## Registri

Baris `docs/stubs.md` (hunk lajur, `--patch`): S-AUTH-13 (`ce6bc47`, kalimat review-g4 4.5 dan prapemeriksaan G4B-1),
S-AUTH-14 (`3416072`, fungsi syarat murni dan prapemeriksaan sebelum commit `Session.start`/`delete_session`), S-HTTP-21
(`f712fef`, catatan DEV-58), S-HTTP-02 (`c559942`, `sign_up` cabang `disable_signup` nyata; signup aktif D-4 berjangkar M6
`SPEC.md:412`), S-DOC-10 (`2cd08e1`, `view_log.deferred_insert()` nyata, prapemeriksaan Error Log), S-DOC-08 (`3bf847b`,
prapemeriksaan G4B-1/G4B-2/K-M5-75). Tidak ada baris baru atau baris yang dihapus; jumlah baris registri tetap.
`KARAT_STUB_GATE=M5` dan `M4` `cargo test -p karat-cli --test stub_registry`: 15/15 sesudah setiap commit registri
(termasuk `registri_dan_kode_sinkron_dua_arah`; komentar `// STUB S-DOC-10` yang tersisa di `load.rs` tetap untuk
`link_titles` dan `_seen`).

Baris `docs/deviations.md`: DEV-45 (`c1b28b1`, catatan G4B-3 menggantikan catatan rencana) dan DEV-58 (`f712fef`, dari
"rencana G4-fix-u" ke terisi: lokasi `ops.rs:add_comment_author`, teks pesan, uji, skenario). `docs/m5/users.md`:
bagian 2.2 (catatan `add_comment` DEV-58) dan 5.2 (baris `sign_up` dipisah, jangkar M6 `SPEC.md:412`).

## Upstream map

`docs/upstream-map.md` milik S26 (K-M5-79); entri berikut untuk digabung S26a/S26b:

| Upstream | Karat |
| --- | --- |
| `frappe/desk/form/utils.py:get_next` (`sort_field` dari klien) | `crates/karat-desk/src/timeline/form_utils.rs:readable_sort_field`, `hidden_identifier_match` (DEV-45) |
| `frappe/core/doctype/user/user.py:reset_password` 1415-1442 | `crates/karat-desk/src/user_admin/account.rs:reset_password_d4_precheck` (prapemeriksaan tanpa enumerasi) |
| `frappe/core/doctype/user/user.py:update_password` 1130-1181 | `account.rs:update_password_d4_precheck` |
| `frappe/core/doctype/user/user.py:sign_up` 1321-1366 (cabang `is_signup_disabled`) | `account.rs:sign_up` |
| `frappe/model/document.py:Document.add_comment` 2066-2087 | `crates/karat-doc/src/ops.rs:add_comment_method`, `add_comment_author` (DEV-58) |
| `frappe/model/document.py:Document.add_viewed` 2106-2132 (`view_log.deferred_insert()`), `Document.deferred_insert` 2310-2325 | `crates/karat-desk/src/form/load.rs:add_viewed`, `karat_doc::error_log::deferred_insert` |
| `frappe/core/doctype/error_log/error_log.py:ErrorLog.onload` (`seen` + commit) | `crates/karat-doc/src/error_log.rs:onload_commits`, `crates/karat-desk/src/form/docinfo.rs:get_docinfo_d4_precheck` |
| `frappe/auth.py:LoginManager.run_trigger` (prapemeriksaan) | `crates/karat-auth/src/hooks.rs:trigger_d4_precheck` |
| `frappe/core/doctype/activity_log/feed.py:login_feed` (pagar sebelum commit `Session.start`) | `crates/karat-auth/src/feed.rs:login_feed_d4_precheck`, `crates/karat-doc/src/activity_log.rs:precheck_authentication_log` |
| `frappe/auth.py:LoginManager.post_login`/`login_as`, `frappe/apps.py:get_apps`/`get_default_path`, `frappe/website/utils.py:get_home_page` (prapemeriksaan) | `crates/karat-auth/src/login.rs:session_creation_d4_precheck`, `login_as_d4_precheck`, `apps.rs:hooks_d4_precheck`, `home.rs:hooks_d4_precheck` |

## Skenario untuk gladi ulang G4

Diukur di OE `g4-fix-u` (DB `karat_m5g41_oe`) dan Karat 19541 (biner debug HEAD kode `3bf847b`), 20 Des 2026.

| Skenario | Milestone | Hasil | Waktu (self-check / vs Karat) |
| --- | --- | --- | --- |
| `read/timeline/get_next` (+6 langkah, 30, baca saja, shared) | M5 | self-check oracle hidup 30/30 (kunci bersama); OE vs Karat 24 PASS + 6 DEV-45 | – / 1,6 dtk |
| `write/timeline/add_comment_dev58` (baru, 8 langkah, reset) | M5 | self-check 8/8; vs Karat 2 PASS + 6 DEV-58 | 4,3 / 2,9 dtk |
| `auth/sign_up_disabled` (baru, 3 langkah, Guest, tanpa tulisan) | M5 | self-check 3/3; vs Karat 3/3 | 0,8 / 0,9 dtk |
| `write/naming/dnr_property_setter` (baru, 3 langkah, reset) | M6 | self-check 4/4; vs Karat "gagal di luar milestone gerbang" (insert Document Naming Rule D-4 S-DOC-12) | 4,1 / 2,9 dtk |
| `write/user/reset_password_guard_s_doc_08` (baru, 5 langkah, reset) | M6 | self-check 6/6; vs Karat "gagal di luar milestone gerbang" (insert Notification D-4 S-DOC-12) | 3,8 / ±2,8 dtk |
| `write/user/update_password_guard_s_doc_08` (baru, 2 langkah, reset) | M6 | self-check 3/3; vs Karat "gagal di luar milestone gerbang" (sama) | 5,5 / ±2,8 dtk |

Perkiraan tambahan `scripts/ci.sh full`: difftest ±35 dtk (self-check ±19 dtk + oracle vs Karat ±13 dtk + reset di
jendela; empat skenario reset baru, dua reset per skenario ±0,6 dtk per sisi di OE, bisa lebih lama di oracle hidup);
tahap `rust` ±30-60 dtk wall (empat biner uji DB baru `karat-desk`: `g4fixu_account_db` 2,2 dtk uji,
`g4fixu_add_comment_db`, `g4fixu_view_log_db`, `g4fixu_login_activity_log_db` masing-masing < 1 dtk uji; sisanya link
debug, tidak diukur terpisah). Prosedur gerbang: tidak ada langkah khusus; skenario reset dipulihkan runner. Catatan
lingkungan untuk ulang terarah di OE: worker Karat wajib hidup (reset menunggu antrean job Karat idle; tanpa worker
"antrean job oracle belum idle ... (10 job)" 60 dtk), dan skenario realtime butuh `oracle-sandbox.sh socketio`.

Regresi OE vs Karat 20 Des (`--milestone M5`, `--karat-log`), 180 skenario `write/user/`, `write/auth/`, `auth/`,
`write/timeline/`, `read/timeline/`, `write/naming/`, `write/role/`, `read/user/`, `desk/`, `read/getdoc*`: 157 lulus,
3 M6 di luar gerbang (`dnr_property_setter`, `reset_password_outgoing`, `change_password_outgoing`), 20 gagal dalam
413 dtk. Ke-20 diulang sesudah kedua DB dipulihkan ke pristine (`karat-difftest reset-db`, OE `serve` ulang dengan
`socketio`, Karat dan worker di-restart): 17 lulus; 3 (`desk/boot_fixture_v4_misc`, `desk/boot_user_limited`,
`desk/boot_user_perm`) hanya beda `boot.socketio_port` (OE 19991 dari `SANDBOX_SOCKETIO_PORT`, Karat 9000 dari
`common_site_config.json` tahap), konfigurasi lingkungan, bukan kode. Penyebab 17 lainnya di run pertama: 14 skenario
realtime (socket.io OE belum dinyalakan) dan residu skenario `shared` di kedua DB (`desk/savedocs`,
`desk/limited/submit_cancel`, `write/timeline/notification_read`). Log D-4 Karat (H5): 3 baris, semuanya skenario M6.

## Permintaan ke tahap lain

1. **ORCH (owners)**: sahkan hunk `crates/karat-http/src/bridge.rs` di `3bf847b` (satu method trait bawaan
   `AuthEvents::precheck_authentication_log`, bawaan Ok, untuk K-M5-75). Tidak ada baris lajur untuk `karat-http`; commit
   memakai baris `G4 *` (G4-fix* ikut memakainya selama baris itu ada). Tidak ada lajur lain yang memegang berkas itu di
   gelombang 5.
2. **ORCH (M6 atau lajur baru)**: controller Document Naming Rule (`core/doctype/document_naming_rule/
   document_naming_rule.py`: `validate_fields_in_conditions`, `validate_duplicate`, `on_update`/`on_trash`
   `clear_doctype_map` = invalidasi L1 `crates/karat-doc/src/naming/rule.rs`) masih `Unported`, jadi
   `write/naming/dnr_property_setter` (K-M5-63 d) ber-`milestone: M6` dan sisi Karat K-M5-45 b hanya uji DB
   `g3fixu_autoname_db`. Bila ORCH ingin skenario itu menggerbangi M5, port controller itu perlu lajur dengan path
   `naming/*` (di luar path G4-fix-u); selain itu skenario tetap M6 sesuai "Dihapus di" S-DOC-12.
3. **S26a (ADR 0003, K-M5-70)**: penerapan aturan diperluas yang bisa dirujuk teks ADR: `karat_doc::guard::precheck_save`
   dan `karat_doc::dispatch::precheck_db_set` (pagar tanpa dokumen), prapemeriksaan `reset_password`/`update_password`
   (`account.rs`), `karat_auth::hooks::trigger_d4_precheck` + `feed::login_feed_d4_precheck` +
   `login::session_creation_d4_precheck`/`login_as_d4_precheck` (sebelum commit `Session.start` dan `delete_session`),
   `docinfo::get_docinfo_d4_precheck` (sebelum commit `seen` Error Log). Tabel sapuan ada di bagian "Sapuan D-4 sesudah
   commit tengah". K-M5-75 dikerjakan (butir 8), jadi **tidak ada** baris `docs/m5/gaps.md` M6 untuk G4B-2 (b).
4. **S26 (`docs/upstream-map.md`, `CHANGELOG.md`)**: gabungkan entri bagian "Upstream map"; ringkasan FR untuk CHANGELOG
   M5: `get_next` ejaan identifier (DEV-45, FR-DESK-7), `reset_password`/`update_password`/login tanpa commit tengah
   sebelum D-4 pagar S-DOC-08 (FR-AUTH-1, FR-AUTH-6, FR-AUTH-7, FR-DESK-9), `add_comment` DEV-58 (FR-DESK-7), `sign_up`
   `disable_signup` (FR-DESK-9), View Log `deferred_insert` mode baca-saja (FR-DESK-7).
5. **ORCH (catatan)**: ID FR di judul `ce6bc47` (FR-AUTH-5) kurang tepat; jalurnya `reset_password` FR-AUTH-7/FR-DESK-9.
   Commit tidak diubah (dilarang `--amend`).

## Lingkungan

- Port/DB: Karat 19541 (salinan biner debug di scratch sesi; terakhir `karat.new3` = kode HEAD `3bf847b`,
  `KARAT_DB_MAX_CONNECTIONS=4`) + `karat worker`; port kedua 19546 hanya sebagai `KARAT_CI_SMOKE_PORT`. DB `karat_m5g41`,
  `karat_m5g41_pristine`, OE `karat_m5g41_oe` (tahap OE `g4-fix-u`, 19791/19891/19991). Redis Karat 127.0.0.1:6320
  awalan `karat_m5g41|` saja (`flush_karat_redis`), tanpa FLUSHALL. Oracle hidup hanya dipakai self-check baca saja
  `read/timeline/get_next` (butir 1, kunci bersama, penjaga counter runner); tanpa tulisan.
- Build: `scripts/heavy.sh cargo build -p karat-cli -p karat-difftest` 1 mnt 8 dtk (tanpa exit 137).
- OE 20 Des 03.48-04.17 WIB: `serve` pertama 42,8 dtk (impor snapshot), `worker`; `ensure_pristine_db
  karat_m5g41_pristine` 28,9 dtk (panggilan pertama tanpa `cargo` di PATH tidak bisa memeriksa manifest, diulang dengan
  `KARAT_DIFFTEST_BIN`: cocok `fixtures/pristine-v5.sums`). Untuk ulang regresi: kedua DB `reset-db` ke pristine
  (4 dan 2 DML, `--verify-only` sama), `down` lalu `serve` ulang (Redis OE baru) + `worker` + `socketio`. Heartbeat
  setiap <= 150 dtk selama batch. Slot `oe` dipegang lalu dilepas `down`/`down --drop`. Docker hanya lewat
  `oracle-sandbox.sh` (`--rm`), tanpa galat izin.
- `scripts/heavy.sh make check` di worktree `target/wt-g4-fix-u` (`a79eed4`; kode sama dengan `a72d6de`, yang hanya
  menambah skenario), direktori target `/mnt/01DBBA1D2B3C1F60/karat-g4fixu-target` dengan `target/tmp` di-symlink ke
  direktori POSIX (pola G3-fix-u), symlink `var`, `reference`, `e2e/node_modules`: fmt, clippy `-D warnings`, uji
  LULUS 2.038 lulus, 0 gagal, 4 diabaikan (111 biner), 687 dtk dari target kosong.
- `scripts/heavy.sh scripts/ci.sh rust` (`KARAT_CI_DB=karat_m5g41`, `KARAT_CI_SITES_DIR=var/sites-karat_m5g41`,
  `KARAT_CI_SMOKE_PORT=19546`) di worktree yang sama untuk `a72d6de`: **run `20261219T212735Z` LULUS 849 dtk** (ditambah
  ±10 mnt menunggu kunci heavy tahap lain): 2.038 uji lulus, 0 gagal, 4 diabaikan (111 biner), gerbang registri stub M4,
  `--check` skenario, `gen --check`, `check-m4-docs` final LULUS, acceptance 3 `ok` (I0 10,0 dtk, 12 slot grid, enqueue
  16 = SJL 16, percobaan 1). Tanpa `CI_ALLOW_DIRTY`. Baris `history.tsv` tertulis di direktori target worktree (lihat
  pembersihan), bukan di `target/ci/history.tsv` repo utama. `KARAT_STUB_GATE=M5 cargo test -p karat-cli --test
  stub_registry` untuk `a72d6de`: 15/15. Tidak ada dependency baru (`cargo deny` tidak dijalankan terpisah).
- Pembersihan 20 Des ±04.45 WIB: Karat 19541 dan worker dihentikan (pid sendiri); OE `down --drop` (DB `karat_m5g41_oe`
  dan user-nya); `DROP DATABASE` `karat_m5g41`, `karat_m5g41_pristine` + `DROP USER` `karat_m5g41`@`'%'`/`'10.0.2.1'`
  (dicek kosong); berkas kunci `target/locks/pristine-karat_m5g41_pristine.lock`; `var/sites-karat_m5g41`;
  `flush_karat_redis karat_m5g41` (14 kunci, sisa 0); worktree `target/wt-g4-fix-u` (symlink di-unlink dulu) dan
  `git worktree prune`; direktori `target/g4fixu-tmp`; salinan biner di scratch. Tidak ada slot res-lock, container OE,
  atau proses tahap tersisa; tidak ada dokumen `e2e-`/`research-m5-` di oracle hidup (tahap ini hanya membaca oracle
  hidup). **Belum terhapus** (perintah `rm -rf` ditolak pemeriksa izin sesi): direktori target
  `/mnt/01DBBA1D2B3C1F60/karat-g4fixu-target` (13 GB, disk `/mnt`, memuat log `ci/20261219T212735Z/rust.log`); di luar
  repo, aman dihapus user/ORCH.
- Disk `/` sisa 11 GB sepanjang kerja.

## Gelombang 5b (K-M5-84)

Gelombang 5b memperbaiki hasil verifikasi adversarial K-M5-83 yang dirutekan ke lajur ini ([review-g4.md](review-g4.md)
bagian 6.3-6.5; [decisions.md](decisions.md) K-M5-84, K-M5-89), sebelum gladi ulang ke-2 (K-M5-82 a). Port 19541 (proses
kedua 19546; OE 19791/19891/19991), DB `karat_m5g41` (DB OE `karat_m5g41_oe`, tahap OE `g4-fix-u`). Path pemilik: baris
`G4-fix-u` di `docs/m5/owners.tsv` (ORCH `c3bc11f`, termasuk hunk baru `lifecycle.rs`, `share.rs`, `docshare.rs`, dan
ADR 0003 bagian "Perluasan K-M5-70").

Butir (urut keamanan, lalu korektness; ketiganya major [K], satu cacat bersama):

1. VP-1: endpoint `update_password` (`old_password` dan `key`): pagar S-DOC-08 atas DocShare (`share_with_self`) dan
   Notification Settings (`toggle_notifications`) di simpan User `reset_user_data` jatuh sesudah commit
   `clear_sessions`; di jalur `key` kunci reset juga tertinggal dan bisa dipakai ulang.
2. VP-2: simpan User umum: `enabled=0` (`check_enable_disable` -> `logout_user`) dan `new_password` bersama field
   ber-track (`set_new_password` -> `_update_password`): pagar Version, DocShare, dan Notification Settings jatuh
   sesudah commit.
3. VP-SK-1: simpan User yang mengganti `user_type` (`on_update` -> `clear_sessions(force)`): baris User dan Has Role
   ter-commit sebelum D-4 Version.

### Sapuan jalur simpan User umum (K-M5-84)

Melengkapi tabel bagian "Sapuan D-4 sesudah commit tengah" untuk simpan User lewat pintu apa pun (`frappe.client.set_value`/
`save`, REST v1/v2 PUT, `savedocs`, endpoint `update_password`), 20 Des 2026. Titik commit (urutan jalur upstream
`frappe/core/doctype/user/user.py`): T1 `validate` -> `check_enable_disable` -> `logout_user` (`enabled=0`, bukan
`STANDARD_USERS`, ada sesi; tanpa sesi tidak ada commit); T2 `on_update` -> `set_new_password` -> `_update_password`
(`logout_all_sessions`) -> `clear_sessions`; T3 `on_update` dengan `user_type` berubah -> `clear_sessions(force)`; T4
endpoint `update_password`: `_update_password` lalu simpan `reset_user_data`. Yang sudah ter-commit di T1 hanya penghapusan
sesi dan Activity Log `logout_feed` (baris User belum ditulis); di T2/T3 baris User dan child-nya juga.

| Titik | Tulisan atau D-4 yang bisa menyusul | Status |
| --- | --- | --- |
| T1, T4 (T2/T3: `check_enable_disable` mendahului commit, rollback utuh) | pagar S-DOC-08 Notification Settings (`toggle_notifications` sesudah `logout_user`, `Save`) | diperbaiki `side_writes::precheck` (`33da4f8`) |
| T1, T4 (T2/T3: `share_with_self` baris pertama `on_update`, mendahului commit) | pagar DocShare (`share_with_self`, `Save`) dan Comment "Shared" (`DocShare.after_insert`, insert internal) bila self-share belum ada | diperbaiki (`33da4f8`) |
| T1-T3 (handler `doc_events` `on_update` jalan sesudah `User.on_update`) | pagar File dan Error Log `attach_files_to_document` (Attach/Attach Image berubah ke URL file) | diperbaiki (`33da4f8`) |
| T1 | pagar File `_extract_images_from_text_editor` (`run_validate`, Text Editor `email_signature` dengan `<img src="data:...">`) | diperbaiki butir 4 (`SideWrites::extract_images`); uji titik `DisableSignatureImage` gagal dengan kode sebelum butir 4 (sesi 2 -> 0, Activity Log 0 -> 2) |
| T1-T4 | pagar Version (`save_version`, User `track_changes`; juga Version Notification Settings/DocShare yang tersimpan ulang) | diperbaiki (`33da4f8`) |
| T1-T3 lewat `savedocs` | `send_updated_docs` -> `get_docinfo`: D-4 S-DESK-09 (Comment markdown di luar subset) dan S-DOC-10 (hook `additional_timeline_content`) | diperbaiki butir 4: `savedocs` memanggil `docinfo::get_docinfo_d4_precheck` sebelum simpan User yang sudah ada (owners `2775106`); uji `g4fixu_savedocs_user_docinfo_d4_sebelum_commit` gagal dengan kode lama (sesi 2 -> 0, Activity Log 0 -> 2) |
| T1-T3 lewat `set_value`/`save`/REST | `response_dict`/`as_dict`/`__json__` | aman: tanpa D-4 (TypeError `__json__` REST v1 sama dengan upstream, sesudah commit yang sama) |
| T1 | `run_validate` umum: S-DOC-20 (Float >= 2^63 di Int `simultaneous_sessions`/`login_after`/`login_before`) | sama dengan upstream: `_validate_length` upstream juga gagal (`CharacterLengthExceededError`, `cint` > batas kolom) sesudah commit T1 yang sama; keadaan ter-commit identik, beda hanya kelas galat yang sudah tercatat di baris S-DOC-20 |
| T1 | `run_validate` umum: S-DOC-22 (`creation` klien ber-offset pecahan detik di `validate_set_only_once`) | sama dengan upstream: datetime ber-zona tidak pernah sama dengan `creation` naive, jadi upstream gagal `CannotChangeConstantError` sesudah commit T1 yang sama |
| T1 | S-DOC-13 (Phone), S-DOC-14 (Code Python), S-DOC-16 (child virtual) | tidak berlaku: User dan child-nya tanpa fieldtype Phone dan Code Python (`tabDocField`); baris `active_sessions` klien diabaikan atau ditolak saat konstruksi dokumen, sebelum simpan |
| T1-T4 | pagar simpan User sendiri (Notification/Webhook/Server Script/Automation Flow/Assignment Rule/Milestone Tracker atas User, `doc_events`/`after_hooks`), User Type non-standar, S-AUTH-13 email Security Alert, S-HTTP-21 | aman: `guard::check_save(User)` di awal `lifecycle::save`, `user_type_d4_precheck`, `security_alert_d4` di `validate`, dan `shadow::reach("_save")` semuanya sebelum T1 |
| T1-T4 | Document Follow `_follow_document` atas insert sampingan | tidak berlaku: DocShare, Version, Error Log masuk `log_types`, Comment dan File dikecualikan (`frappe/desk/form/document_follow.py:_follow_document`) |
| T1-T4 | Permission Log (`make_perm_log`, `db_insert`), `set_default`/`defaults` (SQL langsung), `create_contact`/`update_gravatar` (antre) | aman: tanpa pagar S-DOC-08 |
| insert User | T1 hanya bila ada sesi untuk nama baru (sisa sesi user terhapus); `welcome_mail_d4` S-AUTH-13 | aman: user baru tanpa sesi tidak meng-commit di `logout_user` |
| rename User (`after_rename` -> `clear_sessions` lama dan baru, `user.py` 815-816) | – | tidak berlaku di M5: Karat belum mendaftarkan method rename (`frappe.model.rename_doc.*`, rename M7) dan event `before_rename`/`after_rename` User tidak diklaim controller (D-4 lewat dispatcher, `crates/karat-doc/src/user/mod.rs`) |
| jalur DDL `savedocs` (DocType, kustomisasi) | `get_docinfo` S-DESK-09/S-DOC-10 sesudah commit implisit DDL | di luar K-M5-84 (bukan simpan User); dicatat sebagai permintaan ke ORCH di bagian Lingkungan gelombang 5b |

### Progres (gelombang 5b)

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka bagian gelombang 5b | selesai | `f6d235a` |
| 1-3. VP-1, VP-2, VP-SK-1: prapemeriksaan tulisan sampingan simpan User (K-M5-84) | selesai (kode dan uji DB; sapuan, dokumen, dan bukti OE di butir berikut). `karat_doc::user::side_writes::precheck` (berkas baru `crates/karat-doc/src/user/side_writes.rs`) menjalankan `guard::precheck_save` (status controller dan semua sumber `GUARD_SQL`) untuk tulisan sampingan simpan User dalam urutan jalur nyata: Notification Settings (`Save`, bila dokumen ada dan `enabled` berbeda dari `cint(User.enabled)`, `toggle_notifications`), DocShare (`Save`, user bukan `STANDARD_USERS`, `share_with_self`) ditambah Comment (`InternalInsert`, "Shared" dari `DocShare.after_insert`) bila self-share belum ada, File (`Save`) dan Error Log (`InternalInsert`, bukan mode baca-saja) bila field Attach/Attach Image berubah ke URL file (`attach_files_to_document`, temuan sapuan), lalu Version (`InternalInsert`) bila simpan update dan User `track_changes`, atau Notification Settings/DocShare yang ber-`track_changes` ikut tersimpan ulang. Dipanggil (a) `user/validate.rs:validate` sesudah `security_alert_d4` dan sebelum `check_enable_disable`, bila `commit_point_possible` (`enabled` 0 bukan standar, `new_password` dengan `logout_all_sessions`, atau `user_type` berubah sesudah `set_system_user`; sesi tidak diperiksa, prasyarat lebih kasar); simpan tanpa titik commit tidak berubah urutan galatnya; (b) `account.rs:update_password_d4_precheck` sesudah pagar simpan User dan sebelum `_update_password` (`enabled` tersimpan, tanpa File; menggantikan prapemeriksaan Version terpisah). Uji baru `karat-desk --test g4fixu_user_save_side_writes_db`: `g4fixu_simpan_user_tulisan_sampingan_sebelum_commit` (6 titik: `set_value` `enabled=0`, `{new_password, bio}`, `roles` Website User -> System User, `{enabled: 0, user_image}`, endpoint `old_password`, endpoint `key` dua kali = pemakaian ulang kunci; 5 konfigurasi: Notification atas DocShare, Notification Settings, Version, Webhook atas DocShare, Server Script atas Version; ditambah Notification atas File untuk `user_image`; 2 sesi, `logout_all_sessions` 1, jembatan `AuthEvents` dan `LoginManager` terpasang) -> 501 S-DOC-08 dan `__Auth`, `tabSessions`, Activity Log, baris User (`modified`, `user_type`, `bio`, `enabled`, `reset_password_key`, `user_image`), `tabHas Role`, Notification Settings, Version, DocShare, Comment, File tetap; `g4fixu_simpan_user_tanpa_konfigurasi_tetap_berhasil` (kontrol 6 titik berhasil dan commit tengahnya tetap terjadi). GAGAL dengan kode lama (59 pelanggaran: keempat titik, termasuk VP-SK-1 `tabHas Role` 0 -> 1 dan baris User, jalur `key` kedua percobaan) dan LULUS (23 dtk). Regresi `g4fixu_account_db`, `g3fixu_account_db`, `g4fixu_login_activity_log_db`, `karat-doc --lib user` (30) lulus | `33da4f8` |
| 4. Sapuan jalur simpan User umum (K-M5-84; tabel di atas) | selesai. Dua sisa ditemukan dan diperbaiki: (a) `savedocs` -> `send_updated_docs` -> `get_docinfo` sesudah simpan: `crates/karat-desk/src/form/save.rs` memanggil `docinfo::get_docinfo_d4_precheck` sebelum simpan User yang sudah ada (`commits_mid_save`; DocType lain tidak berubah urutan galatnya). Berkas tanpa pemilik lajur: baris owners hunk ditambah lewat `-s ORCH` (`2775106`, kasus 9 commit-own-test 869 lulus). (b) File dari Text Editor ber-gambar data URL (`_extract_images_from_text_editor` di `run_validate`, sesudah T1): `SideWrites::extract_images` dan `side_writes::text_editor_data_url` (regex `extract_images_from_html`, lebih kasar: data URL kosong/rusak ikut). Uji: `g4fixu_savedocs_user_docinfo_d4_sebelum_commit` (Comment tabel markdown -> 501 S-DESK-09 tanpa perubahan; kontrol komentar teks polos -> simpan berhasil, sesi terhapus) dan titik `DisableSignatureImage` x Notification atas File; keduanya GAGAL dengan kode sebelum butir ini (sesi 2 -> 0, Activity Log 0 -> 2) dan LULUS sesudahnya (berkas uji 3 lulus, 26 dtk). Unit `data_url_seperti_extract_images_from_html`. Regresi `g4fixu_account_db` (4), `g3fixu_account_db` (2), `g4fixu_login_activity_log_db` (1), `karat-doc --lib user` (31), clippy `-D warnings` karat-doc/karat-desk lulus | `e7920ef` |
| 5. Teks yang dikoreksi: ADR 0003 bagian "Perluasan K-M5-70" (daftar "yaitu" ditambah tulisan sampingan simpan User: Notification Settings, DocShare, Comment "Shared", Version, File beserta Error Log; butir penegakan baru "Jalur simpan User" dengan titik commit T1-T4, `side_writes::precheck`, `savedocs`) dan baris S-DOC-08 `docs/stubs.md` (klaim "Sejak G4-fix-u" `update_password` dikoreksi, kalimat gelombang 5b baru). `KARAT_STUB_GATE=M5` dan `M4` `stub_registry` 15 lulus | selesai | `76b2953` |
| 6. Bukti sisi oracle (OE) dan regresi OE vs Karat | selesai: skenario baru `write/user/save_side_writes_guard_s_doc_08` (rincian di bawah) | `3bdbc02` |
| 7. `scripts/heavy.sh make check` di worktree `target/wt-g4-fix-u5b` (`3bdbc02`) | LULUS: fmt, clippy `-D warnings`, 2.061 uji lulus, 0 gagal, 4 diabaikan (116 biner), 12.03-12.16 WIB (13 mnt 12 dtk dari direktori target kosong, termasuk antre kunci heavy) | `bf0ea83` |
| 8. `scripts/heavy.sh scripts/ci.sh rust` (`KARAT_CI_DB=karat_m5g41`, `KARAT_CI_SITES_DIR=var/sites-karat_m5g41`, `KARAT_CI_SMOKE_PORT=19546`) di worktree yang sama untuk `3bdbc02`; lingkungan dan pembersihan | **run `20261220T051739Z` LULUS 797 dtk**: 2.061 uji lulus, 0 gagal, 4 diabaikan (116 biner; `g4fixu_user_save_side_writes_db` 3 lulus 25,1 dtk), gerbang registri stub M4, `gen --check`, `check-m4-docs` final LULUS, acceptance 3 `ok` (I0 9,2 dtk, 13 slot grid, enqueue 16 = SJL 16, percobaan 1). Tanpa `CI_ALLOW_DIRTY`. Pembersihan di bagian Lingkungan | (commit ini) |

### Antarmuka nyata (gelombang 5b)

- `karat_doc::user::side_writes` (modul baru, `pub mod` di `crates/karat-doc/src/user/mod.rs`):
  - `pub struct SideWrites<'a> { pub user: &'a str, pub enabled: i64, pub update: bool, pub attach_files: bool,
    pub extract_images: bool }` (`Debug, Clone, Copy, PartialEq, Eq`);
  - `pub async fn precheck(ctx: &mut Ctx, w: SideWrites<'_>) -> FrappeResult<()>`: tanpa efek samping, hanya
    `guard::precheck_save` untuk Notification Settings (`Save`, bila dokumennya ada dan `enabled` berbeda), DocShare
    (`Save`) dan Comment (`InternalInsert`, bila self-share belum ada), File (`Save`, bila `attach_files` atau
    `extract_images`), Error Log (`InternalInsert`, bila `attach_files` dan bukan mode baca-saja), Version
    (`InternalInsert`, bila ada tulisan ber-`track_changes`);
  - `pub fn attach_url(&Value) -> bool` (`attach_files_to_document` 353-358) dan `pub fn text_editor_data_url(&Value)
    -> bool` (regex `extract_images_from_html`, lebih kasar).
- Pemanggil: `crates/karat-doc/src/user/validate.rs:validate` (sebelum `check_enable_disable`, bila
  `commit_point_possible`) dan `crates/karat-desk/src/user_admin/account.rs:update_password_d4_precheck`.
- `crates/karat-desk/src/form/save.rs:savedocs`: `commits_mid_save(&DocState)` (privat; User yang sudah ada) ->
  `docinfo::get_docinfo_d4_precheck` sebelum `lifecycle::save`/`submit`.
- Tidak ada perubahan signature publik lain; tidak ada dependency baru (`regex` sudah dependency `karat-doc`).

### Registri (gelombang 5b)

- Baris S-DOC-08 `docs/stubs.md` (hunk lajur ini) sudah diterapkan di `76b2953`: klaim "Sejak G4-fix-u" `update_password`
  dikoreksi dan kalimat gelombang 5b ditambah. Tidak ada ID stub atau DEV baru; komentar `// STUB` tidak berubah (pagar
  S-DOC-08 tetap di `guard.rs`). `KARAT_STUB_GATE=M5` dan `M4` `stub_registry`: 15/15.
- ADR 0003 bagian "Perluasan K-M5-70" (hunk lajur ini) diterapkan di `76b2953`.

### Upstream map (gelombang 5b; untuk digabung S26 ke `docs/upstream-map.md`)

| Upstream | Karat |
| --- | --- |
| `frappe/core/doctype/user/user.py:User.validate` (`check_enable_disable` 395-405), `User.on_update` (`share_with_self` 484-490, `send_password_notification`/`set_new_password` 407-412, `clear_sessions` 379-380), `frappe/desk/doctype/notification_settings/notification_settings.py:toggle_notifications` 132-141, `frappe/model/document.py:save_version`, `frappe/core/doctype/file/utils.py:attach_files_to_document` 339-405 dan `extract_images_from_html` 255-312 (prapemeriksaan tulisan sampingan) | `crates/karat-doc/src/user/side_writes.rs:precheck`, `crates/karat-doc/src/user/validate.rs:commit_point_possible`/`attach_files_changed`/`text_editor_data_url` |
| `frappe/desk/form/save.py:savedocs` -> `send_updated_docs` -> `frappe/desk/form/load.py:get_docinfo` (D-4 sebelum simpan User) | `crates/karat-desk/src/form/save.rs:commits_mid_save`, `crates/karat-desk/src/form/docinfo.rs:get_docinfo_d4_precheck` |

### Skenario untuk gladi ulang G4 ke-2 (gelombang 5b)

Diukur di OE `g4-fix-u` (DB `karat_m5g41_oe`) dan Karat 19541 (biner debug HEAD kode `76b2953`), 20 Des 2026 ±12.00 WIB.

| Skenario | Milestone | Hasil | Waktu (self-check / vs Karat) |
| --- | --- | --- | --- |
| `write/user/save_side_writes_guard_s_doc_08` (baru, 20 langkah + dbdiff, reset) | M6 | self-check OE 21/21 (Notification atas DocShare, Notification Settings, Version aktif; T1-T4 semuanya 200, pemakaian ulang kunci 410); vs Karat 17 PASS, langkah 2-4 insert Notification D-4 S-DOC-12, dbdiff hanya `tabNotification` (sisi oracle) dan pergeseran nomor `<TS>` Activity Log -> "gagal di luar milestone gerbang" | 13,7 / 6,8 dtk |

User uji baru `k84-sw@example.com` (tidak ada user fixture yang diubah; tidak ada perubahan pada `user_limited`). Nama
skenario terurut sebelum `write/user/savedocs_onload`, jadi bukan skenario terakhir sebelum uji paralel H9.

Regresi OE vs Karat (`--milestone M5`, `--karat-log`) `--only write/user/ --only savedocs --only write/auth/`: 34
skenario, 29 lulus, 0 gagal, 5 gagal di luar milestone gerbang (semuanya M6: `change_password_outgoing`,
`reset_password_outgoing`, `reset_password_guard_s_doc_08`, `update_password_guard_s_doc_08`, dan skenario baru), 85 dtk.
Log D-4 Karat (H5) 7 baris, semuanya di skenario M6 itu.

Butir periksa review-g4 bagian 4.4 B8 (diperluas K-M5-84, diisi agen gladi ulang G4 ke-2 dan S26b): bukti tersedia di uji
DB `karat-desk --test g4fixu_user_save_side_writes_db` (keempat titik commit, kedua jalur endpoint, Notification atas
DocShare/Notification Settings/Version/File, Webhook, Server Script, savedocs), tabel "Sapuan jalur simpan User umum",
dan skenario di atas.

Perkiraan tambahan `scripts/ci.sh full` dari gelombang 5b: tahap `rust` ±40 dtk wall (biner uji DB baru
`g4fixu_user_save_side_writes_db` 3 uji 26 dtk berurutan karena `SERIAL`, ditambah link debug satu biner uji `karat-desk`
±10-15 dtk); difftest ±25 dtk (self-check ±14 dtk dan oracle vs Karat ±7 dtk di OE, dua reset per sisi ±0,7 dtk; di
oracle hidup jendela gerbang reset bisa lebih lama). Total ±65 dtk; tahap `rust` dan difftest sebagian berjalan paralel.

### Permintaan ke tahap lain (gelombang 5b)

- ORCH (rute): `savedocs` jalur DDL (DocType, kustomisasi yang meng-commit implisit lewat DDL) menjalankan
  `send_updated_docs` -> `get_docinfo` (D-4 S-DESK-09/S-DOC-10) sesudah commit DDL. Di luar K-M5-84 (bukan simpan User),
  jadi `commits_mid_save` sengaja hanya User. Bila diputuskan masuk aturan ADR 0003, perluasan satu baris di
  `crates/karat-desk/src/form/save.rs:commits_mid_save` (DocType yang `on_update`-nya DDL) dengan uji yang sama polanya.

### Lingkungan (gelombang 5b)

- Port/DB: Karat 19541 (salinan biner debug di scratch sesi, kode `76b2953`, `KARAT_DB_MAX_CONNECTIONS=4`) + `karat
  worker`; 19546 hanya `KARAT_CI_SMOKE_PORT`. DB `karat_m5g41` (dari `scripts/karat-env.sh`), `karat_m5g41_pristine`
  (`ensure_pristine_db` 34 dtk, cocok `fixtures/pristine-v5.sums`), OE `karat_m5g41_oe` (tahap OE `g4-fix-u`,
  19791/19891/19991; `serve` 41 dtk impor snapshot, `worker`; slot `oe` 2 dipegang `serve` 11.57-12.02 WIB lalu dilepas
  `down --drop`). Redis Karat 127.0.0.1:6320 awalan `karat_m5g41|` saja, tanpa FLUSHALL. Oracle hidup tidak disentuh
  (tanpa baca maupun tulis).
- Uji DB lajur: `KARAT_TEST_SITES=$PWD/var/sites-karat_m5g41`; biner uji dibangun inkremental (`cargo test -p karat-desk
  --test ...` < 2 dtk kompilasi sesudah build awal). Build `karat-cli` + `karat-difftest` debug 32 dtk.
- `make check` dan `ci.sh rust` di worktree `target/wt-g4-fix-u5b` (`3bdbc02`; working tree bersama memuat WIP G4-fix-h di
  `scripts/ci.sh` dan lainnya) dengan direktori target `/mnt/01DBBA1D2B3C1F60/karat-g4fixu5b-target` (symlink `target`,
  `target/tmp` ke direktori POSIX `target/g4fixu5b-tmp`, symlink `var`, `reference`, `e2e/node_modules`); kunci heavy
  repo utama (`git-common-dir`). Tidak ada exit 137. Tidak ada commit selama run di worktree itu (commit `bf0ea83` di
  working tree utama, run memakai checkout `3bdbc02` terpisah). Tidak ada dependency baru (`cargo deny` tidak dijalankan
  terpisah).
- Pembersihan 20 Des ±12.33 WIB: Karat 19541 dan worker dihentikan (pid sendiri, sebelum `down`); OE `down --drop` (DB
  `karat_m5g41_oe` dan user-nya, direktori kerja `target/oe/g4-fix-u`); `DROP DATABASE` `karat_m5g41`,
  `karat_m5g41_pristine` + `DROP USER IF EXISTS` `karat_m5g41`@`'%'`/`'10.0.2.1'` (dicek kosong); berkas kunci
  `target/locks/pristine-karat_m5g41_pristine.lock`; `var/sites-karat_m5g41`; `flush_karat_redis karat_m5g41` (14
  kunci); worktree `target/wt-g4-fix-u5b` (symlink di-unlink dulu) dan `git worktree prune`; direktori kosong
  `target/g4fixu5b-tmp`; salinan biner di scratch. Tidak ada slot res-lock, container OE, atau proses tahap tersisa;
  tidak ada dokumen `e2e-`/`research-m5-` atau sesi di oracle hidup (tidak dipakai). **Belum terhapus** (perintah
  `rm -rf` ditolak pemeriksa izin sesi, tanpa jalan lain): direktori target `/mnt/01DBBA1D2B3C1F60/karat-g4fixu5b-target`
  (13 GB, disk `/mnt`, memuat log `ci/20261220T051739Z/rust.log` dan `ci/history.tsv` run di atas); di luar repo, aman
  dihapus user/ORCH.
- Disk `/` sisa 10 GB sepanjang kerja; `/mnt` sisa ±168 GB.
