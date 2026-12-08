# ADR 0005: Versi ammonia untuk sanitasi HTML saat versi oracle terkena advisory

Status: draft (8 Desember 2026, tahap M3 S5). Default yang sedang dipakai: opsi B, disetujui orchestrator sebagai
pengganti sementara M3-D8 ("ammonia `=4.1.4`"). User dapat mengubahnya. Terkait: M3-D8, DEV-27, DEV-28,
[ADR 0002](0002-kesetaraan-teks-error.md) (Tier A), `docs/m3/plan.md` bagian 6 (DEV-27 bersyarat "versi ditarik atau
ada advisory").

## Konteks

- Oracle (Frappe v16.63.1) menyanitasi HTML dengan `nh3` 0.3.7. Menurut SBOM wheel-nya, nh3 adalah pembungkus PyO3
  untuk **ammonia 4.1.4**, html5ever 0.39.0, markup5ever 0.39.0, web_atoms 0.2.6, cssparser 0.37.0, tendril 0.5.1,
  string_cache 0.9.0, dan url 2.5.8.
- M3-D8 memutuskan Karat memakai ammonia `=4.1.4` supaya `_server_messages` (setiap `msgprint` melewati `clean_html`)
  dan nilai field tersimpan (`_sanitize_content`) identik byte demi byte.
- Saat dependency ditambahkan (8 Des 2026), `cargo deny check` menolak ammonia 4.1.4 karena empat advisory:
  - RUSTSEC-2021-0157: kutip di `url()` CSS tidak di-escape, sehingga CSS bisa disisipkan. Berlaku bila atribut
    `style` diizinkan dengan `filter_style_properties`. Itu persis konfigurasi `sanitize_html` Frappe.
  - RUSTSEC-2021-0158: XSS lewat `animateMotion`, `animateTransform`, dan `animateColor`. Ketiganya ada di
    `svg_elements` Frappe.
  - RUSTSEC-2026-0373: `URL(` huruf besar lolos saringan skema.
  - RUSTSEC-2026-0533: mutation XSS lewat MathML/SVG yang bertukar namespace. `math`, `mi`, `svg`, dan
    `foreignObject` diizinkan Frappe.
- url 2.5.8 terkena RUSTSEC-2026-0592 (`Url::origin` stack overflow). Ammonia tidak memanggil `origin`, jadi url
  2.5.9 dipakai tanpa selisih keluaran.
- Perbaikannya ada di 4.1.7, 4.1.8, dan 4.1.9 (jalur 4.1) serta 4.2.3 sampai 4.2.5. ammonia 4.1.9 memakai
  html5ever, markup5ever, cssparser, dan tendril yang sama dengan SBOM. 4.1.10 menambah sanitasi URL `cite`/`srcset`
  dan URL di fungsi CSS bersarang; itu perubahan keluaran tambahan tanpa advisory.

## Opsi

| Opsi | Isi | Paritas | Keamanan | Konsekuensi |
| --- | --- | --- | --- | --- |
| A | ammonia 4.1.4 persis (M3-D8 apa adanya), empat advisory di-`ignore` di `deny.toml` | Identik penuh | Karat mewarisi XSS/injeksi CSS oracle untuk semua konten Text Editor, Comment, dan Guest | Pengecualian advisory permanen sampai upstream Frappe naik nh3 |
| B | ammonia 4.1.9 (rilis pertama jalur 4.1 dengan keempat perbaikan, dependency identik) | Identik kecuali 20 pasangan masukan/fungsi di corpus (DEV-27): `url()` CSS selalu dikutip dan disaring skemanya, `URL(` tanpa peka huruf, animasi SVG diperiksa `attributeName` | Advisory yang diketahui tertutup | DEV-27 baru. Nilai tersimpan berbeda hanya untuk konten dengan `url()` di `style` atau animasi SVG. Kasus mXSS di corpus kebetulan tetap sama |
| C | ammonia 4.1.10 atau 4.2.x terbaru | Selisih lebih banyak (`cite`, `srcset`, fungsi CSS bersarang; 4.2.x juga bisa menaikkan html5ever) | Sama dengan B, plus perbaikan non-advisory dan perbaikan waktu kuadratik tabel (4.1.10) | Paritas lebih rendah tanpa alasan advisory |

## Rekomendasi

Opsi **B**. Alasannya:

- Selisihnya sempit, terukur, dan diuji tetap terdaftar (`crates/karat-core/tests/html_oracle.rs`, `DEV27`). Uji itu
  gagal bila daftar basi, misalnya setelah upstream Frappe naik ke nh3 yang memuat perbaikan yang sama.
- Pola ini sama dengan keputusan M3 U5/DEV-25: bug upstream yang menyentuh keamanan tidak ditiru.
- `deny.toml` tetap tanpa pengecualian advisory.

Versi naik lagi hanya bila ada advisory baru atau naik tag upstream. Saat upstream memakai nh3 dengan ammonia
≥ 4.1.9, DEV-27 dihapus dan corpus dibangkitkan ulang.

## Hal terkait yang tidak bisa dipatok persis (DEV-28)

`is_json` (`json.loads`) melempar `RecursionError` bila nesting JSON terlalu dalam. CPython 3.14 menentukannya dari
sisa stack C, bukan hitungan tetap. Di oracle, batasnya bergeser antara 52146 dan 52153 bergantung pada jalur
pemanggil, dan angka `Stack overflow (used N kB)` bergeser antara 8152 dan 8160. Karat memakai batas tetap: nesting
52145 lolos, 52146 `RecursionError`, pesan `used 8156 kB`. Batas ini dicatat sebagai DEV-28. Tidak ada keputusan yang
ditunggu untuk bagian ini.
