# Serah terima M5 tahap G4-fix-j (gelombang 5): website, core, CLI

G4-fix-j memperbaiki temuan review G4 lajur website, core, dan CLI (M5-D20; K-M5-63 a dan c, K-M5-68, K-M5-76, pembagian
lajur K-M5-79; [review-g4.md](review-g4.md) bagian 2-4, [handoff-wave4.md](handoff-wave4.md) bagian 6 dan 10), sebelum
gladi ulang G4 (K-M5-67). Port 19542 (proses kedua 19547; OE 19792/19892/19992), DB `karat_m5g42` (DB OE
`karat_m5g42_oe`, `SANDBOX_STAGE=g4-fix-j`). Path pemilik: baris `G4-fix-j` di `docs/m5/owners.tsv` (ORCH pasca-G4
`d263012`). Lajur paralel: G4-fix-h (harness dan CI); G4-fix-u sudah selesai (`6e15d90`).

Butir (urut prioritas, prompt tahap):

1. G4A-1 = G4D-1 dan G4D-2 [K] (K-M5-68, S-WWW-13 dipilah ulang ke M5): (1) `validate_redirects` menerjemahkan dan
   membangun fancy-regex dengan batas yang sama dengan saat request (satu fungsi bersama), pola yang tidak bisa
   dievaluasi dijawab 501 D-4 S-WWW-13 sebelum tulisan; (2) subset diperluas: `(?i)` setara `re` Python (korpus emas,
   lipatan Unicode `ſ`, Kelvin, `ı`), grup penangkap di dalam pengulangan yang bisa kosong (`(a*)*foo`, `blog/(x|)+`),
   batas ukuran dinaikkan terukur (`[\w.-]{1,255}`, `slug/[\w-]{1,500}`); (3) cache terjemahan dan kompilasi (termasuk
   kegagalannya) per versi Website Settings (G4D-2); (4) baris lama hasil migrasi yang tetap tidak bisa dievaluasi:
   D-4 S-WWW-13 + peringatan log yang menyebut baris aturan dan cara pemulihan; (5) skenario `write/` baru OE vs Karat;
   (6) teks S-WWW-13 jujur.
2. K-M5-63 (a): tautan inline `[teks](url)` dan gambar `![alt](src)` markdown2 2.5.5 (`_do_links`/`_do_images`) dengan
   korpus emas; `read/timeline/docinfo_comments` ditambah komentar bertautan/bergambar; teks S-DESK-09 jujur.
3. K-M5-63 (c): `cint` i64 untuk teks bilangan bulat 310-4.300 digit dijawab D-4 S-DOC-20 (bukan 0 diam); escape
   `|x|` di baris S-DOC-20 (review-g4 4.5).
4. G4C-1 (K-M5-76 b): penanda job backup antre/berjalan sehingga `/backups` dan `schedule_files_backup` menjawab
   "Backup job is already queued" tanpa job kedua, juga sesudah `karat clear-cache`.
5. G4C-2 (K-M5-76 a): `karat set-config -p` fail-closed untuk int di luar i64/u64 dan non-finite; teks DEV-57.
6. G4C-3 (`set-admin-password --site all` bertanya per site), G4C-4 (prompt sandi jatuh ke stdin tanpa `/dev/tty`),
   komentar `config_cmd.rs:7-8` (`site_cache` ttl=60).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | `3a34979` |
| 1. S-WWW-13 regex redirect (K-M5-68) | selesai: kode, korpus, uji unit, skenario `write/website_settings/redirect_subset_g4fixj`, teks S-WWW-13; OE self-check dan OE vs Karat lulus | `c1f1dec`, `54d4032` |
| 2. Tautan inline dan gambar markdown2 (K-M5-63 a) | selesai: kode, korpus (220 kasus baru), uji unit, langkah `read/timeline/docinfo_comments`, teks S-DESK-09; OE self-check dan OE vs Karat lulus | `54d4032` |
| 3. `cint` 310-4.300 digit D-4 S-DOC-20 (K-M5-63 c) | selesai di path lajur: `cint` i64 jenuh (bukan 0 diam), Check nyata, `get_single_value` boot Int/Check D-4, `num::cint_checked`; escape `\|x\|`. Sisa `validate.rs:cast_fieldtype` diminta lewat ORCH (Permintaan 1) | `38ee11a` |
| 4. G4C-1 penanda job backup (K-M5-76 b) | selesai: `SiteQueue::started_ids`, `files_backup_pending` membaca `q:long` + `started:long`, penanda cache site dihapus; uji DB `karat-cli` `g4fixj_backup_job` | `9a698c6` |
| 5. G4C-2 `set-config -p` fail-closed, DEV-57 (K-M5-76 a) | selesai: `LiteralError::Unsupported` untuk int di luar i64/u64 dan float tak hingga (exit 1, berkas tidak berubah), teks DEV-57 final; komentar `config_cmd.rs` `site_cache` ttl=60 (butir 6) ikut | `e7c8eeb` |
| 6. G4C-3, G4C-4, komentar `config_cmd.rs` (K-M5-76) | selesai: sandi per site (`each_site_password`), `admin::getpass::getpass` (`/dev/tty`, stdin tanpa echo, `fallback_getpass`) di `set-admin-password`, `drop-site`, `restore`; komentar `config_cmd.rs` sudah di butir 5 | `6bc831c`, `28a89a7` |
| 7. Pemeriksaan akhir | `scripts/heavy.sh make check` lulus (exit 0, 400,5 dtk, 20 Des 2026); `KARAT_STUB_GATE=M5` `stub_registry` 15 lulus; `scripts/heavy.sh scripts/ci.sh rust` (env `KARAT_CI_DB=karat_m5g42`, `KARAT_CI_SMOKE_PORT=19547`) LULUS untuk `fd96564` (run `20261219T232042Z`, 654 dtk, `target/ci/history.tsv`) | `fd96564`, commit ini |

## Antarmuka nyata

Butir 1 (K-M5-68):

- `karat_core::pyre::{PyRegex, compiled, Spans, DELEGATE_SIZE_LIMIT, DELEGATE_DFA_SIZE_LIMIT}`
  (`crates/karat-core/src/pyre_regex.rs`, dipindah dari `karat-desk` `www/redirect.rs`). `compiled(pattern)` adalah
  satu-satunya jalan build: `check_redirect` (simpan, `website_settings.py:validate_redirects`) dan `match_rules`
  (request, `path_resolver.py:resolve_redirect`) sama-sama memanggilnya, jadi batas dan hasilnya sama. Cache proses per
  teks pola termasuk kegagalan (G4D-2), dikosongkan di 512 entri (`re._MAXCACHE`); versi Website Settings berbeda yang
  memuat pola sama memakai entri yang sama, pola baru mendapat entri baru, jadi tidak perlu invalidasi.
- `PyRegex::match_spans(text) -> Result<Option<Spans>, PyReError>` (offset byte UTF-8, `re.match(...).span(g)`).
- `PyRegex::is_match` kini berjangkar di posisi 0 (`find_input` + `anchored(true)`), bukan pencarian tanpa jangkar
  lalu cek `start == 0`: pencarian tanpa jangkar mencoba posisi yang tidak pernah dicoba `sre` dan bisa menghabiskan
  batas backtracking (`(a*)*foo$` pada `s/` + 255 `a`). `is_match_input` `fancy-regex` 0.21 mengabaikan `anchored`
  untuk pola `Wrap`, jadi tidak dipakai.
- Build `fancy-regex` memakai `optimize(false)`: penulisan ulang pengulangan bersarang 0.21 (`optimize.rs`
  `optimize_nested_repeats`, `optimize_ambiguous_concat_repeats`) mengubah hasil `sre`: `(x+?)*` jadi `(x+?)?`
  (`is_self_absorbing` mengabaikan kuantor malas), `(?:x+(?:,x+)?)*` jadi `x+(?:,x+)*` (`x,x,x`: Python `(0, 3)`,
  teroptimasi `(0, 5)`; dengan `$` Python tidak cocok, teroptimasi cocok), `x+(a?)??x*` kehilangan kemalasan tengah.
  Dengan optimasi menyala korpus baru memberi 1.345 beda.
- `karat_desk::www::redirect::RedirectRule.row_idx: Option<i64>` (`idx` baris `Website Route Redirect`, `None` untuk
  hook), `RuleError { index, err }` dari `match_rules`; `resolve_redirect` menulis `tracing::warn!` sekali per proses per
  aturan (set 512) yang menyebut idx/source dan cara pemulihan (login `POST /api/method/login`, lalu ubah atau hapus
  baris lewat `PUT /api/resource/Website Settings/Website Settings`), lalu 501 D-4 S-WWW-13 seperti sebelumnya.
- Subset terjemahan (`crates/karat-core/src/pyre.rs`): IGNORECASE `(?i)` dan `(?ai)` lewat kelas eksplisit hasil lipat
  huruf `sre` (`_compiler.py:_compile` `LITERAL_UNI_IGNORE`/`IN_UNI_IGNORE`, `_optimize_charset`, `_casefix._EXTRA_CASES`;
  tabel `crates/karat-core/src/pyre_case.rs` dibangkitkan dari Python 3.14.8 image oracle, Unicode 16.0.0, bukan dari
  `char::to_lowercase` Rust 18.0.0); pengulangan tak terbatas yang isinya bisa kosong (bergrup maupun tidak) memakai
  `RepeatEpsilonGr/Ng` VM `fancy-regex` lewat penanda `(?=)` (setara `last_ptr` `MAX_UNTIL`/`MIN_UNTIL` `sre`).
  Sisa di luar subset (D-4 S-WWW-13): referensi grup dengan IGNORECASE (`GROUPREF_UNI_IGNORE`), grup di dalam
  pengulangan TERBATAS yang bisa kosong (`(x|){0,3}`; `RepeatGr` tanpa cek iterasi kosong), `\N{...}`, nama grup
  non-ASCII, sarang > 100, dan terjemahan yang tetap ditolak `fancy-regex`.

### Tafsir yang perlu dilihat ORCH (butir 1)

K-M5-68 (2) meminta batas ukuran "dinaikkan terukur" supaya `[\w.-]{1,255}` dan `slug/[\w-]{1,500}` lolos. Hasil ukur
(build release, probe di scratch, satu regex per proses):

| Pola (`+ "$"`) | Delegasi `regex-automata` | Yang dipakai (VM `fancy-regex`, `optimize(false)`) |
| --- | --- | --- |
| `s/[\w.-]{1,255}` | gagal di 10 MiB bawaan; lolos >= 20 MiB, RSS +22 MB, build ±80 ms | build 38 ms, RSS +1,1 MB, cocok 257 byte 5 µs |
| `slug/[\w-]{1,500}` | butuh 32 MiB, RSS +45 MB (puncak 60 MB), build ±160 ms | build 39 ms, RSS +1,1 MB, cocok 1.005 byte 32 µs |
| `(?i)slug/[a-z0-9-]{1,500}` | - | build 0,4 ms |

Jadi batas TIDAK dinaikkan: `DELEGATE_SIZE_LIMIT` 10 MiB dan `DELEGATE_DFA_SIZE_LIMIT` 2 MiB (bawaan crate `regex`)
ditulis eksplisit dan tetap menjadi batas. Dengan `optimize(false)` lookahead `$` akhir (`(?=\n?\z)`) tidak lagi
diangkat keluar, jadi pengulangan berhitung dijalankan VM dengan kelas didelegasikan per iterasi; bila build tetap
melewati batas, `PyRegex::new` membangun ulang dengan semua pengulangan berhitung di VM (`Translate { counted_vm }`).
Biaya: pola dijalankan mesin backtracking (prioritas sama dengan `sre`), dibatasi `backtrack_limit` 1.000.000 bawaan
`fancy-regex`; masukan yang melewatinya (Python sendiri eksponensial di situ) dijawab D-4 S-WWW-13, bukan hang.

Butir 2 (K-M5-63 a):

- `crates/karat-core/src/markdown/links.rs`: `Converter::links` = `LinkProcessor.run` markdown2 2.5.5 (inline saja;
  `[teks][id]` tanpa definisi tetap teks, definisi tautan tetap D-4 `check_syntax`), dipanggil `span_gamut` sesudah
  escape backslash dan sebelum `encode_amps`/emphasis. Placeholder `_protect_url` (URL) dan `_hash_span` (alt)
  dipulihkan di akhir `convert` dengan urutan upstream (`_unescape_special_chars` lalu `_unhash_html_spans`).
- Sisa D-4 S-DESK-09 baru yang sempit: alt gambar dengan escape backslash atau code span (upstream menulis
  `md5-<hex>` ber-garam `SECRET_SALT` acak per proses ke `alt`, contoh oracle `![a\*b](x)` ->
  `alt="amd5-10ba8334..."`), URL dengan code span (`[a](`x`)` -> `href="code&gt;x&lt;/code"`).
- Korpus `crates/karat-core/tests/data/markdown2_corpus.jsonl`: 447 baris lama tidak diubah (baris 204, autolink email
  `<a@b.c>`, dienkode acak `_xml_encode_email_char_at_random` sehingga generator tidak pernah identik; baris lama
  dipertahankan), 220 baris baru (`LINKS` + `generated_links`, benih `0x6A4F_1C63`) ditambahkan di akhir. 12 baris
  memuat hash `md5-` acak (D-4 di Karat), jadi bangkit ulang korpus juga tidak identik byte demi byte.

Butir 3 (K-M5-63 c):

- `karat_core::pystr::cint_str` (dan `cint` JSON, `karat_doc::num::cint`, yang kini memanggilnya untuk teks) =
  `cint_str_big(s).saturating_i64()`. Teks bilangan bulat sah sampai 4.300 digit di luar i64 jenuh ke
  `i64::MIN`/`i64::MAX` dengan tanda yang sama (sebelumnya 20..309 digit jenuh lewat `float`, 310..4.300 digit 0 karena
  `float(s)` = inf). Teks lebih dari 4.300 digit tidak berubah (G3A-1: bukan `int` Python, `float` = inf -> 0).
  Akibatnya semua pemakai `cint(x) != 0`, `> 0`, `== n` (kecil) sama dengan Python, termasuk field Check
  (`model/document.py:get_valid_dict` `1 if cint(value) else 0`; `'1'*400` disimpan 1 seperti oracle).
- `karat_doc::num::cint_checked(&Value) -> FrappeResult<i64>`: D-4 S-DOC-20 (`NotImplementedError` "nilai cint di luar
  i64 (int Python tak terbatas)") untuk hasil di luar i64 (teks sah sampai 4.300 digit, float hingga di luar
  [-2^63, 2^63), int JSON di atas `i64::MAX`), selain itu `cint`. Untuk pemakai yang nilai tepatnya terlihat.
- `karat_desk::boot::query::cast_fieldtype(fieldtype, v) -> FrappeResult<Json>` (dulu `Json`): Int/Check memakai
  `cint_str_big`, `PyInt::Big` dijawab D-4 S-DOC-20 (`get_single_value` mengembalikan `int` Python apa adanya).
  Pemanggil tunggal `boot::query::single_value` (sudah `FrappeResult`).
- Bukti oracle (OE g4-fix-j, 20 Des): `POST /api/resource/KT Types` `flag` = `'1'*400` -> `flag` 1; `'1'*4301` -> 0
  (dokumen dihapus lagi). Bukti Karat: uji DB `crates/karat-doc/tests/g4fixj_cint_check.rs` (as_dict dan insert, 7
  kasus), uji unit `pystr::tests::cint_i64_jenuh_untuk_int_besar` (gagal dengan `cint_str` lama: `left: 0`),
  `num::tests::cint_teks_int_besar`, `boot::query::tests::cast_int_besar_d4`. Tidak ada skenario baru (path skenario
  lajur hanya redirect/Website Settings).

Butir 4 (G4C-1, K-M5-76 b):

- `karat_jobs::queue::SiteQueue::started_ids(queue) -> Result<Vec<String>, JobsError>` (`ZRANGE
  <db>|karat:jobs:started:<antrean> 0 -1`): padanan `StartedJobRegistry.get_job_ids()`/`get_running_jobs_in_queue`.
- `karat_cli::admin::backups_page::files_backup_pending(ctx)`: `method in get_jobs(site, queue="long")[site]` =
  envelope `backup_files_and_notify_user` site ini di `q:long` (tanpa cek status, seperti `q.job_ids`) atau di
  `started:long` dengan status hash `started`. Kunci cache site `karat:backups:files_job` dan penulisnya di badan job
  dihapus (tidak ada lagi), jadi `PERSISTENT_CACHE_KEYS` (`karat-core/src/cache.rs`) dan `clear_site_cache`
  (`karat-meta/src/cache.rs`) tidak perlu diubah: registri antrean sudah di bawah pola persisten `karat:jobs:*`.
  `/backups` (halaman Desk) memanggil method ini, jadi `karat-desk/src/backups.rs` juga tidak berubah.
- Bukti: uji DB `crates/karat-cli/tests/g4fixj_backup_job.rs` (antre -> started -> `clear_site_cache` -> selesai;
  site acak di direktori sites sementara, DB dan Redis site sumber; gagal dengan kode lama di langkah started:
  "job berjalan (registri started)"). Uji ini tidak boleh dijalankan selagi `karat worker` melayani DB yang sama
  (CI tahap `rust` tidak menjalankan worker di `karat_citest`). Dokumen lama yang menyebut penanda:
  `docs/m5/handoff-s22.md:189-191` (riwayat, tidak diubah).

Butir 5 (G4C-2, K-M5-76 a):

- `karat_cli::admin::literal::LiteralError` kini enum: `Invalid(String)` (ditolak upstream juga; `ValueError`) dan
  `Unsupported(String)` (sah upstream, tidak bisa ditulis Karat tanpa berubah; `NotImplementedError`). Konstanta pesan
  `INT_OUT_OF_RANGE`, `NON_FINITE_FLOAT`. `literal_eval` memeriksa setiap token int nilai (bukan kunci) di teks JSON
  hasil sesudah tanda diterapkan (`check_int_values`: negatif muat i64, positif muat u64); `0x`/`0o`/`0b` di atas
  `u64::MAX` dan float tak hingga ditolak di `parse_number`. `config_value_json` dipanggil sebelum berkas mana pun
  disentuh (juga `--site all` dan `-g`).
- Pesan CLI: `NotImplementedError: set-config -p: int di luar rentang i64/u64 tidak didukung Karat (upstream menulis
  int utuh; DEV-57)` dan `NotImplementedError: set-config -p: float tak hingga tidak didukung Karat (upstream menulis
  Infinity; DEV-57)`, exit 1.
- Komentar `config_cmd.rs` (dulu baris 7-8 "proses gunicorn membaca ulang per request") dikoreksi: upstream request
  web membaca `frappe/config.py:_cached_get_site_config` (`site_cache(ttl=60, maxsize=16)`), sama dengan TTL 60 detik
  Karat (butir 6 bagian komentar).
- Bukti: `crates/karat-cli/tests/g4fixj_set_config.rs` (biner, tanpa DB; 9 literal x site/`-g`, berkas tidak berubah;
  batas `18446744073709551615`, `-9223372036854775808`, `--9223372036854775809`, `0xffffffffffffffff` tetap int utuh)
  gagal dengan kode lama (`18446744073709551616` exit 0, ditulis float). Uji unit
  `admin::literal::tests::di_luar_rentang_fail_closed` dan `admin::config_cmd::tests::argumen_set_config`.
- Catatan: clap (seperti click upstream) membaca nilai berawalan `-` sebagai opsi; uji memakai `--` sebelum
  `KEY VALUE`.

Butir 6 (G4C-3, G4C-4, K-M5-76):

- `karat_cli::admin::getpass::{getpass, fallback, GetpassError}` (berkas baru `crates/karat-cli/src/admin/getpass.rs`,
  baris `pub mod getpass;` di `admin/mod.rs`): `getpass.unix_getpass` Python 3.14: `/dev/tty` bisa dibuka ->
  `rpassword::prompt_password`; selain itu stdin terminal -> `rpassword` dengan masukan `/dev/stdin` dan prompt ke
  stderr (tanpa echo; cabang ini tidak diuji otomatis karena butuh stdin terminal tanpa terminal pengendali);
  selain itu `fallback`: stderr `GetPassWarning: Can not control echo on the terminal.` + `Warning: Password input may
  be echoed.` + prompt, satu baris stdin (hanya `\n` akhir dibuang), `\n` ke stderr; stdin habis -> `EOFError`
  (`CliError::Io` path `<stdin>`, exit 1 seperti traceback). Teks peringatan `warnings.warn` upstream (path
  `getpass.py:NN` dan baris sumber) tidak ditiru byte demi byte.
- Dipakai `admin/user.rs` (`set-admin-password`), `admin/drop_site.rs` (`MySQL root password: `), dan `restore.rs`
  `root_params` (hunk `restore.rs:502`, M4). Prompt "Enter encryption key" `restore.rs:324` (hanya bila stdin
  terminal, `may_prompt`) tidak termasuk temuan dan tidak diubah.
- `admin::user::each_site_password` (G4C-3): per site cek `site_config.json` (IncorrectSitePath sebelum prompt), lalu
  `password` lokal = argumen atau prompt berulang sampai tidak kosong (`while not password`), lalu terapkan. Tanpa
  argumen setiap site ditanya (`frappe/commands/site.py:set_admin_password` -> `set_user_password`).
- Bukti: `crates/karat-cli/tests/g4fixj_getpass.rs` (biner di `setsid -w`, tanpa DB: `set-admin-password` stdin kosong
  -> peringatan, prompt, `EOFError` exit 1; `drop-site --no-backup` sandi lewat pipa dibaca lalu klien `mariadb` gagal
  ke port 9) gagal dengan kode lama ("/dev/tty: No such device or address"); uji unit
  `admin::user::tests::sandi_ditanya_per_site` (dua site, jawaban kosong ditanya ulang, argumen dipakai semua site,
  EOF menghentikan site berikutnya) dan `admin::getpass::tests::fallback_seperti_python`.

## Registri

- S-WWW-13 (butir 1, `54d4032`): ditulis ulang; perluasan subset G4-fix-j, sisa D-4, radius baris hasil migrasi
  (semua path website lewat `PathResolver` termasuk `/login` dan `/app`, tanpa `/api`) dengan peringatan log dan
  pemulihan; Guard korpus 41.639 baris, uji, skenario; "Dihapus di" `M7 hardening SPEC.md:577` (K-M5-68).
- S-DESK-09 (butir 2, `54d4032`): tautan inline dan gambar keluar dari baris; sisa D-4 sempit (alt dengan escape atau
  code span, URL code span); korpus 667.
- S-DOC-20 (butir 3): Lokasi ditambah `crates/karat-doc/src/num.rs:cint_checked` dan
  `crates/karat-desk/src/boot/query.rs:cast_fieldtype`; kalimat K-M5-63 c (jenuh, Check nyata, D-4 jalur nilai tepat,
  sisa `validate.rs:cast_fieldtype` jujur); `|x|` di-escape `\|x\|` (review-g4 4.5). Kelas tetap D-4, "Dihapus di"
  tetap.
- DEV-57 (butir 5): kalimat "rencana G4-fix-j, belum di kode" diganti teks final (cakupan, pesan, exit, berkas tidak
  berubah, beda kelas galat yang tersisa), kolom alasan dan uji, dan kolom milestone "perluasan G4-fix-j, K-M5-76 a".

## Upstream map

`docs/upstream-map.md` milik S26 (K-M5-79); entri berikut untuk digabung S26b (S26a mencatat bahwa entri G4-fix-j
digabung S26b):

| Upstream | Karat |
| --- | --- |
| `frappe/website/doctype/website_settings/website_settings.py:WebsiteSettings.validate_redirects` (`re.compile`), `frappe/website/path_resolver.py:resolve_redirect` (`re.match`, `re.sub`, cache `website_redirects`); CPython 3.14 `re/_parser.py` (IGNORECASE, `_casefix._EXTRA_CASES`), `re/_compiler.py:_compile` (`LITERAL_UNI_IGNORE`, `IN_UNI_IGNORE`, `_optimize_charset`), `_sre.c` `MAX_UNTIL`/`MIN_UNTIL` (`last_ptr`) | `crates/karat-core/src/pyre.rs` (`Fold`, `Emit`, `check_redirect`), `pyre_regex.rs` (`PyRegex`, `compiled`, `optimize(false)`), `pyre_case.rs` (tabel lipat huruf Unicode 16 dari Python 3.14.8), `crates/karat-desk/src/www/redirect.rs` (`RuleError`, `warn_unevaluable`), `crates/karat-doc/src/website_settings.rs` (K-M5-68) |
| markdown2 2.5.5 `Markdown._do_links` (`LinkProcessor.run`, `_find_balanced`, `_extract_url_and_title`, `_inline_link_title`, `_tail_of_reference_link_re`, `_protect_url`, `_html_escape_url`, `_xml_escape_attr`, `_hash_span`), `_unescape_special_chars`, `_unhash_html_spans`; `frappe/utils/__init__.py:markdown` (`sanitize_html` linkify) | `crates/karat-core/src/markdown/links.rs` (`Converter::links`), `crates/karat-core/src/markdown/mod.rs` (`span_gamut`, pemulihan placeholder di `convert`) (K-M5-63 a) |
| `frappe/utils/data.py:cint` (int Python tak terbatas), `frappe/model/document.py:get_valid_dict` (`Check`: `1 if cint(value) else 0`), `frappe/utils/data.py:cast_fieldtype` (Int/Check), `frappe/database/database.py:get_single_value` | `karat_core::pystr::cint_str` (jenuh), `karat_doc::num::{cint, cint_checked}`, `karat_desk::boot::query::cast_fieldtype` (D-4 S-DOC-20) (K-M5-63 c) |
| `frappe/desk/page/backups/backups.py:schedule_files_backup`, `frappe/utils/background_jobs.py:get_jobs` (`q.job_ids`, `get_running_jobs_in_queue`); RQ 2.6.1 `StartedJobRegistry.get_job_ids` | `karat_jobs::queue::SiteQueue::started_ids`, `karat_cli::admin::backups_page::files_backup_pending` (G4C-1, K-M5-76 b) |
| `frappe/commands/utils.py:set_config` (`ast.literal_eval`), `frappe/installer.py:_update_config_file` (`json.dumps`), `frappe/config.py:_cached_get_site_config` (`site_cache(ttl=60)`) | `crates/karat-cli/src/admin/literal.rs` (`LiteralError::Unsupported`, `check_int_values`), `admin/config_cmd.rs` (G4C-2, DEV-57) |
| `frappe/commands/site.py:set_admin_password`, `set_user_password` (`while not password: getpass`); CPython 3.14 `getpass.unix_getpass`, `fallback_getpass`, `_raw_input`; `frappe/database/mariadb/setup_db.py:get_root_connection` (`getpass("MySQL root password: ")`) | `karat_cli::admin::user::each_site_password`, `karat_cli::admin::getpass::{getpass, fallback}`, `admin/drop_site.rs:root_params`, `restore.rs:root_params` (G4C-3, G4C-4) |

## Skenario untuk gladi ulang G4

Semua diverifikasi di OE g4-fix-j (Python 3.14.8, image `karat-oracle:v16.63.1`) dengan biner Karat debug HEAD lajur
(sesudah butir 6), `DIFFTEST_RESET=all`, `--log-barrier`:

| Skenario | Jenis | Self-check OE | OE vs Karat | Waktu (OE vs Karat) |
| --- | --- | --- | --- | --- |
| `write/website_settings/redirect_subset_g4fixj` (baru, `isolation: reset`) | tulis Single Website Settings: 7 aturan baru lolos simpan, `/KT-OLD-PAGE` 301, `/login` 200, lipatan `KS` Unicode, pengulangan kosong, slug 500 karakter, 3 pola ditolak 417 sebelum tulisan, pemulihan `route_redirects: []` | lulus | lulus, 16 PASS, 0 FAIL, 0 DEV | 3,7 dtk (4,4 dtk dengan start runner) |
| `read/timeline/docinfo_comments` (hunk: 2 langkah `add_comment` bertautan/bergambar + header) | baca + tulis komentar | lulus (31/31 bersama skenario di atas) | lulus, 15 PASS | 1,8 dtk |
| `write/www/redirect_regex` (tidak diubah; regresi subset lama) | tulis Website Settings | - | lulus, 33 PASS | 3,9 dtk |

H5 (log D-4 Karat) 0 baris, 501 Karat 0. Kedua skenario `write/` menulis Single Website Settings, jadi hanya untuk OE atau
jendela gerbang (bukan oracle hidup di luar jendela). Butir 3-6 tidak menambah skenario: bukti uji DB/biner di bagian
"Antarmuka nyata" (`g4fixj_cint_check`, `g4fixj_backup_job`, `g4fixj_set_config`, `g4fixj_getpass`).

## Permintaan ke tahap lain

1. **ORCH (K-M5-63 c, path di luar owners lajur):** `crates/karat-doc/src/validate.rs:418` `cast_fieldtype` cabang
   `"Int" | "Check" => Value::Int(num::cint(value))` diganti `Value::Int(num::cint_checked(value)?)` (satu baris,
   fungsi sudah `FrappeResult`). Pemakainya `_sync_autoname_field` (`validate.rs:473`) dan perbandingan update sesudah
   submit (`docstatus.rs:231`, pesan "Not allowed to change ... from {old} to {new}" yang memuat nilai). Upstream
   `utils/data.py:cast_fieldtype` mengembalikan `cint(value)` apa adanya (int besar); kini Karat menulis
   `9223372036854775807` (sebelum G4-fix-j 0). Baris S-DOC-20 sudah menyebut sisa ini; sesudah hunk mendarat kalimat
   "Sisa yang belum fail-closed" dihapus. Lajur ini tidak menyentuh `validate.rs` karena owners.tsv baris komentar
   G4-fix-j: "Temuan sapuan di luar path ini diminta lewat ORCH".
   Juga di luar path lajur: `crates/karat-desk/src/www/settings.rs:cint_or` (cabang `Json::String`, nilai Website
   Settings Single) memakai `f64` saja, jadi teks bilangan bulat sah 310..4.300 digit tetap jatuh ke `default`
   (review G4 C15 menyebutnya bersama K-M5-63 c); usulan: `int(s)` lewat `karat_core::pystr::py_int_str`/
   `cint_str_big` (jenuh seperti `cint_str`) sebelum `float`, `default` hanya bila keduanya gagal. Pembungkus lain
   (`karat_core::meta::value_cint`, `system_settings.rs:cint`, `perm_admin.rs:cint`, `doctype_validate.rs:cint`,
   `boot::query::cint`) sudah memanggil `pystr::cint_str`/`cint` dan ikut jenuh.
2. **User/ORCH:** `docker stop youthful_noyce` sebelum gladi ulang G4 (bagian Lingkungan; perintah itu terlarang
   untuk lajur).
3. **S26b:** gabungkan baris bagian "Upstream map" di atas ke `docs/upstream-map.md` (S26a menyerahkan entri G4-fix-j
   ke S26b). Angka registri tidak berubah oleh lajur ini (tidak ada baris stub atau DEV baru/dihapus; S-WWW-13,
   S-DESK-09, S-DOC-20, dan DEV-57 hanya diubah teksnya), jadi `CLAUDE.md`/laporan tidak perlu menghitung ulang.
   `docs/m5/handoff-s22.md:189-191` (penanda `karat:backups:files_job`) kini riwayat; K-M5-65 b ("`started_ids`
   M6") sudah dikerjakan di M5 (K-M5-76 b), bila laporan menyebutnya.
4. **User/ORCH (pembersihan yang ditolak pemeriksa mode otomatis):** sesudah OE turun, perintah pembersihan lajur
   ini ditolak pemeriksa mode otomatis dan TIDAK diulang dengan cara lain, jadi sisa berikut perlu dihapus user/ORCH:
   `DROP DATABASE karat_m5g42; DROP DATABASE karat_m5g42_pristine; DROP USER 'karat_m5g42'@'%';` (MariaDB
   127.0.0.1:3320; user `@'10.0.2.1'` tidak ada), `rm -rf var/sites-karat_m5g42` (440 KB),
   `bash -c 'source scripts/harness.sh; flush_karat_redis karat_m5g42'`, `rm -rf target/wt-g4-fix-j-target`
   (21 GB), dan direktori scratch lajur di luar repo (±414 MB, biner debug salinan). Tidak ada proses lajur yang
   tersisa; OE `g4-fix-j` sudah turun dengan `--drop` (DB `karat_m5g42_oe` dan user-nya terhapus, slot OE dilepas).

## Lingkungan

- Port dan DB: Karat 19542 (serve + `karat worker`, `KARAT_JOBS_BACKEND=redis`), DB `karat_m5g42` + pristine
  `karat_m5g42_pristine`, `var/sites-karat_m5g42`, Redis 6320 prefix `karat_m5g42|`. OE `SANDBOX_STAGE=g4-fix-j`
  (container `karat-m5-g4-fix-j-oe-*` + `-redis` + `-worker`, HTTP 19792, Redis 19892, DB `karat_m5g42_oe`), slot OE
  `res-lock.sh hold` satu, penjaga detak lewat loop skrip scratch. Oracle hidup tidak disentuh (tidak ada dokumen
  `e2e-`/`research-m5-`); dua dokumen uji `KT Types` `g4fixj-cint-oe*` di OE dihapus lagi.
- Target cargo `target/wt-g4-fix-j-target` (21 GB, belum terhapus: Permintaan 4). Disk akhir (20 Des 2026 sesudah
  `ci.sh rust`): /home 31 GB bebas (76%), root 11 GB bebas (90% terpakai, di atas ambang 8 GB).
- Status pembersihan: OE turun (`oracle-sandbox.sh down --drop`), slot OE dilepas, loop detak dan proses Karat lajur
  berhenti; DB `karat_m5g42`/`karat_m5g42_pristine`, user-nya, `var/sites-karat_m5g42`, prefix Redis, dan target
  cargo masih ada karena perintah hapusnya ditolak pemeriksa mode otomatis (Permintaan 4).
- **Container sisa `youthful_noyce`** (image `karat-oracle:v16.63.1`, `--rm --network none`, generator korpus
  pengulangan sre dari scratch butir 1 yang macet di backtracking eksponensial Python, 100% satu inti CPU): klien
  `docker run`-nya sudah dihentikan (TaskStop tugas latar sendiri), tetapi container tetap hidup. `kill -INT` ke
  klien docker sebelumnya ditolak pemeriksa mode otomatis, dan `docker stop/kill/rm` ada di daftar perintah terlarang
  lajur, jadi lajur ini TIDAK bisa menghentikannya. **Perlu tindakan user/ORCH sebelum gladi ulang G4:
  `docker stop youthful_noyce`** (container `--rm`, terhapus sendiri). Tidak menyentuh DB, jaringan, atau berkas repo.
- Uji DB baru `crates/karat-cli/tests/g4fixj_backup_job.rs` mendorong lalu mengambil sendiri job `long` di prefix DB
  uji; jangan jalankan selagi `karat worker` melayani DB yang sama (CI tahap `rust` tidak menjalankan worker di
  `karat_citest`). Bila uji gagal di tengah, sisa kunci `<db>|karat:jobs:job:g4fixj-*` hilang dengan
  `flush_karat_redis <db>`.
- Perkiraan tambahan waktu `ci.sh full` dari lajur ini: tahap `rust` +20..30 dtk (korpus redirect desk 13,6 ->
  21,5 dtk; uji lipat huruf `pyre` ±4 dtk; 220 kasus markdown < 1 dtk; empat biner uji baru masing-masing ±3 dtk
  kompilasi/tautan, sebagian paralel; waktu jalan uji baru < 1 dtk); tahap difftest +±5 dtk (skenario baru 3,7 dtk,
  dua langkah `docinfo_comments` ±0,2 dtk). Total ±25..35 dtk.
- Korpus tidak deterministik: `markdown2_corpus.jsonl` baris 204 (autolink email acak) dan 12 baris `md5-` bergaram;
  `redirect_regex_corpus.jsonl` deterministik (benih tetap).

## Gelombang 5b (K-M5-82 d, K-M5-85, K-M5-86, K-M5-87)

Gelombang 5b memperbaiki butir pasca-gladi ulang G4 (K-M5-82 d) dan hasil verifikasi adversarial K-M5-83 yang
dirutekan ke lajur ini ([review-g4.md](review-g4.md) bagian 6.3-6.5: VW-1, VW-2, VW-3, VW-4, VW-5), sebelum gladi
ulang ke-2 (K-M5-82 a, K-M5-89). Port 19542 (proses kedua 19547), DB `karat_m5g42`; OE `SANDBOX_STAGE=g4-fix-j`,
`SANDBOX_DB=karat_m5g42_oe`, port 19792/19892/19992. Path pemilik: baris `G4-fix-j` di `docs/m5/owners.tsv`
(termasuk hunk K-M5-82 d dan K-M5-86). Lajur paralel gelombang 5b: G4-fix-h (harness dan CI) dan G4-fix-u (selesai,
`8b7f3f0`). Build dan uji di working tree utama (target cargo bersama `target/debug`, lewat `scripts/heavy.sh`).

Butir:

1. K-M5-82 d (E4): `validate.rs:cast_fieldtype` Int/Check `num::cint_checked(value)?`; `www/settings.rs:cint_or`
   mencoba int besar (jenuh) sebelum `float`; uji; kalimat "Sisa yang belum fail-closed" S-DOC-20.
2. VW-4 (K-M5-86): `cast.rs:cast` dan `load.rs:fix_numeric_types` Int/Check di luar i64 D-4 S-DOC-20; Property Setter
   Int di `karat-meta` `loader.rs`; uji `get_single_value`, `/api/resource`, `/api/v2/document`, `getdoc`,
   `frappe.client.get_value` (25 dan 400 digit D-4, 4.301 digit 0).
3. VW-1 (K-M5-85): grup tangkap di dalam lookaround pada pengulangan nullable min >= 1 tak terbatas: Unsupported (D-4
   S-WWW-13 saat simpan) atau tiru sre; famili korpus lookaround-capture-in-plus.
4. VW-2 (K-M5-85): quirk prefix charset CPython (`_compile_info`/`_get_charset_prefix`) untuk flag lokal `(?a:` dengan
   kategori negasi; famili korpus flag lokal.
5. VW-3 (K-M5-85): WARN `redirect.rs:warn_unevaluable` membedakan batas backtrack per path dari pola tak terkompilasi;
   doc comment; kalimat "Cakupan D-4" S-WWW-13.
6. VW-5 (K-M5-87): `set-config -p` dict berkunci non-str (tiru urutan Python atau fail-closed); DEV-57 diperluas.
7. Pemeriksaan akhir: `scripts/heavy.sh make check`, `scripts/heavy.sh scripts/ci.sh rust`,
   `KARAT_STUB_GATE=M5 stub_registry`; skenario baru/berubah lulus self-check OE dan OE vs Karat; pembersihan.

### Progres (gelombang 5b)

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka bagian gelombang 5b | selesai | `a6f0df8` |
| 3-4. VW-1, VW-2 (K-M5-85) di `pyre.rs` + famili korpus `g5b` (29.828 baris; korpus 71.467 baris) + posesif berhitung | selesai | `3e40f30` |
| 5. VW-3 (K-M5-85): `PyReError::Limit`, `RuleScope` (Rule/Matching/Path), teks WARN per jangkauan, baris S-WWW-13 | selesai | `69731a9` |
| 1-2. K-M5-82 d (`cast_fieldtype` `cint_checked`, `cint_or` int dulu) dan VW-4 (K-M5-86: `cast` `cint_sbool_checked`, `fix_numeric_types` `FrappeResult`), uji DB 5 pintu + Property Setter, baris S-DOC-20; `cargo fmt` atas `pyre.rs`/`redirect.rs` commit sebelumnya | selesai | `5dcfd51` |
| 6. VW-5 (K-M5-87): fail-closed dict berkunci non-str (kedalaman mana pun), surrogate tunggal, `\N{..}`; DEV-57 | selesai | `67469d6` |
| Registri, antarmuka, upstream map, lokasi S-WWW-13 | selesai | `a91718c` |
| 7. Pemeriksaan akhir (make check, ci.sh rust, stub gate M5), lingkungan, pembersihan | selesai (rm -rf dua direktori ditolak, lihat Lingkungan) | commit ini |

### Antarmuka nyata (gelombang 5b)

- `karat_core::pyre::PyReError::Limit(String)` (varian baru): batas eksekusi `fancy-regex` saat mencocokkan satu masukan
  (`pyre_regex.rs:runtime`, sebelumnya `Unsupported`). Pencocok `match` lengkap atas `PyReError` di luar karat-core:
  `karat-doc` `website_settings.rs` (D-4 bersama `Unsupported`) dan `karat-desk` `www/redirect.rs`.
- `karat_desk::www::redirect::RuleError { index, err, scope: RuleScope }`, `RuleScope::{Rule, Matching, Path}`;
  `warn_unevaluable(site, rule, err, scope, path)` dan `warn_message` (teks WARN per jangkauan; kunci dedup tanpa path).
- Pesan D-4 `pyre` baru (`Unsupported`): `EMPTY_MANDATORY` ("... (iterasi wajib kosong sre)") dan
  `LOCAL_TYPE_CHARSET` ("... (prefix charset _compile_info CPython)"); whitelist uji korpus `redirect.rs` memuat kuncinya.
- `karat_core::cast::cint_sbool_checked(Option<&str>) -> FrappeResult<i64>` (baru); `cast` Int/Check kini bisa D-4.
  `cint_sbool` (jenuh) tetap untuk `restore.rs`.
- `karat_doc::load::fix_numeric_types(&mut Document, &DocMeta) -> FrappeResult<()>` (dulu `()`); pemanggil
  `load.rs` (Single) dan `defaults.rs:make_new_doc` memakai `?`.
- `karat_doc::validate::cast_fieldtype` Int/Check D-4 di luar i64; `karat_desk::www::settings::cint_or` mencoba
  `int()` dulu (jenuh), `default` hanya bila `int()` dan `float()` gagal.
- `karat_cli::admin::literal::{NON_STR_KEY, LONE_SURROGATE, NAMED_ESCAPE}` (pesan `LiteralError::Unsupported` baru,
  `NotImplementedError` exit 1 lewat `config_cmd.rs`).

### Registri (gelombang 5b)

- S-WWW-13: lokasi + `crates/karat-core/src/pyre.rs:translate_with`; subset + posesif berhitung atomik per iterasi dan
  batas grup pengulangan tak terbatas yang bisa kosong; D-4 + VW-1 (iterasi wajib kosong) dan VW-2 (prefix charset);
  kalimat "Cakupan D-4" ditulis ulang (VW-3: jangkauan Rule/Matching/Path, batas backtrack bisa dipicu Guest pada pola
  sah tetapi hanya untuk path itu); bukti korpus 71.467 baris dan tiga uji. Kalimat K-M5-82 (g) E7 di `decisions.md`
  milik ORCH (sudah bertanda "(diperhalus K-M5-85)").
- S-DOC-20: lokasi + `crates/karat-core/src/cast.rs:cint_sbool_checked`; kalimat "Jalur yang mengembalikan..." dan
  "Sisa yang belum fail-closed" diganti: `cast_fieldtype`, `cast`, `fix_numeric_types` kini D-4, `cint_or` int dulu;
  residu Property Setter Int/Check di luar i64 (meta DocType D-4, radius seluruh DocType, pola K-M5-82 g).
- DEV-57: kunci non-str, surrogate tunggal, `\N{..}` fail-closed; berkas temp kosong upstream saat TypeError tidak
  ditiru.
- `KARAT_STUB_GATE=M5 cargo test -p karat-cli --test stub_registry`: 15/15 lulus (sesudah lokasi pyre.rs ditambahkan).

**Permintaan ke ORCH (gelombang 5b).** Penolakan saat simpan untuk Property Setter `property_type` Int/Check bernilai di
luar i64 (`crates/karat-doc/src/custom/property_setter.rs:validate`, di luar path lajur) supaya residu S-DOC-20 jalur
meta hanya bisa berasal dari data hasil migrasi (pola K-M5-82 g). Tanpa itu, System Manager yang menulis Property
Setter seperti itu lewat REST membuat semua request DocType sasaran 501 (tidak diam; pulih dengan menghapus Property
Setter itu: `on_trash` hanya `clear_cache`, tidak memuat meta sasaran).

### Upstream map (gelombang 5b)

| Karat | Upstream |
| --- | --- |
| `pyre.rs:Emit::check_empty_mandatory` (VW-1) | CPython 3.14 `Modules/_sre/sre_lib.h` `SRE_OP_MAX_UNTIL`/`SRE_OP_MIN_UNTIL` (iterasi wajib tanpa cek `last_ptr`); `fancy-regex` 0.21 `RepeatEpsilonGr/Ng` |
| `pyre.rs:leading_charset_quirk`, `charset_type_mismatch` (VW-2) | `Lib/re/_compiler.py:_compile_info`, `_get_charset_prefix`, `_compile_charset`; `Lib/re/_parser.py:_parse_sub` (faktor prefiks, cabang -> `IN`) |
| `pyre.rs` Repeat posesif min >= 2 `(?>..)` per iterasi | `sre_lib.h` `SRE_OP_POSSESSIVE_REPEAT` (`DO_JUMP0` sampai `SUCCESS`) |
| `redirect.rs:RuleScope`, `warn_unevaluable` (VW-3) | `frappe/website/path_resolver.py:resolve_redirect` |
| `validate.rs:cast_fieldtype` (K-M5-82 d) | `frappe/utils/data.py:cast_fieldtype`, `cint` |
| `www/settings.rs:cint_or` | `frappe/utils/data.py:cint(s, default)` |
| `cast.rs:cast`, `cint_sbool_checked` (VW-4) | `frappe/utils/data.py:cast`, `sbool`, `cint`; `frappe/database/database.py:get_single_value`, `get_values_from_single` |
| `load.rs:fix_numeric_types` (VW-4) | `frappe/model/document.py:Document._fix_numeric_types` |
| `karat-meta` `loader.rs` (Property Setter, tanpa perubahan kode) | `frappe/model/meta.py:Meta.apply_property_setters` |
| `literal.rs:Parser::dict`, `string_body` (VW-5) | `frappe/commands/utils.py:set_config` (`ast.literal_eval`), `frappe/installer.py:_update_config_file` |

Catatan S26b (calon laporan bug upstream CPython): prefix charset `_compile_info` dikompilasi dengan flag global
sementara kelasnya diturunkan dengan flag lokal, sehingga `re.search`/`re.sub` tidak konsisten dengan `re.match`.
Python 3.14.8 (image oracle): `re.match(r'(?a:\W)x', 'éx')` cocok, `re.search(r'(?a:\W)x', 'éx')` None dan
`re.sub(r'(?a:\W)x', '<>', 'éx')` = `'éx'`; sama untuk `(?a)(?u:\w)x` dan `(?a:\D)x` pada `'٣x'`.

### Lingkungan (gelombang 5b)

- Mulai 20 Des 2026 12.34 WIB. HEAD awal `8b7f3f0`. Sisa gelombang 5 (DB `karat_m5g42`, `var/sites-karat_m5g42`,
  `target/wt-g4-fix-j-target`, container `youthful_noyce`) sudah tidak ada saat mulai.
- Build dan uji di working tree utama lewat `scripts/heavy.sh`; probe pembanding (biner kecil di scratchpad yang
  memakai `karat-core` lewat path dependency) dibangun dengan `CARGO_TARGET_DIR=/mnt/01DBBA1D2B3C1F60/karat-g4fixj-probe`.
- Korpus dan probe Python: kontainer sekali pakai `docker run --rm --network none` image `karat-oracle:v16.63.1`
  (generator, `--entrypoint timeout ... -s KILL 900`) dan `karat-oracle:v16.63.1-v4` (fuzz/probe, `timeout -s KILL
  60/120` di dalam kontainer). Oracle hidup tidak disentuh. OE tidak dipakai: tidak ada skenario baru atau berubah; 31
  pola `source`/`target` di skenario redirect (`write/www/redirect_regex`, `write/website_settings/redirect_subset_g4fixj`)
  diperiksa dengan probe sesudah perubahan: hasil `check_redirect` tetap (tidak ada D-4 baru).
- DB `karat_m5g42` dibuat `scripts/karat-env.sh` (±13.10 WIB) untuk uji DB; `KARAT_DB_MAX_CONNECTIONS=4`.
- Pemeriksaan akhir atas `a91718c`: `scripts/heavy.sh make check` lulus (4 mnt 51 dtk; 2.069 uji lulus, 0 gagal, uji DB
  dilewati karena tanpa `KARAT_TEST_SITES`); `KARAT_CI_DB=karat_m5g42 KARAT_CI_SITES_DIR=var/sites-karat_m5g42
  KARAT_CI_SMOKE_PORT=19547 KARAT_CI_SMOKE_SITES=var/sites-karat_m5g42 KARAT_MILESTONE=M5 scripts/heavy.sh
  scripts/ci.sh rust` LULUS (580 dtk, `target/ci/20261220T062628Z`, uji DB jalan: 0 "tidak diset");
  `KARAT_STUB_GATE=M5 cargo test -p karat-cli --test stub_registry` 15/15.
- Perkiraan tambahan waktu `ci.sh full`: ±5 dtk. Uji lib karat-desk (memuat uji korpus regex, kini 71.467 baris, ±28 dtk
  debug) 28,8 dtk di run ini vs 22,9-27,3 dtk di tiga run `ci.sh rust` sebelumnya; uji DB baru (`g4fixj_single_int_db`
  2 uji, `g4fixj_cint_check` +1) di bawah 1 dtk; tahap rust berjalan paralel dengan e2e-oracle di `full`.
- Pembersihan: DB `karat_m5g42` dan user `karat_m5g42@'%'` di-DROP (user `@'10.0.2.1'` tidak ada); Redis
  `flush_karat_redis karat_m5g42` (14 kunci); tidak ada proses, slot `res-lock.sh`, worktree, atau OE yang tersisa.
  **Ditolak pemeriksa izin (menunggu user):** `rm -rf var/sites-karat_m5g42` (60 KB) dan `rm -rf
  /mnt/01DBBA1D2B3C1F60/karat-g4fixj-probe` (329 MB, target cargo probe); tidak dicari jalan lain.
