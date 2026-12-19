# Serah terima M5 tahap S23 (gelombang 4): `dateutil`, `sqlparse.format`, regex Python redirect (U3)

S23 mem-port empat pengecualian biaya bernama ber-"Dihapus di" M5 yang disetujui Gate 2 dan dipertahankan user
(K-M5-39; [plan.md](plan.md) bagian 1 U3, bagian 3.2 S23): keluarga `dateutil` (S-META-09, S-QUERY-05, S-DOC-15),
`sqlparse.format` untuk `sanitize_column` Document Naming Rule (bagian S-META-09), dan regex Python redirect (S-WWW-09,
serta S-HTTP-24 (d) `validate_redirects`, permintaan handoff-s09 bagian 1). Port 19323 (proses kedua 19423), DB
`karat_m5s23`, OE `SANDBOX_STAGE=s23` 19723/19823/19923 (DB OE `karat_m5s23_oe`). Korpus emas dibangkitkan di container
sekali pakai dari image oracle terpatok (`docker run --rm --network none`), bukan di oracle hidup.

Versi pustaka di image `karat-oracle:v16.63.1` (diperiksa 19 Des 2026): python-dateutil 2.9.0.post0, sqlparse 0.6.0,
Python 3.14.8; `time.tzname` = `('UTC', 'UTC')` dan container oracle hidup tanpa `TZ` (proses Python berjalan di UTC).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff | selesai | `254d02d` |
| 1. Generator korpus `dateutil` dan korpus emas | selesai: 12.449 baris (6.848 `parse`, 5.600 `frappe`, 1 meta; termasuk kuirk `fromisoformat` CPython 3.14, offset raksasa/pecahan detik, pemisah non-ASCII, `parse_timedelta`), deterministik (dua kali dibangkitkan, sha256 sama) | `7fe5f6b`, `66ba740` |
| 2. Port `dateutil.parser.parse` (`crates/karat-core/src/dateutil/`) dan uji korpus | selesai: 12.445 baris korpus sama persis (3 baris `getdate("")`/`between("")` butuh site, dilewati; cabang itu milik pemanggil); offset zona dalam mikrodetik, `utcoffset`/`str` CPython | `7fe5f6b`, `66ba740` |
| 3. Pemanggil `dateutil`: `cast.rs`, `dates.rs`, `dbutil.rs`, `loader.rs`, `validate.rs`, `format.rs`, `rule.rs`, `notification_log.rs` | selesai: baris S-QUERY-05 dan S-DOC-15 dihapus, S-META-09 tinggal bagian `sqlparse`; baris baru S-DOC-22 (offset pecahan detik, D-4); `cast_oracle` 500 kasus tanpa D-4, `format_oracle` D-4 0; `KARAT_STUB_GATE=M4` aturan 7 menunggu penanda "baris dihapus" ADR 0003 oleh S24 (bagian Registri) | `66ba740` |
| 4. Port `sqlparse.format` untuk `sanitize_column` dan korpus | selesai: port utuh sqlparse 0.6.0 (`crates/karat-core/src/sqlparse.rs`: lexer `SQL_REGEX` + 803 kata kunci, `StatementSplitter`, seluruh 25 langkah `grouping.group` beserta batas kedalaman/token, `StripCommentsFilter`, `SerializerUnicode`) tanpa D-4; korpus 4.131 kasus (pohon token, `format`, `_sanitize_column` mariadb; 221 kasus tetap + 4.000 acak ber-seed `0x5A1C0723` (3.908 unik) + 2 batas; deterministik) sama persis; `naming/rule.rs:sanitize_column` memanggilnya, baris S-META-09 dihapus | `2d166a1` |
| 5. Regex Python redirect (`redirect.rs`, `website_settings.rs:validate_redirects`) dan skenario `write/www/redirect_regex` | selesai: `karat_core::pyre` (port `re/_parser.py` tokenizer/`parse`/`parse_template`, lebar `getwidth` dan cek look-behind `_compiler.py:_compile`, teks galat `PatternError` persis, `re.error` dibedakan dari OverflowError/ValueError/IndexError) lalu terjemahan ke `fancy-regex` (`$` Python = `(?=\n?\z)`, kelas `\d\w\s` Unicode `str.isdecimal`/`isalnum`/`isspace`, `re.match` berjangkar awal, `re.sub` dengan aturan `must_advance` sre); korpus 17.680 kasus (pola tetap + 2.000 potongan acak + 2.500 pola terbentuk acak ber-seed `0x5E230909`, kecocokan, `sub`, galat template, baris `validate_redirects`; deterministik) sama persis termasuk kelas pengecualian, 436 kasus D-4 baris baru S-WWW-13. Temuan saat menulis skenario (probe image oracle): `(?P<nama>..)`/`\g<nama>` lolos `validate_redirects` lalu `<nama>` dibuang `sanitize_html` (`_sanitize_content` sesudah `validate`), jadi pola tersimpan rusak dan setiap request yang melewatinya menulis Error Log "Broken Redirect: <pola>" lalu lanjut; ditiru beserta cache Redis `website_redirects[path]` (kelas ExcType baru `PatternError`). Skenario `write/www/redirect_regex` (33 langkah): self-check OE 33 PASS, OE vs Karat pribadi 33 PASS | `dd4c576`, `419df10` |
| 6. Baris S-META-09, S-QUERY-05, S-DOC-15, S-WWW-09 dihapus; skenario `between_non_ascii` dan `review_dnr_sanitize_column_upper` lulus | selesai: S-QUERY-05, S-DOC-15 (`66ba740`), S-META-09 (`2d166a1`), S-WWW-09 (`dd4c576`, sisa eksotis di baris baru S-WWW-13) dihapus. OE vs Karat pribadi (biner HEAD kerja, 19 Des): `read/filter_shape/between_non_ascii` LULUS, `write/naming/review_dnr_sanitize_column_upper` LULUS, juga `review_dnr_sanitize_column`, `review_iso_basic_time`, `write/www/redirect_regex`; regresi `--milestone M5 --only read/ --only write/{validate,naming,lifecycle,www,api,client}/` 395 skenario: 385 lulus, 10 gagal, semuanya artefak OE (tanpa nginx, `socketio_port` 19923, kedalaman rekursi gunicorn OE; rincian bagian 3) | `66ba740`, `2d166a1`, `dd4c576`, `419df10` |
| 7. Handoff lengkap dan pembersihan | selesai: bagian 1-3, Registri, Notice, Upstream map, Ukuran (produksi > 2x perkiraan, K-M5-58), Lingkungan; pembersihan proses, OE, DB, Redis, berkas site, dan biner scratch | (commit ini) |

## 1. Antarmuka nyata

| Item | Lokasi | Catatan |
| --- | --- | --- |
| `pub mod dateutil` (`data`, `iso`); `dateutil::parse(timestr, &ParseEnv, dayfirst) -> Result<Parsed, DateutilError>`, `Parsed` (`utcoffset`, `py_str`), `TzInfo`, `ParseEnv::{at, from_clock, process}`, `DateutilError::{message, is_parser_error, to_frappe}`, `timedelta_repr`, `format_offset` | `crates/karat-core/src/dateutil/mod.rs` | `dateutil.parser.parse` 2.9.0.post0 (`_timelex`, `_ymd`, `_parse`, `_build_naive`, `_build_tzaware`; `tzinfos` tidak dipakai Frappe). `ParseEnv` = `datetime.now()` bawaan untuk tanggal yang tidak lengkap |
| `dateutil::data::{getdate, get_datetime, get_timedelta, to_timedelta, get_time, parse_timedelta, convert_type_for_between_filters, is_invalid_date_string, invalid_date_error}` | `crates/karat-core/src/dateutil/data.rs` | padanan `frappe/utils/data.py` (fast path `fromisoformat` lalu `parser.parse`; pesan `<strong>…</strong> is not a valid date string.`) |
| `dateutil::iso::{date_fromisoformat, time_fromisoformat, datetime_fromisoformat, datetime_fromisoformat_us, offset_floor_seconds, PyTime}` | `crates/karat-core/src/dateutil/iso.rs` | `datetime.*.fromisoformat` CPython 3.14 (`_datetimemodule.c`), termasuk kuirk yang terekam korpus |
| `karat_core::cast::cast(fieldtype, &Value, &ParseEnv) -> FrappeResult<Value>` (dulu `Result<_, CastUnsupported>`; `CastUnsupported` dihapus) | `crates/karat-core/src/cast.rs`, re-export `crates/karat-meta/src/cast.rs` | pemanggil: `karat-db` `dates.rs`/`dbutil.rs`, `karat-meta` `loader.rs` |
| `pub mod sqlparse`; `sqlparse::format(sql) -> Result<String, SqlParseError>` (`strip_comments=True, keyword_case="lower"`), `sqlparse::sanitize_column(column) -> FrappeResult<String>` | `crates/karat-core/src/sqlparse.rs` | port utuh sqlparse 0.6.0 (lexer `SQL_REGEX` + `KEYWORDS*`, `StatementSplitter`, 25 langkah `grouping.group` beserta `MAX_GROUPING_DEPTH`/`MAX_GROUPING_TOKENS`, `StripCommentsFilter`, `KeywordCaseFilter`, `SerializerUnicode`) dan `frappe/database/database.py:_sanitize_column` cabang mariadb; dipakai `crates/karat-doc/src/naming/rule.rs:sanitize_column` |
| `pub mod pyre`; `pyre::compile(pattern) -> Result<Pattern, PyReError>`, `Pattern { groups, groupindex, .. }` + `parse_template(repl) -> Result<Vec<TItem>, PyReError>` + `translate() -> Result<String, PyReError>`, `TItem::{Lit, Group}`, `PyReError::{Pattern, Raise, Unsupported}`, `redirect_pattern(source)`, `check_redirect(&source, &target)`, `MAX_DEPTH` | `crates/karat-core/src/pyre.rs` | `Pattern` = `re.PatternError` (satu-satunya yang ditangkap `except re.error`), `Raise` = pengecualian lain (`str(e)`), `Unsupported` = D-4 S-WWW-13 |
| `ExcType::{ParserError, DecimalException, InvalidOperation, PatternError}` | `crates/karat-core/src/error.rs` | modul `dateutil.parser._parser`, `decimal`, `re` (MRO diperiksa di image oracle) |
| `www::redirect::{PyRegex::{new, is_match, sub}, RedirectRule, Matched::location_with_query, Resolved { matched, broken }, match_rules, resolve_redirect}` | `crates/karat-desk/src/www/redirect.rs` | `re.match` berjangkar di 0, `re.sub` dengan `must_advance` sre; `Broken Redirect` lewat `karat_doc::error_log::log_error`; cache Redis `website_redirects[path or "/"]` (JSON dict atau `false`, dibuang `clear_site_cache` saat simpan Website Settings) |
| `website_settings.rs:validate_redirects(ctx, st)` | `crates/karat-doc/src/website_settings.rs` | "Invalid redirect regex in row #<idx>: <str(e)>" (417); `simple_pattern` dibuang |

Dependency: tidak ada yang baru. `fancy-regex` 0.21 (`crates/karat-desk/Cargo.toml`, K-M5-54) **dipakai**
`redirect.rs`, jadi tetap.

## 2. Cara uji

```text
export PATH=$HOME/.cargo/bin:$PATH
scripts/heavy.sh cargo test -p karat-core --lib dateutil sqlparse pyre      # korpus dateutil 12.445, sqlparse 4.131
scripts/heavy.sh cargo test -p karat-desk --lib www::redirect               # korpus regex 17.680 (±12 dtk debug)
scripts/heavy.sh cargo test -p karat-doc --lib naming::rule website_settings
KARAT_TEST_SITES=$PWD/var/sites-<db> KARAT_DB_MAX_CONNECTIONS=4 scripts/heavy.sh cargo test -p karat-meta --test cast_oracle
KARAT_TEST_SITES=$PWD/var/sites-<db> KARAT_DB_MAX_CONNECTIONS=4 scripts/heavy.sh cargo test -p karat-doc --test format_oracle --test d4_paths
```

Bangkitkan ulang korpus (container sekali pakai dari image terpatok, tanpa jaringan; tidak menyentuh oracle hidup):

```text
for g in dateutil:crates/karat-core sqlparse:crates/karat-core redirect_regex:crates/karat-desk; do
  docker run --rm --network none -i -w /home/frappe/frappe-bench/sites --entrypoint ../env/bin/python \
    karat-oracle:v16.63.1 -I - < oracle/scripts/gen_${g%%:*}_corpus.py > ${g#*:}/tests/data/${g%%:*}_corpus.jsonl
done
sha256sum crates/karat-core/tests/data/{dateutil,sqlparse}_corpus.jsonl crates/karat-desk/tests/data/redirect_regex_corpus.jsonl
# fa972406…3b3f (dateutil), 12c8bf47…f049 (sqlparse), 2372a7a3…a1bd (redirect_regex); dua kali dibangkitkan, sama
```

Uji yang menjaga D-4 tetap sempit: `korpus_regex_python_sama_dengan_oracle` gagal bila ada baris korpus di luar subset
dengan alasan di luar daftar (IGNORECASE, `\N{`, non-ASCII, bersarang, bisa kosong, error building NFA) dan
membandingkan kelas pengecualian (`re.error` lawan lainnya); `aturan_rusak_dicatat_lalu_dilewati` (Broken Redirect,
aturan pertama, OverflowError, galat template); `cache_website_redirects_bolak_balik`.

## 3. Skenario

| Skenario | Isolasi | Hasil (19 Des 2026) |
| --- | --- | --- |
| `write/www/redirect_regex` (baru, M5, 33 langkah) | `reset` | self-check OE 33 PASS; OE vs Karat pribadi 33 PASS (2 Error Log "Broken Redirect" di kedua sisi, permintaan ketiga dari cache) |
| `read/filter_shape/between_non_ascii` (M5) | - | OE vs Karat LULUS |
| `write/naming/review_dnr_sanitize_column_upper` (M5) | `reset` | OE vs Karat LULUS |
| `write/naming/review_dnr_sanitize_column`, `write/lifecycle/review_iso_basic_time`, `www/redirects` | - / `reset` | dua pertama LULUS; `www/redirects` langkah 1-5 gagal karena OE tanpa nginx (rewrite `/desk/`, `.html`, `index.html`, slash `/api`, lalu cookie Guest yang sudah terpasang di langkah sebelumnya); di jendela gerbang (oracle hidup ber-nginx) skenario ini lulus seperti biasa |

Regresi OE vs Karat (`--milestone M5 --only read/ --only write/{validate,naming,lifecycle,www,api,client}/`, biner
HEAD kerja, 6 menit): 395 skenario, 385 lulus, 10 gagal; langkah 4.163 PASS, 71 FAIL, 49 DEV. Kesepuluh gagal adalah
artefak OE, bukan S23: tanpa nginx (`read/file/{node_modules,private_serve,traversal}`, `read/rest_v{1,2}/routing`,
`read/backups/route_admin_missing`), `window.socketio_port = 19923` OE lawan 9000 Karat (`read/search/search_link_query`
langkah 11-13, `write/www/login_footer_topbar` langkah 2), dan kedalaman rekursi gunicorn OE yang lebih dangkal
(`write/validate/review_email_recursion{,_paths}`: oracle OE RecursionError pada n yang di oracle hidup lolos).

**Jendela G4** (skenario menulis, tidak pernah ke oracle hidup di luar jendela): jalankan
`write/www/redirect_regex`, `write/naming/review_dnr_sanitize_column_upper`, dan `read/filter_shape/between_non_ascii`
bersama suite penuh (`KARAT_MILESTONE=M5 scripts/ci.sh full`), atau terpisah di dalam jendela:
`scripts/difftest.sh` dengan `ARGS="--milestone M5 --only-exact write/www/redirect_regex --only-exact
write/naming/review_dnr_sanitize_column_upper --only-exact read/filter_shape/between_non_ascii"`. Perkiraan ±1 menit
(ketiganya ±9 dtk per sisi ditambah dua reset). `redirect_regex` menulis Error Log MyISAM (aturan dbdiff DEV-37) dan
memulihkan `route_redirects` ke kosong di langkah terakhir; cache `website_redirects` oracle ikut dibuang
`clear_cache` saat langkah pemulihan.

## Registri

- Dihapus dari `docs/stubs.md`: **S-QUERY-05**, **S-DOC-15** (`66ba740`), **S-META-09** (`2d166a1`), **S-WWW-09**
  (`dd4c576`). Baris baru (ID dialokasikan S23, mohon dikonfirmasi ORCH): **S-DOC-22** (`validate.rs:py_datetime`,
  offset zona berpecahan detik, D-4, `66ba740`) dan **S-WWW-13** (regex Python redirect di luar subset `pyre`/
  `fancy-regex`, D-4, "Dihapus di" M7 hardening `SPEC.md:577`; `dd4c576`, teks diperbarui `419df10`). Jumlah baris
  registri sekarang 66 (`CLAUDE.md` masih menyebut 67; G4).
- **S24** (pemilik ADR 0003 dan `stub_registry`): beri tanda "baris dihapus" untuk S-META-09, S-QUERY-05, S-DOC-15, dan
  S-WWW-09 di kedua tabel ADR 0003 ("Pengecualian biaya bernama" dan "Registri yang bertahan melewati M4").
  `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` saat ini gagal aturan 7 tepat untuk keempat ID itu.
- **G4** (baris multi-tahap): S-HTTP-24 bagian (d) (`route_redirects` di luar subset `simple_pattern`, "Dihapus di" M5)
  kini di-port; hapus bagian (d) dari teks dan kolom "Dihapus di" S-HTTP-24 (sisa eksotis di S-WWW-13); tanpa itu
  gerbang `KARAT_STUB_GATE=M5` akan menolak baris ini. Lokasi `website_settings.rs` tetap (penanda `STUB S-HTTP-24`
  `home_page` masih ada). S-DOC-12 menyebut "`datetime` ber-zona di sana menjadi D-4 S-DOC-15": ganti menjadi S-DOC-22
  (hanya offset berpecahan detik yang tersisa).
- **ORCH** (`docs/deps.md`): baris `fancy-regex` menyebut "dipakai S23 untuk S-WWW-09"; kini dipakai
  `crates/karat-desk/src/www/redirect.rs` (port S-WWW-09, sisa D-4 S-WWW-13).
- Komentar skenario milik tahap lain yang masih menyebut ID lama: `scenarios/write/lifecycle/review_iso_basic_time.yaml`
  baris 7 (S-DOC-15) dan `scenarios/write/naming/review_dnr_sanitize_column.yaml` (S-META-09); keduanya lulus OE vs
  Karat, hanya teks komentar.
- Tidak ada DEV baru. Temuan upstream yang ditiru (bukan deviasi): `(?P<nama>..)` di `route_redirects` lolos
  `validate_redirects` lalu dirusak `sanitize_html` sebelum disimpan, sehingga setiap request yang melewati aturan itu
  menulis Error Log "Broken Redirect" (sekali per path karena cache). Ini perilaku upstream yang terlihat dari luar;
  calon laporan bug ke Frappe (ORCH/user).

## Notice

Untuk diterapkan G4 di `THIRD_PARTY_NOTICES.md` (menggantikan kalimat "python-dateutil dan sqlparse masih menunggu
S23", baris ±608). Teks disalin dari `*.dist-info` di image `karat-oracle:v16.63.1`.

1. Bagian baru **python-dateutil 2.9.0.post0** (`crates/karat-core/src/dateutil/`; port `dateutil/parser/_parser.py`
   dan `isoparser` yang dipakai, ditulis ulang dalam Rust): salin utuh
   `python_dateutil-2.9.0.post0.dist-info/LICENSE` (lisensi ganda: Apache-2.0 untuk kontribusi sesudah 2017-12-01,
   "Copyright 2017- Paul Ganssle" dan "Copyright 2017- dateutil contributors (see AUTHORS file)"; BSD-3-Clause
   "Copyright (c) 2003-2011 - Gustavo Niemeyer", "2012-2014 - Tomi Pieviläinen", "2014-2016 - Yaron de Leeuw",
   "2015- - Paul Ganssle", "2015- - dateutil contributors", dengan kalimat penutup "The above BSD License Applies to
   all code, even that also covered by Apache 2.0."). Ambil dengan
   `docker run --rm --network none --entrypoint cat karat-oracle:v16.63.1
   /home/frappe/frappe-bench/env/lib/python3.14/site-packages/python_dateutil-2.9.0.post0.dist-info/LICENSE`.
   Ringkasan perubahan (Apache-2.0 butir 4b): parser ditulis ulang dalam Rust, hanya keluaran dan teks galat yang
   dipertahankan.
2. Bagian baru **sqlparse 0.6.0** (`crates/karat-core/src/sqlparse.rs`; port lexer `keywords.py`/`lexer.py`,
   `engine/`, `filters/`, `sql.py`): salin utuh `sqlparse-0.6.0.dist-info/licenses/LICENSE` (BSD-3-Clause, "Copyright
   (c) 2016, Andi Albrecht"). Berkas `AUTHORS` sqlparse menyatakan lexer dan mekanisme filternya berasal dari Pygments
   (Georg Brandl); usul G4 ikut menyalin `pygments-2.21.0.dist-info/licenses/LICENSE` (BSD-2-Clause, "Copyright (c)
   2006-2022 by the respective authors (see AUTHORS file)") dari image yang sama sebagai atribusi asal.
3. Bagian **CPython (Python 3.14.8)** yang sudah ada: tambah butir "tambahan gelombang 4 M5 (S23)": `re/_parser.py`
   (`Tokenizer`, `parse`, `parse_template`, teks `PatternError`), `re/_compiler.py:_compile` (cek look-behind),
   `re/_constants.py` (`MAXREPEAT`, `MAXGROUPS`) di `crates/karat-core/src/pyre.rs`, dan `datetime.date/time/datetime.
   fromisoformat` (`Modules/_datetimemodule.c`) di `crates/karat-core/src/dateutil/iso.rs`. Lisensi PSF sudah disalin
   di bagian itu.

## Upstream map

| Upstream (v16.63.1 / pustaka di image oracle) | Karat |
| --- | --- |
| `dateutil/parser/_parser.py` (`_timelex.split`, `parser._parse`, `_ymd.resolve_ymd`, `_build_naive`, `_build_tzaware`, `_parse_hms`, `_parse_min_sec`, `_assign_hms`, `_could_be_tzname`, `parserinfo`) | `karat_core::dateutil::{lex, num, parser, mod}` |
| `frappe/utils/data.py:getdate`, `get_datetime`, `get_timedelta`, `to_timedelta`, `get_time`, `parse_timedelta`, `convert_type_for_between_filters` | `karat_core::dateutil::data` |
| CPython `datetime.date/time/datetime.fromisoformat` | `karat_core::dateutil::iso` |
| `frappe/model/base_document.py:cast`, `frappe/utils/data.py:cast` | `karat_core::cast::cast` (`karat_meta::cast`) |
| `frappe/database/query.py` between (`convert_type_for_between_filters`) | `karat_db::query::dates` |
| `frappe/model/naming.py:_format_autoname`/`format_autoname` (tanggal), `frappe/model/document.py:_validate_*` (Date/Datetime/Time) | `karat_doc::{format, validate}` |
| `sqlparse.format`, `sqlparse/lexer.py:Lexer.get_tokens`, `keywords.py:SQL_REGEX`/`KEYWORDS*`, `engine/statement_splitter.py`, `engine/grouping.py:group`, `filters/others.py:StripCommentsFilter`, `filters/tokens.py:KeywordCaseFilter`, `filters/output.py`/`SerializerUnicode` | `karat_core::sqlparse` |
| `frappe/database/database.py:Database._sanitize_column` (mariadb) | `karat_core::sqlparse::sanitize_column`, `karat_doc::naming::rule::sanitize_column` |
| CPython `re/_parser.py:parse`, `_parse_sub`, `_parse`, `_escape`, `_class_escape`, `parse_template`, `SubPattern.getwidth`, `fix_flags`; `re/_compiler.py:_compile` (look-behind) | `karat_core::pyre` |
| `frappe/website/path_resolver.py:resolve_redirect` (cache `website_redirects`, `except re.error` + `log_error("Broken Redirect: ...")`) | `karat_desk::www::redirect::{resolve_redirect, match_rules, PyRegex}` |
| `frappe/website/doctype/website_settings/website_settings.py:WebsiteSettings.validate_redirects` | `karat_doc::website_settings::validate_redirects`, `karat_core::pyre::check_redirect` |

## Ukuran

| Bagian | Produksi (baris berkas, termasuk dokumen) | Produksi (kode saja, tanpa kosong/komentar) | Uji (baris) |
| --- | --- | --- | --- |
| `dateutil/` (`data` 343, `iso` 357, `lex` 147, `mod` 239, `num` 370, `parser` 968) | 2.424 | 2.055 | 572 (`tests.rs` 299 + modul uji 273) |
| `sqlparse.rs` (termasuk ±106 baris tabel kata kunci) | 2.104 | 1.878 | 147 |
| `pyre.rs` | 1.491 | 1.346 | 86 |
| `redirect.rs` (186 -> 349 baris, 163 -> 285 kode) | +163 | +122 | +242 (korpus, Broken Redirect, cache, sre) |
| Pemanggil `dateutil`/`sqlparse` (`cast`, `dates`, `dbutil`, `loader`, `validate`, `format`, `rule`, `notification_log`, `widgets`, `website_settings`, `error.rs`) | +±490 / -±1.200 (cabang D-4 lama dibuang) | - | ±160 |
| **Total** | **±6.700 kotor (±5.500 bersih)** | **±5.750 kotor** | **±1.210** |
| Data dan generator | korpus 12.449 + 4.132 + 17.681 baris JSONL; generator 567 + 220 + 187 baris Python; skenario 253 baris | | |

Perkiraan plan bagian 8 untuk S23: 1.700-2.800 produksi, 800-1.200 uji. **Produksi melampaui 2x batas atas**
(±6.700 kotor = 2,4x; ±5.500 bersih = 1,96x; kode saja ±5.750 = 2,05x), jadi menurut aturan tahap ORCH membawa U3
kembali ke user (K-M5-58: catatan > 1,5x wajib). Di bawah 3x batas atas (8.400), jadi bukan syarat berhenti CLAUDE.md.
Sebab utama: port sqlparse harus utuh (25 langkah grouping dengan batas kedalaman/token yang memengaruhi teks
`sanitize_column`; subset kecil tidak lulus korpus), dateutil butuh seluruh `_parse` beserta `fromisoformat` CPython
3.14, dan regex butuh parser `re` lengkap supaya teks galat `validate_redirects` sama persis. Uji di dalam perkiraan.

## Lingkungan

- DB pribadi `karat_m5s23` (`var/sites-karat_m5s23`), Karat `karat serve` 127.0.0.1:19323 + `karat worker`
  (`KARAT_JOBS_BACKEND=redis`, biner salinan di scratch). OE `SANDBOX_STAGE=s23` 19723/19823/19923, DB
  `karat_m5s23_oe`, pristine `karat_m5s23_pristine` (manifest `pristine-v5.sums` cocok), slot `oe` 2 dipegang `serve`
  dan dilepas `down --drop` (±12 menit, 19 Des 15.54-16.06 WIB). Oracle hidup tidak ditulis: hanya baca counter di akhir
  (tabSeries `''` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7; DNR `kt-rule-naming`/`kt4-dnr-*` 0; Dashboard Settings 0;
  Error Log "Broken Redirect" 0). Korpus dibangkitkan di container `--rm --network none`.
- Pemeriksaan akhir (tree kerja bersama, berisi WIP S22 yang belum di-commit: `crates/karat-cli/src/admin/`,
  `crates/karat-cli/src/lib.rs`, `crates/karat-cli/tests/admin.rs`, `crates/karat-desk/src/backups.rs`):
  `cargo fmt --all --check` hijau; `cargo clippy --workspace --exclude karat-cli --all-targets -D warnings` dan
  `-p karat-cli --lib --bins --test stub_registry --test deps_registry` hijau (clippy penuh gagal hanya karena
  `crates/karat-cli/tests/admin.rs` S22: `karat_db::Site` tidak ada); `cargo deny check` ok; `cargo test --workspace
  --exclude karat-cli --no-fail-fast` 1.924 lulus, 1 gagal (`karat-db schema::ddl::tests::tidak_ada_ddl_di_luar_sql_ddl`
  karena `karat-cli/src/admin/drop_site.rs:103` S22); `karat-cli` `--lib`, `deps_registry`, `todo_registry` hijau,
  `oracle_methods` gagal (registrasi `admin` S22 di `lib.rs:registry`), `stub_registry` gagal hanya karena penanda
  S22 (`admin/version.rs` S-BOOT-19, `admin/backups_page.rs` S-JOB-03); dengan `KARAT_STUB_GATE=M4` ditambah aturan 7
  untuk empat ID yang dihapus S23 (menunggu S24). `make check` (`scripts/heavy.sh`) berhenti di `karat-cli --test
  oracle_methods` (S22) sesudah fmt dan clippy lulus.
- Pembersihan: proses `karat serve`/`worker`/heartbeat S23 dihentikan; `oracle-sandbox.sh down --drop` (DB
  `karat_m5s23_oe` dan user-nya, `target/oe/s23`, slot dilepas); DROP DATABASE `karat_m5s23_pristine` dan
  `karat_m5s23`, DROP USER `karat_m5s23` (`@'%'`, `@'10.0.2.1'`), dicek kosong di `mysql.user`;
  `flush_karat_redis karat_m5s23` (26 kunci); biner salinan scratch dihapus; port 19323/19723/19823/19923 bebas, slot
  `oe` S23 bebas, container `*s23*` 0. **Ditolak pemeriksa izin**: `rm -rf var/sites-karat_m5s23` (60 KB, config site
  untuk DB dan user yang sudah di-DROP; `var/` di-gitignore); tidak dicari jalan pintas, mohon ORCH/gerbang
  menghapusnya. Tidak ada worktree atau direktori target khusus S23 (build di `target/debug` bersama).
