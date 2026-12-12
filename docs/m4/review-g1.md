# Review G1 (M4-D20): catatan lengkap

Review adversarial satu putaran per lensa atas HEAD `b0e9e4e` (sesudah gerbang G1, fixture v4), dijalankan
11 Des 2026. Empat lensa (A kontrak dan alat, B harness, C website minimum, D boot parsial dan izin Desk), masing-masing
dengan daftar periksa ≤ 15 butir dari orchestrator. Setiap temuan diverifikasi skeptis oleh agen verifikasi (baca saja
ke oracle, atau ke Karat pribadi `karat_m4rNN` port `186NN`) dan diberi putusan CONFIRMED, PLAUSIBLE, atau REJECTED.
Pemilahan memakai aturan K32: jalur Desk user biasa atau keamanan masuk M4; masukan eksotis yang sudah fail-closed
masuk M7. Catatan ini ditulis tahap G1-fix dari data review yang diserahkan orchestrator; status perbaikan G1-fix ada
di bagian 5.

## 1. Ringkasan

- Daftar periksa: 58 butir (A 14, B 15, C 15, D 14), **semuanya checked**. Tidak ada butir unchecked yang dibawa ke
  daftar periksa G2 (M4-D20); catatan tanpa temuan yang layak diperiksa ulang di G2 ada di bagian 6.
- Temuan: 26. Putusan: 25 CONFIRMED, 0 PLAUSIBLE, 1 REJECTED (A-6).
- Severity: 2 major (B-1, B-2; keduanya harness lulus palsu), 24 minor. **Tidak ada blocker** (acceptance atau
  keamanan), jadi gelombang 2 tidak terblokir.
- Milestone: 20 M4, 6 M7 (B-8, C-1, C-2, C-3, C-4, C-6).
- Perutean:
  - **G1-fix (gelombang 2, paralel)**: A-1, A-2, A-3, A-4, A-7, A-8, B-1, B-2, B-3, B-4, B-5, B-6, B-7, B-9, C-5, D-1,
    D-2 (17 temuan; A-3 dan D-1 adalah temuan yang sama dari dua lensa).
  - **Tahap gelombang 2 lain**: A-5 → S10 (sudah diperbaiki `5000383`), D-3 → S6b, hunk `desk-user-perm.spec.ts`
    B-9 → S8.
  - **M7 hardening**: B-8, C-1, C-2, C-3, C-4, C-6 (pemilik data review G1-fix, tetapi milestone M7; dicatat saja,
    orchestrator memasukkannya ke prompt tahap terkait). C-4 butuh verifikasi tulis (counter rate-limit Redis oracle),
    yang hanya boleh di jendela gerbang G2. C-6 bisa diambil S14 bersama baris Tetap + jangkar.
  - **Ditolak**: A-6.

## 2. Daftar periksa per lensa

Semua butir berstatus **checked**. Kolom "Temuan" merujuk bagian 3.

### Lensa A: kontrak dan alat (S1, bootstrap, integrasi registri G1)

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| A1 | `AfterRollback::Fs` di semua jalur gagal, `AfterCommit::Fs` hanya sesudah commit sukses; semantik `FsUndo` setara `file.py:on_rollback` 328-360 | Antrean FIFO seperti `CallbackManager.popleft`; commit DB gagal ditangani (`Tx::commit_and_chain` → `on_rollback`, `sync_database` → `run_ready_in`); jalur error bertipe, early return, uncaught, `handle_exception` gagal semuanya lewat `rollback()`. Remove/Restore/Move setara. Celah: panic (A-5) dan path di luar site (A-6). Belum ada uji untuk commit gagal, Move lintas filesystem, dan panic | A-5, A-6 |
| A2 | `Ctx::flush_after_commit` di titik commit yang benar, tanpa eksekusi ganda, tanpa ubah perilaku M3 | Hanya dipanggil di uji `bridge.rs`; `CommitFlush` no-op; diff `pipeline.rs` sejak `988e013` hanya S7; perilaku M3 tetap | - |
| A3 | `RealtimeSink`/`DiscardSink`/slot registry: tanpa publish sebelum commit, sekali pasang, Send+Sync | Slot sekali pasang (`DuplicateRealtimeSink`); produsen produksi hanya `lifecycle.rs` (M3, `AfterCommit::Realtime`); tidak ada publish sebelum commit | - |
| A4 | Pemecahan `hooks.rs` (`7627a50`) setara; hook tak dikenal tetap D-4 | Tabel dispatch identik; probe 17 DocType oracle vs Karat sama; Notification Settings, Event, Contact, File fail-closed | - |
| A5 | `shadow::json_handler` (K32 L1a-3) di semua jalur tulis | v1 POST/PUT 500 HTML tanpa tulis; v2, `client.insert`, `insert_many`, `savedocs` 200 sesuai source upstream | - |
| A6 | `stub_registry` aturan 5, parse header, validasi Kelas, `KARAT_STUB_GATE=M4` | 9 uji lulus; gate M4 melaporkan 26 baris sesuai hitungan ADR; spot-check 15 baris dan 4 penanda kode sesuai | - |
| A7 | `scripts/commit-own.sh`: kepemilikan, CAS, penolakan atribusi (uji di repo scratch) | `./`, `..`, `git mv` lintas pemilik, spasi, symlink aman; CAS teruji. Dua bypass | A-1, A-2 |
| A8 | Dependency gelombang 1: fitur minimal, `docs/deps.md` lengkap dengan lisensi, `cargo deny` bersih | 28 crate baru semuanya tercatat; tanpa rayon; deny ok. Lisensi beberapa crate salah tulis | A-8 |
| A9 | Tanpa `unwrap`/`expect`/`unsafe` di luar test, tanpa TODO tanpa issue, respons hardcode terdaftar | Bersih; rekaman `custom_icons` terdaftar di S-BOOT-22/S-BOOT-01 | - |
| A10 | Registri baris yang disentuh gelombang 1 dan G1 sinkron dengan kode dan plan 4 | Sinkron dua arah; "Dihapus di" sesuai plan. S-HTTP-23 di luar alokasi | A-7 |
| A11 | DEV-31, DEV-32, pemakaian ulang DEV-23 | DEV-31 cocok; DEV-32 tidak menyebut beda status `/404` tercache; DEV-23 langkah 1064 tak terjangkau di v4. DEV-40 belum ada di HEAD review (masuk tahap Persiapan `fc76cd4`) | A-4, A-3 |
| A12 | `docs/upstream-map.md` baris gabungan G1 (`060f712`) | 23 baris: path Karat ada, fungsi upstream ada | - |
| A13 | `decisions.md` salinan plan bagian 2 | M4-D*, U*, tabel 4.2 dan bagian 6 identik byte demi byte. K-G1-* belum ada di HEAD review (masuk `903d655`) | - |
| A14 | Uji integrasi DB gelombang 1 membandingkan golden oracle v4 | `boot_db`, `nav_db`, `sidebar_db`, `misc_db`, `perm_db`, `query_db`, `dbutil_db`, `meta_helpers_oracle` lulus dan tidak dilewati; filter `query_db` tidak menyembunyikan beda | A-3 |

### Lensa B: harness (S2, S3, S4, `ci.sh`)

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| B1 | Normalizer baru (HTTPDATE, ETag nginx, `traceback_html`, batas rekursi H6) tidak menyamarkan beda | ETag hanya `/files/` dan `/private/files/`, ukuran tetap dibandingkan; drift HTTPDATE dibatasi; uji negatif ada (`runner.rs:3827`). Cakupan ETag memakai path templat belum dirender | B-8 |
| B2 | `fs_check` dan `fsdiff` | Kedua sisi dibandingkan; `check_rel_path` menolak `..`, absolut, kutip, kontrol; symlink tidak ditolak tetapi hanya sha256 yang terbaca (dampak rendah) | - |
| B3 | `multipart.rs` setara browser, diurai Werkzeug oracle | Diuji dengan Werkzeug 3.1.9 di container (offline): sama dengan browser. Nilai field ber-LF tidak dinormalisasi ke CRLF (tanpa skenario terdampak). Self-test tanpa asersi positif | B-3 |
| B4 | `logattr` H5 | Mode tegas menggagalkan; laporan di bawah gerbang. `LogTail` per skenario tidak mengatribusikan baris D-4 di antara skenario (rancangan) | - |
| B5 | Penjaga counter dan daftar tolak `--check` | 19 DocType cocok dengan query DB oracle. Penjaga Rust tanpa Dashboard Settings; 21 skenario legacy tidak ditolak saat run | B-4, B-5 |
| B6 | Kunci oracle | Tanpa deadlock atau kunci basi permanen; penulis bisa kelaparan tetapi dibatasi 600 dtk | - |
| B7 | `restore_oracle`, `kill_idle_trx`, `reset_oracle_files`, `verify_files`, `check_files_tar` | Idempoten; berkas ekstra terhapus; `kill_idle_trx` memfilter DB (bukan user), dapat diterima karena MDL; manifest hanya `-type f` | - |
| B8 | `scripts/ci.sh` set -e, ketegasan per milestone, `finalize_oracle`, tahap tidak terlewat diam | Benar, kecuali `difftest_bin ... \|\| rc=1` (set -e mati, dampak rendah); ringkasan e2e-karat bisa basi | B-7 |
| B9 | `report.rs` klasifikasi 5xx dan ringkasan TSV | Benar dan konsisten dengan `ci.sh` | - |
| B10 | `sio.rs` H4 dekoder dan semantik `expect_events` | Dekoder benar; `expect_events` hanya saringan sehingga `[]` vs `[]` lulus | B-1 |
| B11 | `scripts/e2e-karat.sh` | Dua proses, grep di kedua log, handshake/getdoc wajib, trap, format laporan benar; laporan bisa basi | B-7 |
| B12 | E2E `helpers.ts` dan `global-setup.ts` | Penjaga counter `TARGET=oracle`, `requireSecondProcess`, `apiAs` CSRF benar. Sesi tidak di-logout; pembersihan gagal untuk dokumen submitted | B-9 |
| B13 | Self-test `write/harness/*` punya kasus negatif | Unit negatif ada untuk `fs_check` dan ETag/HTTPDATE; tidak ada untuk event hilang dan penguraian multipart | B-1, B-3 |
| B14 | G1-INT-1: analisis usulan `whole_values` dari seluruh dump | 15 fieldname skema 10 huruf a-v akan menjadi bukti hash | B-6 |
| B15 | Cookie jar (handoff-s01 Temuan 2): skenario terdampak | Terkonfirmasi; `write/api/doc_method` langkah 27-55 berjalan sebagai Guest | B-2 |

### Lensa C: website minimum (S7, FR-DESK-1, FR-API-8)

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| C1 | Halaman 404 untuk Guest, `user_limited`, Website User; DEV-32 tanpa kebocoran | Status, header, body sama; beda hanya cache 404 oracle (DEV-32); tanpa kebocoran antar-user | - |
| C2 | 403 `not_permitted` dan `/me` | Identik untuk tiga jenis user dan enam varian path, kecuali `//me` | C-1 |
| C3 | `error_page`/`handle_exception` 500: kapan traceback tampil | Guest dan Website User tanpa traceback; System User sesuai `is_traceback_allowed`; tanpa kebocoran | - |
| C4 | `respond_as_web_page` dan escaping (XSS) | Setara `__init__.py:1270`; payload XSS identik dengan oracle; beda di `striptags` meta | C-2 |
| C5 | `logout`/`web_logout`: metode, cookie, CSRF | GET 403/417 identik; POST menghapus cookie dengan atribut sama; urutan Set-Cookie beda, hasil akhir sama | - |
| C6 | `send_login_link` (S-AUTH-15) D-4 tanpa efek samping | GET 403 seperti oracle; POST 501 D-4 tanpa Email Queue/Error Log; email hilang → 500 diam | C-4 |
| C7 | `frappe.sessions.clear` | Setara upstream (hanya sesi sendiri); tidak dipanggil ke oracle karena menulis `last_active` | - |
| C8 | `SessionBootFailed` | 500 ErrorPage "This site needs a migration" sesuai; rantai `__cause__` tidak ada (semangat DEV-1) | - |
| C9 | Website Route Meta | Identik; escaping beda karena `striptags` | C-2 |
| C10 | `www/mod.rs:resolve` fail-closed, traversal | 40 probe traversal sama dengan oracle; aset tidak tertutup rute; path sangat panjang beda | C-3 |
| C11 | Tipe respons FR-API-8 dan Content-Disposition | Dicocokkan dengan werkzeug 3.1 di container; uji unit ada | - |
| C12 | Website User ke `/desk`, Guest redirect, boot web | Identik; beda hanya `//desk` | C-1 |
| C13 | Template www escaping dan konteks | Identik; beda `striptags` dan teks non-en | C-2, C-6 |
| C14 | Akar flake spec `www-*` (`simultaneous_sessions=2`) | Dibantah kode dan konfigurasi (`deny_multiple_sessions=0`) | C-5 |
| C15 | Registri dan DEV S7 | Penanda STUB cocok; `S-AUTH-15`/M4-D7 klaim "tanpa divergensi diam" tidak penuh; lokasi S-WWW-03 kurang | C-4, C-6 |

### Lensa D: boot parsial dan izin Desk (S5a, S6a, rekaman `custom_icons` G1), keamanan izin

| Butir | Isi | Catatan reviewer | Temuan |
| --- | --- | --- | --- |
| D1 | Tujuh hook izin Desk setara upstream | Dibaca baris demi baris; 26/26 status REST sama; `get_list` 11 DocType isi sama. Replikasi 1064 tak terjangkau di v4 | D-1 |
| D2 | Tanpa SQL dirangkai dari input user | Semua lewat bind; filter berkutip identik dengan oracle | - |
| D3 | `get_workspaces`/`is_module_visible`, workspace privat, overlay, `block_modules` | Sama dengan `get_workspaces` oracle (bench console ber-rollback); workspace privat user lain 403 di semua jalur | - |
| D4 | `get_desktop_page` per widget untuk tiga user | 24/24 sama dengan oracle (bench console ber-rollback); korpus G1 lulus | - |
| D5 | `get_installed_apps` dan `desktop_icons.rs` | Setara; `AppPermission::Unported` fail-closed, tak terjangkau di oracle v4 | - |
| D6 | Render Jinja desktop | `DebugUndefined`, escape MarkupSafe, `_` en setara; uji lulus | - |
| D7 | Cache `NavCtx`/`DeskViews` per user, invalidasi | Hanya per request, tanpa cache Redis tambahan; tanpa kebocoran lintas user | - |
| D8 | Fungsi murni S6a | `item_key`/`unlinked_key`, `shell_slug`, `ShellIndex::resolve` setara; 32/32 uji | - |
| D9 | Sidebar N3 untuk non-admin | `sidebar_db` 4/4 tetapi di v4 tidak membandingkan apa pun untuk tiga user | D-3 |
| D10 | Rekaman `custom_icons` (S-BOOT-22) dan guard | Guard menangkap perubahan svg (501 D-4); nilai sama byte demi byte dengan `to_symbol` oracle | - |
| D11 | Skenario `read/perm/desk_doctypes_*`, `desk/desktop_page_*`, `workspace_*`, `getpage_*` ke Karat pribadi | 12 skenario 99 PASS; langkah "1064" kini menguji 200 | D-1 |
| D12 | S-DESK-05 workspace tidak ada | 501 D-4 dengan log `Karat M1:`, tanpa Error Log, konsisten S-HTTP-12 | - |
| D13 | `/desk` dan endpoint boot `user_limited`: 501 hanya dari guard terdaftar | Semua 501 dari S-BOOT-01/S-HTTP-02; tanpa panic; 500 hanya tiruan oracle | - |
| D14 | Biaya query `get_desktop_page` dan boot | Tanpa N+1 per tautan; N+1 per workspace di `get_workspaces` | D-2 |

## 3. Temuan

Kolom: putusan verifikasi, severity, milestone, pemilik, perutean. "Rujukan upstream" dan bukti lengkap diringkas;
data mentah reviewer ada di catatan progres scratch reviewer (`m4-review-g1/{A,B,C,D}/progress.md`).

| ID | Judul | Butir | Putusan | Severity | Milestone | Pemilik | Perutean |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A-1 | `commit-own.sh`: path ber-kutip `core.quotePath` melewati pengecualian `!` | A7 | CONFIRMED | minor | M4 | G1-fix | G1-fix |
| A-2 | `commit-own.sh`: penolakan baris atribusi bisa dilewati | A7 | CONFIRMED | minor | M4 | G1-fix | G1-fix |
| A-3 | Langkah "Number Card ... 1064" (DEV-23) lulus trivial di v4 | A14 | CONFIRMED | minor | M4 | G1-fix | G1-fix (digabung D-1) |
| A-4 | DEV-32 tidak menyebut beda status `/404` tercache (oracle 200, Karat 404) | A11 | CONFIRMED | minor | M4 | G1-fix | G1-fix |
| A-5 | Panic di siklus request membuang `AfterRollback::Fs` | A1 | CONFIRMED | minor | M4 | S10 | S10 (diperbaiki `5000383`) |
| A-6 | `apply_fs` tidak membatasi path ke folder site | A1 | REJECTED | minor | M4 | - | Ditolak; catatan uji untuk S10 |
| A-7 | S-HTTP-23 dibuat S7 di luar alokasi ID dan tidak dicatat di handoff | A10 | CONFIRMED | minor | M4 | G1-fix | G1-fix (jangkar: S14) |
| A-8 | `docs/deps.md`: lisensi beberapa crate image/zip salah tulis | A8 | CONFIRMED | minor | M4 | G1-fix | G1-fix |
| B-1 | Langkah realtime lulus bila kedua sisi tanpa event (`expect_events` saringan) | B10 | CONFIRMED | **major** | M4 | G1-fix | G1-fix |
| B-2 | Cookie jar ditimpa `sid=Guest`: `doc_method` langkah 27-55 berjalan sebagai Guest | B15 | CONFIRMED | **major** | M4 | G1-fix | G1-fix (K-G1-5) |
| B-3 | Self-test `multipart_echo` tanpa asersi positif | B13 | CONFIRMED | minor | M4 | G1-fix | G1-fix |
| B-4 | Penjaga counter Rust tanpa Dashboard Settings/Notification Settings | B5 | CONFIRMED | minor | M4 | G1-fix | G1-fix |
| B-5 | 21 skenario legacy ber-counter tidak ditolak saat run tanpa pemulihan oracle | B5 | CONFIRMED | minor | M4 | G1-fix | G1-fix |
| B-6 | G1-INT-1: `whole_values` dari seluruh dump menjadikan kata skema bukti hash | B14 | CONFIRMED | minor | M4 | G1-fix | G1-fix (K-G1-4) |
| B-7 | `ci.sh` bisa mencatat `m4-report.txt` basi ke `history.tsv` | B8 | CONFIRMED | minor | M4 | G1-fix | G1-fix |
| B-8 | Masker ETag berkas memakai path templat yang belum dirender | B1 | CONFIRMED | minor | M7 | G1-fix | M7 hardening (boleh digabung perbaikan runner) |
| B-9 | Spec `@M4` desk-user tidak logout; pembersihan gagal untuk dokumen submitted | B12 | CONFIRMED | minor | M4 | G1-fix | G1-fix; hunk `desk-user-perm.spec.ts` → S8 |
| C-1 | Garis miring ganda di awal path tidak diringkas seperti werkzeug | C12 | CONFIRMED | minor | M7 | G1-fix | M7 hardening |
| C-2 | `striptags` minijinja-contrib beda dari MarkupSafe | C9 | CONFIRMED | minor | M7 | G1-fix | M7 hardening |
| C-3 | Request line panjang: oracle 400/414, Karat 404; tanpa DEV | C10 | CONFIRMED | minor | M7 | G1-fix | M7 hardening |
| C-4 | `send_login_link` tanpa email: 500 diam tanpa counter `@rate_limit` | C6 | CONFIRMED | minor | M7 | G1-fix | M7 hardening; verifikasi 429 oracle di jendela G2: CONFIRMED, diperbaiki G2 `20cc5a8` (bagian 5) |
| C-5 | Akar flake E2E `user_limited` (`simultaneous_sessions=2`) dibantah kode dan konfigurasi | C14 | CONFIRMED | minor | M4 | G1-fix | G1-fix (dokumen); S16 menyelidiki akar |
| C-6 | Baris S-WWW-03 tidak mencakup halaman website M4 | C15 | CONFIRMED | minor | M7 | G1-fix | M7 hardening (bisa diambil S14) |
| D-1 | Replikasi bug 1064 PQC Number Card tidak teruji difftest di v4 | D1 | CONFIRMED | minor | M4 | G1-fix | G1-fix (digabung A-3) |
| D-2 | `get_workspaces` N+1: ±10 query per workspace | D14 | CONFIRMED | minor | M4 | G1-fix | G1-fix |
| D-3 | `sidebar_db::module_sidebars_sama_dengan_korpus` tidak menguji apa pun di v4 | D9 | CONFIRMED | minor | M4 | S6b | S6b |

### Rincian per temuan

**A-1.** `scripts/commit-own.sh` membaca `changed` dan `in_spec` dari `git diff-tree -r --no-renames --name-only` tanpa
`-z`; dengan `core.quotePath` bawaan, path non-ASCII atau ber-`"` keluar ber-kutip C (`"other/boot/\303\251.txt"`).
`owned()` mencocokkan string ber-kutip, sehingga pengecualian `!dir/*` meleset sementara `*` cocok (fail-open untuk
G1-fix, ORCH, G2); tahap tanpa `*` menolak path non-ASCII miliknya (fail-closed). Repro repo scratch: `-- other/boot/é.txt`
rc 0 (commit nyata `f75008d`), `other/boot/q"x.txt` rc 0, `-s S10 -- other/ü.txt` rc 1. Saran: `-z` dan
`mapfile -d ''`, kasus uji non-ASCII dan `"` di `commit-own-test.sh`.

**A-2.** Regex `^[[:space:]]*(co-authored-by:|generated with)|noreply@anthropic\.com` berjangkar di awal baris: baris PR
kanonis yang diawali emoji robot lalu "Generated with" lolos, begitu juga `Co-Authored-By : X <x@y>` (spasi sebelum
titik dua) yang tetap dibaca `git interpret-trailers --parse` sebagai trailer. Saran: cocokkan tanpa jangkar dan
`co-authored-by[[:space:]]*:`, atau tolak kunci trailer hasil `interpret-trailers`; tambah dua kasus uji.

**A-3 / D-1.** Upstream `number_card.py:get_permission_query_conditions` merender `report_name IN ()` hanya bila
`get_allowed_report_names` kosong. Di fixture v4 semua user uji memegang KT User; `kt4-report-limited`/`kt4-report-admin`
ber-Has Role KT User dan `kt4-report-norole` tanpa Has Role sama sekali (cabang `rows_with_no_roles` di
`desk_views.py:_build_user_pages_or_reports`), sehingga daftar report tidak pernah kosong. Lima langkah "1064" (4 di
`desk_doctypes_list.yaml`, 1 di `desk_doctypes_count.yaml`) kini membandingkan 200 di kedua sisi, dan karena membawa
`deviation: DEV-23` (`runner.rs` memaafkan seluruh selisih langkah ber-deviation), regresi jalur 200 hanya tampil
sebagai DEVIATION. Cabang `IN ()` tinggal teruji teks SQL. Verifikasi D: menghapus Has Role tidak cukup (report tanpa
role tetap diizinkan); `UPDATE tabReport SET disabled=1 WHERE name LIKE 'kt4-report%'` di DB pribadi memberi Karat 500
`ProgrammingError (1064`. Saran: langkah jadi 200 biasa tanpa DEV-23, uji DB ber-rollback untuk cabang `IN ()` dengan
golden bentuk error dari oracle (bench console ber-rollback), perbarui komentar `hooks/desk.rs`, `handoff-s05a.md`, dan
usulan sel S-PERM-01 (baris multi-owner, diterapkan gerbang).

**A-4.** `www/404.py:get_context` memasang `http_status_code = 404`, tetapi `TemplatePage.get_html` ber-`@cache_html`;
pada cache hit `update_context` dilewati sehingga `/404` langsung di oracle menjawab 200 `X-From-Cache: True`
(`/404?x=1` tetap 404). Karat selalu 404. DEV-32 tidak menyebut beda status, dan mengklaim langkah `/404` tanpa query
ada di `www/not_found`, padahal tidak (hanya `/404?x=1` di `guest_pages.yaml`/`website_user_pages.yaml`). Saran:
perluas teks DEV-32 dan tambah langkah `/404` tanpa query ber-`deviation: DEV-32`.

**A-5.** `pipeline.rs:handle` menjalankan `cycle` di task tokio; panic hanya dipetakan ke 500 gunicorn dan `Ctx` di-drop
tanpa menjalankan `AfterRollback::Fs`. Dirutekan ke S10 (produsen `FsUndo` pertama, pemilik hunk `pipeline.rs`);
**diperbaiki S10 di `5000383`** (`CatchUnwind` di `cycle`, uji `panic_handler_rollback_dan_aksi_berkas`).

**A-6 (REJECTED).** `apply_fs` adalah padanan primitif I/O upstream (`open`, `shutil.move` di `file.py:on_rollback`),
bukan padanan `delete_file`/`get_full_path`; penahanan path ada di pembentuk path, yang dijadwalkan untuk S10
(`files.md` 797, 872). Catatan untuk S10 tanpa nomor temuan: uji produsen membuktikan `FsUndo` hanya dibentuk dari path
yang lolos port `is_safe_path`/`delete_file`.

**A-7.** `docs/stubs.md` S-HTTP-23 (`response.rs:content_disposition`, escape `\N{nama}`, D-4, "M7 (hardening; jangkar
diputuskan S14)") dibuat S7 di `ab6a83d`, di luar tabel "Alokasi ID stub baru" (plan 4.2, `decisions.md`), dan tidak
disebut handoff-s07 maupun handoff-wave1. Hitungan ±40 baris S14 (plan.md:899) dibuat sebelum baris ini ada. Saran:
catat di `decisions.md` (alokasi tambahan) dan `handoff-wave1.md` bagian 10 (daftar Tetap + jangkar S14).

**A-8.** `docs/deps.md` baris image menulis "MIT OR Apache-2.0 ..." padahal `color_quant`, `simd-adler32` MIT saja dan
`byteorder-lite` Unlicense OR MIT; baris zip menulis "MIT (zlib-rs Zlib)" padahal `constant_time_eq` 0.6.2
CC0-1.0 OR MIT-0 OR Apache-2.0. `cargo deny check licenses` tetap ok; hanya isi registri yang salah.

**B-1 (major).** `sio.rs:EventFilter::satisfied` hanya pemicu berhenti dini; `observe()` selalu `Ok` dengan event yang
lolos saringan, tanpa asersi nama di `expect_events` tiba. Perbandingan hanya `expect_same: [realtime]` antar-sisi,
sehingga `[]` vs `[]` lulus (self-check, flake ECONNRESET subscribe oracle, atau `match` salah). Repro Karat pribadi:
`write/harness/realtime_poll` self-check Karat LULUS dengan `realtime=[]` di keempat dump. Saran: `expect_events` wajib
per sisi (FAIL bila tidak tiba dalam `within_ms`), `expect_none` untuk langkah negatif, uji runner dengan sisi tiruan.

**B-2 (major).** `runner.rs:absorb_cookies` menerapkan setiap `Set-Cookie` ke jar tanpa melihat apakah langkah membawa
`Cookie`/`Authorization` eksplisit. Langkah 24-26 `write/api/doc_method.yaml` (`Authorization: token ...`, `Cookie: ""`)
menerima `Set-Cookie: sid=Guest`, sehingga langkah 27-55 (skenario `as: Administrator`) berjalan sebagai Guest. Body 500
`run_method` Administrator memuat `exception`, Guest tidak; 29 langkah lulus palsu. Hanya `doc_method` yang terdampak.
Saran (K-G1-5): langkah ber-header eksplisit tidak memperbarui jar, uji runner dengan server tiruan.

**B-3.** `write/harness/multipart_echo` langkah 1 (`get_list` lewat multipart) tanpa capture: body multipart yang tidak
terurai memberi galat 500 deterministik yang sama di kedua sisi oracle (md5 identik), sehingga self-check lulus.
`file_name` (escape `%22`) tidak diasersi. Saran: capture ber-regex sebagai asersi positif.

**B-4.** `guard.rs:read_counters` hanya membaca `tabSeries`, `counter` Document Naming Rule, dan SEQUENCE; Dashboard
Settings, Notification Settings `user_nosettings`, dan `last_synced_on` Dashboard Chart (M4-D4 b, g) tidak dijaga
`difftest.sh`, padahal handoff-wave1 bagian 10 menyebutnya dijaga. Saran: kind baris baru di `read_counters` dengan uji
`counter_drift`, dan koreksi dokumen.

**B-5.** Daftar tolak counter (M4-D21 d) hanya dipakai `--check`; 21 skenario shared warisan yang menyisip ke DocType
ber-counter tetap dijalankan ke oracle hidup bila `DIFFTEST_RESTORE=karat`, dan penjaga baru mendeteksi sesudah counter
bergeser. Saran: perlakukan seperti `isolation: reset` (TIDAK-DIJALANKAN) saat sisi oracle tidak dipulihkan.

**B-6.** Masukan untuk K-G1-4: bila `whole_values` diambil dari seluruh dump, 15 fieldname `tabDocField` 10 huruf a-v
(`references`, `parameters`, `properties`, ...), `tabSingles.field` (`dashboards`, `javascript`), dan defkey
`dashboards` menjadi bukti hash, sehingga "Missing references" vs "Missing parameters" menjadi `<H1>` vs `<H1>`. Saran:
bukti dipersempit ke kolom nama baris baru di run ini, dikurangi token pristine dan token literal sisi lain, dikumpulkan
sebelum tabel pertama; uji negatif K29 (a)-(d).

**B-7.** `scripts/ci.sh:stage_e2e-karat` membaca `target/e2e-karat/m4-report.txt` (hardcode, tanpa
`E2E_KARAT_LOG_DIR`) tanpa menghapusnya dulu; `scripts/e2e-karat.sh` baru menghapusnya sesudah beberapa titik keluar.
Simulasi: e2e-karat tiruan exit 2 → `history.tsv` run baru memuat "laporan 1 lulus 5 gagal" dari run lama. Hasil tahap
tetap GAGAL; yang salah data laporan.

**B-8 (M7).** `runner.rs` memeriksa `is_site_file_path(&step.request.path)` pada templat belum dirender. Bentuk
`${url}` ditolak validasi skema (path harus diawali `/`); bentuk wajar `/files/${name}` tetap dimasker; hanya `/${rel}`
yang gagal (FAIL palsu, fail-closed). Saran: pakai path hasil render.

**B-9.** `desk-user-limited.spec.ts` dan `desk-user-perm.spec.ts` login tanpa logout (K-G1-6 mewajibkan logout);
`afterAll` menghapus SUB tanpa cancel, sehingga dokumen `e2e-` submitted tertinggal bila tes gagal antara submit dan
cancel (`delete_doc.py:check_permission_and_not_submitted`). Klaim "beserta linker" tidak terbukti. Catatan C-5:
`simultaneous_sessions` tidak memangkas sesi karena `deny_multiple_sessions=0`, jadi dampak sesi adalah kebersihan dan
kepatuhan K-G1-6, bukan pengusiran. `desk-user-perm.spec.ts` milik S8.

**C-1 (M7).** `RequestHead::new` tidak meringkas garis miring di awal (werkzeug `"/" + path.lstrip("/")`):
`//api/method/ping` oracle 200 JSON, Karat 404 HTML; `//desk` Guest `redirect-to=%2F%2Fdesk`. Tanpa dampak keamanan.

**C-2 (M7).** Filter `striptags` minijinja-contrib memotong sisa teks pada `<` tanpa `>` dan tidak meng-unescape entity
HTML5 (`&nbsp;`, `&hellip;`), berbeda dari `Markup.striptags`; terlihat di meta tag (`/message?title=a%26nbsp%3Bb`).

**C-3 (M7).** Request line > 4094 byte: oracle 400 gunicorn, URI > ±8190: 414 nginx; Karat 404/200. Tidak tercatat di
DEV-10/DEV-17.

**C-4 (M7).** `send_login_link` tanpa `email`: Karat 500 `TypeError` dari registry tanpa log `Karat M1:`; upstream
menaikkan counter `@rate_limit` lebih dulu sehingga request ke-6 per jam per IP menjadi 429. Bertentangan dengan klaim
M4-D7 "tanpa divergensi diam"; cabang tidak tercatat di S-AUTH-15. Verifikasi 429 butuh tulis Redis oracle → hanya di
jendela gerbang.

**C-5.** `auth.py:LoginManager.clear_active_sessions` langsung return bila `deny_multiple_sessions` tidak aktif; oracle
`deny_multiple_sessions=0` (System Settings, tanpa conf), Administrator punya 4 sesi walau `simultaneous_sessions=2`,
dan Activity Log tanpa "Logged In From Another Session". Akar flake yang dicatat handoff-s07 bagian 8, handoff-wave1
bagian 8 butir 7, dan dasar K-G1-6 tidak berlaku. Kandidat lain untuk S16: pemulihan oracle atau `kill_idle_trx`
bersamaan, lockout `LoginAttemptTracker` (10 percobaan/60 dtk), baris Activity Log "logged out", dan
`get_logged_user` sebelum langkah gagal. API key tetap mitigasi yang sah.

**C-6 (M7).** Lokasi S-WWW-03 hanya `env.rs` (fungsi `_`) dan `login.rs:render`, padahal judul/pesan NotPermitted,
NotFound, ErrorPage, message, dan `web_logout` "Logged Out" adalah literal Rust yang di upstream ber-`_()`
(`Accept-Language: de` → oracle "Nicht zulässig", Karat "Not Permitted"). Komentar `template_page.rs:765` "registri
S-WWW-03" bukan penanda `STUB`, sehingga lolos aturan 3/4 `stub_registry`.

**D-2.** `nav/workspaces.rs:get_workspaces` memanggil `karat_doc::get_doc("Workspace")` penuh per halaman (induk + 7 child
table, yang dibaca hanya `roles`), `is_module_visible` menjalankan SQL `blocked_modules` per halaman tanpa memo, dan
`custom_allowed_roles` 1-2 SQL per halaman (yang terakhir setara upstream `custom_role.py:36`). Terukur 48 → 187 query
untuk `get_desktop_page` `user_limited` sesudah satu shortcut bertipe Workspace (±10,7 query per workspace, 13
workspace). Tanpa beda perilaku; masukan NFR-2.

**D-3.** Di v4 layer situs `kt4-layer-3` berlaku untuk semua user, sehingga ketiga user masuk cabang `continue`
(D-4 sampai S6b N4) dan `module_sidebars_sama_dengan_korpus` lulus tanpa asersi, termasuk `code_only_module_heirs` yang
tidak bergantung lapisan. Dirutekan ke S6b (pemilik `sidebar_db.rs`).

## 4. Tindakan reviewer yang menyentuh oracle (untuk ORCH)

- Lensa B: dua login Administrator lewat `/api/method/login` (keduanya logout 200); satu GET token `user_limited`; satu
  POST token `user_limited` ke `/api/v2/document/KT Simple/kt-simple-seed-1/method/submit` yang dijawab 403 (tanpa
  perubahan state, tetapi seharusnya tidak dikirim); satu skrip Python murni (parser Werkzeug, tanpa DB) di `/tmp`
  container backend, sudah dihapus; query SELECT dan `verify-v4.sql` (0 beda).
- Lensa C: `user_website` login sekali lalu `web_logout`; POST `web_logout` Guest/Website User (juga dijalankan skenario
  S7); `user_limited` lewat API key; tanpa login Administrator.
- Lensa D: Python Frappe di container backend dalam transaksi yang selalu di-rollback, di bawah `oracle_lock_shared`;
  efek samping hanya cache Redis oracle seperti GET biasa. Counter tetap.
- Lensa A: GET dan `get_desktop_page` dengan API key; tanpa login atau tulisan.

## 5. Status perbaikan G1-fix

Diperbarui di akhir tahap G1-fix, 12 Des 2026. Rincian antarmuka, cara uji, dan permintaan ke tahap lain ada di
[handoff-g1fix.md](handoff-g1fix.md).

| Temuan | Status | Commit | Bukti |
| --- | --- | --- | --- |
| A-1 | Diperbaiki | `946aeba` | `commit-own.sh` membaca `git diff-tree -z` dengan `mapfile -d ''`; `scripts/commit-own-test.sh` kasus 10 (path non-ASCII dan ber-`"` di bawah pengecualian `!`) |
| A-2 | Diperbaiki | `946aeba` | Pola atribusi tidak berjangkar (awalan emoji, kunci co-author ber-spasi) ditambah pemeriksaan `git interpret-trailers --parse`; `commit-own-test.sh` kasus 11 (137 lulus) |
| A-3, D-1 | Diperbaiki | `600df23` | `read/perm/desk_doctypes_list` dan `desk_doctypes_count` kini langkah 200 biasa tanpa DEV-23 (oracle vs Karat 4 skenario 45 PASS); cabang `IN ()` diuji DB `perm_db.rs: number_card_tanpa_report_diizinkan_1064` (golden 1064 dari bench console oracle dalam transaksi yang di-rollback) |
| A-4 | Diperbaiki | `4006037` | DEV-32 mencakup status `/404` tercache; `www/not_found` langkah 3 `/404` langsung `deviation: DEV-32` (DEV 200/404). Pesan commit salah menyebut FR-WWW-1 (tidak ada di SPEC); FR yang benar FR-DESK-1, seperti commit asal `97a0cb9`. Tidak di-amend (dilarang) |
| A-7 | Diperbaiki | `601d7c2` | Baris S-HTTP-23 di `decisions.md` "Alokasi ID stub baru"; blok S14 di `handoff-wave1.md` |
| A-8 | Diperbaiki | `601d7c2` | Lisensi crate image/zip di `deps.md` disamakan dengan `cargo metadata` |
| B-1 | Diperbaiki (alat); asersi skenario milik tahap lain menyusul | `faa2bef` | `RealtimeStep.require`/`expect_none` + `sio::check_arrivals`; uji `sio_client` (dua kasus gagal), `sio_live`, `scenario`; `write/harness/realtime_poll` memakai `require`. `--check` mencetak 38 langkah realtime tanpa asersi per sisi (milik S12, S8, S10; informatif, belum fatal) |
| B-2 | Diperbaiki (K-G1-5) | `f23d700` | Respons langkah ber-header `Cookie` eksplisit tidak memperbarui jar skenario (`runner::explicit_cookie`, `Side::absorb_step_cookies`); uji `explicit_cookie_step_does_not_overwrite_scenario_jar` |
| B-3 | Diperbaiki | `8a39b61` | `write/harness/multipart_echo` capture ber-regex (`seed`, `echoed`, `size`); sisi oracle lulus, File oracle dihapus |
| B-4 | Diperbaiki | `885d0c9` | `guard::KIND_ROWS` (Dashboard Settings, Notification Settings `user_nosettings`, `MAX(Dashboard Chart.last_synced_on)`); uji `jejak_baris_terlarang_ikut_pergeseran`; `counters` oracle hidup 18 entri tidak bergeser |
| B-5 | Diperbaiki | `2ac612a` | `Options::counter_refuse`: skenario shared ber-counter jadi `TIDAK-DIJALANKAN` di oracle hidup tanpa `DIFFTEST_RESTORE=all`; uji `counter_legacy_refused_without_oracle_restore` |
| B-6 | Diperbaiki (K-G1-4) | `65e37f3` | Bukti hash lintas tabel dari kolom nama baris yang tidak identik di sisi lain (`dbdiff::full_hash_evidence`); 5 uji dbdiff, uji mutasi bukti seluruh dump gagal (a) dan (c) |
| B-7 | Diperbaiki | `862daf6` | `ci.sh` dan `e2e-karat.sh` membaca dan menghapus `m4-report.txt` di `E2E_KARAT_LOG_DIR`; `scripts/ci-e2e-report-test.sh` 11 lulus (5 gagal terhadap skrip lama), belum dipasang di CI |
| B-9 | Diperbaiki (G1-fix untuk berkasnya; hunk S8 `desk-user-perm.spec.ts` dan spec @M4 lain diselesaikan G2 `1446ace`, K-G2-2) | `e54a92a` | `helpers.ts` `logout(page)` (POST + CSRF) dan `apiToken(user)` (`cancelAndDelete`); `desk-user-limited.spec.ts` logout di `afterEach`. `desk-user-perm.spec.ts` (S8) belum memakai keduanya |
| C-5 | Diperbaiki (dokumen) | `bc18c20` | Koreksi `handoff-s07.md`, `handoff-wave1.md`, `decisions.md` K-G1-6: `deny_multiple_sessions=0` membuat `clear_active_sessions` keluar awal; kandidat akar flake untuk S16 |
| D-2 | Diperbaiki | `a038760` | Role Workspace satu query, `block_modules` dan cek Custom Role sekali; `nav_db.rs: get_workspaces_tanpa_query_per_halaman` (Administrator 114 → 10 query, user biasa 14, 13 workspace) |
| C-4 | Verifikasi tulis G2: CONFIRMED; diperbaiki G2 | `20cc5a8` | Jendela G2 (`G2-wave2`, oracle eksklusif): `POST /api/method/frappe.www.login.send_login_link` tanpa `email` 7x dari IP yang sama -> `500 TypeError` x5 lalu `429 RateLimitExceededError` x2 (counter `@rate_limit` naik sebelum `TypeError`, batas `rate_limit_email_link_login` 5); `email: null` -> 417 `FrappeTypeError` di kedua sisi. Perbaikan pilihan (a): `login.rs:register_web_methods` mendaftarkan `email` `Param::with_default`, sehingga argumen yang hilang dijawab D-4 S-AUTH-15 (`Karat M1:` tercatat) dan nilai yang dikirim tetap divalidasi `str`; uji `login::tests::send_login_link_tanpa_email_d4`; baris S-AUTH-15 mencatat cabang itu. Counter oracle hilang saat pemulihan akhir jendela |
| B-8, C-1, C-2, C-3, C-6 | Tidak dikerjakan (M7) | - | Dicatat saja (bagian 1) |
| A-5 | Diperbaiki S10 (dicek G2) | `5000383` (S10) | Panic di siklus request tidak lagi membuang `AfterRollback::Fs` (handoff-s10.md "Temuan review G1") |
| D-3 | Diperbaiki S6b (dicek G2) | `a136fd1` (S6b N4) | `sidebar_db.rs:module_sidebars_sama_dengan_korpus` membandingkan penuh keempat user, pencacah `compared` wajib sama dengan jumlah user (handoff-s06b.md "Temuan review G1") |

## 6. Catatan tanpa temuan untuk daftar periksa G2

Tidak ada butir unchecked. Catatan reviewer berikut tidak dijadikan temuan, tetapi layak dilihat lagi di G2:

- Uji unit untuk commit DB gagal (`Tx::commit_and_chain` → `on_rollback`) dan `FsUndo::Move` lintas filesystem belum
  ada (A1); jalurnya benar menurut pembacaan kode. Panic sudah diuji S10 (`5000383`).
- `difftest_bin` di `finalize_oracle` dipanggil dalam konteks `||`, sehingga `set -e` mati dan kegagalan `cargo build`
  diabaikan (B8).
- `LogTail` dibuat ulang per skenario: baris D-4 di antara skenario tidak teratribusi (B4).
- `kill_idle_trx` memfilter DB, bukan user (B7; dapat diterima).
- Manifest berkas `files-v4.sha256` hanya `-type f`, symlink ekstra tidak terdeteksi (tetap dihapus saat reset) (B7).
- `has_meta_tags` upstream di-cache 10 menit per proses; Karat membaca DB setiap kali (C9).
- Traceback `SessionBootFailed` Karat tanpa rantai `__cause__` (C8; semangat DEV-1).
- Probe S-WWW-12 memakai superset `starts_with(route)` Web Form, jadi `/kt4-web-form*` menjadi D-4 (C15; fail-closed,
  sesuai desain).
- `docs/stubs.md` S-QUERY-03 dan S-DOC-20 memuat `|` tanpa escape di code span (render GFM rusak; parser uji tidak
  terdampak).
- Perubahan role langsung terlihat di Karat, upstream baru sesudah `clear_cache` (D7; risiko diterima di boot.md 6.13).
