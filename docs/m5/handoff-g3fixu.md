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
| 1b. Skenario OE G3B-1/G3B-2 | ditulis, `--check` lulus; OE menyusul (butir "OE gabungan"). `write/user/reset_password_outgoing` (Guest, 7 langkah: user_sysmgr menyisipkan Email Account keluar `no_smtp_authentication` 1 SMTP 127.0.0.2:9, lalu `reset_password` user aktif/tidak ada/nonaktif Guest, Administrator dan user aktif lain lewat token System Manager, 429 Guest ke-4; `db_check` Email Queue) dan `write/user/change_password_outgoing` (Administrator, 11 langkah: `change_password` atas user yang login, ganti password sendiri lewat `set_value`, simpan gabungan `enabled=0` + `new_password`; sesi, login sandi lama/baru). **Batas**: insert Email Account di Karat masih D-4 S-DOC-12 (controller Python Email Account, M6) dan skenario tidak punya langkah persiapan per sisi, jadi sisi Karat tidak pernah punya akun keluar; keduanya `milestone: M6` ("Dihapus di" S-AUTH-13 dan sisa S-DOC-12, pola D-4 docs/difftest.md "Atribusi log D-4": dilaporkan, tidak menggerbangi). Nilai di M5 = self-check OE (jawaban oracle dengan akun keluar); sisi Karat D-4 dibuktikan uji DB butir 1a. OE `g3-fix-u` 19 Des: self-check 2/2 lulus sesudah aturan dbdiff `tabEmail Queue` (`scenarios/write/dbdiff.yaml`: boundary MIME, `Message-Id`, `Date`, kunci reset quoted-printable disamarkan; subjek, pengirim, isi tetap dibandingkan); OE vs Karat: langkah insert 200/501 D4-LOG (laporan) S-DOC-12, `db_check` Email Queue dan dbdiff beda (Karat tanpa akun), status "gagal di luar milestone gerbang" seperti dirancang | `75f3e7f`, `8908b6f` |
| 1c. Sapuan D-4 sesudah commit tengah | selesai (daftar di bagian "Sapuan D-4 sesudah commit tengah") | `9c608b7` |
| 2a. G3C-2 subset markdown2 (K-M5-48) | selesai untuk teks polos. `oracle/scripts/gen_markdown2_corpus.py` ditambah daftar `PLAIN` (±130 kasus: kurung siku, definisi tautan, tautan/gambar inline, backslash, `\|`, tabel, indentasi/blok kode, hr, setext, daftar longgar, campuran) dan tiga jenis baris acak (indentasi, hr, daftar longgar); korpus dibangkitkan ulang di container sekali pakai `karat-oracle:v16.63.1 --network none` (447 kasus; 1 kasus lama `<a@b.c>` berubah hanya karena enkode email acak markdown2, jalur Karat D-4). `crates/karat-core/src/markdown/mod.rs`: escape backslash (`_encode_backslash_escapes`, placeholder diawali/diakhiri karakter kata seperti hash `md5-<hex>` supaya flanking emphasis sama), `_ESCAPED_AMPERSAND_RE` (`\&` -> `&amp;`), pengurai blok baru per urutan pass `_run_block_gamut` (setext, ATX, hr `_hr_re`, daftar hanya sesudah `\n\n`/awal, blok kode `(?:\n\n\|\A\n?)`, daftar longgar `_list_item_sub` dengan `_last_li_endswith_two_eols`, baris lanjutan berindentasi tetap paragraf), `check_syntax` (D-4: ``` `` ```, `` \` ``, `](`, definisi tautan, tabel, ATX `\#`). Korpus: md cocok 347/447, docinfo 368/447 (sebelumnya 348 kasus), MUST_PASS +40 kasus teks polos, 0 beda; korpus acak 4170 kasus (seed 20261219, generator yang sama, di luar repo; uji `korpus_markdown2_tambahan` `--ignored` dengan `KARAT_MD2_CORPUS_EXTRA`) 0 beda sesudah perbaikan penanda daftar tanpa teks (`1.  \nteks`, cacat lama subset S19). Tautan inline, gambar, dan autolink TIDAK dikerjakan (lihat 2b). Baris S-DESK-09 ditulis ulang (subset, sisa D-4, cakupan kegagalan seluruh form) | `6bf6d31` |
| 2b. Skenario `read/timeline/docinfo_comments` | selesai. Skenario kini `isolation: reset` (menulis Comment; preseden read/ ber-reset: `read/auth/update_password_guest`, `read/customize/*`) dan + 8 langkah sesudah langkah baca lama: enam `add_comment` teks polos ke `kt5-timeline-2` (`Lihat lampiran [1] atau C:\data`, `a \| b` dua baris, blok kode berindentasi di antara paragraf, baris lanjutan berindentasi, daftar longgar, `C:\Users\nama\file.txt`; semuanya di MUST_PASS korpus) lalu `get_docinfo` Administrator dan user_limited. OE `g3-fix-u` 19 Des: self-check lulus, OE vs Karat 19532 lulus (semua langkah PASS, 0 D4-LOG; menurut review G3C-2, sebelum `6bf6d31` satu komentar seperti ini membuat dokumen 501 D-4 S-DESK-09). Kolom penjaga S-DESK-09 menyebut skenario ini | `8908b6f` |
| 3a. K-M5-45 (a) kode, uji, skenario | selesai kode dan uji DB; OE menyusul (butir "OE gabungan"). `ops.rs:run_method_on` meneruskan kwargs ke method controller (signature `ops::method_params`/`doc_method_params`; signature tak dikenal tetap D-4 S-HTTP-21) dan menjalankan `Document.add_comment` (`model/document.py` 2065-2087; validasi tipe `str`/`str \| None`, nama tipe `str \| None` diamati di image oracle `qualified_name(Union[str \| None, NoneType])`, lalu binding CPython). `role.rs:replicate_role_method`: `transform_parameter_types` (anotasi `str`, urutan anotasi) lalu key tak dikenal lalu argumen hilang. `handler.rs:v1_kwargs` (`handler.py:run_doc_method` 300-344: `args or arg`, `parse_json` menelan `ValueError`, `inspect.signature`: kosong -> tanpa argumen, `args`/bukan dict/None -> satu posisional, dict -> `**args`); `v2_newargs` mempertahankan key parameter (`get_newargs`). `rest/mod.rs:CONTROLLER_ATTRS` + Role (`no_value_attr`) + User (`user_value_attr`: `_User__new_password` None, `__new_password` tidak ada). REST v1/v2 `execute_doc_method` (`run_method(**form_dict)`) ikut jalan. Uji: `karat-desk --test g3fixu_run_doc_method_db` (3 uji: replicate_role dict/tipe/key/posisional/None/`method`, pagar 403 `remove_roles`, `AttributeError`, user_limited 403, GET; add_comment dict/posisional/`str \| None`/key) GAGAL 3/3 dengan kode lama (`git apply -R`, 0,08 dtk) dan LULUS 3/3; unit `handler::tests::argumen_v1_mengikuti_signature`, `get_newargs_v2`. Skenario `write/role/replicate_role` diperluas 2 -> 20 langkah (negatif binding/tipe, 403 whitelist/PATCH/user_limited, v2 document method, REST v1 `run_method`, v2 `get_newargs`, add_comment). Baris S-HTTP-21 (a) | `793285d` |
| 3c. K-M5-45 (c) saran `Did you mean` | selesai kode dan uji; OE menyusul (butir "OE gabungan"). `rest/mod.rs:missing_attr_error` (dipanggil `getattr_whitelisted` untuk `DocAttr::Missing`): teks `traceback.TracebackException` CPython 3.14 (`_compute_suggestion_error`, dibaca dari image oracle: `sorted(obj.__dir__())`, frame terdalam `run_doc_method` tanpa `self` sehingga nama berawalan `_` disembunyikan, lalu `_suggestions._generate_suggestions` = `karat_db::query::py::suggestion`). Kandidat `dir_public_names`: manifest `dir_base.Document` (properti + callable), kelas controller (`dir_delta`, `class_attrs`, `dir_init_attrs`; kustom tree `NestedSet`; kustom lain dan app fixture `Document`), atribut instans (`doctype`, `name`, `flags`, `dont_update_if_missing`, `valid_columns`, field Table, key dict klien). Atribut data kelas `Document` di luar manifest hanya dunder (diamati di image oracle). Nama berawalan `_` dan kelas di luar manifest `dir()`: D-4 S-HTTP-21 (baris diperbarui). Uji: unit `rest::tests::saran_attribute_error_dir_doc`, DB `g3fixu_run_doc_method_db` (`replicate_rol` -> `replicate_role`, `nope_method` -> `run_method` seperti OE di handoff-s16 P2, `role_nam` -> `role_name`) GAGAL dengan kode lama dan LULUS. Skenario `write/role/replicate_role` + 4 langkah (v1 tiga saran, v2 dokumen dari dict) | `24dd276` |
| 4. G3C-1 (K-M5-49) | selesai. `form_utils.rs:readable_sort_field`: `sort_field` field meta yang ber-mask bagi session user (`DocPlan::is_masked`) atau tidak lolos `_get_filterable_fields` (`is_filterable`, permlevel tak terbaca) diganti `creation` (arah sama), diam-diam, 200; kolom standar/nama bukan field tetap jalur upstream (`desk/form/utils.py:get_next` 95-146). Uji `karat-desk --test g3fixu_get_next_db` (user_limited `masked_note` ktt-004 -> ktt-005, `hidden_amount` ktt-001 -> ktt-002; user_sysmgr -> ktt-006/ktt-008) GAGAL dengan kode lama (`left: ktt-006`) dan LULUS. Skenario `read/timeline/get_next` + 7 langkah (3 ber-`deviation: DEV-45`, kontrol user_limited `creation`/`title`, user_sysmgr `masked_note`/`hidden_amount`): self-check oracle hidup 24/24 PASS (kunci bersama, baca saja), oracle hidup vs Karat 19532 22 PASS + 2 DEV (langkah NULL `ktt-001` sama di kedua urutan). Baris DEV-45 diperluas (lokasi `form_utils.rs:readable_sort_field`, K-M5-57 GHSA) | `05fa71e` |
| 5. G3-fix-a | selesai. `karat-perm/src/fields.rs:masked_fields` (Redis `masked_fields::{dt}::{parenttype}::{user}`, `model/meta.py:get_masked_fields` 195-214): sesudah SET, bila `cache::needs_recheck`, hitung ulang dari meta segar (`karat_meta::get_meta_uncached`, parent bila child) dan role tanpa cache request (`masked_fresh`); berbeda -> kunci dibuang dan hasil segar dipakai (pola `cache::refill_checked` S17). Request yang transaksinya sudah menulis tidak mengisi Redis (A9). Uji `karat-http --test perm_two_appstate`: `g3fixa_masked_fields_tidak_basi_sesudah_buang` (interleaving deterministik: meta B dibaca dengan `mask` diberi, A mencabut `mask` lewat `permission_manager.update` dan commit, invalidasi tiba di B, lalu `masked_fields` B dari meta lama; request B berikutnya wajib dimasker) GAGAL 3/3 iterasi dengan kode lama (`git apply -R`, "request pengisi melihat 0 field ber-mask") dan LULUS; varian `g2d1_revoke_serentak_di_bawah_beban` `g3fixa_revoke_mask_serentak_di_bawah_beban` (4 pemuat, `G2D1_ITER` bawaan 6) LULUS (dengan kode lama juga lulus: jendela race tidak terpicu secara andal oleh beban, makanya uji deterministik). Seluruh `perm_two_appstate` 10/10 dan `karat-perm` lulus | `9159120` |
| 6. G3C-3 (K-M5-50) | selesai kode dan uji DB; OE menyusul (butir "OE gabungan"). `search/mentions.rs:cached` meniru `frappe.cache.get_value("users_for_mentions" \| "user_groups", generator)` (`utils/redis_wrapper.py:_get_value_with_size` 109-142): kunci Redis Karat `<db>\|users_for_mentions`/`<db>\|user_groups`, tanpa TTL; generator saat miss dibaca lewat koneksi lepas, SET, lalu dibaca ulang sekali (berbeda -> kunci dibuang, pola `refill_checked`); request yang sudah menulis membaca transaksinya sendiri tanpa SET (A9). Invalidasi hanya di titik upstream: `user/update.rs` `after_insert`/`on_update` (`enabled`/`allowed_in_mentions`/`user_type`, `user.py` 230/374-377) kini diulang sesudah commit dan rollback (M5-D11 a); controller baru `karat-doc/src/user_group.rs` (User Group `Ported`, `after_insert`/`on_trash` -> `user_groups`, `user_group.py` 24/27; dulu simpan User Group D-4 "controller Python"); `frappe.clear_cache()` penuh lewat `clear_site`. `full_name`/`email` basi seperti oracle (tanpa DEV). Dok modul `mentions.rs` diperbaiki. Uji `karat-desk --test g3fixu_mentions_db` (cache memori pribadi, rollback: hangat -> `full_name` diubah -> nama lama; `allowed_in_mentions` 0/1 lewat `frappe.client.set_value` membuang kunci; tanpa SET sesudah tulis; insert User Group membuang `user_groups` saja) GAGAL dengan kode lama (`["Zeta"]` alih-alih `[]`) dan LULUS; unit `user_group::tests` (registrasi, sidik jari manifest). Skenario baru `write/timeline/mentions_cache` (`isolation: reset`, 19 langkah: hangat, `first_name` basi, User Group, `allowed_in_mentions` 0/1, `first_name` basi lagi, insert User System User membuang, hapus User Group), `--check` lulus | `f68e403` |
| 7. K-M5-45 (b) | selesai kode dan uji DB. `naming/mod.rs:set_new_name` dipecah `set_new_name_head` (nama dikosongkan selain Prompt/UUID, autoincrement, UUID, amendment, nama Single, Document Naming Rule) dan `set_new_name_tail` (opsi `autoname` meta, hash, `validate_name`); `set_new_name_with_autoname` (induk ber-`DocState`, dipanggil `document_set_new_name`) menjalankan `run_method("autoname")` di antaranya hanya bila nama masih kosong (`model/naming.py:set_new_name` 141-197). `lifecycle.rs:set_new_name` tidak lagi memanggil `autoname` sebelum penamaan. Controller `autoname` kembali ke badan upstream saja, tanpa DNR/`validate_name`/nama child/`flags.name_set`: User (`user/validate.rs`, `name_children_after_autoname` dihapus), Contact, File (`file/ops.rs`), Custom Field, Property Setter. `flags.name_set` tetap untuk REST v2 ber-`name` dan `document_set_new_name` (upstream sama). Uji `karat-doc --test g3fixu_autoname_db` (Document Naming Rule ber-kondisi untuk Property Setter di-commit lalu dihapus; Property Setter cocok -> `G3FU-PS-001`, kontrol -> `KT Simple-title-label`) GAGAL dengan kode lama (`KT Simple-title-label`) dan LULUS; `karat-doc` 343 unit + semua uji DB (termasuk urutan hook User `hook_order_user_db`) dan `karat-desk` 310 lulus. Skenario OE: lihat "Permintaan ke tahap lain" butir 3 (jalur skenario `write/naming/` bukan milik G3-fix-u) | `2607e3a` |
| 8. `cargo fmt` berkas G3-fix-u | selesai. `cargo fmt --check` merah hanya karena hunk G3-fix-u (laporan G3-fix-j): `handler.rs` (uji), `role.rs:replicate_role_method`, `form_utils.rs:readable_sort_field`; tanpa perubahan perilaku | `6e95aef` |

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

Semua di bawah dipakai hanya di dalam crate-nya kecuali yang ditandai `pub`.

- G3B-1/G3B-2 (`9c608b7`): `karat-desk/src/user_admin/account.rs:password_reset_mail_d4(ctx)` (syarat D-4 S-AUTH-13
  `reset_password_template` atau `karat_doc::notification_log::has_outgoing_email_account`, dipanggil di awal
  `reset_password` sesudah rate limit); `pub karat_doc::user::update::security_alert_d4(ctx, st, new_password)`
  (dipanggil `User.validate` sebelum `check_enable_disable` dan `set_new_password` sebelum `_update_password`);
  `welcome_mail_d4(ctx, st)` (insert, sebelum `_update_password`); `pub karat_doc::user::validate::user_type_d4_precheck(ctx,
  user)` (endpoint `update_password` sebelum `_update_password`). Aturan umum K-M5-52: D-4 di jalur bercommit tengah
  diperiksa sebelum commit pertama.
- G3C-2 (`6bf6d31`): API `karat_core::markdown::{markdown, md_to_html, is_html}` tetap; `check_syntax` (D-4 sebelum
  diproses) dan pengurai blok baru internal.
- K-M5-45 (a) (`793285d`): `pub karat_doc::ops::run_method_on(ctx, st, method, kwargs: Map<String, Json>)` (parameter
  `kwargs` baru; pemanggil REST v1/v2 dan `run_doc_method` ikut), `pub ops::method_params(doctype, method, controller)`,
  `pub ops::doc_method_params(st, method)` (signature method yang dikenal; tak dikenal tetap D-4 S-HTTP-21);
  `karat-desk/src/handler.rs:v1_kwargs`/`v2_newargs` (`handler.py:run_doc_method` / `get_newargs`).
- K-M5-45 (c) (`24dd276`): `karat-desk/src/rest/mod.rs:missing_attr_error(doc, meta, method)` dan `dir_public_names`
  (memakai `karat_db::query::py::suggestion` dan `karat_doc::controller::CORE_MANIFEST_JSON`).
- G3C-1 (`05fa71e`): `karat-desk/src/timeline/form_utils.rs:readable_sort_field`.
- G3-fix-a (`9159120`): `karat_perm::fields::masked_fields` (perilaku: cek ulang `cache::needs_recheck` lewat
  `masked_fresh`, tanpa SET bila transaksi sudah menulis).
- G3C-3 (`f68e403`): `karat-desk/src/search/mentions.rs:cached(ctx, Source)`; `pub const
  karat_doc::user::update::USERS_FOR_MENTIONS_KEY`, `pub const karat_doc::user_group::USER_GROUPS_KEY`; controller User
  Group `Ported` (`karat_doc::user_group::register`, dipanggil `ControllerRegistry::builtin`). Invalidasi User kini juga
  sesudah commit/rollback (`Invalidate::Keys`).
- K-M5-45 (b) (`2607e3a`): `pub karat_doc::naming::set_new_name_with_autoname(ctx, st, meta)` (induk ber-`DocState`);
  `naming::set_new_name` (tanpa `DocState`) tetap tanpa `autoname`; `lifecycle::set_new_name` tidak lagi memanggil
  `autoname` sebelum penamaan; `autoname` controller User/Contact/File/Custom Field/Property Setter hanya badan upstream.
- Harness (`8908b6f`): aturan dbdiff `tabEmail Queue` di `scenarios/write/dbdiff.yaml`.

## Registri

- `docs/stubs.md` (jumlah baris tidak berubah; `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` 13/13
  lulus 19 Des): **S-AUTH-13** (`9c608b7`: "tanpa enumerasi" G3B-1, urutan D-4 sebelum commit tengah G3B-2, jangkar
  `account.rs:password_reset_mail_d4`); **S-DESK-09** (`6bf6d31`: subset markdown2 ditulis ulang, sisa D-4 dan cakupan
  kegagalan seluruh form jujur; `8908b6f`: kolom penjaga menyebut skenario `read/timeline/docinfo_comments`);
  **S-HTTP-21** (`793285d` bagian (a): argumen `run_doc_method` diteruskan, signature tak dikenal D-4; `24dd276`: jangkar
  `rest/mod.rs:missing_attr_error`, D-4 untuk nama berawalan `_` dan kelas di luar manifest, saran `Did you mean`).
- `docs/deviations.md`: **DEV-45** diperluas (`05fa71e`: `form_utils.rs:readable_sort_field`, `get_next` fail-safe untuk
  `sort_field` ber-mask/permlevel tak terbaca, GHSA K-M5-57). Tidak ada DEV baru.
- `scenarios/write/dbdiff.yaml` (`8908b6f`): `tabEmail Queue` (`message_id` disamarkan; `message`: boundary MIME,
  `Message-Id`, `Date`, kunci reset quoted-printable), alasan nilai acak per kirim.

## Skenario untuk jendela G4

Skenario baru/berubah G3-fix-u yang menulis (`isolation: reset`, jadi oracle hidup hanya di jendela gerbang; semuanya
sudah lulus self-check OE dan OE vs Karat 19 Des, tahap OE `g3-fix-u`):

| Skenario | Milestone | Status OE 19 Des | Durasi OE vs Karat |
| --- | --- | --- | --- |
| `write/role/replicate_role` (25 langkah) | M5 | self-check lulus, vs Karat lulus | 15-26 dtk |
| `write/timeline/mentions_cache` (19 langkah) | M5 | self-check lulus, vs Karat lulus | 7-14 dtk |
| `read/timeline/docinfo_comments` (13 langkah, kini reset) | M5 | self-check lulus, vs Karat lulus | 2-5 dtk |
| `write/user/reset_password_outgoing` (7 langkah) | M6 | self-check lulus; vs Karat "gagal di luar milestone gerbang" (insert Email Account D-4 S-DOC-12, Email Queue tidak ada) | 2-4 dtk |
| `write/user/change_password_outgoing` (11 langkah) | M6 | self-check lulus; vs Karat "gagal di luar milestone gerbang" (sama) | 5-10 dtk |

`read/timeline/get_next` (+7 langkah, baca saja) sudah dijalankan terhadap oracle hidup dengan kunci bersama (butir 4).
Prosedur G4: tidak ada langkah khusus; `KARAT_MILESTONE=M4 scripts/ci.sh full` di jendela gerbang menjalankannya bersama
skenario reset lain (pemulihan per skenario oleh runner). Untuk ulang terarah di OE: `scripts/oracle-sandbox.sh serve`
(+ `worker`, + `socketio` hanya untuk skenario realtime lain), `ensure_pristine_db`, lalu `karat-difftest
--self-check --only-exact <skenario>` dan tanpa `--self-check` dengan `DIFFTEST_KARAT_URL`/`DIFFTEST_KARAT_DB`
(prosedur `handoff-s02.md` "Prosedur OE terbukti"). Perkiraan tambahan waktu gerbang: ±1 menit per sisi (lima skenario
±50 dtk termasuk reset), tanpa penulisan oracle hidup di luar jendela. Dua skenario M6 diharapkan tampil "gagal di luar
milestone gerbang" sampai Email Account dan Email Queue di-port (M6).

Regresi OE vs Karat 19 Des (biner `6e95aef`-setara, Karat 19532, `--milestone M5`, `--karat-log`): 111 skenario di
`write/user/`, `write/naming/`, `write/file/`, `write/custom_field/`, `write/property_setter/`, `write/auth/`,
`write/perm/`, `write/timeline/`, `read/timeline/`, `write/role/`, `read/user/`: 107 lulus, 2 M6 di atas, dan 2 gagal:
`write/file/upload_admin` (langkah realtime, socket.io OE belum dinyalakan; lulus 12/12 sesudah `oracle-sandbox.sh
socketio`) dan `write/naming/review_dnr_sanitize_column_upper` (GAGAL D4-LOG S-META-09 `naming/rule.rs:sanitize_column`
sqlparse, berkas tidak disentuh G3-fix-u sejak `e9ecfa3`; milestone M5, di gerbang M4 hanya dilaporkan; milik S23,
lihat permintaan 5).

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

4. **ORCH (fixture/harness)**: skenario `write/user/reset_password_outgoing` dan `change_password_outgoing` tidak bisa
   memberi Karat Email Account keluar lewat HTTP (insert Email Account D-4 S-DOC-12 sampai M6) dan runner tidak punya
   langkah persiapan per sisi, jadi sisi Karat G3B-1/G3B-2 hanya dibuktikan uji DB (`g3fixu_account_db`,
   `user::db_tests::g3fixu_*`). Pilihan bila perlu bukti difftest sebelum M6: fixture v6 dengan Email Account keluar
   (keputusan ORCH, review G3 4.5) atau langkah persiapan SQL per sisi di runner (pemilik `karat-difftest`).
5. **S23 (S-META-09 sqlparse)**: `write/naming/review_dnr_sanitize_column_upper` (M5) masih GAGAL D4-LOG
   "kondisi Document Naming Rule atas field "Category" (sanitize_column/sqlparse)" di OE vs Karat 19 Des.

## Lingkungan

Lanjutan 19 Des 2026 (sesudah `6bf6d31`), angka dari run nyata:

- Port/DB: Karat 19532 (biner debug salinan scratch, `KARAT_DB_MAX_CONNECTIONS=4`, worker Redis), port kedua 19537
  hanya sebagai `KARAT_CI_SMOKE_PORT`; DB `karat_m5g32`, `karat_m5g32_pristine`, OE `karat_m5g32_oe`; Redis Karat
  127.0.0.1:6320 awalan `karat_m5g32|` saja. Oracle hidup TIDAK dipakai di lanjutan ini (tanpa kunci, tanpa tulisan);
  satu-satunya pemakaian oracle hidup tahap ini adalah self-check baca saja `read/timeline/get_next` (butir 4, kunci
  bersama).
- Build: `scripts/heavy.sh cargo build -p karat-cli -p karat-difftest` 52 dtk (tanpa exit 137).
- OE `g3-fix-u` 12.34-12.45 WIB: `serve` 41 dtk (impor snapshot), slot `oe` 1 dipegang lalu dilepas `down --drop`;
  `worker`, `socketio` (untuk `write/file/upload_admin`), `heartbeat` tiap 3 menit selama batch. Self-check 5
  skenario 47 dtk; OE vs Karat 5 skenario ±50 dtk; regresi 111 skenario ±8 menit (hasil di bagian "Skenario untuk
  jendela G4").
- `scripts/heavy.sh make check`: worktree `target/wt-g3-fix-u` di `6e95aef` (working tree bersama memuat WIP tahap
  lain), direktori target di disk `/mnt/01DBBA1D2B3C1F60` (disk `/` sisa 11 GB). Run 1 merah hanya di
  `karat-cli --test g3fixj_signals` `restore_terenkripsi_sinyal` (mode direktori 0o777 vs 0o700): `CARGO_TARGET_TMPDIR`
  di fuseblk (NTFS) selalu 0777, bukan cacat kode. Dengan `target/tmp` di-symlink ke direktori POSIX: fmt, clippy
  `-D warnings` (hanya peringatan manifest `fancy-regex` karat-desk milik S23), dan uji LULUS 1.974 lulus, 0 gagal,
  4 diabaikan (106 biner), ±4,5 menit.
- `KARAT_CI_DB=karat_m5g32 KARAT_CI_SITES_DIR=var/sites-karat_m5g32 KARAT_CI_SMOKE_PORT=19537 scripts/heavy.sh
  scripts/ci.sh rust` di worktree yang sama: run `20261219T060124Z` merah di self-test `e2e/scripts/target-kind-selftest.ts`
  (symlink `e2e/node_modules` belum dibuat di worktree; semua uji Rust sudah lulus); **run `20261219T061236Z` LULUS 533
  dtk untuk `6e95aef`**: 1.974 uji lulus, 0 gagal, gerbang registri stub M4 13/13, `--check` skenario, `gen --check`,
  mimetypes, `check-m4-docs` final LULUS, acceptance 3 `ok` (I0 9,2 dtk, 13/13 slot grid, enqueue 16 = SJL 16,
  percobaan 1). Tanpa `CI_ALLOW_DIRTY`.
- Disk `/` sisa 11 GB sepanjang lanjutan (>= 8 GB).
- Pembersihan 19 Des ±13.25: Karat 19532 dan worker dihentikan; OE `down --drop` (DB `karat_m5g32_oe` dan user-nya);
  `DROP DATABASE` `karat_m5g32`, `karat_m5g32_pristine` + `DROP USER` `@'%'`/`@'10.0.2.1'` (dicek kosong); berkas kunci
  pristine; `var/sites-karat_m5g32`; `flush_karat_redis karat_m5g32` (13 kunci); worktree `target/wt-g3-fix-u` (symlink
  `var`, `reference`, `target`, `e2e/node_modules` di-unlink dulu) dan `git worktree prune`; tidak ada slot res-lock,
  container OE, atau proses tahap tersisa. **Belum terhapus** (perintah `rm -rf` ditolak pemeriksa izin sesi):
  direktori target `/mnt/01DBBA1D2B3C1F60/karat-g3fixu-target` (12 GB, disk `/mnt`) dan salinan biner di scratch sesi
  (180 MB); keduanya di luar repo, aman dihapus user/ORCH.

