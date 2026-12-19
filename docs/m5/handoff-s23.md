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
| 1. Generator korpus `dateutil` dan korpus emas | selesai: 12.254 baris (6.758 `parse`, 5.495 `frappe`, 1 meta), deterministik (dua kali dibangkitkan, sha256 sama) | (commit ini) |
| 2. Port `dateutil.parser.parse` (`crates/karat-core/src/dateutil/`) dan uji korpus | selesai: 12.250 baris korpus sama persis (3 baris `getdate("")`/`between("")` butuh site, dilewati; cabang itu milik pemanggil) | (commit ini) |
| 3. Pemanggil `dateutil`: `cast.rs`, `dates.rs`, `dbutil.rs`, `loader.rs`, `validate.rs`, `format.rs`, `rule.rs`, `notification_log.rs` | belum | – |
| 4. Port `sqlparse.format` untuk `sanitize_column` dan korpus | belum | – |
| 5. Regex Python redirect (`redirect.rs`, `website_settings.rs:validate_redirects`) dan skenario `write/www/redirect_regex` | belum | – |
| 6. Baris S-META-09, S-QUERY-05, S-DOC-15, S-WWW-09 dihapus; skenario `between_non_ascii` dan `review_dnr_sanitize_column_upper` lulus | belum | – |
| 7. Handoff lengkap dan pembersihan | belum | – |
