# ADR 0006: Notice untuk port perilaku kode pihak ketiga selain Frappe

Status: **diterima, opsi B** (Gate 2, 13 Desember 2026: user menjawab "ya" atas tabel usulan orchestrator yang memuat
butir review G4 D-8, [docs/m4/report.md](../m4/report.md) bagian 14 butir 14). Draf ditulis G4-fix (13 Des 2026;
review G4 D-8). Terkait: aturan "Gaya port" CLAUDE.md (lisensi Frappe di `THIRD_PARTY_NOTICES.md`), `docs/deps.md`,
[docs/m4/review-g4.md](../m4/review-g4.md) temuan D-8.

Pelaksanaan (ORCH, 13 Des 2026): `THIRD_PARTY_NOTICES.md` mendapat bagian BeautifulSoup4 4.13.5 (MIT), CPython 3.14.8
(PSF License Version 2, dengan ringkasan perubahan menurut butir 3 lisensi itu), dan pypdf 6.21.4 (BSD-3-Clause,
beserta notice MIT PDFsharp yang dimuat pypdf untuk `LzwCodec.decode`), sesuai butir keputusan Gate 2 "notice
bs4/CPython/pypdf". Teks lisensi disalin verbatim dari berkas yang terpasang di container backend oracle (baca saja):
`beautifulsoup4-4.13.5.dist-info/licenses/LICENSE`, `/usr/local/lib/python3.14/LICENSE.txt`,
`pypdf-6.21.4.dist-info/licenses/LICENSE`, dan komentar `pypdf/_codecs/_codecs.py`. Lanjutan pencatatan Gate 2
(ORCH, 13 Des 2026): bagian Werkzeug 3.1.9 (BSD-3-Clause) ikut ditambahkan karena werkzeug disebut opsi B yang
diterima; selain `werkzeug.urls` (`crates/karat-desk/src/www/urlparse.rs`) bagian itu mencakup port `exceptions`,
parser multipart, helper `werkzeug.http`/`werkzeug.utils`, dan pencocok rule `/api`, dengan teks dari
`werkzeug-3.1.9.dist-info/licenses/LICENSE.txt` (dibandingkan byte demi byte). Pustaka lain yang perilakunya juga
ditiru tetapi tidak disebut ADR ini (antara lain gunicorn, nginx, MarkupSafe, PyPika) belum diinventarisasi; perluasan
cakupan opsi B ke pustaka itu butir terbuka M5 (keputusan ORCH/user).

Pelaksanaan perluasan (K-GATE2-14, M5): inventaris S1 M5 (`docs/m5/handoff-s01.md` bagian "Notice") diterapkan agen
gerbang G1 M5 (14 Des 2026) dengan lisensi dan versi terpasang yang diverifikasi dari `*.dist-info` di container
sandbox image oracle: bagian gunicorn, nginx, MarkupSafe, PyPika, PyMySQL, passlib, pydantic/pydantic-core, orjson
(pilihan MIT), Babel + data CLDR, Jinja2, Pillow, filetype, redis-py, sql-metadata, moment-timezone, zxcvbn-python, dan
zxcvbn Dropbox (S6), serta perluasan daftar modul CPython. Tanpa bagian tersendiri (dicatat di `THIRD_PARTY_NOTICES.md`):
mysqlclient (GPL, hanya perilaku teramati), cryptography (spesifikasi Fernet), Redis server (perilaku protokol), dan
`filelock` 4.2.12 (MIT; hanya semantik `UnixFileLock` di `crates/karat-core/src/config.rs`, S5 M5; versi dan
lisensi dikoreksi dari "3.x (Unlicense)" oleh G1-fix-b, review G1 G1C-2, K-M5-26).

## Konteks

- `THIRD_PARTY_NOTICES.md` memuat lisensi Frappe (MIT), allowlist html5lib, dan bleach-allowlist (data yang disalin
  verbatim), ditambah satu paragraf data yang dibangkitkan dari interpreter oracle (`entities.tsv`, `isprintable`, dan
  sejak G4-fix `crates/karat-doc/src/file/py_mimetypes.json`).
- Sejak M1 Karat juga **meniru perilaku** fungsi pustaka Python di luar Frappe, karena perilaku itu terlihat dari luar
  (urutan sumber kebenaran: perilaku oracle dulu). Kode itu ditulis ulang dalam Rust dengan nama dan struktur yang
  mengikuti aslinya, tidak disalin baris demi baris:
  - CPython (PSF License 2.0): `urllib.parse` (`crates/karat-desk/src/www/urlparse.rs`), `Modules/_json.c`
    (`crates/karat-core/src/html/json_py.rs`, M3), `base64` (`crates/karat-auth/src/b64.rs`), `uuid7`
    (`crates/karat-doc/src/naming/uuid.rs`), `repr`/`str` (`crates/karat-db/src/query/py.rs`),
    dan di M4 `html/parser.py:HTMLParser` (`karat-desk/src/www/env.rs` `soup`), `Modules/_csv.c`
    (`karat-desk/src/export.rs`), `xml/etree/ElementTree.py:_serialize_xml` (`karat-desk/src/boot/custom_icon.rs`).
  - werkzeug 3.1.9 (BSD-3-Clause): `werkzeug.urls` di `crates/karat-desk/src/www/urlparse.rs`.
  - BeautifulSoup 4.13.5 (MIT): `bs4/builder/_htmlparser.py`, `element.py:Tag.decode` (`env.rs` `soup`, M4).
  - pypdf 6.21.4 (BSD-3-Clause): `filters.py:decode_stream_data`, `_codecs/_codecs.py:LzwCodec.decode` (`karat-doc/src/file/pdf.rs`,
    M4); dekoder LZW pypdf sendiri port PDFsharp (MIT).
- Gerbang M1–M3 meloloskan port CPython/werkzeug tanpa notice; preseden M3 hanya mencatat data yang disalin verbatim.
  Teks lisensi tersedia di container oracle (baca saja): `beautifulsoup4-4.13.5.dist-info/licenses/LICENSE`,
  `pypdf-6.21.4.dist-info/licenses/LICENSE`, `werkzeug-3.1.9.dist-info/licenses/LICENSE.txt`,
  `/usr/local/lib/python3.14/LICENSE.txt`.

## Opsi

- **A. Tetap seperti sekarang**: notice hanya untuk Frappe dan data yang disalin verbatim; port perilaku dianggap
  karya baru. Biaya nol; risiko: penilaian "terjemahan dekat" (mis. nama `next_data`/`AND_TABLE` LZW) bisa dianggap
  turunan.
- **B. Notice untuk semua port perilaku pustaka berlisensi permisif** (MIT/BSD/PSF), berlaku untuk seluruh proyek
  (M1–M4): tambahkan bagian CPython (PSF), werkzeug (BSD-3), BeautifulSoup (MIT), pypdf (BSD-3, menyebut PDFsharp MIT)
  dengan teks lisensi dari dist-info container oracle, pola bagian html5lib. Biaya: ±1 jam dokumen; uji
  `grep -c '^## ' THIRD_PARTY_NOTICES.md`.
- **C. Notice hanya untuk terjemahan dekat** (struktur dan nama mengikuti aslinya: LZW pypdf/PDFsharp, `soup`
  bs4/`html.parser`, `_csv.c`), sisanya opsi A.

## Rekomendasi

**B**: semua pustaka itu berlisensi permisif yang hanya mensyaratkan notice, biayanya kecil, dan menghapus ambiguitas
"turunan atau bukan" untuk seluruh proyek sekaligus. Bila disetujui, dikerjakan S18 (dokumen penutupan) atau tahap
pembuka M5; `THIRD_PARTY_NOTICES.md` bukan path S18 di `docs/m4/owners.tsv`, jadi butuh baris kepemilikan dari ORCH.
