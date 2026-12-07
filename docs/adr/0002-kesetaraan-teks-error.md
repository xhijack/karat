# ADR 0002: Kesetaraan teks error Python

Status: diterima sementara (7 Desember 2026, orchestrator sebagai default; user dapat mengubah). Draft 7 Desember 2026, `docs/gate1.md` bagian 12 butir 3

## Konteks

SPEC "Deviasi yang disengaja" mengikat: "Field `exc` tidak berisi traceback Python. `exc_type` dan pesannya tetap
sama." Kontrak HTTP (SPEC "Kontrak 2") juga mewajibkan bentuk JSON, status, `exc_type`, dan `_server_messages` yang
sama. Masalahnya, banyak teks error yang terlihat dari luar tidak ditulis Frappe, melainkan dibentuk interpreter dan
library Python di bawahnya: pydantic, CPython, modul `json`, orjson (yyjson), mysqlclient, pypika, nh3, werkzeug.
Karat tidak punya library itu, jadi setiap teks harus ditiru dengan tangan.

Teks itu terlihat di tiga tempat (`utils/response.py: report_error`, `_make_logs_v1`, `_make_logs_v2`):

- `exception` (v1): baris terakhir traceback, hanya untuk System User bila `allow_error_traceback` (oracle: 1), bukan
  `flags.disable_traceback`, dan status bukan 404. Administrator, `user_limited`, dan `user_perm` adalah System User;
  Guest tidak.
- `_server_messages` (v1) dan `errors[].message`/`messages` (v2): untuk semua user bila error dibuat lewat
  `frappe.throw`/`msgprint`.
- `exc` (v1) dan `errors[].exception` (v2, traceback penuh): sudah dikecualikan DEV-1.

### Data dari M1

| DEV | Isi | Hasil |
| --- | --- | --- |
| DEV-11 | `user_settings.save` teks bukan JSON: `JSONDecodeError` modul `json`, posisi dari serde_json | Kasus umum (`abc` → `Expecting value: line 1 column 1 (char 0)`) identik [O]; `NaN`, surrogate, bilangan > 64 bit berbeda |
| DEV-12 | `reportview.get/get_list/get_count` dengan JSON rusak di delapan parameter | Sama dengan DEV-11; `name` → serde `line 1 column 2 (char 1)`, Python `column 1 (char 0)` |
| DEV-15 | `savedocs` `doc` bukan JSON; `getdoc` `name` list/dict tidak ditolak pydantic `str \| int` | Bagian kedua murni karena registry belum punya union generik |
| DEV-16 | `frappe.parse_json` (orjson/yyjson) | Dokumen kosong, karakter tak terduga, akhir data, isi setelah dokumen, koma akhir, escape tidak valid identik [O]; `1e999`, nol di depan, surrogate berbeda |

Tidak satu pun langkah skenario M1 merujuk DEV-11/12/15/16: penulis skenario memilih masukan yang teksnya identik.
Sebaliknya, M1 sudah meniru dengan identik dan murah: validasi pydantic lax untuk 9 varian `ParamType` dengan teks union
(`karat-http/src/registry.rs:type_display`), pesan CPython `missing ... positional argument` dan `unexpected keyword
argument`, `py_float_repr`, tiga encoder JSON (D-11).

### Data dari riset M2

Kelas teks yang muncul di catatan `docs/m2/*.md` (contoh [O] diverifikasi ke oracle oleh catatan itu atau oleh
[gaps.md](../m2/gaps.md) bagian 3.2):

| # | Kelas | Contoh [O] | Deterministik dari masukan? | Biaya tiru identik |
| --- | --- | --- | --- | --- |
| K1 | Pesan Frappe (`frappe.throw`, `msgprint`) | `Insufficient Permission for <strong>KT Simple</strong>`, `Field not permitted in query: q` | Ya | Rendah (teks dari source) |
| K2 | pydantic `FrappeTypeError` | `Argument 'fields' in 'frappe.client.get_list' should be of type 'str \| list[str \| dict[str, typing.Any]] \| None' but got 'int' instead.`; nama tipe `frappe.types.frappedict._dict` | Ya (±10 union baru, api.md 2.5) | Rendah–sedang (`ParamType::Union`, ±350 baris + uji) |
| K3 | CPython pengikatan argumen | `get_list() got multiple values for argument 'doctype'`, `DatabaseQuery.execute() got an unexpected keyword argument 'cache'` | Ya | Rendah (sebagian sudah ada) |
| K4 | Exception builtin dari logika upstream atas nilai JSON | `KeyError: '~'`, `AttributeError: 'int' object has no attribute 'lower'`, `TypeError: 'int' object is not iterable`, `AttributeError: 'int' object has no attribute 'nodes_'`, `ValueError: too many values to unpack (expected 2, got 3)`, `ValueError: Unknown filter format: [...]`, pesan filter bersarang dengan `repr` list Python (`['qty', '=', 1]`) | Ya, bila `repr` dan nama tipe nilai JSON ditiru (str/int/float/bool/NoneType/list/dict) | Sedang (satu modul `py_repr` ±150 baris, lalu teks per titik) |
| K5 | Decoder JSON (`json`, `orjson`/yyjson) | `Expecting value: line 1 column 1 (char 0)`, `unexpected character: line 1 column 1 (char 0)` | Ya, tetapi aturan posisi dan pesan milik dua parser berbeda | Tinggi (port pemindai CPython `json` dan pelaporan error yyjson); Desk selalu mengirim JSON valid |
| K6a | Pesan MariaDB tanpa teks SQL | `MySQLdb.OperationalError: (1054, "Unknown column 'lft' in 'SELECT'")`, `MySQLdb.ProgrammingError: ('DocType', 'KT Single')`, 1146 | Ya (dari server, atau ditiru bila allowlist, plan M2-D8) | Rendah (uji DB membandingkan teks tiruan dengan server) |
| K6b | Pesan MariaDB yang memuat teks SQL klien | `(1064, "You have an error in your SQL syntax; ... near 'REGEX '^Al' LIMIT 20' at line 1")` | Ya, tetapi teks SQL berasal dari pypika + mogrify mysqlclient (`coalesce(` huruf kecil, nilai inline), bukan SQL yang dijalankan Karat (prepared statement, sea-query) | Tinggi (renderer pypika penuh + mogrify, query.md Q-1) |
| K7 | Teks SQL diagnostik | `_debug_messages`: `SELECT \`name\` FROM ... LIMIT 20`, `Execution time: 0.218 ms`, `Syntax error in query:\n<SQL> <values>`; v2 `debug` | Waktu tidak deterministik; SQL sama masalahnya dengan K6b | Tinggi |
| K8 | Sanitasi HTML nh3 | `Invalid field type: <class 'int'>` di `_server_messages` menjadi `Invalid field type: ` | Ya | Ditangani S-HTTP-15 (ammonia, M3), di luar ADR ini |
| K9 | Traceback | `exc` v1, `errors[].exception` v2 | — | DEV-1 |
| K10 | Halaman werkzeug | 405 `<!doctype html>\n<html lang=en>\n<title>405 Method Not Allowed</title>...` (153 byte), 404 `Method x not found` | Ya (teks tetap) | Rendah |
| K11 | `ImportError` DocType tak dikenal | `Module import failed for Nope Doc, the DocType you're trying to open might be deleted.\nError: No module named 'frappe.core.doctype.nope_doc'` | Ya | Rendah |

Pengamatan:

- Biaya tinggi terkumpul di tiga kelas yang bergantung pada library di luar Frappe (K5, K6b, K7). Teksnya juga bisa
  berubah saat image oracle menaikkan Python, orjson, pypika, atau MariaDB tanpa perubahan Frappe.
- Kelas lain murah, deterministik, dan sebagian sudah di-port di M1. Melonggarkannya sekarang berarti melemahkan
  skenario yang sudah ada, yang dilarang SPEC "Aturan suite".
- Teks kelas K5–K7 hanya terpicu oleh masukan yang tidak pernah dikirim Desk (JSON rusak, operator `regex`/`ilike`,
  `debug=1`).

## Opsi

1. **Identik untuk semua kelas.** Port renderer pypika penuh dengan mogrify gaya mysqlclient (pesan 1064, `debug`,
   "Syntax error in query"), pemindai error modul `json` CPython, dan pelaporan error yyjson. Tanpa DEV baru dan
   difftest paling ketat. Biaya ribuan baris yang rapuh terhadap versi library oracle, untuk jalur yang tidak dipakai
   Desk; DEV-11/12/16 juga harus dicabut. Bertentangan dengan arah D-6 (SQL dibangun sea-query), jadi butuh ADR
   tambahan untuk renderer kedua.
2. **Cukup status dan `exc_type` untuk semua teks yang berasal dari Python** (satu deviasi umum). Paling murah.
   Melemahkan kontrak untuk kelas yang murah dan sudah identik (K2–K4, K6a, K10, K11), membuat skenario M1 yang ada
   dilonggarkan, dan bertentangan dengan SPEC "`exc_type` dan pesannya tetap sama" tanpa alasan biaya.
3. **Per jalur** (rekomendasi awal `docs/gate1.md` bagian 10): teks identik untuk jalur yang dipakai Desk atau REST
   resmi, selebihnya status dan `exc_type`. Batasnya kabur, karena semua rute `/api/resource` dan `/api/v2` adalah
   REST resmi, dan teks dari sumber yang sama (mis. validator pydantic) muncul di semua jalur. Tidak mengurangi biaya,
   karena biaya ditentukan asal teks, bukan jalurnya.
4. **Bertingkat menurut asal teks** (rekomendasi):
   - **Tier A, wajib identik**: K1, K2, K3, K4, K6a, K10, K11. Sumber teks deterministik dan murah ditiru. `repr` dan
     nama tipe nilai JSON gaya Python disatukan dalam satu modul di `karat-core` (perluasan `pystr`), dipakai semua
     titik K4.
   - **Tier B, teks boleh berbeda**: K5, K6b, K7. Yang tetap wajib sama: status, `exc_type`, kelas di awal
     `exception` (`json.decoder.JSONDecodeError`, `orjson.JSONDecodeError`, `MySQLdb.ProgrammingError`), urutan key
     body, jumlah entri `_server_messages`/`messages`/`_debug_messages`, dan teks untuk kasus umum yang sudah identik
     (dokumen kosong, `abc`, karakter tak terduga di awal). Langkah yang berbeda merujuk satu deviasi payung (DEV-23)
     dan tetap membandingkan bentuk errornya lewat path harness `error_shape`. Teks SQL `debug` dicatat terpisah
     (DEV-19) karena bukan teks error.
   - **Tier C**: traceback (DEV-1, tetap).

## Keputusan (diusulkan)

Opsi 4.

1. Tier A dan Tier B seperti di atas. Kelas baru yang muncul kemudian dimasukkan ke Tier A, kecuali teksnya
   bergantung pada keluaran library non-Frappe yang tidak bisa diturunkan dari masukan dengan aturan kecil; untuk itu
   diperlukan perubahan ADR ini.
2. **Promosi Tier B ke Tier A** bila (a) Desk atau klien yang didokumentasikan bergantung pada teksnya, (b) user
   melaporkannya, atau (c) port murah ditemukan. Promosi dicatat di DEV-23 dan di skenario.
3. **Harness** (plan.md tahap S4): path virtual `error_shape` = {status, `exc_type`, kelas `exception`, daftar key
   body, jumlah `_server_messages`/`errors`/`messages`/`_debug_messages`}. Langkah Tier B memakai `expect_same`
   yang memuat `error_shape` dan `deviation: DEV-23`; self-check tetap mewajibkan langkah itu identik di kedua sisi
   oracle. Skenario wajib memuat setidaknya satu kasus umum identik untuk setiap titik Tier B, supaya kelas dan
   posisi dasar tetap teruji.
4. **Deviasi**: DEV-23 baru merangkum Tier B (semula direncanakan DEV-17, tetapi nomor itu sudah dipakai batas waktu transport SEC-5). DEV-11, DEV-12, DEV-16, dan bagian JSON DEV-15 tetap tercatat (nomor
   tidak dipakai ulang) dengan rujukan "dicakup DEV-23". Bagian DEV-15 tentang union pydantic `name` dicabut setelah
   `ParamType::Union` ada (Tier A).
5. **Versi**: teks Tier A dari MariaDB (K6a) bergantung pada versi server oracle (11.8.x). Uji DB pembanding teks
   (plan.md M2-D8) dijalankan ulang setiap naik tag atau naik versi MariaDB.
6. **Keputusan sementara** (sampai ADR ini diterima atau diubah): Tier A wajib identik; Tier B boleh berbeda hanya
   dengan `deviation: DEV-23` dan `error_shape` sama. Ini mempertajam aturan sementara `docs/gate1.md` bagian 12 butir
   3 tanpa melonggarkan skenario M1.

## Akibat

- `docs/deviations.md` mendapat DEV-23 (teks Tier B) dan DEV-19 (teks SQL `debug`); DEV-11/12/15/16 diberi rujukan.
- `karat-difftest` mendapat path `error_shape` dan validasi rujukan DEV-23 di `--check` (plan.md S4).
- `karat-core` mendapat satu modul `repr`/nama tipe gaya Python untuk K4; `karat-http` mendapat `ParamType::Union`
  untuk K2; `karat-db` meniru 1054/1146/`TableMissing` (K6a) dan meneruskan kelas MySQLdb untuk K6b.
- Tidak ada renderer SQL gaya pypika kedua di M2; D-6 (sea-query) tetap utuh.
- SPEC "Deviasi yang disengaja" perlu catatan kaki: "`exc_type` dan pesannya tetap sama, kecuali teks Tier B ADR
  0002". Perubahan teks SPEC menunggu user.
- Ditinjau ulang di Gate 2 (M4) dengan daftar langkah Tier B yang benar-benar terpicu di difftest dan e2e.
