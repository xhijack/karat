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
| 5. Regex Python redirect (`redirect.rs`, `website_settings.rs:validate_redirects`) dan skenario `write/www/redirect_regex` | kode selesai: `karat_core::pyre` (port `re/_parser.py` tokenizer/`parse`/`parse_template`, lebar `getwidth` dan cek look-behind `_compiler.py:_compile`, teks galat `PatternError` persis) lalu terjemahan ke `fancy-regex` (`$` Python = `(?=\n?\z)`, kelas `\d\w\s` Unicode `str.isdecimal`/`isalnum`/`isspace`, `re.match` berjangkar awal, `re.sub` dengan aturan `must_advance` sre); korpus 17.680 kasus (pola tetap + 2.000 potongan acak + 2.500 pola terbentuk acak ber-seed `0x5E230909`, kecocokan, `sub`, galat template, baris `validate_redirects`; deterministik) sama persis, 436 kasus D-4 baris baru S-WWW-13; skenario belum | (commit ini) |
| 6. Baris S-META-09, S-QUERY-05, S-DOC-15, S-WWW-09 dihapus; skenario `between_non_ascii` dan `review_dnr_sanitize_column_upper` lulus | sebagian: S-QUERY-05, S-DOC-15 (`66ba740`), S-META-09 (`2d166a1`), dan S-WWW-09 (commit ini, diganti baris sisa S-WWW-13) dihapus; run skenario belum | `66ba740`, `2d166a1`, (commit ini) |
| 7. Handoff lengkap dan pembersihan | belum | – |
