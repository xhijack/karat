# Serah terima M5 tahap G3-fix-u (gelombang 4): akun dan Desk

G3-fix-u memperbaiki temuan review G3 lajur akun dan Desk (M5-D20, K-M5-47..K-M5-54; [review-g3.md](review-g3.md)
bagian 2-4), paralel dengan gelombang 4. Port 19532 (proses kedua 19537; OE 19794/19894/19994), DB `karat_m5g32` (DB OE
`karat_m5g32_oe`, tahap OE `g3-fix-u`). Path pemilik: baris `G3-fix-u` di `docs/m5/owners.tsv` (ORCH `9917a61`,
`6e17c8a`).

Butir (urut prioritas, prompt tahap):

1. G3B-1 dan G3B-2 [major, keamanan] (K-M5-52): `reset_password` tanpa enumerasi (D-4 S-AUTH-13 sesudah rate limit,
   sebelum `get_user_doc`); D-4 Security Alert sebelum commit tengah apa pun; sapuan controller M5 untuk pola D-4
   sesudah commit tengah.
2. G3C-2 [major] (K-M5-48): subset markdown2 diperlebar dengan korpus emas; `read/timeline/docinfo_comments` ditambah
   komentar teks polos; teks S-DESK-09 jujur.
3. K-M5-45 (a) [keamanan]: `run_doc_method` meneruskan argumen ke method controller; (c) saran CPython
   `. Did you mean: '<kandidat>'?` di `getattr_whitelisted`.
4. G3C-1 (K-M5-49): `get_next` fail-safe untuk `sort_field` ber-mask/permlevel tak terbaca; DEV-45 diperluas.
5. Usulan G3-fix-a [keamanan]: race isi-sesudah-buang `karat-perm/src/fields.rs:masked_fields`.
6. G3C-3 (K-M5-50): tiru cache `users_for_mentions`/`user_groups`.
7. K-M5-45 (b): `autoname` sesudah Document Naming Rule dan Single; buang `flags.name_set`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | `d9c11d9` |
| 1a. G3B-1/G3B-2 kode dan uji DB (K-M5-52) | selesai. `account.rs:reset_password` memanggil `password_reset_mail_d4` (syarat D-4 S-AUTH-13: `reset_password_template` atau `has_outgoing_email_account`) di awal, sesudah rate limit (`MethodSpec::rate_limit`, dicek pipeline sebelum handler) dan sebelum `get_user_doc` (`user.py:reset_password` 1415-1442, CWE-204): user aktif, tidak ada, nonaktif, dan Administrator mendapat 501 yang sama. `user/update.rs:security_alert_d4` (syarat D-4 Security Alert `set_new_password` 407-443: password baru, bukan `in_insert`, Email Account `default_outgoing=1, awaiting_password=0`) dipanggil `User.validate` sebelum `check_enable_disable` (commit tengah `logout_user`) dan `set_new_password` sebelum `_update_password` (commit tengah `clear_sessions`). Insert: `welcome_mail_d4` (email selamat datang, `welcome_email_template` atau Email Account keluar, User aktif) diperiksa sebelum `_update_password`. Sapuan: `update_password` endpoint (`user.py` 1128-1182) memanggil `user::validate::user_type_d4_precheck` (D-4 S-DOC-08 User Type non-standar yang dijawab `reset_user_data` -> simpan User) sebelum `_update_password`. Uji: `karat-doc` `user::db_tests::g3fixu_security_alert_d4_sebelum_commit_tengah_db` (tiga jalur: Administrator `logout_all_sessions=1`, simpan gabungan `enabled=0` + `new_password` dengan login manager, simpan diri sendiri; sesudah 501 dan rollback `__Auth`, tiga sesi, dan baris Email Account penanda yang tidak pernah di-commit uji tidak berubah; kontrol tanpa Email Account lulus) dan `g3fixu_welcome_d4_sebelum_commit_tengah_db`; `karat-desk --test g3fixu_account_db` `g3fixu_reset_password_tanpa_enumerasi` (empat nilai user, status dan pesan sama; kontrol tanpa Email Account 200 generik) dan `g3fixu_update_password_user_type_d4_sebelum_commit`. Keempatnya GAGAL dengan kode lama (hunk sumber dibalik lewat `git apply -R`, dijalankan, lalu dipasang lagi) dan LULUS sesudahnya. Baris S-AUTH-13 ditambah "tanpa enumerasi" dan urutan D-4 sebelum commit tengah | `9c608b7` |
| 1b. Skenario OE G3B-1/G3B-2 | belum | – |
| 1c. Sapuan D-4 sesudah commit tengah | selesai (daftar di bagian "Sapuan D-4 sesudah commit tengah") | `9c608b7` |
| 2a. G3C-2 subset markdown2 (K-M5-48) | selesai untuk teks polos. `oracle/scripts/gen_markdown2_corpus.py` ditambah daftar `PLAIN` (±130 kasus: kurung siku, definisi tautan, tautan/gambar inline, backslash, `\|`, tabel, indentasi/blok kode, hr, setext, daftar longgar, campuran) dan tiga jenis baris acak (indentasi, hr, daftar longgar); korpus dibangkitkan ulang di container sekali pakai `karat-oracle:v16.63.1 --network none` (447 kasus; 1 kasus lama `<a@b.c>` berubah hanya karena enkode email acak markdown2, jalur Karat D-4). `crates/karat-core/src/markdown/mod.rs`: escape backslash (`_encode_backslash_escapes`, placeholder diawali/diakhiri karakter kata seperti hash `md5-<hex>` supaya flanking emphasis sama), `_ESCAPED_AMPERSAND_RE` (`\&` -> `&amp;`), pengurai blok baru per urutan pass `_run_block_gamut` (setext, ATX, hr `_hr_re`, daftar hanya sesudah `\n\n`/awal, blok kode `(?:\n\n\|\A\n?)`, daftar longgar `_list_item_sub` dengan `_last_li_endswith_two_eols`, baris lanjutan berindentasi tetap paragraf), `check_syntax` (D-4: ``` `` ```, `` \` ``, `](`, definisi tautan, tabel, ATX `\#`). Korpus: md cocok 347/447, docinfo 368/447 (sebelumnya 348 kasus), MUST_PASS +40 kasus teks polos, 0 beda; korpus acak 4170 kasus (seed 20261219, generator yang sama, di luar repo; uji `korpus_markdown2_tambahan` `--ignored` dengan `KARAT_MD2_CORPUS_EXTRA`) 0 beda sesudah perbaikan penanda daftar tanpa teks (`1.  \nteks`, cacat lama subset S19). Tautan inline, gambar, dan autolink TIDAK dikerjakan (lihat 2b). Baris S-DESK-09 ditulis ulang (subset, sisa D-4, cakupan kegagalan seluruh form) | `6bf6d31` |
| 2b. Skenario `read/timeline/docinfo_comments` | belum (lihat catatan butir 2 di bagian "Permintaan ke tahap lain") | – |
| 3a. K-M5-45 (a) kode, uji, skenario | selesai kode dan uji DB; OE menyusul (butir "OE gabungan"). `ops.rs:run_method_on` meneruskan kwargs ke method controller (signature `ops::method_params`/`doc_method_params`; signature tak dikenal tetap D-4 S-HTTP-21) dan menjalankan `Document.add_comment` (`model/document.py` 2065-2087; validasi tipe `str`/`str \| None`, nama tipe `str \| None` diamati di image oracle `qualified_name(Union[str \| None, NoneType])`, lalu binding CPython). `role.rs:replicate_role_method`: `transform_parameter_types` (anotasi `str`, urutan anotasi) lalu key tak dikenal lalu argumen hilang. `handler.rs:v1_kwargs` (`handler.py:run_doc_method` 300-344: `args or arg`, `parse_json` menelan `ValueError`, `inspect.signature`: kosong -> tanpa argumen, `args`/bukan dict/None -> satu posisional, dict -> `**args`); `v2_newargs` mempertahankan key parameter (`get_newargs`). `rest/mod.rs:CONTROLLER_ATTRS` + Role (`no_value_attr`) + User (`user_value_attr`: `_User__new_password` None, `__new_password` tidak ada). REST v1/v2 `execute_doc_method` (`run_method(**form_dict)`) ikut jalan. Uji: `karat-desk --test g3fixu_run_doc_method_db` (3 uji: replicate_role dict/tipe/key/posisional/None/`method`, pagar 403 `remove_roles`, `AttributeError`, user_limited 403, GET; add_comment dict/posisional/`str \| None`/key) GAGAL 3/3 dengan kode lama (`git apply -R`, 0,08 dtk) dan LULUS 3/3; unit `handler::tests::argumen_v1_mengikuti_signature`, `get_newargs_v2`. Skenario `write/role/replicate_role` diperluas 2 -> 20 langkah (negatif binding/tipe, 403 whitelist/PATCH/user_limited, v2 document method, REST v1 `run_method`, v2 `get_newargs`, add_comment). Baris S-HTTP-21 (a) | `793285d` |
| 3c. K-M5-45 (c) saran `Did you mean` | belum | – |
| 4. G3C-1 (K-M5-49) | selesai. `form_utils.rs:readable_sort_field`: `sort_field` field meta yang ber-mask bagi session user (`DocPlan::is_masked`) atau tidak lolos `_get_filterable_fields` (`is_filterable`, permlevel tak terbaca) diganti `creation` (arah sama), diam-diam, 200; kolom standar/nama bukan field tetap jalur upstream (`desk/form/utils.py:get_next` 95-146). Uji `karat-desk --test g3fixu_get_next_db` (user_limited `masked_note` ktt-004 -> ktt-005, `hidden_amount` ktt-001 -> ktt-002; user_sysmgr -> ktt-006/ktt-008) GAGAL dengan kode lama (`left: ktt-006`) dan LULUS. Skenario `read/timeline/get_next` + 7 langkah (3 ber-`deviation: DEV-45`, kontrol user_limited `creation`/`title`, user_sysmgr `masked_note`/`hidden_amount`): self-check oracle hidup 24/24 PASS (kunci bersama, baca saja), oracle hidup vs Karat 19532 22 PASS + 2 DEV (langkah NULL `ktt-001` sama di kedua urutan). Baris DEV-45 diperluas (lokasi `form_utils.rs:readable_sort_field`, K-M5-57 GHSA) | `05fa71e` |
| 5. G3-fix-a | selesai. `karat-perm/src/fields.rs:masked_fields` (Redis `masked_fields::{dt}::{parenttype}::{user}`, `model/meta.py:get_masked_fields` 195-214): sesudah SET, bila `cache::needs_recheck`, hitung ulang dari meta segar (`karat_meta::get_meta_uncached`, parent bila child) dan role tanpa cache request (`masked_fresh`); berbeda -> kunci dibuang dan hasil segar dipakai (pola `cache::refill_checked` S17). Request yang transaksinya sudah menulis tidak mengisi Redis (A9). Uji `karat-http --test perm_two_appstate`: `g3fixa_masked_fields_tidak_basi_sesudah_buang` (interleaving deterministik: meta B dibaca dengan `mask` diberi, A mencabut `mask` lewat `permission_manager.update` dan commit, invalidasi tiba di B, lalu `masked_fields` B dari meta lama; request B berikutnya wajib dimasker) GAGAL 3/3 iterasi dengan kode lama (`git apply -R`, "request pengisi melihat 0 field ber-mask") dan LULUS; varian `g2d1_revoke_serentak_di_bawah_beban` `g3fixa_revoke_mask_serentak_di_bawah_beban` (4 pemuat, `G2D1_ITER` bawaan 6) LULUS (dengan kode lama juga lulus: jendela race tidak terpicu secara andal oleh beban, makanya uji deterministik). Seluruh `perm_two_appstate` 10/10 dan `karat-perm` lulus | (commit ini) |
| 6. G3C-3 (K-M5-50) | selesai kode dan uji DB; OE menyusul (butir "OE gabungan"). `search/mentions.rs:cached` meniru `frappe.cache.get_value("users_for_mentions" \| "user_groups", generator)` (`utils/redis_wrapper.py:_get_value_with_size` 109-142): kunci Redis Karat `<db>\|users_for_mentions`/`<db>\|user_groups`, tanpa TTL; generator saat miss dibaca lewat koneksi lepas, SET, lalu dibaca ulang sekali (berbeda -> kunci dibuang, pola `refill_checked`); request yang sudah menulis membaca transaksinya sendiri tanpa SET (A9). Invalidasi hanya di titik upstream: `user/update.rs` `after_insert`/`on_update` (`enabled`/`allowed_in_mentions`/`user_type`, `user.py` 230/374-377) kini diulang sesudah commit dan rollback (M5-D11 a); controller baru `karat-doc/src/user_group.rs` (User Group `Ported`, `after_insert`/`on_trash` -> `user_groups`, `user_group.py` 24/27; dulu simpan User Group D-4 "controller Python"); `frappe.clear_cache()` penuh lewat `clear_site`. `full_name`/`email` basi seperti oracle (tanpa DEV). Dok modul `mentions.rs` diperbaiki. Uji `karat-desk --test g3fixu_mentions_db` (cache memori pribadi, rollback: hangat -> `full_name` diubah -> nama lama; `allowed_in_mentions` 0/1 lewat `frappe.client.set_value` membuang kunci; tanpa SET sesudah tulis; insert User Group membuang `user_groups` saja) GAGAL dengan kode lama (`["Zeta"]` alih-alih `[]`) dan LULUS; unit `user_group::tests` (registrasi, sidik jari manifest). Skenario baru `write/timeline/mentions_cache` (`isolation: reset`, 19 langkah: hangat, `first_name` basi, User Group, `allowed_in_mentions` 0/1, `first_name` basi lagi, insert User System User membuang, hapus User Group), `--check` lulus | (commit ini) |
| 7. K-M5-45 (b) | selesai kode dan uji DB. `naming/mod.rs:set_new_name` dipecah `set_new_name_head` (nama dikosongkan selain Prompt/UUID, autoincrement, UUID, amendment, nama Single, Document Naming Rule) dan `set_new_name_tail` (opsi `autoname` meta, hash, `validate_name`); `set_new_name_with_autoname` (induk ber-`DocState`, dipanggil `document_set_new_name`) menjalankan `run_method("autoname")` di antaranya hanya bila nama masih kosong (`model/naming.py:set_new_name` 141-197). `lifecycle.rs:set_new_name` tidak lagi memanggil `autoname` sebelum penamaan. Controller `autoname` kembali ke badan upstream saja, tanpa DNR/`validate_name`/nama child/`flags.name_set`: User (`user/validate.rs`, `name_children_after_autoname` dihapus), Contact, File (`file/ops.rs`), Custom Field, Property Setter. `flags.name_set` tetap untuk REST v2 ber-`name` dan `document_set_new_name` (upstream sama). Uji `karat-doc --test g3fixu_autoname_db` (Document Naming Rule ber-kondisi untuk Property Setter di-commit lalu dihapus; Property Setter cocok -> `G3FU-PS-001`, kontrol -> `KT Simple-title-label`) GAGAL dengan kode lama (`KT Simple-title-label`) dan LULUS; `karat-doc` 343 unit + semua uji DB (termasuk urutan hook User `hook_order_user_db`) dan `karat-desk` 310 lulus. Skenario OE: lihat "Permintaan ke tahap lain" butir 3 (jalur skenario `write/naming/` bukan milik G3-fix-u) | (commit ini) |

## Sapuan D-4 sesudah commit tengah (K-M5-52)

Titik commit tengah kode produksi (`grep commit_and_chain`, `sql_ddl`, `updatedb`, `custom::commit`, 19 Des 2026) dan D-4
yang bisa menyusulnya di request yang sama:

| Titik commit tengah | D-4 yang bisa menyusul | Status |
| --- | --- | --- |
| `karat-auth/src/session.rs:delete_session_hash` lewat `clear_sessions`/`logout_user` di simpan User (`check_enable_disable`, `_update_password`, `user_type` berubah di `on_update`) | S-AUTH-13 Security Alert (`set_new_password`), email selamat datang (insert) | diperbaiki (butir 1a); `user_type` berubah di `on_update` jatuh sesudah `send_password_notification`, jadi D-4 Security Alert sudah ditolak di `validate` |
| sama, di `update_password` endpoint (`_update_password` lalu `reset_user_data` -> simpan User) | S-DOC-08 User Type non-standar (`set_system_user`) | diperbaiki (`user_type_d4_precheck`, butir 1a) |
| sama, di `update_password` endpoint sesudah `login_as` (`start_session` commit) | S-AUTH-14 `get_default_path` (`apps.rs:app_permission`, `has_permission` add_to_apps_screen app lain) dan `get_home_page` (`home.rs:get_home_page_via_hooks`, hook `get_website_user_home_page`) | **tersisa, permintaan** (bagian "Permintaan ke tahap lain" butir 1): kondisinya hook app terpasang selain frappe (site-wide), bukan data user; `apps.rs`/`home.rs` bukan path G3-fix-u |
| `karat-doc/src/error_log.rs:onload` (`db_set seen` + commit, `getdoc` Error Log) | S-DESK-09 markdown Comment di `get_docinfo` (sesudah butir 2 hanya sintaks eksotis tersisa) | **tersisa, permintaan** butir 2: `seen=1` ter-commit lalu 501; dampak kecil (flag dibaca), `error_log.rs`/`form/load.rs` bukan path G3-fix-u |
| `karat-desk/src/user_admin/impersonate.rs` (`login_as`) | S-AUTH-13 email impersonate | sudah benar sejak S17 (D-4 sebelum `login_as`, review G3 B4) |
| `karat-desk/src/user_admin/account.rs:login_manager_check_password` (Activity Log `Failed` commit) | – (langsung `AuthenticationError`) | aman |
| `karat-desk/src/user_admin/account.rs:set_first_password` (`_update_password` tanpa `clear_sessions`) | – | aman (tanpa commit) |
| `karat-meta/src/schema.rs:updatedb` (DDL commit; Custom Field `on_update`, `save_customization`) | S-META-10 tabel baru (diperiksa sebelum DDL pertama), S-DESK-08 Translation (diperiksa `save_customization` sebelum tulisan pertama; `fetch_to_customize` sesudah DDL mengulang syarat yang sama di transaksi yang sama, jadi tidak bisa berubah) | aman |
| `karat-doc/src/custom/mod.rs:commit` (rename Custom Field) | – (sesudahnya hanya `clear_site_cache`) | aman |
| `karat-desk/src/misc/error_log.rs` (`truncate` = `sql_ddl`) | – | aman |
| `karat-desk/src/bulk.rs`, `karat-doc/src/delete.rs` (commit per item bulk, M3/M4) | D-4 item berikutnya | paritas upstream per item (item sebelumnya ter-commit juga di upstream); bukan controller M5, dicatat saja |
| job: `scheduled_job_type.rs`, `submission_queue.rs`, `deferred_insert.rs`, `desk_widgets.rs` | – | lajur G3-fix-j/M4; tidak diperiksa lebih jauh |

## Antarmuka nyata

(diisi per butir)

## Registri

(baris `docs/stubs.md` dan `docs/deviations.md` yang berubah)

## Skenario untuk jendela G4

(daftar skenario write/reset yang perlu oracle hidup, prosedur, perkiraan menit)

## Permintaan ke tahap lain

1. **Pemilik `crates/karat-auth/src/{apps.rs,home.rs}` (S24/ORCH)**: `update_password` endpoint memanggil
   `get_default_path`/`get_home_page` sesudah `login_as` (commit `start_session`) dan sesudah `_update_password`; D-4
   S-AUTH-14 (hook `has_permission` add_to_apps_screen/`get_website_user_home_page` app selain frappe) di sana menyusul
   commit. Usulan: fungsi syarat murni di `karat-auth` (mis. `apps::hooks_d4_precheck`) yang dipanggil
   `account.rs:update_password` sebelum `_update_password`.
2. **Pemilik `crates/karat-doc/src/error_log.rs`/`crates/karat-desk/src/form/load.rs`**: `getdoc` Error Log menulis
   `seen=1` dan commit di `onload`, lalu `get_docinfo` bisa D-4 S-DESK-09 (sintaks markdown2 eksotis yang tersisa
   sesudah butir 2). Usulan: syarat D-4 markdown Comment dokumen diperiksa sebelum `onload` (atau terima dan catat di
   baris S-DESK-09).

3. **ORCH (pemilik `scenarios/write/naming/*`)**: skenario OE `isolation: reset` untuk K-M5-45 (b): sisip Document
   Naming Rule ber-kondisi untuk Property Setter (atau Custom Field) lewat `frappe.client.insert`, lalu sisip Property
   Setter yang cocok (nama dari aturan) dan yang tidak cocok (nama `autoname`). Uji DB `g3fixu_autoname_db` membuktikan
   sisi Karat; sisi oracle mengikuti `naming.py:set_new_name` 182-187.

## Lingkungan

(diisi)
