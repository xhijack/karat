# Serah terima M5 tahap G1-fix (gelombang 2): perbaikan temuan G1 keamanan dan paritas

G1-fix mengerjakan sisa temuan review G1 kelas keamanan dan paritas (M5-D20, K-M5-21; [review-g1.md](review-g1.md)
bagian 2-4, [review-g0.md](review-g0.md) R0A-2), paralel dengan gelombang 2. Port 19511 (proses kedua 19516; OE
19791/19891/19991), DB `karat_m5g1f`. Path pemilik: baris `G1-fix` di `docs/m5/owners.tsv`.

Butir (urut prioritas):

1. K-M5-6 R0A-2 [keamanan]: filter, `order_by`, `group_by`, dan agregat atas field ber-mask untuk user tanpa hak
   unmask tidak memulihkan nilai; DEV-45 diperluas.
2. G1D-1 [keamanan kebijakan password]: tabel casing Unicode CPython oracle untuk `karat-zxcvbn` (K-M5-27).
3. G1D-2 (batas orjson <= 2^64-1) dan G1D-3 (repr float terpendek half-even, satu implementasi di `karat-core`).
4. Verifikasi OE `find_by_credentials` (strip()/lower() Python vs trim/to_lowercase Rust, U+001C-U+001F).
5. Berkas keterangan lisensi data `crates/karat-zxcvbn/data/` (K-M5-18).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `b00ed50` |
| 1a. K-M5-6 kode: field ber-mask di filter/`or_filters`/ORDER BY/GROUP BY ditolak di `perm::check_field` (`for_filtering`, teks field permlevel tak terbaca), alias ORDER BY/GROUP BY atas kolom ber-mask (`order.rs:masked_alias_guard`, juga nama tanpa tabel yang sama dengan alias, tanpa beda huruf besar/kecil), argumen fungsi/operator ber-mask (`FieldCx::check_function_field`); uji unit `order::tests::field_bermask_di_filter_order_group_k_m5_6` dan `perm::tests::field_bermask_ditolak_hanya_untuk_filter` | selesai | `81aec98` |
| 1b. Skenario `read/perm/mask_filter` (26 langkah: 19 ber-`deviation: DEV-45`, 7 kontrol): self-check OE `karat_m5g11_oe` 26 PASS, dbdiff OE vs pristine hanya `tabUser.last_active/last_ip` user_limited dan user_sysmgr (token, K-M5-11); OE vs Karat pribadi `mask_filter` + `mask_alias` + `mask` 15 PASS 29 DEV 0 FAIL; Karat sebelum perbaikan (`f61d526`) 20 PASS 6 DEV (langkah filter/ORDER BY/GROUP BY identik dengan oracle = bocor sama); baris DEV-45 diperluas | selesai | `ccb4d39` |
| 1c. Oracle hidup (baca saja, kunci bersama): self-check dan oracle vs Karat pribadi `read/perm/mask*`; uji DB `query_mask_db` | berjalan | |
| 2. G1D-1: `crates/karat-zxcvbn/data/unicode_case.json` (rentang `islower`/`isupper`/`Case_Ignorable`/`Cased` non-ignorable dan pemetaan `lower()` dari CPython image oracle, unidata 16.0.0), `Data::lower` (`lower_ucs4` + `handle_capital_sigma`), `is_upper`/`is_lower` dari tabel (tabel `assigned` dibuang dari `unicode.json`); `gen-zxcvbn-data.sh --check` kini juga membandingkan casing Rust vs CPython untuk 1.112.064 code point (`pystr::tests::unicode_exhaustive_cpython`, beda 0); 4 vektor emas baru (3 gagal di kode lama: `aʕBc`, `kqjzvxwʕΣ`, `ʕʕʕAΣx`); 3 langkah `read/auth/password_strength` (self-check oracle hidup 43 PASS); notice CPython | selesai | (commit ini) |
| 3. G1D-2 batas orjson, G1D-3 repr float half-even | belum | |
| 4. Verifikasi OE `find_by_credentials` | belum | |
| 5. Keterangan lisensi data zxcvbn | belum | |
| Cek akhir, registri, pembersihan | belum | |

## Registri

(diisi)

## Notice

(diisi)

## Lingkungan

(diisi)
