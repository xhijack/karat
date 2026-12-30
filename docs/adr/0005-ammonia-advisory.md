# ADR 0005: Versi ammonia untuk sanitasi HTML saat versi oracle terkena advisory

Status: **diterima (opsi B)**. Diputuskan 8 Desember 2026 atas delegasi user ("yang M3 pilihkan yang terbaik"):
orchestrator menjalankan panel juri independen (lensa keamanan, kesetaraan, dan biaya), ketiganya memilih B, lalu
sintesis menetapkannya final (`docs/m3/decisions.md` bagian "Catatan keputusan 8 Desember 2026"). Sebelumnya draft
(tahap M3 S5) dengan B sebagai default sementara pengganti M3-D8 ("ammonia `=4.1.4`"). Terkait: M3-D8, DEV-27, DEV-28,
[ADR 0002](0002-kesetaraan-teks-error.md) (Tier A), `docs/m3/plan.md` bagian 6 (DEV-27 bersyarat "versi ditarik atau
ada advisory") dan bagian 9 (risiko CPU kuadratik).

## Konteks

- Upstream tidak mematok nh3 persis: `reference/frappe/pyproject.toml:55` hanya `nh3~=0.3.2` (≥ 0.3.2, < 0.4), dan
  tidak ada lockfile Python di `reference/frappe`.
- Oracle (Frappe v16.63.1) menyanitasi HTML dengan `nh3` 0.3.7. Versi itu bukan pilihan upstream, tetapi bawaan image
  dasar yang dipakai ulang: `oracle/build.sh:26` (`REUSE_IMAGE` bawaan `frappe/erpnext:v16.51.1`, diteruskan sebagai
  `--build-arg` ke mode `workdir` maupun `reuse`). Di server ini `ORACLE_BUILD_DIR` di-set, jadi mode yang dipakai
  `workdir` (`oracle/build.sh:25`): `oracle/Containerfile.base-workdir:6-7` (`ARG REUSE_IMAGE`, `FROM ${REUSE_IMAGE}`),
  dengan `pip install -e apps/frappe` di `oracle/workdir-build.sh:9` dan `oracle/Containerfile.base-workdir:19`. Mode
  alternatif `reuse` (`oracle/Containerfile.base-reuse:6-7`, `pip install` di `:20`) berperilaku sama. Langkah
  `pip install -e` tidak menaikkan dependency yang sudah memenuhi pin. Menurut SBOM wheel-nya, nh3 0.3.7 adalah
  pembungkus PyO3 untuk **ammonia 4.1.4**, html5ever 0.39.0, markup5ever 0.39.0, web_atoms 0.2.6, cssparser 0.37.0,
  tendril 0.5.1, string_cache 0.9.0, dan url 2.5.8.
- **nh3 0.3.8** (PyPI, 17 November 2026) membungkus **ammonia 4.2.5 + html5ever 0.40.1** (SBOM wheel
  `nh3-0.3.8.dist-info/sboms/nh3.cyclonedx.json`: juga markup5ever 0.40.0, cssparser 0.38.0, web_atoms 0.3.0,
  string_cache 0.11.0, tendril 0.5.1, dan **url 2.5.8**). Instalasi baru v16.63.1 hari ini mendapat versi itu. Di
  eksperimen orchestrator (ammonia 4.1.9 dan 4.2.5 di workspace yang sama, **keduanya dengan url 2.5.9**), keluaran
  4.1.9 identik dengan 4.2.5 pada corpus 285 masukan, 22 kasus tambahan, dan 79 probe; satu-satunya selisih ada di
  data timing. Jadi opsi B sama dengan perilaku instalasi baru v16.63.1 pada corpus dan probe, **kecuali** kelas `^`
  di path URL `url()` CSS: nh3 0.3.8 masih memakai url 2.5.8 (`^` dibiarkan), Karat url 2.5.9 (`^` menjadi `%5E`;
  lihat butir url di bawah). DEV-27 adalah selisih terhadap nh3 0.3.7 lama yang terbawa image oracle; terhadap nh3
  0.3.8 yang tersisa hanya kelas url itu.
- M3-D8 semula memutuskan Karat memakai ammonia `=4.1.4` supaya `_server_messages` (setiap `msgprint` melewati
  `clean_html`) dan nilai field tersimpan (`_sanitize_content`) identik byte demi byte.
- Saat dependency ditambahkan (8 Des 2026), `cargo deny check` menolak ammonia 4.1.4 karena empat advisory
  (advisory-db lokal: 0157 dan 0158 diperbaiki di ≥ 4.1.7, 0373 di ≥ 4.1.8, 0533 di ≥ 4.1.9; tidak ada advisory untuk
  4.1.9):
  - RUSTSEC-2021-0157: kutip di `url()` CSS tidak di-escape, sehingga CSS bisa disisipkan. Berlaku bila atribut
    `style` diizinkan dengan `filter_style_properties`, yaitu konfigurasi `sanitize_html` Frappe. Koreksi: 4.1.4 sama
    sekali tidak memproses `url()` CSS (`ammonia-4.1.4/src/style.rs` tidak meng-import `url::Url`; penulisan ulang
    URL di `url()` baru masuk 4.1.5 menurut CHANGELOG ammonia). Jalur injeksi kutipnya tidak ada di 4.1.4 walau
    advisory-db menandainya terkena; selisih `url()` di DEV-27 berasal dari fitur 4.1.5 ditambah perbaikan 4.1.7/4.1.8.
  - RUSTSEC-2021-0158: XSS lewat `animateMotion`, `animateTransform`, dan `animateColor`. Ketiganya ada di
    `svg_elements` Frappe. Ini satu-satunya XSS 4.1.4 yang terbukti di konfigurasi Frappe: corpus oracle
    (`crates/karat-core/tests/data/html.oracle.json`, nh3 0.3.7) di `sanitize_svg` mempertahankan
    `<animateMotion attributeName="href" to="javascript:alert('X')">`. Pemanggil `sanitize_svg` adalah
    `core/doctype/custom_icon/custom_icon.py:35` (Custom Icon; izin `custom_icon.json` hanya System Manager).
  - RUSTSEC-2026-0373: `URL(` huruf besar lolos saringan skema.
  - RUSTSEC-2026-0533: mutation XSS lewat MathML/SVG yang bertukar namespace. `math`, `mi`, dan `svg` diizinkan
    Frappe. Koreksi: `foreignObject` **tidak** diizinkan (allowlist `crates/karat-core/src/html/allowlist.rs` tidak
    memuatnya; `utils/html_utils.py:208` menyebut `sanitize_svg` membuangnya).
- url 2.5.8 terkena RUSTSEC-2026-0592 (`Url::origin` stack overflow), jadi Karat memakai url 2.5.9. Koreksi: versi ini
  **tidak** tanpa selisih keluaran. url 2.5.9 menambah `^` ke himpunan PATH (`url-2.5.9/src/parser.rs:27`, bandingkan
  `url-2.5.8/src/parser.rs:23`), sehingga `url()` CSS yang dinormalkan ammonia lewat `Url::parse` berubah (`^` menjadi
  `%5E`). Selisih ini terdaftar di DEV-27; url 2.5.9 tetap dipakai karena advisory 2.5.8. Kelas ini juga berselisih
  dengan nh3 0.3.8, karena SBOM-nya masih memuat url 2.5.8 (advisory `RUSTSEC-2026-0592` bertanggal 20 November 2026,
  sesudah rilis nh3 0.3.8; `patched = [">= 2.5.9"]`).
- Perbaikannya ada di 4.1.7, 4.1.8, dan 4.1.9 (jalur 4.1) serta 4.2.3 sampai 4.2.5. ammonia 4.1.9 memakai
  html5ever, markup5ever, cssparser, dan tendril yang sama dengan SBOM nh3 0.3.7. 4.1.10 menambah sanitasi URL
  `cite`/`srcset` dan URL di fungsi CSS bersarang; itu perubahan keluaran tambahan tanpa advisory.

## Opsi

| Opsi | Isi | Paritas | Keamanan | Konsekuensi |
| --- | --- | --- | --- | --- |
| A | ammonia 4.1.4 persis (M3-D8 apa adanya), empat advisory di-`ignore` di `deny.toml` | Identik penuh dengan oracle yang berjalan | Karat mewarisi XSS nyata 0158 di `sanitize_svg`, plus advisory lain yang tertera untuk 4.1.4 | Pengecualian advisory permanen di dua alat CI (`scripts/ci.sh:105-109`: `cargo deny check`, `cargo audit`; NFR-1 `SPEC.md:460`) sampai image oracle naik nh3 |
| B | ammonia 4.1.9 (rilis pertama jalur 4.1 dengan keempat perbaikan, dependency identik dengan SBOM nh3 0.3.7) | Identik kecuali 20 pasangan masukan/fungsi di corpus dan kelas selisih di luar corpus (DEV-27): `url()` CSS selalu dikutip dan disaring skemanya, `URL(` tanpa peka huruf, animasi SVG diperiksa `attributeName`, normalisasi URL url 2.5.9 | Advisory yang diketahui tertutup | DEV-27. Nilai tersimpan berbeda hanya untuk konten dengan `url()` di `style` atau animasi SVG. Keluaran sama dengan nh3 0.3.8 (instalasi baru) pada corpus dan probe, kecuali kelas `^` di path `url()` CSS (url 2.5.9 Karat, url 2.5.8 nh3 0.3.8) |
| C | ammonia 4.1.10 atau 4.2.x terbaru (4.2.6) | Selisih lebih banyak: `cite`, `srcset`, dan perubahan fungsi CSS bersarang (`image-set(url(...))` ikut disaring, serialisasi `expression(alert(1))` dan `image-set(url('x.png') 1x)` yang terlihat di oracle berubah); 4.2.x juga bisa menaikkan html5ever | Sama dengan B, plus perbaikan non-advisory dan perbaikan waktu kuadratik yang hanya untuk tabel (4.1.10) | Paritas lebih rendah tanpa alasan advisory; mengubah bug yang terlihat di oracle melanggar CLAUDE.md "Gaya port" |

## Keputusan

Opsi **B**: `ammonia = "=4.1.9"` dengan transitif sama dengan SBOM oracle (html5ever 0.39.0, cssparser 0.37.0) dan
url 2.5.9. `deny.toml` tidak memuat `ignore` advisory. `Cargo.toml`, `Cargo.lock`, dan `deny.toml` tidak berubah oleh
keputusan ini. Alasannya:

- B adalah perilaku instalasi baru v16.63.1 (nh3 0.3.8 = ammonia 4.2.5, keluaran identik 4.1.9 pada corpus dan
  probe, kecuali kelas `^` url 2.5.9), dan pin upstream `nh3~=0.3.2` menerima versi itu. A mematok Karat ke nh3
  lama yang terbawa image, dengan XSS nyata.
- Selisihnya sempit, terukur, dan diuji tetap terdaftar (`crates/karat-core/tests/html_oracle.rs`, `DEV27`). Uji itu
  gagal bila daftar basi.
- Pola ini sama dengan keputusan M3 U5/DEV-25: bug upstream yang menyentuh keamanan tidak ditiru.
- C mengubah bug serialisasi CSS yang terlihat di oracle tanpa alasan advisory.

Panel menolak usul mematok `nh3==0.3.7` di Containerfile oracle: itu mematok oracle ke versi ber-advisory. Assert
versi nh3 yang direncanakan di uji corpus (handoff K1, belum dikerjakan) cukup untuk mendeteksi pergeseran.

**Kebijakan advisory berikutnya.** Bila advisory baru mengenai ammonia yang dipakai, naik ke patch 4.1.x terendah
yang memperbaikinya. Selisih non-advisory yang ikut terbawa didaftar di `DEV27`. Advisory tidak pernah di-`ignore` di
`deny.toml` maupun `cargo audit`. Versi juga naik bila nh3 di image oracle berubah; versi tidak lagi menunggu naik tag
upstream (pin upstream longgar, jadi tag tidak menentukan versi nh3).

**Syarat keluar.** Bila oracle dibangun ulang dengan nh3 ≥ 0.3.8 (image dasar baru atau naik tag), pindah ke ammonia
`=4.2.5` dengan transitif sesuai SBOM nh3 0.3.8 (html5ever 0.40.1, markup5ever 0.40.0, cssparser 0.38.0, web_atoms
0.3.0, string_cache 0.11.0), **kecuali url**: url tetap ≥ 2.5.9 karena RUSTSEC-2026-0592, padahal SBOM nh3 0.3.8
memuat url 2.5.8, dan advisory tidak pernah di-`ignore`. Lalu bangkitkan ulang corpus. Setelah itu DEV-27 menyempit
ke kelas url (`^` menjadi `%5E` di path `url()` CSS) dan baru ditutup penuh bila SBOM nh3 oracle memuat url ≥ 2.5.9.
Uji `html_oracle.rs` akan meng-assert `versions.nh3 == "0.3.7"` supaya pergantian itu tidak terlewat (handoff K1,
belum dikerjakan).

## Risiko terkait: CPU kuadratik

Sanitasi masukan HTML besar berwaktu kuadratik, baik di 4.1.9 maupun di oracle: masukan ±720 KB butuh ±4,5 detik.
Perbaikan 4.1.10 hanya untuk tabel ber-foster-parenting, jadi bukan alasan memilih C. Jalur Guest (sanitasi
`form_dict` S-HTTP-11, body sampai 25 MiB) akan dimitigasi S13 dengan `spawn_blocking` dan semaphore tanpa mengubah
keluaran (handoff K7, belum dikerjakan; stub S-HTTP-11 masih di `crates/karat-http/src/pipeline.rs:650`). Jalur
terautentikasi `_sanitize_content` menjadi item M4. Rincian: `docs/m3/plan.md` bagian 9.

## Hal terkait yang tidak bisa dipatok persis (DEV-28)

`is_json` (`json.loads`) melempar `RecursionError` bila nesting JSON terlalu dalam. CPython 3.14 menentukannya dari
sisa stack C, bukan hitungan tetap. Di oracle, batasnya bergeser antara 52146 dan 52181 bergantung pada jalur
pemanggil, dan angka `Stack overflow (used N kB)` bergeser antara 8152 dan 8160. Karat memakai batas tetap: nesting
52145 lolos, 52146 `RecursionError`, pesan `used 8156 kB`. Batas ini dicatat sebagai DEV-28. Tidak ada keputusan yang
ditunggu untuk bagian ini.

## Adendum 23 Desember 2026: 4.1.11 (K-M6-60)

Karat naik dari ammonia 4.1.9 ke 4.1.11 menurut aturan opsi B, tanpa keputusan baru. Dependency-nya tidak berubah.
Keluarannya hanya berbeda di nilai yang disentuh perubahan 4.1.10 dan 4.1.11 (diperiksa dengan 240.000 dokumen acak);
daftar `DEV27` diperbarui. Taksiran biaya di `html::guard` tetap batas atas, jadi tidak diubah.
