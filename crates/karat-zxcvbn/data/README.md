# Keterangan lisensi data `crates/karat-zxcvbn/data/`

Kode crate `karat-zxcvbn` berlisensi MIT seperti seluruh repo Karat. Berkas data di folder ini dibangkitkan dari
zxcvbn-python 4.5.0 dan CPython di image oracle oleh `scripts/gen-zxcvbn-data.sh` (sha256 sumber dan hasil di
`SHA256SUMS`), dan sebagian isinya berasal dari karya pihak ketiga yang lisensinya bukan MIT. Atribusi lengkap dan teks
lisensi ada di `THIRD_PARTY_NOTICES.md` bagian "zxcvbn-python 4.5.0", "zxcvbn Dropbox", dan CPython.

Status: folder ini diusulkan berlisensi terpisah dari kode, dengan atribusi, mengikuti praktik dropbox/zxcvbn dan
zxcvbn-python. Usulan itu milik orchestrator dan keputusan akhirnya ada pada user di Gerbang 2 M5 (K-M5-18,
`docs/m5/decisions.md`). Berkas ini hanya mencatat asal dan klasifikasi lisensi yang dipakai usulan tersebut. Berkas ini
tidak memutuskan apa pun. Bila keputusan user berbeda, berkas ini dan `THIRD_PARTY_NOTICES.md` mengikuti keputusan itu.

| Berkas | Isi | Asal | Lisensi (klasifikasi K-M5-18 dan `THIRD_PARTY_NOTICES.md`) |
| --- | --- | --- | --- |
| `frequency_lists.json` kunci `us_tv_and_film` | daftar frekuensi kata bahasa Inggris televisi dan film 2006 | kontributor Wiktionary (`Wiktionary:Frequency_lists`), lewat dropbox/zxcvbn dan `zxcvbn/frequency_lists.py` | CC BY-SA 3.0 |
| `frequency_lists.json` kunci `passwords` | daftar password umum | korpus password Mark Burnett, lewat dropbox/zxcvbn | CC BY-SA 3.0 |
| `frequency_lists.json` kunci `male_names`, `female_names`, `surnames` | nama depan dan nama keluarga umum | data sensus Amerika Serikat, lewat dropbox/zxcvbn | domain publik |
| `frequency_lists.json` kunci `english_wikipedia` | daftar frekuensi kata Wikipedia bahasa Inggris | teks Wikipedia, lewat dropbox/zxcvbn | CC BY-SA (teks Wikipedia) |
| `adjacency_graphs.json` | graf ketetanggaan tombol `qwerty`, `dvorak`, `keypad`, `mac_keypad` | dropbox/zxcvbn lewat `zxcvbn/adjacency_graphs.py` | MIT (Dan Wheeler dan Dropbox, Inc.) |
| `unicode.json` | tabel `str.isdecimal` dan `str.isspace` | CPython di image oracle, Unicode Character Database 16.0.0 | Unicode License v3 |
| `unicode_case.json` | tabel `islower`, `isupper`, `Case_Ignorable`, `Cased`, dan pemetaan `str.lower()` | CPython di image oracle, Unicode Character Database 16.0.0 (G1D-1, K-M5-27) | Unicode License v3 |
| `SHA256SUMS` | sha256 berkas sumber upstream dan berkas data di atas | dibangkitkan `scripts/gen-zxcvbn-data.sh` | MIT (bagian dari Karat) |

Perubahan oleh Karat: daftar dan graf diubah dari modul Python zxcvbn-python ke JSON. Urutan dan isinya tetap, dan bisa
dicek dengan `scripts/gen-zxcvbn-data.sh --check`. Tabel Unicode diturunkan dari perilaku `str` CPython oracle, bukan
disalin dari berkas UCD.
