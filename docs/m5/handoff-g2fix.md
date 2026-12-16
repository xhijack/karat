# Serah terima M5 tahap G2-fix (gelombang 3): keamanan dan paritas

G2-fix memperbaiki temuan review G2 kelas keamanan dan paritas (M5-D20, K-M5-30..K-M5-34;
[review-g2.md](review-g2.md) bagian 2-4), paralel dengan gelombang 3. Port 19521 (proses kedua 19526; OE
19795/19895/19995), DB `karat_m5g21` (DB OE `karat_m5g21_oe`). Path pemilik: baris `G2-fix` di `docs/m5/owners.tsv`
(ORCH `753026a`).

Butir (urut prioritas, prompt tahap):

1. G2D-1 [major, keamanan] (K-M5-31, DEV-55): L1 meta tidak menyimpan meta dari read view transaksi lama.
2. G2E-1 [major, keamanan] dan G2E-2 (K-M5-32): nilai Check Single di-cast seperti upstream; `parent_label` berawalan
   `^` dicocokkan startswith.
3. G2D-2/G2D-3 (K-M5-33): DISTINCT atas field ber-mask ditolak; ORDER BY atas field ber-mask diganti diam-diam ke urutan
   bawaan upstream (`creation desc`); DEV-45 diperluas.
4. G2C-1 (K-M5-34 opsi a): `unfollow_document` dengan argumen bukan str menjadi fail-safe DEV-46.
5. Paritas strip login (Isu 2 handoff-g1fix, K-M5-34): `find_by_credentials` memangkas seperti `str.strip()` Python.
6. Sisa A4: uji DB yang gagal bila pagar DEV-46 `get_open_count` dicabut.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 1. G2D-1 (K-M5-31, DEV-55) | selesai. `crates/karat-meta/src/cache.rs` `FreshRead`: saat L1 miss stamp epoch `Meta` dicatat lebih dulu, lalu meta dimuat lewat transaksi baca baru di pool lepas (`karat_db::detached::pool`, read view terbentuk pada SELECT pertama sesudah stamp) dan disimpan hanya bila epoch tidak berubah selama memuat (`EpochMap::insert` memeriksa lagi); bila berubah, hasilnya untuk request itu saja. Transaksi request yang sudah menulis memuat lewat dirinya tanpa mengisi L1 (pola L5-02/M4-D17). Pemuatan bersarang (`is_table` dari dalam `load_meta`) memakai transaksi segar dan stamp yang sama, tanpa koneksi lepas kedua. `ctx.db` ditukar selama memuat dan selalu dipulihkan, juga lewat `Drop` bila future dibatalkan. Dipakai `get_meta_uncached` (jadi juga `get_meta`), `get_form_meta` (meta; `form::build` tetap lewat transaksi request karena memakai bacaan lepas sendiri), dan `is_table`. `crates/karat-core/src/tx.rs` tidak disentuh. Uji: `perm_two_appstate.rs` `g2d1_revoke_tidak_basi_dari_read_view_lama` (interleaving deterministik: kode lama gagal 3/3 "B 200 sesudah revoke (meta dari transaksi lama read=true)", kode baru lulus) dan `g2d1_revoke_serentak_di_bawah_beban` (dua AppState, empat task GET beban di B, grant/revoke bergantian lewat `permission_manager.update` di A; kode lama `G2D1_ITER=10` 9 dari 20 perubahan izin basi, 8 grant basi dan 1 revoke basi; kode baru `G2D1_ITER=10` 0 dari 20, bawaan 6 iterasi 0 dari 12 di biner sendiri dan lulus di `cargo test --workspace` ber-DB). Kedua kasus berjalan bergantian (`G2D1_LOCK`, baris Custom DocPerm sama) dan selalu memulihkan user/Custom DocPerm lewat teardown sesudah badan uji di task sendiri (sisa user uji membuat `perm_db` gagal). Unit `cache.rs`: `fresh_mode_memilih_sumber_bacaan`, `fresh_read_read_view_baru_dan_epoch_ganda` (DB: read view segar melihat commit lain, read view request tidak berubah, bersarang, epoch naik selama memuat ditolak, `has_writes`, `Drop`). Biaya NFR-2 di bawah | `c9b90c1`, `e0f57ec` (lihat Lingkungan) |
| 2a. G2E-1/G2E-2 kode (K-M5-32) | selesai. `crates/karat-doc/src/system_settings.rs` `check_value` = `cast_fieldtype("Check", v)` (`cint`) untuk `LDAP Settings.enabled` di `validate_user_pass_login` (`frappe.db.get_single_value` -> `database.py:get_single_value` `cast_fieldtype`); `crates/karat-doc/src/website_settings.rs` `check_value` untuk `Google Settings.enable` di `validate_google_settings` (`frappe.get_cached_value` -> dokumen Single `_fix_numeric_types`); `label_matches` meniru `model/document.py:_filter` (`parent_label` str berawalan `^` = `(label or "").startswith(v[1:])`, `utils/data.py:compare` `operator_map["^"]`; selain itu `label == v`) di `validate_top_bar_items`/`validate_footer_items`. Uji unit `check_single_di_cast` (kedua berkas) dan `parent_label_seperti_filter_document_get`. Pembaca `tabSingles` mentah lain diperiksa (`boot/keys.rs` Navbar `app_logo`, `file/private.rs` field Attach, `backlinks.rs` Link Single, `naming/amend.rs` Select, `boot/query.rs` sudah cast, `load.rs`/`karat-perm` `check.rs` lewat `fix_numeric_types`/dokumen; pemakai `SingleDoc::get_str` atas field Check tidak ada): kelas bug berhenti di dua berkas ini. Skenario OE: butir 2b | `108f7cf` |
| 2b. G2E-1/G2E-2 skenario OE (K-M5-32) | selesai. `write/file/settings_reset` langkah 14 `disable_user_pass_login` 1 + `login_with_email_link` 0 tanpa LDAP/Social Login Key: oracle 417 ValidationError "Please enable atleast one Social Login Key or LDAP or Login With Email Link before disabling username/password based login." (`LDAP Settings.enabled` '0' di-cast 0), pemulihan ikut mengembalikan `disable_user_pass_login` 0 dan `login_with_email_link` 1 (nilai snapshot). `write/www/login_footer_topbar` langkah 4-7: `parent_label` "^Pro"/"^Men" cocok startswith (200), "^Menu" tidak cocok label "^Menu" (417 "^Menu does not exist in row 2"), "^Ber" cocok induk ber-URL (417 "cannot have both URL and child items"), `enable_google_indexing` 1 tanpa Google Settings aktif (417 "Enable Google API in Google Settings."); pemulihan ikut `enable_google_indexing` 0. OE `g1` (lihat Lingkungan): self-check kedua skenario lulus (16 dan 9 langkah PASS); OE vs Karat pribadi biner HEAD `3655fed` lulus; biner yang sama dengan hunk kode `108f7cf` dibalik di worktree gagal di langkah baru (settings_reset 14 [417/200] + dbdiff, login_footer_topbar 4 [200/417], 5 [417/200], 6 pesan beda, 7 [417/200] + dbdiff). Catatan: dengan `SANDBOX_SOCKETIO_PORT` OE menulis `socketio_port` itu ke `common_site_config.json`, jadi langkah 2 `GET /login` (`window.socketio_port`) beda dari Karat (9000); OE untuk skenario ini dinyalakan tanpa port socket.io | `5f3ea10` |
| 3. G2D-2/G2D-3 (K-M5-33, DEV-45 diperluas) | selesai (kode, `read/perm/mask_filter`); skenario OE `write/perm/mask_sort_field` butir 3b. `crates/karat-db/src/query/order.rs`: `order_field_masked` meniru resolusi nama `clause_field` (alias select tanpa beda huruf besar/kecil, `` `tabX`.`f` ``, child/`link.f` termasuk field link di tabel utama, field tabel utama); `apply_order_by` mengganti setiap deklarasi ber-mask di tempatnya dengan `creation desc` (sekali, `unmasked_default_order`) tanpa 403, deklarasi lain tetap divalidasi; `apply_default_order_by` mengganti kolom `sort_field` ber-mask (termasuk dari Property Setter) dengan cara yang sama. Karena `search_widget` meneruskan `idx desc, <get_order_by>, name asc` sebagai `order_by`, `search_link` otomatis memakai urutan upstream untuk DocType tanpa `sort_field` (`_relevance desc` tetap); `widget.rs`/`pyfn.rs` tidak diubah. Field ber-mask yang tidak lolos `_get_filterable_fields` tetap 403 lewat jalur upstream (`masked_in(.., filterable_only)`). `crates/karat-db/src/query/engine.rs:reject_masked_distinct`: `SELECT DISTINCT` yang memuat kolom ber-mask -> `PermissionError` seperti GROUP BY. Uji unit `order_by_bermask_diganti_creation_desc_g2d3`, `sort_field_meta_bermask_diganti_g2d3`, `distinct_bermask_ditolak_g2d2` (ketiganya gagal bila `order_field_masked`/cek `sort_field`/`reject_masked_distinct` dimatikan di worktree, lulus sesudahnya; 96 uji `query::` lulus). `read/perm/mask_filter`: empat langkah ORDER BY tetap ber-`deviation: DEV-45` dengan nama baru (oracle urutan nilai, Karat 200 `creation desc`), ditambah ORDER BY campuran `kind asc, masked_note asc` (seed ktt-028/043/004/019, urutan nilai berlawanan dengan urutan `creation`) dan `reportview.get distinct=1` atas `masked_note` (oracle dua baris `XXXXXXXX`, Karat 403) ber-DEV-45, kontrol DISTINCT `kind` dan user_sysmgr DISTINCT `masked_note`. Self-check oracle hidup `--only-exact read/perm/mask_filter` 30 PASS (counter 95 entri tetap); oracle vs Karat pribadi `read/perm/mask`, `mask_alias`, `mask_filter`: 3 lulus, 17 PASS, 31 DEV, 0 FAIL | `2e84fc5` |
| 3b. G2D-3 skenario OE `write/perm/mask_sort_field` (K-M5-33) | selesai. Draf pendahulu memakai ktt-001/002/004/005, yang urutan `masked_note asc` = nama = `creation asc` dan `masked_note desc` = `creation desc`, sehingga langkah ber-DEV tidak membedakan apa pun (OE vs Karat: hanya langkah 3 DEV); `search_link` `page_length` 9 memuat semua kecocokan dan `search_widget` mengurutkan ulang menurut nama (`relevance_sorter`), jadi urutan tidak terlihat. Diganti: filter ktt-001..004 (empat urutan berbeda: `posting_dt asc` 003,004,001,002; `masked_note asc` 001,002,004,003; `masked_note desc` 003,004,002,001; `creation desc` 004,003,002,001), `search_link` halaman 3 baris (oracle 001,007,009 = NULL lebih dulu; Karat 007,008,009) dan `keep_order=1` (oracle 001,007,009,002; Karat 009,008,007,006). `frappe.client.get_list` dan `/api/v2/document` tanpa `order_by` menjadi kontrol tegas: upstream meneruskan `order_by=None` dan `frappe/database/query.py:Engine.get_query` hanya memanggil `apply_order_by` bila `order_by` truthy (bukan sentinel `DefaultOrderBy`), jadi `sort_field` tidak dipakai di sana (probe OE tanpa Property Setter: urutan nama di kedua sisi, bukan `posting_dt`). Teks DEV-45 diselaraskan. Self-check OE 15 langkah + dbdiff isi/skema PASS; OE vs Karat HEAD lulus 13 PASS 4 DEV (langkah 3, 7, 8, 9 ber-DEV-45 dengan beda yang dijelaskan di atas). Biner dengan hunk `2e84fc5` dibalik: langkah 6 `search_link` [200/403] FAIL, langkah 7-9 403 (DEV), langkah 3 identik dengan oracle (urutan `masked_note` bocor). Langkah ber-DEV tidak menegaskan sisi Karat (harness tidak punya asersi satu sisi); perilaku Karat dijaga uji unit `order_by_bermask_diganti_creation_desc_g2d3` dan `sort_field_meta_bermask_diganti_g2d3` | `a7c839f` |
| 4. G2C-1 (K-M5-34 opsi a, DEV-46) | selesai (kode, DEV-46); langkah OE `write/timeline/follow` butir 4b. `crates/karat-desk/src/timeline/follow.rs:unfollow_target`: `unfollow_document` (tanpa anotasi upstream, `desk/form/document_follow.py:82-100`) hanya meneruskan `doctype` str dan `doc_name` str, atau angka bulat (int, `bool` sebagai 0/1, float tanpa pecahan) untuk DocType autoincrement menurut `karat_doc::naming::name_comparable` (`numeric_doc_name`); selain itu `false` tanpa query, tanpa hapus, dengan `tracing::warn!` "DEV-46". Sebelumnya `arg_text` mengubah argumen menjadi teks (jawaban sama `false`, tetapi beda dengan upstream tidak terdaftar; komentar `arg_text` diperbaiki). Uji unit `timeline::follow::tests::doc_name_numerik_dev46`. Karat pribadi: `{0,"x"}`, `{KT Timeline,0}`, `{KT Timeline,["like","%"]}` -> `false` dengan warn DEV-46, `{KT AutoInc,1}` -> `false` tanpa warn (tidak di-follow). DEV-46 diberi paragraf G2C-1 | `627765e` |
| 4b. G2C-1 langkah OE `write/timeline/follow` (DEV-46) | selesai. Langkah 18 `unfollow_document` `doctype: 0` (JSON int) atas dokumen yang diikuti user_follow: oracle meneruskan 0 ke filter `ref_doctype` (`desk/form/document_follow.py:unfollow_document` -> `frappe.get_all` filter), MariaDB membandingkan kolom teks secara numerik ('KT Simple' = 0), jadi Document Follow terhapus dan jawaban `true` + toast "Un-following document <n>"; Karat `false` tanpa query (`tracing::warn!` DEV-46), Document Follow tetap. Langkah 19 `unfollow_document` str menyamakan DB kedua sisi sebelum dokumen dihapus (oracle `false`, Karat `true` + toast); keduanya ber-`deviation: DEV-46`. Self-check OE 22 langkah PASS; OE vs Karat HEAD lulus 20 PASS 2 DEV (beda persis seperti di atas, dbdiff lulus). Jawaban Karat sebelum `627765e` sama (`false`, lewat `arg_text`), jadi langkah ini mendokumentasikan DEV-46 dan tidak membedakan kode lama/baru; pembeda kode adalah uji unit `timeline::follow::tests::doc_name_numerik_dev46` | `a1f5e80` |
| 5. Paritas strip login (Isu 2 handoff-g1fix, K-M5-34) | selesai. `crates/karat-auth/src/user.rs:find_by_credentials` memakai `karat_core::pystr::py_strip` (`str.strip()` Python, termasuk U+001C-U+001F) menggantikan `str::trim` (`frappe/core/doctype/user/user.py:User.find_by_credentials` `user_name.strip()`). Uji DB `user::tests::db::find_by_credentials_strip_python` (`administrator\x1c`, `\x1dadministrator`, `\x1eAdministrator\x1f`, `\x1c\x1dADMINISTRATOR\x1e\x1f`, spasi + NEL menemukan Administrator dengan sandi salah tanpa tulis; U+200B tetap tidak ditemukan): gagal bila `py_strip` dikembalikan ke `trim` (dicoba di worktree), lulus sesudahnya. Bukti OE: lihat butir 5b | `94032ea` |
| 5b. Bukti OE strip login (K-M5-34) | selesai. Probe 16 kasus `POST /api/method/login` form `usr`/`pwd` (pola tabel "Verifikasi find_by_credentials" handoff-g1fix) ke OE `g1` dan Karat pribadi biner HEAD `3655fed`: semua status dan pesan sama (bagian "Verifikasi strip login" di bawah). Beda Isu 2 handoff-g1fix (`administrator` berpinggiran U+001C-U+001F: OE 200, Karat 401) hilang: kini 200 di kedua sisi. Login gagal menulis `LoginAttemptTracker`/Activity Log, jadi tidak dijadikan skenario oracle hidup; skenario `auth/` baru bukan path G2-fix (tidak ditambah) | `fe15583` |
| 6. Sisa A4 (R0A-3 "Sisa", K-M5-30) | selesai. Uji DB `crates/karat-desk/tests/misc_db.rs:get_open_count_nama_int_dev46`: `frappe.desk.notifications.get_open_count` KT Simple dengan `name` int `734190277` (baris `734190277q` disisipkan di transaksi uji yang di-rollback) menjawab `DoesNotExistError`; nama teks `734190277q` menghitung tautan (PermBridge terpasang untuk form meta). Dicoba di worktree: pagar `name_comparable` di `misc/notifications.rs:linked_document_counts` dimatikan -> uji gagal (int cocok numerik dengan `734190277q`), dipulihkan -> lulus. Tanpa perubahan perilaku | `a741b48` |
| 7. Uji DB karat-meta gagal palsu di `cargo test --workspace` | selesai. `cache::tests::db::get_form_meta_menyimpan_entri_bersama` gagal sekali ("form disimpan", `crates/karat-meta/src/cache.rs`) di run workspace HEAD `70f6565`, lulus 6/6 sendiri dan satu biner. Akar: hub cache tiap `Sites::new` menyambung bus invalidasi di task latar dan `karat_db::cache::bus::run` menaikkan epoch `All` saat langganan pertama tersambung; di bawah beban sambungan itu jatuh di tengah pemuatan pertama, sehingga `EpochMap::insert` (pemeriksaan epoch ganda G2D-1) dengan benar menolak simpan L1. Perilaku produk benar (sekali miss saat start); uji kini menunggu bus tersambung dulu (`tunggu_bus_tersambung`, batas 10 detik) di kedua uji DB `cache.rs` (juga `fresh_read_read_view_baru_dan_epoch_ganda`, yang menegaskan stamp). Asersi tidak dilonggarkan | `51bf546` |
| Cek akhir (worktree `target/wt-g2fix` di HEAD `70f6565`, 16 Des 2026 09.40-09.55 WIB) | `cargo clippy --workspace --all-targets -- -D warnings` bersih; `cargo deny check` "advisories ok, bans ok, licenses ok, sources ok". `cargo fmt --check` gagal hanya di `crates/karat-desk/src/rest/mod.rs:264` (`CONTROLLER_ATTRS`, S16 `6847edc`). `cargo test --workspace --no-fail-fast` (`KARAT_TEST_SITES` DB `karat_m5g21` dipulihkan ke pristine sebelum run, `KARAT_TEST_REDIS` 6320, Karat/worker pribadi dimatikan): 95 biner, 5 target gagal: `karat-cli --test oracle_methods` (`registri_sama_dengan_karat_serve`: urutan `register` kini memuat `karat_jobs::manifest`, S20), `karat-cli --test stub_registry` (`registri_dan_kode_sinkron_dua_arah`: komentar `STUB S-AUTH-13`, `S-DOC-08`, `S-DOC-12`, `S-DOC-15`, `S-HTTP-02` di berkas S17/S19 di luar kolom Lokasi), `karat-doc --test d4_paths` (`comment_bertindak`, `controller_internal_onload`: Comment Ported S19), `karat-meta --test dbutil_db` (`dbutil_sama_dengan_oracle`: `System Settings.modified` dan urutan baris `enable_scheduler` diubah uji S20 `karat-cli/tests/dev_smoke.rs` yang menjalankan `karat scheduler disable` lebih dulu di DB yang sama; lulus terhadap DB yang baru dipulihkan) dan `karat-meta --lib` (butir 7, diperbaiki). Tidak ada kegagalan di uji milik G2-fix lain (`perm_two_appstate` `g2d1_*`, `query::order`, `system_settings`, `website_settings`, `timeline::follow`, `user::tests::db`, `misc_db`). OE vs Karat luas (`--only read/ auth/ www/ write/perm/ write/timeline/ write/www/ write/file/`, 390 skenario, biner HEAD `3655fed`): 370 lulus; 20 gagal semuanya di luar G2-fix: OE tanpa nginx dan tanpa `socketio_port` (`read/file/node_modules`, `private_serve`, `traversal`, `read/rest_v1/routing`, `read/rest_v2/routing`, `www/assets`, `www/desk_boot`, `www/login`, `www/not_found`, `www/redirects`, `www/website_user_pages`, `www/update_password_guest`, `write/file/upload_admin` handshake socket.io), skenario tahap lain yang belum ada di biner itu (`read/auth/update_password_guest`, `write/auth/update_password_old` S18 belum di-commit, `read/filter_shape/between_non_ascii` `b90992e`, `write/timeline/comment_image`/`comment_mention`/`like` S19), dan `read/customize/meta_merged` langkah 3 (S16, menunggu P1) | `51bf546` |

### Lanjutan sesudah sesi terputus (catatan orchestrator, 16 Des 2026 09.30 WIB)

Sesi orchestrator berakhir ±00.14 WIB 16 Des, jadi agen G2-fix terputus sesudah commit `627765e` (G2C-1). Agen
lanjutan memulai dari bagian ini. Perubahan belum di-commit di working tree utama berikut adalah milik pendahulumu
(G2-fix), bukan pihak lain: `scenarios/write/file/settings_reset.yaml`, `scenarios/write/www/login_footer_topbar.yaml`
(butir 2b), `scenarios/write/timeline/follow.yaml` (butir 4b), dan berkas baru `scenarios/write/perm/mask_sort_field.yaml`
(butir 3b). Periksa isinya, selesaikan bukti OE (self-check, lalu OE vs Karat pribadi), commit per butir, lalu cek akhir,
daftar skenario reset untuk jendela G3, dan pembersihan. Sisa lingkungan pendahulu: worktree `target/wt-g2fix`, DB
`karat_m5g21` dan `karat_m5g21_pristine`; tidak ada proses, container OE, atau penahan res-lock yang hidup. Oracle hidup
tidak tersentuh (`verify-v5` 0). Keputusan user 16 Des (K-M5-39..42, `docs/m5/decisions.md`) tidak mengubah butir G2-fix.

### Verifikasi strip login

Upstream `frappe/core/doctype/user/user.py:User.find_by_credentials` (`user_name.strip()`, `lower()`); Karat
`crates/karat-auth/src/user.rs:find_by_credentials` lewat `karat_core::pystr::py_strip` sejak `94032ea`. Probe 16 Des 2026
09.35 WIB (`login_strip.py` di scratch tahap; OE `karat_m5g21_oe` dari snapshot v5, Karat `karat_m5g21`):

| Kasus | OE | Karat |
| --- | --- | --- |
| U+001C di depan / U+001F di belakang email `user_limited` | 200 | 200 |
| `administrator\x1c`, `administrator\x1d`, `\x1eadministrator`, `\x1fAdministrator`, `\x1c\x1dADMINISTRATOR\x1e\x1f` (sandi benar) | 200 | 200 (sebelumnya 401) |
| `administrator\x1c` sandi salah | 401 | 401 |
| `administrator` + NEL, NBSP di depan, + U+3000; `ADMINISTRATOR` | 200 | 200 |
| `administrator` + U+200B, U+180E di depan, `adminiſtrator`, `ADMİNİSTRATOR` | 401 | 401 |

### Biaya NFR-2 G2D-1

Hanya L1 miss (sesudah invalidasi atau TTL 600 detik) yang membayar: satu koneksi pool lepas (paling banyak 4 per site
per proses, sudah ada sejak M3-D5) dengan BEGIN dan ROLLBACK di sekitar query meta yang sama. Hit L1 tidak berubah.
Pengukuran (build debug, DB `karat_m5g21`, transaksi request dengan read view terbuka, 40 sampel per DocType sesudah 3
pemanasan; `loader::load_meta` lewat transaksi request = jalur lama, `get_meta_uncached` = jalur baru):

| DocType | Lama median | Baru median | Selisih |
| --- | --- | --- | --- |
| KT Series | 11,174 ms | 12,250 ms | +1,076 ms |
| User | 25,881 ms | 27,035 ms | +1,154 ms |
| DocType | 14,745 ms | 15,227 ms | +0,482 ms |
| KT Types | 13,383 ms | 13,836 ms | +0,453 ms |

Pemuatan meta dingin yang serentak kini antre di pool lepas (4 koneksi) alih-alih memakai koneksi transaksi request
masing-masing. Tidak ada tunggu melingkar: cakupan segar tidak pernah meminta koneksi lepas kedua (`load_meta` hanya
membaca lewat `ctx.db`), dan `form::build` sengaja di luar cakupan. Bench release (`scripts/bench.sh`) tidak dijalankan
G2-fix; G3 mengukur ulang NFR-2.

### Pola untuk S17 (cache user/role) dan S18 (acceptance 2)

K-M5-31/K-M5-35. Race G2D-1 berlaku untuk setiap cache per proses yang diisi dari DB lalu dibuang lintas proses
sesudah commit: request yang read view-nya mendahului commit proses lain, lalu mengisi cache sesudah pesan
invalidasinya tiba, menyimpan nilai basi di bawah stamp yang sudah baru. Pola G2-fix (`crates/karat-meta/src/cache.rs`,
komentar blok "Pemuatan segar untuk L1"):

1. Ambil stamp epoch jenis cache itu **sebelum** memuat.
2. Bila transaksi request belum menulis (`!ctx.db.has_writes()`), muat lewat transaksi baru di
   `karat_db::detached::pool(&ctx.site)` (`karat_core::Tx::new(pool)`, tukar ke `ctx.db` selama memuat, rollback dan
   pulihkan sesudahnya, juga di `Drop`); bila sudah menulis, muat lewat transaksi request dan jangan isi cache.
3. Simpan dengan `EpochMap::insert(epochs, stamp, ..)`, yang menolak nilai bila epoch berubah sejak stamp.
4. Jangan meminta koneksi lepas kedua di dalam cakupan (pool lepas berbatas 4).

`FreshRead` sendiri `pub(crate)` di `karat-meta` dan memakai epoch `Meta`. Cache user/role S17 ada di crate lain; S17
bisa meniru pola di atas (sekitar 60 baris) atau meminta ORCH memindah helper generik ke `karat-db`/`karat-core` (bukan
path G2-fix; `tx.rs` milik S21). S18: kasus revoke serentak sudah ada di `perm_two_appstate.rs` (`g2d1_*`, bawaan 6
iterasi sekitar 20 detik, `G2D1_ITER=N`); spec acceptance 2 bisa memakai skenario yang sama (grant/revoke Custom DocPerm
`KT Series` lewat `permission_manager.update` di proses A selama beban GET di proses B, cek status 1 detik sesudah tiap
perubahan).

## Skenario untuk jendela G3

Skenario G2-fix yang menulis (tidak pernah ke oracle hidup di luar jendela): `write/file/settings_reset` (reset),
`write/www/login_footer_topbar` (reset), `write/perm/mask_sort_field` (reset, `ddl: true`, Property Setter), dan
`write/timeline/follow` (shared, dokumen `e2e-` bernama hash, job `delete_dynamic_links`). `read/perm/mask_filter`,
`mask`, `mask_alias` baca saja (sudah self-check oracle hidup). Prosedur di jendela G3 (sesudah pemulihan oracle):

1. `DIFFTEST_RESTORE=all DIFFTEST_RESET=all scripts/difftest.sh --self-check --only-exact write/file/settings_reset
   --only-exact write/www/login_footer_topbar --only-exact write/timeline/follow --only-exact write/perm/mask_sort_field`
   (harapan 4 lulus, 61 PASS, 0 DEV).
2. Oracle vs Karat dengan worker Karat (`KARAT_JOBS_BACKEND=redis` bawaan) dan argumen yang sama tanpa `--self-check`
   (harapan 4 lulus, 6 DEV: `mask_sort_field` langkah 3, 7, 8, 9 DEV-45; `follow` langkah 18, 19 DEV-46). Ulangi
   `--repeat 3` bersama gerbang flake.
3. Penjaga counter sesudahnya tetap (skenario hanya menulis Single System Settings/Website Settings, Property Setter yang
   dihapus lagi, dan dokumen `e2e-` yang dihapus; Deleted Document ditangkap dbdiff).

Perkiraan jendela: self-check ±70 detik, oracle vs Karat ±35 detik per putaran (OE 16 Des), jadi ±5 menit termasuk
pemulihan dan `--repeat 3`. Catatan OE: dengan `SANDBOX_SOCKETIO_PORT` OE menulis `socketio_port` ke
`common_site_config.json`, sehingga langkah 2 `login_footer_topbar` (`window.socketio_port` di `/login`) beda dari Karat
(9000); oracle hidup memakai 9000. Uji Rust G2D-1 (`perm_two_appstate` `g2d1_*`, bawaan 6 iterasi ±20 detik) dan NFR-2
diukur ulang G3.

## Isu terbuka

1. Langkah ber-`deviation` tidak menegaskan sisi Karat: bila Karat kembali membocorkan urutan `sort_field` ber-mask,
   langkah 3 `mask_sort_field` menjadi identik dengan oracle dan tetap PASS. Penjaganya uji unit
   `order_by_bermask_diganti_creation_desc_g2d3` dan `sort_field_meta_bermask_diganti_g2d3`. Usul ke pemilik harness
   (G2-fix-c/M7): asersi satu sisi untuk langkah DEV (mis. `karat_expect`).
2. Permintaan ke S16: `cargo fmt` `crates/karat-desk/src/rest/mod.rs:264` (`CONTROLLER_ATTRS`).
3. Permintaan ke S20: `karat-cli/tests/dev_smoke.rs` menjalankan `karat scheduler disable` di DB uji bersama tanpa
   memulihkan baris `tabSingles` System Settings (`modified`, urutan baris), sehingga `karat-meta --test dbutil_db`
   yang berjalan sesudahnya di `cargo test --workspace` gagal. Juga `oracle_methods` `registri_sama_dengan_karat_serve`
   (urutan `register` `karat_jobs::manifest`).
4. Permintaan ke S17/S19: baris Lokasi `docs/stubs.md` untuk komentar `STUB S-AUTH-13`, `S-DOC-08`, `S-DOC-12`,
   `S-DOC-15`, `S-HTTP-02`; `karat-doc/tests/d4_paths.rs` `comment_bertindak`/`controller_internal_onload` sesudah
   Comment Ported.
5. Kelas race G2D-1 di `karat_db::singles::get` (L1 Single) dan cache user/role (S17) tetap seperti bagian Registri.

## Antarmuka nyata

- `karat_meta::get_meta_uncached`, `get_meta`, `get_form_meta`, `is_table`: signature tidak berubah. Perilaku baru: pada L1
  miss query meta tidak lagi tercatat di transaksi request (`ctx.db.query_count()`, perekam `TxEvent`) bila transaksi
  itu belum menulis; query itu berjalan di transaksi segar pool lepas.
- `crates/karat-meta/src/cache.rs`: `FreshRead`, `Fill` (`pub(crate)`), tidak masuk kontrak `interfaces.md`.
- Mesin query (`karat_db::query`, K-M5-33): untuk session user tanpa izin `mask`, ORDER BY atas field ber-mask tidak lagi
  403 (deklarasinya menjadi `creation desc`), `sort_field` meta ber-mask tidak dipakai untuk urutan bawaan, dan
  `distinct` dengan kolom ber-mask menjadi `PermissionError`. Signature tidak berubah.

## Registri

- `docs/deviations.md`: DEV-55 baru (K-M5-31); DEV-46 ditambah `unfollow_document` (G2C-1); DEV-45 diperluas (K-M5-33: DISTINCT 403, ORDER BY diganti
  `creation desc`, kode/uji/skenario; teks `write/perm/mask_sort_field` diselaraskan `a7c839f`: `frappe.client.get_list`
  dan `/api/v2/document` tanpa `order_by` kontrol tegas).
- Skenario diubah/ditambah G2-fix: `read/perm/mask_filter` (`2e84fc5`), `write/file/settings_reset`,
  `write/www/login_footer_topbar` (`5f3ea10`), `write/perm/mask_sort_field` baru (`a7c839f`), `write/timeline/follow`
  (`a1f5e80`).
- `docs/stubs.md`: tidak berubah.
- Pembaca lain dengan kelas race G2D-1 yang bukan path G2-fix: `karat_db::singles::get` (L1 Single tanpa TTL diisi
  lewat transaksi request bila belum menulis) dan cache user/role (S17). Dicatat untuk ORCH; tidak diubah.

## Lingkungan

- Worktree build `target/wt-g2fix` (detached, symlink `var -> ../../var`) dan target `target/wt-g2fix-target`; berkas
  milik G2-fix disalin dari working tree utama dengan skrip scratch (hanya untuk build dan uji).
- DB pribadi `karat_m5g21` (`KARAT_DB=karat_m5g21 KARAT_SITES_DIR=var/sites-karat_m5g21 scripts/karat-env.sh`). Sisa
  user uji `g2dsm*`/`g2dtg*` dari run kode lama yang panik dihapus manual dari DB pribadi (bukan oracle) sebelum teardown
  panic-safe ditambahkan.
- Insiden 15 Des 2026 ±23.05 WIB: commit `c9b90c1` mengambil `crates/karat-meta/src/lib.rs` utuh dari working tree,
  termasuk hunk S20 yang belum di-commit (`register(reg)` memanggil `user_settings::register`, yang masih di working
  tree S20), sehingga HEAD `c9b90c1` dan `c703cc8` (S19) tidak terkompilasi (`karat-meta` E0425). `e0f57ec` memulihkan
  baris itu lewat `--patch` (hunk S20 tetap di working tree). Sesudahnya semua berkas bersama G2-fix di-commit lewat
  `--patch` yang dibangun dari HEAD.
- Sesi lanjutan 16 Des 2026 09.17-09.58 WIB (sesudah sesi pendahulu terputus): worktree `target/wt-g2fix` dibuat ulang di
  HEAD (`git worktree remove --force` lalu `add --detach`; isinya hanya salinan berkas yang sudah di-commit), biner debug
  disalin ke scratch tahap. DB `karat_m5g21` dipulihkan ke `karat_m5g21_pristine` (`ensure_pristine_db` cocok
  `pristine-v5.sums`). Karat pribadi `serve` 127.0.0.1:19521 dan `karat worker` (`ALLOW_KARAT_DEV=1`) untuk DB itu.
- OE `SANDBOX_STAGE=g1` (regex `oracle-sandbox.sh` belum menerima nama tahap `G<n>-fix`; G2-fix-b memakai `g2`),
  `SANDBOX_DB=karat_m5g21_oe`, port 19795/19895 (serve pertama dengan socket.io 19995, lalu `down` dan `serve` ulang
  tanpa socket.io karena `socketio_port`, butir 2b), worker OE, detak tiap 4 menit; slot `oe` 1 lewat `serve`, dilepas
  `down`. Tidak ada request ke oracle hidup di sesi ini (counter dan seed tidak tersentuh).
- Pembersihan selesai 09.58 WIB: OE `down --drop` (DB `karat_m5g21_oe` dan user-nya dihapus, `target/oe/g1` hilang),
  Karat/worker pribadi dan loop detak dimatikan, kunci Redis `karat_m5g21|*` di-flush (13 kunci), DB `karat_m5g21` dan
  `karat_m5g21_pristine` serta user `karat_m5g21@'%'`/`@'10.0.2.1'` di-DROP, `var/sites-karat_m5g21` dihapus, worktree
  `target/wt-g2fix` dilepas dan `target/wt-g2fix-target` (13 GB) dihapus, salinan biner dan dump respons di scratch
  dihapus (sisa scratch ±8 MB log, pesan commit, dan skrip probe). Tidak ada proses, port 19521/19526/19795/19895/19995,
  slot `res-lock`, atau container milik tahap yang tersisa (slot `oe` yang masih dipegang milik S18 dan S19).
