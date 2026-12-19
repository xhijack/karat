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
| 1. S-WWW-13 regex redirect (K-M5-68) | kode, korpus, dan uji unit selesai (`c1f1dec`); skenario `write/website_settings/redirect_subset_g4fixj` dan teks S-WWW-13 ditulis (commit ini); OE self-check dan OE vs Karat menyusul | `c1f1dec`, (commit ini) |
| 2. Tautan inline dan gambar markdown2 (K-M5-63 a) | kode, korpus (220 kasus baru), uji unit, langkah `read/timeline/docinfo_comments`, dan teks S-DESK-09 (commit ini); OE menyusul | (commit ini) |
| 3. `cint` 310-4.300 digit D-4 S-DOC-20 (K-M5-63 c) | belum | |
| 4. G4C-1 penanda job backup (K-M5-76 b) | belum | |
| 5. G4C-2 `set-config -p` fail-closed, DEV-57 (K-M5-76 a) | belum | |
| 6. G4C-3, G4C-4, komentar `config_cmd.rs` (K-M5-76) | belum | |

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

## Registri

(diisi per butir)

## Upstream map

`docs/upstream-map.md` milik S26 (K-M5-79); entri untuk digabung S26a/S26b diisi per butir.

## Skenario untuk gladi ulang G4

(diisi per butir)

## Permintaan ke tahap lain

(diisi bila ada)

## Lingkungan

(diisi selama tahap)
