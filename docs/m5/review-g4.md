# Review G4 M5 (M5-D20): daftar periksa, temuan mentah, verifikasi, usulan rute

Review adversarial satu putaran per lensa sesudah Gerbang 4, dijalankan 20 Des 2026 dini hari di workflow
`wf_d6bd5f78-f07` (fase "Review G4", "Verifikasi", dan "Catat"). Review dimulai sesudah jendela G4 ditutup (00.21 WIB)
dan sesudah orchestrator mencatat K-M5-66 (`0cfb1b0`, 00.28). Gerbang 4 berstatus partial: gladi resik
`KARAT_MILESTONE=M5 scripts/ci.sh full` W7b (`20261219T163102Z`, 2.693 dtk, di dalam anggaran 55 menit K-M5-60) gagal
di oracle vs Karat oleh G4-A, G4-B, dan G4-C ([handoff-wave4.md](handoff-wave4.md) bagian 6 dan 10). K-M5-66 butir 1
menjalankan review ini atas HEAD G4 sebelum G4-fix. Baris G4 [plan.md](plan.md) bagian 3.3 menyebut empat lensa;
daftar periksa ORCH menambah lensa E untuk harness dan rute K-M5-66:

- **A**: acceptance dan registri (S24): peta acceptance, spec `@M5`, aturan 7b, gerbang registri M5, baris registri
  gelombang 4, `check-m5-docs.sh`, audit method, E-18, sapuan A7, dan kelengkapan method modul M5;
- **B**: tabel keamanan U5 (K1-K11) dan perbaikan akun/Desk G3-fix-u: G3B-1/G3B-2 dan sapuan K-M5-52, K-M5-45 (a)-(c),
  G3C-1..3, G3-fix-a, dan Version User;
- **C**: CLI admin dan `/backups` (S22) serta G3-fix-j: perintah admin, `set-config`, `drop-site`, `/backups`,
  `schedule_files_backup`, acceptance 5, G3D-1, G3E-1..3, dan G3A-1;
- **D**: `dateutil`, `sqlparse.format`, dan regex Python (S23): korpus emas, zona waktu, Unicode, kelas galat,
  terjemahan `pyre` ke fancy-regex, `validate_redirects`, dan notice;
- **E**: harness, CI, dan bench (G3-fix-h, S25, G3-fix-d): O5, G3A-2, K-M5-45 (d), A9, sidik `ciopt`, pemanasan P1
  (K-M5-55), angka gladi dan proyeksi, bench memori, `heavy.sh`, serta rute G4-A/G4-B K-M5-66.

Peran, waktu (20 Des, WIB, dari timestamp pesan assistant di transkrip, indikatif), HEAD, port, dan DB:

| Peran | Agen | Waktu | HEAD | Port dan DB |
| --- | --- | --- | --- | --- |
| Reviewer | `review G4 lensa A`..`E` | 00.29–01.25 (A 00.29–00.43, B 00.29–00.41, C 00.50–01.05, D 00.52–01.06, E 01.12–01.25) | `0cfb1b0`. Biner `target/debug` dibangun agen gerbang G4 19 Des 20.50; satu-satunya commit `crates/` sesudahnya (`274c046`) hanya mengubah uji, jadi biner itu mewakili kode HEAD | A `karat_m5r41` :19641; B `karat_m5r42` :19642; C `karat_m5r43` :19643 (`karat serve` dan `karat worker --queue long`); D `karat_m5r44` :19644; E tanpa Karat pribadi (kode, log CI W7/W7b, `history.tsv`, data bench `target/bench/s25*`, log jendela G4). Salinan biner di scratch |
| Verifikator | `verifikasi G4 lensa A`..`E` | 00.41–01.37 (B 00.41–00.52, A 00.43–00.50, C 01.05–01.13, D 01.06–01.11, E 01.25–01.37) | A-D `0cfb1b0`; E `f8f89f0` (= `0cfb1b0` + `owners.tsv` gelombang 5 dari `ORCH owners gelombang 5`, tanpa perubahan kode) | A `karat_m5r91` :19691 dan OE `v91` (`karat_m5v91_oe` :19761/19861/19961); B `karat_m5r92` :19692 dan OE `v92` (`karat_m5v92_oe` :19762/19862); C `karat_m5r93` :19693 (serve dan worker) dan OE `v93` (`karat_m5v93_oe` :19763/19863/19963); D `karat_m5r94` :19694 dan OE `v94` (`karat_m5v94_oe` :19764/19864/19964); E OE `v95` (`karat_m5v95_oe` :19765/19865), DB sekali pakai `karat_m5r95_{p,a,b}`, proksi uji :19695 |
| Pencatat | `catat review G4` (commit `-s ORCH`) | mulai 01.37 | `f8f89f0` | – |

Agen review dan verifikasi berjalan paling banyak dua serentak (permintaan user 18 Des, K-M5-47). Verifikator mulai
begitu reviewernya selesai. `ORCH owners gelombang 5` (01.13–01.25, `f8f89f0`) berjalan paralel dengan reviewer E di
fase "Review G4". Tidak ada agen yang menjalankan perintah berat (cargo); semua memakai salinan biner `target/debug` G4.
Proses hidup lama (`karat serve`, `karat worker`) dijalankan lewat `HEAVY_NOLOCK=1 scripts/heavy.sh` (K-M5-59).

Aturan yang berlaku (M5-D20, M5-D5, M5-D6, M5-D21, plan bagian 9, K-M5-66):

- Daftar periksa ≤ 15 butir per lensa ditulis ORCH sebelum review. Teks butir di bagian 1 berasal dari data review
  yang diserahkan orchestrator. Reviewer mengembalikan butir berstatus checked atau unchecked.
- Reviewer dan verifikator tidak menyunting repo dan tidak menulis ke oracle hidup, kecuali jejak request token yang
  diizinkan (K-M5-11, M5-D5 h; dicatat di bagian 5). Jalur tulis diverifikasi di OE (`scripts/oracle-sandbox.sh`,
  kelas tahap `v`: `v91`..`v95`) atau di Karat pribadi.
- Setiap temuan diverifikasi skeptis oleh agen verifikasi terpisah per lensa dengan putusan CONFIRMED, PLAUSIBLE, atau
  ditolak. Pemilahan memakai aturan K32 dengan preseden K-M5-48: kegagalan seluruh layar untuk semua user yang dipicu
  masukan sah bukan "masukan eksotis yang sudah fail-closed".
- Hanya temuan CONFIRMED kelas blocker (acceptance atau keamanan) yang memblokir langkah berikutnya. Gelombang 5 menurut
  K-M5-66 butir 6: G4-fix (S26a boleh paralel), gladi ulang G4 di jendela gerbang, lalu S26b (tiga run penutupan).
  M5-D23 c membatasi commit sesudah tiga run pada `docs/`, `CHANGELOG.md`, dan `CLAUDE.md`, jadi setiap perbaikan kode
  dan harness praktis harus mendarat sebelum gladi ulang G4.
- Butir unchecked: menurut M5-D20 dibawa sekali ke gerbang berikutnya, lalu ke laporan. Sesudah G4 tidak ada review
  gerbang lagi, jadi butir unchecked review ini dibawa ke laporan M5 (bagian 4.4) dan diperiksa ulang di gladi ulang G4
  bila perbaikannya mendarat.
- Repo publik (K-M5-2): bukti diringkas tanpa rahasia. Token dan alamat email fixture disebut dengan nama usernya (API
  key ada di `CLAUDE.md`), sandi uji dan hash `__Auth` tidak disalin, dan nama DB oracle tidak ditulis. Path scratch
  disingkat `m5-review-g4/<lensa>/` (reviewer) dan `m5-verify-g4/<lensa>/` (verifikator).

Dokumen ini ditulis agen `catat review G4` dari data review dan verifikasi yang diserahkan orchestrator. Pencatat tidak
mengulang bukti dan tidak memutuskan rute. Bagian 4 hanya berisi usulan untuk ORCH.

## Ringkasan

- **Daftar periksa**: 75 butir (A 15, B 15, C 15, D 15, E 15). 65 checked dan 10 unchecked: B6, B8, B9, B11; E7, E9,
  E10, E13, E14, E15. Semua butir lensa A, C, dan D checked, tetapi 12 di antaranya menghasilkan temuan (A1, A3, A6, A7,
  A8, A15; C1, C3, C10; D10, D11, D13). Butir unchecked dibawa ke laporan M5 (bagian 4.4).
- **Temuan reviewer**: 23 (A 6, B 4, C 4, D 2, E 7). Verifikator memberi CONFIRMED untuk semuanya. Tidak ada PLAUSIBLE,
  tidak ada yang ditolak, dan tidak ada temuan samping bernomor. **G4A-1 (lensa A) dan G4D-1 (lensa D) adalah cacat yang
  sama**, ditemukan terpisah. Keduanya tetap dihitung, tetapi diusulkan dirute bersama (bagian 4.2).
- **Severity akhir**: 0 blocker, 8 major (7 cacat berbeda), 15 minor. Semuanya sama dengan usulan reviewer.
  Verifikator mengoreksi mekanisme, angka, atau kutipan di G4B-1, G4B-2, G4B-4, G4C-2, G4E-5, dan G4E-7 tanpa mengubah
  severity. Kedelapan major:
  - **G4A-1 = G4D-1** [K]: satu aturan `route_redirects` yang diterima Website Settings (200), dengan pola di luar
    subset terjemahan (`(?i)`, grup penangkap di dalam pengulangan yang bisa kosong, atau kelas `\w` berulang yang
    melampaui batas NFA seperti `[\w.-]{1,255}`), membuat setiap halaman web selain `/desk` 501, termasuk `/login` dan
    `/`, untuk semua user termasuk Guest. Upstream menyajikan halaman itu normal. Jangkar S-WWW-13 "M7, masukan eksotis
    yang sudah fail-closed" tidak sah menurut preseden K-M5-48.
  - **G4B-1** [K]: `reset_password` membuka lagi enumerasi user (501 vs 200 generik) lewat pagar D-4 S-DOC-08. Pemicunya
    konfigurasi umum: Notification atas User, Notification standar "Error Log" yang di-enable, atau satu User Type
    non-standar. Upstream selalu generik (CWE-204).
  - **G4B-2** [K]: endpoint `update_password`: D-4 pagar S-DOC-08 (Notification/Webhook/Server Script/Automation Flow
    atas User) jatuh sesudah commit `clear_sessions`. Sandi berganti dan sesi lain terhapus, tetapi respons 501. Dengan
    `logout_on_password_reset=1` bawaan fixture, `logout_all_sessions=0` pun terkena. Melanggar aturan K-M5-52 di
    ADR 0003.
  - **G4B-3** [K] [GHSA]: fail-safe DEV-45 `get_next` (K-M5-49) bisa dilewati dengan huruf besar atau lipatan Unicode
    (`MASKED_NOTE`, `maſked_note`, `HIDDEN_AMOUNT`, `hıdden_amount`), karena identifier MariaDB tidak peka huruf. Urutan
    yang bocor persis sama dengan upstream, jadi klaim DEV-45 dan draf GHSA K-M5-57 bahwa Karat aman belum berlaku.
  - **G4B-4** [K] [GHSA bila tiru]: cabang `add_comment` `run_doc_method` yang dibuka K-M5-45 (a) memungkinkan pembaca
    (izin read saja) memalsukan `comment_type`, `comment_email`, dan `comment_by`. Ini paritas upstream (terbukti di
    OE), tetapi dibuka tanpa putusan U5, DEV, atau GHSA. Butuh keputusan ORCH.
  - **G4E-1** [H]: rute G4-A opsi (a) K-M5-66 akan melepas satu-satunya pembanding definisi dan posisi kolom untuk
    langkah non-DEV `write/custom_field/rename_fieldname`, karena dbdiff skema tingkat skenario tidak membandingkan
    definisi kolom yang hanya ada di satu sisi pristine. Teks DEV-49 ("dbdiff isi dan skema skenario tetap tegas") tidak
    akurat.
  - **G4E-3** [H]: rute G4-B opsi (a) K-M5-66 memakai panggilan upstream yang salah. `frappe.clear_cache()` penuh (dan
    `bench clear-cache`) tidak mengosongkan `_SITE_CACHE` worker gunicorn lain. Yang menyiarkan adalah
    `frappe.cache_manager.clear_doctype_cache()` tanpa argumen atau `clear_global_cache()`. Self-check juga terpapar
    bila melewati tengah malam.
- **Milestone**: semua M5. Tidak ada usulan M6 atau M7 dari verifikator. Bagian (b) G4B-2 (sesi yatim saat login dengan
  User Type non-standar) dinilai minor dan sudah ada sejak jalur login M1/M2.
- **Menyentuh keamanan produk [K]**: G4A-1/G4D-1 (ketersediaan), G4B-1 (enumerasi), G4B-2 (sandi berganti dan sesi
  terhapus di balik 501), G4B-3 (kebocoran urutan nilai field ber-mask dan permlevel), G4B-4 (pemalsuan penulis
  Comment), dan G4D-2 (ringan: biaya CPU per request Guest selama aturan pemicu ada).
- **Kandidat GHSA**: G4B-4 sisi upstream (`Document.add_comment` whitelisted, dipanggil lewat `run_doc_method` dengan
  izin read) bila ORCH memilih tiru. G4B-3 tidak menambah GHSA baru, tetapi draf K-M5-57 perlu dikoreksi untuk sisi
  Karat sebelum dikirim user.
- **Pagar harness atau uji [H]**: G4E-1 dan G4E-2 (isolasi G4-A bisa melonggarkan pembandingan), G4E-3 dan G4E-5 (rute
  dan bentuk penjaga G4-B), G4E-4 (pemanasan P1 sisi Karat tidak dinilai), G4E-6 (putusan memori M5d), G4A-3..G4A-5
  (`check-m5-docs.sh`), dan G4A-6 (aturan 7b). Celah cakupan: tidak ada skenario `route_redirects` di luar subset;
  sapuan A7 tidak menjangkau `sign_up` dan redirect website; pagar S-DOC-08 berbasis konfigurasi tidak diuji di jalur
  bercommit tengah.
- **Keputusan yang sudah ada dan tersentuh**: K-M5-66 butir 2 (G4E-1, G4E-2) dan butir 3 (G4E-3, G4E-5); K-M5-65 b
  (G4C-1 membuktikan beda teramati, jadi syarat "kecuali review G4 membuktikan" terpenuhi); K-M5-65 a (G4C-2: DEV-57
  terlalu sempit); K-M5-57 dan DEV-45 (G4B-3); K-M5-45 (a) dan U5 (G4B-4); K-M5-52 (G4B-1, G4B-2); K-M5-55 (G4E-4);
  K-M5-60 (G4E-7). Rincian di bagian 4.3.
- **Tambahan penting verifikator**:
  - G4A-1/G4D-1 cakupannya lebih luas dari IGNORECASE. Pola `(a*)*foo`, `blog/(x\|)+`, `s/[\w.-]{1,255}`, dan
    `slug/[\w-]{1,500}` juga lolos simpan lalu mematikan `/` dan `/login`. Semua kelas pola terbukti di OE `v91` dan
    `v94`: upstream `/login` 200 dan `/OLD-PAGE` 301 ke `/new`. Ambang: `[\w-]{1,150}` dan `\w{3,200}` masih lolos.
  - G4B-1: mekanismenya dikoreksi. User Type non-standar dan konfigurasi atas Error Log memicu lewat `log_error` →
    insert Error Log, bukan `db_set`. Notification standar "Error Log" yang cukup di-enable saja sudah memicu.
  - G4B-4: `user_limited` ternyata punya write atas KT Timeline. Verifikator mengulang di KT Series yang read-only, dan
    hasilnya paritas di OE.
  - G4C-1: upstream terbukti di OE menjawab "Backup job is already queued" tanpa job kedua, sedangkan Karat membuat
    backup ganda.
  - G4E-3: dibuktikan di OE `v95` dengan atribusi worker per request. `clear_doctype_cache()` atau
    `clear_global_cache()` + jeda ±3 dtk menyegarkan kedua worker; dua worker bisa menyimpan `site_age` dari "hari"
    berbeda.
  - G4E-5: angka reviewer dikoreksi. Untuk W7b tunggu hanya ±2-10 dtk; kasus terburuk ±940 dtk (total ±3.633 dtk >
    3.300).

## 1. Daftar periksa per lensa

Status dan catatan berasal dari reviewer dan diringkas pencatat. Kolom "Temuan" merujuk bagian 2 dan 3; temuan dalam
kurung berarti butir itu menyentuh temuan dari butir lain.

### Lensa A: acceptance dan registri (S24, `check-m5-docs`, audit method)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| A1 | Peta acceptance 1-5 (`scripts/ci-acceptance-map.tsv`) vs SPEC.md:556-560, dan status `ci-stats.py` (dilewati, flaky, belum ada) | checked | Peta sesuai bunyi SPEC: 1 `desk-customize` + `desk-custom-field`, 2 `desk-user-role` + `desk-my-settings`, 3 log `scheduler_two_procs` + spec `desk-jobs-scheduler`, 4 `desk-timeline` (+ `two`), 5 log `acceptance5`. `ci-stats.py:348-373`: flaky/unexpected menjadi GAGAL, spec hilang "belum ada", spec yang semua test-nya dilewati "dilewati". Bagian ini tanpa masalah; celah sisi Karat yang tidak wajib ada di `--final` dicatat sebagai temuan | G4A-5 |
| A2 | Spec `@M5`: 19 test di 10 berkas, tag, `requireRestoredRun`, hasil acceptance per run di `history.tsv` | checked | Tag `@M5` per berkas 1+2+3+2+1+5+1+2+1+1 = 19. Dua `test.skip(isLiveOracle())` di `desk-jobs-scheduler` (rancangan plan 5.2). History W7b `20261219T163102Z`: acceptance 1-4 "ok oracle" dan "ok karat 3 test, 0 dilewati"; acceptance:3 log I0 9,5 dtk dengan 13/13 slot; acceptance:5 ok 274 dtk | – |
| A3 | Aturan 7b `stub_registry.rs`: `MILESTONE_BUTIR` vs SPEC, `butir_rujukan`, `langgar_7b` | checked | Baris 329-330, 355-361, 363-370, 388/392/396-397 (M5), 410-412, dan 552-580 cocok dengan isi SPEC. `butir_rujukan` mengambil milestone terkecil, dan Kepala gagal. Pengecualian: judul :381 diberi M6, padahal judul itu menyebut FR-CLI-5/9/10 di M5 (laten) | G4A-6 |
| A4 | Gerbang registri M5 (`KARAT_STUB_GATE=M5`): bawaan `ci.sh`, hasil, dan replika `check-m5-docs` | checked | `ci.sh:350/443`: bawaan `KARAT_STUB_GATE` = `MILESTONE`. `check-m5-docs` (replika aturan 6/7b yang diurai dari `stub_registry.rs`) memberi "gerbang M5 0 bertoken <= M5 dan 0 aturan 7b" di HEAD dan di W7/W7b. Biner uji `stub_registry` tidak tersedia (`target/debug/deps` sudah di-prune; membangun dilarang), jadi bukti Rust 15/0 diambil dari "rust ok" W7b. Override env `KARAT_STUB_GATE` tidak terekam di history, tetapi di pra-stempel/final `check-m5-docs` menegakkan aturan 6/7b secara mandiri | – |
| A5 | Baris yang berubah di gelombang 4: S-DESK-09, S-AUTH-13, S-DOC-20, S-HTTP-21 (jangkar, kelas, isi vs kode) | checked | S-AUTH-13: jangkar M6 :370/:412/:389 sah; penjaga terbukti di oracle (0 Email Account, template NULL); `reset_password`: rate limit lewat `MethodSpec` lalu `password_reset_mail_d4` sebelum `get_user_doc` (`account.rs:217-221`, `741-750`). S-HTTP-21: semua method kelas whitelisted tabel M5 (`User.populate_role_profile_roles`, `Role.replicate_role`, lima method Customize Form) nyata di `ops.rs:360-369`. Sisa S-DESK-09 dan S-DOC-20 sudah dirutekan (K-M5-63 a/c). Teks S-DOC-20 "sampai 4.300 digit tetap D-4" belum akurat untuk 310-4.300 digit sampai K-M5-63 c mendarat | – |
| A6 | 10 baris `3354f02` dan baris baru S23 (S-WWW-13): jangkar, kelas, klaim | checked | S-DOC-12: klaim "14 DocType tabel M5 Ported/Plain" cocok dengan `controller.rs:builtin`. S-DOC-10: bagian `view_log` tanpa jangkar sudah dirutekan (handoff-wave4 bagian 10 butir 6, K-M5-66). S-WWW-13 (baru di gelombang 4): jangkar "M7 masukan eksotis yang sudah fail-closed" tidak sah karena cakupan kegagalannya seluruh website. S-HTTP-02 diam-diam menahan `User.sign_up` modul M5 di bawah jangkar M6 | G4A-1, G4A-2 |
| A7 | Empat pengecualian S23 dihapus (S-META-09, S-QUERY-05, S-DOC-15, S-WWW-09): baris, komentar STUB, ADR 0003, hitungan | checked | Keempat baris tidak ada lagi di `docs/stubs.md`, tidak ada komentar `STUB <ID>` yang tersisa (hanya rujukan "dulu D-4"), dan keempatnya bertanda "*Status M5 gel. 4: baris dihapus S23*" di tabel ADR 0003. Pengecualian hidup di registri tinggal 10, tetapi `check-m5-docs` menghitung 14 | G4A-3 |
| A8 | `check-m5-docs.sh` mode kerangka/draf/pra-stempel/final, `--final` (stempel, anggaran 3300, acceptance) | checked | `--self-test` 61/0. Mode kerangka LULUS dengan 7 peringatan. Pemilihan mode benar: kerangka ditolak `--final`, dan mode eksplisit hanya bisa memperketat. `check_history` mencocokkan rev, menolak run yang tidak berturut-turut, memakai batas 3300 dtk, menolak uji DB yang dilewati, dan menolak baris `check-m5-docs` kerangka. Celah: M5-D23 c (`git diff rev_ci..HEAD` hanya docs/CHANGELOG/CLAUDE) tidak diperiksa, dan baris acceptance sisi Karat tidak diwajibkan | G4A-4, G4A-5 |
| A9 | Hunk `ci.sh` `stage_rust` `check-m5-docs` dan baris history | checked | `ci.sh:391-401`: `--self-test` lalu pemeriksa, dengan `return 1` bila gagal. Tahap berjalan di subshell `set -euo pipefail` di luar konteks kondisi (`run_stage`/`start_group` :810-817), jadi self-test yang gagal ikut menggagalkan tahap. Baris `rust:check-m5-docs` ada di W7/W7b | – |
| A10 | Audit method `oracle_methods.rs`: merge rekaman, `ADMIN_M5`, jangkar M6/M7 di gerbang M5, entri OE | checked | Kode dibaca: `REKAMAN` dua berkas, merge per method, `check_spec_anchor` min = gate+1, `registered()` lewat `resolve_override`, TSV pengecualian kosong. Rekaman m5 berisi 64 method, semuanya 200 (`getpage` 200/403). Dua entri OE dicatat di source. Uji tidak dijalankan ulang (tanpa build); bukti 5/5 dari tahap rust W7b. Keterbatasan sesuai rancangan: method di balik `run_doc_method` tidak diaudit per nama | – |
| A11 | Daftar 5xx tiruan M5 (E-18) lengkap dan sah | checked | Diulang dari log difftest W7b: 605 langkah di 175 skenario, M5 60/30 (tabel handoff-wave4 bagian 9 berjumlah 60). Tidak ada skenario baru sejak 13 Des tanpa label M5 yang punya 5xx tiruan (dua skenario M4 berasal dari `b750766`, pra-M5). 501 = 2 hanya dari skenario M6. Catatan: tabel S24 sebenarnya berjumlah 41 langkah, bukan 40 (tidak material) | – |
| A12 | Sapuan A7 `desk-sweep-m5`: nol 501/5xx/"Karat M1" ditegakkan; `JALUR_M6_M7` statis | checked | `watchErrors` (`helpers.ts:447-449`) mencatat setiap respons >= 500 tanpa kelonggaran; kelonggaran socket.io hanya untuk OE tanpa proksi. Daftar list memuat 15 DocType M5 (Has Role, Custom DocPerm, dan Customize Form lewat layar lain). Log "Karat M1:" diperiksa H9 `e2e-karat`. Sapuan tidak menjangkau `sign_up` (signup nonaktif di fixture) dan redirect website | (G4A-1, G4A-2) |
| A13 | ADR 0003 aturan D-4 sebelum commit tengah (K-M5-52) dan `reset_password` tanpa enumerasi | checked | ADR 0003:183-229 memuat aturan, penegakan, dan dua sisa (sudah dirutekan K-M5-63 b). Spot check `reset_password`: D-4 diperiksa sesudah rate limit dan sebelum `get_user_doc` (upstream `user.py:1415-1442`). Pemeriksaan per controller adalah tugas lensa B | (G4B-1, G4B-2) |
| A14 | `todo_registry` `DIR_DIPINDAI` dan TODO tak bernomor | checked | `DIR_DIPINDAI` 5 direktori ditambah `crates/**`. `grep` atas `git ls-files` untuk TODO/FIXME/XXX hanya menemukan kutipan upstream di string, doc, dan docs; tidak ada penanda tak bernomor | – |
| A15 | Kelengkapan method whitelisted modul M5 (probe Karat) dan klaim S-HTTP-21/S-DOC-12 | checked | Probe 90 method whitelisted dari 34 modul upstream M5 (user, role, user_permission, custom_field, customize_form, tag, todo, assign_to, share, like, form/utils, notification_*, permission_manager, scheduler, rq_job, submission_queue, error_log, scheduled_job_type, dan lain-lain) sebagai Guest ke Karat pribadi :19641. Hanya `frappe.core.doctype.user.user.sign_up` yang menjawab "Karat M1: method ..." | G4A-2 |

### Lensa B: tabel keamanan U5 dan perbaikan akun/Desk (G3-fix-u)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| B1 | U5 K1/DEV-46 (nama bukan str): fail-safe terpasang di semua jalur (`delete_doc`, `client.delete`, `delete_items`/`delete_bulk`, `delete_doc_json`, `assign_to`, `remove_attach`, `follow`, `share`, `get_open_count`), dan langkah skenario bertanda `deviation: DEV-46` | checked | `name_comparable` dipanggil di `delete.rs:100`, `assign_to.rs:71`, `share.rs:56`, `follow.rs:84`, `misc/notifications.rs:100`, dan `file_api` `remove_attach`. Ada 21 penanda `deviation: DEV-46` di 5 skenario (`write/delete/non_str_name`, `review_items_int_join`, `write/bulk/delete_items_bool_name`, `write/file/remove_attach_non_str`, `write/timeline/follow`). `assign_to` dengan nama int hanya dibuktikan uji DB `dev46_remove_nama_int_tanpa_efek`, dan baris DEV-46 menyebutnya. G4-A (dbdiff penuh `remove_attach_non_str`) sudah dirutekan K-M5-66, jadi tidak dilaporkan ulang | – |
| B2 | U5 K2/DEV-50 (`get_tagged_docs`, `get_documents_for_tag` disaring izin baca per baris) dan penanda deviation | checked | `timeline/tag.rs:can_read` menjalankan `has_permission(read, name)` per baris. `read/timeline/tags` punya 2 langkah `user_perm` ber-`deviation: DEV-50`. Teks DEV-50 sudah dikoreksi ORCH pasca-G3 (C5) | – |
| B3 | U5 K3/DEV-48 (method Customize Form yang menulis menuntut write) dan penanda deviation | checked | `customize_form.rs:require_write` sudah ada. Skenario tidak punya penanda `deviation: DEV-48` (0 berkas). Baris DEV-48 mencatatnya sendiri: fixture tidak punya role ber-read tanpa write Customize Form, dan buktinya uji integrasi `customize_two_appstate_perm.rs`. Bukan temuan; opsi skenario OE `isolation: reset` yang menyisipkan Custom DocPerm read (bagian 4.5) | – |
| B4 | U5 K4/DEV-49 (`rename_fieldname` `validate_column_name` sebelum DDL) dan penanda deviation | checked | `write/custom_field/rename_fieldname` punya 2 langkah ber-`deviation: DEV-49` (rename ke nama berspasi dan rename balik). Selisih dbdiff penuh skenario ini (G4-A) sudah dirutekan K-M5-66 | (G4E-1) |
| B5 | U5 K5-K11 (tiru): perilaku sama dengan oracle dan tanpa penanda deviation | checked | Oracle hidup (kunci bersama, token `user_limited`, GET) dibanding Karat :19642: `get_perm_info` (role System Manager, 113.522 byte, md5 sama), `get_all_roles`, `get_scheduler_status`, dan `get_fields_label` (KT Perm Target) identik. `get_open_count` User miliknya hanya beda count Activity Log (oracle 0, Karat 4), karena Karat pribadi berisi login reviewer, bukan beda kode (K11 tiru). K6 tidak di-port (S-QUERY-04). K7/K10 tidak diuji ulang (lensa C) | – |
| B6 | G3B-1: `reset_password` tanpa enumerasi (respons sama untuk user ada, tidak ada, nonaktif, Administrator), D-4 sesudah rate limit dan sebelum `get_user_doc` | unchecked | Jalur Email Account keluar sudah benar: dengan EA `default_outgoing=1`, `user_limited`, user tidak ada, dan `user_disabled` sama-sama 501 dengan pesan yang sama, lalu permintaan ke-4 dapat 429. Tetapi D-4 lain di jalur user aktif (pagar S-DOC-08 lewat `db_set` `reset_password_key`) membuka enumerasi lagi | G4B-1 |
| B7 | G3B-2: D-4 Security Alert sebelum commit tengah di semua jalur simpan User (`change_password`, `set_value` diri sendiri, `enabled=0` + `new_password`, Administrator `logout_all_sessions`, welcome) | checked | Karat :19642 dengan EA keluar. `change_password` Administrator atas `user_perm` (2 sesi), `set_value` `new_password` oleh `user_limited` atas dirinya, dan `set_value {enabled:0, new_password}` atas `user_perm`: ketiganya 501 "email Security Alert password diganti". `__Auth` tidak berubah, `tabSessions` tetap (`user_perm` 2, `user_limited` 2), `enabled` tetap 1. Kode: `validate.rs:163-169` (sebelum `check_enable_disable`), `update.rs:314` (sebelum `_update_password`), `welcome_mail_d4` di `update.rs:281` | – |
| B8 | Sapuan K-M5-52 controller/perintah lain bercommit tengah (endpoint `update_password`, `login_as`, perintah admin S22) dan aturan ADR 0003 | unchecked | Aturan ADR 0003 sudah ditulis (`b4a7f4d`, baris 183-225). Perintah S22 (`admin/user.rs`) dibaca dan sesuai. Sapuan hanya memeriksa D-4 khusus (email, `user_type`), tidak memeriksa pagar lifecycle S-DOC-08 (`guard.rs`). Endpoint `update_password` (`reset_user_data` sesudah `clear_sessions`) dan `login`/`login_as` (Activity Log sesudah `start_session`) melanggar aturan. Ini aspek baru, terpisah dari K-M5-63 b (S-AUTH-14) | G4B-2 |
| B9 | K-M5-45 (a) `run_doc_method` kwargs: `is_whitelisted`, izin baca, metode HTTP, `CONTROLLER_ATTRS` Role/User, `add_comment` | unchecked | `getattr_whitelisted`, `check_permission` read (v1 dt/dn dan docs), `MethodSet::DEFAULT` (tidak ada method controller upstream ber-`methods=` terbatas), dan `CONTROLLER_ATTRS` Role/User sesuai upstream. GET yang menulis di-rollback, paritas `app.py:448`: GET `add_comment` 200 tetapi Comment tidak tersimpan. Masalahnya ada pada cabang `add_comment` yang baru dibuka: pembaca bisa memalsukan `comment_email`/`comment_by`/`comment_type` tanpa keputusan U5 | G4B-4 |
| B10 | K-M5-45 (c) saran "Did you mean" dan (b) autoname sesudah Document Naming Rule | checked | (c) Oracle hidup vs Karat (dokumen User `user_limited`, GET `run_doc_method`) untuk `replicate_rol`, `get_fullnam`, `nope_method`, `new_passwor`, `save_customizatio`: 5/5 pesan AttributeError dan saran identik. (b) Hanya dibaca: `set_new_name_head`/`tail` dan uji DB `g3fixu_autoname_db`. Skenario `write/naming` sudah dirutekan K-M5-63 d | – |
| B11 | G3C-1/K-M5-49: `get_next` fail-safe DEV-45 (`sort_field` ber-mask atau permlevel tak terbaca diganti `creation`) | unchecked | Untuk nama field persis (`masked_note` → ktt-005) sudah benar, tetapi bisa dilewati lewat huruf besar atau lipatan Unicode karena identifier MariaDB tidak peka huruf. List view tidak terkena: `get_list` `order_by` `MASKED_NOTE` dijawab 403 | G4B-3 |
| B12 | G3-fix-a: race isi-sesudah-buang `karat-perm` `masked_fields` | checked | `fields.rs:284-301`: SET hanya bila transaksi belum menulis (A9). Sesudah SET ada cek ulang lewat `masked_fresh`, yang memakai `get_meta_uncached` (FreshRead G2D-1) dan role yang dibaca ulang. Bila berbeda, kunci dibuang dan hasil segar dipakai (pola `refill_checked`). Tidak diuji ulang hidup (uji deterministik `g3fixa_*` ada) | – |
| B13 | G3C-3/K-M5-50: cache `users_for_mentions` dan `user_groups` tiru upstream (invalidasi, `full_name` basi) | checked | Titik invalidasi sama dengan upstream: `user.py` 230 (`after_insert`), 374-377 (`on_update` `enabled`/`allowed_in_mentions`/`user_type`), `user_group.py` 24/27 (`after_insert`/`on_trash`), dan `clear_cache` penuh. `user.py:674` (`on_trash`) di Karat adalah D-4 S-DOC-21, jadi tidak ada celah. `mentions.rs:cached` memakai SET tanpa TTL dengan baca ulang, tanpa SET sesudah tulis. Hanya diperiksa lewat kode; bukti OE ada di handoff-g3fixu | – |
| B14 | K-M5-56: Version User menyimpan nilai Int berformat string | checked | Paritas. Upstream `version.py:get_diff` 180-183 memformat nilai lewat `get_formatted` hanya bila truthy (`formatters.py:104` Int → `cstr(cint(v))`), jadi nilai falsy tetap apa adanya. Karat :19642: `set_value` form 5 → `["2","5"]`, JSON 7 → `["5","7"]`, JSON 0 → `["3",0]` (int), form 12345 → `"12345"` tanpa pemisah ribuan. Ini sesuai logika upstream (`_fix_numeric_types` tidak dijalankan pada save). Sisi oracle butuh tulisan OE, tetapi tidak perlu karena kodenya jelas | – |
| B15 | G3C-2/K-M5-48: teks polos Comment tidak memicu D-4 S-DESK-09 (`getdoc`/`get_docinfo`) | checked | Karat :19642, `add_comment` `user_limited` lalu `getdoc` KT Timeline: 11 dari 12 teks polos umum memberi 200 (`5 * 3`, URL dengan `_` dan `&`, `~~`, kutipan `>`, `- [ ]`, `1)`, hard break, `#1`, `snake_case`/`__init__`/`*tebal*`). Hanya span kode berbatas dua backtick yang 501, sintaks eksotis yang memang tersisa di `check_syntax` dan S-DESK-09. Tautan dan gambar sudah dirutekan K-M5-63 a | – |

### Lensa C: CLI admin dan `/backups` (S22) serta G3-fix-j

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| C1 | `set-admin-password`: izin (CLI Administrator), prompt `getpass`, `update_password` + `clear_sessions(keep_current, force)` + `set_value` `last_password_reset_date`, D-4 sebelum commit tengah (K-M5-52) | checked | Jalur sama dengan `site.py:set_user_password`. Uji di Karat pribadi `karat_m5r43`: `--logout-all-sessions` membuat `tabSessions` Administrator 0, menulis Activity Log "Force Logged out by the user", mengisi `last_password_reset_date`, dan sid lama menjadi SessionExpired. Tidak ada D-4 di jalur bercommit tengah. Dua temuan soal prompt | G4C-3, G4C-4 |
| C2 | `add-system-manager`: alur `utils/user.py:add_system_manager` (insert, `add_roles` non-`AUTOMATIC_ROLES`, `update_password`), D-4 S-AUTH-13 sebelum commit, OutgoingEmailError ditangkap seperti `send_password_notification` | checked | `add-system-manager` user uji `--password --send-welcome-email` (tanpa Email Account): rc 0, user aktif System User, `reset_password_key` terisi, 28 Has Role (= Role selain Guest/All/Administrator/Desk User), dan Error Log "Unable to send new password notification", sama dengan upstream. Tanpa commit tengah; `SiteRunner` me-rollback bila ada galat | – |
| C3 | `set-config KEY VALUE -g/-p`: `ast.literal_eval`, koersi `update_site_config`, tulisan berkas | checked | Dibandingkan dengan Python 3.10.12 host. Int di luar u64 ditulis sebagai float, int sangat panjang memberi exit 2, hex > 128 bit ditolak. `1e999`, set, bytes, dan complex juga berbeda kelas galat dan exit code, di luar teks DEV-57 | G4C-2 |
| C4 | `clear-cache`: cakupan `frappe.clear_cache` + `clear_website_cache`, kunci persisten/cadangan | checked | `clear_site_cache` menyisakan `PERSISTENT_CACHE_KEYS`, termasuk `karat:jobs:*` dan `karat:sched:*`. Kunci status job baru S22, `karat:backups:files_job`, tidak ikut disisakan | (G4C-1) |
| C5 | `set-maintenance-mode on\|off`: nilai int 1/0, `get_site`, efek HTTP (S-HTTP-05) | checked | `update_site` menulis Int, bukan string, sama dengan upstream. Cache config 60 dtk Karat sama dengan `site_cache(ttl=60)` upstream. Mode baca-saja/SessionStopped nyata di `pipeline.rs:setup_maintenance` | – |
| C6 | `drop-site`: backup sebelum drop, pesan gagal + exit 1 tanpa `--force`, `get_root_connection`, DROP DATABASE/USER `'%'` dan host `select user()`, arsip `move()` | checked | Dijalankan sebagai pembersihan `karat_m5r43`: backup 4 berkas + `print_summary`, "Dropping site database and user", lalu arsip ke `--archived-sites-path`. Sesudahnya DB dan user `karat_m5r43` hilang. Akhiran arsip sama dengan `move()`. Prompt password root ikut G4C-4 | (G4C-4) |
| C7 | `version -f plain\|table\|json\|legacy` (golden cli.md 3.6) | checked | `bench version` di container oracle (`docker exec` baca saja di bawah kunci bersama) dan `karat version`: keempat format identik byte demi byte | – |
| C8 | `/backups*`: `only_for(System Manager, Administrator)`, `make_access_log` deferred, IndexError `/backups` dan `/backupsx`, `check_path_safety` (realpath, Error Log), `send_private_file` X-Accel, urutan dispatch | checked | `backups.rs:download_backup` cocok baris demi baris dengan `response.py:download_backup`: split `/backups/` pertama, path yang disajikan = `private/<path penuh>` seperti upstream, dan Forbidden tanpa Access Log. Dispatch di pipeline sesudah `/api/` dan sebelum `/private/files/`. Skenario `read/backups/*` (25 langkah) membandingkan header X-Accel. Jalur 200 dengan berkas nyata tidak dibandingkan ke oracle (oracle tanpa backup), tetapi memakai `accel_redirect` yang sama dengan `/private/files` | – |
| C9 | `get_backup_files`, `fetch_latest_backups` (`only_for` System Manager), `get_backup_encryption_key` K7, `delete_downloadable_backups` (`cleanup_old_backups`) | checked | Urutan string waktu stabil turun dan `py_head(backup_limit)` sesuai. `backup_limit` None → 0 juga terjadi di upstream (`_fix_numeric_types`). `get_recent_backup` memakai glob dan `backup_time`. `get_backup_encryption_key`: `user_limited` 403, `user_sysmgr` mendapat kunci, ditulis sekali (K7 tiru). Pengelompokan `rsplit` dan ctime `delete_downloadable_backups` sama | – |
| C10 | `schedule_files_backup`/`backup_files_and_notify_user`: paritas `get_jobs(site, queue='long')` (antrean + job berjalan), enqueue long, job backup + OutgoingEmailError | checked | Ada beda teramati (K-M5-65 b): penanda job berjalan disimpan di cache site dan terhapus `clear_site_cache`, sehingga job kedua di-enqueue selagi job pertama masih started. Selain itu jalur job sama: 4 berkas lalu OutgoingEmailError | G4C-1 |
| C11 | Acceptance 5 dan tahap `backup-rt`: tidak ada lulus palsu, pembanding ketat, penempatan CI (K-M5-61 f) | checked | `acceptance5.sh` memakai `set -euo pipefail`. `sama_isi` (CHECKSUM semua tabel + tabSingles beraturan), `skema_dbdiff` (`schema --against` + dbdiff penuh), dan manifest berkas menyalakan `gagal=1`. Baris akhir GAGAL bila ada satu pun gagal, dan pemeriksa HTTP `raise SystemExit`. Tahap `backup-rt` ada di `full`, dan `karat-cli:admin` ada di `CI_HEAVY_DB_TESTS`. Bukti lulus diambil dari laporan G4 (2x + gladi) | – |
| C12 | G3D-1: pagar slot hanya untuk pandangan `last_execution` basi, enqueue ulang sesudah gagal sebelum Start/abandon/hapus, purge slot saat restore/partial-restore, acceptance 3 | checked | Logika Lua (stored `<slot>:<n>`, n > seen dan n <= now) benar. `ended_seq` dibaca sebelum `load_snapshot` (pool autocommit, jadi segar). Satu-satunya titik masuk produksi (`Scheduler`, `scheduler.rs:1109-1123`) mengisi `ended_seq`. `enqueue.lua` membuang field `sched_*`. `purge_slots` hanya prefix DB sendiri. Acceptance 3 lulus 3x di G4 | – |
| C13 | G3E-1 escape `"` berkas opsi DEV-51 dan G3E-2 SameFileError | checked | `mariadb.rs:defaults_content` meng-escape `\` lalu `"`, `\n`, `\r`, `\t`, sesuai `remove_end_comment`, dengan uji `my_print_defaults`. `restore.rs:extract_files` memakai `(st_dev, st_ino)` sebelum salin, dan pesannya memakai repr seperti `shutil` | – |
| C14 | G3E-3 SIGINT/SIGTERM/SIGHUP backup/restore/partial-restore (child dimatikan, plaintext dihapus dan `.gpg` kembali, berkas opsi 0700/0600, exit seperti click) | checked | `signals.rs`: registri di bawah satu kunci; `fire` mematikan child lalu menjalankan pembersih LIFO. SigIgn dihormati. SIGINT memberi "Aborted!"/exit 1, SIGTERM/SIGHUP 143/129 (dicatat di handoff). `drop-site` juga memasang `install()`. Tidak ditemukan celah | – |
| C15 | G3A-1 `cint` teks > 4.300 digit (`PY_INT_MAX_STR_DIGITS`), jalur kedua S-DOC-20, pemanggil lain | checked | Semantik `py_int_digits` sesuai CPython (nol depan dihitung, `_` dibuang), lalu jatuh ke float. `num.rs:cint` dan `boot/query.rs` ikut. `www/settings.rs:cint_or` dan `num.rs` untuk 310-4.300 digit memberi 0: sudah dirutekan K-M5-63 c, tidak dilaporkan ulang | – |

### Lensa D: `dateutil`, `sqlparse.format`, dan regex Python (S23)

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| D1 | Korpus emas dateutil: cakupan (dayfirst/yearfirst bawaan Frappe), determinisme, uji berjalan penuh di `make check` (tidak `#[ignore]`), pemanggil meneruskan dayfirst seperti upstream | checked | `gen_dateutil_corpus.py` memuat FIXED, 1.200 kasus terstruktur, dan 1.500 kasus acak; setiap teks diuji dengan dayfirst False/True, tiga default (19 Des, 31 Jan, 29 Feb), dan 7 pembungkus Frappe. `tests.rs` membandingkan 12.445 baris dan hanya membolehkan paling banyak 3 baris dilewati (assert). Tidak ada `#[ignore]`. Pemanggil memakai `dayfirst=false`, kecuali `widgets.rs:979` yang meniru `format_date(parse_day_first=True)` `dashboard_chart.py:218`; ini sama dengan `data.py:getdate(parse_day_first=False)`. `yearfirst` tidak pernah dipakai Frappe | – |
| D2 | Zona waktu: offset, nama tz (`time.tzname` oracle UTC → tzlocal), tz-aware sampai str/SQL; S-DOC-22 | checked | `mod.rs:TzInfo` dan `Parsed::utcoffset` meniru `call_utcoffset` CPython (ValueError di luar 24 jam). Lewat konversi between, offset dibuang karena strftime/`escape_datetime` tanpa `%z`, sama dengan `db_query.get_between_date_filter` dan `query.py`. Probe Guest baca saja oracle vs Karat (`/api/resource/KT Public`, `creation` between) di bawah kunci bersama: delapan variasi zona waktu (`EST`, `UTC`, `+2500`, `+05:30:15.5`, `GMT`, `-0000`, `T...Z`, `+0700`) semuanya sama (status dan jumlah baris). S-DOC-22 hanya ada di `validate.rs:py_datetime`, sebelum tulisan apa pun | – |
| D3 | Unicode/non-ASCII: predikat `isalpha`/`isdigit`/`isspace` Python di lexer, digit non-ASCII sampai int/float | checked | `lex.rs` setia baris demi baris dengan `_timelex.get_token` di image (NUL dilewati, aturan koma len >= 2, pecah ulang `_split_decimal`). `pystr` memakai tabel ALPHA/DIGIT/DECIMAL Python. Probe e2e: angka Arab-Indik 200 n=3, fullwidth 200 n=0, superskrip 417, NBSP dan U+3000 sebagai pemisah: oracle dan Karat sama | – |
| D4 | Angka ambigu dan tahun dua digit (`convertyear`, `ParseEnv.current_year`) | checked | `ParseEnv.current_year` diambil dari jam (D-2 ditulis: oracle memakai tahun saat impor). Korpus mematok tahun 2026. Probe e2e `1/2/75` (2075, n=0), `1/2/76` (1976, n=3), `1/2/26 10:00`, `26-12-01`, `12.1.2026`, `1-Dec-26`: sama dengan oracle | – |
| D5 | Detektor D-4 untuk masukan di luar korpus (cabang yang tidak di-port harus D-4, bukan hasil diam) | checked | Port dateutil mengklaim subset utuh untuk Frappe: `tzinfos`/`fuzzy`/`ignoretz` memang tidak pernah dipakai. Satu-satunya D-4 adalah S-DOC-22. Grep `unwrap_or`/`saturating` di `parser.rs`/`num.rs`: `PyInt` menyimpan teks tepat untuk nilai jenuh, dan konversi offset raksasa memberi OverflowError. Tidak ada fallback diam yang terlihat. 30 masukan tepi di luar korpus lewat probe e2e: 0 beda | – |
| D6 | Kelas dan teks galat (ParserError, OverflowError, ValueError, InvalidOperation) dan pemetaan Frappe (`getdate` 417 Invalid Date, `get_datetime` 500) | checked | `data.rs:getdate` memetakan ParserError ke ValidationError bertitel Invalid Date dan meloloskan galat lain, sama dengan `data.py:getdate`. `get_datetime` meloloskan semuanya. `get_timedelta`/`get_time` memakai fallback "day"/"hour must be in". Probe: `Sept 31 2026`, `2026-12-01 25:00`, `2026.12.01 10.30` memberi 500 ParserError di kedua sisi; `2026-02-29`, `99999-1-1`, `1e5` memberi 417 dengan pesan sama | – |
| D7 | `sqlparse.format` untuk `sanitize_column`: komentar, huruf kata kunci, tabel kata kunci, regex IGNORECASE kata terlarang | checked | `sqlparse.rs:sanitize_column` = `data.py:_sanitize_column` cabang mariadb. `MARIADB_SPECIFIC_COMMENT`, regex karakter terlarang, kedua cabang `ifnull`, dan `ci_eq` meniru `_ignorecase_fixes` sre (ı/İ, ſ, Kelvin). Korpus 4.131 kasus (pohon token, format, `_sanitize_column`) sama persis. Satu-satunya pemanggil: `naming/rule.rs:210` | – |
| D8 | sqlparse batas `MAX_GROUPING_DEPTH`/`TOKENS` dan biaya masukan besar | checked | Konstanta 100/10.000 di-port, dan korpus memuat kasus batas (`gen_sqlparse_corpus.py:208`). Masukan dibatasi panjang field kondisi DNR (140), jadi `MAX_GROUPING_TOKENS` tidak tercapai lewat jalur M5. Tidak ada risiko DoS baru | – |
| D9 | Terjemahan `pyre` ke fancy-regex: `$` Python, `re.match` berjangkar, `\d\w\s` Unicode, flag inline, lookbehind, kondisional, atomik/possessive | checked | `emit_at`: `$` menjadi `(?=\n?\z)`, `\Z` menjadi `\z`, `\b`/`\B` lewat kelas `py_word_char`. `is_match` = `find_from_pos(0)` lalu start == 0; leftmost-first di posisi 0 sama dengan sre. Uji e2e Karat pribadi (simpan `route_redirects`, GET Guest) melawan Python 3.14.8 di container `--rm --network none`, 14 pola di luar korpus: `\w`/`\d` Unicode, `(?x)`, possessive, atomik, `\b`, kondisional, lazy, lookbehind, backref, `(?a)`, `\W`/`\w` Thai, `\s` U+3000: 0 beda | – |
| D10 | Backtracking/ReDoS dan batas ukuran fancy-regex (galat saat match dan saat build) | checked | Backtrack: `(a\|aa)+$` dan `x(a\|aa)+$` untuk path sampai 34 karakter dijawab 404 dalam 0,013-0,022 dtk di Karat, sedangkan Python 0,24 dtk pada n=30 (Karat tidak lebih buruk; kandidat "pencarian tak berjangkar" gugur). Batas ukuran NFA (kelas `\w` Unicode yang dibentangkan) gagal untuk pola slug lazim yang lolos validasi simpan: semua halaman web 501, dan kompilasi diulang di setiap request | G4D-1, G4D-2 |
| D11 | `validate_redirects` S-HTTP-24 (d): teks "Invalid redirect regex in row #idx", idx dari 0, `except Exception`, urutan validate lalu `_sanitize_content` | checked | `website_settings.rs:91-117` vs `website_settings.py:131-139`: teks, enumerate dari 0, `None.strip` (AttributeError), target bukan str, dan template sama. D-4 `\N{...}` jatuh sebelum tulisan (probe: simpan 501). Tetapi `check_redirect` hanya mem-parse (`pyre.rs:1477`), tidak menerjemahkan dan tidak membangun fancy-regex, sehingga pola yang tidak bisa dievaluasi Karat tetap tersimpan | G4D-1 |
| D12 | `re.sub`: template (`\1`, `\g<0>`), `must_advance` sre, grup tak ikut = `''`, `location_with_query` | checked | `redirect.rs:sub` meniru `pattern_subx`: kecocokan kosong sesudah kecocokan tak kosong, `nonempty` `(?:X)(?!\G)`, dan maju satu karakter. Korpus 17.680 kasus. Probe e2e `z(x*)` → `/exxxx`, `q(.{0,3})(.*)` → `/qdefabc`, kondisional → `/cond`: sama dengan Python. Pemisah `?`/`&` `raise_redirect` sama | – |
| D13 | Empat baris pengecualian dihapus jujur (S-META-09, S-QUERY-05, S-DOC-15, S-WWW-09); baris baru S-DOC-22/S-WWW-13; S-HTTP-24 (d) dan rujukan S-DOC-12 | checked | `docs/stubs.md` tidak lagi memuat keempat ID; tidak ada penanda STUB tersisa di crates (grep hanya menemukan komentar "dulu D-4"); ADR 0003 baris 262/280/283/302/330/332/333/335 bertanda "baris dihapus S23"; S-HTTP-24 menyebut (d) di-port; S-DOC-12 tidak lagi menyebut S-DOC-15. Satu catatan: teks dan triase S-WWW-13 tidak jujur soal radius kegagalan dan klaim "pola redirect lazim ada di subset" | (G4D-1) |
| D14 | Notice python-dateutil 2.9.0.post0, sqlparse 0.6.0, Pygments 2.21.0, tambahan CPython | checked | Teks LICENSE diambil dari image (`docker --rm --network none`) lalu dibandingkan per baris dengan `THIRD_PARTY_NOTICES.md:1662-1790`. dateutil 44 baris: 39 sama, 5 berbeda hanya karena alamat email dibuang (K-M5-2; nama pemegang hak cipta tetap). sqlparse 22/22 (selain email). Pygments 21/21. Ringkasan perubahan Apache 4b ada. dist-info dateutil tanpa berkas NOTICE | – |
| D15 | Cache Redis `website_redirects[path or '/']` dan Error Log "Broken Redirect" | checked | `redirect.rs:resolve_redirect` membaca cache sebelum loop dan menulis dict/False sesudahnya, dengan kunci `path or '/'`, seperti `path_resolver.py:141-198`. Invalidasi saat simpan Website Settings terbukti: `/login` yang sudah ter-cache False langsung terkena aturan baru sesudah simpan. Broken Redirect hanya untuk aturan i > 0, dan hook frappe selalu mendahului. Skenario `redirect_regex` lulus OE vs Karat (handoff-s23) dan di W5 G4 | – |

### Lensa E: harness, CI, dan bench (G3-fix-h, S25, G3-fix-d) serta rute K-M5-66

| Butir | Isi | Status | Catatan reviewer | Temuan |
| --- | --- | --- | --- | --- |
| E1 | O5 penghalang log: baris D-4 yang terlambat (task terdaftar sesudah respons, siklus sesudah 504, job worker) teratribusi ke skenario pemicunya, dan H5 tetap tegas | checked | `karat-http/src/log_barrier.rs:mark` menunggu `tasks::drain` sebelum siklus penanda didaftarkan (`pipeline.rs:80-82`). Semua spawn non-uji lewat `tasks::spawn` (`pipeline.rs:89`, after-response `lib.rs:120-130`, realtime `server.rs:315`). Serve dan worker menulis ke satu log O_APPEND (`difftest.sh:105-113, 400`). Antrean Karat dihitung LLEN + ZCARD started (`jobs_karat.rs:57`), dan worker menulis baris galat sebelum ack. `runner.rs:1182-1238` menambahkan ekor log ke langkah terakhir. Uji `o5_baris_d4_terlambat_milik_skenario_pemicu` mencakup jalur "later" dan "enqueue". Sisa risiko di bagian 4.5 (memo O3). W7b: 675 penanda, 0 gagal | – |
| E2 | O5 jalur gagal: tanpa penanda, idle=false, atau request penanda gagal menghasilkan GAGAL D4-LOG tegas di skenario bergerbang (termasuk langkah DEV) lalu jatuh ke `END_PAUSE`; skenario realtime tetap memakai `END_PAUSE` | checked | `runner.rs:1189-1213`: status langkah terakhir dipaksa Fail bila strict, juga untuk langkah DEV; tanpa langkah, galat masuk `setup_error`. Uji `o5_tanpa_penanda_gagal_tegas` memeriksa (M3, gate 4) tegas dan (M5/gate 4, M3/gate 3) laporan, ditambah varian DEV. `barrier_mark` mencocokkan id persis lewat JSON (`logattr.rs:107-122`). `history.tsv` W7b: `log_barrier=675x/5.4s/0gagal`; `END_PAUSE` 4,2 dtk dari skenario realtime | – |
| E3 | G3A-2 (K-M5-51): langkah `write/customize/validation_errors` dipecah tanpa melonggarkan (`expect_same`, `db_check`, tanpa aturan dbdiff atau DEV baru) | checked | `6a04263` hanya menambah langkah 12 (`expect_same [status, body]` + `db_check` Property Setter/Custom Field) dan komentar yang merujuk `customize_form.py:delete_custom_fields`. Tidak ada langkah atau aturan yang dibuang. W7b: self-check dan oracle vs Karat LULUS, segmen sebelum dan sesudahnya LULUS | – |
| E4 | K-M5-45 (d): `DdlSnapshot` membaca isi "sebelum" dari pristine hanya untuk tabel yang checksum-nya saat begin sama dengan pristine | checked | `DdlSnapshot::finish`: `pristine_at_begin` mensyaratkan CHECKSUM saat begin = pristine; tabel `ddl_tables` dibaca dari pristine; tabel lain lewat `pre_rows` atau snapshot. Benar karena sisi baru saja di-reset dan pristine tidak berubah. Sisa di bagian 4.5 (tabel tidak pristine yang dibangun ulang `ALGORITHM=COPY`; saat ini tidak terjangkau). `unique_orphan` LULUS di W7b | – |
| E5 | Usulan G3-fix-b (A9, K-M5-9): penjaga Drop membuang kunci Redis `karat_test_*` di jalur gagal (panik) | checked | `29a1b77`: `A9Keys` di 7 crate memakai klien di thread dan runtime `current_thread` sendiri; galat hapus hanya dicetak, drop tidak panik. Uji negatif `a9_penjaga_membuang_kunci_saat_uji_panik` membandingkan dengan dan tanpa penjaga (`rate_limit.rs:238-280`). `worker.rs` memakai prefix DB site CI (bukan `karat_test_*`) dan dibersihkan di setup. Redis 6320 saat review: 0 kunci `karat_test_*`. SIGKILL atau OOM tetap di luar jangkauan Drop. Duplikasi sudah dirutekan ke M7 (K-M5-65 c) | – |
| E6 | E11: `ciopt_stale_reason` ikut memeriksa `rust-toolchain(.toml)` dan `.cargo/config(.toml)` | checked | `difftest.sh` `ciopt_cfg_sig` membuat sidik sha256 isi empat berkas di akar repo; stamp tanpa `cfg=` dianggap basi; `ciopt_build` membaca rev dan cfg sebelum build. Kasus 10c `ci-parallel-test.sh` lulus. Catatan tanpa temuan di bagian 4.5 (config Cargo induk/`$CARGO_HOME`, `RUSTFLAGS`). W7 gagal karena commit di tengah run, dan penjaga O2b bekerja sesuai rancangan | – |
| E7 | K-M5-55: ronde pemanasan serentak P1 (G3-fix-d) tidak menyembunyikan kegagalan sisi Karat | unchecked | Pemanasan dijalankan juga ke target Karat dan tidak dinilai. Kegagalan Karat pada burst dingin pertama tidak terlihat. Di dua run sejak `0862187`, Karat 16/16 di kedua ronde, jadi belum ada kegagalan yang tersembunyi | G4E-4 |
| E8 | Angka gladi W7 dan W7b per tahap, total, dan ringkasan `ci-stats` sesuai `history.tsv` | checked | `history.tsv` W7b: oracle 7 + rust 317 (‖ e2e-oracle 314) + audit 2 + difftest 2.365 (self-check 1.401 + ovk 940 + roundtrip 20 + oracle-final 4) ≈ 2.691, total 2.693 dtk. `ci-stats.py --milestone M5`: "di dalam anggaran, sisa 607 dtk". `BUDGETS` M5 = 3300 (`ci-stats.py:60`) dan `check-m5-docs.sh:138` sudah 3300. Segmen L7-04: 104 diambil, 101 LULUS, 3 GAGAL | – |
| E9 | Proyeksi tiga run penutupan S26b (±2.700-2.850 dtk) memasukkan biaya perbaikan G4-A dan G4-B | unchecked | Dasar dan komponennya cocok: `ciopt` dingin +0-70 dtk, ±0,5 dtk per titik dbdiff penuh (54,7 dtk/105 titik), reset ±0,3 dtk. Bentuk "tunggu" penjaga tengah malam yang diizinkan K-M5-66 butir 3 tidak ikut dihitung, padahal masuk total dinding yang dinilai anggaran | G4E-5 |
| E10 | S25: `bench.sh` titik T11/T12 dan mode memori M5a-M5d (putusan < 150 MB, keabsahan siklus M5d) | unchecked | T11/T12 (`bench.sh:150-171`) sama dengan skenario `read/bench/*`. Urutan memori M5 sebelum M3/M4 benar. Data gladi `s25k`/`s25mem`/`s25m5d`: M5d 99-111 MB, pertumbuhan mendatar (200 siklus +40 MB, 50 siklus +38 MB). Celahnya: putusan M5d tidak memakai `m5d_non2xx` | G4E-6 |
| E11 | `scripts/heavy.sh`: kunci giliran bersama, `HEAVY_NOLOCK` untuk proses hidup lama, panggilan bersarang, scope memori | checked | fd 9 flock diwarisi lewat exec ke `systemd-run --scope`, jadi kunci dipegang sampai pohon proses selesai. `HEAVY_HELD=1` mencegah kebuntuan pada panggilan bersarang. NOLOCK tidak mengambil kunci dan tidak menimpa `.owner`. Worktree memakai kunci clone utama (`git-common-dir`). Catatan tanpa temuan di bagian 4.5 | – |
| E12 | K-M5-61 e/f di `ci.sh`: kunci `log_barrier_*` masuk baris W7 `history.tsv`; `karat-cli:admin` dipindah ke `CI_HEAVY_DB_TESTS` tanpa menghilangkan uji | checked | `53cd920` `jobs_history` menambah `log_barrier=<n>x/<dtk>s/<gagal>gagal` (W7b `675x/5.4s/0gagal`; self-check `0x`). `ci.sh:206` menunda `karat-cli:admin` hanya bila tahap `rust-db` ikut run (`CI_HEAVY_DEFER`). W7b `rust-db:uji` memuat `karat-cli:admin`, ok (285 dtk) | – |
| E13 | K-M5-66 G4-A rute (a) menurut `suite.rs`: isolasi skenario ber-DEV benar dan tidak melonggarkan pembandingan (termasuk skenario tanpa DEV) | unchecked | Dbdiff skema skenario tidak membandingkan definisi dan posisi kolom baru, jadi isolasi `rename_fieldname` menghapus satu-satunya pembanding definisi skema, dan teks DEV-49 tidak akurat. Kriteria "langkah ber-deviation" tidak bisa ditentukan statis; tafsir luas mengeluarkan 12 skenario `write/` yang kini lulus segmen. Ketiga selisih W7b sendiri memang akibat DEV-nya (`login_fail_cold_cache` hanya `owner`/`modified_by` DEV-54; `remove_attach_non_str` tabFile/Comment/Deleted Document DEV-46) | G4E-1, G4E-2 |
| E14 | K-M5-66 G4-B rute (a) menurut `frappe/utils/caching.py`: `frappe.clear_cache()` di oracle sebelum oracle vs Karat ditambah penjaga tengah malam memperbaiki `boot.telemetry_site_age` | unchecked | `frappe.clear_cache()` penuh hanya mengosongkan `_SITE_CACHE` proses pemanggil dan tidak menerbitkan `clear_persistent_cache`. Penjaga yang hanya menjaga oracle vs Karat juga tidak cukup. Oracle (baca, di bawah kunci bersama): Administrator dibuat 2026-12-07 07.49, `time_zone` Asia/Jakarta, cocok dengan nilai 13 dan 14 | G4E-3 |
| E15 | K-M5-60: dokumen dan pemeriksa M5 memakai anggaran 55 menit, bukan 45 | unchecked | `ci-stats.py` dan `check-m5-docs.sh` sudah 3300. `docs/m5/ci.md:371` (W1) dan `:807` (bagian 8 butir 6) masih menyebut tiga run penutupan M5 "≤ 45 menit" | G4E-7 |

## 2. Temuan mentah per lensa

Ditulis dari laporan reviewer. Severity di sini usulan reviewer; putusan dan severity akhir ada di bagian 3. Bukti
lengkap ada di scratch reviewer (`progress.md` per lensa).

### Lensa A

**G4A-1** (butir A6; usulan **major**, registry-docs; butuh verifikasi tulis). S-WWW-13: satu redirect `(?i)` yang
diterima Website Settings membuat seluruh website, termasuk `/login`, 501 untuk semua user; jangkar "M7 masukan eksotis
yang sudah fail-closed" tidak sah. Path: `crates/karat-desk/src/www/redirect.rs`,
`crates/karat-doc/src/website_settings.rs`, `docs/stubs.md`. Upstream:
`frappe/website/path_resolver.py:PathResolver.resolve` (`resolve_redirect` untuk setiap path selain desk) dan
`resolve_redirect` (`re.match` per aturan, `except re.error` → log);
`frappe/website/doctype/website_settings/website_settings.py:validate_redirects` 131-139 (`re.compile` + `re.sub`;
`(?i)` diterima). Bukti: Karat pribadi :19641 (`karat_m5r41`, biner `target/debug` G4): PUT Website Settings
`route_redirects` `[{source: "(?i)old-page", target: "/new-page"}]` sebagai Administrator → 200, baris tersimpan.
Sesudahnya `/login`, `/me`, `/update-password`, `/old-page`, dan `/OLD-PAGE` 501 untuk Guest dan Administrator; `/desk`
Guest 301 ke `/login`. Isi 501: NotImplementedError "Karat M1: regex redirect: regex dengan flag IGNORECASE". Penyebab:
`redirect.rs:318-324` mengembalikan `ctx.not_implemented` untuk SELURUH request bila `match_rules` bertemu pola
Unsupported, sedangkan `website_settings.rs:108-112` hanya menolak saat simpan untuk Unsupported tingkat parser
(`\N{...}`, nama grup non-ASCII, sarang > 100), bukan IGNORECASE atau batas fancy-regex. Upstream menerima `(?i)`, dan
`re.match('(?i)old-page$', 'login')` tidak cocok, jadi `/login` dirender normal. `docs/stubs.md:64` S-WWW-13 berjangkar
"M7 hardening SPEC.md:577 (masukan eksotis yang sudah fail-closed, aturan K32)" tanpa menyebut cakupan kegagalan.
Menurut alasan K-M5-48 (G3C-2), kegagalan seluruh layar untuk semua user yang dipicu masukan sah bukan "eksotis yang
sudah fail-closed". Aspek baru: tidak ada di K-M5-61..66 (K-M5-65 f hanya calon laporan bug grup bernama upstream).
Saran: (1) port IGNORECASE untuk pola yang lipat hurufnya ASCII (fancy-regex mendukung `(?i)`), D-4 cukup untuk lipat
huruf non-ASCII sre; (2) pindahkan SEMUA syarat Unsupported tingkat match (terjemahan fancy-regex, grup kosong berulang,
batas backtrack) ke `validate_redirects`, supaya D-4 jatuh saat simpan tanpa tulisan; (3) untuk baris lama di DB hasil
migrasi, tetapkan perilaku yang tidak mematikan seluruh website, atau tulis cakupan kegagalannya dengan jujur di
S-WWW-13 dan putuskan jangkarnya lewat ORCH (pola K-M5-48); (4) skenario `write/` `isolation: reset`: simpan `(?i)` lalu
GET `/login` dan path yang cocok, OE vs Karat. Sama dengan G4D-1 (lensa D).

**G4A-2** (butir A15; usulan minor, registry-docs; tanpa verifikasi tulis). `frappe.core.doctype.user.user.sign_up`
(modul controller User, tabel M5 SPEC.md:411) tidak terdaftar dan jatuh ke D-4 S-HTTP-02 berjangkar M6 tanpa disebut di
registri; oracle 417 vs Karat 501. Path: `docs/stubs.md`, `crates/karat-desk/src/user_admin/account.rs`,
`docs/m5/users.md`. Upstream: `frappe/core/doctype/user/user.py:sign_up` 1321-1345
(`@frappe.whitelist(allow_guest=True)`; `is_signup_disabled()` → `frappe.throw` "Sign Up is disabled"). Bukti: probe 90
method whitelisted modul M5 sebagai Guest ke Karat pribadi: hanya `sign_up` yang menjawab "Karat M1: method
frappe.core.doctype.user.user.sign_up" (501 NotImplementedError). Oracle hidup di bawah kunci bersama (GET Guest yang
berhenti sebelum tulisan): 417 ValidationError "Sign Up is disabled" (Website Settings `disable_signup=1` di fixture).
Baris S-HTTP-02 (`docs/stubs.md:50`) mencantumkan semua method `user.py` yang sudah di-port, tetapi tidak menyebut
`sign_up`. Kolom "Dihapus di"-nya "M6 (FR-SDK-3 SPEC.md:385; method controller SPEC.md:412)", padahal User ada di baris
M5 SPEC.md:411. `docs/m5/users.md:735` menjadwalkannya "M7 SPEC.md:81", tetapi SPEC.md:81 hanya memuat Data Import,
email masuk, OAuth provider, social login, LDAP, dan 2FA, bukan sign-up website. Aturan 7b mesin tidak melihat ini
karena penahannya baris generik. Saran: port `sign_up` (cabang `disable_signup`, "Already Registered"/"Registered but
disabled", batas `max_signups_allowed_per_hour`; insert User memakai jalur M5 yang ada, dan email selamat datang tetap
D-4 S-AUTH-13), atau tulis baris/bagian eksplisit dengan jangkar yang diputuskan ORCH (mis. modul website non-goal
SPEC.md:74 bila memang dianggap begitu). Tambah `sign_up` ke daftar S-HTTP-02 atau ke uji sapuan method modul M5.

**G4A-3** (butir A7; usulan minor, registry-docs). `check-m5-docs` menghitung 14 pengecualian biaya bernama, termasuk 4
baris ADR yang sudah "baris dihapus" S23; registri hanya memuat 10. Path: `scripts/check-m5-docs.sh`,
`docs/adr/0003-stub-m1-melewati-m4.md`. Bukti: `check-m5-docs.sh:182-187` `adr_table` mengambil semua baris `| S-` di
bagian "Pengecualian biaya bernama", dan :410/:425 memakai `len(exc)`. ADR 0003 masih memuat S-DOC-15, S-META-09,
S-QUERY-05, dan S-WWW-09 bertanda "*Status M5 gel. 4: baris dihapus S23*". Baris registri ber-"pengecualian biaya
bernama" berjumlah 10 (S-HTTP-13, S-HTTP-19, S-HTTP-21, S-BOOT-29, S-QUERY-08, S-DOC-13, S-DOC-20, S-DOC-21, S-DESK-03,
S-DESK-06). Keluaran pemeriksa dan baris history W7b: "registri 66 baris (...), 14 pengecualian". Di pra-stempel/final,
:472-474 membandingkan angka "k pengecualian biaya bernama" di `report.md` dengan 14, sehingga laporan M5 dipaksa
menulis 14, padahal 4 di antaranya sudah di-port. handoff-s24 bagian Registri juga menulis 14. Saran: hitungan
mengecualikan baris yang selnya memuat "baris dihapus" (sama dengan `stub_registry.rs:1177`), atau menghitung baris
registri ber-"pengecualian biaya bernama"; tambah kasus `--self-test` dengan baris ADR bertanda dihapus; laporan M5
menyebut "10 aktif (4 di-port S23)".

**G4A-4** (butir A8; usulan minor, harness-false-pass). `check-m5-docs --final` tidak memeriksa M5-D23 c: commit
sesudah `rev_ci` boleh menyentuh kode asal frasa "git diff --name-only" disebut. Path: `scripts/check-m5-docs.sh`.
Bukti: M5-D23 c (`decisions.md:237`): commit stempel S26b sesudah tiga run hanya menyentuh `docs/`, `CHANGELOG.md`, dan
`CLAUDE.md`. `check-m5-docs.sh:304-307` `check_history` hanya mensyaratkan teks "git diff --name-only" ada di bagian 13
laporan, dan kepala berkas :23 menyebut "disebut". Tidak ada subprocess `git diff <rev_ci>..HEAD`. Akibatnya perubahan
`crates/` atau `scripts/` sesudah tiga run lulus diloloskan `--final`, dan penjaga yang tersisa hanya `ci.sh rust` untuk
HEAD akhir (tanpa e2e/difftest). Insiden W7 (commit di tengah run) menunjukkan risikonya nyata. Saran: di mode final
jalankan `git -C <root> diff --name-only <rev_ci>..HEAD` dan gagal bila ada path di luar `docs/`, `CHANGELOG.md`,
`CLAUDE.md`; cocokkan juga dengan daftar di bagian 13; kasus `--self-test` lewat repo git sementara (pola self-test
`check-m4-docs`).

**G4A-5** (butir A1; usulan minor, harness-false-pass). `--final` menerima acceptance 1, 2, 4 hanya dari baris oracle:
baris acceptance sisi Karat tidak diwajibkan, dan `ci.sh` diam-diam melewatkannya bila laporan JSON Karat tidak ada.
Path: `scripts/check-m5-docs.sh`, `scripts/ci.sh`. Bukti: `check-m5-docs.sh:360-366` untuk setiap n 1..5 hanya
mensyaratkan sedikitnya satu baris `acceptance:n` dan semuanya "ok", tanpa membedakan target. Tahap `e2e-oracle` selalu
menulis "acceptance:n ok oracle ...". `ci.sh:495` (`[ -s "$report" ] && args+=...`) lalu `:498` (`return 0` bila
`args` kosong): bila `e2e-karat.json` kosong atau tidak ada, tidak ada baris Karat dan tidak ada GAGAL.
`stage_e2e-karat` (`ci.sh:752-790`) hanya mewajibkan ringkasan H9, bukan JSON. Jadi tiga run penutupan bisa lulus
`--final` dengan bukti acceptance Desk yang hanya dari oracle, padahal acceptance menilai Karat. Saran: `--final`
mewajibkan baris "ok karat" DAN "ok oracle" untuk n yang punya spec di peta (1, 2, 3, 4), serta baris log untuk 3 dan 5;
`stage_e2e-karat` di gerbang >= M5 gagal bila JSON laporan tidak ada.

**G4A-6** (butir A3; usulan minor, registry-docs). `MILESTONE_BUTIR` memberi judul SPEC.md:381 milestone M6, padahal
judul itu menyebut FR-CLI-5/9/10 di M5 (dan `karat serve` M0); celah laten aturan 7b. Path:
`crates/karat-cli/tests/stub_registry.rs`, `scripts/check-m5-docs.sh`. Bukti: SPEC.md:381 "SDK dan CLI (M6, kecuali
`karat serve` di M0, serta FR-CLI-5, 9, dan 10 di M5)". `stub_registry.rs:984` (`(381, 387, Butir::Milestone(6))`) dan
uji `milestone_butir_sesuai_spec` :1465 menguncinya. Judul JOBS :363 "(M5, FR-JOB-4 di M6)" justru diberi M5 (:981),
sesuai aturan "milestone terkecil" (doc `butir_rujukan` :1013). Akibatnya baris yang menahan fitur CLI M5 dengan
jangkar SPEC.md:381 lolos `KARAT_STUB_GATE=M5` dan `check-m5-docs` (tabel diurai dari berkas yang sama). Saat ini tidak
ada baris registri yang memakai :381. Saran: jadikan :381 `Butir::Kepala` (judul campuran tidak menahan apa pun sendiri,
seperti :404-409) atau milestone terkecil yang disebut; perbarui uji `milestone_butir_sesuai_spec` dan tambah kasus
`aturan_7b_registri_uji` "SPEC.md:381" gagal di M5.

Catatan reviewer A tanpa nomor temuan (dirutekan di bagian 4.5): sel S-DOC-20 memuat `|x|` tanpa escape; kalimat
S-AUTH-13 soal OutgoingEmailError; tabel E-18 handoff-s24 berjumlah 41, bukan 40. Uji Rust `stub_registry` dan
`oracle_methods` tidak dijalankan ulang (tanpa build); buktinya dari tahap rust W7b dan replika `check-m5-docs`.

### Lensa B

**G4B-1** (butir B6; usulan **major**, security; butuh verifikasi tulis). `reset_password` membuka lagi enumerasi user
lewat pagar S-DOC-08 (Notification/Webhook/Server Script atas User, atau User Type non-standar). Path:
`crates/karat-desk/src/user_admin/account.rs:201-209` dan `:217-224`, `crates/karat-doc/src/user/update.rs:375-397`,
`crates/karat-doc/src/guard.rs` (`GUARD_SQL`, `check_save` :213), baris S-AUTH-13 dan S-DOC-08 `docs/stubs.md`, ADR 0003
bagian K-M5-52. Upstream: `frappe/core/doctype/user/user.py:reset_password` 1415-1442 (semua Exception ditelan, respons
selalu msgprint generik 200, CWE-204); `frappe/model/document.py:db_set` 1838-1897 (`run_method` `before_change`/
`on_change` → `run_notifications`/`run_webhooks`/server script); `user.py:_reset_password` 528-544 (`db_set`
`reset_password_key`). Bukti: Karat pribadi :19642 (`karat_m5r42`, biner `target/debug` G4) tanpa Email Account keluar,
dengan satu baris tabNotification (`enabled=1`, `document_type='User'`, event Save, channel System Notification),
Karat dinyalakan ulang dan kunci rate limit dibuang. Guest POST `reset_password`: `user_perm2` → 501 NotImplementedError
"Karat M1: simpan User dengan Notification aktif"; user yang tidak ada → 200 "If this email is registered with us...";
`user_disabled` → 200 generik. `reset_password_key` `user_perm2` tetap kosong (rollback). Penyebab:
`password_reset_mail_d4` (`account.rs:168-186`) hanya menyaring S-AUTH-13. Untuk user aktif selain Administrator,
`reset_password_try` memanggil `update::reset_password` → `lifecycle::db_set`, dan pagar S-DOC-08 jatuh di sana;
`reset_password` (`account.rs:222`) sengaja tidak menelan NotImplementedError. Jadi status 501 vs 200 bergantung pada
keberadaan dan status aktif user, padahal K-M5-52 dan ADR 0003 menulis "Pemeriksaan awal juga tidak boleh membuka
oracle enumerasi: respons D-4 untuk setiap nilai masukan sama". `GUARD_SQL` juga memuat User Type `is_standard=0` tanpa
parameter DocType, sehingga site dengan User Type non-standar apa pun ikut terkena. Notification atau Webhook atas User
adalah konfigurasi umum di deployment nyata. Saran: di awal `reset_password` (sebelum `get_user_doc`) periksa juga
syarat pagar S-DOC-08 untuk DocType User pada event yang dijalankan `db_set`, termasuk User Type non-standar global,
tanpa bergantung pada user yang dituju; uji DB menyalin pola `g3fixu_reset_password_tanpa_enumerasi` dengan
Notification atas User; tambah kalimat di baris S-DOC-08 atau S-AUTH-13.

**G4B-2** (butir B8; usulan **major**, correctness; butuh verifikasi tulis). Pagar D-4 S-DOC-08 jatuh sesudah commit
tengah: endpoint `update_password` (`reset_user_data` sesudah `clear_sessions`) dan `login`/`login_as` (Activity Log
sesudah `start_session`). Path: `crates/karat-desk/src/user_admin/account.rs:416-420`,
`crates/karat-doc/src/user/validate.rs:443` (`user_type_d4_precheck`), `crates/karat-auth/src/login.rs:513`
(`session::start_with`) dan `:526` (`run_trigger on_session_creation`), `guard.rs` (`GUARD_SQL`), tabel sapuan
handoff-g3fixu, ADR 0003 bagian aturan umum M5. Upstream: `user.py:update_password` 1130-1182 (`_update_password` lalu
`reset_user_data` → `user_doc.save`, lalu `login_as`); `frappe/utils/password.py:update_password` (`logout_all_sessions`
→ `clear_sessions` → `sessions.py:delete_session` `commit(chain=True)`); `frappe/auth.py:LoginManager.make_session`
(`Session.start` commit, lalu `run_trigger on_session_creation` → feed login Activity Log). Bukti (a): Karat :19642,
Notification atas User, `user_limited` punya 2 sesi. Dari sesi 1, POST `update_password` (sandi lama benar,
`logout_all_sessions=1`) → 501 "Karat M1: simpan User dengan Notification aktif". Sesudahnya `__Auth` `user_limited`
berubah, `tabSessions` `user_limited` 2 → 1, cookie sesi 2 → 401 SessionExpired, dan login dengan sandi lama 401:
sandi berganti dan sesi terhapus padahal responsnya 501. `user_type_d4_precheck` (`account.rs:418`) hanya memeriksa
`user_type` user itu, bukan pagar lifecycle untuk simpan User di `reset_user_data` (`account.rs:420`), yang jalan
sesudah commit `clear_sessions` (`account.rs:419`). Bukti (b): satu baris tabUser Type `is_standard=0`, Karat
dinyalakan ulang. POST `/api/method/login` `user_perm` dengan sandi benar → 501 "Karat M1: simpan Activity Log dengan
User Type aktif", `tabSessions` `user_perm` 3 → 4 (baris sesi ter-commit tanpa cookie sid; sesi yatim ikut dihitung
`simultaneous_sessions`). Urutan Karat (`start_with` commit lalu `on_session_creation`) meniru upstream, tetapi pagar
Activity Log baru diperiksa sesudah commit. Jalur `login_as` lain (impersonate, `update_password`) sama. Tabel sapuan
handoff-g3fixu dan ADR 0003 tidak memuat kedua titik ini; berbeda dari K-M5-63 b (hanya S-AUTH-14 `get_default_path`
sesudah `login_as`). Saran: prapemeriksaan pagar (mis. `guard::precheck(ctx, doctype, events)` dengan `GUARD_SQL` yang
sama) sebelum commit pertama: pagar simpan User sebelum `karat_auth::password::update_password` di endpoint
`update_password`, dan pagar insert Activity Log sebelum `session::start_with` di `post_login`/`login_as`; masukkan
kedua titik ke tabel sapuan dan ADR 0003; uji DB membandingkan `__Auth` dan `tabSessions` sebelum dan sesudah 501.

**G4B-3** (butir B11; usulan **major**, security; tanpa verifikasi tulis). Fail-safe DEV-45 `get_next` (K-M5-49) bisa
dilewati: `sort_field` `MASKED_NOTE`, `maſked_note`, `HIDDEN_AMOUNT`, `hıdden_amount` tetap membocorkan urutan nilai.
Path: `crates/karat-desk/src/timeline/form_utils.rs:267-294` (`readable_sort_field`; :273 `meta.get_field` persis) dan
`:313-316`, `docs/deviations.md` DEV-45, `scenarios/read/timeline/get_next.yaml`. Upstream:
`frappe/desk/form/utils.py:get_next` 83-146 (`table[sort_field]` tanpa cek izin field; MariaDB mencocokkan identifier
kolom tanpa peka huruf, kolasi identifier `utf8mb3_general_ci`). Bukti: Karat :19642, token `user_limited`, `get_next`
KT Types `sort_order=asc` `prev=0`. `sort_field=masked_note` nilai ktt-004 → ktt-005 (fail-safe `creation` benar), dan
`creation` → ktt-005. Tetapi `MASKED_NOTE`, `Masked_Note`, dan `maſked_note` (U+017F) → ktt-006: urutan `masked_note`
asli, sama dengan kebocoran G3C-1 di oracle. `HIDDEN_AMOUNT` nilai ktt-001 → ktt-008 (`hidden_amount` → ktt-002);
`hıdden_amount` (U+0131) nilai ktt-004 → ktt-007 (`creation` → ktt-005). Penyebab: `readable_sort_field` membandingkan
nama persis lewat `meta.get_field`, dan nama yang tidak cocok dianggap kolom standar lalu dikirim apa adanya
(`quote_ident`) ke WHERE/ORDER BY, lalu MariaDB mencocokkannya ke kolom `masked_note`/`hidden_amount`. `get_list` tidak
terkena (`order_by` `MASKED_NOTE asc` dan `HIDDEN_AMOUNT asc` → 403). Akibatnya baris DEV-45 (yang diperluas ke
`get_next`) dan draf GHSA K-M5-57 menyatakan Karat aman, padahal belum. Saran: tetapkan nama kolom kanonik sebelum
memeriksa mask/permlevel dengan pencocokan identifier milik MariaDB sendiri (mis. `information_schema.COLUMNS` yang
memakai kolasi identifier), jalankan `readable_sort_field` atas nama kanonik itu dan pakai nama kanonik di SQL.
Pembandingan ASCII tanpa peka huruf saja tidak cukup (ſ, ı). Tambah langkah `deviation: DEV-45` di
`read/timeline/get_next` untuk `MASKED_NOTE` dan `HIDDEN_AMOUNT`, serta uji di `g3fixu_get_next_db`.

**G4B-4** (butir B9; usulan **major**, security; butuh verifikasi tulis). `run_doc_method` `add_comment` (K-M5-45 a)
membuka pemalsuan penulis dan tipe Comment oleh pembaca, tiru upstream tanpa keputusan U5, DEV, atau kandidat GHSA.
Path: `crates/karat-doc/src/ops.rs:354` (`method_params` `add_comment`) dan `:375-379` (`add_comment_method`),
`crates/karat-desk/src/handler.rs:253-287` (`run_doc_method_v1`), tabel U5 [plan.md](plan.md) (K1-K11), baris S-HTTP-21.
Upstream: `frappe/model/document.py:Document.add_comment` 2065-2087 (`@frappe.whitelist`; `comment_type`,
`comment_email`, `comment_by` dari klien; `insert(ignore_permissions=True)`); bandingkan
`frappe/desk/form/utils.py:add_comment` 27-50 yang memaksa `comment_type` Comment, `comment_email` = user sesi, dan
`comment_by` = `get_fullname()`; `frappe/handler.py:run_doc_method` 295-344 (cukup izin read). Bukti: Karat :19642,
token `user_limited`, POST `/api/method/run_doc_method` `dt=KT Timeline` `method=add_comment` dengan `args`
`comment_type` Assigned, `comment_email` = `user_sysmgr`, `comment_by` "Pengelola Sistem" → 200. Comment tersimpan
dengan `owner` `user_limited`, `comment_type` Assigned, dan `comment_email` `user_sysmgr`. Timeline dan docinfo
menampilkan aktivitas palsu (Assigned, Like, Shared, Info, Workflow) atas nama user lain. Sebelum `793285d` cabang ini
D-4 S-HTTP-21 (fail-closed). G3-fix-u membukanya sebagai tiru tanpa baris U5, DEV, maupun kandidat GHSA, padahal tabel
risiko plan ("Peniruan bug keamanan tanpa keputusan") dan K-M5-45 meminta review G4 lensa B memeriksa putusannya. U5 K8
hanya menyangkut `notify_mentions`. GET tidak tersimpan (rollback `app.py:448`), jadi celahnya hanya lewat POST/PUT.
Saran: keputusan ORCH sebagai baris U5 baru (K12). Pilihan pertama: fail-safe DEV baru, sejalan dengan K1-K4 karena
menulis data atas nama user lain: bila dipanggil lewat `run_doc_method` oleh user selain Administrator,
`comment_email`/`comment_by` dipaksa ke user sesi dan `get_fullname`, dan `comment_type` selain "Comment" ditolak;
skenario `write/role/replicate_role` (langkah `add_comment`) diberi penanda deviation. Pilihan kedua: tiru, dengan baris
U5, kandidat GHSA di draf ORCH (pola K-M5-36/K-M5-57), dan catatan risiko di laporan M5.

Catatan reviewer B tanpa nomor temuan: akar G4B-1 dan G4B-2 sama, yaitu sapuan K-M5-52 hanya memeriksa D-4 khusus
(email, `user_type`), tidak memeriksa pagar lifecycle S-DOC-08 (`GUARD_SQL`) yang jatuh di simpan atau `db_set` User dan
insert Activity Log sesudah commit tengah. Perbaikan G3B-1/G3B-2 untuk jalur Email Account keluar terbukti benar.
Version User Int berformat string adalah paritas `get_formatted` upstream (K-M5-56 selesai). DEV-48 tanpa penanda di
skenario (bagian 4.5).

### Lensa C

**G4C-1** (butir C10; usulan minor, correctness; butuh verifikasi tulis). Penanda job berjalan `schedule_files_backup`
terhapus `clear_site_cache`, sehingga backup berkas ganda di-enqueue selagi job pertama masih started. Path:
`crates/karat-cli/src/admin/backups_page.rs`, `crates/karat-core/src/cache.rs`, `crates/karat-meta/src/cache.rs`.
Upstream: `frappe/desk/page/backups/backups.py:schedule_files_backup` → `frappe/utils/background_jobs.py:get_jobs`
(`q.jobs` + `get_running_jobs_in_queue`: `worker.get_current_job()` di redis_queue, tidak tersentuh
`frappe.clear_cache`). Bukti: `backups_page.rs:40` `RUNNING_KEY = "karat:backups:files_job"` disimpan di
`ctx.site.cache` (baris 80) dan dibaca `files_backup_pending` (150-162). Kunci ini tidak termasuk
`PERSISTENT_CACHE_KEYS` (`karat-core/src/cache.rs:38-50`, hanya `karat:jobs:*` dan `karat:sched:*`), jadi terhapus
setiap `clear_site_cache` (`karat-meta/src/cache.rs:635`), yang dipanggil antara lain oleh `karat clear-cache`, simpan
Role/Custom Field/Custom DocPerm/System Settings/Website Settings/User Permission, dan restore. Di Karat pribadi
`karat_m5r43` (serve :19643 + worker `--queue long`, token `user_sysmgr`): panggilan 1 "Queued for backup", panggilan 2
"Backup job is already queued". Job pertama mulai, worker di-SIGSTOP, status started; panggilan 3 "already queued". Lalu
`karat clear-cache` rc 0, penanda kosong, job pertama masih started; panggilan 4 "Queued for backup", `q:long` bertambah
satu job baru. Sesudah SIGCONT kedua job menjalankan backup penuh. Upstream membaca job berjalan dari registri worker
RQ, jadi panggilan 4 menjawab "already queued". Di jalur ganda itu job yang selesai lebih dulu juga menghapus penanda
milik job lain (`backups_page.rs:83-84`, delete tanpa banding id). Saran: ini bukti "beda yang teramati" yang
disyaratkan K-M5-65 b. Pilihan pertama: `SiteQueue::started_ids(QueueName::Long)` dari registri job karat-jobs
menggantikan penanda cache. Pilihan minimal: penanda di bawah prefix cadangan `karat:jobs:*` (dikecualikan
`clear_site_cache` dan purge restore), dihapus hanya bila nilainya masih id job sendiri (compare-and-delete).

**G4C-2** (butir C3; usulan minor, correctness). `set-config -p`: int di luar u64 ditulis ke `site_config` sebagai
float, int sangat panjang dan hex > 128 bit gagal; upstream menulis int utuh. Path:
`crates/karat-cli/src/admin/config_cmd.rs`, `crates/karat-cli/src/admin/literal.rs`. Upstream:
`frappe/commands/utils.py:set_config` (`ast.literal_eval`) → `frappe/installer.py:_update_config_file`
(`json.dumps(indent=1, sort_keys=True)`). Bukti: `config_cmd.rs:64` dan `:72` mem-parse teks JSON hasil literal_eval
dengan `karat_core::json::orjson_loads`, yang mengubah int di luar u64 menjadi f64; `literal.rs:401` memakai
`u128::from_str_radix` untuk hex/oct/bin. Uji biner G4 dengan direktori sites sementara: `set-config -p k
18446744073709551616` rc 0, `site_config.json` berisi `1.8446744073709552e+19` (Python: int utuh). Dict berisi int 23
digit dan int 40 digit juga menjadi float. 400 digit: rc 2 "Error: unexpected character" (Python: int utuh, rc 0). Hex
`0x1` + 32 nol: "ValueError: malformed node or string" rc 1 (Python: 340282366920938463463374607431768211456). Beda lain
di luar teks DEV-57 (yang hanya membahas SyntaxError lawan ValueError): `1e999` Karat ValueError rc 1, Python menulis
Infinity rc 0; set, bytes, dan complex: Python TypeError dari `json.dumps`, Karat ValueError; 4.301 digit: Python
SyntaxError rc 1, Karat rc 2 dengan pesan parser JSON. Saran: fail-closed: `literal_eval` menolak int di luar rentang
i64/u64 (dan float tak hingga) dengan pesan jujur dan exit 1, lalu teks DEV-57 diperluas; atau tulis teks literal int
apa adanya tanpa lewat `serde_json::Value`. Jangan biarkan nilai berubah diam-diam menjadi float.

**G4C-3** (butir C1; usulan minor, correctness). `set-admin-password` tanpa argumen untuk banyak site hanya meminta
password sekali lalu memakainya di semua site; upstream meminta per site. Path: `crates/karat-cli/src/admin/user.rs`.
Upstream: `frappe/commands/site.py:set_admin_password` (loop memanggil `set_user_password(site, 'Administrator',
admin_password, ...)` dengan `admin_password=None` setiap kali) dan `set_user_password` (`while not password: password =
getpass(...)`, password lokal per panggilan). Bukti: `user.rs:118` `let mut password =
args.admin_password.clone().unwrap_or_default();` berada di luar loop site, dan `user.rs:125-132` hanya meminta password
bila masih kosong (komentar baris 125: "sekali terisi, site berikutnya tidak ditanya lagi"). `bench --site all
set-admin-password` menanyakan setiap site; di Karat site kedua dan seterusnya diam-diam mendapat password site
pertama. Saran: inisialisasi password di dalam loop per site, perbaiki komentarnya, dan tambah uji dengan prompt tiruan
bila memungkinkan.

**G4C-4** (butir C1; usulan minor, correctness). Prompt password CLI gagal tanpa TTY (`rpassword` membuka `/dev/tty`),
sedangkan `getpass` upstream jatuh ke stdin. Path: `crates/karat-cli/src/admin/user.rs`,
`crates/karat-cli/src/admin/drop_site.rs`, `crates/karat-cli/src/restore.rs`. Upstream: `getpass.unix_getpass` (Python
stdlib: buka `/dev/tty` gagal, lalu `tcgetattr` stdin gagal, lalu `fallback_getpass` membaca `sys.stdin` dengan
GetPassWarning), dipakai `site.py:set_user_password` dan `database/mariadb/setup_db.py:get_root_connection`. Bukti:
`user.rs:127`, `drop_site.rs:75`, dan `restore.rs:502` (yang terakhir dari M4) memakai `rpassword::prompt_password`,
yang selalu membuka `/dev/tty` (rpassword 7.5.5 `src/unix.rs:11-12`). Sandi lewat pipa ke `setsid karat ...
set-admin-password` → "Error: /dev/tty: No such device or address (os error 6)", rc 1; Python dengan pipa yang sama
mencetak GetPassWarning lalu membaca sandi. Skrip otomasi (`docker exec` tanpa `-t`, CI) yang menyalurkan password lewat
stdin berhasil dengan bench tetapi gagal dengan Karat. Saran: satu pembungkus prompt bersama (coba `/dev/tty`; bila
gagal baca satu baris dari stdin sambil mencetak peringatan setara "Warning: Password input may be echoed." ke stderr),
dipakai di ketiga lokasi.

Catatan reviewer C tanpa nomor temuan (bagian 4.5): komentar `config_cmd.rs:7-8` menyebut gunicorn membaca config per
request (upstream juga memakai `site_cache` ttl=60; perilaku sudah benar); `check_path_safety` memakai realpath gaya
abspath-dulu yang berbeda dari `posixpath.realpath` hanya bila ada symlink di `private/backups` yang diikuti `..` (kasus
dibuat-buat, tidak dilaporkan). G4C-1 adalah bukti yang disyaratkan K-M5-65 b; G4C-2 adalah aspek baru DEV-57
(K-M5-65 a); G4C-3 dan G4C-4 baru.

### Lensa D

**G4D-1** (butir D10, D11, D13; usulan **major**, correctness; butuh verifikasi tulis). Pola `route_redirects` di luar
subset terjemahan lolos simpan, lalu setiap halaman web selain `/desk` (termasuk `/login` dan `/`) menjadi 501 untuk
semua user. Path: `crates/karat-core/src/pyre.rs`, `crates/karat-desk/src/www/redirect.rs`,
`crates/karat-desk/src/www/mod.rs`, `crates/karat-doc/src/website_settings.rs`, `docs/stubs.md`. Upstream:
`website_settings.py:validate_redirects` (`re.compile` lalu `re.sub`; menerima `(?i)`, grup di pengulangan kosong, dan
`[\w.-]{1,255}`); `path_resolver.py:resolve_redirect` (`re.match`/`re.sub` bekerja normal untuk pola itu). Bukti:
`pyre.rs:1470-1477` `check_redirect` hanya memanggil `compile()` (parse). Pemeriksaan IGNORECASE dan "grup di dalam
pengulangan yang bisa kosong" ada di `translate()`/emit (`pyre.rs:1331-1410`), sedangkan build fancy-regex (batas ukuran
NFA) ada di `redirect.rs:123` `PyRegex::new`. Keduanya hanya berjalan saat request (`redirect.rs:199` `compiled`, :240
`Err(e) => return Err(e)`, :320-324 `ctx.not_implemented`). `www/mod.rs:166` hanya mengecualikan `/desk`, jadi semua
path web lain melewati `resolve_redirect`. Karat pribadi `karat_m5r44` :19644: `[("(?i)old-page", "/new")]` simpan 200,
lalu Guest GET `/`, `/login`, `/me`, `/update-password` 501 dan `/desk` 301 ke `/login` (501), teks "Karat M1: regex
redirect: regex dengan flag IGNORECASE". Pola `blog/(x\|)+` dan `(a*)*b`: simpan 200, `/login` dan `/` 501 ("grup di
dalam pengulangan yang bisa kosong"). Pola slug lazim `s/[\w.-]{1,255}` dan `slug/[\w-]{1,500}`: simpan 200, `/login`
501 ("terjemahan regex ditolak fancy-regex: ... error building NFA"). Pembanding `\N{LATIN SMALL LETTER A}` ditolak saat
simpan (501), jadi D-4 itu jujur di titik masuk. Python 3.14.8 (image `karat-oracle:v16.63.1`, container `--rm --network
none`): ketiga kelas pola lolos `re.compile`/`re.sub(p, t, '')`; `(?i)old-page$` cocok dengan `OLD-PAGE` dan tidak cocok
dengan `login`, jadi upstream menyajikan `/login` biasa. `docs/stubs.md:64` S-WWW-13 menyebut "[O] pola redirect lazim
ada di subset" dan merutekan ke "M7 hardening (masukan eksotis yang sudah fail-closed, aturan K32)" tanpa menyebut
radius kegagalan. Polanya sama dengan G3C-2 yang dipilah ulang K-M5-48. Saran: (1) di `validate_redirects`/
`check_redirect` jalankan juga `translate()` dan build fancy-regex, supaya pola yang tidak bisa dievaluasi Karat dijawab
D-4 S-WWW-13 saat simpan, sebelum tulisan; (2) kecilkan subset yang gagal: port `(?i)` untuk pola/teks ASCII (lipat
huruf sre identik untuk ASCII; non-ASCII tetap D-4 atau ditambah korpus), naikkan `size_limit`/`delegate_size_limit`
`RegexBuilder`, atau pakai kelas `\w` yang lebih ringkas, dengan bukti korpus; (3) tulis ulang S-WWW-13: radius
kegagalan (semua halaman web kecuali `/desk`, termasuk `/login`, `/update-password`, dan halaman portal, untuk semua
user termasuk Guest; aturan dari DB hasil migrasi tetap memicunya) dan hapus klaim "pola redirect lazim ada di subset";
triase ulang mengikuti K-M5-48 (jalur M5, bukan M7). Sama dengan G4A-1 (lensa A).

**G4D-2** (butir D10; usulan minor, perf). Kegagalan kompilasi regex redirect tidak di-cache, sehingga setiap request
Guest mengulang terjemahan dan build fancy-regex. Path: `crates/karat-desk/src/www/redirect.rs`. Upstream:
`path_resolver.py:resolve_redirect` (`re.match` memakai cache `re._compile`; pola yang sama tidak dikompilasi ulang,
dan `re.error` dicatat lalu dilewati). Bukti: `redirect.rs:193-207` `compiled()` hanya menyimpan hasil Ok ke cache
proses (baris 199 keluar lewat `?` sebelum insert), dan `resolve_redirect` tidak menulis cache `website_redirects` pada
jalur Err (:318-325). Setiap request ke path web mana pun mengulang `pyre::compile`, `translate`, dan dua build
fancy-regex (`re` dan `nonempty`) yang gagal. Karat pribadi :19644 (biner debug) dengan `s/[\w.-]{1,500}`: lima GET
`/login` Guest 501 dalam 0,27-0,30 dtk, tanpa aturan 200 dalam 0,014-0,03 dtk (±15x); dengan `slug/[\w-]{1,500}` sampai
0,93 dtk per request. Siapa pun tanpa login bisa memicu biaya CPU ini berulang selama aturan itu ada (data migrasi, atau
sebelum G4D-1 diperbaiki). Saran: cache juga hasil gagal per teks pola di `compiled()` (batas 512 yang sama), atau
sesudah G4D-1 (1) anggap kegagalan build kondisi tetap per pola sampai cache Website Settings dibuang.

Catatan reviewer D tanpa nomor temuan: backtracking fancy-regex lebih aman dari sre untuk `(a\|aa)+$`; batas backtrack
sebagai D-4 per request tidak teramati di pola uji; U3 (ukuran S23) sudah dirutekan K-M5-62; komentar skenario
`read/filter_shape/between_non_ascii.yaml` masih menyebut S-QUERY-05 sebagai riwayat dan isinya akurat; G4D-1 tidak
tumpang tindih dengan K-M5-61..66 maupun G4-A/G4-B/G4-C.

### Lensa E

**G4E-1** (butir E13; usulan **major**, harness-false-pass). Rute G4-A (a) membuat definisi skema kolom di
`write/custom_field/rename_fieldname` tidak dibandingkan apa pun, karena dbdiff skema skenario tidak membandingkan
definisi dan posisi kolom baru. Path: `crates/karat-difftest/src/schema.rs`, `runner.rs`, `suite.rs`,
`scenarios/write/custom_field/rename_fieldname.yaml`, `docs/deviations.md` (DEV-49). Upstream:
`frappe/database/mariadb/database.py:rename_column` 292-304 memakai `get_column_type` 376-390 (hanya `column_type`),
sehingga CHANGE COLUMN membuang NOT NULL/DEFAULT; Karat meniru persis di `crates/karat-db/src/schema/table.rs:588-605`.
Bukti: `schema.rs:diff_table` (489-512): kolom yang tidak ada di pristine menjadi `SchemaDelta::ColumnOnly{table,
column, side}` dan dirender tanpa definisi ("kolom `t`.`c` hanya di B", :229). `ColumnOrder` hanya dilaporkan bila
himpunan kolom sama (:514-521). `runner.rs:schema_report` (1472-1488) membandingkan baris itu antarsisi, jadi tipe,
NULL, default, dan posisi kolom yang ditambahkan skenario tidak pernah dibandingkan di tingkat skenario; hanya dbdiff
penuh yang membandingkannya. W7b (log difftest 14692-14735): `rename_fieldname` "17. dbdiff (skema) PASS", lalu segmen
penuh pada keadaan DB yang sama: `custom_e2e_ikut` A `int(11) NULL default=NULL`, B `int(11) NOT NULL default=0` →
dbdiff GAGAL. Selisih ini memang akibat langkah DEV-49 10-11 (oracle dua kali `rename_column` dengan tipe polos, Karat
menolak). Rute (a) K-M5-66 butir 2 mengeluarkan SELURUH skenario dari dbdiff penuh, bukan hanya langkah DEV-nya, jadi
definisi dan posisi `insert_after` kolom dari langkah non-DEV 1, 2, dan 6 tidak lagi dibandingkan di mana pun. Pagar
K-M5-66 ("dbdiff skenario itu sendiri tidak berubah") menganggap dbdiff skenario setara, padahal tidak. Teks DEV-49
(`docs/deviations.md:65`) mengklaim "dbdiff isi dan skema skenario tetap tegas", padahal DEV ini meninggalkan beda skema
yang menetap. Saran: sebelum atau bersama rute (a): (1) dbdiff skema skenario membandingkan definisi (`column_def` +
ordinal) untuk kolom `ColumnOnly` di kedua sisi dan dump definisi untuk `TableOnly`; (2) beda skema DEV-49 lalu muncul
di langkah "dbdiff (skema)" skenario dan diberi label jujur yang sempit (mis. deviation DEV-49 untuk `custom_e2e_ikut`
saja), atau langkah 10-11 dipindah ke kolom sekali pakai; (3) perbaiki teks DEV-49; (4) uji suite: skenario ddl ber-DEV
yang diisolasi tetapi definisi kolom dari langkah non-DEV-nya berbeda tetap GAGAL.

**G4E-2** (butir E13; usulan minor, harness-false-pass). Kriteria isolasi G4-A "langkah ber-deviation dengan selisih db"
tidak bisa ditentukan statis; tafsir "langkah DEV apa pun" mengeluarkan 12 skenario `write/` yang kini lulus segmen dari
dbdiff penuh. Path: `crates/karat-difftest/src/suite.rs`, [handoff-wave4.md](handoff-wave4.md),
[decisions.md](decisions.md). Bukti: handoff-wave4 bagian 10 butir 7 (a): isolasi untuk "`db_diff: { mode: off,
deviation }` atau langkah ber-`deviation` dengan selisih db". Pagar K-M5-66 butir 2 hanya "skenario yang menyebut DEV
yang ada di `docs/deviations.md`". `rename_fieldname` ber-`db_diff: auto`, jadi hanya tercakup lewat kriteria langkah,
yang tidak bisa ditentukan harness secara statis, sehingga pelaksana terdorong ke tafsir "langkah DEV apa pun". Ada 15
skenario `write/` ber-`deviation: DEV-` (antara lain `perm/mask_sort_field` [`ddl: true`, DEV-45 hanya urutan respons],
`report/save_report_limited_reject`, `timeline/follow`, `child/move_row`, `client/delete_bulk_update`). W7b: 104 segmen,
101 LULUS, 3 GAGAL, hanya tiga skenario G4-A. Tafsir luas mengeluarkan 12 skenario yang kini lulus dari dbdiff penuh dan
menambah reset sesudah 4 skenario tanpa isolasi reset. Uji suite wajib K-M5-66 hanya memakai skenario TANPA DEV, jadi
pelonggaran pada skenario ber-langkah-DEV tidak tertangkap. Saran: isolasi opt-in eksplisit per skenario (mis. `db_diff:
{ full: isolate, deviation: DEV-49 }`) yang divalidasi loader (DEV ada di `docs/deviations.md`, skenario `isolation:
reset`, alasan beda DB tertulis); jangan disimpulkan dari "deviation" di langkah; uji suite: skenario dengan langkah DEV
tanpa opt-in yang meninggalkan selisih tetap menggagalkan segmen; daftar skenario terisolasi dicatat di log run.

**G4E-3** (butir E14; usulan **major**, correctness; butuh verifikasi tulis). Rute G4-B (a) memakai panggilan upstream
yang salah: `frappe.clear_cache()` penuh tidak mengosongkan `_SITE_CACHE` worker gunicorn oracle, dan penjaga tengah
malam yang hanya menjaga oracle vs Karat tidak cukup. Path: [decisions.md](decisions.md),
[handoff-wave4.md](handoff-wave4.md), `scripts/difftest.sh`, `scripts/ci.sh`. Upstream:
`frappe/cache_manager.py:clear_cache` (cabang penuh ±311-329: hapus key site, `reset_metadata_version`, hook
`clear_cache`, lalu `_SITE_CACHE.clear()` dan `client_cache.clear_cache()` HANYA di proses pemanggil);
`clear_doctype_cache` (132-134) satu-satunya penerbit `erase_persistent_caches`;
`frappe/utils/redis_wrapper.py:_handle_persistent_cache_invalidation` (696-707) mengosongkan `_SITE_CACHE` hanya bila
`payload.doctype` kosong; `frappe/installer.py:397-398` memanggil `frappe.clear_cache()` lalu
`frappe.client_cache.erase_persistent_caches()` terpisah; `frappe/utils/caching.py:118-135` `func.expiration` global per
proses sejak import. Bukti: K-M5-66 butir 3 dan handoff-wave4 bagian 10 butir 8 (a) mengandaikan `frappe.clear_cache()`
penuh mengosongkan `_SITE_CACHE` semua worker "lewat pesan invalidasi persisten". Menurut upstream tidak: cabang penuh
tidak memanggil `clear_doctype_cache`/`erase_persistent_caches`, `frappe/hooks.py` dan app fixture tidak punya hook
`clear_cache`, dan `bench clear-cache` (`commands/utils.py:150-164`) = `frappe.clear_cache()` + `clear_website_cache()`.
`clear_cache(doctype='DocType')` memang menerbitkan pesan, tetapi dengan doctype terisi, sehingga worker tidak
mengosongkan `_SITE_CACHE`. Kesegaran W8 pukul 00.20 kebetulan: di oracle vs Karat W7b, `desk/boot_*` berjalan awal,
lalu `write/perm_manager/*` memanggil `permission_manager.py:182` `clear_permissions_cache` → `doctype.py:1961-1967`
`clear_user_cache()` → `clear_global_cache` → `clear_doctype_cache()` → `erase_persistent_caches(None)`. Karena
kedaluwarsa `site_cache` global per proses (bukan "12 jam sejak hitungan terakhir"), nilai yang dihitung sebelum tengah
malam bisa bertahan sampai 12 jam. Penjaga "oracle vs Karat tidak melewati tengah malam" tetap gagal bila oracle vs
Karat MULAI sesudah tengah malam sementara worker sudah hangat dari hari sebelumnya, seperti W7b (oracle vs Karat mulai
sekitar tengah malam sesudah self-check menghangatkan worker). Self-check (oracle vs oracle, 1.401 dtk, juga menjalankan
`desk/boot_*`) ikut terpapar bila melewati tengah malam, karena worker berbeda bisa memberi nilai berbeda. Oracle (baca
di bawah kunci bersama): Administrator dibuat 2026-12-07 07.49, `time_zone` Asia/Jakarta, jadi `site_age` 13 pada 19 Des
dan 14 pada 20 Des. Saran: ganti langkah (a) dengan pemicu yang benar-benar menyiarkan (`bench --site <oracle> execute
frappe.cache_manager.clear_doctype_cache` tanpa argumen, atau `clear_global_cache()`), beri jeda singkat untuk thread
pubsub, jalankan sebelum self-check DAN sebelum oracle vs Karat (atau buktikan self-check tidak terpapar); penjaga mesin
menolak run bila tanggal Asia/Jakarta saat siaran berbeda dari tanggal saat oracle vs Karat/self-check berakhir;
buktikan di OE sebelum gladi ulang.

**G4E-4** (butir E7; usulan minor, harness-false-pass). Ronde pemanasan serentak P1 (G3-fix-d) juga dijalankan ke Karat
dan tidak dinilai, sehingga kegagalan Karat pada burst dingin pertama tersembunyi (K-M5-55). Path:
`crates/karat-difftest/src/parallel.rs`, `crates/karat-difftest/src/main.rs`. Upstream: alasan pemanasan hanya berlaku
untuk oracle (cache per proses gunicorn: `frappe/model/document.py:get_controller`,
`cache_manager.py:clear_doctype_cache`); Karat tidak punya padanan per proses yang sama. Bukti: `parallel.rs:484-499`
menjalankan sampai 6 ronde x 16 insert serentak untuk target apa pun. Hasilnya hanya disimpan di
`Observed.warmup_rounds` ("Tidak ikut dinilai", :229), dan judge memakai fase terukur saja. `main.rs:1806-1834` memberi
plan yang sama ke target oracle dan Karat (`DIFFTEST_PARALLEL_WARMUP` hanya sakelar global). Tally 5xx CI berasal dari
ringkasan skenario difftest (`ci.sh:749`), bukan dari run paralel, jadi 500 atau D-4 Karat di ronde pemanasan (sampai 96
insert pada keadaan cache dingin sesudah PUBLISH all) tidak dihitung di mana pun, dan P1 Karat tetap LULUS bila fase
terukur 50/50. W7b (dan G3 `20261218T182316Z`): Karat "ronde 1 16/16, ronde 2 16/16". Belum ada kegagalan yang
tersembunyi, tetapi mekanismenya membuka celah lulus palsu yang diminta K-M5-55 untuk diperiksa. Saran: ronde pemanasan
hanya untuk `ParallelTarget::Oracle`, atau bila tetap simetris, P1 Karat GAGAL bila ada respons non-2xx di ronde
pemanasan dan ronde Karat dicetak sebagai dinilai; uji unit untuk kedua perilaku.

**G4E-5** (butir E9; usulan minor, perf). Bentuk "tunggu sebelum oracle vs Karat" penjaga tengah malam (K-M5-66 butir 3)
masuk total dinding yang dinilai anggaran 55 menit; proyeksi tiga run ±2.700-2.850 dtk tidak menghitungnya. Path:
`scripts/ci.sh`, `scripts/report/ci-stats.py`, `scripts/check-m5-docs.sh`, [handoff-wave4.md](handoff-wave4.md). Bukti:
`ci.sh` menulis total = `SECONDS - ci_t0`, jadi waktu tunggu di dalam run ikut terhitung. `ci-stats.py` menilai baris
total terhadap `BUDGETS` M5 = 3300, dan `check-m5-docs.sh:356` menggagalkan mode final bila total > 3300. K-M5-66
menyebut "waktu tunggu dicatat terpisah", tetapi pemeriksa anggaran tetap membaca total; mengurangkan waktu tunggu dari
total adalah perubahan aturan M5-D4 yang butuh keputusan ORCH. Proyeksi handoff-wave4 bagian 6 tidak menyebut biaya
ini. (Angka reviewer "≥ ±960 dtk untuk run serupa W7b" dikoreksi verifikator, bagian 3.) Saran: pilih bentuk
tolak-mulai di awal `ci.sh` (sebelum tahap oracle, dari offset terukur awal oracle vs Karat + durasinya + margin,
termasuk self-check bila G4E-3 menuntutnya), atau putuskan eksplisit (ORCH) bagaimana waktu tunggu diperlakukan
`ci-stats.py`/`check-m5-docs.sh` sebelum S26b; nyatakan asumsi ini di proyeksi.

**G4E-6** (butir E10; usulan minor, robustness). Putusan memori M5d "< 150 MB" tidak bergantung pada keabsahan siklus
Custom Field (`m5d_non2xx` tidak dipakai). Path: `scripts/bench_summary.py`, `scripts/bench.sh`. Bukti:
`bench_summary.py:233-245` `mem_verdict(point, vmrss_kb)` hanya memakai titik dan VmRSS. `bench.sh:637` menulis
`m5d_non2xx` ke `env.txt`, tetapi tidak ada konsumennya di `scripts/` dan `docs/bench.md`. Bila POST/DELETE Custom Field
gagal (token, izin, 417, 5xx), M5d mengukur proses yang praktis diam dan tetap diberi "ya"; jumlah 2xx hanya muncul di
kolom Keterangan. Gladi S25 semua 2xx (`m5d_non2xx: 0`), jadi belum ada salah putusan. Saran: `mem_verdict` untuk M5d
memberi "TIDAK" (atau "tidak sah") bila `m5d_non2xx` > 0 atau jumlah 2xx < 4 x siklus + 1; tambah kasus selftest.

**G4E-7** (butir E15; usulan minor, registry-docs). `docs/m5/ci.md` masih menyebut tiga run penutupan M5 "≤ 45 menit"
(K-M5-60 memakai 55 menit). Path: `docs/m5/ci.md`. Bukti: `ci.md:371` (W1) dan `:807` (bagian 8 butir 6). G4 menyunting
`ci.md` (`53cd920`, 7.11) tanpa mengubah kedua baris ini; pemeriksa mesin (`ci-stats.py:60`, `check-m5-docs.sh:138`)
sudah 3300. Saran: S26a memperbarui kedua baris menjadi 55 menit (K-M5-60), atau menambah catatan revisi K-M5-60 di
samping teks riset asli.

Catatan reviewer E tanpa nomor temuan (bagian 4.5): memo O3 sesudah penanda O5 aman selama after-response tidak
meng-enqueue (benar di HEAD); sidik `ciopt` tidak mencakup config Cargo di `$CARGO_HOME` atau `RUSTFLAGS` (saat ini
tidak ada); `heavy.sh` membiarkan proses anak yatim memegang kunci; `DdlSnapshot` jalur snapshot untuk tabel
tidak-pristine yang dibangun ulang COPY tidak terjangkau skenario saat ini. G4-A opsi (a) benar untuk ketiga selisih W7b
(masing-masing memang akibat DEV-nya), tetapi butuh G4E-1 dan G4E-2; angka W7b (2.693 dtk, sisa 607) cocok dengan
`history.tsv` dan `ci-stats.py`.

## 3. Verifikasi

Verifikator per lensa bekerja skeptis dan mereproduksi setiap temuan sendiri: lewat Karat pribadi, OE (G4A-1, G4A-2,
G4B-1, G4B-2 (a), G4B-3, G4B-4, G4C-1, G4C-4, G4D-1, G4E-3, G4E-4), salinan `git archive` HEAD di scratch (G4A-6),
`check-m5-docs` di HEAD dan `--self-test` (G4A-3..G4A-5), DB sekali pakai (G4E-1), data bench yang disalin (G4E-6), atau
`docker exec python -I` polos di container backend oracle tanpa frappe, DB, atau login (G4C-2, G4C-4). Tidak ada
verifikator yang menulis ke oracle hidup. Kolom "Usulan pemilik" adalah usulan verifikator; usulan rute pencatat ada di
bagian 4. Urutan: major lebih dulu.

| Temuan | Putusan | Bukti ringkas verifikator | Severity (usulan → akhir) | Milestone | Usulan pemilik (verifikator) | Cakupan perbaikan |
| --- | --- | --- | --- | --- | --- | --- |
| G4A-1 | **CONFIRMED** | Karat pribadi :19691 (`karat_m5r91`, salinan `target/debug` 19 Des 20.50; sejak `b7525bb` hanya berkas uji yang berubah di `crates/`). Baseline: `/login` 200, `/` 200, `/update-password` 200, `/old-page` 404. PUT Website Settings `route_redirects` `[{source: "(?i)old-page", target: "/new-page"}]` sebagai Administrator → 200, baris tersimpan. Sesudahnya `/`, `/login` (Guest dan Administrator), `/me`, `/update-password`, `/old-page`, `/OLD-PAGE` 501; `/desk` tetap 301/200 dan `/api/method/ping` 200. Isi `/login`: NotImplementedError "Karat M1: regex redirect: regex dengan flag IGNORECASE". Pola kedua `(a*)*foo` juga disimpan 200, lalu `/`, `/login`, `/foo` 501 ("grup di dalam pengulangan yang bisa kosong"): cakupannya lebih luas dari IGNORECASE, karena setiap Unsupported tingkat terjemahan lolos validasi. Sesudah revert (PUT `route_redirects` kosong dengan token CSRF dari `/desk`), `/login` kembali 200. Admin yang sudah login masih bisa memulihkan lewat `/desk`, tetapi user yang belum login tidak bisa memakai halaman login. OE `v91` (:19761): PUT yang sama 200, lalu `/`, `/login` (Guest), `/update-password` 200, `/OLD-PAGE` 301 ke `/new-page`. Source: `website_settings.rs:validate_redirects` → `pyre::check_redirect` hanya memanggil `compile()` (parser); flag `F_I` ditolak di `emit()`/translate (`pyre.rs:1336-1340`), yang dipanggil `compiled()` saat request (`redirect.rs:193,222`); `redirect.rs:318-324` lalu mengembalikan `ctx.not_implemented` untuk seluruh request. Baris S-WWW-13 tidak menyebut bahwa kegagalannya meliputi seluruh website; tidak ada di K-M5-61..66 | major → **major** | M5 | G4-fix (jangkar dan teks S-WWW-13 diputuskan ORCH, pola K-M5-48) | sedang |
| G4D-1 | **CONFIRMED** | Sumber di HEAD sama dengan G4A-1, ditambah build fancy-regex di `redirect.rs` `PyRegex::new` yang hanya dipanggil saat request; `www/mod.rs:166` hanya mengecualikan desk. Karat pribadi :19694 (`karat_m5r94`): `[("(?i)old-page", "/new")]` simpan 200, lalu Guest `/`, `/login`, `/me`, `/update-password`, `/OLD-PAGE`, `/old-page`, `/files/x.txt` 501; `/desk` 301 ke `/login` (501), `/app` 301 `/desk`, `/api/method/ping` 200; Administrator yang login: `/desk` 200, `/login` dan `/` tetap 501. `blog/(x\|)+` dan `(a*)*b`: simpan 200, `/login` dan `/` 501. `s/[\w.-]{1,255}` dan `slug/[\w-]{1,500}`: simpan 200, `/login` dan `/` 501 ("error building NFA"). Ambang: `[\w-]{1,150}` dan `\w{3,200}` masih lolos. `(?i)/?Blog/(.*)` juga 501. Pembanding `\N{...}` ditolak saat simpan (501). OE `v94` (:19764): semua pola di atas, termasuk `\N{...}`, disimpan 200; `/` dan `/login` 200; `/OLD-PAGE`, `/old-page`, `/Old-Page` 301 `/new`; `/blog/xx`, `/s/abc-1.2`, `/slug/a-b` 301 `/new`. SPEC.md:74 menyatakan modul website non-goal, "Hanya halaman login yang dibuat"; justru halaman itu yang mati untuk semua user, dan pemulihannya hanya lewat API atau sesi yang sudah ada. Satu baris tersimpan (termasuk dari DB hasil migrasi) cukup untuk memicunya. Perbaikan yang diusulkan reviewer tepat: (1) `check_redirect` menjalankan translate dan build saat simpan (kecil); (2) port `(?i)` ASCII dan/atau naikkan `size_limit` (sedang); (3) teks S-WWW-13 jujur (kecil) | major → **major** | M5 | G4-fix (lajur gelombang 5, K-M5-63), preseden K-M5-48. Bila (2) melebihi anggaran: keputusan ORCH, cukup (1) + (3) dengan teks jujur untuk data hasil migrasi | sedang |
| G4B-1 | **CONFIRMED** | Karat pribadi :19692 (`karat_m5r92`, salinan `target/debug` 19 Des 20.50; `find crates -newer` di luar `tests/` kosong). Kontrol tanpa konfigurasi: `user_perm2`, user tidak ada, dan `user_disabled` sama-sama 200 generik. INSERT tabNotification atas User (event Save, System Notification), Karat dinyalakan ulang, `flush_karat_redis`: `user_perm2` → 501 "Karat M1: simpan User dengan Notification aktif"; user tidak ada dan `user_disabled` → 200 generik; panggilan ke-4 dan ke-5 → 429. `reset_password_key` `user_perm2` tetap kosong. OE `v92` (:19762) dengan Notification yang sama (dibuat lewat REST Administrator): ketiga user mendapat body generik identik tanpa exc; `reset_password_key` ter-commit dan Error Log "Password reset email could not be sent". Upstream tidak membuka enumerasi, Karat membukanya. **Koreksi mekanisme**: `dispatch.rs:after_hooks` (jalur `db_set` `before_change`/`on_change`) hanya memeriksa Notification, Webhook, Server Script, dan Automation Flow, bukan User Type. Varian User Type non-standar tetap membuka enumerasi lewat jalur lain: `user_perm2` → 501 "simpan Error Log dengan User Type aktif" (`log_error` OutgoingEmailError → `check_save` Error Log), sedangkan user tidak ada dan nonaktif 200. Pemicu lebih umum juga terbukti: Notification standar "Error Log" yang cukup di-enable memberi `user_perm2` 501 "simpan Error Log dengan Notification aktif" dan lainnya 200. Prapemeriksaan di awal `reset_password` harus mencakup guard User untuk event `db_set` (4 sumber `after_hooks`) dan guard Error Log untuk insert (semua sumber `GUARD_SQL`, termasuk User Type global), keduanya tanpa bergantung pada user yang dituju (ADR 0003:204-208, K-M5-52) | major → **major** | M5 | G4-fix | kecil |
| G4B-2 | **CONFIRMED** | (a) Karat :19692: `user_limited` login dua kali (2 sesi), Notification atas User di-INSERT, Karat dinyalakan ulang. POST `update_password` (sandi lama benar) TANPA `logout_all_sessions`; System Settings fixture `logout_on_password_reset=1`, jadi konfigurasi bawaan sudah memicu `clear_sessions`. Respons 501 "simpan User dengan Notification aktif"; `__Auth` berubah, `tabSessions` 2 → 1, cookie sesi 2 → 401 SessionExpired, login dengan sandi lama 401 dan sandi baru 200. OE dengan Notification yang sama: 200 `{"message": "/desk"}`, `__Auth` berubah, sesi 2 → 2 (sesi 2 dihapus, `login_as` menambah satu). Upstream sukses, Karat menjawab 501 sesudah commit `clear_sessions`: melanggar ADR 0003:204. Baris sapuan handoff-g3fixu (`update_password`: hanya `user_type_d4_precheck`) tidak memuat pagar S-DOC-08 berbasis konfigurasi (`check_save` User di `reset_user_data`, `account.rs:420`). Untuk User Type non-standar, D-4 justru jatuh SEBELUM commit (`logout_feed` Activity Log di `delete_session` pertama; `__Auth` dan sesi tetap), jadi klaim sapuan untuk User Type bertahan bila ada sesi lain yang dibersihkan. (b) Satu baris tabUser Type `is_standard=0`: POST `/api/method/login` `user_perm` sandi benar → 501 "simpan Activity Log dengan User Type aktif", tanpa Set-Cookie, `tabSessions` `user_perm` 0 → 1 (sesi yatim ter-commit oleh `session.rs:start_with` `commit_and_chain` sebelum `on_session_creation`/`login_feed`). (b) berdiri sendiri hanya minor dan sudah ada sejak jalur login M1/M2. (a) adalah endpoint M5 (S18, `a77a5e6`) dengan efek seperti G3B-2, jadi major. Tidak tumpang tindih dengan K-M5-63 b | major → **major** ((b) sendiri minor, pra-M5) | M5 | G4-fix | kecil |
| G4B-3 | **CONFIRMED** | Karat :19692, token `user_limited`, `get_next` KT Types `sort_order=asc` `prev=0`. Nilai ktt-004: `creation` → ktt-005, `masked_note` → ktt-005 (fail-safe bekerja), tetapi `MASKED_NOTE`, `Masked_Note`, `maſked_note` (U+017F) → ktt-006. Nilai ktt-001: `hidden_amount` → ktt-002, tetapi `HIDDEN_AMOUNT` dan `hıdden_amount` (U+0131) → ktt-008. Nilai ktt-004: `hıdden_amount` → ktt-007, `creation` → ktt-005. OE (upstream): `masked_note`, `MASKED_NOTE`, `maſked_note` semuanya ktt-006; `hidden_amount` dan `HIDDEN_AMOUNT` ktt-001 → ktt-008. Jadi varian huruf besar dan lipatan Unicode di Karat memberi urutan bocor yang persis sama dengan upstream. MariaDB langsung: `SELECT` kolom `maſked_note` diterima dan terpetakan ke `masked_note`. Akar: `form_utils.rs:273` `readable_sort_field` memakai `meta.get_field` dengan nama persis; nama yang tidak cocok diperlakukan sebagai kolom standar dan masuk SQL apa adanya. `get_list` tidak terkena (`order_by` `MASKED_NOTE asc` → 403 PermissionError, filters `MASKED_NOTE` → DataError). Fail-safe DEV-45 yang diperluas (K-M5-49) dan klaim draf GHSA K-M5-57 belum berlaku | major → **major** | M5 | G4-fix | kecil |
| G4B-4 | **CONFIRMED** | Karat :19692. **Koreksi klaim reviewer**: `user_limited` TIDAK read-only atas KT Timeline `kt5-timeline-1` (`get_doc_permissions`: write=1, create=1), jadi verifikator mengulang di KT Series `KT-SER-2026-00001` (read=1, write=0). POST `run_doc_method` `dt=KT Series` `method=add_comment`, `args` `comment_type` Shared, `comment_email` Administrator, `comment_by` Administrator → 200; Comment tersimpan dengan `owner` `user_limited`, `comment_type` Shared, `comment_email` Administrator. Varian KT Timeline (Assigned, `user_sysmgr`) juga tersimpan. Insert Comment langsung lewat `/api/resource/Comment` → 403. OE (upstream) untuk permintaan yang sama → 200, Comment Shared/Administrator dengan `owner` `user_limited`. Jadi PARITAS (`handler.py:run_doc_method` cukup read; `Document.add_comment` menerima tiga field dari klien dengan `ignore_permissions`), berbeda dengan `desk/form/utils.py:add_comment` yang memaksanya. Sebelum `793285d` cabang ini D-4 S-HTTP-21. Tidak ada baris U5, DEV, atau kandidat GHSA, padahal kriteria U5 menetapkan fail-safe untuk perilaku yang "menulis tanpa izin" (K1-K4). Kodenya tiru yang benar; yang hilang adalah putusannya. Pilihan: (1) fail-safe DEV baru (paksa `comment_email`/`comment_by`, tolak `comment_type` selain Comment untuk pemanggil HTTP selain Administrator, di semua pintu: `run_doc_method` v1, REST v1/v2 `execute_doc_method`, v2 `run_doc_method`), dengan penanda deviation di `write/role/replicate_role`; atau (2) tiru: baris U5 K12, kandidat GHSA di draf ORCH, catatan risiko di laporan. Keduanya kecil | major → **major** | M5 | Keputusan ORCH | kecil |
| G4E-1 | **CONFIRMED** | Direproduksi dengan biner `karat-difftest` HEAD (salinan scratch) dan tiga DB sekali pakai di MariaDB :3320: `karat_m5r95_p` (pristine, tabX tanpa kolom), `karat_m5r95_a` (`custom_x int(11) NULL DEFAULT NULL`, di tengah), `karat_m5r95_b` (`custom_x varchar(255) NOT NULL DEFAULT ''`, di akhir). `karat-difftest schema --db a --against p` dan `--db b --against p` sama-sama hanya mencetak "kolom `tabX`.`custom_x` hanya di B", jadi `runner.rs:schema_report` (1472-1488) menganggap langkah "dbdiff (skema)" LULUS. A lawan B (bentuk dbdiff penuh) mencetak ColumnDef (`int(11) NULL default=NULL` vs `varchar(255) NOT NULL default=''`) dan urutan kolom. Sebab di kode: `schema.rs:489-512` merender `ColumnOnly` tanpa definisi (Display 221-229), `ColumnOrder` hanya bila himpunan kolom sama (514-521). Log W7b 14692-14738 memperlihatkan hal yang sama pada data nyata (`17. dbdiff (skema) PASS`, lalu segmen penuh gagal di `custom_e2e_ikut`). Upstream `database.py:292-304` dan `get_column_type` 376-390 hanya memakai `column_type`; Karat meniru di `karat-db schema/table.rs:584-604`. Rute (a) K-M5-66 butir 2 melepas satu-satunya pembanding definisi dan posisi kolom untuk langkah non-DEV 1, 2, dan 6. Teks DEV-49 (`deviations.md:65`) dan komentar skenario ("isi DB dan skema kembali sama") tidak akurat. Cakupan nyata saat ini satu skenario gerbang (`rename_fieldname`), dan dengan tafsir luas juga `perm/mask_sort_field` | major → **major** | M5 | G4-fix (sebelum atau bersama rute G4-A (a)); teks DEV-49 lewat ORCH/pemilik baris DEV | sedang |
| G4E-3 | **CONFIRMED** | OE `v95` (:19765, gunicorn 2 worker gthread `--preload` seperti oracle hidup); worker diatribusi dari kenaikan tick `/proc/<pid>/stat` per request, dan hash bootinfo Redis OE dibuang tiap request supaya boot dihitung segar. (1) Baseline 20 request: kedua worker `site_age` 14. (2) UPDATE tabUser `creation` -1 hari (nilai benar 15); sesudah `bench --site <oe> execute frappe.clear_cache`, 20 request 14/14 (basi di kedua worker). (3) `bench clear-cache` (kunci Redis 249 → 21, `metadata_version` berubah, jadi perintah benar-benar jalan): tetap 14/14 basi. (4) `execute frappe.cache_manager.clear_doctype_cache` + jeda 3 dtk: kedua worker 15 (segar). (5) `creation` -1 lagi lalu `clear_cache(doctype='DocType')`: tetap 15/15 basi; `clear_global_cache`: 16/16 segar. (6) Self-check: sesudah `clear_doctype_cache` worker pertama menghitung 17, sesudah `creation` digeser lagi worker kedua menghitung 18; dua worker menyimpan nilai dari "hari" berbeda, jadi sisi A/B self-check `boot_*` yang melewati tengah malam bisa berbeda. Sumber: `cache_manager.py:311-329` (cabang penuh hanya `_SITE_CACHE.clear()` di proses pemanggil, tanpa publish); hanya `clear_doctype_cache:134` dan `installer.py:398/496` yang memanggil `erase_persistent_caches`; `redis_wrapper.py:696-707`; `caching.py:118-135`. Jalur W8 lewat `permission_manager.reset` → ... → `clear_global_cache` cocok dengan sumber, tetapi tidak direproduksi terhadap W8 | major → **major** | M5 | G4-fix; ORCH mengoreksi teks K-M5-66 butir 3 dan handoff-wave4 10.8 (a) (`frappe.clear_cache` → `clear_doctype_cache` atau `clear_global_cache`) | kecil |
| G4A-2 | **CONFIRMED** | Pembuktian di OE, bukan oracle hidup. GET `sign_up` (email `e2e-x`, `full_name` X, `redirect_to` /) sebagai Guest ke OE `v91` → 417 ValidationError "Sign Up is disabled" (tabSingles Website Settings `disable_signup=1`, 0 User `e2e-x` dibuat). Ke Karat pribadi :19691 → 501 NotImplementedError "Karat M1: method frappe.core.doctype.user.user.sign_up". Daftar `@frappe.whitelist` modul `user.py` (21 fungsi) dicocokkan dengan teks S-HTTP-02 (`docs/stubs.md:50`): semua kecuali `sign_up` sudah disebut keluar dari jalur itu (`set_first_password` ikut di-port). `sign_up` tidak disebut di `stubs.md` atau ADR 0003. Kolom "Dihapus di" S-HTTP-02 "M6 (FR-SDK-3 SPEC.md:385; method controller SPEC.md:412)", padahal User ada di baris M5 SPEC.md:411. `docs/m5/users.md:735` menjadwalkan ke "M7 SPEC.md:81", tetapi SPEC.md:81 hanya Data Import, email masuk, OAuth provider, social login, LDAP, 2FA. Dampak kecil: fixture dan Desk tidak memanggil `sign_up` selama `disable_signup=1` | minor → minor | M5 | Keputusan ORCH (port cabang `disable_signup`/`sign_up` di G4-fix, atau baris registri berjangkar sah di S26) | kecil |
| G4A-3 | **CONFIRMED** | `scripts/check-m5-docs.sh` di HEAD mencetak "registri 66 baris (D-4 62, diam 1, D-4+diam 3), 14 pengecualian". Baris registri ber-"pengecualian biaya bernama" = 10. Tabel ADR 0003 "Pengecualian biaya bernama": 14 baris, 4 bertanda "baris dihapus" (S-DOC-15, S-META-09, S-QUERY-05, S-WWW-09). `adr_table` (`check-m5-docs.sh:182-187`) mengambil semua `\| S-`, dan exc = `len(exc)` (:422). Di pra-stempel/final selisih dengan angka "k pengecualian biaya bernama" di `report.md` menjadi galat (soft = errors, :399/:474), jadi laporan dipaksa menulis 14. Laporan M4 menulis 13 untuk 13 baris aktif saat itu, jadi angka itu dimaksudkan sebagai jumlah aktif. Gerbang 7b tidak terpengaruh (baris yang dihapus sudah tidak ada di rows) | minor → minor | M5 | G4-fix (hitungan dan kasus `--self-test`); S26 menulis "10 aktif (4 di-port S23)" di laporan | kecil |
| G4A-4 | **CONFIRMED** | `CHECK_M5_DOCS_VERBOSE=1 scripts/check-m5-docs.sh --self-test`: kasus "final sah" rc 0 ("mode final ... LULUS") dengan `--root` di direktori sementara yang bukan repo git, jadi `--final` lulus tanpa menjalankan git apa pun. Satu-satunya pemeriksaan adalah teks "git diff --name-only" di bagian 13 (:306-307); kasus "final: tanpa git diff --name-only" rc 1 hanya karena teks itu hilang. `subprocess` hanya dipakai di self-test (:896, :904). M5-D23 c (judul "DoD dicek mesin") mewajibkan commit stempel sesudah tiga run hanya menyentuh `docs/`, `CHANGELOG.md`, `CLAUDE.md`; pelanggarannya tidak tertangkap mesin. Kepala skrip (:23) memang hanya menjanjikan "disebut", jadi ini pengerasan M5-D23 c, bukan regresi; `check-m4-docs` juga tidak memeriksanya | minor → minor | M5 | G4-fix | kecil |
| G4A-5 | **CONFIRMED** | `check_history` (`check-m5-docs.sh:360-366`) hanya mewajibkan sedikitnya satu baris `acceptance:n` dan semuanya berawalan "ok", tanpa melihat target. Bukti mesin: fixture self-test `hist_run` (:737-744) menulis "acceptance:n ok x" tanpa target, dan kasus "final sah" rc 0. `ci.sh:495-498`: bila laporan JSON Karat kosong atau tidak ada, `acceptance_history karat` return 0 tanpa baris dan tanpa GAGAL. `stage_e2e-karat` (:752-790) hanya mewajibkan ringkasan H9. History W7b nyata memuat baris oracle dan karat untuk 1-4 ditambah log 3 dan 5, jadi celahnya belum terpakai. Mitigasi: di gerbang M5 semua spec `@M5` bergerbang di tahap `e2e-karat`, sehingga spec Karat yang gagal tetap menggagalkan total; celahnya ada pada bukti acceptance di history (JSON hilang = baris oracle saja) | minor → minor | M5 | G4-fix | kecil |
| G4A-6 | **CONFIRMED** | Laten. Repro lewat replika `check-m5-docs` (tabelnya diurai dari `stub_registry.rs` yang sama; uji Rust tidak dibangun) pada tiga salinan `git archive` HEAD dengan baris uji S-ZZZ-99 "M6 (`SPEC.md:<n>`)": SPEC.md:381 → "gerbang M5 0 bertoken <= M5 dan 0 aturan 7b"; SPEC.md:392 (FR-CLI-5) → "PERINGATAN ... 1 baris aturan 7b (S-ZZZ-99)". `stub_registry.rs:984` `(381, 387, Butir::Milestone(6))` dan uji :1465 menguncinya; judul JOBS :363 diberi M5 (:981) sesuai aturan "milestone terkecil". Baris yang menahan fitur CLI M5 dengan jangkar SPEC.md:381 lolos `KARAT_STUB_GATE=M5`. Saat ini tidak ada baris `stubs.md`/ADR yang memakai SPEC.md:381 | minor → minor | M5 | G4-fix | kecil |
| G4C-1 | **CONFIRMED** | Source: `backups_page.rs:40` `RUNNING_KEY` di `ctx.site.cache` (ditulis :80, dihapus tanpa banding id :83-84); `PERSISTENT_CACHE_KEYS` (`karat-core/src/cache.rs:38-50`) hanya `karat:jobs:*` dan `karat:sched:*`, jadi `clear_site_cache` (`karat-meta/src/cache.rs:635`) ikut menghapus penanda. Upstream `get_jobs` = `q.jobs` + `get_running_jobs_in_queue`; `cache_manager.clear_cache` hanya menghapus `frappe.cache`. Karat (`karat_m5r93` :19693, `KARAT_JOBS_BACKEND=redis`, worker `--queue long`, sesi `user_sysmgr`): call1 Queued, call2 already; penanda terisi, worker SIGSTOP, job 1 started (ada di zset `karat:jobs:started:long`); call3 already; `karat clear-cache` rc 0: penanda kosong, job 1 tetap started; call4 Queued, `LLEN q:long` = 1 (job baru); call5 already. Sesudah SIGCONT dua backup penuh, kedua job failed OutgoingEmailError. Upstream (OE `v93` :19763): `LOCK TABLES tabVersion WRITE` di DB OE menahan mysqldump job (started, `rq:wip` long); call1 Queued, call2 dan call3 already; `bench clear-cache` rc 0, job tetap started; call4 "Backup job is already queued...", tidak ada `rq:queue` baru, hanya satu set backup. Beda teramati yang disyaratkan K-M5-65 b terbukti. Usulan: `SiteQueue::started_ids` membaca zset `started:long` yang sudah ada (minimal: penanda di bawah `karat:jobs:*` + compare-and-delete). Dampak: backup ganda (disk/CPU), tanpa kehilangan data | minor → minor | M5 | G4-fix | kecil |
| G4C-2 | **CONFIRMED** | Source: `config_cmd.rs:64/:72` (`orjson_loads`, serde Value; int > u64 menjadi f64); `literal.rs` memakai u128 untuk hex. Biner `target/debug` dengan sites sementara: `-p k 18446744073709551616` rc 0 menulis `1.8446744073709552e+19`; dict int 23 digit → `1.2345678901234568e+22`; 40 digit → `1.2345678901234568e+39` (semua rc 0, berubah diam-diam). 309/310/400/4.300/4.301 digit sembilan: rc 2 "Error: unexpected character: line 1 column N". `0x1`+32 nol, `1e999`, set, bytes, complex: rc 1 "ValueError: malformed node or string". Pembanding Python 3.14.8 oracle (`docker exec python -I` polos di bawah kunci bersama, tanpa frappe/DB) dengan `ast.literal_eval` + `json.dumps(indent=1, sort_keys=True)` seperti `installer._update_config_file`: int utuh untuk 2^64, 23, 40, 400, 4.300 digit, dan `0x1`+32 nol; `1e999` → Infinity; set/bytes/complex TypeError `json.dumps`; 4.301 digit SyntaxError. Host 3.10.12 sama. **Koreksi**: ambangnya f64::MAX, bukan "> 309 digit" (309 digit sembilan sudah gagal). Int negatif di bawah i64 ditolak clap, dan click juga menolak argumen berawalan `-`, jadi itu bukan beda. Melampaui teks DEV-57. Pemakaian nyata langka | minor → minor | M5 | G4-fix | kecil |
| G4C-3 | **CONFIRMED** | Source: `user.rs:118` di luar loop site, komentar :125 "sekali terisi, site berikutnya tidak ditanya lagi". Upstream `site.py:1147-1158`: loop memanggil `set_user_password(site, 'Administrator', admin_password=None, ...)`, dan `while not password: getpass(...)` memakai parameter lokal, jadi setiap site ditanya. Karat: sites sementara `s1` dan `s2` (keduanya ke DB pribadi `karat_m5r93`), pengendali pty (`pty.fork`) menjalankan `karat --site all set-admin-password` dan menjawab prompt: hanya 1 prompt (untuk `s1`), exit 0. Bahwa `--site all` mengiterasi kedua site dibuktikan dengan `set-config --site all` yang menulis kedua `site_config`. Sisi upstream tidak bisa direproduksi end-to-end (OE hanya punya satu site), tetapi source-nya tegas | minor → minor | M5 | G4-fix | kecil |
| G4C-4 | **CONFIRMED** | Source: rpassword 7.5.5 `src/unix.rs` `DEFAULT_INPUT_PATH=/dev/tty`, dipakai `user.rs:127`, `drop_site.rs:75` (keduanya S22) dan `restore.rs:502` (M4, sudah ada sebelumnya). Karat: sandi lewat pipa ke `setsid -w karat ... set-admin-password` → "Error: /dev/tty: No such device or address (os error 6)", rc 1. Upstream end-to-end di OE `v93`: sandi lewat pipa ke `scripts/oracle-sandbox.sh exec bench --site <oe> set-admin-password` (`docker exec -i` tanpa `-t`) mencetak "Warning: Password input may be echoed." dan prompt, rc 0; login Administrator dengan sandi baru ke OE berhasil. `getpass` Python 3.14.8 oracle dan 3.10.12 host juga jatuh ke stdin dengan GetPassWarning. Dampak terbatas: otomasi lewat stdin gagal, sedangkan argumen posisi dan `--db-root-password`/`root_password` tetap jalan; gagal tertutup tanpa tulisan. `restore.rs:502` ikut sebagai pre-existing M4 | minor → minor | M5 | G4-fix | kecil |
| G4D-2 | **CONFIRMED** | `redirect.rs` `compiled()` mengembalikan Err lewat `?` di `Arc::new(PyRegex::new(pattern)?)` sebelum insert ke cache; `resolve_redirect` juga tidak menulis `website_redirects` di jalur Err, jadi setiap request mengulang parse, translate, dan build yang gagal. Karat :19694 (biner debug) dengan `s/[\w.-]{1,500}`: lima GET `/login` Guest 501 dalam 0,289-0,307 dtk; sesudah `route_redirects` dikosongkan `/login` 200 dalam 0,014-0,030 dtk. Angka release tidak diukur (membangun target release dilarang di scratch root); besarnya di release PLAUSIBLE lebih kecil tetapi tetap per request. Catatan skeptis: `re._compile` CPython juga tidak meng-cache kegagalan, tetapi di upstream pola ini berhasil dikompilasi; biaya ini hanya muncul selama ada aturan pemicu G4D-1 (saat semua halaman memang sudah 501), dan sesudah G4D-1 (1) pemicunya tinggal data hasil migrasi. Karena itu minor, diturunkan dari G4D-1 | minor → minor | M5 | G4-fix, sekalian dengan G4D-1 (berkas sama, `redirect.rs`) | kecil |
| G4E-2 | **CONFIRMED** | `grep -rl 'deviation: DEV-' scenarios/write`: 16 berkas (15 skenario + `dbdiff.yaml`). Pemetaan anggota segmen L7-04 W7b (673 skenario): hanya `login_fail_cold_cache`, `rename_fieldname`, dan `remove_attach_non_str` di segmen GAGAL; 12 lainnya di segmen LULUS (104 diambil, 101 LULUS, 3 GAGAL). Empat tanpa `isolation: reset`: `save_report_limited_reject`, `timeline/follow`, `client/delete_bulk_update`, `child/move_row`. Penguat: `write/file/optimize_file` (M4) ber-`db_diff: { mode: off, deviation: DEV-35 }` dan segmennya LULUS karena aturan sempit `dbdiff.yaml:81-90` (mask DEV-35 hanya untuk File `e2e-*-opt.jpg`); kriteria tersempit handoff 10.7 (a) dan pagar K-M5-66 pun akan mengisolasinya dan membuang pembandingan sempit yang kini lulus. `rename_fieldname` ber-`db_diff: auto`, jadi hanya tercakup lewat kriteria "langkah ber-deviation" yang tidak bisa ditentukan statis | minor → minor | M5 | G4-fix (opt-in eksplisit per skenario, masih di dalam pagar K-M5-66) | kecil |
| G4E-4 | **CONFIRMED** | Biner HEAD dengan proksi 127.0.0.1:19695 yang meneruskan ke OE `v95` tetapi menjawab 500 untuk insert KT Series ke-2..17 (seluruh ronde pemanasan 1): `karat-difftest parallel --target karat --variant p1 --n 50` mencetak "pemanasan serentak (tidak dihitung): ronde 1 0/16, ronde 2 12/16, ronde 3 16/16 2xx", "2xx 50/50", "=> LULUS", exit 0. Kode: `main.rs:1806-1834` memberi plan P1 yang sama (`warmup_rounds` 6) ke oracle dan Karat; judge tidak membaca `warmup_rounds` (`parallel.rs:228-229`); uji unit `parallel.rs:821-826` menerima ronde (12,16); `difftest.sh:430-444` hanya menilai exit. Belum ada kegagalan Karat yang tersembunyi (W7b dan G3: Karat 16/16 di dua ronde) | minor → minor | M5 | G4-fix | kecil |
| G4E-5 | **CONFIRMED** | Kode: `ci.sh:1055/1062` total = `SECONDS - ci_t0`; `ci-stats.py:59` `BUDGETS` M5 = 3300; `check-m5-docs.sh:353-356` menggagalkan final bila total > 3300. **Angka dikoreksi**: run id oracle vs Karat W7b berawal 23.59.58 WIB dan selesai ±00.15.38, jadi tunggu sampai lewat tengah malam untuk W7b hanya ±2-10 dtk, bukan ≥ 960 dtk. Kasus terburuk adalah oracle vs Karat yang terjadwal mulai tepat sesudah ±23.44.20: tunggu ≈ durasinya 940 dtk, total ≈ 2.693 + 940 ≈ 3.633 dtk > 3.300; bila self-check ikut dijaga (G4E-3), terburuk sampai ±1.401 dtk. Proyeksi handoff-wave4 bagian 6 tidak menyebut biaya ini, dan "dicatat terpisah" K-M5-66 butir 3 bertentangan dengan pemeriksa yang membaca total. Tetap minor karena K-M5-66 membolehkan bentuk tolak-mulai yang tanpa biaya waktu | minor → minor | M5 | G4-fix (bentuk tolak-mulai); keputusan ORCH bila bentuk tunggu dipilih (perlakuan waktu tunggu di `ci-stats.py`/`check-m5-docs.sh`) | kecil |
| G4E-6 | **CONFIRMED** | `grep -rn m5d_non2xx scripts docs crates`: hanya `bench.sh:637` dan handoff-s25, tanpa konsumen. `env.txt` dan `mem.tsv` gladi `s25m5d-20261219T094739Z` disalin ke scratch, `m5d_non2xx` diubah menjadi 801 dan Keterangan "0/801 respons 2xx": `python3 -I scripts/bench_summary.py summary ...` tetap memberi M5d putusan "ya". `mem_verdict(point, vmrss_kb)` (`bench_summary.py:237-245`) tidak menerima data keabsahan siklus. Gladi asli `m5d_non2xx: 0`, jadi belum ada salah putusan | minor → minor | M5 | Keputusan ORCH (`scripts/bench_summary.py` tidak punya pemilik gelombang 5; usul G4-fix atau S26 lewat baris baru) | kecil |
| G4E-7 | **CONFIRMED** | `grep -n '45 menit' docs/m5/ci.md`: :371 (W1) dan :807 (bagian 8 butir 6). Baris basi lain yang tidak disebut reviewer: :441 dan :735 ("proyeksi terhadap anggaran 45 menit", padahal `ci-stats` kini 3300 untuk M5). **Koreksi kutipan**: teks K-M5-60 (`decisions.md:142`) berbunyi "Pemeriksa mesin yang memuat angka 45 menit (mis. `check-m5-docs.sh`, laporan) memakai 55 menit untuk M5", bukan "pemeriksa atau dokumen"; jadi ini kerapian dokumen yang bertentangan dengan keputusan, bukan pelanggaran pemeriksa. Pemeriksa mesin sudah 3300 | minor → minor | M5 | S26 (S26a), dengan ORCH menambah baris owners `docs/m5/ci.md` (kini tidak dimiliki S26) | kecil |

Tambahan dari verifikator yang tidak berupa temuan baru:

- **Lensa A**: logout OE memberi 400 (CSRF), tanpa dampak karena OE diturunkan `down --drop`. Temuan pemeriksa
  dibuktikan dengan menjalankan `check-m5-docs` di HEAD, `--self-test`, dan tiga salinan `git archive` di scratch.
- **Lensa B**: oracle hidup tidak disentuh sama sekali. Usulan rute verifikator: G4B-1, G4B-2, G4B-3 ke G4-fix
  (prapemeriksaan guard dan kolom kanonik `get_next`), G4B-4 ke keputusan ORCH (U5 K12).
- **Lensa C**: syarat K-M5-65 b ("kecuali review G4 membuktikan") terpenuhi untuk G4C-1; ORCH tetap boleh memutuskan
  ulang rutenya.
- **Lensa D**: probe tambahan grup bernama `blog/(?P<slug>...)`: dirusak sanitize menjadi `(?P[a-z0-9-]+)`, tercatat
  Broken Redirect karena aturan hook frappe mendahuluinya, dan `/login` tetap 200, sesuai K-M5-65 f. Usulan biaya
  termurah untuk G4D-1 bila port IGNORECASE melebihi anggaran: pemeriksaan saat simpan + teks S-WWW-13 jujur; data
  hasil migrasi tetap memicu dan harus ditulis jujur.
- **Lensa E**: G4-fix jangan menerapkan rute G4-A (a) sebelum dbdiff skema skenario membandingkan definisi dan posisi
  kolom `ColumnOnly`/`TableOnly` (G4E-1) dan sebelum pemilihan isolasi opt-in eksplisit (G4E-2). Langkah (a) G4-B harus
  memakai pemicu yang benar-benar menyiarkan `clear_persistent_cache` dengan doctype=None (G4E-3). Butir E1-E6, E8,
  E11, E12 tidak diverifikasi ulang (checked di review dan bukan temuan).

## 4. Usulan rute untuk ORCH

Bagian ini usulan pencatat, disusun dari usulan verifikator, M5-D20, M5-D22 c, M5-D23 c, K-M5-66, plan bagian 3.2-3.3,
dan `docs/m5/owners.tsv` gelombang 5 (`f8f89f0`). Rute diputuskan ORCH.

Kepemilikan gelombang 5 untuk semua path temuan diperiksa pencatat dengan pola `owners.tsv` (pencocokan glob bash yang
sama dengan `commit-own.sh`). Tabel gelombang 5 hanya memuat ORCH (`*`), S26 (14 path), G4 (`*`), G5 (`*`), dan tujuh
baris `*` untuk file bersama; baris G4-fix belum ada (ORCH menambahkannya saat rute ini diputuskan, termasuk satu
pengecualian `!` per pola S26 untuk setiap tahap G4-fix dan G4-fix-<huruf>; [handoff-keputusan.md](handoff-keputusan.md)
bagian 16). "Tanpa pemilik gel. 5" berarti path hanya cocok dengan ORCH, G4, dan G5, sehingga bisa diberikan ke baris
G4-fix. Hasil pemeriksaan: semua path temuan tanpa pemilik gel. 5, kecuali:

- `scripts/check-m5-docs.sh`, `scripts/ci.sh`, dan `docs/adr/0003-stub-m1-melewati-m4.md` milik berkas **S26**;
- `docs/stubs.md`: hunk pemeriksaan akhir S26 (plan bagian 4 dan 9); baris S-WWW-13 (S23), S-HTTP-02, S-AUTH-13,
  S-DOC-08, dan S-HTTP-21 tidak punya tahap aktif, jadi lewat hunk G4-fix bercatatan atau agen gerbang (M5-D19 b);
- `docs/deviations.md`: baris `*` (hanya baris DEV milik tahap); DEV-45, DEV-49, DEV-57, dan DEV baru lewat ORCH;
- `crates/karat-desk/src/www/mod.rs`: baris `*` hanya untuk baris mod dan registrasi; badannya tanpa pemilik gel. 5;
- `docs/m5/decisions.md`, `docs/m5/plan.md` (tabel U5), `docs/m5/handoff-wave4.md`, dan handoff tahap yang sudah ditutup
  (handoff-g3fixu): ORCH (atau G4 untuk handoff-wave4).

Tanda: **[K]** menyentuh keamanan produk; **[GHSA]** kandidat draf GHSA upstream atau koreksi draf yang disiapkan ORCH
di luar repo; **[H]** menyentuh pagar harness atau uji (lulus palsu, flake, celah cakupan).

### 4.1 Urutan terikat waktu yang disarankan

Urutan gelombang 5 menurut K-M5-66 butir 6: G4-fix (S26a boleh paralel), gladi ulang G4 di jendela gerbang, lalu S26b
(tiga run penutupan berturut-turut atas kode yang sama, lalu commit stempel yang menurut M5-D23 c hanya menyentuh
`docs/`, `CHANGELOG.md`, dan `CLAUDE.md`). Jadi setiap perbaikan kode dan harness di bawah perlu mendarat sebelum
gladi ulang G4, bukan hanya sebelum S26b. Perubahan sesudah gladi ulang memaksa gladi diulang lagi. Usulan urutan:

1. **Keputusan ORCH atas rute K-M5-66 yang tersentuh [H]**, sebelum lajur harness mulai menulis kode G4-A/G4-B:
   - G4E-1 dan G4E-2: syarat sebelum isolasi G4-A opsi (a), yaitu dbdiff skema skenario membandingkan definisi dan
     posisi kolom, dan isolasi opt-in eksplisit per skenario;
   - G4E-3: pemicu yang benar untuk G4-B (`clear_doctype_cache()`/`clear_global_cache()` + jeda) dan cakupan self-check;
   - G4E-5: bentuk penjaga tengah malam dan perlakuan waktu tunggu di anggaran.

   Aturan operasional (c) K-M5-66 butir 3 tetap berlaku untuk gladi ulang sampai penjaga mesin ada. Menurut G4E-3,
   self-check juga tidak boleh melewati tengah malam, dan pemicu (a) yang tertulis sekarang tidak menyegarkan worker.
2. **G4B-1, G4B-2, G4B-3 (major) [K]**: perbaikan kecil di satu lajur akun/Desk, sebelum gladi ulang. G4B-3 juga
   sebelum user mengirim draf GHSA K-M5-57 (draf menyatakan Karat aman) [GHSA]. G4B-1/G4B-2 juga memperluas aturan
   K-M5-52 di ADR 0003 (berkas S26).
3. **G4A-1 = G4D-1 (major) [K] dan G4D-2**: keputusan ORCH lebih dulu (pilah ulang S-WWW-13 dan perilaku baris lama
   hasil migrasi, bagian 4.6 butir 2). Bagian (1) pemeriksaan saat simpan dan (3) teks S-WWW-13 kecil; port `(?i)`
   ASCII atau `size_limit` sedang. Sebelum gladi ulang (kode) dan sebelum S26a mengunci angka registri di laporan.
4. **G4B-4 (major) [K]**: keputusan ORCH (U5 K12). Bila fail-safe DEV: kode di lajur akun/Desk sebelum gladi ulang,
   dengan penanda deviation di `write/role/replicate_role`. Bila tiru: baris U5 di plan, draf GHSA [GHSA], dan catatan
   risiko di laporan (S26a); tanpa kode.
5. **G4C-1..G4C-4 (minor)**: lajur CLI kecil, sebelum gladi ulang (tahap `rust-db` dan `backup-rt` menjalankan
   `karat-cli`). G4C-1 mengubah rute K-M5-65 b dan G4C-2 mengubah DEV-57 (keputusan ORCH).
6. **G4E-4 dan G4A-6 (minor) [H]**: harness dan uji registri, sebelum gladi ulang (P1 sisi Karat dan uji
   `stub_registry` berjalan di run itu).
7. **G4A-3, G4A-4, G4A-5 (minor) [H]**: `check-m5-docs.sh` dan `scripts/ci.sh` milik berkas S26. Harus mendarat sebelum
   S26b memakai mode pra-stempel/final. Bagian `ci.sh` G4A-5 (`stage_e2e-karat` gagal bila JSON laporan tidak ada)
   sebaiknya sebelum gladi ulang, supaya gladi ulang sudah memakai syarat itu. G4A-3 juga menentukan angka pengecualian
   yang ditulis S26a di laporan.
8. **G4E-6 [H]**: sebelum bench resmi S26b (putusan memori NFR-2).
9. **G4E-7 dan G4A-2 (bila dipilih baris registri)**: dokumen; S26a atau G4-fix. G4A-2 bila dipilih port: lajur
   akun/Desk sebelum gladi ulang.

Kapasitas: paling banyak dua agen serentak (K-M5-47). Bila ORCH memecah G4-fix seperti G3-fix, salah satu kemungkinan:

- **Lajur produk: akun, Desk, dan website** (`karat-desk`, `karat-doc`, `karat-auth`, `karat-core` `pyre`): G4B-1,
  G4B-2, G4B-3, G4B-4 (sesudah keputusan), G4A-1/G4D-1, G4D-2, G4A-2 (bila port), ditambah K-M5-63 a-d dan `view_log`
  S-DOC-10 (handoff-wave4 bagian 10 butir 1-6). Lajur ini paling berat.
- **Lajur harness** (`karat-difftest`, `scripts/difftest.sh`, `scripts/bench_summary.py`): G4-A dengan G4E-1/G4E-2,
  G4-B dengan G4E-3/G4E-5, G4E-4, G4E-6, `login_lockout` langkah 20 (K-M5-66 butir 5), dan G4A-6 (uji
  `stub_registry.rs`).
- **Lajur CLI** (`karat-cli`): G4C-1..G4C-4. Kecil; bisa digabung ke lajur harness bila slot terbatas.
- **S26a** (pemilik berkas `check-m5-docs.sh`, `ci.sh`, ADR 0003): G4A-3, G4A-4, G4A-5, teks aturan ADR 0003 untuk
  G4B-1/G4B-2, angka "10 aktif" di laporan, dan G4E-7 bila ORCH memberi baris `docs/m5/ci.md`. Alternatifnya hunk
  G4-fix bercatatan hunk di kedua baris (baca-ubah-`mv` di bawah `flock`, M5-D22 f).

Nama lajur di atas hanya label usulan; label baris `owners.tsv` sebaiknya tidak memakai huruf yang sama dengan G4-A,
G4-B, G4-C (nama temuan gladi di handoff-wave4), supaya tidak tertukar.

### 4.2 Rute per temuan

| Temuan | Severity | Usulan rute | Path dan kepemilikan gelombang 5 | Tanda | Catatan |
| --- | --- | --- | --- | --- | --- |
| G4A-1 = G4D-1 | major | Keputusan ORCH (pilah ulang S-WWW-13, K32, preseden K-M5-48; perilaku baris lama hasil migrasi), lalu G4-fix lajur produk | `crates/karat-core/src/pyre.rs`, `crates/karat-doc/src/website_settings.rs`, `crates/karat-desk/src/www/redirect.rs`, skenario `write/` baru: tanpa pemilik gel. 5; `crates/karat-desk/src/www/mod.rs`: `*` hanya baris mod; baris S-WWW-13 `docs/stubs.md`: tanpa tahap aktif (hunk G4-fix atau agen gerbang) | [K] (ketersediaan) | Dua ID untuk satu cacat. SPEC.md:74: halaman login satu-satunya halaman web Karat, dan justru itu yang mati. Pemulihan hanya lewat API atau sesi yang sudah ada. Diputuskan K-M5-68 |
| G4B-1 | major | G4-fix lajur produk, satu paket dengan G4B-2 | `crates/karat-desk/src/user_admin/account.rs`, `crates/karat-doc/src/guard.rs`, `crates/karat-doc/src/user/update.rs`: tanpa pemilik gel. 5; baris S-AUTH-13/S-DOC-08: tanpa tahap aktif; ADR 0003: **S26** | [K] | Bug Karat, bukan GHSA (upstream sengaja generik, CWE-204). Prapemeriksaan mencakup guard User untuk `db_set` dan guard Error Log untuk insert (koreksi verifikator). Diputuskan K-M5-69, K-M5-70 |
| G4B-2 | major ((b) minor, pra-M5) | G4-fix lajur produk; keputusan ORCH untuk perluasan aturan K-M5-52 dan untuk bagian (b) login | `account.rs`, `crates/karat-doc/src/user/validate.rs`, `crates/karat-auth/src/login.rs`, `guard.rs`: tanpa pemilik gel. 5; ADR 0003: **S26** | [K] | Sandi berganti dan sesi terhapus di balik 501. Pemicu bawaan fixture: `logout_on_password_reset=1`. Diputuskan K-M5-69 (a), K-M5-70, K-M5-75 (b) |
| G4B-3 | major | G4-fix lajur produk; ORCH mengoreksi draf GHSA K-M5-57 | `crates/karat-desk/src/timeline/form_utils.rs`, `scenarios/read/timeline/get_next.yaml`, uji `g3fixu_get_next_db`: tanpa pemilik gel. 5; DEV-45: lewat ORCH | [K] [GHSA] | Nama kolom kanonik lewat pencocokan identifier MariaDB; pembandingan ASCII tanpa peka huruf tidak cukup (ſ, ı). Diputuskan K-M5-69, K-M5-80 |
| G4B-4 | major | Keputusan ORCH (U5 K12: fail-safe DEV baru atau tiru + GHSA), lalu G4-fix bila DEV | `crates/karat-doc/src/ops.rs`, `crates/karat-desk/src/handler.rs`, REST v1/v2 `execute_doc_method`, `scenarios/write/role/replicate_role.yaml`: tanpa pemilik gel. 5; tabel U5 `docs/m5/plan.md`: ORCH; baris S-HTTP-21: tanpa tahap aktif; DEV baru: ORCH | [K] [GHSA bila tiru] | Paritas upstream terbukti di OE. Kriteria U5 memberi fail-safe untuk perilaku "menulis tanpa izin" (K1-K4). Diputuskan K-M5-71, K-M5-80 |
| G4E-1 | major | Keputusan ORCH (revisi K-M5-66 butir 2), lalu G4-fix lajur harness sebelum atau bersama G4-A (a) | `crates/karat-difftest/src/schema.rs`, `runner.rs`, `suite.rs`, `scenarios/write/custom_field/rename_fieldname.yaml`: tanpa pemilik gel. 5; DEV-49: lewat ORCH | [H] | Teks DEV-49 dan komentar skenario perlu dikoreksi. Diputuskan K-M5-73 |
| G4E-3 | major | Keputusan ORCH (koreksi K-M5-66 butir 3 dan handoff-wave4 10.8 a), lalu G4-fix lajur harness | `scripts/difftest.sh`: tanpa pemilik gel. 5; `scripts/ci.sh`: **S26** (bila penjaga di `ci.sh`); `docs/m5/decisions.md`: ORCH | [H] | Pemicu yang menyiarkan: `clear_doctype_cache()` tanpa argumen atau `clear_global_cache()`, + jeda ±3 dtk; self-check ikut dijaga. Diputuskan K-M5-74 |
| G4A-2 | minor | Keputusan ORCH (port `sign_up` di G4-fix, atau baris registri berjangkar sah di S26a/G4-fix) | `account.rs`: tanpa pemilik gel. 5; baris S-HTTP-02: tanpa tahap aktif; `docs/m5/users.md`: tanpa pemilik gel. 5 | – | Fixture `disable_signup=1`; Desk tidak memanggilnya. Diputuskan K-M5-72 |
| G4A-3 | minor | S26a (pemilik berkas) atau hunk G4-fix; S26 menulis "10 aktif (4 di-port S23)" | `scripts/check-m5-docs.sh`: **S26** | [H] | Mengubah angka yang wajib ditulis di laporan M5. Diputuskan K-M5-78 |
| G4A-4 | minor | S26a atau hunk G4-fix, sebelum mode final | `scripts/check-m5-docs.sh`: **S26** | [H] | Pengerasan M5-D23 c; `check-m4-docs` juga tidak memeriksanya. Diputuskan K-M5-78 |
| G4A-5 | minor | S26a atau hunk G4-fix; bagian `ci.sh` sebelum gladi ulang | `scripts/check-m5-docs.sh`, `scripts/ci.sh`: **S26** | [H] | Celah belum terpakai di W7b. Diputuskan K-M5-77 (`ci.sh`), K-M5-78 (`check-m5-docs.sh`) |
| G4A-6 | minor | G4-fix lajur harness | `crates/karat-cli/tests/stub_registry.rs`: tanpa pemilik gel. 5 (`check-m5-docs.sh` mengurai tabel dari berkas itu, jadi kemungkinan tanpa perubahan) | [H] | Laten. Diputuskan K-M5-77 |
| G4C-1 | minor | Keputusan ORCH (revisi K-M5-65 b), lalu G4-fix lajur CLI | `crates/karat-cli/src/admin/backups_page.rs`, `crates/karat-core/src/cache.rs`, `crates/karat-meta/src/cache.rs`, karat-jobs (`SiteQueue`): tanpa pemilik gel. 5 | – | Syarat "kecuali review G4 membuktikan beda teramati" terpenuhi. Diputuskan K-M5-76 |
| G4C-2 | minor | Keputusan ORCH (fail-closed + perluasan DEV-57, atau tulis literal int apa adanya), lalu G4-fix lajur CLI | `crates/karat-cli/src/admin/config_cmd.rs`, `literal.rs`: tanpa pemilik gel. 5; DEV-57: lewat ORCH | – | Nilai berubah diam-diam menjadi float; ambang f64::MAX. Diputuskan K-M5-76 |
| G4C-3 | minor | G4-fix lajur CLI | `crates/karat-cli/src/admin/user.rs`: tanpa pemilik gel. 5 | – | Satu baris dipindah ke dalam loop. Diputuskan K-M5-76 |
| G4C-4 | minor | G4-fix lajur CLI | `user.rs`, `crates/karat-cli/src/admin/drop_site.rs`, `crates/karat-cli/src/restore.rs`: tanpa pemilik gel. 5 | – | `restore.rs:502` pre-existing M4. Diputuskan K-M5-76 |
| G4D-2 | minor | G4-fix lajur produk, sekalian dengan G4D-1 | `redirect.rs`: tanpa pemilik gel. 5 | [K] (ringan) | Turunan G4D-1; pemicu sesudah perbaikan tinggal data hasil migrasi. Diputuskan K-M5-68 |
| G4E-2 | minor | Keputusan ORCH (revisi K-M5-66 butir 2: opt-in eksplisit), lalu G4-fix lajur harness | `suite.rs` (dan loader skenario): tanpa pemilik gel. 5; `decisions.md`: ORCH | [H] | `optimize_file` (DEV-35) ikut terancam oleh kriteria tersempit. Diputuskan K-M5-73 |
| G4E-4 | minor | G4-fix lajur harness | `crates/karat-difftest/src/parallel.rs`, `main.rs`: tanpa pemilik gel. 5 | [H] | Menjawab pemeriksaan K-M5-55. Diputuskan K-M5-77 |
| G4E-5 | minor | G4-fix (bentuk tolak-mulai); keputusan ORCH bila bentuk tunggu (perlakuan waktu tunggu terhadap M5-D4) | `scripts/ci.sh`, `scripts/check-m5-docs.sh`: **S26**; `scripts/report/ci-stats.py`, `scripts/difftest.sh`: tanpa pemilik gel. 5 | [H] | Titik temu `scripts/ci.sh` sudah dicatat [handoff-keputusan.md](handoff-keputusan.md) bagian 16. Diputuskan K-M5-74 |
| G4E-6 | minor | Keputusan ORCH (baris pemilik), lalu G4-fix lajur harness atau S26 | `scripts/bench_summary.py`, `scripts/bench.sh`: tanpa pemilik gel. 5 | [H] | Sebelum bench resmi S26b. Diputuskan K-M5-77 |
| G4E-7 | minor | S26a, dengan baris owners `docs/m5/ci.md` dari ORCH | `docs/m5/ci.md`: tanpa pemilik gel. 5 | – | Juga baris :441 dan :735 (verifikator). Diputuskan K-M5-77 |

Tidak ada temuan yang diusulkan ke M6 atau M7. Bagian (b) G4B-2 (sesi yatim saat login dengan User Type non-standar)
sudah ada sejak M1/M2; ORCH bisa memasukkannya ke lajur produk bersama (a) atau mencatatnya untuk M6/M7.

### 4.3 Keputusan yang sudah ada dan disentuh temuan

| Keputusan | Temuan | Yang berubah | Usulan untuk keputusan |
| --- | --- | --- | --- |
| K-M5-66 butir 2 (G4-A opsi a) | G4E-1, G4E-2 | Pagar "dbdiff skenario itu sendiri tidak berubah" tidak cukup, karena dbdiff skema skenario lebih lemah dari dbdiff penuh. Kriteria "langkah ber-deviation dengan selisih db" tidak bisa ditentukan statis | Tambah syarat: dbdiff skema skenario membandingkan definisi dan posisi kolom `ColumnOnly`/`TableOnly`, isolasi opt-in eksplisit per skenario yang divalidasi loader, dan uji suite skenario ber-langkah-DEV tanpa opt-in tetap gagal |
| K-M5-66 butir 3 (G4-B opsi a dan penjaga) | G4E-3, G4E-5 | `frappe.clear_cache()` tidak menyiarkan ke worker lain; self-check juga terpapar; bentuk "tunggu" masuk total anggaran | Ganti pemicu ke `clear_doctype_cache()`/`clear_global_cache()` + jeda, sebelum self-check dan oracle vs Karat; pilih bentuk tolak-mulai, atau putuskan perlakuan waktu tunggu (M5-D4) |
| K-M5-66 butir 6 (gladi ulang sebelum S26b) | semua kode | M5-D23 c membuat setiap perbaikan kode praktis wajib mendarat sebelum gladi ulang | Tegaskan bahwa G4-fix selesai seluruhnya (termasuk butir major review ini) sebelum gladi ulang |
| K-M5-65 a (DEV-57) | G4C-2 | DEV-57 hanya membahas kelas pesan SyntaxError; ada nilai yang berubah diam-diam dan beda exit code | Fail-closed untuk int di luar i64/u64 dan non-finite, lalu perluas DEV-57 |
| K-M5-65 b (`started_ids` ke M6) | G4C-1 | Syarat pengecualian "kecuali review G4 membuktikan beda teramati" terpenuhi (OE vs Karat) | Rute ke G4-fix lajur CLI |
| K-M5-57 dan DEV-45 (draf GHSA `get_next`) | G4B-3 | Klaim bahwa Karat sudah aman belum berlaku | Koreksi draf sebelum dikirim user; tunggu perbaikan G4B-3 |
| K-M5-45 (a) dan tabel U5 | G4B-4 | Cabang `add_comment` dibuka sebagai tiru tanpa putusan | Baris U5 K12 (fail-safe DEV atau tiru + GHSA) |
| K-M5-52 (aturan D-4 sebelum commit tengah, ADR 0003) | G4B-1, G4B-2 | Sapuan hanya D-4 khusus; pagar lifecycle S-DOC-08 berbasis konfigurasi tidak tercakup, dan prapemeriksaan "tanpa enumerasi" belum mencakup guard Error Log | Perluas aturan dan tabel sapuan ke pagar S-DOC-08 (User, Error Log, Activity Log); ADR 0003 di gelombang 5 milik S26 |
| K-M5-55 (pemanasan P1 diterima) | G4E-4 | Pemanasan juga berjalan ke Karat tanpa dinilai | Pemanasan hanya untuk oracle, atau nilai ronde Karat |
| K-M5-60 (anggaran 55 menit) | G4E-7, G4E-5 | Dokumen `ci.md` masih 45 menit; waktu tunggu penjaga masuk total | Koreksi dokumen di S26a; lihat K-M5-66 butir 3 |
| K32 untuk baris S23 S-WWW-13 | G4A-1, G4D-1 | Jangkar M7 "masukan eksotis yang sudah fail-closed" tidak sah (preseden K-M5-48) | Pilah ulang ke M5 |
| K-M5-63 a-d (sisa ke G4-fix) | – | Tidak berubah. Teks S-DOC-20 "sampai 4.300 digit tetap D-4" baru akurat sesudah K-M5-63 c (butir A5) | Tetap di lajur produk |

### 4.4 Butir unchecked yang dibawa ke laporan M5

Dibawa sekali (M5-D20). Tidak ada review gerbang sesudah G4, jadi butir ini masuk laporan M5 (S26a/S26b). Kolom kedua
adalah yang perlu diperiksa ulang sesudah perbaikan, sebaiknya oleh agen gladi ulang G4 atau S26b, dan ditulis
statusnya di laporan.

| Butir | Diperiksa ulang sesudah perbaikan |
| --- | --- |
| B6 | `reset_password` memberi status dan badan yang sama untuk user ada, tidak ada, nonaktif, dan Administrator dengan Notification atas User, Notification standar "Error Log" yang di-enable, dan User Type non-standar (G4B-1); jalur Email Account keluar tetap benar |
| B8 | Endpoint `update_password` dengan pagar S-DOC-08 atas User: D-4 sebelum commit tengah apa pun, `__Auth` dan `tabSessions` tidak berubah; tabel sapuan dan ADR 0003 memuat pagar lifecycle; keputusan untuk `login`/`login_as` bagian (b) (G4B-2) |
| B9 | Putusan U5 untuk `add_comment` lewat `run_doc_method` terimplementasi dan bertanda `deviation:` bila fail-safe, atau tercatat sebagai tiru dengan GHSA (G4B-4) |
| B11 | `get_next` dengan `sort_field` huruf besar dan lipatan Unicode (`MASKED_NOTE`, `maſked_note`, `HIDDEN_AMOUNT`, `hıdden_amount`) diganti `creation` seperti nama persis; langkah `deviation: DEV-45` di `read/timeline/get_next` (G4B-3) |
| E7 | Pemanasan P1 tidak menyembunyikan kegagalan sisi Karat (G4E-4) |
| E9 | Proyeksi tiga run penutupan memasukkan bentuk penjaga tengah malam yang dipilih (G4E-5) |
| E10 | Putusan memori M5d bergantung pada keabsahan siklus (`m5d_non2xx`) (G4E-6) |
| E13 | Isolasi G4-A tidak melonggarkan pembandingan: dbdiff skema skenario membandingkan definisi kolom, isolasi opt-in eksplisit, dan skenario yang kini lulus segmen tetap ikut dbdiff penuh (G4E-1, G4E-2) |
| E14 | Penyegaran cache oracle G4-B benar-benar menyegarkan semua worker, dan self-check maupun oracle vs Karat tidak melewati tengah malam dengan cache basi (G4E-3) |
| E15 | `docs/m5/ci.md` memakai 55 menit untuk M5 (G4E-7) |

Butir checked yang menghasilkan temuan (A1, A3, A6, A7, A8, A15; C1, C3, C10; D10, D11, D13) diperiksa lewat rute
temuannya, bukan sebagai butir unchecked. Butir unchecked review G3 (A6, A13, B8, B13, D1, E1, E3, E6) sudah diperiksa
agen gerbang G4 dan semuanya checked ([handoff-wave4.md](handoff-wave4.md) bagian 8). Review ini menemukan aspek baru di
sekitar dua di antaranya: B8 G3 (`reset_password`) → G4B-1, dan B13 G3 (atomisitas ganti sandi) → G4B-2. Sisa catatan
review G3 4.5 yang menyebut G4: Version User selesai di B14 (paritas); butir runtime Submission Queue (lensa D review
G3, handoff-wave4 bagian 10 butir 12) tidak masuk daftar periksa lensa mana pun di review G4, jadi dibawa ke laporan
M5/M7.

### 4.5 Catatan tanpa temuan yang perlu pemilik

- **Teks registri kecil (A)**: sel S-DOC-20 memuat `|x|` tanpa escape. Pengurai Rust aman karena memecah pada ` | `,
  tetapi tabel GFM rusak saat dirender (warisan K26). Kalimat S-AUTH-13 "reset_password menjawab OutgoingEmailError
  seperti upstream" maksudnya menangkap lalu menulis Error Log dengan respons 200. Tabel E-18 handoff-s24 berjumlah 41
  langkah, bukan 40. Usulan: pemeriksaan akhir registri S26 (plan bagian 4).
- **Rekaman audit method (A10)**: method di balik `run_doc_method` tidak diaudit per nama (sesuai rancangan). Catatan
  laporan.
- **DEV-48 tanpa penanda skenario (B3)**: fixture tidak punya role ber-read tanpa write Customize Form. Opsi: skenario
  OE `isolation: reset` yang menyisipkan Custom DocPerm read, untuk bukti difftest. Bukan syarat M5.
- **K7/K10 dan G3-fix-a (B5, B12)**: tidak diuji ulang hidup di lensa B (lensa C menutup K7; G3-fix-a punya uji
  deterministik). Tanpa tindakan.
- **Span kode dua backtick di Comment (B15)**: tetap 501 S-DESK-09 sebagai sintaks eksotis, sesuai baris. Tanpa
  tindakan selain teks baris yang jujur (K-M5-63 a).
- **Komentar `config_cmd.rs:7-8` (C)**: menyebut gunicorn membaca config per request, padahal upstream juga memakai
  `site_cache` ttl=60. Perilaku sudah benar; perbaikan komentar bisa ikut lajur CLI.
- **`check_path_safety` (C)**: realpath gaya abspath-dulu (`karat-doc` `file/store.rs:68`) berbeda dari
  `posixpath.realpath` hanya bila ada symlink di `private/backups` yang diikuti `..`. Kasus dibuat-buat; catatan
  laporan.
- **`/backups` 200 dengan berkas nyata (C8)**: tidak dibandingkan ke oracle karena oracle tanpa backup; memakai
  `accel_redirect` yang sama dengan `/private/files`. Catatan laporan.
- **Regex redirect (D)**: backtracking fancy-regex lebih aman dari sre untuk `(a\|aa)+$`; batas backtrack sebagai D-4
  per request tidak teramati di pola uji. Komentar `read/filter_shape/between_non_ascii.yaml` menyebut S-QUERY-05
  sebagai riwayat (akurat).
- **Memo O3 sesudah penanda O5 (E1)**: aman selama tidak ada after-response task yang meng-enqueue (benar di HEAD:
  `commit_after_response` berjalan sebelum respons di `form/load.rs:203`, `Session.update` tanpa enqueue). Usulan:
  asumsi ini ditulis di `docs/difftest.md` bagian O5 atau dijaga uji, supaya port M6 yang menambah enqueue
  after-response tidak diam-diam melonggarkannya.
- **`DdlSnapshot` (E4)**: tabel yang tidak pristine saat begin lalu dibangun ulang `ALGORITHM=COPY` masih lewat
  snapshot (probe G3-fix-h 1/6 diam). Tidak terjangkau skenario saat ini. Catatan M6.
- **A9 (E5)**: SIGKILL atau OOM di luar jangkauan Drop; refaktor duplikasi sudah K-M5-65 c (M7).
- **Sidik `ciopt` (E6)**: tidak mencakup config Cargo di direktori induk atau `$CARGO_HOME` dan env `RUSTFLAGS` (saat
  ini tidak ada; toolchain dipin). Catatan.
- **`heavy.sh` (E11)**: proses anak yatim (mis. `karat serve` dari `ci.sh` yang mati tidak wajar) ikut memegang kunci,
  dan sesudah `HEAVY_LOCK_WAIT` perintah berjalan tanpa giliran (dengan peringatan). Catatan operasional untuk
  orchestrator.

### 4.6 Keputusan ORCH yang diminta

1. **Status blocking**. Verifikator tidak menilai satu pun temuan sebagai blocker. Ada delapan major (tujuh cacat),
   lima di antaranya kelas keamanan produk (G4A-1/G4D-1 ketersediaan, G4B-1, G4B-2, G4B-3, G4B-4) dan dua pagar
   harness (G4E-1, G4E-3) yang menyentuh rute G4-A/G4-B K-M5-66. Usulan pencatat: perlakukan major sebagai prasyarat
   gladi ulang G4 (bagian 4.1). **Diputuskan K-M5-67.**
2. **G4A-1 = G4D-1**: pilah ulang S-WWW-13 (K32, preseden K-M5-48) ke M5. Cakupan yang diminta: (1) pemeriksaan saat
   simpan (translate + build fancy-regex di `validate_redirects`); (2) port `(?i)` ASCII dan/atau `size_limit`; (3) teks
   S-WWW-13 jujur, termasuk radius kegagalan untuk data hasil migrasi; (4) skenario `write/` OE vs Karat. Juga perilaku
   untuk baris lama hasil migrasi yang tetap tidak bisa dievaluasi: tetap D-4 seluruh website dengan teks jujur, atau
   bentuk lain yang tidak mengarang respons. **Diputuskan K-M5-68.**
3. **G4B-4**: baris U5 K12. (1) fail-safe DEV baru (paksa `comment_email`/`comment_by`, tolak `comment_type` selain
   Comment untuk pemanggil selain Administrator di semua pintu), atau (2) tiru dengan GHSA dan catatan risiko. **Diputuskan K-M5-71.**
4. **G4A-2**: port `sign_up` (cabang `disable_signup` dan seterusnya) atau baris registri berjangkar sah; jangkar mana
   yang sah (SPEC.md:411 M5, SPEC.md:74 non-goal, atau lainnya). **Diputuskan K-M5-72.**
5. **K-M5-66 butir 2**: syarat tambahan G4-A (a) dari G4E-1 dan G4E-2, koreksi teks DEV-49 dan komentar skenario
   `rename_fieldname`, dan perlakuan `optimize_file` (DEV-35). **Diputuskan K-M5-73.**
6. **K-M5-66 butir 3**: koreksi pemicu G4-B (G4E-3), cakupan self-check, dan bentuk penjaga serta perlakuan waktu tunggu
   terhadap anggaran M5-D4 (G4E-5). **Diputuskan K-M5-74.**
7. **K-M5-65 b**: `started_ids` (atau penanda di `karat:jobs:*`) ke G4-fix, bukan M6 (G4C-1). **Diputuskan K-M5-76.**
8. **K-M5-65 a dan DEV-57**: fail-closed untuk int besar dan non-finite dengan perluasan DEV-57, atau tulis literal int
   apa adanya (G4C-2). **Diputuskan K-M5-76.**
9. **K-M5-52 dan ADR 0003**: perluasan aturan "D-4 sebelum commit tengah" dan "tanpa enumerasi" ke pagar S-DOC-08
   berbasis konfigurasi (User, Error Log, Activity Log); perlakuan bagian (b) G4B-2 (login, pra-M5); siapa yang menulis
   ADR 0003 di gelombang 5 (S26 pemilik berkas, atau hunk G4-fix). **Diputuskan K-M5-70 dan K-M5-75; ADR 0003 ditulis S26a (K-M5-78).**
10. **GHSA**: koreksi draf K-M5-57 sisi Karat (G4B-3) sebelum dikirim user; draf baru untuk G4B-4 bila tiru. **Diputuskan K-M5-80.**
11. **Pemilik path gelombang 5**: baris G4-fix (dan lajurnya) dengan pengecualian `!` untuk path S26 per tahap; hunk
    `check-m5-docs.sh`/`ci.sh` untuk G4A-3..G4A-5 dan penjaga G4-B (S26a atau hunk G4-fix bercatatan di kedua baris);
    `scripts/bench_summary.py` (G4E-6) dan `docs/m5/ci.md` (G4E-7) yang kini tanpa pemilik; hunk `docs/stubs.md`
    S-WWW-13, S-HTTP-02, S-AUTH-13, S-DOC-08, S-HTTP-21; hunk `docs/deviations.md` DEV-45, DEV-49, DEV-57, dan DEV baru
    G4B-4. **Diputuskan K-M5-79 (owners.tsv), K-M5-77, K-M5-78.**
12. **Jumlah lajur dan urutan** G4-fix dengan batas dua agen serentak (bagian 4.1), termasuk apakah S26a mulai paralel
    sekarang atau sesudah keputusan butir 2-11. **Diputuskan K-M5-79.**
13. **Pemulihan oracle**: jejak `tabUser.last_active` `user_limited` (reviewer B, 20 Des 00.37) membuat
    `reset-db --verify-only` terhadap oracle hidup gagal sampai pemulihan di jendela gladi ulang G4 (bagian 5). **Diputuskan K-M5-81.**

## 5. Lingkungan, sentuhan oracle, dan sisa pembersihan (untuk ORCH)

Sentuhan oracle hidup selama review dan verifikasi (dilaporkan agen). Tidak ada login Administrator ke oracle hidup, OE
di atas oracle hidup, Playwright, skenario `write/`/reset, tulisan, atau dokumen `e2e-`/`research-m5-` di oracle hidup:

- **Reviewer A**: dua SELECT dan satu GET Guest `sign_up` yang berhenti sebelum tulisan (`disable_signup=1` → 417),
  tanpa login, di bawah kunci bersama. **Verifikator A**: tidak menulis ke oracle hidup; bukti tulis di OE `v91`.
- **Reviewer B**: GET dengan token `user_limited` di bawah kunci bersama (`run_doc_method` AttributeError,
  `get_perm_info`, `get_all_roles`, `get_scheduler_status`, `get_fields_label`, `get_open_count`); jejak
  `tabUser.last_active` `user_limited` 20 Des 00.37.52 (pola review G3). **Verifikator B**: tidak menyentuh oracle hidup
  sama sekali.
- **Reviewer C**: `bench version` (empat format) lewat `docker exec` dan satu SELECT tabSingles `backup_limit`, di bawah
  kunci bersama. **Verifikator C**: dua `docker exec -i` `python -I` polos di container backend (literal_eval, json,
  getpass) tanpa frappe, DB, login, atau tulisan, di bawah kunci bersama.
- **Reviewer D**: GET Guest `/api/resource/KT Public` (30 masukan tepi dateutil) tanpa login, token, atau tulisan, di
  bawah kunci bersama. Pembanding Python memakai container sekali pakai `--rm --network none` dari image oracle, bukan
  container oracle hidup. **Verifikator D**: tidak menyentuh oracle hidup.
- **Reviewer E**: satu query baca (`creation` Administrator dan `time_zone`) di bawah kunci bersama, tanpa login atau
  sesi. **Verifikator E**: tidak menyentuh oracle hidup.

Cek pencatat 20 Des ±01.40 (satu sesi `mysql --no-defaults` READ ONLY di bawah `oracle_lock_shared`): tabSeries `'' 12`,
`KT- 2`, `KT-SER-2026- 3`, `KTS- 7`; counter Document Naming Rule tidak ada yang ≠ 0; Dashboard Settings 0; tabSessions
0; tabError Log 0; tabEmail Account 0; tidak ada Custom Field atau Comment uji reviewer/verifikator; tidak ada
`/tmp/karat-oracle.lock.dirty` atau `.window`. `tabUser.last_active` `user_limited` 20 Des 00.37 adalah jejak reviewer B
(`user_sysmgr` NULL, sudah dipulihkan jendela G4), sehingga `reset-db --verify-only` terhadap oracle hidup gagal sampai
pemulihan berikutnya (jendela gladi ulang G4). Itu bukan regresi; counter tetap. Container oracle "Up 4 days"
(`karat-oracle-configurator-1` Exited 0, wadah satu kali pakai bench yang memang berhenti sendiri).

OE dipakai kelima verifikator dengan slot `res-lock oe` (paling banyak dua serentak): `v91` (A), `v92` (B), `v93` (C),
`v94` (D), dan `v95` (E). Semuanya diakhiri `oracle-sandbox.sh down --drop` (DB OE dan user-nya dibuang, slot dilepas).
Verifikator C memakai `LOCK TABLES tabVersion WRITE` di DB OE sendiri untuk menahan job backup berstatus started, lalu
KILL sesi itu; verifikator E menggeser `tabUser.creation` Administrator di DB OE sendiri. Port Karat pribadi reviewer
`1964N` dan verifikator `1969N` (M5-D20 `196NN`).

Memori: tidak ada perintah berat (cargo) selama review; proses hidup lama lewat `HEAVY_NOLOCK=1 scripts/heavy.sh`.
Jurnal host (dicek pencatat ±01.40): sejak catatan review G3 (19 Des ±03.40), satu-satunya pembunuhan systemd-oomd
terjadi 19 Des 17.52 di gelombang 4 (scope Chrome 214 proses dan satu scope `run-*` 27 proses, yaitu kompilasi `make
check` S22 yang diulang dengan `CARGO_BUILD_JOBS=1`; handoff-s22). Scope VS Code tidak terkena, dan tidak ada pembunuhan
selama review G4.

Pemeriksaan pencatat 20 Des ±01.40: tidak ada DB atau user MariaDB `karat_m5*`, tidak ada kunci Redis `karat_m5*` atau
`karat_test_*` di 6320, tidak ada proses `karat serve`/`worker`/`schedule`, `karat-difftest`, atau Playwright, tidak ada
port 19600-19999 yang listen, semua slot `res-lock` bebas (`MemAvailable` 6.653 MiB, swap terpakai 7.269 MiB), tidak ada
`var/sites-karat_m5*`, isi `target/oe`, salinan biner `target/r*-copy`, `target/wt-*`, atau worktree tambahan. Disk `/`
11 GB bebas, `/home` 59 GB bebas.

Sisa pembersihan: tidak ada `rm -rf` atau perintah docker yang ditolak izin; kesepuluh agen melaporkan `cleanup_done`
true. Scratch `m5-review-g4` (±696 KB) dan `m5-verify-g4` (±532 KB) di disk root hanya berisi `progress.md`, log, data
perbandingan, dan skrip probe, tanpa biner. Sebagian skrip probe memuat kredensial dev yang sudah tercatat di
`CLAUDE.md` (API key fixture, password root MariaDB dev). Usulan: dihapus orchestrator sesudah G4-fix membaca skrip
repro yang relevan (pola sisa scratch [review-g3.md](review-g3.md) bagian 5). Scratch `m5-g4` (±8,8 MB, agen
gerbang G4) di luar cakupan review ini.

## 6. Verifikasi perbaikan gelombang 5 (gelombang 5b, K-M5-83)

Verifikasi adversarial atas perbaikan gelombang 5, dijalankan sebelum gladi ulang ke-2 menurut K-M5-83 (butir E9
keputusan ORCH pasca-gladi, [decisions.md](decisions.md)). Yang diperiksa: lajur G4-fix-h, G4-fix-u, G4-fix-j, S26a,
dan perbaikan gladi ulang G4 (`7b7fdac`, `416f838`), dalam rentang `b35a611..81da3b5`. Verifikasi berjalan 20 Des 2026
pagi di workflow `wf_16c9fdbc-076` (gelombang 5b). Ada dua lensa verifikator baca-saja. Setiap lensa diikuti agen
skeptis yang mencoba membantah setiap temuan:

- **P** (akun, Desk, keamanan): G4B-1..G4B-4 (K-M5-69, K-M5-71), sapuan K-M5-70 di jalur bercommit tengah, `sign_up`
  (K-M5-72), K-M5-63 b, View Log mode baca-saja, dan regresi OE vs Karat;
- **W** (website, core, CLI, harness): regex redirect `pyre` (K-M5-68), markdown2 (K-M5-63 a), `cint` (K-M5-63 c,
  K-M5-82 d), penanda job backup, `set-config -p`, dan prompt sandi (K-M5-76), harness dan CI G4-fix-h (K-M5-73,
  K-M5-74, K-M5-77), serta perbaikan gladi ulang.

Peran, waktu (20 Des, WIB, dari mtime berkas scratch, indikatif), HEAD, port, dan DB:

| Peran | Agen | Waktu | HEAD | Port dan DB |
| --- | --- | --- | --- | --- |
| Verifikator | lensa P | 10.12–10.48 | `416f838`. HEAD akhir `81da3b5` hanya mengubah dokumen dan skrip, tanpa `crates/`. Biner debug dibangun dari HEAD lewat `scripts/heavy.sh`, target dir `/mnt/01DBBA1D2B3C1F60/karat-verify-g5-P` | Karat `karat_m5r61` :19661; OE `r61` (`karat_m5r61_oe` :19761/19861/19961) |
| Verifikator | lensa W | 10.23–10.47 | `81da3b5` (rentang `b35a611..HEAD`), working tree bersih. Biner Karat dan harness rilis `vwh` di atas karat-core HEAD, target dir `/mnt/01DBBA1D2B3C1F60/karat-verify-g5-W` | Karat `karat_m5r62` :19662 (`karat serve` dan `karat worker --queue long`); DB sekali pakai `karat_m5r62_{p,a,b,c}`; tanpa OE; Python pembanding di container sekali pakai image oracle |
| Skeptis | lensa P | ±10.49–11.00 | `81da3b5`. Biner debug dibangun sendiri dari `git archive`, target dir `/mnt/01DBBA1D2B3C1F60/karat-verify-g5-P-sk` | Karat `karat_m5v71` :19671; OE `v71` (`karat_m5v71_oe` :19771/19871/19971) |
| Skeptis | lensa W | 10.50–11.00 | `81da3b5`: salinan `target/ciopt/karat` (stamp rev `7b7fdac`; crate Karat identik dengan HEAD) dan probe Rust karat-core HEAD. Probe karat-core `b35a611` (`git archive`) menjadi pembanding regresi. Target dir `/mnt/01DBBA1D2B3C1F60/karat-verify-g5-W-sk` | Karat `karat_m5v72` :19672; tanpa OE; Python pembanding di container sekali pakai image oracle |
| Pencatat | `ORCH catat verifikasi` (commit `-s ORCH`) | mulai 11.05 | `81da3b5` | – |

Verifikator P mulai bersamaan dengan agen "ORCH pasca-gladi" (10.10–10.22, yang hanya mengubah dokumen dan
`owners.tsv`), lalu berjalan bersamaan dengan verifikator W. Kedua skeptis berjalan bersamaan sesudah kedua verifikator
selesai. Laporan verifikator W menyebut "selesai ±11.2x", tetapi berkas scratch terakhirnya ber-mtime 10.47 dan skeptis
W mulai 10.50; tabel memakai mtime. Perintah berat (build debug, uji DB crate, `cargo test -p karat-difftest`)
dijalankan lewat `scripts/heavy.sh` dengan `CARGO_TARGET_DIR` sendiri di `/mnt/01DBBA1D2B3C1F60`. Proses hidup lama
dijalankan dengan `HEAVY_NOLOCK=1` (K-M5-59).

Aturan yang berlaku (K-M5-83, M5-D5, M5-D6, M5-D21, plan bagian 9):

- Verifikator dan skeptis tidak menyunting repo dan tidak menulis ke oracle hidup. Jalur tulis berisiko diuji di OE atau
  Karat pribadi (bagian 6.6).
- Aturan rute tetap K-M5-83:
  - temuan CONFIRMED atau PLAUSIBLE berseverity blocker atau major wajib diperbaiki sebelum gladi ulang ke-2;
  - minor juga diperbaiki, kecuali perkiraannya lebih dari 2 jam kerja dan bukan keamanan (masuk M6/M7 dengan teks
    jujur);
  - REFUTED dibuang;
  - temuan samping skeptis diperlakukan sama.

  Lajur ditentukan area: akun/Desk/doc/perm/http ke G4-fix-u; website/core/markdown/regex/CLI/jobs/backup ke G4-fix-j;
  harness/CI/skrip/bench/difftest ke G4-fix-h.
- Repo publik (K-M5-2): seperti bagian 1-5, bukti diringkas tanpa sandi uji, nilai kunci reset, hash `__Auth`, alamat
  email, atau nama DB oracle. User fixture disebut dengan namanya. Path scratch disingkat `m5-verify-g5/<lensa>/` untuk
  verifikator dan `m5-verify-g5/<lensa>-skeptis/` untuk skeptis.

Bagian ini ditulis agen `ORCH catat verifikasi` dari data verifikasi yang diserahkan orchestrator. Pencatat tidak
mengulang bukti. Rute di bagian 6.5 mengikuti aturan tetap K-M5-83 dan dicatat sebagai K-M5-84..K-M5-89 di
[decisions.md](decisions.md).

### 6.1 Ringkasan

- **Daftar periksa**: 32 butir (P 8, W 24). 25 checked tanpa temuan, 7 menghasilkan temuan (P3; W1a, W1b, W1g, W3b,
  W5a, W6f). Tidak ada butir unchecked.
- **Repro asli yang tertutup**:
  - lensa P: G4B-1 (lima user di enam konfigurasi, ditambah mode baca-saja), G4B-2 (a) dan (b), G4B-3 (1.027 varian
    identifier), G4B-4/DEV-58 (semua pintu), K-M5-63 b, `sign_up`, dan View Log baca-saja;
  - lensa W:
    - redirect: `(?i)` dengan lipatan Unicode, D-4 saat simpan Website Settings di semua pintu, WARN baris lama, cache
      per pola, batas ukuran, dan ReDoS berbatas;
    - markdown XSS: 86 masukan, 0 beda;
    - `cint` jalur simpan: 288 masukan, 0 beda;
    - G4C-1 (repro hidup) dan getpass non-tty;
    - harness G4-fix-h: dbdiff posisi/definisi, penjaga tengah malam, tick scheduler, pemanasan P1, stdin acceptance 5,
      dan G4A-5.

  Regresi OE vs Karat `--milestone M5` (73 dan 94 skenario) dan uji DB `karat-desk`, `karat-auth`, `karat-doc`, serta
  `karat-difftest` hijau (rincian di bagian 6.2).
- **Temuan**: 8 dari verifikator (P 2, W 6) dan 1 temuan samping skeptis (VP-SK-1). Skeptis memberi CONFIRMED untuk
  kedelapan temuan verifikator. Tidak ada PLAUSIBLE atau REFUTED.
- **Severity akhir**: 0 blocker, 3 major, dan 6 minor. Ketiga major (VP-1, VP-2, VP-SK-1) semuanya keamanan [K] dan
  semuanya lajur u. Ketiganya satu cacat bersama: tulisan sampingan simpan User jatuh sesudah titik commit tengah,
  melanggar aturan ADR 0003 (K-M5-52, diperluas K-M5-70).
  - **VP-1**: di endpoint `update_password`, pagar S-DOC-08 atas DocShare (`share_with_self`) dan Notification Settings
    (`toggle_notifications`) saat simpan User di `reset_user_data` jatuh sesudah commit `clear_sessions`. Akibatnya
    sandi berganti dan sesi lain terhapus padahal responsnya 501, baik di jalur `old_password` maupun `key`. Koreksi
    skeptis: di jalur `key`, kunci reset tetap berlaku dan bisa dipakai ulang.
  - **VP-2**: di simpan User umum (`enabled=0` → `logout_user`; `new_password` bersama field ber-track →
    `_update_password`), pagar Version, DocShare, dan Notification Settings jatuh sesudah commit. Sesi terhapus, sandi
    berganti, dan baris User ter-commit di balik 501.
  - **VP-SK-1** (temuan samping skeptis P): simpan User yang mengganti `user_type` (role berubah). `on_update`
    `clear_sessions(force)` meng-commit baris User dan Has Role baru, lalu D-4 Version menjawab 501. Ini membantah
    kontrol verifikator di VP-2.
- **Minor**: VW-1..VW-6. Skeptis menurunkan VW-1 dari major ke minor (preseden G4C-2). VW-1 tetap regresi gelombang 5
  (`c1f1dec`): pola yang dulu D-4 kini memberi Location salah tanpa galat.
  - **Pre-existing**: VW-2 (sejak S23) dan VW-5 (sejak S22).
  - **Laten**: VW-6 (data bench nyata memakai 200 siklus).
  - **Untuk 310-4.300 digit, `38ee11a` mengubah hasilnya**: VW-4 (0 menjadi i64 jenuh; keduanya salah).
- **Rute** (bagian 6.5): kesembilan temuan masuk lajur gelombang 5b sebelum gladi ulang ke-2; tidak ada yang ke M6/M7.
  - G4-fix-u: VP-1, VP-2, VP-SK-1 (K-M5-84);
  - G4-fix-j: VW-1, VW-2, VW-3 (K-M5-85), VW-4 (K-M5-86), dan VW-5 (K-M5-87);
  - G4-fix-h: VW-6 (K-M5-88);
  - status, catatan lingkungan, pembersihan, dan catatan S26b: K-M5-89.
- **Lingkungan**: hanya verifikator P yang membaca oracle hidup (GET token dan SELECT); counter tidak bergeser. Sisa
  pembersihan yang `rm -rf`-nya ditolak pemeriksa izin menunggu user. Verifikator P sekali menjalankan `FLUSHALL`
  pada Redis privat OE `r61` miliknya (bagian 6.6).

### 6.2 Daftar periksa per lensa

Status dan catatan berasal dari verifikator dan diringkas pencatat. Status "temuan" berarti butir diperiksa dan
menghasilkan temuan. Butir lensa W dinomori pencatat per area (W1-W6, huruf untuk butir dalam satu area).

#### Lensa P: akun, Desk, keamanan

| Butir | Isi | Status | Catatan verifikator | Temuan |
| --- | --- | --- | --- | --- |
| P1 | G4B-3 `get_next` (K-M5-69, `c1b28b1`): ejaan identifier `masked_note`/`hidden_amount` | checked | Repro asli tertutup di biner HEAD: `MASKED_NOTE`, `maſked_note`, `HIDDEN_AMOUNT`, `hıdden_amount`, dan semua varian huruf besar per posisi memberi ktt-005 (fail-safe). Verifikator menguji 1.027 varian identifier: substitusi satu karakter dari kelas ekuivalen `utf8mb3_general1400_as_ci`, `general_ci`, dan `uca1400_ai_ci`, ditambah upper, title, spasi tepi, tab, NBSP, dan U+3000. MariaDB 11.8.9 menghasilkan resolusi yang sama untuk semuanya, baik di tabel dasar `tabKT Types` (50 kolom) maupun tabel turunan `hidden_identifier_match`. Backtick, awalan tabel, sufiks ` desc`, `lower()`, `+0`, string kosong, 70 karakter, `\x01`, kutip, dan `ⅿ`: 500 OperationalError yang sama di oracle hidup dan Karat. Field anak (KT Validate Row) 403 di kedua sisi; `row_masked` di induk 500 di kedua sisi. KT Validate dan KT Simple (permlevel 1/2, mask) konsisten. `filters` `get_next` dan `frappe.client.get_value` dengan ejaan lain ditolak upstream sendiri (403/DataError). Field tanpa mask paritas dengan oracle hidup (title/TITLE, LEVEL1_NOTE, `secret_note` dan variannya, NAME, Creation, urutan asli `user_sysmgr`). Uji DB `g3fixu_get_next_db` 2/2 | – |
| P2 | G4B-1 `reset_password` tanpa enumerasi (K-M5-69, `ce6bc47`) | checked | Karat :19661, `password_reset_limit` dinaikkan di DB pribadi. Lima user (`user_limited`, user tidak ada, `user_disabled`, Administrator, Guest) diuji di enam konfigurasi: Notification atas User, Notification standar "Error Log" yang di-enable, User Type non-standar, Email Account keluar (enable + default outgoing), Webhook atas User, dan Server Script atas User. Semuanya 501 dengan badan identik (md5 sesudah `__frappe_exc_id` dinormalisasi). `reset_password_key`, `last_reset_password_key_generated_on`, `modified`, dan jumlah Error Log tidak berubah, jadi tidak ada tulisan DB sebelum D-4. Tanpa konfigurasi dan di mode baca-saja (`maintenance_mode`), kelimanya 200 dengan badan generik yang sama dengan OE. Beda waktu kasar Karat (user aktif dan Guest ±26 ms, lainnya ±5-8 ms) berpola sama dengan upstream di OE `r61` (34-48 ms, 25-35 ms, 6 ms), jadi bukan temuan | – |
| P3 | G4B-2 (a) `update_password` dan (b) login/`login_as` (K-M5-69, K-M5-75), varian `logout_all_sessions`, `key` vs `old_password`, sapuan K-M5-70 | temuan | Repro asli tertutup. Notification atas User dengan sesi yang sudah ada (`logout_all_sessions` 0 dan 1): 501 tanpa perubahan `__Auth`, tabSessions, Activity Log, atau Version. Notification atas Activity Log dan Version juga 501 sebelum commit. Login dengan User Type non-standar: 501 tanpa sesi yatim, `last_login` tetap (K-M5-75). Tetapi sapuan K-M5-70 belum lengkap: pagar S-DOC-08 berbasis konfigurasi atas DocShare, Notification Settings, dan Version jatuh sesudah commit tengah di endpoint `update_password` dan di simpan User | VP-1, VP-2 (VP-SK-1) |
| P4 | G4B-4 `add_comment` DEV-58 (K-M5-71, `f712fef`): semua pintu, Administrator, `comment_by`, teks DEV | checked | Pintu yang diuji dengan token `user_limited`: v1 `run_doc_method` dt/dn, `docs`, `args` posisional dan mentah, `args` list (417 FrappeTypeError); v2 `run_doc_method` document+kwargs; REST v1 POST `/api/resource/KT Timeline/kt5-timeline-1` dengan `run_method` di badan JSON maupun query + form; REST v2 `/api/v2/document/.../method/add_comment`. Semuanya menolak Assigned, `comment` huruf kecil, dan tipe lain dengan 403 "Not permitted to add a comment of type X" tanpa baris. `comment_email`/`comment_by` palsu tersimpan sebagai user sesi; `comment_type` yang dihilangkan menjadi Comment; desk `add_comment` ikut dipaksa; `user_sysmgr` ditolak; Administrator memakai nilai klien. `get_fullname` Karat sama dengan `frappe.utils.get_fullname`. Guest `run_doc_method` KT Public 403 di Karat dan OE. Teks DEV-58 akurat. Method lain lewat `run_doc_method` (submit/cancel/discard) dengan izin read saja 403 tanpa perubahan `docstatus`. Uji DB `g4fixu_add_comment_db` 2/2 | – |
| P5 | `sign_up` `disable_signup` (K-M5-72, `c559942`) | checked | Karat dan OE `r61` identik untuk POST dan GET Guest: email baru 417 ValidationError, email `user_limited` 417, argumen kurang 500 TypeError. `_server_messages` sama ("Sign Up is disabled", judul "Not Allowed", indikator merah), dan tidak ada User `vp-*` di kedua sisi. Upstream tidak punya rate limit sebelum cek disable, Karat juga tidak. Cabang aktif D-4 S-HTTP-02 (`g4fixu_sign_up_disable_signup`); `auth/sign_up_disabled` lulus OE vs Karat | – |
| P6 | K-M5-63 b: `getdoc` Error Log `seen=1` tidak di-commit sebelum D-4 | checked | Error Log `vp-el-1` (`seen=0`) dengan Comment bertabel markdown: `getdoc` Administrator 501 (tabel markdown2 di luar subset Karat), dan `seen` tetap 0. Sesudah Comment dihapus: 200 dan `seen=1` ter-commit. D-4 lain sesudah onload (`add_viewed`, `add_seen`, link title) tidak berlaku untuk Error Log di fixture. Uji DB `g4fixu_getdoc_error_log_d4_sebelum_commit_seen` lulus | – |
| P7 | View Log `deferred_insert` mode baca-saja (`2cd08e1`) | checked | Event `vp-ev-1`, `getdoc` dengan token `user_sysmgr`. Mode normal: View Log +1 sesudah respons dan `_seen` ditulis. `maintenance_mode=1`: 200, tanpa View Log baru, Event tidak berubah, dan antrean `<db>\|insert_queue_for_View Log` +1 dengan record tanpa kunci `doctype`. Isinya cocok dengan `model/document.py:deferred_insert` 2310-2325. Bukti antrean dari OE tidak didapat, karena gunicorn OE meng-cache site config sehingga `maintenance_mode` tidak terbaca. Paritas antrean karena itu hanya dinilai dari kode. Uji DB `g4fixu_view_log_db` lulus | – |
| P8 | Regresi OE vs Karat dan uji DB crate | checked | OE `r61` vs Karat :19661, biner HEAD, `--milestone M5`. Run 1 (`read/timeline`, `write/user`, `auth/` termasuk `write/auth`, `write/timeline`): 73 skenario, 69 lulus, 0 gagal, 4 gagal di luar milestone gerbang (M6: `change_password_outgoing`, `reset_password_outgoing`, `reset_password_guard_s_doc_08`, `update_password_guard_s_doc_08`), 161,5 dtk. Run 2 (`read/getdoc`, `desk/`, `read/user`, `write/role`, `read/timeline`): 94 skenario, 91 lulus, 3 gagal (`desk/boot_fixture_v4_misc`, `boot_user_limited`, `boot_user_perm`). Ketiganya hanya karena `boot.socketio_port` (OE 19961 vs Karat 9000), beda lingkungan yang sudah tercatat di handoff-g4fixu, bukan regresi kode. Uji DB lewat `heavy.sh`: karat-desk `g3fixu_*`/`g4fixu_*` 15/15; karat-auth 66 + 19; karat-doc 342 lib + semua integrasi, 0 gagal | – |

#### Lensa W: website, core, CLI, harness

| Butir | Isi | Status | Catatan verifikator | Temuan |
| --- | --- | --- | --- | --- |
| W1a | `(?i)` setara `re` Python (fuzz di container sekali pakai dengan batas waktu di dalam container, termasuk lipatan Unicode) | temuan | `docker run --rm --network none karat-oracle:v16.63.1 timeout -s KILL ...` dibandingkan dengan harness rilis `vwh` di atas karat-core HEAD. Famili A (CI/Unicode) 23.840 baris, 1 beda; B (pengulangan/grup) 19.976 baris, 0 beda ditambah 1.696 D-4; C (grup, kondisional, lookbehind di bawah `(?i)`) 8.006 baris, 0 beda; D (flag lokal) 14.320 baris, 28 beda; AB2 seed 29 69.990 baris, 15 beda. Semua beda masuk ke dua kelas (VW-1 dan VW-2); lipatan `(?i)` tanpa flag lokal setara | VW-1, VW-2 |
| W1b | Grup tangkap di dalam pengulangan: penomoran grup dan `\1` di target `route_redirects` | temuan | Kasus biasa setara: `(x\|)+`, `(a\|b)*`, `(a*)*foo`, varian cabang tak-kosong `(?:a(?=(b))\|.)+$`, dan RepeatEpsilon tanpa lookahead. Satu regresi: tangkapan di dalam lookahead pada cabang yang bisa kosong. Di `b35a611` pola ini masih D-4 | VW-1 |
| W1c | Batas ukuran: memori dan waktu kompilasi | checked | Potongan counted yang didelegasikan hanya menambah ±1-3,5 MB RSS. Pengulangan counted bersarang dikompilasi paling lama 0,05 dtk dengan ±5 MB | – |
| W1d | ReDoS: path Guest pada pola sah `(a*)*foo` tidak menahan worker tanpa batas (dibandingkan upstream) | checked | Karat berbatas: path dengan 19 `a` atau lebih dijawab 501 "batas eksekusi fancy-regex" dalam ±0,24 dtk (debug) atau 32 ms (rilis), dan worker tetap bebas. Upstream Python 3.14.8 eksponensial (n=20 0,098 dtk, n=24 1,75 dtk, n=26 6,45 dtk), sehingga worker gunicorn bisa tertahan. Teks WARN dan dokumen untuk kasus ini keliru | (VW-3) |
| W1e | Cache per pola lintas proses (serve dan worker) | checked | Cache `compiled()` berkunci teks pola, termasuk kegagalan, dan tidak bisa basi. Hash Redis `website_redirects` dihapus saat simpan. Serve dan worker konsisten | – |
| W1f | D-4 saat simpan terjadi sebelum tulisan apa pun | checked | PUT Website Settings dengan `(?i)(a)\1` dan `(x\|){0,3}`: 501; tabVersion, tabWebsite Route Redirect, `modified`, Error Log, dan Activity Log tidak berubah. Pintu lain: `client.insert` child, `insert_many` child, dan v2 PATCH 501 S-WWW-13; POST REST/v2 Website Route Redirect 501 "controller Python"; `client.save` dan `savedocs` 417 TimestampMismatch; `set_value` tabel 500 TypeError. Tidak ada pintu yang menulis pola D-4 | – |
| W1g | WARN baris lama (hasil migrasi) | temuan | Baris lama `(?i)(a)\1` yang ditulis lewat SQL menghasilkan WARN sekali, lengkap dengan idx, source, dan langkah pemulihan. `/login`, `/`, `/files/x.txt`, dan `/update-password` 501; `/desk`, `/app/x`, `/api/method/ping`, dan `/assets` jalan. Teksnya akurat untuk baris lama, tetapi tidak untuk D-4 batas backtrack saat request | VW-3 |
| W2a | Tautan/gambar markdown dan XSS: `javascript:`, `data:`, `vbscript:`, entitas HTML ter-encode, kutip di title, injeksi atribut | checked | 86 masukan adversarial dibandingkan antara `frappe.utils.markdown` (md_to_html lalu `sanitize_html`, di container oracle) dan karat-core `markdown()`: 0 beda, 3 D-4 karakter kontrol | – |
| W2b | Kesetaraan dengan cara Frappe memanggil markdown2 lalu sanitasi | checked | Extras markdown2 dan `sanitize_html` upstream (tanpa linkify) sudah diikuti | – |
| W2c | Korpus golden mencakup kasus adversarial | checked | Korpus memuat 25 kasus `javascript:`, tetapi tanpa `vbscript:` maupun `data:`. Korpus adversarial verifikasi menutup celah itu (0 beda). Catatan cakupan, bukan temuan | – |
| W3a | `cint`: batas 309/310/4.300/4.301 digit, tanda, spasi, garis bawah, Check/Int, paritas Python | checked | 288 masukan (18-20, 308-311, dan 4.299-4.302 digit; tanda, spasi, NBSP, garis bawah, digit Unicode, float) dibandingkan dengan `frappe.utils.cint`: 0 beda untuk `cint_str` (jenuh) maupun `cint_str_big`. PUT KT Single `max_items` 25/400 digit (string) atau int 26 digit: 501 "nilai Int di luar i64". Check `'  0012  '` setara | – |
| W3b | D-4 `get_single_value` dan jalur baca Single | temuan | Jalur baca Single masih jenuh diam-diam ke i64::MAX | VW-4 |
| W4 | Backup `started_ids`: dua request serentak, registry started basi sesudah worker mati, `schedule_files_backup` | checked | Repro G4C-1 hidup di HEAD (worker long, `LOCK TABLES tabVersion WRITE`). call1 Queued; call2 "already queued" (started:long memuat job); sesudah `karat clear-cache`, call3 tetap "already queued"; sesudah job gagal (started=0), call4 Queued dan backup kedua selesai. TOCTOU dua request serentak sama dengan upstream. Entri started basi ditangani reaper lease (DEV-47); upstream memakai registry worker hidup | – |
| W5a | `set-config -p` fail-closed (DEV-57) | temuan | Int di luar rentang, non-finite, dan hex di atas u64 ditolak dengan exit 1, dan berkas tidak berubah. Batas u64::MAX dan i64::MIN lolos. Dict berkunci non-str berbeda dari upstream dan tidak tercantum di DEV-57 | VW-5 |
| W5b | getpass: non-tty di CI, tanpa `/dev/tty`, sandi per site, exit code | checked | Diuji di bawah `setsid` tanpa `/dev/tty`. Peringatan dan prompt muncul per site; baris kosong ditanya ulang; `--site all` bertanya per site; EOF memberi "Error: <stdin>: EOFError" exit 1; `/dev/null` exit 1. Masukan tanpa newline penutup berfungsi, dan CRLF menyimpan `\r` seperti Python | – |
| W6a | Isolasi opt-in G4-A: loader menolak salah pakai; dbdiff skema membandingkan definisi dan posisi | checked | `validate_full_dbdiff` menolak kombinasi yang salah. Di DB sekali pakai `karat_m5r62_{p,a,b,c}`, SchemaDelta ColumnOnly memuat "posisi N sesudah `x`: definisi", dan beda a vs c terbedakan | – |
| W6b | Pembersih cache oracle fail-closed (`e95bb45`) | checked | Kegagalan memberi exit 2, dan di luar jendela langkah ini dilewati. Catatan tanpa bukti: heuristik "tanpa-cache" (socket Redis tidak ada berarti segar) secara teori rapuh bila Redis oracle restart; belum didemonstrasikan | – |
| W6c | Penjaga tengah malam: zona waktu, proyeksi, exit 75 tidak dihitung lulus | checked | Zona WIB tetap, tidak bergantung `TZ` (diuji dengan UTC, Asia/Jakarta, America/New_York): 23:00 ok, 23:25 "harus diulang" rc 3, 00:05 ok. `check-m5-docs` mewajibkan "total ok" dan `penjaga:tengah-malam` ok | – |
| W6d | Penjaga tick scheduler (`7b7fdac`) tidak menutupi kegagalan, dan tundaannya berbatas | checked | Penjaga hanya menunda (paling lama ±38 dtk) dan tidak mengubah hasil | – |
| W6e | Pemanasan P1 dinilai (`2ca7297`) | checked | Setiap putaran Karat wajib N/N sebelum diukur | – |
| W6f | Putusan memori M5d (`13173ea`) | temuan | Putusan hanya memeriksa `m5d_non2xx` dan mengabaikan jumlah siklus | VW-6 |
| W6g | Stdin acceptance 5 (`416f838`) | checked | Restore negatif dibungkus `</dev/null`, dan restore positif lain tidak meminta prompt | – |
| W6h | G4A-5 di `ci.sh` | checked | Sesuai | – |
| W6i | `cargo test -p karat-difftest`, self-test `ci-stats`, dan `ci-parallel-test` lewat `heavy.sh` dengan `CARGO_TARGET_DIR` sendiri | checked | `cargo test -p karat-difftest` rc 0: lib 296, bin 7, `dbdiff_db` 7, `fsrestore_local` 2, `fsrestore_lock` 5, `live_fence` 1, `runner_o4` 6, `sio_client` 11, `sio_live` 1. `ci-stats --self-test` 0 gagal; self-test `bench_summary` ok; `ci-parallel-test` 226 lulus, 0 gagal | – |

### 6.3 Temuan verifikator

Ditulis dari laporan verifikator. Severity di sini usulan verifikator; putusan skeptis dan severity akhir ada di bagian
6.4. Repro lengkap ada di scratch verifikator.

#### Lensa P

**VP-1** (butir P3; usulan **major**, keamanan, area u, cakupan kecil). Di endpoint `update_password`, pagar S-DOC-08
berbasis konfigurasi atas DocShare dan Notification Settings saat simpan User jatuh sesudah commit `clear_sessions`.
Sandi berganti dan sesi terhapus, padahal responsnya 501.

- Path: `crates/karat-desk/src/user_admin/account.rs`, `crates/karat-doc/src/user/update.rs`,
  `crates/karat-doc/src/user/validate.rs`, `docs/adr/0003-stub-m1-melewati-m4.md`, dan `docs/m5/handoff-g4fixu.md`.
- Pengaturan bukti: Karat :19661 (`karat_m5r61`). Notification (enabled, `document_type` DocShare, event Save, channel
  System Notification) disisipkan lewat SQL, lalu Karat dinyalakan ulang supaya cache guard terbuang. `user_limited`
  punya dua sesi.
- Bukti:
  1. POST `update_password` dari sesi 1 (`old_password` benar, `logout_all_sessions=0`, `logout_on_password_reset=1`
     bawaan fixture) → 501 "Karat M1: simpan DocShare dengan Notification aktif". Sesudahnya `__Auth` berubah,
     tabSessions 2 → 1, Activity Log 14 → 15, dan cookie sesi 2 menjadi 401 SessionExpired. Login dengan sandi lama
     401, dengan sandi baru 200. Dengan `logout_all_sessions=1` hasilnya sama.
  2. Webhook atas DocShare (`on_update`) → 501 "simpan DocShare dengan Webhook aktif"; `__Auth` berubah, sesi 2 → 1.
  3. Jalur `key` (Guest; `reset_password_key` `user_perm2` = sha256 kunci uji, waktu pembuatan sekarang) → 501.
     `__Auth` berubah, sesi `user_perm2` 2 → 0, dan `reset_password_key` tetap ada, jadi tautan reset masih berlaku.
     Login dengan sandi baru 200.
  4. Notification atas Notification Settings untuk `user_nonotif` (`toggle_notifications` di `User.validate` menyimpan
     Notification Settings 0 → 1) → 501 "simpan Notification Settings dengan Notification aktif". `__Auth` berubah,
     sesi 2 → 1.

  Kontrol: Notification atas User (repro asli G4B-2 a) → 501 tanpa perubahan apa pun, jadi perbaikan `3416072` benar
  untuk sumber yang diperiksanya.
- Penyebab: `account.rs:update_password_d4_precheck` hanya memeriksa User Type, guard simpan User, insert Version,
  insert Activity Log, dan `login_as`. Sesudah `karat_auth::password::update_password` (commit `clear_sessions`),
  `reset_user_data` → `lifecycle::save(User)` menyimpan dokumen lain:
  - DocShare lewat `update.rs:on_update` → `share_with_self` → `share::add_docshare`;
  - Notification Settings lewat `check_enable_disable` → `toggle_notifications`.

  Pagar keduanya jatuh sesudah commit.
- Upstream: `frappe/core/doctype/user/user.py:update_password` 1130-1182 menjalankan `_update_password`
  (`frappe/utils/password.py:update_password` → `frappe/sessions.py:clear_sessions`/`delete_session`, commit
  `chain=True`), lalu `reset_user_data` → `user_doc.save()`. Di dalam simpan itu, `User.validate` →
  `check_enable_disable` → `toggle_notifications` → Notification Settings.save, dan `User.on_update` → `share_with_self`
  (`user.py:484-490`) → `frappe/share.py:add_docshare` → DocShare.save. OE `r61` (Notification atas DocShare dibuat
  lewat `frappe.client.insert` Administrator): `update_password` → 200 `{"message":"/desk"}`, `__Auth` berganti, dua
  sesi (sesi lain dihapus, `login_as` menambah satu). Karat boleh D-4 (S-DOC-08), tetapi menurut ADR 0003 (K-M5-52,
  diperluas K-M5-70) harus sebelum commit pertama.
- Saran verifikator:
  - perluas `update_password_d4_precheck` dengan `karat_doc::guard::precheck_save` untuk DocShare (Save, user bukan
    `STANDARD_USERS`; ditambah Comment InternalInsert "Shared" bila self-share belum ada) dan Notification Settings
    (Save bila dokumen ada dan `enabled` ≠ `User.enabled`), sebaiknya sebagai satu prapemeriksaan "tulisan sampingan
    simpan User" yang dipakai bersama VP-2;
  - tambah uji DB pola `g4fixu_update_password_pagar_s_doc_08_sebelum_commit` untuk kedua sumber dan kedua jalur;
  - tambah baris sapuan di handoff-g4fixu;
  - perbaiki daftar "yaitu" di ADR 0003 bagian "Perluasan K-M5-70".

**VP-2** (butir P3; usulan **major**, keamanan, area u, cakupan sedang). Simpan User yang memuat commit tengah
(`enabled=0` → `logout_user`; `new_password` + `logout_all_sessions` → `clear_sessions`): pagar Version, DocShare, dan
Notification Settings jatuh sesudah commit. Sapuan K-M5-70 tidak mencakup jalur ini.

- Path: `crates/karat-doc/src/user/validate.rs`, `crates/karat-doc/src/user/update.rs`,
  `crates/karat-doc/src/lifecycle.rs`, `docs/m5/handoff-g4fixu.md`, dan `docs/adr/0003-stub-m1-melewati-m4.md`.
- Pengaturan bukti: Karat :19661, cookie Administrator, `user_limited` punya dua sesi, konfigurasi disisipkan lewat SQL
  lalu Karat dinyalakan ulang.
- Bukti:
  1. Notification atas Version (Save), POST `frappe.client.set_value` User `user_limited` `enabled=0` → 501 "Karat M1:
     simpan Version dengan Notification aktif". Sesi 2 → 0, Activity Log 20 → 22 (`logout_feed` ter-commit), `enabled`
     tetap 1 (simpan User di-rollback), dan cookie `user_limited` menjadi 401 SessionExpired.
  2. Hal yang sama dengan Notification atas DocShare → 501 "simpan DocShare dengan Notification aktif", sesi 2 → 0,
     Activity Log 24 → 26.
  3. Notification atas Notification Settings → 501 "simpan Notification Settings dengan Notification aktif", sesi 2 → 0,
     Activity Log 2 → 4.
  4. Notification atas Version dan `set_value` `{new_password, logout_all_sessions: 1}` → 501 "simpan Version dengan
     Notification aktif". `__Auth` berubah (sandi berganti), sesi 4 → 0, Activity Log 30 → 34, dan `tabUser.modified`
     berubah: UPDATE baris User ikut ter-commit oleh `clear_sessions` walaupun responsnya 501.

  Kontrol verifikator: perubahan `user_type` tidak meng-commit (sesi tetap; dibantah skeptis, VP-SK-1). Di jalur
  `new_password`, DocShare jatuh SEBELUM commit karena `share_with_self` mendahului `set_new_password`.
- Celah sapuan: tabel sapuan handoff-g4fixu (K-M5-70) hanya memuat `reset_password`, endpoint `update_password`,
  login/impersonate/logout, dan `getdoc` Error Log. Pemeriksaan G3-fix-u di jalur ini (`security_alert_d4`,
  `welcome_mail_d4`) hanya untuk email, bukan pagar S-DOC-08 berbasis konfigurasi.
- Upstream: `frappe/core/doctype/user/user.py:User.validate` → `check_enable_disable` (395-405) →
  `login_manager.logout(user)` → `frappe/sessions.py:delete_session` (commit `chain=True`), lalu `toggle_notifications`
  → Notification Settings.save. `User.on_update` → `share_with_self` (DocShare.save) dan `set_new_password` (407-412:
  `_update_password(logout_all_sessions)` → `clear_sessions` commit). `Document.save` → `run_post_save_methods` →
  `save_version` (insert Version, User `track_changes=1`). Upstream menjalankan Notification dan menjawab 200. ADR 0003
  menyebut kedua jalur J1 ini secara eksplisit, jadi D-4 Karat harus jatuh sebelum commit pertama.
- Saran verifikator: di jalur simpan User karat-doc, sebelum `logout_user` (`check_enable_disable` di `validate.rs`) dan
  sebelum `karat_auth::password::update_password` (`set_new_password` di `update.rs`), panggil
  `guard::precheck_save` untuk Version (InternalInsert bila User `track_changes`), DocShare (Save, user bukan standar),
  dan Notification Settings (Save bila toggle akan menyimpan). Prapemeriksaan ini bisa dibagi dengan VP-1. Tambah uji DB
  pola `g3fixu_*` (bandingkan `__Auth`, tabSessions, Activity Log, `tabUser.modified` sebelum dan sesudah 501) dan baris
  sapuan di handoff-g4fixu.

#### Lensa W

**VW-1** (butir W1a, W1b; usulan **major**, area j, cakupan kecil). Tangkapan di dalam lookahead pada cabang
pengulangan yang bisa kosong kini memberi hasil berbeda tanpa galat (regresi dari D-4).

- Path: `crates/karat-core/src/pyre.rs`, `crates/karat-core/src/pyre_regex.rs`, `crates/karat-desk/src/www/redirect.rs`.
- Bukti:
  - Python 3.14.8 di image oracle: `re.sub(r'(?:(?=(.))|.)+$', r'/x/\1', 'xa')` → `/x/x`, dan untuk `abc` → `/x/a`;
    grup 1 bernilai (0,1). Harness karat-core HEAD memberi grup None.
  - Lewat HTTP Karat HEAD: rule source `(?:(?=(.))|.)+` target `/x/\1` diterima saat simpan (200), lalu GET `/xa` dan
    `/abc` 301 dengan Location `/x/`.
  - Varian yang juga beda: `(?:(?=(.)){2}|.)+$`, `((?=(.)){2}|.)+$`, dan pola famili B dengan `(?=(b*.{2,})){2}`
    (span [2,5] vs [3,5]).
- Asal regresi: di `b35a611`, `pyre.rs:1386-1415` mengembalikan Unsupported "regex dengan grup di dalam pengulangan yang
  bisa kosong" untuk pola ini. Dukungan RepeatEpsilon baru (`pyre.rs:1729-1737`) mengubahnya menjadi beda tanpa galat.
  Klaim S-WWW-13 di `docs/stubs.md` (41.639 baris, 0 beda) tidak mencakup kelas ini.
- Upstream: 301 Location `/x/x` untuk `/xa` (`re.match` lalu `re.sub` di `path_resolver.resolve_redirect`). Sesuai
  kontrak fail-closed, alternatifnya D-4 501.
- Saran: kembalikan Unsupported bila grup tangkap berada di dalam lookaround pada badan pengulangan yang bisa kosong
  atau cabang alternatif yang bisa kosong, atau emulasikan retensi mark sre. Tambah famili korpus
  "lookahead-capture-in-repeat" ke golden.

**VW-2** (butir W1a; usulan **minor**, area j, cakupan kecil). Flag lokal `(?a:...)` dengan escape kategori di awal
pola: quirk prefix charset CPython tidak ditiru.

- Path: `crates/karat-core/src/pyre.rs`, `crates/karat-core/src/pyre_regex.rs`.
- Bukti: di Python, `re.match(r'(?a:\W)x$', 'éx')` bernilai True, tetapi `re.sub(...)` tidak mengganti (`éx`), karena
  `_compile_info` menghitung prefix charset dengan flag global UNICODE, bukan flag lokal ASCII. Karat mengganti. Lewat
  HTTP Karat HEAD: rule `(?a:\W)x` target `/new`, GET `/%C3%A9x` → 301 Location `/new`. Kelas ini menyumbang semua beda
  famili D (28), 1 beda famili A, dan 15 beda AB2 seed 29. Kemungkinan pre-existing sejak S23, dan terjadi juga tanpa
  `(?i)`.
- Upstream: `re.match` lolos dan `re.sub` tidak mengganti, jadi redirect ke path itu sendiri. Alternatifnya D-4 501.
- Saran: D-4 saat simpan untuk pola yang diawali grup flag lokal `(?a:`/`(?u:` berisi escape kategori, atau tiru
  `_compile_info` sebagai prasaring search. Tambah famili flag lokal ke golden.

**VW-3** (butir W1g, W1d; usulan **minor**, area j, cakupan kecil). WARN, komentar `redirect.rs`, dan K-M5-82 (g) E7
keliru untuk D-4 batas backtrack saat request.

- Path: `crates/karat-desk/src/www/redirect.rs`, `docs/m5/decisions.md`, `docs/stubs.md`.
- Bukti: pola `(a*)*foo` diterima saat simpan (200; `check_redirect` hanya mengkompilasi). Path Guest dengan 19 `a` atau
  lebih menjawab 501 "batas eksekusi fancy-regex", hanya untuk path itu; halaman lain tetap 200. Namun:
  - `warn_unevaluable` (`redirect.rs:178-208`) mencatat "semua halaman web selain /desk dan /api menjawab 501 sampai
    baris itu diubah atau dihapus";
  - doc comment `redirect.rs:175` menyatakan baris seperti ini "hanya bisa berasal dari data hasil migrasi";
  - K-M5-82 (g) E7 menyatakan "D-4 hanya bisa dipicu data hasil migrasi".

  Bukti menunjukkan D-4 ini bisa dipicu Guest lewat pilihan path pada pola sah yang disimpan lewat UI. Perilakunya
  sendiri lebih aman dari upstream, yang eksponensial (n=26 butuh 6,45 dtk di Python 3.14.8).
- Upstream: tanpa batas, sehingga worker tertahan secara eksponensial (ReDoS). D-4 Karat sah; yang perlu dibetulkan
  adalah teks.
- Saran: bedakan WARN galat batas backtrack (per path, dipicu request) dari pola yang tidak bisa dikompilasi (semua
  halaman); perbaiki doc comment `redirect.rs:175`, teks K-M5-82 (g) E7, dan baris S-WWW-13.

**VW-4** (butir W3b; usulan **minor**, area j, cakupan kecil). Jalur baca Single Int masih jenuh diam-diam ke
i64::MAX, bertentangan dengan K-M5-63 c dan S-DOC-20.

- Path: `crates/karat-core/src/cast.rs`, `crates/karat-doc/src/load.rs`, `docs/stubs.md`.
- Bukti: KT Single `max_items` di tabSingles diubah lewat SQL menjadi 25 atau 400 digit. `get_single_value`,
  `/api/resource/KT Single/KT Single`, dan `/api/v2/document/KT Single/KT Single` 200 dengan 9223372036854775807; untuk
  4.301 digit 0 (setara upstream). Penyebab: `cast.rs:30` (`"Int" | "Check" => Value::Int(cint_sbool(text))`, jenuh
  lewat `cint_str`) dan `load.rs:313-314` (`fix_numeric_types` memakai `num::cint`, jenuh). Baris S-DOC-20 hanya
  menyebut `validate.rs:cast_fieldtype` dan `www/settings.rs:cint_or` sebagai sisa. Untuk 20-309 digit masalah ini
  sudah ada sebelumnya; untuk 310-4.300 digit, `38ee11a` mengubah hasil dari 0 menjadi i64::MAX, keduanya salah. Jalur
  simpan sudah benar (501 "nilai Int di luar i64").
- Upstream: int besar yang tepat (`database.get_single_value` → `cast` → `cint`; `Document._fix_numeric_types` → `cint`
  → `get_valid_dict`). Menurut kontrak Karat seharusnya D-4 501 S-DOC-20, bukan nilai jenuh.
- Saran: pakai `cint_str_big` di `cast.rs` (Int/Check) dan `load.rs:fix_numeric_types`, lalu petakan nilai di luar i64
  ke D-4 S-DOC-20; minimal cantumkan kedua lokasi di "Sisa yang belum fail-closed" dan koreksi klaim K-M5-63 c.

**VW-5** (butir W5a; usulan **minor**, area j, cakupan kecil). `set-config -p`: dict berkunci non-str beda urutan dan
beda galat dari upstream, dan tidak tercantum di DEV-57.

- Path: `crates/karat-cli/src/admin/literal.rs`, `crates/karat-cli/src/admin/config_cmd.rs`, `docs/deviations.md`.
- Bukti:
  - urutan: `{10:'a',9:'b'}` upstream `{"9":"b","10":"a"}` (urut numerik), Karat `{"10":"a","9":"b"}` (urut string);
    `{2.5:1,10:2}` di upstream meletakkan "2.5" sebelum "10";
  - galat: `{1: 2, 'a': 3}` dan `{True: 1, None: 2}` di upstream melempar TypeError dari `sort_keys` (exit 1, berkas
    tidak berubah), sedangkan Karat menulis dan exit 0;
  - lone surrogate `'\ud800'`: upstream menulisnya, Karat ValueError malformed exit 1.

  DEV-57 hanya mencantumkan set/bytes/complex/> 4.300 digit. Kemungkinan pre-existing sejak S22.
- Upstream: `installer._update_config_file` menulis `json.dumps(config, indent=1, sort_keys=True)` atas dict Python
  asli; kunci campuran yang tak terbandingkan memberi TypeError, exit 1, dan berkas tidak berubah.
- Saran: di `literal.rs` `dict()`, simpan tipe kunci asli lalu urutkan dengan aturan Python dan tolak campuran tak
  terbandingkan dengan exit 1 sebelum menulis; atau tolak dict berkunci non-str sebagai fail-closed dan catat di DEV-57.

**VW-6** (butir W6f; usulan **minor**, area h, cakupan kecil). Putusan memori M5d tidak memeriksa jumlah siklus;
`BENCH_M5D_CYCLES=1` tetap memberi "ya".

- Path: `scripts/bench_summary.py`, `scripts/bench.sh`, `docs/bench.md`.
- Bukti: `bench_summary.py:238-266` (`m5d_cycle_invalid`, `mem_verdict`) hanya menilai `m5d_non2xx`. `bench.sh:134`
  membolehkan `BENCH_M5D_CYCLES` di-override (minimal 1 siklus tetap jalan, :582). `bench.sh:353` menulis
  `m5d_cycles` di baris gabungan `idle_s: 60 settle_s: 5 m5d_cycles: N port_b: ...`, sedangkan parser `env.txt`
  membelah pada `: ` pertama per baris, jadi `m5d_cycles` tidak pernah terbaca. Dengan data gladi yang disalin,
  `env.txt` `m5d_cycles: 1` dan catatan "sesudah 1 siklus ... (5/5 respons 2xx)" tetap memberi putusan M5d "ya", padahal
  `docs/bench.md` mendefinisikan M5d sesudah 50 siklus. Pemicunya butuh override eksplisit (bawaan 50).
- Upstream: bukan perilaku upstream, melainkan kontrak harness K-M5-77 G4E-6.
- Saran: tulis `m5d_cycles` di baris `env.txt` tersendiri (atau parse baris gabungan), dan buat `m5d_cycle_invalid`
  memberi alasan bila `m5d_cycles` tidak ada atau kurang dari 50. Tambah kasus self-test.

### 6.4 Verdict skeptis dan koreksi

Skeptis per lensa mengulang setiap temuan dari nol:

- skeptis P: biner debug yang dibangun sendiri dari `git archive` HEAD `81da3b5`, Karat :19671 (`karat_m5v71`), dan OE
  `v71` sebagai pembanding upstream;
- skeptis W: salinan `target/ciopt/karat` di Karat :19672 (`karat_m5v72`), probe Rust karat-core HEAD dan `b35a611`, dan
  Python 3.14.8 di container sekali pakai (`--rm --network none`, `timeout -s KILL` di dalam container).

Keduanya tidak mengubah repo dan tidak membuat commit. Urutan tabel: major lebih dulu.

| Temuan | Putusan | Koreksi dan bukti skeptis | Severity (usulan → akhir) | Area | Cakupan | Keamanan |
| --- | --- | --- | --- | --- | --- | --- |
| VP-1 | **CONFIRMED** | Mekanisme verifikator benar. Koreksi dan tambahan: (a) pemicunya lebih luas dari Notification/Webhook: sumber `GUARD_SQL` mana pun (`crates/karat-doc/src/guard.rs:25-34`: Notification, Webhook, Server Script DocType Event, Automation Flow, Assignment Rule, Milestone Tracker, Workflow, Flow Trigger) atas DocShare atau Notification Settings; bila baris self-share belum ada, Comment "Shared" dari `docshare.rs:163` (`after_insert`) ikut. (b) Dampak jalur `key` lebih tajam: kunci reset yang tertinggal BISA DIPAKAI ULANG. Begitu user punya sesi lagi, POST `update_password` dengan kunci yang sama mengganti sandi lagi dan menghapus sesinya (tetap 501). Tanpa sesi, pemakaian ulang tidak mengubah apa pun (commit berasal dari `delete_session` per sesi). Upstream memberi 410 "used before or is invalid" pada pemakaian kedua; jendelanya dibatasi `reset_password_link_expiry_duration` (fixture 1.200 dtk). (c) Klaim baris S-DOC-08 `docs/stubs.md` bagian "Sejak G4-fix-u" ("... `update_password` (simpan User, insert Version dan Activity Log, sebelum `clear_sessions`) ... jadi 501-nya tidak meninggalkan sandi berganti, sesi terhapus") tidak akurat untuk pemicu ini; diperbaiki bersama ADR 0003 "Perluasan K-M5-70". Uji `crates/karat-desk/tests/g4fixu_account_db.rs:g4fixu_update_password_pagar_s_doc_08_sebelum_commit` hanya memakai `Config::NotificationUser` dan `NotificationActivityLog`. Bukti: butir (1) DocShare `old_password` → 501, `__Auth` berubah, tabSessions 3 → 1, Activity Log 31 → 33, cookie j2 401, sandi lama 401 dan baru 200; (3) jalur `key` `user_perm2` → 501, `__Auth` berubah, sesi 2 → 0, kunci tetap; pemakaian ulang tanpa sesi 501 tanpa perubahan; sesudah login lagi (sesi 1) pemakaian ulang 501, `__Auth` berubah lagi, sesi 1 → 0, login dengan sandi kedua 200; (4) Notification Settings `user_nonotif` → 501, `__Auth` berubah, sesi 2 → 1, NS tetap 0; (2) Webhook tidak diulang (baris UNION yang sama di `guard.rs:27`). Kode: `account.rs:450-452` (precheck → `karat_auth::password::update_password` → `reset_user_data`), `account.rs:512-537`, `validate.rs:169/539`, `update.rs:82/151-168`. OE `v71`: `update_password` `old_password` 200 `{"message":"/desk"}`, sesi 2; jalur `key` 200, kunci dikosongkan, sesi 2 → 1 (`login_as`). Kelas sama dengan G4B-2 (major [K]); tidak ada DEV atau keputusan yang menerimanya | major → **major** | u | kecil | ya |
| VP-2 | **CONFIRMED** | Butir (1)-(3) terulang persis. Butir (4) dikoreksi: di fixture `User.logout_all_sessions` sudah 1 untuk semua user, jadi `set_value` `{new_password, logout_all_sessions: 1}` saja tidak menghasilkan diff Version di kedua sisi (Karat 200 dengan sandi berganti; OE 200 tanpa Version baru) dan tidak ada D-4. D-4 sesudah commit baru muncul bila simpan yang sama juga mengubah field ber-track (mis. `bio`, atau `logout_all_sessions` yang tersimpan 0); dengan `bio`, seluruh UPDATE baris User ikut ter-commit (`bio`, `modified`). Kontrol verifikator "perubahan `user_type` tidak meng-commit" KELIRU (temuan samping VP-SK-1). Jalur simpan User punya tiga titik commit: `check_enable_disable` → `logout_user` (`validate.rs:537`); `set_new_password` → `_update_password` (`update.rs:314-316`); `user_type` berubah → `clear_sessions` (`update.rs:107`). Prapemeriksaan Version (bila `track_changes`), DocShare (user bukan standar; Comment "Shared" bila self-share belum ada), dan Notification Settings (bila toggle akan menyimpan) harus berjalan sebelum titik pertama; satu prapemeriksaan di awal `User.validate`, sebelum `check_enable_disable` dan dipakai bersama VP-1, menutup ketiganya. Bukti (Karat :19671): kontrol tanpa konfigurasi `enabled=0` 200, sesi 2 → 0, `enabled` 0, NS 0, Version +1 (sama dengan OE); (1) Version → 501, sesi 2 → 0, Activity Log 6 → 8, `enabled` dan NS tetap 1, cookie user 401; (2) DocShare → 501, sesi 2 → 0, Activity Log 10 → 12; (3) Notification Settings → 501, sesi 2 → 0, Activity Log 14 → 16; (4a) Version + `{new_password, logout_all_sessions: 1}` → 200 tanpa Version, sandi berganti (sama dengan OE); (4b) ditambah `bio` → 501, `__Auth` berubah, sesi 3 → 0, Activity Log 24 → 27, `bio` dan `modified` ter-commit, sandi lama 401 dan baru 200. OE `v71` dengan Notification yang sama: `enabled=0` 200 (sesi 0, `enabled` 0, NS 0, Version +1); varian `bio` 200, Version +1. ADR 0003:192-195 menyebut ketiga jalur J1 ini; tabel sapuan `handoff-g4fixu.md:41-61` tidak memuat jalur simpan User umum, dan `handoff-g3fixu.md:46` hanya D-4 email | major → **major** | u | sedang | ya |
| VP-SK-1 | **temuan samping skeptis P** (dianggap CONFIRMED, bukti skeptis sendiri) | Simpan User yang mengganti `user_type` (mis. role berubah) dengan pagar S-DOC-08 atas Version: `on_update` `clear_sessions` meng-commit baris User dan Has Role (role baru), lalu D-4 Version 501. Bukti (Karat :19671, Notification atas Version disisipkan lewat SQL, Karat dinyalakan ulang; `user_website` tanpa role punya dua sesi): POST `frappe.client.set_value` User `user_website` `fieldname={"roles":[{"role":"Knowledge Base Editor"}]}` → 501 "Karat M1: simpan Version dengan Notification aktif". Dibaca dari koneksi lain (sudah ter-commit): tabSessions 2 → 0, Activity Log 2 → 4, `tabUser.user_type` Website User → System User, `tabHas Role` user itu 0 → 1, `tabUser.modified` berubah, Version tidak dibuat, cookie user 401. OE `v71` langkah sama: 200, Version +1, sesi 0, `user_type` System User. Penyebab: `update.rs:106-108` (`has_value_changed('user_type')` → `karat_auth::session::clear_sessions(force)` → `delete_session_hash` commit) jatuh sesudah `db_update` User beserta child, sedangkan `lifecycle.rs:527` `version::save_version` (pagar InternalInsert Version) jatuh sesudah `on_update`. Upstream `frappe/core/doctype/user/user.py:User.on_update` (341-380) → `clear_sessions(user, force=True)` (`frappe/sessions.py:delete_session`, commit `chain=True`), lalu `Document.run_post_save_methods` → `save_version` dan Notification; respons 200. Menurut ADR 0003 (J1 "`user_type` yang berubah", K-M5-52, diperluas K-M5-70), D-4 Karat harus sebelum commit pertama. Saran: satukan dengan VP-1 dan VP-2 (prapemeriksaan di awal `User.validate`), tambah uji DB yang mengubah role sehingga `user_type` berganti, dan baris sapuan di handoff-g4fixu | major (skeptis) → **major** | u | kecil | ya |
| VW-1 | **CONFIRMED** | Beda terulang, dengan tiga koreksi. (1) Mekanisme: bukan mark dari cabang yang ditinggalkan backtrack. sre (`MAX_UNTIL`/`MIN_UNTIL`, cabang "not enough matches" untuk count < min) tidak memeriksa dan tidak mengisi `last_ptr`, sehingga iterasi wajib pertama `+`/`+?`/`{1,}` boleh kosong (hanya lookaround yang menangkap), lalu pengulangan berlanjut dari posisi yang sama dan tangkapannya tetap. Pengulangan RepeatEpsilon fancy-regex (penanda `(?=)`, cabang `Node::Repeat` `pyre.rs:1726-1755`) menghentikan iterasi wajib yang kosong lalu backtrack, jadi tangkapannya hilang. `*` (min 0) sama di kedua sisi (`(?:(?=(.))\|.)*$` `xa`: grup None, sub `/x//x/`); `+`, `+?`, `{1,}` beda; `{2,}`/`{3,}` sama di sampel. Kelasnya lebih luas dari lookahead: lookbehind `x(?:(?<=(x))\|.)+$` `xab` memberi `/y/x` di Python dan `/y/` di Karat; pola yang tampak wajar `app/(?:(?=([a-z]+))\|.)+$` `app/foo` memberi `/x/foo` vs `/x/`. Tanpa lookaround hanya span yang beda dan tidak terlihat di `re.sub` (`(?:(^)\|.)+$`). (2) Di `b35a611` ini BUKAN D-4 saat simpan: `check_redirect` `b35a611` (`pyre.rs:1470-1490`) hanya mem-parse; terjemahan Unsupported (probe karat-core `b35a611`), jadi simpan 200 lalu D-4 501 saat request untuk semua halaman web (radius G4A-1). Sekarang simpan 200 dan Location salah tanpa galat; tetap regresi dari fail-closed ke diam, dibawa `c1f1dec`. (3) Severity minor (preseden G4C-2: tulisan salah diam-diam untuk masukan eksotis), tanpa dampak keamanan atau ketersediaan, pola hanya dikonfigurasi admin; tetapi regresi gelombang 5 dengan perbaikan kecil, jadi wajib sebelum gladi ulang ke-2 (K-M5-83 (2)). Bukti: Python 3.14.8 `(?:(?=(.))\|.)+$` `xa` regs ((0,2),(0,1)), sub `/x/x`; probe HEAD spans [(0,2), None], sub `/x/`, `check_redirect` Ok; HTTP :19672 PUT `[{source:'(?:(?=(.))\|.)+', target:'/x/\\1'}]` 200, GET `/xa`, `/abc`, `/login` 301 `/x/` (upstream `/x/x`, `/x/a`, `/x/l`). Varian `(?:(?=(.)){2}\|.)+$` dan `((?=(.)){2}\|.)+$` juga beda. Tidak ada DEV; teks S-WWW-13 menyatakan grup di pengulangan tak terbatas yang bisa kosong ada di subset. Petunjuk: di `Node::Repeat` nullable, Unsupported bila min >= 1, batas atas tak hingga, dan ada grup di dalam `Node::Assert` di badan; atau tiru sre (`min` iterasi pertama tanpa cek epsilon, lalu `(?:(?=)X)*`); famili korpus lookaround-capture-in-plus termasuk lookbehind | major → **minor** (wajib sebelum gladi ulang ke-2) | j | kecil | tidak |
| VW-2 | **CONFIRMED** | Mekanisme persis (`re/_compiler.py` di image oracle): `_compile_info` memanggil `_get_charset_prefix(pattern, flags)`, yang turun ke SUBPATTERN pertama dengan flag gabungan tetapi mengembalikan set IN mentah (CATEGORY_NOT_WORD); `_compile_info` lalu mengompilasi charset itu dengan flag global (UNICODE) menjadi UNI_NOT_WORD. SRE search memakai charset INFO untuk melewati posisi awal, match tidak. Cakupan sempit: kategori negasi (`\W`, `\S`, `\D`, juga di dalam `[...]`) di grup flag lokal `(?a:` yang menjadi elemen pertama pola (sesudah `strip('/ ')`), lebar minimum > 0, dan karakter non-ASCII di celah kelas. Tidak terpicu bila elemen pertama berupa pengulangan, BRANCH, atau prefix literal (`(?a:\W)+x$`, `(?a:\W)*x$`, `(?:(?a:\W)\|z)x$`, `a(?a:\W)x$` sama di kedua sisi). Kategori positif dan `(?u:` di bawah `(?a)` global aman (prefix-nya superset). Pre-existing: terjemahan `b35a611` memberi kecocokan yang sama. Bukti: Python `(?a:\W)x$` `éx` match, `re.sub` → `éx`, `re.search` → None; `(?a:[\W])x$`, `(?a:\S)x$` `\xa0x`, `(?a:\D)x$` `٣x` berpola sama; probe HEAD semuanya sub `/new`; HTTP :19672 GET `/%C3%A9x` 301 `/new`, `/-x` 301 `/new` (sama dengan upstream), `/login` 200. Sumber CPython `_get_charset_prefix` :481-523 dan `_compile_info` :525-575 dibaca di image oracle | minor → **minor** | j | kecil | tidak |
| VW-3 | **CONFIRMED** | Perilaku (D-4 per path, lebih aman dari upstream) sah; yang keliru hanya teks, di tiga tempat: WARN `redirect.rs:197-201` ("semua halaman web selain /desk dan /api menjawab 501"), doc comment `redirect.rs:174-177` ("hanya bisa berasal dari data hasil migrasi"), dan kalimat K-M5-82 (g) E7 "D-4 hanya bisa dipicu data hasil migrasi". Ambang di biner HEAD: 18 `a` 404, 19 `a` 501 "batas eksekusi fancy-regex ... Max limit for backtracking count exceeded"; `/login`, `/`, `/me` normal; `/aaafoo` 301 `/x`. Koreksi atas klaim registri: baris S-WWW-13 SUDAH mencantumkan "`backtrack_limit` 1.000.000 terlampaui saat request" di sisa D-4, dan komentar STUB `redirect.rs:280-284` juga menyebut "batas backtrack saat request"; yang tidak akurat di baris itu hanya kalimat "Cakupan D-4", yang menyiratkan semua sisa ditolak saat simpan atau hanya dari baris migrasi. Kesimpulan K-M5-82 (g) (radius seluruh website hanya dari data migrasi, jangkar M7) tetap benar; hanya kata "hanya" yang terlalu luas. Bukti: HTTP :19672 PUT `[{source:'(a*)*foo', target:'/x'}]` 200; `/a{10}` 404 0,011 dtk, `/a{18}` 404 0,036 dtk, `/a{19}` 501 0,041 dtk, `/a{20}` dan `/a{25}` 501, `/login` 200, `/` 200, `/aaafoo` 301; `serve.log` satu baris WARN S-WWW-13 idx 1 "semua halaman web selain /desk dan /api menjawab 501 ..."; Python 3.14.8 `re.match(r'(a*)*foo$', 'a'*n)`: n=16 0,006 dtk, 18 0,025, 20 0,104, 22 0,43 (×4 per 2 karakter) | minor → **minor** | j | kecil | tidak |
| VW-4 | **CONFIRMED** | Terulang, dan jangkauannya lebih luas: `frappe.desk.form.load.getdoc` dan `frappe.client.get_value` (filters=KT Single) juga memberi 9223372036854775807 untuk 25 dan 400 digit; 4.301 digit → 0 di semua jalur, sama dengan upstream. Upstream: `frappe/database/database.py:get_single_value` → `cast` → `cint` (`utils/data.py:1166-1192`, `int(s)` tepat) dan `frappe/model/document.py:3040 _fix_numeric_types` → `cint`; keduanya int besar tepat. Jalur simpan Karat benar (PUT 25 digit 501 "nilai Int di luar i64"), jadi masalah ini hanya terjangkau lewat teks tabSingles yang ditulis di luar validate Karat (migrasi atau SQL); severity minor tepat. Bertentangan dengan kalimat S-DOC-20 "teks sampai 4.300 digit di luar i64 tetap D-4", karena "Sisa yang belum fail-closed" tidak menyebut `cast.rs:30` dan `load.rs:313-314`. Kemungkinan juga mengenai nilai Property Setter Int (`cast.rs` dipakai `Meta.apply_property_setters`, `crates/karat-meta/src/loader.rs`); belum diuji. Bukti: DB `karat_m5v72`, UPDATE tabSingles lalu kunci Redis non-jobs `karat_m5v72` dibuang; Administrator N=25 dan 400: `get_single_value`, `/api/resource`, `/api/v2/document`, `getdoc`, dan `get_value` 9223372036854775807; N=4.301: 0 | minor → **minor** | j | kecil | tidak |
| VW-5 | **CONFIRMED** | Terulang dan pre-existing sejak S22 (`json_key` `literal.rs:499-510` tidak berubah sejak `b35a611`; `e7c8eeb` hanya menambah cek nilai int). Beda tambahan: (1) kunci setara numerik tidak dilebur: `{1:1, True:2}` dan `{1:1, 1.0:2}` di upstream menjadi `{"1": 2}`, sedangkan Karat menulis dua kunci; (2) pada TypeError upstream meninggalkan berkas kosong `site_config.json.<pid>.tmp` (json.dumps melempar di dalam `with open(temp_file, "w")`, `installer.py:759-761`), config sendiri tidak berubah. Lone surrogate: Karat fail-closed (exit 1, tanpa tulisan), upstream exit 0 dan menulis; beda hasil, bukan tulisan diam. Hanya terjangkau lewat masukan operator di CLI. Bukti: biner HEAD dengan sites sementara di scratch, `karat --sites <tmp> --site s1 set-config -p -- k <lit>` untuk setiap literal di atas, dibandingkan dengan `ast.literal_eval` + `json.dumps(indent=1, sort_keys=True)` Python 3.14.8; DEV-57 (`docs/deviations.md:73`) hanya menyebut set/bytes/complex/> 4.300 digit | minor → **minor** | j | kecil | tidak |
| VW-6 | **CONFIRMED** | Laten: run nyata `s25m5d-20261219T094739Z` memakai `m5d_cycles` 200 (≥ 50), jadi belum ada putusan salah di data yang ada. Pemicu butuh `BENCH_M5D_CYCLES` < 50; nilai 0 juga diterima (`bench.sh:136-138` hanya cek digit) dan tetap menjalankan 1 siklus (`bench.sh:577`). Parser `env.txt` `bench_summary.py:277` memakai `partition(": ")`, jadi baris gabungan `bench.sh:353` tidak pernah menghasilkan kunci `m5d_cycles`. Celah baru di kontrak yang sama, bukan regresi: lingkup G4E-6 hanya keabsahan non-2xx, sedangkan `docs/bench.md:351` mendefinisikan M5d sesudah 50 siklus. Hasil "ya" juga muncul di keluaran TSV, bukan hanya Markdown. Bukti: salinan `env.txt` dan `mem.tsv` run itu di scratch, `m5d_cycles: 200` → `1` dan catatan M5d "1 siklus ... (5/5 respons 2xx)", `m5d_non2xx` 0; `python3 -I scripts/bench_summary.py summary ...` → `out.md` M5d "ya" dan `out.tsv` kolom terakhir "ya" | minor → **minor** | h | kecil | tidak |

Tambahan dari skeptis yang tidak berupa temuan baru:

- **Skeptis P**: usulan perbaikan bersama untuk VP-1, VP-2, dan VP-SK-1, yaitu satu prapemeriksaan Version, DocShare,
  dan Notification Settings di awal `User.validate`, sebelum titik commit pertama.
- **Skeptis W**: 6 temuan, semuanya CONFIRMED dan tidak ada yang REFUTED. VW-1 diturunkan ke minor tetapi tetap wajib
  diperbaiki sebelum gladi ulang ke-2.

### 6.5 Rute

Rute mengikuti aturan tetap K-M5-83 (bagian 6 pembuka). Severity yang dipakai adalah severity akhir dari bagian 6.4.
Semua temuan berukuran kecil atau sedang, jadi tidak ada yang dirute ke M6/M7. Kepemilikan path diperiksa terhadap
`docs/m5/owners.tsv` sesudah commit pencatat ini; baris baru diberi catatan "hunk" (K-M5-83, M5-D22 c).

| Temuan | Severity akhir | Rute | Keputusan | Path dan kepemilikan | Catatan |
| --- | --- | --- | --- | --- | --- |
| VP-1 | major [K] | G4-fix-u, sebelum gladi ulang ke-2 | K-M5-84 | `account.rs` (`user_admin/*`), `user/update.rs` dan `user/validate.rs` (`user/*`), `guard.rs`, uji `g4fixu_*.rs`, `handoff-g4fixu.md`: milik G4-fix-u. Baru: hunk `crates/karat-doc/src/share.rs` dan `docshare.rs` (syarat self-share dan Comment "Shared" bila perlu); hunk `docs/adr/0003-stub-m1-melewati-m4.md` bagian "Perluasan K-M5-70" (pemilik berkas tetap S26, pengecualian `!` G4-fix-u untuk berkas itu dicabut); baris S-DOC-08 lewat hunk `docs/stubs.md` G4-fix-u yang sudah ada | Satu paket dengan VP-2 dan VP-SK-1. Jalur `key`: 501 tanpa perubahan juga untuk pemakaian ulang kunci |
| VP-2 | major [K] | G4-fix-u, sebelum gladi ulang ke-2 | K-M5-84 | `user/validate.rs`, `user/update.rs`: milik G4-fix-u. Baru: hunk `crates/karat-doc/src/lifecycle.rs` (urutan prapemeriksaan terhadap `save_version`/`on_update` bila perlu); ADR 0003 dan `handoff-g4fixu.md` seperti VP-1 | Butir (4) memakai bentuk koreksi skeptis (field ber-track, mis. `bio`) |
| VP-SK-1 | major [K] | G4-fix-u, sebelum gladi ulang ke-2 | K-M5-84 | `user/update.rs`, `user/validate.rs`: milik G4-fix-u; `lifecycle.rs` dan ADR 0003 seperti VP-2 | Temuan samping skeptis, diperlakukan sama (K-M5-83) |
| VW-1 | minor (regresi gelombang 5) | G4-fix-j, sebelum gladi ulang ke-2 | K-M5-85 | `pyre.rs`, `pyre_regex.rs` (`pyre*`), `redirect.rs`, korpus `gen_redirect_regex_corpus.py`/`redirect_regex_corpus.jsonl`, hunk S-WWW-13 `docs/stubs.md`: milik G4-fix-j | Fail-closed (Unsupported saat simpan) atau tiru sre; famili korpus baru |
| VW-2 | minor (pre-existing S23) | G4-fix-j, sebelum gladi ulang ke-2 | K-M5-85 | `pyre.rs`, `pyre_regex.rs`: milik G4-fix-j | Tiru `_compile_info` atau D-4 saat simpan untuk kelas sempit itu |
| VW-3 | minor | G4-fix-j (teks kode dan stub); ORCH (K-M5-82 g) | K-M5-85 | `redirect.rs`, hunk S-WWW-13 `docs/stubs.md`: milik G4-fix-j; `docs/m5/decisions.md`: ORCH, diberi penanda "(diperhalus K-M5-85)" di commit pencatat ini | Kesimpulan K-M5-82 g tetap; hanya kata "hanya" |
| VW-4 | minor | G4-fix-j, sebelum gladi ulang ke-2 | K-M5-86 | Baru: hunk `crates/karat-core/src/cast.rs`, `crates/karat-doc/src/load.rs`, `crates/karat-doc/src/defaults.rs` (pemanggil `fix_numeric_types` bila tanda tangannya berubah), `crates/karat-meta/src/loader.rs` (Property Setter Int bila perlu). Hunk S-DOC-20 `docs/stubs.md` dan uji `g4fixj_*.rs`: milik G4-fix-j | D-4 S-DOC-20 di luar i64 (bukan jenuh), atau teks jujur untuk residu jalur meta |
| VW-5 | minor (pre-existing S22) | G4-fix-j, sebelum gladi ulang ke-2 | K-M5-87 | `literal.rs`, `config_cmd.rs` (`admin/*`), hunk DEV-57 `docs/deviations.md`, uji `admin.rs`/`g4fixj_*.rs`: milik G4-fix-j | Tiru urutan Python (≤ ±1 jam) atau fail-closed; DEV-57 diperluas |
| VW-6 | minor (laten) | G4-fix-h, sebelum gladi ulang ke-2 dan bench resmi S26b | K-M5-88 | `scripts/bench_summary.py`, hunk `scripts/bench.sh`: milik G4-fix-h. `docs/bench.md` tetap milik S26 (diubah S26b hanya bila format `env.txt` yang terdokumentasi berubah) | Data nyata 200 siklus tetap sah |

Urutan dan syarat (K-M5-89):

- Ketiga lajur gelombang 5b aktif: G4-fix-u (K-M5-84), G4-fix-j (K-M5-82 d, K-M5-85..K-M5-87), dan G4-fix-h (K-M5-82 b
  dan c, K-M5-88), paling banyak dua agen serentak (K-M5-47).
- Gladi ulang ke-2 (K-M5-82 a) mulai sesudah ketiganya selesai. Perubahan kode, harness, atau skrip CI sesudahnya
  memaksa gladi diulang (K-M5-67).
- Pemeriksaan ulang perbaikan ini: bukti lajur (uji DB dan OE) ditambah butir periksa review-g4 bagian 4.4. B8 diperluas
  dengan VP-1, VP-2, dan VP-SK-1 untuk agen gladi ulang ke-2 dan S26b.

Catatan untuk S26b (laporan M5, tanpa lajur):

- Butir checked yang membawa catatan:
  - W2c: korpus markdown tanpa `vbscript:`/`data:` (tertutup korpus adversarial verifikasi);
  - W6b: heuristik "tanpa-cache" pembersih cache oracle bila Redis oracle restart (tanpa bukti);
  - P7: paritas antrean View Log baca-saja hanya dari kode, karena gunicorn OE meng-cache site config;
  - P8: `boot.socketio_port` OE vs Karat sebagai beda lingkungan subset OE.
- VW-2 adalah quirk CPython (`re.match` dan `re.sub`/`re.search` tidak sepakat untuk pola yang sama), bukan bug Frappe.
  Boleh dicatat di laporan sebagai calon catatan upstream CPython, terpisah dari daftar calon laporan bug Frappe
  (K-M5-65 f, K-M5-82 b).
- `CLAUDE.md` (milik S26) menyebut keputusan sampai K-M5-81; sesudah catat ini menjadi K-M5-1..89.
- ADR 0003 bagian "Perluasan K-M5-70" diubah G4-fix-u lewat hunk (K-M5-84); pemeriksaan akhir ADR 0003 tetap milik
  S26b.

### 6.6 Sentuhan oracle, lingkungan, dan pembersihan

Sentuhan oracle hidup (dilaporkan agen). Tidak ada login, POST, OE di atas oracle hidup, skenario `write/`/reset,
tulisan, atau dokumen `vp-*`/`e2e-`/`research-m5-` di oracle hidup:

- **Verifikator P**: hanya baca, di bawah `oracle_lock_shared`, dengan GET lewat token API tanpa login atau sesi:
  ±75 GET `frappe.desk.form.utils.get_next` (token `user_limited` dan `user_sysmgr`), 8 GET `frappe.client.get_value`
  (token `user_limited`), dan SELECT di DB oracle untuk memeriksa jejak dan counter. Jejak di tabUser: `last_active`
  `user_limited` 20 Des 10.46.03 dan `user_sysmgr` 10.15.53, `last_ip` terisi, `last_login` tetap NULL. Ini wajar
  menurut prompt gelombang 5b: `reset-db --verify-only` boleh gagal sampai pemulihan pembuka gladi ulang ke-2, dan itu
  bukan regresi. Counter tidak bergeser: tabSeries `'' 12`, `KT- 2`, `KT-SER-2026- 3`, `KTS- 7`; DNR `kt-rule-naming`
  dan `kt4-dnr-*` 0.
- **Skeptis P, verifikator W, skeptis W**: oracle hidup tidak disentuh sama sekali (tanpa HTTP ke :8020, tanpa query ke
  DB oracle, tanpa Redis oracle, container `karat-oracle-*` tidak diubah). Image `karat-oracle:v16.63.1` hanya dipakai
  untuk container sekali pakai `docker run --rm --network none ... timeout -s KILL <detik>` (Python `re`, `json`, `ast`,
  `frappe.utils.markdown`/`cint`, dan pembacaan `re/_compiler.py`).

OE dan Karat pribadi:

- **Verifikator P**: OE `r61` (`karat_m5r61_oe`, :19761/19861/19961, slot `res-lock oe`) untuk semua tulisan berisiko;
  diakhiri `oracle-sandbox.sh down --drop` dan slot dilepas. Satu pelanggaran: verifikator P sekali menjalankan
  `redis-cli FLUSHALL` pada Redis privat OE `r61` (127.0.0.1:19861, container OE milik tahap itu). Tidak menyentuh Redis
  Karat 6320, Redis bersama, maupun Redis oracle. OE langsung di-`down` lalu di-`serve` ulang supaya Redis bersih
  sebelum run regresi kedua. Larangan `FLUSHALL` berlaku untuk semua Redis, termasuk Redis OE (K-M5-89).
- **Skeptis P**: OE `v71` (`karat_m5v71_oe`, :19771/19871/19971, slot `res-lock oe`) dengan Notification
  `e2e-vp2-ver`, `e2e-vp-docshare`, dan `e2e-vp-notification-settings`. Diakhiri `oracle-sandbox.sh down --drop` (DB,
  user, dan `target/oe/v71` dihapus; slot dilepas).
- **Verifikator W**: tanpa OE. MariaDB :3320 hanya untuk `karat_m5r62` dan DB sekali pakai `karat_m5r62_{p,a,b,c}`.
  Semuanya di-DROP, bersama user `'karat_m5r62'@'%'`. Redis 6320 prefix `karat_m5r62`: 12 kunci dibuang, sisa 0. Proses
  `karat serve` :19662 dan worker long dihentikan, sesi Administrator dan `user_sysmgr` logout 200, dan salinan biner
  (`karat`, `karat-difftest`, `vwh`) di scratch dihapus.
- **Skeptis W**: tanpa OE dan tanpa slot. `karat_m5v72` di-DROP bersama user `@'%'` (user `@'10.0.2.1'` tidak ada).
  `var/sites-karat_m5v72` dihapus, Redis prefix `karat_m5v72` dikosongkan (3 kunci), proses dimatikan, dan sesi
  logout.

Pemeriksaan pencatat 20 Des ±11.06, tanpa DB, oracle, OE, atau port:

- Tidak ada proses `karat serve`/`worker`/`schedule`, `karat-difftest`, `vwh`, atau Playwright.
- Tidak ada container OE di `docker ps -a`, dan `target/oe/` kosong.
- Tidak ada port 19xxx yang listen.
- Semua slot `res-lock` bebas (`MemAvailable` 8.441 MiB, swap terpakai 8.537 MiB).
- Disk bebas: `/` 11 GB, `/home` 39 GB, `/mnt/01DBBA1D2B3C1F60` 181 GB.
- Jurnal `systemd-oomd` tidak bisa dibaca penuh tanpa grup `adm`; pesan yang terbaca sejak 01.40 kosong.
- DB, user MariaDB, dan kunci Redis milik verifikator tidak diperiksa ulang (tahap ini tanpa DB). Yang tercatat adalah
  laporan agen.

Sisa pembersihan: keempat agen melaporkan `cleanup_done` false. Perintah `rm -rf` ditolak pemeriksa izin mode auto,
dan agen tidak mencari jalan lain. Pencatat juga tidak mencoba menghapusnya (aturan mode auto yang sama). Yang tersisa
adalah tindakan manual user (K-M5-89):

| Sisa | Ukuran | Pemilik |
| --- | --- | --- |
| `/mnt/01DBBA1D2B3C1F60/karat-verify-g5-P` (target build) | 5,5 GB | verifikator P |
| `/mnt/01DBBA1D2B3C1F60/karat-verify-g5-P-sk` (target build; tidak disebut di laporan skeptis P) | 1,8 GB | skeptis P |
| `/mnt/01DBBA1D2B3C1F60/karat-verify-g5-W` (target build) | 2,4 GB | verifikator W |
| `/mnt/01DBBA1D2B3C1F60/karat-verify-g5-W-sk` (target probe, salinan biner `karat`, arsip karat-core `b35a611`) | 1,1 GB | skeptis W |
| `var/sites-karat_m5r62` (di-gitignore; dua set backup fixture dari uji W4) | 816 KB | verifikator W |
| Scratch `m5-verify-g5/` (`P` 2,3 MB, `P-skeptis` 160 KB, `W` 15 MB, `W-skeptis` 280 KB termasuk `sites/` sementara) | ±18 MB | keempat agen |

Semua sisa di `/mnt` dan `/home`, bukan di disk root. Scratch `m5-verify-g5/` ada di disk root, tetapi kecil. Isinya
hanya log, data perbandingan, dan skrip probe tanpa biner. Sebagian skrip probe memuat kredensial dev yang sudah
tercatat di `CLAUDE.md`. Usulan: dihapus orchestrator atau user sesudah lajur gelombang 5b membaca skrip repro yang
relevan (pola bagian 5).
