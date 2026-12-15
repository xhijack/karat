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
| 1c. Oracle hidup (baca saja, kunci bersama, penjaga counter/seed 86 entri tetap di setiap run; biner `3722e56` ditambah perubahan butir 3, tanpa commit tahap lain sesudah `3722e56`): self-check `read/perm/mask` + `mask_alias` + `mask_filter` 44 PASS; oracle vs Karat pribadi 15 PASS 29 DEV 0 FAIL (sama dengan OE). Regresi mesin query: `--only read/ --milestone M4` 277 skenario, 270 lulus; gagal hanya (a) `read/bench/points*` TIDAK-DIJALANKAN (`isolation: reset`, bukan untuk oracle hidup), (b) D-4/port tahap lain yang belum ada di biner ini: `read/filter_shape/between_non_ascii`, `read/misc/country_timezone_info` (G1-fix-b `54f65f5`), `read/misc/get_open_count` langkah 11-14 (G1-fix-b G1A-1), `read/perm/website_shared` langkah 2 (S17), (c) `read/perm/limited_select_only` langkah 4 `order_by last_login desc`: `last_login` user v5 di oracle hidup sudah ditulis login sebelumnya sedangkan DB Karat segar (K-M5-11), diulang sesudah kedua DB setara 7 PASS. Uji DB `query_mask*` tidak dibuat (lihat Registri) | selesai | (commit ini) |
| 2. G1D-1: `crates/karat-zxcvbn/data/unicode_case.json` (rentang `islower`/`isupper`/`Case_Ignorable`/`Cased` non-ignorable dan pemetaan `lower()` dari CPython image oracle, unidata 16.0.0), `Data::lower` (`lower_ucs4` + `handle_capital_sigma`), `is_upper`/`is_lower` dari tabel (tabel `assigned` dibuang dari `unicode.json`); `gen-zxcvbn-data.sh --check` kini juga membandingkan casing Rust vs CPython untuk 1.112.064 code point (`pystr::tests::unicode_exhaustive_cpython`, beda 0); 4 vektor emas baru (3 gagal di kode lama: `aʕBc`, `kqjzvxwʕΣ`, `ʕʕʕAΣx`); 3 langkah `read/auth/password_strength` (self-check oracle hidup 43 PASS); notice CPython | selesai | `c881f0f` |
| 3. G1D-2: `PyValue::has_big_int` hanya untuk int di luar `[-2^63, 2^64 - 1]` (orjson 3.11.9), `to_json` memberi angka bulat u64/i64 (`10 ** 19` token bruteforce 19 karakter tetap jalur orjson); uji `pyval::tests::batas_int_orjson`; 2 langkah `read/auth/password_strength` (19 karakter orjson kompak, 20 karakter `json.dumps`). G1D-3: `karat_core::json::shortest_digits` = digit `{:e}` Rust lalu `even_tie_digits` (nilai eksak tepat di tengah dua kandidat sepanjang itu yang sama-sama round-trip memilih digit genap, seperti `Python/dtoa.c:_Py_dg_dtoa` mode 0, orjson, dan V8); satu implementasi dipakai `orjson_float`, `json::py_float_repr`, `pyrepr::py_float_repr`, `karat_zxcvbn::pyval::py_float_repr`, dan `karat-realtime` `js_number`; tie V8 dicek terpisah dulu (node v24.22.0 image oracle dan node 22 host: `String(1893768855040000.25)` = `1893768855040000.2`); vektor tie `json_fixtures.json` dibangkitkan dari image oracle (`gen_json_fixtures.py`, 83 nilai tie: kode lama gagal `float_sama_dengan_orjson_dan_repr` `1893768855040000.3` vs `.2`); uji unit `json::tests::digit_terpendek_tie_genap`, `handlers::tests::koersi_string_js_tie_genap`. Self-check oracle hidup `read/auth/password_strength` 45 PASS, oracle vs Karat pribadi 45 PASS; property password seed review `d14e5eed01` 300/300 dan `7e57c0de42` 600/600 (dulu 299 dan 597), seed baru `9e1f15de26` 600/600; seed baru `615de12f0c` 599/600, kasus 261 gagal di harness (sandi acak memuat `${`, lihat Isu) | selesai | `c41ebd4` |
| 4. Verifikasi OE `find_by_credentials` (OE `karat_m5g11_oe` dipulihkan ke pristine v5 lalu `verify-only --manifest fixtures/pristine-v5.sums` kode 0; login 19 kasus ke OE dan Karat pribadi, tabel di bagian 'Verifikasi find_by_credentials'): beda hanya `administrator` berpinggiran U+001C-U+001F (Python `str.strip()` membuang, Rust `str::trim` tidak): OE 200, Karat 401 = Karat fail-closed, tidak diubah, dicatat kandidat M7 (Isu 2). Email user berpinggiran U+001C-U+001F lulus di kedua sisi (collation MariaDB mengabaikan karakter kontrol); NEL/NBSP/U+3000 dibuang kedua sisi; U+200B, U+180E, long s, I bertitik ditolak kedua sisi | selesai | (commit ini) |
| 5. Keterangan lisensi data zxcvbn: `crates/karat-zxcvbn/data/README.md` (kode MIT; per berkas/kunci data: Wiktionary dan Burnett CC BY-SA 3.0, sensus AS domain publik, Wikipedia CC BY-SA, graf keyboard MIT Dropbox, tabel Unicode CPython Unicode License v3; status = usulan ORCH, keputusan user di G2, berkas tidak memutuskan); kalimat rujukan di `THIRD_PARTY_NOTICES.md` bagian zxcvbn Dropbox | selesai | (commit ini) |
| 6. K-M5-8 permintaan lintas tahap 1 handoff-g1fixb: `password_policy.rs:register` mengikat `user_data` dengan `ParamType::Union(&[Atom::Tuple])` (`utils/typing_validations.py:transform_parameter_types` mendahului cek argumen wajib), `user_data_type_error` tinggal sebagai pertahanan; uji `password_policy::tests::user_data_tuple_divalidasi_binding`; 3 langkah `read/auth/password_strength` (JSON/form teks, JSON dict tanpa `new_password` = FrappeTypeError 417). Kembaran `user_data: ["x"]` (TypeError 500) sengaja tidak dijadikan langkah: 500 menulis Error Log (`app.py:handle_exception` -> `utils/error.py:log_error_snapshot`), bukan baca saja. Self-check oracle hidup 48 PASS (counter/seed 86 tetap); oracle vs Karat pribadi `karat_m5g1f` sebelum perbaikan 45 PASS 3 FAIL (Karat 500 `TypeError`), sesudahnya 48 PASS | selesai | (commit ini) |
| Cek akhir (worktree `target/wt-g1f` pada `b9efdc9`, 15 Des 2026 sesudah reboot 16.27 WIB): `cargo clippy --workspace --all-targets -D warnings` lulus, `cargo test --workspace` 1748 lulus 0 gagal 3 ignored, `cargo deny check` ok (advisories, bans, licenses, sources), `KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry` 13 lulus. `cargo fmt --check` hanya gagal di `crates/karat-difftest/src/guard.rs:1215` (uji seed v5 `34eb453` milik G1-fix-b, bukan path G1-fix; Isu 3); berkas G1-fix bersih (`b9efdc9` memperbaiki fmt `b38b27d`). Registri dan pembersihan: bagian di bawah | selesai | (commit ini) |

## Registri

- `docs/deviations.md` DEV-45 diperluas (`ccb4d39`): K-M5-6 filter (`like`, `in`, `between`, `is`, dict `get_value`),
  `or_filters`, ORDER BY, GROUP BY, alias ORDER BY/GROUP BY, dan argumen fungsi/operator atas field ber-mask bagi user
  tanpa izin `mask` menjadi `PermissionError` (403) di Karat, sedangkan oracle membocorkan hitungan, urutan, dan posisi.
  29 langkah ber-`deviation: DEV-45` (`read/perm/mask_alias` 10, `read/perm/mask_filter` 19).
- `docs/stubs.md`: tidak berubah (tidak ada stub baru atau yang dihapus).
- DEV baru: tidak ada. Permintaan ke ORCH/G2: putuskan beda login `administrator` berpinggiran U+001C-U+001F (Isu 2):
  baris DEV baru (Karat fail-closed) atau perbaikan paritas di M7.
- `interfaces.md`: tidak ada signature kontrak yang berubah. `karat_core::json::shortest_digits` kini `pub` (dipakai
  `karat-realtime`), di luar kontrak M5-D1.
- Permintaan ke pemilik `crates/karat-http/src/rate_limiter.rs` (bukan path G1-fix): `fn py_float_repr` lokal di sana
  memakai `format!("{f}")`, implementasi kedua di luar G1D-3 (tie dibulatkan ke atas seperti `{:e}`). Nilai `window`
  rate limiter praktis tidak pernah tie, tetapi demi satu implementasi bisa diganti `karat_core::json::py_float_repr`.
- K-M5-27: tabel casing `crates/karat-zxcvbn/data/unicode_case.json` (G1D-1) dibangkitkan terpisah dari tabel S13
  (`crates/karat-core/data/unicode_*`); konsolidasi dinilai di G2, tidak dikerjakan G1-fix.
- Uji DB `crates/karat-db/tests/query_mask*` tidak dibuat: cabang K-M5-6 diuji unit (`order.rs`, `perm.rs`, `fields.rs`,
  `exec.rs`) dan jalur penuh oleh skenario `read/perm/mask*` di OE dan oracle hidup.
- Permintaan lintas tahap 1 handoff-g1fixb (K-M5-8, pemakaian `Atom::Tuple` di `password_policy.rs:register`) selesai di
  `b38b27d` (+ fmt `b9efdc9`); butir 6 Progres. G1-fix-b/ORCH boleh menandai permintaan itu tertutup di handoff-g1fixb.
- Skenario yang ditambah atau diubah G1-fix (semuanya `read/`, baca saja, lulus self-check oracle hidup): baru
  `read/perm/mask_filter` (26 langkah); `read/auth/password_strength` +8 langkah (G1D-1 3, G1D-2 2, K-M5-8 3; kini 48
  langkah). Tidak ada skenario write/desk/auth/reset/ddl yang perlu diserahkan ke jendela G2.

## Verifikasi find_by_credentials

Upstream `frappe/core/doctype/user/user.py:User.find_by_credentials`: `user_name = user_name.strip()`, `normalized_user_name
= user_name.lower()`, kondisi `email == normalized_user_name` (bukan `STANDARD_USERS`) atau `name == "Administrator"` bila
`normalized_user_name == "administrator"`. Karat `crates/karat-auth/src/user.rs:find_by_credentials`: `user_name.trim()`
dan `to_lowercase()`. `str.strip()` CPython membuang `Py_UNICODE_ISSPACE` (White_Space ditambah U+001C-U+001F, kelas
bidi B/S), `str::trim` Rust hanya White_Space; `lower()` dan `to_lowercase()` sama untuk teks yang bisa menjadi
`administrator` (Unicode 16.0.0 di kedua sisi; U+0130 dan U+017F tidak menjadi ASCII). Probe (15 Des 2026 13.50 WIB,
`login_probe2.py` di scratch, `POST /api/method/login` form `usr`/`pwd`):

| Kasus | OE | Karat |
| --- | --- | --- |
| `\x1c`/`\x1d`/`\x1e`/`\x1f` di depan/belakang email `user_limited` | 200 | 200 |
| `administrator\x1c`, `administrator\x1d`, `\x1eadministrator`, `\x1fAdministrator`, `\x1c\x1dADMINISTRATOR\x1e\x1f` (sandi benar) | 200 | **401** |
| `administrator\x1c` sandi salah | 401 | 401 |
| `administrator` + NEL, NBSP di depan, U+3000; `ADMINISTRATOR` | 200 | 200 |
| `administrator` + U+200B, U+180E di depan; `adminiſtrator`; `ADMİNİSTRATOR` | 401 | 401 |

Karat tidak pernah lebih longgar (trim Rust tidak pernah membuang lebih banyak dari strip Python, dan kondisi email
tetap dinilai collation MariaDB yang sama). Tidak ada perubahan kode (aturan tugas: Karat fail-closed = kandidat M7).

## Notice

- `THIRD_PARTY_NOTICES.md` bagian CPython: tabel casing `unicode_case.json` (Unicode License v3, `c881f0f`); bagian
  zxcvbn Dropbox: rujukan ke `crates/karat-zxcvbn/data/README.md` (`444d5c1`).
- G1D-3 tidak menyalin kode `Python/dtoa.c`, orjson, ryu, atau V8: cek tie ditulis ulang dari definisi (nilai eksak dari
  mantissa dan eksponen biner), digit dasar tetap `{:e}` std Rust. Tidak ada notice baru.

## Lingkungan

- 15 Des 2026 13.20 WIB (lanjutan ketiga): container sandbox `jolly_goldwasser` (image `karat-oracle:v16.63.1`, sekali
  pakai tanpa jaringan, perintah `bash -c '... python -I -'`, dibuat 09.32.50 WIB, sama dengan mtime scratch
  `m5-g1fix`) masih memakan satu core penuh (proses `python -I -`, CPU 99 %, lebih dari 3 jam 40 menit). Kuat dugaan ini
  percobaan pertama `gen_json_fixtures.py` milik agen G1-fix sebelumnya; percobaan kedua (09.44) yang menghasilkan
  `json_fixtures.json`. `docker stop jolly_goldwasser` ditolak izin sesi. Tindakan user/ORCH: `docker stop
  jolly_goldwasser` (container ber-AutoRemove, terhapus sendiri).
- 15 Des 2026 16.40 WIB (lanjutan kelima, sesudah reboot host 16.27 WIB): `jolly_goldwasser` sudah tidak ada (hilang
  bersama reboot); tindakan user di atas tidak diperlukan lagi. Tidak ada OE, slot res-lock, atau jendela oracle yang
  dipakai G1-fix di lanjutan ini; oracle hidup hanya dibaca lewat `scripts/difftest.sh` (kunci bersama, penjaga
  counter/seed 86 entri tetap di ketiga run).
- Pembersihan (15 Des 2026 ±17.30 WIB): DB `karat_m5g1f` dan `karat_m5g1f_pristine` di-`DROP`, user `karat_m5g1f`
  (`@'%'`, `@'10.0.2.1'`) dan `karat_m5g1f_pristine` di-`DROP USER IF EXISTS`; `flush_karat_redis karat_m5g1f` (2
  kunci) dan `karat_m5g1f_pristine` (0); `var/sites-karat_m5g1f` dihapus; worktree `target/wt-g1f` (`git worktree
  remove --force`) dan target dir `target/wt-g1f-target` (±7 GB) dihapus. Tidak ada proses Karat/worker G1-fix yang
  tersisa; tidak ada dokumen `e2e-`/`research-m5-` G1-fix di oracle (semua run G1-fix lanjutan ini baca saja). DB dan
  kunci `karat_m5g11*` dari lanjutan sebelumnya sudah tidak ada. Scratch `m5-g1fix` (log run, patch) hanya di `/tmp`
  scratch sesi.

## Isu terbuka

1. Harness property password (`crates/karat-difftest/src/property_password.rs`, bukan path G1-fix): sandi acak
   kategori `panjang` bisa memuat `${`, lalu template request (`template.rs`, `${nama}`; literal ditulis `$${`) menolak
   langkahnya sebelum dikirim: seed `615de12f0c` kasus 261 "oracle: request tidak bisa dibuat: `${` tanpa penutup `}`".
   Bukan beda paritas (599 kasus lain lulus). Usulan untuk pemilik harness (S3b/G2): generator menulis `$` sebagai `$$`
   di nilai sandi/`user_data`, atau langkah property tidak melewati template.
2. Kandidat M7 (paritas login, Karat fail-closed): login `administrator` yang berpinggiran U+001C-U+001F diterima
   oracle (`str.strip()`) dan ditolak Karat (`str::trim`). Perbaikan paritas bila diputuskan: `user_name.trim_matches(|c:
   char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))` di `find_by_credentials` (hunk `user.rs` milik G1-fix)
   dengan skenario `auth/` di OE. Sampai diputuskan, beda ini belum punya baris DEV: ORCH/G2 memilih DEV baru atau
   perbaikan M7.
3. `cargo fmt --check` di HEAD `b9efdc9` (masih di `bb2eee8`) gagal di `crates/karat-difftest/src/guard.rs:1215` (uji seed v5 dari `34eb453`,
   G1-fix-b; rustfmt ingin `list.tables.get(table).is_some_and(...)` dipecah per baris). Bukan path G1-fix, tidak
   disentuh; untuk G1-fix-b (atau ORCH bila G1-fix-b sudah selesai): `rustfmt --edition 2024
   crates/karat-difftest/src/guard.rs` lalu commit. `make check` hijau sesudah itu (clippy dan test sudah lulus).
