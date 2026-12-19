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
| 4. G4B-4 DEV-58 `add_comment` (K-M5-71) | kode, uji DB, skenario, dan dokumen selesai; self-check OE dan OE vs Karat skenario menyusul (butir "Skenario untuk gladi ulang G4"). `ops.rs:add_comment_author` dipanggil `add_comment_method` (satu titik semua pintu `run_method_on`; grep 20 Des: tidak ada pintu lain) sesudah validasi tipe/key upstream dan sebelum insert: selain Administrator, `comment_type` != "Comment" -> `frappe.throw` PermissionError "Not permitted to add a comment of type {comment_type}"; `comment_email` = user sesi, `comment_by` = `get_fullname` user sesi. Uji `karat-desk --test g4fixu_add_comment_db`: `g4fixu_add_comment_semua_pintu_dev58` (router lengkap, token `user_limited`, empat pintu: v1 `run_doc_method` KT Series baca saja, v2 `run_doc_method`/REST v1/REST v2 KT Timeline; Assigned -> 403 tanpa baris; Comment palsu -> tersimpan atas nama `user_limited`/"User Terbatas"; Comment dan `_comments` dipulihkan) GAGAL dengan kode lama di keempat pintu (200, Comment Assigned atas nama `user_sysmgr`) dan LULUS; `g4fixu_add_comment_administrator_paritas` (nilai klien dipakai). Skenario baru `write/timeline/add_comment_dev58` (`user_limited`, `isolation: reset`, 6 langkah `deviation: DEV-58`, 1 langkah kontrol klien jujur tanpa deviation, `db_diff` off ber-deviation DEV-58), `--check` lulus. Baris DEV-58 diisi (lokasi, pesan, uji, skenario), catatan S-HTTP-21 dan `users.md` 2.2 | `f712fef` |
| 5. G4A-2 `sign_up` (K-M5-72) | kode, uji DB, skenario, dan dokumen selesai; self-check OE dan OE vs Karat menyusul. `account.rs:sign_up` terdaftar (`allow_guest`, tanpa batas metode HTTP, tiga argumen wajib `str`): `website_settings` `disable_signup` truthy -> `frappe.throw` ValidationError "Sign Up is disabled" judul "Not Allowed" (indikator merah); selain itu D-4 S-HTTP-02 `// STUB S-HTTP-02` (signup aktif). Uji `g4fixu_account_db` `g4fixu_sign_up_disable_signup`: fixture -> 417 tanpa User; Website Settings `disable_signup` 0 di transaksi uji -> 501, tanpa User (kode lama: method tidak terdaftar, uji panik di `reg.get`). Skenario baru `auth/sign_up_disabled` (Guest, 3 langkah: POST email baru, GET email user yang ada, argumen kurang), `--check` lulus. Baris S-HTTP-02 (lokasi, kalimat, jangkar M6 `SPEC.md:412` tanpa token milestone lain di kolom "Dihapus di"; `KARAT_STUB_GATE=M5`/`M4` `stub_registry` 15/15) dan `users.md` bagian 5.2 (baris `sign_up` dipisah, jangkar M6 `SPEC.md:412`) dikoreksi | `c559942` |
| 6. S-DOC-10 `view_log.deferred_insert()` mode baca-saja (K-M5-79) | selesai. `load.rs:add_viewed` (kini `async`) di mode baca-saja (`ctx.flags.read_only`, upstream `model/document.py:Document.add_viewed`) membangun DocState View Log (`viewed_by`, `reference_doctype`, `reference_name`) lalu `karat_doc::error_log::deferred_insert` (`Document.deferred_insert`: `set_new_name`, `owner`/`creation`, `get_valid_dict` tanpa kunci `doctype`, `RPUSH` ke `insert_queue_for_View Log`); cabang D-4 lama dihapus, cabang biasa (`commit_after_response`) tetap. Uji `karat-desk --test g4fixu_view_log_db` `g4fixu_getdoc_read_only_view_log_deferred_insert` (Event `track_views` di transaksi uji, `read_only` = true): `getdoc` Ok, tanpa baris View Log, request tidak ditandai commit, antrean +1 dengan record berisi `viewed_by` Administrator, `reference_doctype` Event, `reference_name`, `owner`, `creation` dan tanpa kunci `doctype`; antrean dipulihkan. GAGAL dengan kode lama (hunk `load.rs` dibalik: D-4 "add_viewed: deferred_insert View Log (read_only)") dan LULUS. Skenario tidak ditambah: mode baca-saja butuh `maintenance_mode`/`read_only` di config site (sama dengan S-HTTP-05, tanpa persiapan per sisi). Baris S-DOC-10 diperbarui (kalimat sisa D-4, jalur Error Log butir 3, kolom "Dihapus di") | (commit ini) |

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
| sama | pagar Activity Log `login_feed` (Notification/Webhook/... atas Activity Log, User Type non-standar global) | **G4B-2 (b) K-M5-75**, lihat butir 8 |
| `impersonate`: insert Activity Log "Impersonate" dan Notification Log sebelum `login_as` | pagar insert keduanya | aman (sebelum commit pertama); pagar Activity Log `login_feed` sesudah commit sama dengan pagar insert "Impersonate" yang sudah lolos |
| logout (`logout_inner`): `delete_session` (Activity Log `logout_feed`, commit) lalu `post_login` Guest | S-AUTH-14 `on_session_creation`/`home_page` Guest | diperbaiki butir 3 (`session_creation_d4_precheck(Guest)` sebelum `delete_session`); pagar Activity Log `logout_feed` jatuh sebelum commit |
| `error_log.rs:onload` (`seen=1` + commit, `getdoc` Error Log) | S-DESK-09 markdown Comment, S-DOC-10 hook `additional_timeline_content` di `get_docinfo` | diperbaiki butir 3 (`get_docinfo_d4_precheck`); `link_titles` Error Log tidak punya Link ber-`show_title_field_in_link` (Link ke DocType), `add_viewed`/`add_seen` tidak berlaku (tanpa `track_views`/`track_seen`) |
| `login_manager_check_password` (Activity Log `Failed`, commit) | – (langsung `AuthenticationError`); pagar insert Activity Log jatuh sebelum commit | aman |

## Antarmuka nyata

Diisi per butir.

## Registri

Diisi per butir.

## Upstream map

Diisi per butir.

## Skenario untuk gladi ulang G4

Diisi per butir.

## Permintaan ke tahap lain

Belum ada.

## Lingkungan

Diisi saat bekerja.
