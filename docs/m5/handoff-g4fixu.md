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
| 2. G4B-1 `reset_password` tanpa enumerasi pagar S-DOC-08 (K-M5-69, K-M5-70) | selesai. `account.rs:reset_password_d4_precheck` dipanggil sesudah rate limit dan sebelum `get_user_doc`, tanpa bergantung pada user yang dituju: (1) `karat_doc::dispatch::precheck_db_set(User)` menelusuri `before_change` lalu `on_change` dengan urutan `run_method` (pagar controller, `doc_events` tanpa handler -> D-4, `evaluate_milestone` dengan Milestone Tracker aktif, `after_hooks` Notification/Webhook/Server Script/Automation Flow); (2) `password_reset_mail_d4` (S-AUTH-13) seperti G3-fix-u; (3) bila bukan mode baca-saja, `karat_doc::guard::precheck_save(Error Log, Use::InternalInsert)` (pagar status + semua sumber `GUARD_SQL`, termasuk User Type non-standar global dan Notification standar "Error Log"), karena `OutgoingEmailError` atau galat lain berujung `log_error` insert Error Log. Di mode baca-saja `log_error` lewat `deferred_insert` tanpa pagar simpan, jadi langkah (3) dilewati. Uji `karat-desk --test g4fixu_account_db` `g4fixu_reset_password_tanpa_enumerasi_pagar_s_doc_08`: tiga konfigurasi (Notification atas User event Save; Notification standar "Error Log" di-enable; User Type non-standar) x empat masukan (`user_limited`, user tidak ada, `user_disabled`, Administrator) -> jawaban identik (501 dengan pesan pagar yang sama), `reset_password_key` `user_limited` tetap kosong, jumlah Error Log tetap; kontrol tanpa konfigurasi: `user_limited` dan user tidak ada sama-sama `None`. GAGAL dengan kode lama (hunk `account.rs` dibalik: user tidak ada, nonaktif, dan Administrator `Ok(None)` vs `user_limited` Err di ketiga konfigurasi) dan LULUS. Bukti OE vs Karat sebagai skenario tidak layak: Karat tidak bisa membuat atau meng-enable Notification/User Type lewat HTTP (controller belum di-port, D-4 S-DOC-12), dan difftest tidak punya persiapan SQL per sisi (sama dengan K-M5-64); perilaku upstream sudah dibuktikan verifikator review G4 di OE `v92` (ketiga user body generik identik 200). Baris S-AUTH-13 diperbarui (kalimat review-g4 4.5 dan prapemeriksaan G4B-1) | (commit ini) |

## Sapuan D-4 sesudah commit tengah (K-M5-52, diperluas K-M5-70)

Diisi sesudah butir 2-3 dan 8.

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
