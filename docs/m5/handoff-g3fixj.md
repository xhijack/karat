# Serah terima M5 tahap G3-fix-j (gelombang 4): CLI, scheduler, core

G3-fix-j memperbaiki temuan review G3 lajur CLI, scheduler, dan core (M5-D20, K-M5-47, K-M5-53, K-M5-54;
[review-g3.md](review-g3.md) bagian 2-4), paralel dengan gelombang 4. Port 19533 (proses kedua 19538; OE
19795/19895/19995), DB `karat_m5g33` (DB OE `karat_m5g33_oe`). Path pemilik: baris `G3-fix-j` di `docs/m5/owners.tsv`
(ORCH pasca-G3 `9917a61`, `6e17c8a`).

Butir (urut prioritas, prompt tahap):

1. G3D-1 [major] (K-M5-53): pagar slot scheduler dengan semantik upstream; restore/partial-restore membersihkan
   `<db>|karat:sched:slot:*`; uji `FixedClock` untuk job yang gagal sebelum Start dan `last_execution` mundur sesudah
   restore; acceptance 3 tetap lulus.
2. Paket `mariadb.rs`/`restore.rs`: G3E-3 (SIGINT/SIGTERM/SIGHUP, berkas opsi di direktori pribadi 0700), G3E-1
   (escape `"` berkas opsi DEV-51), G3E-2 (paritas `SameFileError` `frappe/installer.py:extract_files`).
3. G3A-1: `cint` untuk teks > 4.300 digit (konstanta bersama `PY_INT_MAX_STR_DIGITS`); jalur kedua S-DOC-20.
4. K-M5-45 (e): `sha2.workspace` di `crates/karat-doc/Cargo.toml` menggantikan SHA-224 tulisan sendiri.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | (commit ini) |
| 1. G3D-1 (K-M5-53) | selesai. Pagar slot `ENQUEUE_SCHEDULED` (`crates/karat-jobs/src/scheduler.rs`) kini hanya menolak slot yang job-nya **berakhir sesudah** keadaan DB tick dibaca: `finish.lua`/`reap.lua` (abandon) menulis nilai kunci slot `<slot>:<n>` dengan `n = INCR <db>|karat:sched:ended` saat job slot itu berakhir (status apa pun), dan scheduler membaca penghitung itu **sebelum** memuat baris SJT (`SiteSnapshot.ended_seq`). Tolak (-3) hanya bila slot tersimpan ≥ slot diminta, `n` > penghitung yang dilihat tick, dan `n` ≤ penghitung sekarang (penghitung hilang tidak mengunci). Selain itu enqueue mengikuti `scheduled_job_type.py:ScheduledJobType.enqueue` (`is_event_due()` + `is_job_in_queue()`, dedup queued/started tetap): job yang gagal sebelum Start (`run_scheduled_job` `InReadOnlyMode`), ditinggalkan reaper, dihapus dari antrean, atau Start-nya gagal ditelan, dan `last_execution` yang mundur sesudah restore di-enqueue ulang tick berikutnya. Tanpa jam (TTL slot hanya pembersih). Field `sched_slot_key`/`sched_slot`/`sched_ended_key` di hash job ditulis `ENQUEUE_SCHEDULED` sesudah push dan dibuang `enqueue.lua` (enqueue biasa/`execute_event` tidak menandai slot). `crates/karat-cli/src/restore.rs:purge_site_cache` (restore dan partial-restore, `frappe/installer.py`/`commands/site.py:restore` `frappe.cache.delete_keys("")`) ikut membuang `<db>|karat:sched:slot:*` di Redis `redis_queue` lewat `SchedRedis::purge_slots` (galat hanya peringatan stderr; stdout tetap). Uji `FixedClock` + Redis nyata (`KARAT_TEST_REDIS`): `slot_gagal_sebelum_start_dienqueue_ulang_tick_berikutnya` (gagal sebelum Start, abandon reaper, delete; pandangan basi tetap `SlotTaken`) dan `last_execution_mundur_sesudah_restore` (plus `purge_slots` hanya prefix DB sendiri); keduanya gagal di HEAD awal (`SlotTaken`, scheduler.rs:1664/1713, log scratch), lulus sesudahnya; `cargo test -p karat-jobs` 64 + 1 lulus, `redis_nyata` 3 kali berturut-turut 6/6. `backup_restore.rs` `bolak_balik_db`: restore terenkripsi dan partial-restore membuang `karat:sched:slot:*`, kunci `karat:sched:*` lain tetap (dengan purge dimatikan: gagal `(true, true)` di baris 583; dengan purge: lulus, 90 dtk). Acceptance 3 `scheduler_two_procs` sekali lewat `heavy.sh` (DB `karat_m5g33`): `acceptance:3 ok`, pengalihan 9,5 dtk, 12/12 slot grid, enqueue 17 = SJL 17, percobaan 1 (bukti tiga kali di G4). **Untuk S22**: `restore.rs` berubah hanya di `purge_site_cache` (commit ini) | (commit ini) |
| 2. G3E-1/2/3 (K-M5-53) | selesai. **G3E-1**: `crates/karat-cli/src/mariadb.rs:defaults_content` meng-escape `"` sesudah `\` (parser berkas opsi MariaDB `remove_end_comment`: `"` tanpa backslash menutup kutip sehingga `#` sesudahnya jadi komentar). Uji `password_kutip_dan_pagar_utuh` (10 password, antara lain `kt"#pw85`, `kt'#pw85`, `a"b#c`, `ab "#`, backslash di akhir, spasi tepi) dibandingkan dengan `my_print_defaults` host (Ver 1.8): semua `--password=<asli>`; sebelum perbaikan `password="pw"#x"` terbaca `--password=pw`. E2E DB `karat_m5g33` dengan password user `kt"#pw'#33` (dipulihkan sesudahnya): `karat backup`, `backup --include ToDo`, dan `partial-restore` exit 0. **G3E-3**: modul baru `crates/karat-cli/src/signals.rs` (registri child dan pembersih, thread penangkap SIGINT/SIGTERM/SIGHUP dengan runtime tokio sendiri, sinyal yang sudah diabaikan saat start lewat `SigIgn` `/proc/self/status` tetap diabaikan seperti Python/`nohup`). `install()` dipanggil `backup`, `restore`, `partial-restore`. Semua child (`mariadb`/`mariadb-dump` lewat `run_sql`, `import_sql`, `pipe_to`; `tar` `run_capture`/`extract_files`; `gpg_run`) lewat `signals::spawn`/`output`. Berkas opsi DEV-51 kini `<TMPDIR>/karat-my-<acak>/my.cnf` (direktori 0700, berkas 0600, dibuat dan didaftarkan di bawah kunci registri; parameter `tmp_dir` `ClientCommand::new`/`run_sql`/`DefaultsFile::create` dibuang). `Decrypted` (rename `<f>`→`<f>.gpg` + pendaftaran pembersih di bawah kunci yang sama). Saat sinyal: child dibunuh, pembersih LIFO (berkas opsi, lalu plaintext dihapus dan `.gpg` dikembalikan), lalu SIGINT = click `Abort` (`\nAborted!` di stderr, exit 1; `frappe/utils/bench_helper.py` tidak menangkap `KeyboardInterrupt`), SIGTERM/SIGHUP = 143/129. `exit_now` lewat `signals::exit` (menunggu penanganan sinyal yang sedang jalan). Berkas backup parsial tetap (paritas `delete_if_step_fails`). Uji unit `signals::tests` (4) dan uji integrasi `crates/karat-cli/tests/g3fixj_signals.rs` (biner client palsu di `PATH` yang `exec sleep`): `restore_terenkripsi_sinyal` tanpa DB untuk tiga sinyal (child mati, `<f>` kembali 8c0d, tanpa `.gpg`/plaintext, direktori opsi dan `TMPDIR` bersih, berkas opsi dibaca `my_print_defaults` = `kt"#pw'#x`), `backup_dan_partial_restore_sinyal` dengan `KARAT_TEST_SITES` (backup + SIGTERM, partial-restore terenkripsi + SIGHUP). Kode HEAD `f9a9bc9` gagal di keduanya (berkas opsi di direktori site/backup, mis. `sites/s.local/.karat-my-<acak>.cnf`); kode baru lulus 5 kali berturut-turut. **G3E-2**: `restore.rs:extract_files` membandingkan `(st_dev, st_ino)` sumber dan `<site>/<nama>` (`shutil._samefile`) sebelum menyalin; sama -> `Stop::Err` `'<src>' and '<dst>' are the same file` (`repr`, `src` = `normpath(abspath)`), berkas tidak tersentuh. Pesan dicocokkan dengan `shutil.copy2` Python host (termasuk kutip ganda untuk nama ber-`'`). Uji `extract_files_berkas_sama`. `backup_restore` `bolak_balik_db` tetap lulus (86 dtk). DEV-51 diperbarui (butir a, daftar uji). **Untuk S22**: `restore.rs`/`mariadb.rs` berubah di commit ini (berkas opsi pindah ke `TMPDIR`, `run_sql` tanpa argumen `tmp_dir`); acceptance 5 bisa diambil sesudah commit ini | (commit ini) |
| 3. G3A-1 | selesai. `crates/karat-core/src/pystr.rs`: konstanta bersama `PY_INT_MAX_STR_DIGITS` = 4300 (dipakai juga `html/json_py.rs`); `py_int_digits` (`cint_str_big`/`cint_big`) dan `py_int_str` (`cint`/`cint_str`) menolak teks > 4.300 digit (dihitung sesudah tanda, spasi tepi, `_`, digit Unicode dinormalkan; nol di depan ikut dihitung, `Objects/longobject.c`), lalu jatuh ke `int(float(s))` seperti `frappe/utils/data.py:cint`: 4.300 digit -> int utuh, 4.301 -> 0, `"0"*4300+"1"` -> 1, `"0"*4300+"12345678901234567890123"` -> nilai `float` dibulatkan. Nilai harapan dicek di interpreter oracle (Python 3.14.8, `docker exec` baca saja di bawah `oracle_lock_shared`) dan Python 3.10.12 host: sama. **Pemanggil lain** (`cint_str_big`/`cint_big`): `rest/v2.rs` (RULE2-4) dan `reportview.rs` otomatis paritas (0); `crates/karat-db/src/query/list.rs` kini mengambil `limit`/`offset` query dari `cint_big(...).saturating_i64()` (dulu `cint` i64: teks 310..4.300 digit = `float` inf -> 0, sehingga Karat menjalankan `LIMIT 2^64-1` atau tanpa OFFSET dan 200, padahal oracle menulis literal dan MariaDB 1064; ditemukan saat memeriksa pemanggil, probe oracle hidup baca saja). Jalur kedua S-DOC-20 (`serialize.rs:cint_exact`, `validate.rs:int_abs_exceeds`) ikut paritas tanpa perubahan kode (komentar `cint_exact` diperbarui; `validate.rs` tidak disentuh); baris S-DOC-20 `docs/stubs.md` ditambah kalimat G3A-1. Uji: `pystr::tests::batas_digit_int_python`, `crates/karat-db/tests/g3fixj_int_digits.rs` (definisi dan DDL nyata: 4.301 digit `DEFAULT 0`, 4.300 digit 1067; Check = `tinyint(4)`), `query::list::tests::limit_offset_teks_panjang`, `crates/karat-doc/tests/g3fixj_int_digits.rs` (insert/`as_dict` Int 4.301 digit -> 0, 4.300 digit tetap D-4). Semua gagal sebelum perbaikan (konstanta diset `usize::MAX` sementara / hunk list.rs lama: `Big(...)` != `Small(0)`, `DEFAULT 111...`, 501 `nilai Int di luar i64`, `LIMIT 18446744073709551615`) dan lulus sesudahnya. Skenario baru (baris owners ORCH `86d805e`): `read/limit_digits_4301` (self-check oracle hidup 6/6; Karat HEAD awal 3 FAIL 500/200; Karat baru 6/6; `read/reportview_big_ints` dan `read/query_exec_options` tetap lulus), `write/validate/int_digits_4301` (self-check OE 7/7; OE vs Karat HEAD awal GAGAL 501; OE vs Karat baru 8/8 termasuk dbdiff) dan `write/customize/int_default_4301` (`isolation: reset`, `ddl: true`; self-check OE 5/5; OE vs Karat HEAD awal GAGAL 200/500 dan dbdiff skema; OE vs Karat baru 5/5). Default Check > 4.300 digit tidak mencapai DDL lewat Custom Field (`doctype.py:check_illegal_default`, 417 kedua sisi) | (commit ini) |
| 4. K-M5-45 (e) | selesai. `crates/karat-doc/Cargo.toml` `sha2.workspace = true` (hunk K-M5-54; `Cargo.lock` hanya menambah `sha2` ke dependency `karat-doc`, tanpa crate baru); `crates/karat-doc/src/submission_queue.rs:sha224_hex` (`Document.get_signature`, `frappe/model/document.py`) kini `sha2::Sha224::digest`, port FIPS 180-4 tulisan sendiri (±135 baris: `SHA256_K`, `SHA224_IV`, `sha256_compress`, padding) dibuang. Uji `sha224_vektor_nist` (NIST + `b"a"*n` CPython untuk batas padding) dan `signature_seperti_python` tetap lulus. `docs/deps.md` baris sha2 menyebut karat-doc (baris owners ORCH `bb097bc`; uji `deps_registry` lulus). `cargo deny check`: advisories, bans, licenses, sources ok | (commit ini) |

Syarat selesai (19 Des, sesudah butir 4):

- `scripts/heavy.sh make check` di working tree bersama: **merah di langkah pertama** `cargo fmt --check`, hanya karena
  berkas G3-fix-u yang sudah di-commit (`crates/karat-desk/src/handler.rs`, `crates/karat-desk/src/timeline/form_utils.rs`,
  `crates/karat-desk/tests/g3fixu_run_doc_method_db.rs`, `crates/karat-doc/src/role.rs`) dan `crates/karat-perm/src/fields.rs`;
  berkas G3-fix-j bersih. Dua langkah sisanya dijalankan terpisah lewat `heavy.sh`: `cargo clippy --workspace
  --all-targets -- -D warnings` lulus (hanya peringatan manifest `fancy-regex` karat-desk, butir S23 G3-fix-c), `cargo
  test --workspace` lulus (1.969 lulus, 0 gagal, 5 m 23 d). Permintaan ke G3-fix-u: `cargo fmt` berkas itu.
- `scripts/heavy.sh scripts/ci.sh rust`: dijalankan di worktree `target/wt-g3-fix-j` pada `05f8f64` dengan `cargo fmt`
  diterapkan lokal ke berkas G3-fix-u di atas (tidak di-commit; `CI_ALLOW_DIRTY=1`, `KARAT_CI_DB=karat_m5g33`,
  `KARAT_CI_SMOKE_PORT=19538`). Run 1 (`20261219T044234Z`) **GAGAL** di `karat-http --test perm_two_appstate`
  `role_user_permission_dan_meta_lintas_proses` (`User Permission dicabut`: 46 nama sama, urutan beda). Akar: request
  `/api/resource/KT Simple?limit_page_length=0` menghasilkan `SELECT name FROM tabKT Simple` **tanpa ORDER BY** di
  Karat dan oracle (dicek `debug=1` di oracle hidup baca saja: SQL sama), jadi urutan baris bergantung jalur akses
  MariaDB (PK = `name` naik vs indeks `creation` naik), padahal uji membandingkan urutan. Uji itu lulus 3/3 sendirian
  dan 2/2 seluruh berkas sesudahnya. Bukan akibat G3-fix-j (`list.rs` hanya mengubah nilai `limit`/`offset` untuk teks
  di luar i64). Usulan ke pemilik uji (S7/S17/S18; hunk berkas kini juga G3-fix-u) dan review G4: bandingkan sebagai
  himpunan atau tambah `order_by`. Run 1 sudah memuat acceptance 3 `ok` (I0 9,7 dtk, 13/13 slot grid, enqueue 16 = SJL
  16, percobaan 1), `backup_restore` 2/2 (`bolak_balik_db` 88 dtk), `g3fixj_signals` 2/2. **Run 2 (`20261219T050659Z`)
  LULUS** 406 dtk untuk `05f8f64-dirty` (dirty = hanya fmt berkas G3-fix-u): 1.967 uji lulus, 0 gagal (termasuk
  `role_user_permission_dan_meta_lintas_proses`), gerbang registri stub M4, `--check` skenario, `gen --check`, drift
  mimetypes, `check-m4-docs` final LULUS, smoke ping, acceptance 3 `ok` (I0 9,7 dtk, 13/13 slot grid, enqueue 16 = SJL
  16, percobaan 1). Bukti acceptance 3 tiga kali tetap di G4. Run di HEAD bersama tanpa fmt lokal akan merah di
  `cargo fmt --check` sampai G3-fix-u memformat berkasnya.
- Pembersihan (19 Des ±12.25): worktree `target/wt-g3-fix-j` dan target-nya dihapus (symlink `var`, `reference`,
  `e2e/node_modules` di-unlink dulu); DB `karat_m5g33`, user `karat_m5g33@'%'`/`@'10.0.2.1'`, DB OE `karat_m5g33_oe`,
  DB `karat_m5g33_pristine` dan berkas kuncinya, `var/sites-karat_m5g33`, kunci Redis `karat_m5g33|*` (13), salinan
  biner di scratch dihapus; tidak ada proses Karat/worker, container OE, atau penahan res-lock tersisa. Oracle hidup
  hanya dibaca (penjaga counter/seed 94 entri tetap).

Catatan untuk S22 (K-M5-47: S22 mulai sesudah G3-fix-j): perubahan `crates/karat-cli/src/restore.rs` dan
`crates/karat-cli/src/mariadb.rs` yang dipakai `scripts/acceptance5.sh` ditulis di baris butir 1 dan 2 beserta
commit-nya; bukti acceptance 5 diambil sesudah keduanya masuk.

Isu terbuka untuk ORCH/review G4 (di luar path G3-fix-j, tidak diperbaiki):

1. `cint` i64 (`karat_core::pystr::cint`/`cint_str`, `karat_doc::num::cint`) untuk teks bilangan bulat sah 310..4.300
   digit memberi 0 (`int()` gagal di i64 lalu `float` = inf), padahal `cint` Python memberi int besar bukan nol. Contoh
   terlihat: field Check bernilai `'1'*400` disimpan 0 (Python 1). Sejak `ee036e2` jalur LIMIT/OFFSET (`list.rs`)
   tidak lagi memakai nilai itu. Opsi: saturasi i64 untuk teks yang lolos `py_int_digits`, atau D-4; `num.rs` bukan
   path tahap ini.
2. `crates/karat-doc/src/validators.rs:py_int_mod97` (IBAN) masih memakai literal `4300`; bisa memakai
   `karat_core::pystr::PY_INT_MAX_STR_DIGITS` (pemilik berkas).
3. `crates/karat-http/tests/perm_two_appstate.rs:role_user_permission_dan_meta_lintas_proses` membandingkan urutan list
   tanpa ORDER BY (lihat syarat selesai); flake 1 dari 6 run.
4. HEAD bersama merah di `cargo fmt --check` untuk berkas G3-fix-u (lihat syarat selesai).

## Antarmuka nyata

Perubahan antarmuka publik (kontrak S20/S21 di [interfaces.md](interfaces.md) bagian 13; permintaan pemutakhiran
interfaces.md ke ORCH/G4 di bawah):

- `karat_jobs::scheduler` (G3D-1, `f9a9bc9`): baru `slot_pattern(db) -> String` (`<db>|karat:sched:slot:*`),
  `ended_key(db) -> String` (`<db>|karat:sched:ended`), `SchedRedis::ended_seq() -> Result<u64, JobsError>`,
  `SchedRedis::purge_slots() -> Result<u64, JobsError>` (hanya prefix DB sendiri), field `SiteSnapshot.ended_seq`. Kunci
  Redis baru `<db>|karat:sched:ended` (penghitung `INCR` di `finish.lua`/`reap.lua`); nilai kunci slot kini `<slot>:<n>`;
  hash job yang di-enqueue `ENQUEUE_SCHEDULED` memuat `sched_slot_key`/`sched_slot`/`sched_ended_key` (dibuang
  `enqueue.lua` pada enqueue biasa). `slot_key`, `decide`, `Decision` tidak berubah.
- `karat_cli::mariadb` (G3E-1/G3E-3, `f211c97`): `DefaultsFile::create(password)` dan `run_sql(p, db_name, sql)` tanpa
  argumen direktori; `ClientCommand::new` tanpa `tmp_dir`. Berkas opsi DEV-51 di `<TMPDIR>/karat-my-<acak>/my.cnf`
  (0700/0600). `karat_cli::restore::purge_site_cache` (privat) ikut membuang slot scheduler.
- `karat_cli::signals` (baru, G3E-3, `f211c97`): `install()`, `spawn`/`spawn_in`, `output`/`output_in`, `guarded`/
  `guarded_in`, `fire`, `sig_ignored`, `exit`, tipe `Sig`, `Registry`, `Guard`, `Tracked`. Dipakai `backup`, `restore`,
  `partial-restore`.
- `karat_core::pystr` (G3A-1, `ee036e2`): baru `pub const PY_INT_MAX_STR_DIGITS: usize = 4300` (dipakai juga
  `html/json_py.rs`). Semantik `py_int_str`, `cint`, `cint_str`, `cint_big`, `cint_str_big` untuk teks > 4.300 digit:
  `int()` gagal, jatuh ke `float` (signature tetap).
- `karat_doc::submission_queue::sha224_hex` (K-M5-45 e, `26dabe4`): signature tetap, implementasi `sha2::Sha224`.

Permintaan ke ORCH/G4: interfaces.md bagian 13 baris S20 dan S21 belum menyebut `slot_pattern`, `ended_key`,
`SchedRedis::{ended_seq, purge_slots}`, signature baru `run_sql`/`DefaultsFile::create`, dan modul `karat_cli::signals`
(interfaces.md milik ORCH, M5-D22 d).

## Registri

- `docs/stubs.md` S-DOC-20 (`ee036e2`): kalimat G3A-1 ditambah (teks Int/Check > 4.300 digit dan default kolom
  Int/Check kini nyata; teks sampai 4.300 digit di luar i64 tetap D-4). Kelas, "Dihapus di", dan jangkar tidak berubah;
  `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` 13/13.
- `docs/deviations.md` DEV-51 (`f211c97`): butir (a) berkas opsi di direktori pribadi 0700 di `TMPDIR`, escape `"`,
  daftar uji. Tanpa DEV baru (G3E-3 pengerasan tak terlihat dari API, K-M5-53; G3D-1, G3A-1, K-M5-45 e paritas).
- `docs/deps.md` baris sha2 (`26dabe4`) menyebut karat-doc; tanpa crate baru (`cargo deny check` ok).
- `docs/m5/owners.tsv` (ORCH `86d805e`, `bb097bc`): empat baris G3-fix-j baru (tiga skenario G3A-1 dan hunk sha2
  `docs/deps.md`), sidik `scripts/commit-own-test.sh` kasus 9 = 37 baris G3-fix-j (802 lulus).
- Skenario baru (semua `milestone: M5`): `read/limit_digits_4301` (oracle hidup), `write/validate/int_digits_4301`
  (`isolation: shared`) dan `write/customize/int_default_4301` (`isolation: reset`, `ddl: true`). **Untuk jendela G4**:
  kedua skenario write/ belum pernah dijalankan terhadap oracle hidup (runner menolaknya di luar jendela); bukti saat ini
  OE `karat_m5g33_oe` (self-check dan OE vs Karat lulus). Prosedur: dalam jendela G4, run berpemulihan biasa
  (`--milestone M4` atau `KARAT_MILESTONE=M5`) memilih keduanya; perkiraan < 0,5 menit (5,4 + 1,4 dtk self-check OE,
  ditambah dua reset).
- Tidak ada perubahan `docs/difftest.md`, `CHANGELOG.md`, atau `docs/upstream-map.md` (bukan path tahap ini; usulan
  baris CHANGELOG/upstream-map untuk G4: G3A-1 `frappe/utils/data.py:cint` batas `int()` 4.300 digit,
  `frappe/model/document.py:Document.get_signature` lewat `sha2`).

## Lingkungan

- Run pertama gelombang 4 terhenti ±05.05 WIB 19 Des (batas pemakaian akun) sesudah `f211c97`, dengan butir 3 setengah
  jalan (perubahan belum di-commit di `pystr.rs`, `json_py.rs`, dan uji baru karat-db). Agen lanjutan (19 Des ±11.05)
  memeriksa, melengkapi, dan meng-commit-nya; tidak ada proses, container OE, worktree, atau penahan res-lock yatim.
- Commit `f211c97` masuk tanpa `cargo fmt` (`make check` akan gagal di `cargo fmt --check`); diperbaiki `04a1f2e`
  (hanya format).
- Nilai `int()`/`cint` 4.300/4.301 digit diperiksa di interpreter container backend oracle (`docker exec` baca saja,
  Python 3.14.8, `sys.get_int_max_str_digits()` 4300) di bawah `oracle_lock_shared`, dan Python 3.10.12 host: sama.
- Probe oracle hidup baca saja (`frappe.desk.reportview.get` sebagai Administrator, login lalu logout) menemukan selisih
  pemanggil `cint_big` di `query/list.rs` (oracle 500 1064 untuk `page_length` 4.300 digit, Karat 200); penjaga
  counter/seed self-check 94 entri tetap.
- Bukti "gagal sebelum perbaikan" untuk G3A-1: biner `target/debug/karat` yang dibangun 05.00 dari kode `f211c97`
  (sebelum hunk G3A-1) disalin ke scratch sebagai Karat HEAD awal; uji unit dijalankan dengan konstanta diset
  `usize::MAX` sementara (dikembalikan sebelum commit).
- OE `g3-fix-j` (`karat_m5g33_oe`, port 19795/19895, worker OE) dan DB pristine `karat_m5g33_pristine` dipakai
  11.21-11.29 WIB, lalu `oracle-sandbox.sh down --drop` dan DROP pristine; slot `oe` dilepas.
- Karat pribadi `karat_m5g33` :19533 (`KARAT_JOBS_BACKEND=redis` + `karat worker`) untuk OE vs Karat; dimatikan sesudah
  dipakai.
- Agen lain gelombang 4 (G3-fix-u) bekerja serentak di working tree yang sama; perubahannya tidak disentuh. Catatan:
  `cargo fmt --check` di HEAD juga merah untuk berkas G3-fix-u (`karat-desk/src/handler.rs`,
  `karat-desk/src/timeline/form_utils.rs`, `karat-desk/tests/g3fixu_run_doc_method_db.rs`, `karat-doc/src/role.rs`)
  saat butir 4 di-commit; lihat Progres bagian syarat selesai.
