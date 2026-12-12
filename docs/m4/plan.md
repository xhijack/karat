# M4: rencana implementasi

Draft rencana untuk SPEC "M4: Desk untuk user biasa (Gate 2)" (`SPEC.md:540-550`), disusun 11 Des 2026 dari tujuh
catatan riset `docs/m4/{boot,www,list,files,realtime,bench,acceptance}.md` dan kritik [gaps.md](gaps.md). Format
mengikuti [docs/m3/plan.md](../m3/plan.md). Status: **diterima orchestrator 11 Des 2026** (revisi 1). Keputusan
bagian 1 (U1, U2, U3, U4a, U4b, U5, U6, U7) diterapkan dengan kolom "Usulan" (lihat catatan di bagian 1). Pola M2/M3
tetap berlaku: atas arahan "lanjutkan development", orchestrator memakai kolom "Usulan" sebagai default, dan user boleh
mengubahnya kapan saja. Tahap S1 menyalin bagian 2 yang diterima ke `docs/m4/decisions.md` (format
`docs/m3/decisions.md`) dan menulis `docs/m4/interfaces.md`. Sejak itu dokumen ini menjadi acuan urutan kerja dan
kepemilikan file.

Lingkup "Dikerjakan" (`SPEC.md:542`): FR-DESK-1 sampai 6 dengan permission penuh, FR-API-6 sampai 8, FR-RT-1 sampai 4,
controller File (`SPEC.md:410`), dan penghapusan stub M1. Ditambah sisa 22 butir review L1 (K32,
`docs/m3/handoff-keputusan.md` Adendum 6).

### Riwayat revisi

- **11 Des 2026, draft awal**: disusun dari tujuh catatan riset dan `gaps.md`.
- **11 Des 2026, revisi 1**: hasil review independen tiga lensa atas HEAD `2db826c`. Setiap isu diverifikasi dulu ke
  kode Karat, `reference/frappe`, `docs/`, atau oracle (baca saja) sebelum diterapkan. Tidak ada isu yang ditolak
  utuh; lima diterapkan dengan modifikasi (alasan di bawah).
  - **Lensa kelengkapan acceptance dan registri (R1–R14).** Diterapkan: R1 (E-21 di U2, aturan 5 dan 7 M4-D13), R3
    (ketegasan mengikuti `KARAT_MILESTONE`), R4 (penjaga `KARAT_URL_B`, log proses B, R12/R13 jadi uji cargo, log
    D-4 socket), R5 (audit G12 tanpa jalan keluar "dihindari"), R6 (U4 dipecah; S-WWW-02/04 di-port), R7, R8, R9,
    R10 (S-DESK-07 cadangan, aturan guard Jinja), R11, R12 (`todo_registry`, aturan commit stempel,
    `upstream-map.md` lewat handoff), R13 (data mentah bench, `check-m4-docs.sh`, kriteria rekomendasi), R14.
    **R2 dengan modifikasi**: kolom "Kelas" di bootstrap dan hitungan ±40 baris diterima. Baris S-PERM-01 dan
    S-DOC-12 tidak dipecah per pemilik, karena penanda `STUB`-nya ada di titik guard generik
    (`karat-perm/src/hooks.rs:call_has_permission`, `karat-doc/src/guard.rs`, `dispatch.rs`), sehingga pemecahan
    hanya memindah konflik ke satu baris kode. Sebagai gantinya, baris milik banyak tahap disunting hanya oleh agen
    gerbang per gelombang dari catatan handoff (M4-D22). **R6 dengan modifikasi**: port S-WWW-02/04 dipegang S14
    (gelombang 3), bukan S7, supaya gelombang 1 tidak bertambah tahap XL. Temuan tambahan saat verifikasi: S-HTTP-21
    bagian (c) berjangkar FR-API-1 M3 (`SPEC.md:336`), yang bukan jangkar sah E-15, jadi masuk U4b. Perluasan aturan 5
    harus masuk di gelombang 1 (S1), karena S7 sudah menulis S-WWW-12 di gelombang 1.
  - **Lensa kelayakan kerja paralel (F-01–F-23).** Diterapkan: F-01 (tag `@M4` Playwright), F-02, F-03, F-04 (kunci
    oracle `flock`; S5 dan S6 dipecah a/b; jendela G1 dijalankan agen gerbang), F-05, F-06 (uji kering fixture v4),
    F-07 (digabung dengan FID-4), F-09, F-10, F-11 (aturan berhenti M4-D20), F-12 (perkiraan dikoreksi galat M3), F-13,
    F-14 sampai F-18, F-19, F-20 sampai F-23. **F-05 butir (c) dipersempit**: `--check` hanya menolak bentuk sisip
    langsung; bentuk lain ditangkap penjaga counter saat jalan. **F-08 dengan modifikasi**: pengukuran dasar dikerjakan
    tahap B0 sebelum gelombang 1. S17 tetap di gelombang 3, tetapi B7–B10/B5 dikerjakan di gelombang 3 sebelum G3,
    sehingga direview di G3. S17 tidak dipindah ke gelombang 1–2, karena keduanya sudah 6 agen.
  - **Lensa kesetiaan upstream (FID-1–FID-4).** Diterapkan: FID-2 (tulisan widget dan `last_synced_on`; koreksi
    `boot.md` K-a), FID-3 (DEV-39), FID-4 (`FsUndo` tiga cabang). **FID-1 dengan modifikasi**: dekorator `@rate_limit`
    per fungsi tidak di-port di M4, karena pembatasan masuk FR-AUTH-7 M5 (`SPEC.md:330`, seperti S-HTTP-13). Sebagai
    gantinya, POST `send_login_link` dijawab D-4 utuh di kedua cabang (S-AUTH-15), sehingga tidak ada divergensi diam.
    Skenario POST FR-API-8 dibatasi ke `logout`, `web_logout`, dan `upload_file`.
  - Koreksi catatan riset: `boot.md` K-a (`user_limited` ternyata memicu widget lewat workspace System) dan
    `gaps.md` (hitungan baris registri, `unbounded_depth`), masing-masing dengan catatan koreksi bertanggal.
- **11 Des 2026, sesudah G1**: keputusan orchestrator K-G1-1 sampai K-G1-7 dicatat di [decisions.md](decisions.md)
  bagian "Keputusan orchestrator sesudah G1 (11 Des 2026)": B11 masuk lingkup S17 (M4-D15 diperluas), `roxmltree`
  untuk Custom Icon S6b, DEV-40, perbaikan G1-fix (normalizer nama hash dbdiff penuh dan cookie jar harness),
  penyerahan S-AUTH-14/S-DESK-05 (e) dan S-DOC-18 ke S14, serta `owners.tsv` gelombang 2. Keputusan itu berlaku sebagai
  bagian rencana ini untuk butir yang disebut; isi bagian lain dokumen ini tidak diubah.
- **12 Des 2026, di G2 dan sesudah gelombang 3**: keputusan orchestrator K-G2-1 sampai K-G2-9 (bagian "di G2") dan
  K-W3-1 sampai K-W3-9 (bagian "sesudah gelombang 3") di [decisions.md](decisions.md) berlaku sebagai bagian rencana
  ini untuk butir yang disebut (entri ini ditambahkan G4-fix, review G4 D-7; sebelumnya kedua bagian itu hanya
  menyatakan menggantikan teks M4-D* dan bagian 3.2 tanpa entri riwayat revisi, padahal [decisions.md](decisions.md)
  menyatakan plan.md menang bila berbeda). Teks lama yang digantikan antara lain: skenario `write/file/settings_reset`
  S10 (bagian 3.2) ditunda ke M5 (K-G2-7); `crates/karat-http/src/mimetypes.rs` pemilik S11 tidak dibuat, tabel
  `mimetypes` dari `scripts/gen-mimetypes.sh` (K-W3-2); urutan cek header `get_user_info` menjadi DEV-41 (K-G2-4) dan
  kebocoran berkas privat lewat varian huruf `file_url` menjadi DEV-42 (K-W3-1); asersi realtime `require`/`expect_none`
  ke S15 (K-G2-6) dan opsi `forbid` ke G3-fix-h (K-W3-8). Isi bagian lain dokumen ini tidak diubah.
- **12 Des 2026, sesudah G2**: keputusan orchestrator K-G2-10 sampai K-G2-13 dicatat di [decisions.md](decisions.md)
  bagian "Keputusan orchestrator sesudah G2 (12 Des 2026)": `e2e-karat` paralel dengan `difftest` di `scripts/ci.sh`
  dan waktu tunggu realtime yang hanya boleh dipendekkan dengan bukti (G2-fix, run pembanding G3; M4-D3), batas waktu
  B11 (3 jam dinding atau ±800 baris produksi Rust, didahului profil), `--check` fatal untuk langkah realtime oleh G3
  (K-G2-6 dipersempit), serta temuan review G2 di path gelombang 1–2 untuk G2-fix dengan P4 S13 dibawa ke M7.
  `owners.tsv` diregenerasi untuk gelombang 3, G2-fix, dan G3 (bagian "Perubahan keputusan" decisions.md). Keputusan
  itu berlaku sebagai bagian rencana ini untuk butir yang disebut; isi bagian lain dokumen ini tidak diubah.
- **12 Des 2026, sesudah G3**: keputusan orchestrator K-G3-1 sampai K-G3-12 dicatat di [decisions.md](decisions.md)
  bagian "Keputusan orchestrator sesudah G3 (12 Des 2026)": `flate2` untuk `/ObjStm` di pemindai PDF (sisa C-3,
  G3-fix), S-DESK-03 dipersempit ke Excel dan `export_in_background` dengan bagian lain berjangkar M7, S-DESK-04 tetap
  baris sendiri, DEV-43 (ambang kedalaman Custom Icon) dan DEV-44 (C-6, berkas yatim sesudah rollback unggahan),
  `e2e-oracle` paralel dengan `rust` dan opsi skema `forbid` untuk langkah realtime (G3-fix-h), 413 nginx untuk body di
  atas 50 MiB (G3-fix), batas waktu B12 (profil jalur API key T6), T1 c=1 sebagai rentang, temuan M7 tetap M7, dan GHSA
  DEV-25/DEV-42 menunggu user. `owners.tsv` diregenerasi untuk gelombang 4 (S16, G3-fix, G3-fix-h, G4; bagian
  "Perubahan keputusan" decisions.md). Keputusan itu berlaku sebagai bagian rencana ini untuk butir yang disebut; isi
  bagian lain dokumen ini tidak diubah.
- **13 Des 2026, sesudah G4**: keputusan orchestrator K-G4-1 sampai K-G4-8 dicatat di [decisions.md](decisions.md)
  bagian "Keputusan orchestrator sesudah G4 (13 Des 2026)": review G3 A-6 tidak lagi ditiru (DEV-45, masker menurut
  kolom sumber juga untuk field ber-alias; kandidat GHSA DEV-25, DEV-42, DEV-45), waktu CI gladi resik M4 41,5 menit
  diterima untuk penutupan dengan rincian dan usulan sebagai butir Gate 2, E-20 sebagai usulan (T3 dan T6 sasaran
  sementara ≥ 1,5× dengan p99 < oracle, T1 c=1 rentang), kandidat B12 kecil ke M7, U1–U7 diputuskan ORCH atas delegasi
  dengan acceptance 3 "lulus bersyarat", sisa artefak yang ditolak izin sebagai tindakan manual user, serta S18 dipecah
  S18a (paralel dengan G4-fix) dan S18b (bench resmi, tiga run, commit stempel, laporan final) dengan perbaikan
  integrasi kecil bertag G5. `owners.tsv` diregenerasi untuk gelombang 5 (G4-fix, S18, G5; bagian "Perubahan
  keputusan" decisions.md). Keputusan itu berlaku sebagai bagian rencana ini untuk butir yang disebut; isi bagian lain
  dokumen ini tidak diubah.

Acceptance M4 yang dikejar:

1. **E2E sebagai user terbatas** (`SPEC.md:546`): hanya DocType yang diizinkan yang terlihat, Link autocomplete jalan,
   submit dan cancel `KT Submittable`, upload lampiran. Definisi mesin di M4-D2 dan bagian 5.3.
2. **Dua browser** (`SPEC.md:547`): perubahan dokumen di satu sisi muncul di sisi lain lewat realtime, termasuk lintas
   proses Karat (FR-RT-4).
3. **`docs/stubs.md` tanpa stub M1** (`SPEC.md:548`), dibaca menurut E-15 ([ADR 0003](../adr/0003-stub-m1-melewati-m4.md)
   B+, masih menunggu persetujuan user). Ada empat syarat:
   - (1) bagian ≤ M4 hilang;
   - (2) setiap baris tersisa berjangkar `SPEC.md:<baris>` atau D-12, atau terdaftar sebagai pengecualian biaya
     bernama. Baris permanen berjangkar non-goal atau NFR-1 diusulkan lewat E-21 (U2);
   - (3) setiap baris punya kelas guard (D-4 atau "diam");
   - (4) E2E `user_limited` dan difftest `desk/` bebas 5xx dan bebas log `Karat M1:`. Tafsirnya diusulkan lewat E-18
     (U2).

   Cek mesinnya ada di bagian 4.3.
4. **`docs/bench.md` berisi hasil NFR-2** (`SPEC.md:549`, `:461`). Hasilnya dilaporkan dengan protokol tetap. Bila
   target 3× tidak tercapai, angkanya direvisi lewat Gate 2 sesuai `SPEC.md:456`, bukan dijadikan alasan menunda.
5. **Laporan Gate 2** (`SPEC.md:550`): kecepatan aktual, biaya, daftar deviasi, serta rekomendasi lanjut atau berhenti
   (bagian 11). Kelengkapan unsurnya diperiksa `scripts/check-m4-docs.sh` (M4-D23).
6. **DoD CLAUDE.md** (cek mesin di M4-D23):
   - `KARAT_MILESTONE=M4 scripts/ci.sh full` lulus untuk HEAD akhir tiga kali berturut-turut (pola K31). Commit stempel
     sesudahnya hanya menyentuh `docs/`, `CHANGELOG.md`, dan `CLAUDE.md`, lalu `scripts/ci.sh rust` dijalankan untuk
     HEAD akhir;
   - `docs/stubs.md`, `docs/deviations.md`, dan `docs/upstream-map.md` mutakhir;
   - `CHANGELOG.md` bagian M4 ada;
   - tidak ada `TODO` tanpa nomor issue (`crates/karat-cli/tests/todo_registry.rs`);
   - laporan ditulis.

## 0. Ringkasan

- **20 tahap dalam 5 gelombang, ditambah dua langkah pra-gelombang dan 4 gerbang integrasi (G1–G4).** S5 dan S6
  dipecah a/b supaya tidak ada agen yang hidup melintasi jendela oracle G1 (F-04).
  - Pra-gelombang, serial: bootstrap `-s ORCH` (dokumen, `owners.tsv`, kolom "Kelas" registri), lalu B0
    (pengukuran dasar NFR-2 build release, M4-D15).
  - Gelombang 1, fondasi dan awal jalur kritis:
    - S1 kontrak dan alat;
    - S2 fixture v4, pemulihan berkas, uji kering, dan kunci oracle;
    - S3–S4 harness (S4 juga spike socketioxide);
    - S5a boot I (hook izin Desk, `NavCtx`, halaman desktop) dan S6a boot II (fungsi murni, sidebar);
    - S7 mesin website minimum.
  - G1: jendela eksklusif fixture v4, dijalankan agen gerbang dengan prosedur S2.
  - Gelombang 2, fitur Desk inti: S5b widget dan skenario v4, S6b boot diganti, S8 Link, S10 upload dan File,
    S12 realtime, S13 docinfo.
  - Gelombang 3: S9 list dan aksi massal, S11 penyajian berkas, S14 registri stub, pipeline, dan web block, S15 sisa
    L1, S17 bench.
  - Gelombang 4: S16, integrasi acceptance (E2E di dua target dan suite `desk/`).
  - Gelombang 5: S18 penutupan, pengukuran NFR-2 resmi, laporan Gate 2, dan tiga run CI.
- **Jalur kritis**: S1 (kontrak, modul hook, dependency `sha1`) → S5a N1 (`NavCtx` dan hook izin Desk) → G1 → S6b N5
  (boot diganti) → G2 → S16 → S18.
  - Semua E2E menunggu boot non-Administrator. `GET /desk` sebagai `user_limited` sekarang 501 [K], dan token CSRF baru
    dibuat sesudah boot (`frappe/www/desk.py:get_context` 58–65, gaps V2).
  - Cabang yang ikut menentukan E2E upload: S10 → S13 (docinfo ber-Comment) → S11 (`/private/files`).
- **Perkiraan ukuran** (bagian 8):
  - produksi ±21–27 ribu baris setelah tumpang tindih ±1,5–2 ribu dikurangi (naik dari draft karena port web block
    S-WWW-02/04, `FsUndo`, penjaga harness, dan S16 ukuran M);
  - dikoreksi galat perkiraan baris M3 (realisasi 1,22–1,44× rencana M3): **±26–39 ribu baris**;
  - uji ±11–13 ribu baris;
  - ±135–155 file skenario dan 9 spec Playwright baru.
- **Perkiraan waktu**:
  - Laju M3: +23,1 ribu baris produksi dalam 24,2 jam aktif, atau 4,2 H termasuk tiga gelombang review
    (`docs/m4/bench.md` 3.2). Laju itu ±5,5 ribu baris per H, sudah termasuk gerbang dan review.
  - Angka mentah: ±3,8–4,9 H kode dan review, ditambah ±0,3–0,5 H (uji kering dan jendela fixture, B0, build release,
    CI M4 yang lebih panjang, tiga run penutupan): **±4,1–5,4 H**.
  - **Dikoreksi galat baris M3**: ±4,7–7,1 H ditambah ±0,3–0,5 H, jadi **±5,0–7,6 H** (±28–43 jam aktif, ±4–6 hari
    kalender). Biaya setara API ±$1.500–2.250. Waktu serial gerbang dianggarkan ±2–3 jam per gerbang di dalam angka
    ini.
  - Rasio terhadap revisi Gate 1 (2,5–3 H, `docs/gate1.md` bagian 9): mentah 1,4–2,2×, terkoreksi 1,7–3,0×. Ujung
    atas menyentuh ambang 3×. Ambang CLAUDE.md berlaku per FR (bagian 8), tetapi di tingkat milestone angka ini menjadi
    sinyal yang dilaporkan di Gate 2 terhadap realisasi.
- **Keputusan yang menentukan bentuk rencana**:
  - U1 fixture v4: tanpa itu, bukti negatif "hanya DocType diizinkan", lapisan sidebar, berkas seed, dan 13 butir
    K32 (gaps G11) hanya teruji lewat unit atau DB.
  - U2 E-21: tanpa jangkar non-goal/NFR, baris permanen S-WWW-12, Flow*, dan S-QUERY-07 tidak punya bentuk sah.
  - U3 lingkup website: non-goal `SPEC.md:74` berhadapan dengan S-WWW-01 M4.
  - U4a/U4b: ADR 0003 menandai S-WWW-02/04 "masuk rencana M4" (diusulkan port). Gerbang stub M4 hanya bisa hijau
    bila baris U4b tanpa jangkar SPEC diterima sebagai pengecualian.
  - U5 dependency berat untuk berkas.
  - Keputusan orchestrator M4-D3 (tag `@M4` dan ketegasan per `KARAT_MILESTONE`), M4-D4 (aturan oracle hidup, E2E
    ber-seri, tulisan widget), M4-D6 (widget workspace K-a masuk M4), dan M4-D21 (kunci oracle dan penjaga counter).

## 1. Keputusan yang ditunggu dari user

Butir di bawah mengubah oracle, menjadwal ulang registri yang dikunci acceptance, mengubah tafsir SPEC, menambah
dependency berat, atau menyentuh keamanan. Agen tidak boleh memutuskannya sendiri. Pola M2/M3 berlaku: atas arahan
"lanjutkan development", orchestrator memakai kolom "Usulan" sebagai default, dan user dapat mengubahnya kapan saja.
Keputusan lama yang masih menunggu user tetap terbuka dan tidak diulang di sini:

- E-14 dan E-15;
- pengecualian biaya S-DOC-13, S-DOC-15, S-DOC-20;
- laporan GHSA DEV-25;
- push ke remote.

Tidak ada butir yang mengubah D1–D14 atau menyentuh Q1–Q5.

**Catatan orchestrator, 11 Des 2026.** Atas arahan "lanjutkan development", U1, U2, U3, U4a, U4b, U5, U6, dan U7
diterapkan sesuai kolom "Usulan". Keputusan ini dilaporkan ke user dan dapat diubah kapan saja; perubahan sesudahnya
dicatat di `docs/m4/decisions.md` dengan tahap yang terdampak. Butir yang memerlukan putusan final di Gate 2 (U4b,
E-20 dari U7, dan risiko diterima U6) tetap berlabel "usulan, menunggu Gate 2" di registri dan laporan.

| # | Pertanyaan | Usulan | Bila ditolak |
| --- | --- | --- | --- |
| U1 | **Fixture v4** (isi gabungan di S2: DocType baru `KT Restricted`, `KT Attach` (+ `KT Attach Row`), `KT Attach Public`, `KT Sub Hash`, `KT Sub NoSubmit`, `KT Link V4` (+ Row), `KT Rule V4`/`KT Rule Err`/`KT Rule Col`, `KT Time Parent` (+ Row), `KT V4 Misc`, `KT Json Name`, `KT Search Parent` (+ Row), `KT Single V4`, `KT Owned Export`; workspace, sidebar, dock, dan dashboard KT (boot B1–B13); seed File di disk; user baru `user_perm2@example.com` dan `user_nosettings@example.com`). Uji kering di gelombang 1 lebih dulu: image kandidat (hanya lapis fixture, tidak menggantikan oracle hidup) dan container sementara pola `roundtrip.sh` atas salinan DB. Lalu satu jendela eksklusif oracle 45–60 menit di G1: rebuild image, migrate, snapshot v4, `fixtures/files.tar`, rekam ulang boot. Harness boleh mengosongkan `public/files` dan `private/files` container oracle, tetapi hanya di jendela pemulihan | Setuju. DocType v1–v3, seed lama, counter, User Permission `user_perm`, dan DNR lama tidak diubah; variasi izin memakai `user_perm2` (kritik C13). Semua DocType baru bernama hash, Prompt, field, UUID, atau `format` tanpa `#`, sehingga tidak menyentuh `tabSeries`. DNR baru hanya di DocType baru | Bukti negatif hanya lewat DocType inti (Error Log, DocType). Lapisan sidebar, dock, dan Custom Sidebar hanya teruji dengan workspace inti. `/files` dan `/private/files` hanya teruji unit/DB ditambah E2E upload. 13 butir K32 yang butuh F2/F5–F12 (gaps G11) tidak punya skenario end-to-end, sehingga harus dipindah ke M5 dengan alasan (melanggar semangat K32). E2E KT Submittable hanya bisa dijalankan di CI |
| U2 | **Errata E-16..E-19 dan E-21**: E-16 FR-DESK-5 `validate_link` → `frappe.client.validate_link_and_fetch` (Desk v16, gaps V6). E-17 FR-DESK-6 "Workspace Sidebar" → `Sidebar` + `Custom Sidebar` + `Dock` (Workspace Sidebar adalah arsip mati, V12). E-18 tafsir syarat (4) E-15: nol 501, nol log `Karat M1:`, nol 5xx khusus Karat; 5xx yang meniru oracle (7 dari 17 file `desk/`) didaftar di laporan Gate 2. E-19 FR-API-8: himpunannya adalah semua fungsi whitelisted `allow_guest` + `methods=["POST"]` dalam lingkup M4 (minimal `logout`, `web_logout`, `upload_file`, `send_login_link`, `reset_password`, `update_password`); OAuth, Flow, dan Studio di luar lingkup. **E-21** (memperluas daftar jangkar E-15 syarat 2): baris yang D-4 permanen boleh berjangkar non-goal `SPEC.md:73` (Studio, Flow) atau `:74` (modul website), atau NFR-1 `SPEC.md:460` (SQL tidak dirangkai dari input). Kolom "Dihapus di"-nya berbunyi `Permanen (SPEC.md:<n>)`, bukan token milestone palsu. Dipakai S-WWW-12, bagian Flow* S-PERM-01, dan S-QUERY-07 | Setuju kelimanya. S18 menulisnya ke `docs/spec-errata.md`. Aturan 5 diperluas S1 di gelombang 1 dan aturan 7 ditulis S14 (M4-D13) | E-16: tidak mengubah kode (`frappe.client.validate_link` sudah 417 identik), tetapi SPEC tetap menyebut nama yang tidak ada. E-18: langkah ber-5xx tiruan di 7 file `desk/` dipindah ke `read/` (bukan dihapus) supaya syarat (4) terpenuhi secara harfiah. E-19: skenario hanya empat endpoint `www.md`. E-21: S-WWW-12, Flow*, dan S-QUERY-07 harus diajukan sebagai pengecualian biaya bernama (U4b), atau S-QUERY-07 di-port sebagai tiruan 1064 |
| U3 | **Lingkup website** (kritik C16): `SPEC.md:74` (non-goal "Hanya halaman login yang dibuat") berhadapan dengan S-WWW-01 ber-M4 dan "render website umum" di Gate 1 | Port minimum yang dicapai jalur M4: `NotFoundPage`, `NotPermittedPage`, `ErrorPage` (S-HTTP-04), halaman `message` (`respond_as_web_page`), `/me`, `web_logout`, dan `TemplatePage` sempit untuk keenamnya. Path website lain (Web Page, Web Form, Blog, `StaticPage`, `DocumentPage`, `PrintPage`, `ListPage`, Studio) dijawab D-4 permanen: S-WWW-12 `Permanen (SPEC.md:74)` (E-21). DEV-31 hanya merujuk S-WWW-12 | Port mesin website umum menambah ±3–5 ribu baris di luar perkiraan dan Gate 2 bergeser ±0,5–1 H. Tafsir sebaliknya (tidak ada halaman selain login) membuat S-HTTP-04/S-WWW-01 tidak bisa dihapus dan syarat (1) gagal |
| U4a | **S-WWW-02 (footer/web block) dan S-WWW-04 (top bar)**. ADR 0003 menandai keduanya "**Tanpa jangkar, masuk rencana M4**": bagian "Koreksi terhadap draft" mencatat `/login` menjadi 501 bila Website Settings berisi footer atau top bar (`crates/karat-desk/src/www/env.rs:595-611`), padahal halaman login masuk lingkup (`SPEC.md:74`) dan FR-DESK-1 ada di M4 (`SPEC.md:349`). Draft rencana ini sempat memasukkan keduanya ke daftar pengecualian, dan itu mengubah status ADR | **Port** (±900 baris: web block/footer ±600, top bar ±300) oleh S14 di gelombang 3. Skenarionya `isolation: reset`: menulis footer/top bar di Website Settings lalu membuka `/login`, dan hanya dijalankan di jendela gerbang atau CI, karena Website Settings tidak boleh ditulis di oracle hidup. Snapshot tidak diubah, supaya HTML `/login` skenario M1–M3 tetap sama | Pengecualian biaya bernama: `/login` tetap 501 bila Website Settings berisi footer atau top bar. Status kedua baris di ADR 0003 diubah, dan perubahan itu dicatat di laporan Gate 2 |
| U4b | **Pengecualian biaya bernama tambahan** (ADR 0003, E-15 syarat 2; diputuskan final di Gate 2): S-WWW-09 (regex Python di redirect), S-HTTP-13 bagian `monitor`/`enable_frappe_logger`/`read_from_replica`, S-HTTP-19 (MCP), keluarga `dateutil` (S-META-09, S-QUERY-05), bagian `sqlparse.format` S-META-09, S-QUERY-08 bagian (1), S-HTTP-21 bagian (c) (`frappe.get_doc` dengan `name` bukan str/int/None; jangkarnya sekarang FR-API-1 M3 `SPEC.md:336`, yang bukan jangkar sah E-15), S-DESK-03 (ekspor Excel), S-DESK-06 (timsort tipe campuran ≥ 64 item), S-BOOT-29 (Frappe Cloud/Pulse) | Setuju sebagai usulan. Semuanya fail-closed D-4. Untuk S-HTTP-13, ketiga key itu sekarang **diabaikan** (kelas "diam"), jadi S14 lebih dulu menjadikannya D-4 bila truthy (pola `rate_limit`, ±20 baris, uji unit), baru mendaftarkannya. S14 mencatat semuanya di tabel ADR 0003 "Pengecualian biaya bernama" dengan label "usulan M4, menunggu Gate 2", supaya aturan 7 `stub_registry` bisa bergerbang | Baris yang ditolak di-port. Perkiraan: `dateutil` ±1.500–2.500 baris, regex Python ±200 (dependency `fancy-regex`), Excel ±800 (penulis XLSX), timsort `merge_at` ±400, FC/Pulse ±300, `monitor`/logger/replica ±150, `get_doc` nama non-str ±50, MCP belum diukur. Semuanya menambah waktu M4 |
| U5 | **Dependency berat dan deviasi untuk berkas** (files.md 5.2; tanpa jangkar SPEC): pemrosesan gambar PIL (`optimize`, `strip_exif`), PDF rusak (pypdf), ZIP (`unzip_file`, `zip_files`) | (a) Crate `image`, hanya fitur jpeg/png/gif/webp, dengan algoritma upstream. Byte, `content_hash`, dan ukuran berkas berbeda (DEV-35). (b) Parser PDF minimal sendiri tanpa crate, dengan teks pesan sebagai DEV-36. (c) Crate `zip`, hanya fitur deflate; byte ZIP berbeda (DEV-36) | Jalur yang ditolak dijawab D-4 dengan pengecualian bernama Gate 2 (opsi C files.md). Untuk PIL, opsi B ("simpan apa adanya") tidak diusulkan karena EXIF/GPS tidak dibuang (regresi privasi) |
| U6 | **Keamanan realtime yang ditiru**: (a) `list_update` membocorkan nama dokumen ke subscriber yang hanya punya read level DocType (`user_perm`, gaps V3); (b) socket tetap di room lama setelah logout sampai terputus | Tiru keduanya (sumber kebenaran pertama; Desk bergantung pada `list_update`). Catat sebagai risiko diterima di laporan Gate 2, bersama catatan GHSA DEV-25 | DEV-38: event difilter per penerima (cek read dokumen per socket saat emit, ±200 baris, biayanya event × subscriber), dan socket diputus saat logout (±100 baris). Skenario `desk/realtime/after_logout` dan `if_owner_share` menjadi DEV |
| U7 | **Pembanding NFR-2**: oracle apa adanya (gunicorn 2 worker × 4 thread `gthread` di balik nginx, konfigurasi image) atau oracle yang disetel | Apa adanya, karena itu konfigurasi bawaan yang dipatok. Karat diukur dengan build release dan pool 8 (K18). Hasil di bawah 3× dilaporkan dengan usulan revisi angka (E-20) di Gate 2 | Penyetelan oracle mengubah konfigurasi oracle (dilarang bagi agen): butuh jendela rebuild ±30 menit dan definisi "setel" dari user |

## 2. Usulan keputusan M4

Format mengikuti `docs/m3/decisions.md`. Keputusan M1 D-2..D-14, M2-D1..M2-D20, dan M3-D1..M3-D20 tetap berlaku
kecuali diubah di sini. M3-D18 (kerja paralel) diganti M4-D5, M4-D21, dan M4-D22. Bagian ini memuat semua keputusan
orchestrator; yang menunggu user ada di bagian 1.

| ID | Keputusan |
| --- | --- |
| M4-D1 | **Kontrak.** S1 menulis `docs/m4/decisions.md` dan `docs/m4/interfaces.md`. Isinya signature semua antarmuka lintas tahap: `RealtimeSink` di `karat-http/src/bridge.rs` dan `karat_core::realtime::{RealtimeMsg, PublishMode::{Now, AfterCommit}}` (S12 mengimplementasikan); aksi berkas `AfterRollback::Fs(FsUndo::{Remove(PathBuf), Restore{path, bytes}, Move{from, to}})` dan varian `AfterCommit::Fs` di `karat_core::after_commit`, plus job after-commit `frappe.core.doctype.file.file._delete_file_on_disk` dengan user sesi (S10 memakai; files.md 5 butir 5, `file.py:on_rollback` 328-360, `on_trash` 319-326); titik flush per commit `Ctx::flush_after_commit()` (trait di `karat-core`, dipasang pipeline `karat-http`; S12 mengisi badannya, S9 memanggilnya di `delete_bulk`, M4-D10); `karat_desk::nav::NavCtx` (S5a); `karat_desk::www::page::{respond_as_web_page, not_found, not_permitted, error_page}` dan tipe respons `karat_http::response::{Binary, Download, Raw, Redirect}` (S7); `karat_http::multipart` (S10); `karat_doc::file::save_file` dan `karat_doc::comment::add_attachment_comment` (S10); `karat_desk::form::docinfo::{get_docinfo, add_comments}` (S13); submodul `karat_perm::hooks::{core, desk, file, comment, contact, misc}`; skema skenario `Request.multipart`, `fs_check`, langkah `realtime`, `--karat-log`, `KARAT_STUB_REPORT` (S3, S4, S14). Antarmuka harness gelombang 1: `fsrestore::reset_files(side, sites, tar)` (S2), struct `RealtimeStep` di `scenario.rs` (S3), `sio::run_step(&RealtimeStep, &SideCtx) -> StepResult` (S4). S3 meng-commit kerangka titik panggil ketiganya beserta stub dalam dua jam pertama. Tahap penyedia meng-commit signature dalam dua jam pertama; badan sementara memakai jalur D-4 baris stub yang sudah ada. Tahap lain tidak mengubah signature tanpa orchestrator. Sesudah S1 selesai, `interfaces.md` milik ORCH; setiap gerbang mencocokkannya dengan HEAD dan memperbaikinya lewat commit `-s G<n>` (pelajaran K16) |
| M4-D2 | **Definisi acceptance yang bisa diuji mesin.** (1) Spec `desk-user-limited`, `desk-user-perm`, dan `desk-attach` lulus untuk `TARGET=oracle` dan `TARGET=karat` di `ci.sh full`: nol respons ≥ 500, nol error console di luar daftar izin spec, nol baris `Karat M1:` di log `karat serve` kedua proses (H9). Skenario `desk/limited/*` lulus oracle vs Karat. (2) `desk-realtime-two` lulus di kedua target: browser B di Karat lewat proses kedua (`KARAT_URL_B`, port 8023) untuk `list_update`/`doc_update`; langkah `doc_viewers` di satu proses (C6). Untuk `TARGET=karat` spec **gagal** bila `KARAT_URL_B` kosong atau sama dengan `KARAT_URL`, memeriksa bahwa request B menuju port 8023, dan log proses B wajib memuat handshake `/socket.io` dan `getdoc`. Uji cargo `crates/karat-realtime/tests/two_process.rs` (R12 dua proses, R13 dua site dan dua prefix; port ephemeral, prefix Redis acak) berjalan di tahap `rust`. Skenario `desk/realtime/*` lulus. (3) Empat cek bagian 4.3. (4) `docs/bench.md` memuat protokol, versi dan sha256 `oha`, titik T1–T10, memori M1–M4, putusan NFR-2 per butir, usulan revisi bila meleset, serta stempel, git rev, dan sha256 binary release dari data mentah `target/bench/<stamp>/` dengan ringkasan `docs/bench/<stamp>.tsv`. (5) `docs/m4/report.md` bagian "Gate 2" mengikuti kerangka `docs/m4/bench.md` 7.6 dengan data dan kriteria bagian 11. (4) dan (5) diperiksa `scripts/check-m4-docs.sh` (M4-D23). DoD: tiga run `ci.sh full` gerbang M4 berturut-turut untuk HEAD akhir |
| M4-D3 | **Gerbang CI.** Ketegasan mengikuti `KARAT_MILESTONE`, bukan nilai bawaan. `KARAT_MILESTONE` bawaan tetap M3 sampai S18. Bila `MILESTONE < M4`: skenario `milestone: M4` dan spec bertag `@M4` dijalankan dalam mode laporan (exit diabaikan, hasil dicatat di `target/ci/history.tsv` sebagai `difftest:m4 laporan` dan `e2e-karat:m4 laporan`), H5 dan H9 mencetak tanpa menggagalkan, dan `KARAT_STUB_REPORT=1` diekspor (aturan 7–9 dicetak). Bila `MILESTONE ≥ M4`: `KARAT_STUB_REPORT` tidak diekspor (aturan 7–9 tegas), langkah bergerbang yang memunculkan `Karat M1:` diberi `GAGAL D4-LOG` (H5), grep H9 di `e2e-karat.sh` tegas untuk kedua log, dan spec `@M4` bergerbang. **Tag spec**: setiap test di spec M4 memakai `{ tag: '@M4' }`. `scripts/e2e-karat.sh` dan target `e2e` di `Makefile` menjalankan `--grep-invert @M4` secara bergerbang dan `--grep @M4` dalam mode laporan bila `< M4`. Tahap `e2e-oracle` selalu menjalankan semua spec secara bergerbang, karena spec wajib lulus di oracle. Dengan begitu `KARAT_MILESTONE=M4 scripts/ci.sh full` di G4 adalah gladi resik acceptance 3 yang sebenarnya, dan S18 hanya mengganti nilai bawaan. **Gerbang flake** (pelajaran K29): sejak G2 setiap gerbang menjalankan skenario berlabel M4 dengan `--self-check --repeat 3` berpemulihan dan spec `@M4` dengan `--repeat-each=3` di kedua target. Hasil yang berbeda antar-ulangan menjadi isu pemilik dan wajib selesai sebelum gerbang berikutnya; perbaikannya di harness, tanpa melonggarkan perbandingan (pola K29/K31). Anggaran waktu CI full M4 ≤ 35 menit, diukur sejak G1 (G9). S3 mencatat durasi per direktori di laporan difftest. Bila proyeksi di G2 > 35 menit, orchestrator memutuskan menjalankan tahap `e2e-karat` (DB `karat_dev`, port 8021/8023) paralel dengan `difftest` (`karat_difftest`, port 8022) |
| M4-D4 | **Aturan oracle.** (a) Satu jendela fixture v4 di G1 (U1); restart, rebuild, dan `restore_oracle` hanya di jendela gerbang. Langkah terakhir setiap jendela dan setiap `ci.sh full`: `restore_oracle` ditambah pemulihan berkas H3, `fixtures/verify-v4.sql` = 0, `tabSeries` dan `counter` Document Naming Rule sama dengan snapshot, `files-v4.sha256` cocok. Sesudah itu baru kunci jendela dilepas (M4-D21). (b) Oracle hidup: counter `tabSeries` dan sequence tidak boleh bergeser; dokumen baru hanya di DocType bernama hash, Prompt, field, atau UUID, dengan nama/judul `e2e-${uniq}-…` atau `research-m4-…`; seed, Single, DocType, User Permission, dan dokumen konfigurasi tidak ditulis. **Desk yang membuka workspace ber-chart menulis oracle**: `create_dashboard_settings` (insert dan commit `Dashboard Settings/<user>`) dan `update_last_synced_on` oleh worker RQ oracle (`utils/dashboard.py:68-82`). Untuk `user_limited`/`user_perm` itu workspace System; untuk Administrator System, Users, dan Website. Spec dan skenario yang membukanya hanya dijalankan di CI atau jendela gerbang, dan draf spec di oracle hidup tidak membukanya. (c) Spec dan skenario yang membuat KT Submittable (seri `KTS-`), dokumen DocType ber-seri lain, atau dokumen yang menaikkan `counter` Document Naming Rule (termasuk DNR fixture v4) hanya dijalankan ke oracle di CI atau di jendela gerbang. **Bawaan `E2E_SUBMITTABLE` adalah DocType hash**: `KT Ref Doc` di v3 (hash, submittable, KT User submit/cancel = 1) dan `KT Sub Hash` sesudah G1. `scripts/ci.sh` dan jendela G4 mengekspor `E2E_SUBMITTABLE="KT Submittable"`, sehingga bunyi acceptance 1 dibuktikan di CI. Agen yang lupa mengisi env tidak menggeser `KTS-`. (d) Berkas unggahan berisi unik (`${uniq}`) dan dihapus lewat dokumen File; direktori `files` container hanya dikosongkan harness di jendela. (e) Redis oracle hanya disentuh `restore_oracle` di jendela. Observasi socket.io dan login user uji boleh. (f) Endpoint ber-`@rate_limit` (`send_login_link`, `reset_password`) dihitung per IP di Redis oracle, dan semua agen berbagi IP gateway yang sama. Skenario yang memanggilnya sampai badan fungsi wajib `isolation: reset` dengan paling banyak (batas − 1) panggilan per skenario; di oracle hidup hanya sisi tolak (GET). `update_password` dan `reset_password` yang berhasil untuk user uji dilarang di luar skenario `reset`, karena keduanya mengganti password dan memutus sesi (`user.py:380` `clear_sessions(force=True)`). (g) `user_nosettings` hanya dipakai di skenario `reset` atau di jendela, karena `GET /desk` pertamanya menyisipkan dan meng-commit Notification Settings (`boot.py:get_notification_settings` 539-553) |
| M4-D5 | **Kerja paralel.** Port tahap `183NN`, proses Karat kedua `184NN`, DB `karat_m4sNN`, dan `var/sites-karat_m4sNN` (NN = nomor tahap dua digit; S5a/S5b memakai 05, S6a/S6b memakai 06). Gerbang G<n> memakai port `185N0` dan DB `karat_m4gN`; reviewer memakai port `186NN` dan DB `karat_m4rNN`; B0 dan S17 memakai `karat_m4s17`. Instans pribadi tahap dan reviewer berjalan dengan `KARAT_DB_MAX_CONNECTIONS=4` (difftest tetap 8, K18), karena MariaDB 3320 dipakai bersama oracle dengan `max_connections` 151. Gerbang memeriksa `Max_used_connections` < 120. Commit hanya lewat `scripts/commit-own.sh`. **Bawaan skrip diubah** ke `docs/m4/owners.tsv` dalam commit bootstrap `-s ORCH` sebelum gelombang 1 (pesan galat memakai path tabel yang aktif; uji di `commit-own-test.sh`). `COMMIT_OWN_OWNERS` tetap ada untuk uji dan untuk membaca tabel M3. Alasannya: variabel lingkungan yang lupa diisi agen membuat tabel M3 dipakai diam-diam, padahal glob M3 memberi path ke tahap yang salah. Tahap gerbang `G1`..`G4` dan `ORCH` tetap seperti M3 |
| M4-D6 | **Boot dan navigasi** (FR-DESK-1/2/6, boot.md 7.1–7.4). Modul `karat-desk/src/nav/*`. Query lewat `karat_db::query::list::run_list` dengan argumen persis upstream, supaya SQL dan urutan tie MariaDB sama. Tanpa cache Redis tambahan; hasil akhir di hash `bootinfo`. Dependency `sha1`. Rekaman yang tersisa hanya `__messages` (S-BOOT-14) dan `print_css` (S-BOOT-16), masing-masing dengan guard sendiri yang tidak bergantung user. S-BOOT-22 dipecah: S-BOOT-27 (setup wizard, `SPEC.md:389`, K-c), S-BOOT-28 (hook app lain, M6 `SPEC.md:383`), S-BOOT-29 (Frappe Cloud/Pulse, U4b). **K-a masuk M4**: widget data Number Card, Dashboard Chart, dan Dashboard Settings (±1.000 baris), karena workspace user biasa memuatnya (FR-DESK-2: nol error console). `user_limited` dan `user_perm` memicunya lewat workspace System (chart "Notifications By Type", [O] `get_desktop_page`; koreksi `boot.md` K-a). `dashboard_chart.get` meniru `cache_source` (`utils/dashboard.py:14-82`): kunci `chart-data:<chart>` dibaca (di upstream v16.63.1 kunci itu tidak pernah ditulis, hanya dibaca di `:25` dan dihapus di `dashboard_chart.py:384`), lalu job `frappe.utils.dashboard.update_last_synced_on` dengan `synced_on` = waktu enqueue dan `update_modified=False`. Dedup per `job_id` dalam satu request, dijalankan sinkron setelah commit (perluasan DEV-29). `last_synced_on` didaftar volatile di aturan dbdiff dan di langkah `frappe.client.get Dashboard Chart`. `create_dashboard_settings` nyata (insert dan commit, parameter `user` dari klien seperti upstream). **K-b** (editor navigasi) tetap S-HTTP-02 (M6, `SPEC.md:385`/`:412`) dan dicatat di Gate 2. Bug 1064 PQC Number Card ditiru, dengan skenario di `read/perm/`, bukan di `desk/` dan bukan di E2E |
| M4-D7 | **Website minimum** (U3, www.md W1–W13). `TemplatePage` sempit, `NotFoundPage`, `NotPermittedPage`, `ErrorPage`, `message`, `/me`, `web_logout`. `send_login_link` didaftarkan eksplisit (FR-API-8 sisi tolak GET), dan POST-nya dijawab D-4 S-AUTH-15 di **kedua** cabang. Cabang `login_with_email_link` hidup mengirim email (M6 `SPEC.md:370`/`:412`; fixture oracle = 1). Cabang mati juga D-4, karena dekorator `@rate_limit` (`rate_limiter.py:134-187`) menaikkan counter `rl:<module.qualname>:<ip>:<seconds>` sebelum badan fungsi, dan pembatasan per fungsi masuk FR-AUTH-7 M5 (`SPEC.md:330`). Akibatnya tidak ada divergensi diam `{}` lawan 429. Aturan umum M4: method yang upstream-nya ber-`@rate_limit` tidak didaftarkan dengan badan nyata sebelum dekorator di-port. Juga boot web S-WWW-07, `SessionBootFailed` S-BOOT-26 (C3: www pemiliknya, langsung di `www/desk.rs:session_boot`), Website Route Meta S-WWW-10, dan `frappe.sessions.clear`. Website User `/desk` selalu HTML, termasuk untuk XHR (V15). Cache HTML halaman website tidak dibuat (DEV-32). Skenario FR-API-8: sisi tolak GET untuk keenam endpoint E-19 (sudah identik, V7); sisi POST hanya `logout` dan `web_logout` (S7) serta `upload_file` (S10). POST `send_login_link`, `reset_password`, dan `update_password` tidak diskenariokan sampai M6 (www.md jebakan 7: kuota rate limit dibagi per IP gateway) |
| M4-D8 | **Link dan list** (FR-DESK-3/4/5, list.md W1–W15). `search_link`/`search_widget` penuh: translated, relevansi `LOCATE` dengan bug escape, `relevance_sorter`, method `QUERY`. Registri query kustom + `user_query`; S-DESK-02 untuk `query` yang tidak terdaftar. `validate_link_and_fetch` (E-16), `_link_titles`, `get_submitted_linked_docs`, `cancel_all_linked_docs`. Report Builder: **controller Report sempit `Ported`** hanya untuk Report Builder non-standar (K-1; promosi ADR 0004 D+, dicatat "Beda dari SPEC" karena `SPEC.md:412` menaruh Report di M6). CSV nyata; Excel S-DESK-03 (U4b). K-2: Error Log dari aksi massal disisipkan internal, isi `error` gaya Karat (DEV-37). K-4: tabel kata kunci `sql_metadata` di-port; timsort campuran S-DESK-06 (U4b). K-6: perluasan DEV-29. Audit G12 menentukan apakah `awesomebar_search` dan `frappe.utils.global_search.search` di-port (S8) |
| M4-D9 | **Berkas** (FR-API-6/7, files.md). Parser multipart gaya Werkzeug ditulis sendiri tanpa crate: maksimum 1.000 bagian, 413; batas body `get_max_file_size` plus batas nginx 50m. Controller File `Ported` di `karat-doc/src/file/*`. `AfterRollback::Fs` memulihkan disk untuk ketiga cabang `File.on_rollback` (`file.py:328-360`): berkas baru dihapus, isi lama (`original_content`) ditulis ulang, dan pemindahan publik/privat (`original_path`) dibatalkan. Penghapusan berkas `on_trash` berjalan setelah commit (`file.py:324`, `_delete_file_on_disk` 709-724 memeriksa File lain ber-`content_hash` sama). `md-5` untuk `content_hash`. `/private/files` meniru X-Accel nginx (header ganda dan `Cache-Control` seperti oracle); tabel `mimetypes` dibangkitkan dari Python container oracle, dengan uji drift. Access Log lewat `deferred_insert` (S-MISC-04). Comment `Attachment`/`Attachment Removed` dibuat controller Comment sempit (C1, promosi ADR 0004 D+, "Beda dari SPEC" `SPEC.md:411`). Aset `node_modules` runtime disalin dari daftar izin di `karat-env.sh` (ace-builds, frappe-gantt, html5-qrcode, js-sha256, photoswipe, qz-tray; G2), dengan uji drift: daftar izin = hasil grep `node_modules/<pkg>` di `public/**` pada tag terpatok. Oracle menyajikan seluruh `node_modules` (`bundler.py:448-461` men-symlink-nya, ±390 paket), jadi paket di luar daftar izin 404 di Karat dan 200 di oracle: DEV-39. PIL/PDF/ZIP mengikuti U5 |
| M4-D10 | **Realtime** (FR-RT-1..4, realtime.md R1–R13). Key config baru `redis_queue` ditulis eksplisit oleh `karat-env.sh` ke Redis Karat 6320 (pola M2-D1). Kanal `<db_name>\|events`; payload `{"event","message","room","namespace"}` kanonis (key terurut, semantik angka JS). `publish_realtime(after_commit=False)` terbit saat dipanggil (C10). Antrean after-commit di-flush per commit seperti `database.py:Database.commit` 1224-1243, sehingga `progress` dan `list_update` `delete_bulk` berurutan seperti oracle. Pemiliknya: S1 menyediakan titik `Ctx::flush_after_commit()` (bawaan no-op, perilaku sekarang) dan lengan `AfterCommit::Fs` di runner `karat-http/src/after_commit.rs`; S12 mengisi badan flush (item Realtime dan Invalidate yang sudah siap; Job tetap di akhir request, DEV-29); S9 memanggilnya sesudah setiap `commit_and_chain` di `delete_bulk`. Satu bridge pelanggan per proses `karat serve`. Izin dicek saat subscribe, dengan identitas dibaca ulang. Bug Node (`doc_close`, `doc_open` ganda) ditiru. `doc_viewers` dihitung per proses (DEV-33). Event Flow/`open_in_editor` dijawab sesuai DEV-34 (non-goal `SPEC.md:73`). Namespace anak dibersihkan; dekoder argumen variadik. Method HTTP `frappe.realtime.has_permission` dan `get_user_info` (S-RT-02). D-4 di handler socket (bukan pipeline HTTP) wajib menulis `tracing::error!` berteks `Karat M1:`, dengan uji unit, supaya H9 menangkapnya. Spike socketioxide dikerjakan S4 di gelombang 1 (≤ 1 jam, catatan `docs/m4/handoff-spike-sio.md`), sehingga keputusan ADR, bila perlu, diambil sebelum S12 mulai |
| M4-D11 | **Form dan docinfo** (C1/C2) dalam satu tahap S13. `get_docinfo` whitelisted. Comment non-`Comment` (Attachment, Attachment Removed, Shared/Unshared, Info, Edit, Label, Like, Workflow tanpa `markdown()`) nyata lewat `add_comments`/`get_document_comments` (pecahan S-DOC-10). Hook `has_permission` Comment (`get_doctypes_with_read`). `get_user_info_for_viewers` (R8; memakai `reportview.rs:add_user_info` yang dijadikan `pub(crate)` oleh S8). Form User "My Settings" (child table virtual `active_sessions`, G5) di-port sempit bila ≤ 300 baris, dengan hunk S-DOC-16 di `karat-doc/src/{child.rs,serialize.rs}` milik S13 lewat `--patch`; bila lebih, dicatat sebagai batas diketahui di Gate 2 dan spec tidak membukanya |
| M4-D12 | **Harness** satu pemilik per wilayah (G8). S3: multipart (H1), `fs_check` (H2), atribusi log (H5), batas rekursi (H6: `Deserializer::disable_recursion_limit`; fitur `serde_json/unbounded_depth` sudah aktif di graf `karat-difftest` lewat `karat-core`, jadi Q-A4 tidak perlu dan tidak ada crate atau fitur baru; parse dan perbandingan di thread ber-stack 64 MiB), token `<HTTPDATE>`/ETag nginx (H7), ringkasan `desk/` (H11), normalizer `traceback_html`, penjaga counter oracle dan cek daftar tolak (M4-D21). S4: klien socket.io polling (H4) dengan jeda antar-subscribe di runner, `e2e-karat.sh` (H9: grep log kedua proses, proses kedua di port 8023, tag `@M4`), helper Playwright, dan penjaga counter `globalSetup`/`globalTeardown`. S2: pemulihan berkas (H3) dan kunci oracle. `oha` 1.17.0 sha256 `85c6eb98066b8c8bd513b2dd96fafd8f9863249ea653606bae1ca2e3a75c43d2` di `target/tools/oha`, dicatat di `docs/bench.md`, bukan `docs/deps.md` (C12) |
| M4-D13 | **Registri stub** (E-15). (a) **Kolom "Kelas"** (`D-4`, `diam`, `D-4+diam`) disisipkan **sebelum** "Dihapus di" untuk ke-82 baris oleh commit bootstrap `-s ORCH`, sebelum gelombang 1. Nilainya diambil dari tabel ADR 0003 "Registri yang bertahan melewati M4" untuk 55 baris; untuk 27 baris ≤ M4 diturunkan dari kolom perilaku (S-DOC-09 dan S-RT-01 `diam`, sisanya `D-4`). `parse_registry` tetap mengambil "Dihapus di" dari kolom terakhir. Sejak itu kolom ini satu sumber kebenaran, dan tabel ADR 0003 merujuknya. (b) **Aturan 5 diperluas S1 di gelombang 1**: selain token `M<n>` atau "Saat app", kolom boleh berbunyi `Permanen (SPEC.md:<n>)`, hanya untuk n ∈ {73, 74, 460} (E-21). Perluasan ini perlu sebelum S7 menulis S-WWW-12. (c) **S14 di gelombang 3** menulis aturan 7 (jangkar atau pengecualian bernama), 8 (kelas guard), dan 9 (tidak ada "dinilai"), plus mode `KARAT_STUB_REPORT=1`. Aturan 7 juga memvalidasi bahwa setiap `SPEC.md:<n>` di kolom "Dihapus di" jatuh di rentang sah: baris FR bertanda (M5)/(M6)/(M7) atau di bagian SPEC yang judulnya M5/M6, `:45`, `:77-83`, `:404-412`, rentang E-21, dan D-12 `docs/m1/decisions.md:23`. Daftar rentang ditulis eksplisit di uji, dengan uji bahwa baris-baris itu masih memuat penandanya. Setiap aturan disertai registri palsu lulus/gagal. (d) Baris milik lebih dari satu tahap dalam satu gelombang disunting hanya oleh agen gerbang (M4-D22). Aturan per baris: S-QUERY-07 `Permanen (SPEC.md:460)` (E-21); S-HTTP-08 di-port; S-HTTP-13 dipecah (CORS di-port, `rate_limit` M5 `SPEC.md:330`, `monitor`/logger/replica dijadikan D-4 bila truthy lalu U4b); S-HTTP-21 bagian `as_csv` di-port dan bagian (c) U4b; ekor S-MISC-01 di-port; S-AUTH-13 setup wizard berjangkar `SPEC.md:389`; S-PERM-01 Notification Settings dan Event di-port, hook Flow* `Permanen (SPEC.md:73)`. Jalur D-4 di `karat-doc` yang tidak dicapai skenario (±21, G4) diberi uji DB Karat-only "fail-closed + log" |
| M4-D14 | **Format suite.** Satu skenario per file, label `milestone: M4`, nama `e2e-${uniq}-…`, isi berkas unik, nama berkas dan dokumen ditangkap dengan `capture`. Langkah setelah hapus memakai `settle`. Event socket difilter berdasarkan nama tangkapan. Ekspektasi E2E literal diambil dari oracle per user. Isolasi `reset` hanya dijalankan di jendela gerbang atau CI. Tata letak di bagian 5 |
| M4-D15 | **Bench NFR-2** (U7, bench.md 7.1). Protokol `scripts/bench.sh`: `oha` terpatok, O/K/O/K/O/K, median, akuntansi CPU, memori M1–M4. Memori idle = `VmRSS` `karat serve` sesudah pemanasan dan 60 detik diam, plus titik sesudah satu run E2E `user_limited`. Build release hanya di `/mnt/01DBBA1D2B3C1F60/karat-release` (`CARGO_TARGET_DIR`), hanya oleh B0, S17, dan S18; tidak ada `target/release` di disk root. **Urutan pengukuran**: B0 mengukur dasar sebelum gelombang 1 (HEAD bootstrap, slot tanpa agen lain, kerangka bench.md 7.1 secara manual, ≤ 75 menit) dan menulis putusan "B7–B10/B5 perlu atau tidak" di `docs/m4/handoff-b0.md`. S17 (gelombang 3) mengerjakan B7–B10/B5 yang perlu sejak awal tahapnya, sehingga perubahan jalur panas direview di G3. G3 mengukur ulang dengan `bench.sh`, dan S18 melakukan pengukuran resmi di slot tanpa agen lain. Data mentah (`oha` JSON, sampel `/proc`) disimpan di `target/bench/<stamp>/`, ringkasan TSV kecil di `docs/bench/<stamp>.tsv`. Ketidakstabilan baseline oracle (C11: 263 vs 586–665 rps) dilaporkan sebagai risiko |
| M4-D16 | **K32.** Pemilahan 22 butir di bagian 7 diterima: 12 butir M4 (5 di antaranya tutup administratif) dan 10 butir M7. Ditambah 10 skenario end-to-end untuk temuan yang baru punya uji unit, serta perbaikan harness rekursi (H6) |
| M4-D17 | **Sisa L5-02 `karat-db`** (G3): S15 memperbaikinya. Transaksi yang sudah menulis `tabSingles` tidak boleh mengisi L1 Single bersama. Uji DB disertakan. Bila perbaikannya lebih dari 200 baris, baris itu dijangkarkan ke M5 (`SPEC.md:368`) dan dicatat |
| M4-D18 | **Promosi controller** (ADR 0004 D+, `internal_with` sempit, uji manifest). File `Ported` (`SPEC.md:410`). Comment `Internal` diperluas ke Attachment/Attachment Removed. Report `Ported` sempit (Report Builder non-standar). Number Card dan Dashboard Chart `Internal(Load)`, Dashboard Settings (buat). List View Settings `Plain`. Error Log `Internal` (sisip dari aksi massal). Notification Settings (sisip saat boot user baru). Setiap promosi yang mendahului jadwal SPEC dicatat di "Beda dari SPEC" laporan M4 |
| M4-D19 | **Di luar M4, tetap D-4 berjangkar.** K-b editor navigasi. Comment tipe `Comment` (`markdown`), Communication, `track_views`/`track_seen` (M5 `SPEC.md:355`). Attachment Queue (M5 `SPEC.md:411`). `rename` (M7 `SPEC.md:82`), termasuk `File.after_rename`. Virtual DocType selain `active_sessions` (M7 `SPEC.md:83`). `/backups*` (M5 `SPEC.md:396`). `/.well-known/*` (M7 `SPEC.md:81`). Indeks global search saat simpan (S-DOC-08). Server Script dan Workflow |
| M4-D20 | **Review adversarial per gerbang, dengan aturan berhenti** (pelajaran K28/K32: aturan "sampai putaran tanpa temuan" tidak konvergen, 13/11/11/13). Satu putaran per lensa per gerbang. Lensa per area gelombang (kontrak/harness, boot, website, Link/list, berkas, realtime, keamanan izin). Sebelum review dimulai, orchestrator menulis daftar periksa ≤ 15 butir per lensa yang diturunkan dari FR gelombang itu. Reviewer bekerja ≤ 90 menit, wajib mengembalikan daftar checked/unchecked, memakai port `186NN` dan DB `karat_m4rNN`, dan tidak menulis ke oracle hidup. Setiap temuan diverifikasi skeptis dengan reproduksi baca-saja ke oracle atau ke Karat pribadi, lalu diberi label CONFIRMED atau PLAUSIBLE; temuan yang tidak tereproduksi ditolak. Jalur yang butuh tulis diverifikasi agen gerbang di jendela pemulihan. Pemilahan memakai aturan K32: jalur Desk user biasa atau keamanan masuk M4; masukan eksotis yang sudah fail-closed masuk M7. Hanya temuan CONFIRMED kelas blocker (acceptance atau keamanan) yang memblokir gelombang berikutnya; sisanya diperbaiki agen `G<n>-fix` secara paralel pada path baris `G<n>` di `owners.tsv`. Butir unchecked dibawa sekali ke daftar periksa gerbang berikutnya, lalu ke laporan Gate 2. Review G1 dimulai sesudah jendela fixture selesai dan oracle dipulihkan |
| M4-D21 | **Kunci oracle dan penjaga counter** (F-04, F-05; pelanggaran S22 M3 terjadi walau aturannya tertulis). (a) `scripts/harness.sh` (S2) menyediakan `oracle_lock_shared` (`flock -s /tmp/karat-oracle.lock`) dan `oracle_window_begin`/`oracle_window_end` (`flock -x`, tunggu paling lama 10 menit lalu gagal). Kunci bersama diambil `difftest.sh` (mode yang menyentuh oracle), e2e `TARGET=oracle`, `record-*.sh`, `karat-difftest parallel`, dan `karat-difftest` sendiri bila memanggil oracle (`std::fs::File::lock_shared`, toolchain 1.100). Pemanggil yang berjumpa jendela aktif menunggu, atau gagal cepat dengan pesan "jendela oracle aktif". (b) Playwright `TARGET=oracle` di luar CI juga dibungkus `flock /tmp/karat-e2e-oracle.lock`, karena login paralel user yang sama bisa 500 di oracle (`e2e/playwright.config.ts`, `workers: 1`). (c) Penjaga counter: `scripts/difftest.sh` saat `DIFFTEST_RESTORE=0` (S3) dan `globalSetup`/`globalTeardown` Playwright untuk `TARGET=oracle` tanpa `CI=1` (S4) merekam `SELECT name,current FROM tabSeries`, `SELECT name,counter FROM tabDocument Naming Rule`, dan nilai sequence DocType autoincrement sebelum dan sesudah run. Bila berbeda, exit ≠ 0 dengan pesan "counter oracle bergeser". (d) `karat-difftest --check` (S3) menolak skenario `isolation: shared` yang menyisipkan langsung (`POST /api/resource/<DT>`, `POST /api/v2/document/<DT>`, `frappe.client.insert`/`insert_many`, `savedocs` dokumen baru) ke DocType di daftar tolak: `naming_series`, `format` ber-`#`, autoincrement, ber-DNR, dan Address (`address.py:autoname` 61-69 memakai `-.#`). Daftar dibangkitkan dari snapshot di `crates/karat-difftest/data/counter-doctypes.txt` (S3, dibangkitkan ulang G1). Bentuk sisip lain ditangkap penjaga (c) |
| M4-D22 | **File bersama per gerbang** (R2, R12, F-17, F-22). (a) Baris registri yang disunting lebih dari satu tahap dalam satu gelombang (S-PERM-01, S-DOC-12, S-HTTP-02, S-HTTP-21, S-MISC-04) tidak diedit tahap. Tahap menulis perubahan teksnya di bagian "Registri" `docs/m4/handoff-sNN.md`, dan agen gerbang G<n> menerapkannya dalam satu commit `-s G<n>`. Tahap tidak menghapus komentar `STUB` ID baris itu di file yang tercantum di Lokasi; komentar dipersempit teksnya, dan bila harus hilang, ditulis di handoff dan gerbang menghapusnya bersama sel Lokasi. Pengecualian: S1 memperbarui Lokasi S-PERM-01 saat memecah `hooks.rs` di gelombang 1, karena hanya S1 yang menyunting baris itu di gelombang 1. (b) Baris `docs/upstream-map.md` ditulis tahap di bagian "Upstream map" handoff-nya, lalu digabung gerbang (gelombang 1–4) dan S18 (gelombang 5). (c) ORCH meregenerasi `docs/m4/owners.tsv` di setiap gerbang lewat commit `-s ORCH`, hanya berisi baris tahap gelombang aktif ditambah `G<n>`, sehingga label gelombang ditegakkan skrip (yang hanya memeriksa path). (d) `docs/m4/interfaces.md` milik ORCH sesudah S1 (M4-D1) |
| M4-D23 | **DoD yang dicek mesin** (R12, R13). (a) S14 menambah `crates/karat-cli/tests/todo_registry.rs`: gagal bila ada penanda komentar `TODO` (pola `(//\|#\|/\*)\s*TODO\b`) di `crates/**/*.rs`, `scripts/`, atau `e2e/tests/` tanpa `#<n>` atau kata `issue` di baris yang sama. Identifier seperti `TODO_HAS_PERMISSION` dan kutipan teks upstream di dalam string atau doc comment (`("TODO: …`) tidak tertangkap pola itu. (b) S18 menulis `scripts/check-m4-docs.sh`, dipanggil tahap `rust` bila `MILESTONE ≥ M4`. Skrip memeriksa bahwa `docs/bench.md` memuat baris putusan throughput, p99 `getdoc`, dan memori beserta stempel data mentah, dan bahwa `docs/m4/report.md` memuat subbagian kecepatan, biaya, deviasi, rekomendasi, dan pernyataan status acceptance 3 (bagian 11). (c) Commit stempel S18 sesudah tiga run CI hanya menyentuh `docs/`, `CHANGELOG.md`, dan `CLAUDE.md`. Laporan mencatat `git diff --name-only <rev_ci>..HEAD`, dan `scripts/ci.sh rust` dijalankan untuk HEAD akhir |
| M4-D24 | **Disk host** (F-18). Agen tahap tidak menjalankan `scripts/prune-target.sh`, karena skrip itu menghapus `target/debug/incremental` tanpa kunci cargo dan bisa menjalankan `cargo clean --profile dev`, sehingga build agen lain rusak. Bila `df -h /` < 8 GB, agen melapor ke ORCH dan berhenti membangun di < 6 GB. ORCH memangkas hanya di gerbang, saat tidak ada build berjalan, dengan `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh`. Commit dependency S1 (`image`, `zip`) diikuti satu build workspace oleh S1 dan pencatatan `du -sh target` di handoff, sebelum agen lain membangun |

## 3. Tahap

### 3.1 Ringkasan

Ukuran: **S** < 500 baris produksi, **M** 500–1.500, **L** 1.500–2.500, **XL** > 2.500. Uji, YAML, JSON fixture, dan TS
spec tidak dihitung.

| ID | Judul | Gelombang | Ukuran | Bergantung pada | Paralel dengan |
| --- | --- | --- | --- | --- | --- |
| ORCH | Bootstrap: dokumen M4, `owners.tsv`, bawaan `commit-own.sh`, kolom "Kelas" registri | pra | S | keputusan bagian 1–2 | — |
| B0 | Pengukuran dasar NFR-2 (build release, manual menurut bench.md 7.1) | pra | — | bootstrap | — (slot tanpa agen lain) |
| S1 | Kontrak M4, alat commit, dependency, modul hook, titik after-commit, aturan 5, perbaikan `__json__` | 1 | M | bootstrap | S2, S3, S4, S5a, S7 |
| S2 | Fixture v4, pemulihan berkas, uji kering, kunci oracle, prosedur jendela G1 | 1 | M | U1, bootstrap | S1, S3–S7 |
| S3 | Harness I: multipart, `fs_check`, atribusi log, rekursi, token berkas, laporan `desk/`, penjaga counter, `ci.sh` | 1 | M | S1 (skema) | S1, S2, S4–S7 |
| S4 | Harness II: socket.io polling, `e2e-karat.sh` (tag `@M4`, proses B), helper dan draf spec E2E, spike socketioxide | 1 | M | S1 (skema) | S1–S3, S5a–S7 |
| S5a | Boot I: hook izin Desk, `NavCtx`/DeskViews, workspace, halaman desktop, Jinja `desktop` | 1 | L | S1 (modul hook) | S1–S4, S6a, S7 |
| S6a | Boot II-a: fungsi murni (`item_key`, `arrange_contents`, `resolve_layers`, `ShellIndex`), sidebar N3 | 1 | M–L | S1 (dependency `sha1`), S5a N1 (untuk N3) | S2–S5a, S7 |
| S7 | Mesin website minimum, FR-API-8, `SessionBootFailed` | 1 | L | S1 | S1–S6a |
| S5b | Widget K-a, korpus dan skenario v4, `desk-workspace.spec.ts` | 2 | M | G1, S5a | S6b, S8, S10, S12, S13 |
| S6b | Boot II-b: layer, dock, shell, boot diganti (N5), bagian M4 S-BOOT-22, skenario v4 | 2 | L | G1, S5a, S6a | S5b, S8, S10, S12, S13 |
| S8 | Link, pencarian, dokumen tertaut | 2 | L | G1, S7 | S5b, S6b, S10, S12, S13 |
| S10 | Upload, multipart, controller File, Comment lampiran | 2 | XL | S1, S2 (H3), S3 (H1/H2), S7, G1 | S5b, S6b, S8, S12, S13 |
| S12 | Realtime: publish, bridge Redis, handler socket, izin subscribe | 2 | L | S1, S4 (H4, spike), G1 | S5b, S6b, S8, S10, S13 |
| S13 | Form dan docinfo, `get_user_info_for_viewers` | 2 | M | S1, G1 | S5b, S6b, S8, S10, S12 |
| S9 | List, Report Builder, aksi massal | 3 | L | S8, S12, G2 | S11, S14, S15, S17 |
| S11 | Penyajian berkas (`/files`, `/private/files`), preflight, aset `node_modules` | 3 | M | S10, S7, G2 | S9, S14, S15, S17 |
| S14 | Registri stub (aturan 7–9, jangkar), pipeline (S-HTTP-08/13, ekor), web block dan top bar (U4a), `todo_registry` | 3 | M–L | S3, G2 | S9, S11, S15, S17 |
| S15 | Sisa review L1 (K32) dan L5-02 | 3 | S | G1 (v4), S3 (H6), G2 | S9, S11, S14, S17 |
| S17 | Bench NFR-2: `scripts/bench.sh`, skenario titik, B7–B10/B5 menurut putusan B0 | 3 | M | B0, S1, izin build release (M4-D15) | S9, S11, S14, S15 |
| S16 | Integrasi acceptance: E2E di dua target, suite `desk/limited`, audit method | 4 | M | S5a–S15, G3 | — |
| S18 | Penutupan M4, pengukuran resmi, laporan Gate 2, `check-m4-docs.sh` | 5 | S | S16, S17, keputusan bagian 1 | — |

Kebutuhan agen per gelombang (M3: 4–6 agen pelaksana per gelombang ditambah reviewer di gerbang). Tidak ada agen
yang hidup melintasi gerbang; serah terima antar-bagian tahap lewat `docs/m4/handoff-sNN[a].md`.

- **Pra-gelombang: 1 agen serial.** Bootstrap `-s ORCH`, lalu B0 di slot tanpa agen lain.
- **Gelombang 1: 6 agen serentak.** S1, S2, S3, S4, S5a, dan S7 mulai bersamaan. S6a mengambil slot S1 setelah
  commit dependency S1 (`sha1`) masuk dan S1 selesai (±1–2 jam). S6a mengerjakan fungsi murni lebih dulu, lalu N3
  sesudah commit N1 S5a (`NavCtx`) masuk.
- **G1**: agen gerbang menjalankan jendela fixture v4 dengan prosedur `docs/m4/handoff-s02.md`, lalu review.
- **Gelombang 2: 6 agen.** S5b, S6b, S8, S10, S12, S13.
- **Gelombang 3: 5 agen.** S9, S11, S14, S15, S17.
- **Gelombang 4: 1 agen** (S16). Perbaikan yang ditemukan dialihkan ke pemilik path lewat tahap G4 (≤ 2 agen tambahan).
- **Gelombang 5: 1 agen** (S18).
- **Reviewer**: 3–5 per gerbang (M4-D20).

### 3.2 Rincian tahap

Setiap tahap mengikuti alur CLAUDE.md:

1. Skenario ditulis dulu. Skenario harus lulus self-check oracle dan gagal di Karat.
2. Lalu kode, lalu unit test.
3. Tahap berakhir dengan syarat berikut:
   - `make check` dan `cargo deny check` hijau;
   - skenario miliknya hijau oracle vs Karat dengan DB pribadi (`--karat-url` ke port tahap);
   - skenario `isolation: reset` miliknya diserahkan ke jendela gerbang;
   - baris stub dan DEV miliknya diperbarui; perubahan baris registri milik banyak tahap ditulis di handoff
     (M4-D22);
   - baris `docs/upstream-map.md` miliknya ditulis di bagian "Upstream map" `docs/m4/handoff-sNN.md` (G13, M4-D22);
   - commit per FR lewat `scripts/commit-own.sh`, menyebut ID FR dan `path:fungsi` upstream;
   - pembersihan bagian 9 dikerjakan.

"Pemilik" berarti hanya tahap itu yang mengedit path tersebut selama gelombangnya. Tahap lain yang perlu perubahan di
sana meminta lewat orchestrator, kecuali baris registrasi dan baris `mod` (bagian 9).

#### Pra-gelombang: bootstrap ORCH dan B0

- **Bootstrap** (`-s ORCH`, satu agen, sebelum agen lain mulai):
  - commit `docs/m4/*.md` riset, `gaps.md`, dan dokumen ini;
  - `docs/m4/owners.tsv` berisi baris pra-gelombang dan gelombang 1 saja (M4-D22), disalin dari bagian 3.2 dan 9;
  - `scripts/commit-own.sh` dengan bawaan `docs/m4/owners.tsv` (M4-D5) dan kasus uji baru di `commit-own-test.sh`;
  - kolom "Kelas" di `docs/stubs.md` untuk ke-82 baris (M4-D13 a), dan pembukaan registri menyebut kolom itu;
  - cek bersih bagian 9 ("Mulai dari tree bersih").
  - Syarat selesai: `make check` (termasuk `stub_registry` dengan kolom baru) dan `scripts/commit-own-test.sh` hijau,
    tree bersih.
- **B0, pengukuran dasar NFR-2** (M4-D15; satu agen, slot tanpa agen lain, ≤ 75 menit):
  - `oha` 1.17.0 di `target/tools/oha`, sha256 dicek;
  - build release HEAD bootstrap dengan `CARGO_TARGET_DIR=/mnt/01DBBA1D2B3C1F60/karat-release`;
  - DB `karat_m4s17` dan `var/sites-karat_m4s17` dari snapshot, port 18317;
  - titik T1 (list KT Simple), T3, T7, dan p99 `getdoc` c=1, urutan O/K/O/K/O/K, memori M1 menurut bench.md 5.4;
    penjaga beban: load 1 menit > 2,5 berarti tunda;
  - data mentah ke `target/bench/b0-<stamp>/`; ringkasan dan putusan "B7–B10/B5 perlu atau tidak" ke
    `docs/m4/handoff-b0.md` (commit `-s ORCH`);
  - pembersihan: proses, DB dan user DB `karat_m4s17`, `var/sites-karat_m4s17`, prefix Redis. Target release di
    `/mnt` disimpan untuk S17.

#### S1 Kontrak M4, alat commit, dependency, modul hook, titik after-commit, perbaikan `__json__` (M)

- **Kontrak**: `docs/m4/decisions.md` (bagian 2 yang diterima, alokasi ID bagian 4.2 dan 6) dan
  `docs/m4/interfaces.md` (signature M4-D1). Sesudah S1 selesai, `interfaces.md` milik ORCH (M4-D22).
- **Tanpa perubahan perilaku**:
  - `karat-perm/src/hooks.rs` dipecah menjadi `hooks/mod.rs` (registrasi dan fallback D-4) dan `hooks/core.rs` (hook
    M2/M3: User, Notification Log, Kanban Board, ToDo, Note), supaya setiap tahap punya submodulnya sendiri. Kolom
    Lokasi S-PERM-01 diperbarui di commit yang sama (pengecualian M4-D22 a);
  - tipe `RealtimeMsg`/`PublishMode` dan trait `RealtimeSink` (implementasi bawaan membuang, seperti sekarang);
  - `AfterRollback::Fs(FsUndo)` dan `AfterCommit::Fs` beserta konversi `From<AfterRollback>` dan lengan runner di
    `karat-http/src/after_commit.rs:run_ready` (aksi berkas sinkron sebelum respons, ±30 baris, uji unit). Tanpa
    lengan ini commit tidak terkompilasi, karena `match` di kedua berkas eksplisit per varian;
  - titik `Ctx::flush_after_commit()` (bawaan no-op; M4-D10).
- **Aturan 5 `stub_registry`** menerima `Permanen (SPEC.md:<n>)` untuk n ∈ {73, 74, 460} (M4-D13 b, E-21), dengan
  registri palsu lulus/gagal. Harus masuk sebelum S7 menulis S-WWW-12.
- **Dependency**. S1 satu-satunya pengubah selama gelombang 1; sesudahnya hanya ORCH. Yang ditambahkan:
  - `sha1` dan `md-5` (RustCrypto) sebagai dependency langsung pada versi yang sudah ada di lock (0.11.0, kini
    transitif); commit ini masuk lebih dulu, karena S6a menunggunya;
  - `image` dan `zip` (bila U5 diterima).

  Fitur `serde_json/unbounded_depth` tidak ditambahkan: sudah aktif lewat `karat-core` dan ikut di graf
  `karat-difftest` (`cargo tree -p karat-difftest -e features -i serde_json`). Semuanya dicatat di `docs/deps.md` dan
  `deny.toml`. Fitur `tower/limit` (B10) menyusul lewat ORCH bila S17 membutuhkannya. Sesudah commit dependency, S1
  menjalankan satu build workspace dan mencatat `du -sh target` serta `df -h /` di handoff (M4-D24).
- **Divergensi diam L1a-3** (gaps V10). Ini satu-satunya divergensi diam yang ditemukan, jadi dikerjakan lebih dulu.
  - Oracle menjawab 500 HTML tanpa menulis; Karat menjawab 200 dan menyisipkan dokumen.
  - Perbaikan di `karat_doc::shadow` (key klien `__json__` di REST v1 create/update).
  - Skenario `write/api/review_shadow_json_key` (`expect_same [status, raw]`, `db_check` judul `${uniq}` kosong) dan uji
    DB.
- **Pemilik**:
  - `docs/m4/{decisions.md,interfaces.md}`, `docs/m4/handoff-s01.md`;
  - `Cargo.toml`, `Cargo.lock` (hunk dependency), `crates/*/Cargo.toml` (baris dependency baru), `deny.toml`,
    `docs/deps.md`;
  - `crates/karat-core/src/{after_commit.rs,realtime.rs,ctx.rs,lib.rs}`;
  - `crates/karat-http/src/bridge.rs` dan `crates/karat-http/src/after_commit.rs` (gel. 1);
  - `crates/karat-perm/src/hooks.rs`, `crates/karat-perm/src/hooks/{mod.rs,core.rs}`;
  - `crates/karat-cli/tests/stub_registry.rs` (gel. 1, aturan 5);
  - `docs/stubs.md` baris S-PERM-01 (sel Lokasi saja);
  - `crates/karat-doc/src/shadow.rs`;
  - `scenarios/write/api/review_shadow_json_key.yaml`.
- **Port/DB**: 18301, `karat_m4s01`.
- **Stub**: tidak ada yang dihapus.
- **Syarat selesai**: `make check` dan `cargo deny check` hijau; skenario `write/api/review_shadow_json_key` lulus
  self-check oracle dan oracle vs Karat pribadi; signature M4-D1 di `interfaces.md` cocok dengan HEAD; handoff
  mencatat `du -sh target`.
- **FR**: kontrak; K32 L1a-3.

#### S2 Fixture v4, pemulihan berkas, jendela eksklusif (M)

- **Isi fixture v4** (U1; gabungan acceptance F1–F13, boot B1–B13, list 5.4 butir 1–10, files 5.4, realtime 5.4).
  Konflik C13 diputus sebagai berikut:
  - satu DocType terlarang `KT Restricted` (DocPerm hanya System Manager; menggantikan `KT Admin Only` realtime)
    dengan seed `kt4-restricted-1`;
  - satu `KT Attach` gabungan: hash, submittable, `track_changes`; field `title`, `attach` (`allow_on_submit`),
    `attach_image`, `notes` (Text Editor), `simple` (Link → KT Simple), `restricted` (Link → KT Restricted), `tree`
    (Link → KT Tree), `masked_amount` (mask); child `KT Attach Row`; `max_attachments=3`, `protect_attached_files=1`;
  - `KT Attach Public` (`make_attachments_public=1`, tanpa batas lampiran);
  - `KT Sub Hash` (kembaran KT Submittable bernama hash, DocPerm KT User sama) untuk pengembangan E2E di oracle hidup
    (M4-D4c);
  - `KT Sub NoSubmit` (submittable hash, KT User tanpa submit/cancel);
  - field Link `ignore_user_permissions`, `link_filters`, `image_field`/`enabled` di DocType baru `KT Link V4` +
    `KT Link V4 Row`, bukan di KT Validate (DocType v1–v3 tidak diubah);
  - `KT Owned Export` (`if_owner` + `export`);
  - F5–F12 (`KT Rule V4`, `KT Rule Err`, `KT Rule Col` + DNR-nya, `KT Time Parent`/`KT Time Row`, `KT V4 Misc`,
    `KT Json Name`, `KT Search Parent`/`KT Search Row`, `KT Single V4` tanpa baris `name`);
  - B1–B13 (`KT Workspace` dengan shortcut, kartu, quick list, Number Card, Dashboard Chart, Custom HTML Block;
    workspace ber-role dan privat, dokumen `Sidebar`, Report non-standar, Custom Role, Dashboard, Custom
    Sidebar/Workspace, Dock, Custom Icon, Letter Head/Web Form);
  - user `user_perm2` (KT User, User Permission atas KT Submittable/KT Titled, `block_modules`) dan `user_nosettings`.
    Snapshot v4 memuat Notification Settings untuk `user_perm2` (dibuat `User.after_insert`, `user.py:228-229`) dan
    **tidak** memuatnya untuk `user_nosettings` (dihapus sesudah user dibuat). `verify-v4.sql` memeriksa keduanya,
    dan prosedur jendela tidak login sebagai `user_nosettings` sebelum snapshot diambil (M4-D4 g);
  - DocShare satu KT Validate ke `user_limited`, `_user_tags` dan ToDo, Report Builder tersimpan, List View Settings;
  - File seed F4 beserta berkas di disk (publik, privat, PNG kecil, folder `Home/kt4-folder`);
  - Website Route Meta route `me`.

  Semua seed berawalan `kt4-`. Item W2 (`time_zone`) hanya lewat user baru.
- **Pemulihan berkas (H3)**:
  - `restore_oracle` ditambah `reset_db`; `karat-env.sh`/`restore_karat_db` mengosongkan dan mengekstrak
    `fixtures/files.tar` di kedua sisi. Sisi oracle lewat `docker compose exec -u frappe backend`, hanya di jendela.
  - `FORCE=1 scripts/snapshot.sh` diperluas: tar deterministik
    (`--sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner`), `fixtures/files-v4.sha256`.
  - Uji `.temp-*` diabaikan.
  - `fsrestore::reset_files(side, sites, tar)` dengan uji di `crates/karat-difftest/tests/fsrestore*.rs` (M4-D1).
- **Kunci oracle** (M4-D21 a): `oracle_lock_shared`, `oracle_window_begin`/`oracle_window_end` di
  `scripts/harness.sh`, dipakai `record-*.sh` dan oleh pemanggil milik S3/S4. Uji: dua proses, kunci eksklusif
  menahan kunci bersama dan sebaliknya.
- **Uji kering fixture v4** (wajib sebelum G1; F-06):
  - build image kandidat `karat-oracle:v16.63.1-fx4rc` (hanya lapis fixture di atas base, `oracle/Containerfile`;
    tag oracle hidup tidak diganti);
  - DB `karat_m4s02_fx` dari snapshot v3; container sementara pola `scripts/roundtrip.sh` (`--network host`, Redis
    sementara, site sementara, `--rm`, nama `karat-m4-s02-<pid>`): `bench migrate`, seed, tunggu antrean job,
    `verify-v4.sql` = 0, `snapshot.sh` ke berkas scratch, rekam boot ke scratch;
  - image kandidat, container, dan DB dihapus sesudahnya; hasilnya dicatat di `docs/m4/handoff-s02.md`.
- **Prosedur jendela G1** (ditulis S2 di `docs/m4/handoff-s02.md`, dijalankan agen gerbang G1 sesudah semua agen
  gelombang 1 selesai; acceptance.md 5.5 langkah 1–10 ditambah langkah berkas):
  - `oracle_window_begin`; tag image v3 disimpan sebelum rebuild;
  - rebuild, migrate, seed, `fixtures/verify-v4.sql` (cek v3 utuh ditambah cek baru, `JUMLAH BEDA 0`), snapshot v4,
    `fixtures/files.tar`, `fixtures/files-v4.sha256`;
  - rekam ulang boot dan page desktop (`scripts/record-boot.sh`, `record-page-desktop.sh`), karena boot belum diganti
    di G1;
  - `karat-difftest gen` dan pembangkitan ulang `crates/karat-difftest/data/counter-doctypes.txt` (M4-D21 d);
  - pembangkitan ulang `e2e/tests/data/**` (`limited-can-read.json`, `oracle-methods.json`) dari oracle v4 dengan
    generator S4 (`npm run gen-data`), karena v4 menambah DocType yang terbaca KT User;
  - `scenarios/www/**` dijalankan terhadap v4 dan Karat HEAD; kegagalan menjadi baris `G1 crates/karat-desk/src/www/**`
    (F-23);
  - `ci.sh full` gerbang M3 di v4 harus tetap lulus (suite M2/M3 tidak regresi; spec `@M4` bergerbang di
    `e2e-oracle`);
  - langkah akhir M4-D4 (a): `restore_oracle` dan pemulihan berkas, verify = 0, counter sama dengan snapshot,
    `files-v4.sha256` cocok; lalu `oracle_window_end`;
  - satu commit `-s G1`, lalu umumkan `FORCE=1 KARAT_DB=<db> … scripts/karat-env.sh`;
  - target 45–60 menit. Kriteria batal: lebih dari 2 jam, atau verify ≠ 0 yang tidak bisa diperbaiki. Bila batal,
    kembali ke image dan snapshot v3.
- **Pemilik** (gelombang 1; selama jendela G1 path ini dipegang agen gerbang G1):
  - `oracle/apps/karat_fixtures/**`, `fixtures/**`;
  - `scripts/{snapshot.sh,harness.sh}`, `scripts/karat-env.sh` (gel. 1);
  - `crates/karat-difftest/src/{dbdiff.rs,fsrestore.rs}`, `crates/karat-difftest/tests/fsrestore*.rs`;
  - `docs/difftest.md` bagian "Data fixture (snapshot v4)", `docs/m4/handoff-s02.md`;
  - di G1 (agen gerbang): `crates/karat-desk/data/**`, `scenarios/read/meta/**` (hasil `gen`),
    `crates/karat-difftest/data/counter-doctypes.txt`, `e2e/tests/data/**`, dan baris fixture `CLAUDE.md`.
- **Port/DB**: 18302, `karat_m4s02` dan `karat_m4s02_fx` (uji kering).
- **Syarat selesai**: isi fixture v4 dan `verify-v4.sql` di-commit; uji kering lulus (verify = 0) dan tercatat;
  pemulihan berkas lulus uji di sisi Karat; kunci oracle teruji; prosedur jendela lengkap di handoff; image kandidat,
  container sementara, dan DB uji kering sudah dihapus.
- **FR**: prasyarat semua FR; K32 (F2, F5–F12).

#### S3 Harness I (M)

- **H1**: `Request.multipart` (`fields`, `files[{field, filename, content, content_type}]`, boundary deterministik,
  `content` dirender template), validasi `--check`, encoder manual di `multipart.rs`.
- **H2**: `fs_check: [{path, sha256?, absent?}]`.
  - Sisi oracle membaca lewat `docker compose exec -T backend sha256sum` (baca saja).
  - Sisi Karat membaca `DIFFTEST_KARAT_SITES/<site>/…`.
  - Nama berkas diambil dari `capture`.
- **H5**: `--karat-log` (`DIFFTEST_KARAT_LOG`, diisi `scripts/difftest.sh`).
  - Offset log dicatat sebelum dan sesudah langkah, plus jeda 200 ms di akhir skenario. Atribusi berhenti selama
    `parallel`.
  - Langkah bergerbang yang memunculkan `Karat M1:` diberi `GAGAL D4-LOG` bila `MILESTONE ≥ M4`, dan hanya dicetak
    bila `< M4` (M4-D3).
- **H6**: `Deserializer::disable_recursion_limit` (fitur sudah aktif, M4-D12), pemindaian kedalaman iteratif dengan
  batas 2.000, thread ber-stack 64 MiB untuk parse, normalisasi, `diff`, dan drop. Body yang tetap gagal di-parse
  menjadi `PERINGATAN`.
- **H7**: token `<HTTPDATE>` dengan toleransi `ts_tolerance`, dan pembanding `ETag` nginx bagian ukuran saja.
- **H11**: `--only desk/` dan ringkasan "5xx tiruan oracle" (masukan Gate 2 dan E-18). Durasi per direktori dicatat
  di laporan difftest (M4-D3).
- Normalizer `traceback_html` (www).
- **Penjaga oracle** (M4-D21): kunci bersama di `karat-difftest` saat memanggil oracle (`File::lock_shared`), penjaga
  counter di `difftest.sh` saat `DIFFTEST_RESTORE=0`, dan cek daftar tolak `--check` untuk skenario `isolation:
  shared` (registri palsu lulus/gagal).
- **`scripts/ci.sh`** (M4-D3, M4-D4):
  - ketegasan per `KARAT_MILESTONE`: `< M4` mengekspor `KARAT_STUB_REPORT=1` dan `DIFFTEST_KARAT_LOG` mode laporan;
    `≥ M4` tidak mengekspor `KARAT_STUB_REPORT` dan H5 tegas;
  - `E2E_SUBMITTABLE="KT Submittable"` diekspor untuk `e2e-oracle` dan `e2e-karat`;
  - `stage_e2e-oracle` memanggil `restore_oracle` (ditambah pemulihan berkas H3 sesudah G1) lebih dulu bila
    dijalankan dari `full`, sehingga hasilnya tidak bergantung pada data agen;
  - `stage_difftest` diakhiri `restore_oracle` dan pemulihan berkas, lalu cek counter dan verify (M4-D4 a);
  - baris `target/ci/history.tsv` untuk `difftest:m4 laporan` dan `e2e-karat:m4 laporan` (dibaca dari berkas ringkasan
    yang ditulis `e2e-karat.sh`); waktu tahap dicatat (G9).
- Self-test `write/harness/{multipart_echo,fs_check}` (`--self-check --repeat 2`). Uji unit acceptance.md 7.4.
- **Kerangka titik panggil** dalam dua jam pertama (M4-D1): `RealtimeStep` di `scenario.rs`, panggilan
  `sio::run_step` milik S4 di `runner.rs`, dan panggilan `fsrestore::reset_files` milik S2 di titik reset
  (`runner.rs:reset_side`, `main.rs:reset_setup`), masing-masing dengan stub yang menjawab "belum tersedia".
- **Pemilik**:
  - `crates/karat-difftest/src/{scenario.rs,http.rs,runner.rs,normalize.rs,report.rs,main.rs,multipart.rs,fsdiff.rs,logattr.rs,guard.rs}`,
    `crates/karat-difftest/src/lib.rs` (baris `mod` tahap lain tetap boleh, bagian 9);
  - `crates/karat-difftest/tests/**` kecuali `tests/fsrestore*.rs` (S2) dan `tests/sio*.rs` (S4);
  - `crates/karat-difftest/data/counter-doctypes.txt` (gel. 1; G1 membangkitkan ulang);
  - `scripts/difftest.sh`, `scripts/ci.sh` (gel. 1);
  - `scenarios/write/harness/{multipart_echo,fs_check}.yaml`;
  - `docs/difftest.md` bagian format dan normalisasi.
- **Port/DB**: 18303, `karat_m4s03`.
- **Stub**: tidak ada.
- **Syarat selesai**: `make check` hijau; self-test harness `--self-check --repeat 2` stabil terhadap oracle hidup;
  `KARAT_MILESTONE=M3 scripts/ci.sh rust` lulus dan `karat-difftest --check` tetap lulus untuk suite yang ada;
  penjaga counter dan daftar tolak teruji dengan registri dan skenario palsu.

#### S4 Harness II: socket.io polling dan infrastruktur E2E (M)

- **H4** `sio.rs`, klien engine.io v4 transport polling:
  - paket dipisah `\x1e`, `2` dibalas `3`, `40/<ns>,{…}`, `42/<ns>,[…]`;
  - sid tidak dibandingkan; ping sebelum ack CONNECT diabaikan (jebakan 12);
  - langkah `realtime: {as, subscribe, expect_events, within_ms}`;
  - jeda antar-subscribe dipusatkan di sini (flake `ECONNRESET`);
  - self-test `write/harness/realtime_poll` (observasi oracle, Administrator);
  - `sio::run_step(&RealtimeStep, &SideCtx) -> StepResult` (M4-D1), uji di `crates/karat-difftest/tests/sio*.rs`.
- **Spike socketioxide** (≤ 1 jam, tanpa kode produksi; F-21): dekoder argumen variadik dan pembersihan namespace anak
  di socketioxide 0.19.1. Hasilnya di `docs/m4/handoff-spike-sio.md`. Bila keduanya tidak bisa tanpa fork, tulis
  draft ADR; keputusan diambil di G1, sebelum S12 mulai.
- **H9** `scripts/e2e-karat.sh`:
  - proses Karat kedua di port `E2E_KARAT_PORT_B` (bawaan 8023; DB dan Redis sama) untuk `KARAT_URL_B`, dengan log
    `target/e2e-karat/karat-serve-b.log`; kedua proses dimatikan lewat `trap`;
  - sesudah Playwright, `grep -n 'Karat M1:'` di **kedua** log, dan log B wajib memuat handshake `/socket.io` dan
    `getdoc`. Tegas bila `KARAT_MILESTONE ≥ M4`, laporan bila `< M4` (M4-D3);
  - tag `@M4`: `--grep-invert @M4` bergerbang, `--grep @M4` mode laporan bila `< M4`; ringkasannya ditulis ke
    `target/e2e-karat/m4-report.txt` untuk `ci.sh`. Baris `e2e` di `Makefile` mengikuti aturan yang sama.
- **Playwright `helpers.ts`**: `login(page, user)`, `watchErrors(page, {allow})`, `collectSocketFrames(page)`,
  `apiAs(context)` (pembersihan dengan CSRF dari `frappe.csrf_token`), `requireSecondProcess()` (gagal bila
  `TARGET=karat` dan `KARAT_URL_B` kosong atau sama dengan `KARAT_URL`).
- **Penjaga oracle** (M4-D21 b, c): `globalSetup`/`globalTeardown` merekam counter untuk `TARGET=oracle` tanpa
  `CI=1`; pembungkus `scripts/e2e-oracle-local.sh` (`flock -s` kunci oracle dan `flock` kunci Playwright) untuk run
  di luar CI.
- **Draf spec terhadap oracle**, semuanya bertag `@M4`. Spec harus lulus di oracle; Karat gagal dulu sebagai target
  integrasi (mode laporan).
  - `desk-user-limited.spec.ts`: acceptance.md 7.3 butir 1 dengan koreksi C7/C8; DocType lewat `E2E_SUBMITTABLE`,
    bawaan `KT Ref Doc` (M4-D4 c). Draf di oracle hidup tidak membuka workspace System (M4-D4 b).
  - `desk-user-perm.spec.ts`: `reference_doctype` divariasikan (V6).
  - Generator yang bisa dijalankan ulang (`npm run gen-data`, skrip di `e2e/scripts/`) membangkitkan
    `e2e/tests/data/limited-can-read.json` dan `oracle-methods.json`; G1 menjalankannya lagi terhadap v4.
- **Rekaman method oracle untuk audit G12**: `page.on("request")` semua spec draf ditulis ke
  `e2e/tests/data/oracle-methods.json`. Daftar method yang belum terdaftar di registri Karat diserahkan ke orchestrator
  di G1.
- **Pemilik**:
  - `crates/karat-difftest/src/sio.rs`, `crates/karat-difftest/tests/sio*.rs`;
  - `scenarios/write/harness/realtime_poll.yaml`;
  - `scripts/e2e-karat.sh`, `scripts/e2e-oracle-local.sh`, baris `e2e` di `Makefile`;
  - `e2e/tests/helpers.ts`, `e2e/tests/global-setup.ts`, `e2e/scripts/**`, `e2e/package.json` (baris skrip),
    `e2e/tests/desk-user-limited.spec.ts` (gel. 1), `e2e/tests/desk-user-perm.spec.ts` (gel. 1),
    `e2e/tests/data/**` (gel. 1);
  - `e2e/playwright.config.ts`;
  - `docs/m4/handoff-spike-sio.md`.
- **Port/DB**: 18304 dan 18404, `karat_m4s04`.
- **Syarat selesai**: `make check` hijau; self-test `realtime_poll` `--repeat 2` stabil; kedua draf spec lulus
  `TARGET=oracle` lewat `scripts/e2e-oracle-local.sh` tanpa menggeser counter; `scripts/e2e-karat.sh` dengan DB
  pribadi (`E2E_KARAT_DB=karat_m4s04`, `E2E_KARAT_FORCE=0`, port 18304/18404) menjalankan spec non-`@M4` bergerbang
  dan spec `@M4` dalam mode laporan; spike tercatat.

#### S5a Boot I: hook izin Desk, `NavCtx`, workspace, halaman desktop (L, gelombang 1)

Urutan boot.md bagian 8:

- **N0**: `scripts/record-nav-corpus.sh` (baru) merekam korpus oracle v3 (boot tiga user, `get_desktop_page` per
  workspace per user) ke `crates/karat-desk/tests/data/`. Rekaman `get_desktop_page` tidak menulis; membuka workspace
  ber-chart di browser menulis (M4-D4 b), jadi korpus direkam lewat API, bukan Playwright. Skenario
  `desk/desktop_page_*` dan `read/perm/desk_doctypes_*`.
- **N1, commit pertama, jalur kritis S6a/S6b**:
  - tujuh hook `has_permission`/PQC di `hooks/desk.rs`: Workspace, Dock, Custom Sidebar, Dashboard, Dashboard Chart,
    Number Card (bug 1064 ditiru), Dashboard Settings;
  - `NavCtx` dan DeskViews (`page_info`, `allowed_reports`, `dashboards`).
- **N2**: `get_workspaces` (dengan overlay Custom Workspace), `get_desktop_page`, `get_installed_apps`. Ini menutup
  "ikon desktop 501" sejak Gate 1, dan boleh di-merge sebelum boot diganti.
- **N6 (bagian S5a)**:
  - Desktop Icons;
  - Jinja `desktop` dengan `DebugUndefined` dan escape MarkupSafe (S-MISC-02), lalu S-MISC-03 dipecah. Uji render
    terhadap rekaman tiga user. Konteks yang belum setara wajib di-port; guard sisa hanya boleh sebagai baris stub
    baru berjangkar (bahasa ≠ `en` → `SPEC.md:80`) atau diajukan ke U4b sebelum G3 (R10);
  - S-DESK-05: workspace tidak ada → `DoesNotExistError`; Error Log ikut S-HTTP-12, M5 `SPEC.md:411`.
- **Serah terima** `docs/m4/handoff-s05a.md`: status N0–N2/N6, perubahan baris S-PERM-01 (tujuh DocType Desk) untuk
  diterapkan G1 (M4-D22), baris upstream-map, dan daftar yang tersisa untuk S5b.
- **Pemilik**:
  - `crates/karat-desk/src/nav/{mod.rs,desk_views.rs,workspaces.rs,desktop_page.rs,desktop_icons.rs}`;
  - `crates/karat-perm/src/hooks/desk.rs`;
  - `crates/karat-desk/src/misc/desk_page.rs`, `crates/karat-desk/data/page-desktop.json`,
    `scripts/record-page-desktop.sh`, `scripts/record-nav-corpus.sh`;
  - `crates/karat-desk/tests/nav_db.rs`, `crates/karat-desk/tests/data/{desktop_page*,perm*}`;
  - `scenarios/desk/{desktop_page_*,desktop_installed_apps,workspace_*,getpage_*}.yaml`,
    `scenarios/read/perm/desk_doctypes_*.yaml`;
  - `docs/m4/handoff-s05a.md`.
- **Port/DB**: 18305, `karat_m4s05`.
- **Stub**: S-MISC-02 dihapus; S-MISC-03 dipecah; S-DESK-05 baru; bagian S-PERM-01 lewat handoff.
- **Syarat selesai**: N1 masuk paling lambat dua jam sesudah mulai; skenario `desk/desktop_page_*` dan
  `read/perm/desk_doctypes_*` lulus oracle vs Karat pribadi; uji DB `nav_db` hijau; `make check` hijau.
- **FR**: FR-DESK-2/6.

#### S5b Boot I-b: widget K-a, skenario v4 (M, gelombang 2)

- **N7 (K-a, M4-D6)**: Number Card `get_result`, `get_percentage_difference`, Dashboard Chart `get` dengan tiruan
  `cache_source` dan job `update_last_synced_on`, `create_dashboard_settings` nyata, dengan promosi `Internal(Load)`
  (M4-D18). `last_synced_on` didaftar volatile di aturan dbdiff.
- **N8 (sesudah G1)**: korpus direkam ulang terhadap v4, `desk/desktop_page_fixture_v4`, dan spec
  `desk-workspace.spec.ts` (Administrator: klik tile "Framework" → `/desk/build`, tanpa membuka workspace ber-chart di
  oracle hidup).
- **Skenario tulis** (`isolation: reset`, hanya di jendela gerbang atau CI): `write/desk/dashboard_settings_create`,
  `write/desk/workspace_widgets_admin` (boot.md 6 menaruhnya di `desk/`; dipindah karena `dashboard_chart.get` menulis
  `last_synced_on`), dan
  `write/desk/workspace_system_limited` (`user_limited` membuka System: `get_desktop_page`, `get_list Dashboard
  Settings`, `create_dashboard_settings`, `dashboard_chart.get` Group By).
- **Pemilik**:
  - `crates/karat-desk/src/nav/widgets.rs`, `crates/karat-doc/src/desk_widgets.rs`;
  - `crates/karat-desk/tests/data/desktop_page*` (rekaman v4), `scripts/record-nav-corpus.sh`;
  - `scenarios/desk/desktop_page_fixture_v4.yaml`;
  - `scenarios/write/desk/{dashboard_settings_create,workspace_widgets_admin,workspace_system_limited}.yaml`;
  - `e2e/tests/desk-workspace.spec.ts`.
- **Port/DB**: 18305, `karat_m4s05`.
- **Stub**: bagian widget S-DOC-12 lewat handoff (M4-D22).
- **FR**: FR-DESK-2/6.

#### S6a Boot II-a: fungsi murni dan sidebar (M–L, gelombang 1)

- **Fungsi murni lebih dulu** (tidak butuh `NavCtx`; butuh dependency `sha1` dari S1), dengan uji dari korpus dan
  tabel kasus boot.md 7.7:
  - `item_key`/`unlinked_key` (`sha1`);
  - `arrange_contents`;
  - `resolve_layers`;
  - `ShellIndex::resolve`.
- **N3** (sesudah commit N1 S5a): sidebar (basis, terhitung, visibilitas, filter, resolve, privat, onboarding),
  `module_sidebars`, dan `entity_module`.
- **Serah terima** `docs/m4/handoff-s06a.md` untuk S6b.
- **Pemilik**:
  - `crates/karat-desk/src/nav/{sidebar.rs,shells.rs,keys.rs}` (baris `mod` di `nav/mod.rs`);
  - `crates/karat-desk/tests/data/boot-*`, `crates/karat-desk/tests/sidebar_db.rs`;
  - `docs/m4/handoff-s06a.md`.
- **Port/DB**: 18306, `karat_m4s06`.
- **Syarat selesai**: uji unit fungsi murni dan tabel kasus boot.md 7.7 hijau; N3 lulus uji DB terhadap korpus v3;
  `make check` hijau.
- **FR**: FR-DESK-6 (bagian).

#### S6b Boot II-b: layer, dock, shell, boot diganti (L, gelombang 2)

- **N4**: `layers.rs` (jalur baca Custom Sidebar dan dock), `dock`/`app_rail_host`/`app_data`/`studio_apps`/
  `code_only_module_heirs`.
- **N5, titik jalur kritis**:
  - `canonical_shell`/`home_shell`, lalu boot diganti;
  - S-BOOT-01..13 dihapus;
  - guard S-BOOT-14/16 dipersempit (M4-D6);
  - guard dihapus dari jalur cache;
  - `scripts/record-boot.sh` hanya merekam dua key dan `timezone_info`.
  - Lulus: `desk/boot_user_limited`, `desk/boot_user_perm`, `www/desk_boot`, dan `write/api/csrf_user_desk`
    (label M4, tanpa kode CSRF baru, V2).
- **N6 (bagian S6b)**: bagian M4 S-BOOT-22:
  - home page Page;
  - Notification Settings dibuat dan di-commit saat `GET /desk` untuk user yang belum punya (J11; skenario
    `write/desk/notification_settings_boot` dengan `user_nosettings`, `isolation: reset`, M4-D4 g);
  - Custom Icon (`boot/custom_icon.rs`), `get_link_settings`, Letter Head/Web Form request untuk user selain
    Administrator.

  Sisanya ke S-BOOT-27..29. S6b tidak menyentuh `www/**`; `SessionBootFailed` milik S7.
- **N8**: `desk/boot_fixture_v4_{sidebar,dock,misc}` dan spec `desk-perm-nav.spec.ts` (`user_perm2` dengan modul
  ter-block).
- **Pemilik**:
  - `crates/karat-desk/src/nav/{sidebar.rs,layers.rs,shells.rs,dock.rs,apps.rs,keys.rs}`, `crates/karat-desk/src/boot/**`;
  - `crates/karat-desk/data/{boot-*.json,boot-guard.sql}`;
  - `scripts/record-boot.sh`;
  - `crates/karat-desk/tests/{boot_db.rs,sidebar_db.rs}`, `crates/karat-desk/tests/data/boot-*`;
  - `scenarios/desk/boot_*.yaml`, `scenarios/www/desk_boot.yaml`,
    `scenarios/write/desk/notification_settings_boot.yaml`;
  - `e2e/tests/desk-perm-nav.spec.ts`.
- **Port/DB**: 18306, `karat_m4s06`.
- **Stub**:
  - S-BOOT-01..13 dihapus;
  - S-BOOT-14/16 diberi jangkar;
  - S-BOOT-22 dipecah menjadi S-BOOT-27..29;
  - bagian Notification Settings S-DOC-12 lewat handoff (M4-D22).
- **FR**: FR-DESK-1/2/6.

#### S7 Mesin website minimum, FR-API-8, `SessionBootFailed` (L)

Urutan www.md:

1. W5 dan W4:
   - `ErrorPage` (S-HTTP-04) dan `respond_as_web_page` dengan tipe `page` dan `redirect`;
   - tipe respons `Binary`/`Download`/`Raw`/`Redirect` di `response.rs`, dipakai S9, S10, S11.
2. W2, W3, W9:
   - `NotFoundPage`, `NotPermittedPage`, `message`, `/me`, `TemplatePage` sempit;
   - boot web untuk user login (S-WWW-07).
3. W6, W7, W8, W11:
   - `web_logout`, `send_login_link` (POST D-4 utuh di kedua cabang, S-AUTH-15; M4-D7), dan `frappe.sessions.clear`;
   - skenario FR-API-8: sisi tolak GET untuk keenam endpoint E-19; sisi POST hanya `logout` dan `web_logout`
     (`upload_file` milik S10). POST `send_login_link`, `reset_password`, dan `update_password` tidak diskenariokan
     (M4-D4 f).
4. W10 dan W12:
   - `SessionBootFailed` (S-BOOT-26) langsung di `www/desk.rs:session_boot` (titiknya sudah ada di berkas milik S7);
   - Website Route Meta (S-WWW-10). Route `me` baru ada di fixture v4, jadi G1 menjalankan `scenarios/www/**`
     terhadap v4 (F-23).
5. W1: Website User `/desk` selalu HTML. Bagian yang butuh boot diverifikasi S16.
6. W13: draf spec `www-user-limited`, `www-website-user`, `www-session-expired` terhadap oracle, bertag `@M4`.

Penataan registri:

- S-WWW-01 dihapus dan sisanya menjadi S-WWW-12 `Permanen (SPEC.md:74)` (U3, E-21; aturan 5 sudah diperluas S1);
- S-WWW-05 menjadi "Saat app";
- S-WWW-09 ditulis ulang sebagai pengecualian (U4b); S-WWW-02/04 tidak disentuh S7 (port oleh S14, U4a);
- DEV-31 (hanya rujukan ke S-WWW-12) dan DEV-32 ditulis.

- **Pemilik**:
  - `crates/karat-desk/src/www/**`, `crates/karat-desk/templates/**` (gel. 1);
  - `crates/karat-http/src/response.rs` (gel. 1), `crates/karat-http/src/pipeline.rs` (gel. 1, rute website);
  - `crates/karat-auth/src/login.rs` (gel. 1, bagian logout dan `send_login_link`);
  - `scenarios/www/**` kecuali `desk_boot.yaml`;
  - `e2e/tests/www-*.spec.ts`.
- **Port/DB**: 18307, `karat_m4s07`.
- **Stub**:
  - S-HTTP-04, S-WWW-01, S-WWW-07, S-WWW-10, S-BOOT-26 dihapus;
  - S-WWW-12 dan S-AUTH-15 baru;
  - S-WWW-05/09 ditulis ulang.
- **Syarat selesai**: skenario `scenarios/www/**` miliknya lulus self-check oracle dan oracle vs Karat pribadi; tipe
  respons `Binary`/`Download`/`Raw`/`Redirect` dan `respond_as_web_page` di-commit dalam dua jam pertama (dipakai S9,
  S10, S11); draf spec `www-*` lulus `TARGET=oracle` lewat `scripts/e2e-oracle-local.sh`; `make check` hijau.
- **FR**: FR-DESK-1, FR-API-8.

#### S8 Link, pencarian, dokumen tertaut (L)

- **W1**: `search_link`/`search_widget` penuh.
  - Jalur `translated_doctype`: regex IGNORECASE diuji dengan korpus non-ASCII. Untuk bahasa `en` (`_()` identitas)
    jalurnya wajib setara. Bila hanya bahasa ≠ `en` yang tidak setara, jalur itu dijawab D-4 lewat baris cadangan
    S-DESK-07 (terjemahan M7 `SPEC.md:80`, bagian 4.2); D-4 tanpa ID stub dilarang.
  - Relevansi `LOCATE` dengan needle hasil `frappe.db.escape` (bug escape ditiru).
  - `or_filters` duplikat, `relevance_sorter`, `page_length`, `ignore_user_permissions` dengan `reference_doctype`.
  - Method `QUERY`.
- **W2**: registri query kustom dan `user_query`; S-DESK-02 untuk `query` yang tidak terdaftar. `query` tak valid
  dijawab HTML 404 lewat `respond_as_web_page` (S7).
- **W3**: `validate_link_and_fetch` (E-16) dan `get_link_title`.
- **W4**: `send_compressed_link_titles`/`_link_titles` (bagian S-QUERY-03). Report View dengan kolom Link berjudul
  sekarang 501 (V13). Commit W4 juga menjadikan `reportview.rs:add_user_info` `pub(crate)` untuk S13 dan mencatatnya
  di handoff (interfaces.md diperbarui gerbang).
- **W11**: `get_submitted_linked_docs` (`SubmittableDocumentTree`, `MAX_LINKED_DOCUMENTS_LISTED`, `truncated`) dan
  `cancel_all_linked_docs`. Cancel Desk rusak sejak M3 karena method ini (V13).
- **G12**: `awesomebar_search` dan `frappe.utils.global_search.search` di-port bila tercantum di
  `oracle-methods.json` S4.
- **Skenario**:
  - `read/search/**`, `read/link/**`, `write/linked/**`;
  - `desk/limited/{link_search,submit_cancel}`; `submit_cancel` memakai `isolation: reset` dan `volatile: KTS-\d{5}`.
- **Spec**: pemilik `desk-user-perm.spec.ts` mulai gelombang 2.
- **Pemilik**:
  - `crates/karat-desk/src/search/**`, `crates/karat-desk/src/form/linked_with.rs`, `crates/karat-desk/src/global_search.rs`;
  - `crates/karat-desk/src/reportview.rs` (gel. 2, hanya W4);
  - `scenarios/read/{search,link}/**`, `scenarios/write/linked/**`,
    `scenarios/desk/limited/{link_search,submit_cancel}.yaml`;
  - `e2e/tests/desk-user-perm.spec.ts` (gel. 2).
- **Port/DB**: 18308, `karat_m4s08`.
- **Stub**: S-QUERY-03 dipecah (bagian link title); S-DESK-02 baru; S-DESK-07 bila perlu; method keluar dari
  S-HTTP-02 (teks baris lewat handoff, M4-D22).
- **FR**: FR-DESK-3 (Cancel), FR-DESK-4 (Report View), FR-DESK-5.

#### S9 List, Report Builder, aksi massal (L)

- **W5**: `get_group_by_count` (termasuk `assigned_to`) dan `get_sidebar_stats`/`get_stats` (`scrub_user_tags`).
- **W6**: `set_list_settings` (List View Settings `Plain`).
- **W7**: `export_query` CSV dengan respons biner (`Content-Disposition` `unicode-escape`). Access Log dicatat lewat
  `deferred_insert` sebelum `can_export`. Excel menjadi S-DESK-03 (U4b).
- **W8**: `save_report`/`delete_report` dengan controller Report sempit (K-1).
- **W9**: `submit_cancel_or_update_docs`:
  - < 20 dokumen: sinkron;
  - 20..500: job sinkron sebelum respons (DEV-29);
  - > 500: 417;
  - `publish_progress` lewat API S12.
- **W10**: `delete_items` > 10 (S-DESK-01 dihapus); event `progress` dan `msgprint(realtime=True)`; timsort campuran
  menjadi S-DESK-06. Juga bagian ≤ 10 item S-DESK-01 (list.md 5.3): `doctype` kosong atau bukan teks
  (`frappe.delete_doc(None, d)` membaca `dt`/`dn` dari `form_dict`) dan item None/list/float/bool, dengan skenario
  `write/bulk/delete_items_edge`. `delete_bulk` (`karat-doc/src/delete.rs`, `reportview.py:delete_bulk` 818-856)
  memanggil `Ctx::flush_after_commit()` sesudah setiap `commit_and_chain` (M4-D10), sehingga urutan `progress(1),
  list_update(1), …` sama dengan oracle.
- **W13**: hook Contact/Address (`hooks/contact.rs`).
- **W14**: sisa S-QUERY-03 (doctype/field filter bukan str, `_assign`, `list(Decimal|float)`, `parenttype`, tabel kata
  kunci `sql_metadata`, K-4) dan S-QUERY-09.
- **K-2**: Error Log internal (DEV-37).
- **S-HTTP-21** bagian `as_csv` (`build_csv_response`, v1 `run_doc_method`).
- **Skenario**: `read/{list,reportview,fields}/**` (file baru), `write/{list,report,bulk}/**`;
  `read/fields/edge_keywords_irregular`, `read/reportview/doctype_non_str`, dan `update_non_str_keys` menjadi
  bergerbang.
- **Pemilik**:
  - `crates/karat-desk/src/{reportview.rs,listview.rs,delete_items.rs,handler.rs,bulk.rs,export.rs}` (gel. 3);
  - `crates/karat-doc/src/{report.rs,error_log.rs}`, `crates/karat-doc/src/delete.rs` (gel. 3, hanya `delete_bulk`),
    `crates/karat-perm/src/hooks/contact.rs`;
  - `scenarios/read/{list,reportview,fields}/**` (file baru), `scenarios/write/{list,report,bulk}/**`.
- **Port/DB**: 18309, `karat_m4s09`.
- **Stub**:
  - S-DESK-01 (termasuk bagian ≤ 10 item) dan S-QUERY-09 dihapus;
  - S-QUERY-03 menyisakan bagian virtual (M7);
  - bagian `as_csv` S-HTTP-21, bagian Contact/Address S-PERM-01, dan bagian Report/Error Log S-DOC-12 lewat handoff
    (M4-D22);
  - S-DESK-03 dan S-DESK-06 baru.
- **FR**: FR-DESK-3/4.

#### S10 Upload, multipart, controller File, Comment lampiran (XL)

Urutan files.md:

- **Multipart** `karat-http/src/multipart.rs`: semantik Werkzeug, 1.000 bagian, 413, batas body. S-HTTP-03 dihapus.
- **`upload_file`**:
  - v1 (`handler.upload_file`: izin `check_write_permission`, Guest 403) dan v2 (S-HTTP-20 dihapus);
  - `frappe.client.attach_file`, `remove_attach`, `core.api.file.*` (folder, pindah, `unzip_file` menurut U5).
- **Controller File `Ported`** (`karat-doc/src/file/*`, ±1.300 baris):
  - `validate`, `generate_file_name` (sufiks `content_hash[-6:]`, lalu acak);
  - `save_file`, `.temp-<nama>`, `is_private` (`handle_is_private_changed`), `on_trash` (job after-commit
    `_delete_file_on_disk`);
  - `protect_attached_files`, `max_attachments`, dedup `content_hash` lintas pemilik;
  - `AfterRollback::Fs` untuk ketiga cabang `on_rollback` (`FsUndo::{Remove, Restore, Move}`, M4-D9). Skenario
    `is_private_toggle` mendapat langkah rollback (update gagal sesudah pindah) dengan `fs_check`.
- **S-DOC-17** (`attach.rs`): data URL Text Editor, `attach_files_to_document`, salin lampiran saat amend, relink, hapus
  dokumen berlampiran. Sisanya Attachment Queue.
- **Comment lampiran**: Comment `Attachment`/`Attachment Removed` dengan dua `docinfo_update` (`add`, lalu `update`,
  `__unsaved: 1`) lewat API S12. Hapus File tidak mengirim `doc_update` induk (C8, V4).
- **PIL/PDF/ZIP** menurut U5 (DEV-35, DEV-36).
- **Rute di `pipeline.rs` (gel. 2)**: hanya `upload_file` v2 (S-HTTP-20). `/private/files` dan `/files` tidak
  disentuh dan tetap D-4 S-HTTP-06; S11 menambah rutenya di gelombang 3, karena modul `karat_http::files` belum ada di
  gelombang 2.
- **K32 L1a-2**: `write/lifecycle/review_shadow_attach_submit` (F2).
- **Skenario**:
  - `write/file/*` (±16 file: `upload_admin`, `upload_limited_private`, `upload_v2`, `upload_errors`,
    `multipart_shape`, `protect_limit`, `attach_field`, `text_editor_dataurl`, `remove_attach`, `delete_attached`,
    `is_private_toggle`, `orphan_shared_hash`, `pdf`, `chunked`, `remote_library`, `settings_reset`);
  - `desk/limited/upload_attach`.
- **Spec**: `desk-attach.spec.ts`.
- **Pemilik**:
  - `crates/karat-http/src/{multipart.rs,form.rs}`, `crates/karat-http/src/pipeline.rs` (gel. 2);
  - `crates/karat-doc/src/file/**`, `crates/karat-doc/src/comment.rs`;
  - `crates/karat-doc/src/{validate.rs,doc_events.rs,lifecycle.rs,delete.rs}` (gel. 2, hanya bagian S-DOC-17; hunk
    `notify_update` di `lifecycle.rs` milik S12);
  - `crates/karat-desk/src/file_api.rs`;
  - `scenarios/write/file/**`, `scenarios/desk/limited/upload_attach.yaml`,
    `scenarios/write/lifecycle/review_shadow_attach_submit.yaml`;
  - `e2e/tests/desk-attach.spec.ts` (bertag `@M4`; langkah Guest 403 `/private/files` baru lulus di Karat sesudah
    S11).
- **Port/DB**: 18310, `karat_m4s10`.
- **Stub**:
  - S-HTTP-03 dan S-HTTP-20 dihapus;
  - S-DOC-17 dipecah;
  - bagian File dan Comment lampiran S-DOC-12 dan method berkas S-HTTP-02 lewat handoff (M4-D22).
- **FR**: FR-API-7, controller File.

#### S11 Penyajian berkas, preflight, aset `node_modules` (M)

- **`/files/**`**: meniru `try_files`; berkas yang hilang dijawab `NotFoundPage` (S7).
- **`/private/files/**`**:
  - hook `has_permission`/PQC File (klausa `EXISTS` per DocType; `hooks/file.rs`);
  - emulasi X-Accel: `Cache-Control: private,max-age=3600,stale-while-revalidate=86400` untuk pemilik dan `no-store`
    untuk 403;
  - `ETag`/`Last-Modified` gaya nginx;
  - tabel `mimetypes` hasil `scripts/gen-mimetypes.sh`, dengan uji drift;
  - Access Log lewat `deferred_insert`.
- **`download_file`**, `get_max_file_size`, `get_file_picker_settings`.
- **S-HTTP-06 dipecah**: `/backups*` M5 `SPEC.md:396`, `/.well-known/*` M7 `SPEC.md:81`. Rute `/files` dan
  `/private/files` ditambahkan S11 di `pipeline.rs` (gel. 3, hunk sendiri lewat `--patch`; S14 memegang hunk lain).
- **Aset**: daftar izin `node_modules` di `karat-env.sh` (gel. 3), dengan uji drift terhadap rujukan `public/**` (G2,
  V14). Paket di luar daftar izin dijawab 404 (oracle 200): DEV-39.
- **Skenario**: `read/file/*` (`static`, `perm_list`, privat 200/403, Guest 403, berkas hilang 404).
- **Pemilik**:
  - `crates/karat-http/src/{files.rs,mimetypes.rs}`, `crates/karat-perm/src/hooks/file.rs`;
  - `crates/karat-http/src/pipeline.rs` (gel. 3, hunk rute berkas);
  - `crates/karat-desk/src/file_read.rs`;
  - `scripts/gen-mimetypes.sh`, `scripts/karat-env.sh` (gel. 3);
  - `scenarios/read/file/**`.
- **Port/DB**: 18311, `karat_m4s11`.
- **Stub**: S-HTTP-06 dipecah; bagian File S-PERM-01 dan Access Log S-MISC-04 lewat handoff (M4-D22); DEV-39.
- **FR**: FR-API-6.

#### S12 Realtime (L)

- **Hasil spike** S4 (`docs/m4/handoff-spike-sio.md`) dan keputusan G1 dipakai sejak awal. Fork socketioxide hanya
  lewat ADR dan orchestrator.
- **R1–R4**:
  - `publish_realtime` (resolusi room, `publish_progress`, `publish_to_*`, dedup per transaksi, `Now`/`AfterCommit`)
    sebagai implementasi `RealtimeSink`;
  - PUBLISH ke `redis_queue` dengan payload kanonis;
  - bridge pelanggan per proses (filter DB dan site; tanpa room berarti semua namespace site ber-DB sama);
  - runner after-commit menerbitkan item `Realtime` per commit, dan badan `Ctx::flush_after_commit()` diisi (M4-D10).
    S-DOC-09 dihapus: komentar di `karat-http/src/after_commit.rs` dan hunk `notify_update` di
    `karat-doc/src/lifecycle.rs` (baris 477; berkas milik S10 di gelombang 2, hunk ini milik S12 lewat `--patch`).
- **R5–R7**:
  - handler socket (`ping`/`pong`, keluarga subscribe/unsubscribe, `doc_open`/`doc_close`/`disconnect` dengan
    `doc_viewers` per proses, DEV-33);
  - izin per subscribe dengan identitas dibaca ulang (sid mati berarti Guest);
  - HTTP `frappe.realtime.has_permission` dan `get_user_info` (S-RT-02);
  - Flow/`open_in_editor` (DEV-34);
  - D-4 di handler socket menulis `tracing::error!` berteks `Karat M1:` (uji unit), supaya H9 menangkapnya.
- **R10, R12, R13**: pembersihan namespace; R12 (dua proses) dan R13 (dua site, dua prefix DB) sebagai uji
  integrasi cargo `crates/karat-realtime/tests/two_process.rs` dengan port ephemeral dan prefix Redis acak (pola
  `karat-auth/tests/auth_db.rs:sesi_redis_lintas_proses`), dijalankan tahap `rust` CI. Port 18312/18412 hanya untuk
  pengembangan.
- **`karat-env.sh` (gel. 2)** menulis `redis_queue`.
- **Skenario**:
  - `desk/realtime/*` (12–14 file: `connect`, `doc_list_update`, `doc_viewers`, `attachment_docinfo`,
    `submit_cancel`, `delete_items_progress`, `internal_inserts`, `kt_admin_only` (memakai KT Restricted),
    `if_owner_share`, `guest_public`, `after_logout`, `no_event`);
  - `desk/limited/realtime_{list,doc}`.
- **Spec**:
  - `desk-realtime-two.spec.ts`, satu file gabungan (C9): list lintas proses, form lintas proses, `doc_viewers` satu
    proses (C6), lampiran yang tampil di timeline `attachment_logs` B (C7);
  - komentar `desk-realtime.spec.ts` (M1) diperbarui.
- **Pemilik**:
  - `crates/karat-realtime/**`;
  - `crates/karat-http/src/after_commit.rs` (gel. 2);
  - hunk `notify_update` di `crates/karat-doc/src/lifecycle.rs` (gel. 2, `--patch`);
  - `scripts/karat-env.sh` (gel. 2);
  - baris registrasi bridge di `crates/karat-cli/src/main.rs`;
  - `scenarios/desk/realtime/**`, `scenarios/desk/limited/realtime_*.yaml`;
  - `e2e/tests/desk-realtime-two.spec.ts` (bertag `@M4`, memanggil `requireSecondProcess()`),
    `e2e/tests/desk-realtime.spec.ts`.
- **Port/DB**: 18312 dan 18412, `karat_m4s12`.
- **Stub**: S-RT-01, S-RT-02, S-DOC-09 dihapus.
- **FR**: FR-RT-1..4.

#### S13 Form dan docinfo (M)

- `frappe.desk.form.load.get_docinfo` whitelisted.
- `add_comments`/`get_document_comments` untuk tipe non-`Comment` (S-DOC-10 dipecah). Dokumen ber-Comment Shared
  (`kto-admin-4`, `ktt-shared-1`) dan Attachment (KT Types) kini 200 (V9).
- Hook Comment (`hooks/comment.rs`).
- `get_user_info_for_viewers` (memakai ulang `reportview.rs:add_user_info` yang dijadikan `pub(crate)` oleh S8 di
  commit W4, tanpa mengedit file itu).
- `active_sessions` (M4-D11), dengan hunk titik S-DOC-16 di `karat-doc/src/child.rs:215` dan `serialize.rs:238,304`
  lewat `--patch`.
- **Skenario**: `desk/docinfo_*` (Shared, Attachment, `user_perm`), `desk/attach_sidebar`, `desk/viewers_info`.
- **Pemilik**:
  - `crates/karat-desk/src/form/{docinfo.rs,load.rs,viewers.rs}`;
  - `crates/karat-perm/src/hooks/comment.rs`;
  - `crates/karat-doc/src/virtual_user.rs`, hunk `active_sessions` di `crates/karat-doc/src/{child.rs,serialize.rs}`
    (gel. 2);
  - `scenarios/desk/{docinfo_*,attach_sidebar,viewers_info}.yaml`.
- **Port/DB**: 18313, `karat_m4s13`.
- **Stub**:
  - S-DOC-10 dipecah (sisanya M5 `SPEC.md:355`);
  - bagian Comment S-PERM-01 lewat handoff (M4-D22);
  - S-DOC-16 ditulis ulang bila `active_sessions` di-port.
- **FR**: FR-DESK-3; acceptance 1 dan 2 (docinfo).

#### S14 Registri stub, pipeline, dan web block (M–L)

- **H10, `stub_registry`** (M4-D13 c):
  - aturan 7 (termasuk validasi rentang `SPEC.md:<n>`), 8 (nilai kolom "Kelas" yang sudah disisipkan bootstrap), dan
    9;
  - mode `KARAT_STUB_REPORT=1`;
  - uji parser (registri palsu lulus/gagal per aturan dan per gerbang, pengurai tabel pengecualian ADR 0003).
- **`crates/karat-cli/tests/todo_registry.rs`** (M4-D23 a).
- **Penulisan ulang kolom "Dihapus di"** untuk baris "Tetap + jangkar" (bagian 4.1): ±40 baris (43 baris > M4 tanpa
  `SPEC.md:` dan bukan "Saat app", dikurangi 3 yang dihapus: S-HTTP-08, S-WWW-10, S-BOOT-26). Kolom S-BOOT-19 dan
  S-META-08 diperbaiki. Nilai "Kelas" dikoreksi bila perlu. Tabel ADR 0003 disinkronkan dengan U4a/U4b. Baris milik
  banyak tahap (S-HTTP-02, S-HTTP-21, S-MISC-04, S-PERM-01, S-DOC-12) tidak disunting S14; perubahan jangkarnya ditulis
  di handoff untuk G3 (M4-D22).
- **Teks registri dan ADR** (R14): pembukaan `docs/stubs.md` diperbarui (aturan 5 diperluas, aturan 7–9, kolom
  "Kelas" sebagai sumber kebenaran kelas guard); tabel ADR 0003 merujuk kolom itu.
- **Kode**:
  - S-HTTP-08 di-port (`api/__init__.py:47-56`, `log_api_requests` lewat `deferred_insert`);
  - S-HTTP-13 dipecah: CORS `app.py` ±40 baris di `cors.rs`; `monitor`, `enable_frappe_logger`, dan
    `read_from_replica` yang truthy dijawab D-4 (pola `rate_limit`, ±20 baris, uji unit) sebelum didaftarkan ke U4b;
  - ekor S-MISC-01 (`frappe.scrub(None)`);
  - S-PERM-01: hook Notification Settings dan Event (`hooks/misc.rs`); hook Flow* `Permanen (SPEC.md:73)` (lewat
    handoff);
  - S-QUERY-07 `Permanen (SPEC.md:460)`; S-QUERY-08: bagian (2) NFR-1, bagian (1) U4b;
  - **U4a**: port web block/footer (±600; `env.rs:web_block` sekarang hanya mencetak konstanta "Standard Footer"
    fixture) dan top bar (±300) di `crates/karat-desk/src/www/env.rs` dan `crates/karat-desk/templates/**`, dengan
    acuan upstream `frappe/website/web_template/standard_footer/`, `frappe/templates/includes/footer/*`,
    `frappe/templates/includes/navbar/*`, dan konteks Website Settings
    (`website/doctype/website_settings/website_settings.py:get_website_settings`), sehingga `/login` tidak lagi 501
    bila Website Settings berisi footer atau top bar. Skenario `isolation: reset` `write/www/login_footer_topbar`
    (menulis Website Settings lalu `/login`), hanya di jendela G3 atau CI. S-WWW-02/04 dihapus.
- **G4**: `crates/karat-doc/tests/d4_paths.rs`, uji DB Karat-only untuk ±21 jalur D-4 tanpa skenario (fail-closed dan
  baris log).
- **Pemilik**:
  - `crates/karat-cli/tests/{stub_registry.rs,todo_registry.rs}` (gel. 3);
  - `docs/adr/0003-stub-m1-melewati-m4.md` (gel. 3);
  - pembukaan, kolom "Kelas", dan baris "acceptance (kolom)" tunggal-pemilik di `docs/stubs.md`;
  - `crates/karat-http/src/cors.rs`, `crates/karat-http/src/pipeline.rs` (gel. 3, hunk selain rute berkas S11);
  - `crates/karat-desk/src/www/env.rs` dan templat footer/navbar (gel. 3, hanya web block dan top bar);
  - `crates/karat-desk/src/misc/session_defaults.rs`, `crates/karat-perm/src/hooks/misc.rs`;
  - `crates/karat-doc/tests/d4_paths.rs`;
  - `scenarios/write/www/login_footer_topbar.yaml`.
- **Port/DB**: 18314, `karat_m4s14`.
- **Stub**: S-HTTP-08, S-WWW-02, S-WWW-04 dihapus; S-HTTP-13 dan S-MISC-01 dipecah; kolom "Dihapus di" ±40 baris
  ditulis ulang dengan jangkar.

#### S15 Sisa review L1 (K32) dan L5-02 (S)

- Butir M4 di bagian 7 (selain L1a-2 milik S10 dan L1a-3 milik S1), 10 skenario untuk temuan yang baru punya uji unit,
  dan perapian L1d-4 sesudah H6.
- Uji DB bukti untuk L1a-4 (M7).
- L5-02 (M4-D17).
- Skenario `isolation: reset` dijalankan di jendela G3. Skenario DNR yang berhasil menyisipkan (F5) wajib `reset`,
  karena `counter` Document Naming Rule bergeser.
- **Pemilik**:
  - `scenarios/write/{validate,naming,child,lifecycle,perm,api,guard}/review_*.yaml` (file baru selain milik S1/S10),
    `scenarios/write/lifecycle/review_iso_basic_time.yaml` (file lama, langkah L1b-2),
    `scenarios/read/naming/uuid_int_name_read.yaml`, `scenarios/write/api/review_orjson_fallback.yaml`;
  - `crates/karat-doc/src/{naming/**,perm_write.rs,validators.rs,validate.rs}` (gel. 3);
  - `crates/karat-db/src/singles.rs`.
- **Port/DB**: 18315, `karat_m4s15`.

#### S16 Integrasi acceptance (M)

Ukuran dinaikkan ke M (F-12): integrasi E2E penuh di Karat pertama kali terjadi di sini, dan di M3 Gerbang 4 justru
menemukan divergensi lewat CI. Mode laporan `@M4` sejak gelombang 1 (M4-D3) dan kerangka berjalan di G2/G3 (bagian 3.3)
mengurangi kejutannya.

- Spec dijalankan di kedua target:
  - spec: `desk-user-limited`, `desk-user-perm`, `desk-attach`, `desk-realtime-two`, `desk-workspace`, `desk-perm-nav`,
    `www-*`;
  - `TARGET=oracle` di jendela G4 (spec ber-seri, `E2E_SUBMITTABLE="KT Submittable"`, M4-D4 c);
  - `TARGET=karat` lewat `scripts/e2e-karat.sh` dengan `KARAT_MILESTONE=M4` (H9 tegas di kedua log, proses kedua).
- Ekspektasi literal diperbarui dari oracle v4 (`limited-can-read.json`). Daftar izin `watchErrors` dibuat eksplisit,
  misalnya satu 403 `getpage` untuk `/desk/error-log`. Langkah `desk-user-limited` yang membuka workspace System hanya
  dijalankan di run berpemulihan (M4-D4 b).
- Skenario `desk/limited/{desk_boot,not_permitted}` ditulis. Seluruh `desk/limited/*` dijalankan; H5 tegas untuk
  `desk/`.
- **Audit G12**: method yang dipanggil spec di oracle (`e2e/tests/data/oracle-methods.json`) wajib terdaftar di
  registri Karat. Pengecualian hanya untuk (a) method milik FR > M4 yang jangkar `SPEC.md:<n>`-nya tercantum di
  `e2e/tests/data/oracle-methods-anchored.tsv` (dan diteruskan ke kolom S-HTTP-02 lewat handoff), atau (b) method yang
  didaftarkan sebagai usulan pengecualian U4b di ADR 0003. Method FR-DESK-1..6 yang masih jatuh ke S-HTTP-02 di-port
  oleh pemilik path lewat baris `G4`, tidak dihindari spec (ADR 0003 baris S-HTTP-02). Cek mesinnya uji
  `crates/karat-cli/tests/oracle_methods.rs` (registri dibangun seperti `karat serve`), dijalankan tahap `rust`.
- Daftar 5xx tiruan oracle (E-18) dan batas yang diketahui ditulis ke `docs/m4/handoff-s16.md`.
- **Pemilik**:
  - `scenarios/desk/limited/{desk_boot,not_permitted}.yaml`;
  - `e2e/tests/desk-user-limited.spec.ts` (gel. 4), `e2e/tests/data/**` (gel. 4);
  - `crates/karat-cli/tests/oracle_methods.rs`;
  - `docs/m4/handoff-s16.md`.
- **Port/DB**: 18316 dan 18416, `karat_m4s16`.

#### S17 Bench NFR-2 (M)

- **`scripts/bench.sh`** (bench.md 7.1):
  - prasyarat `oha` terpatok;
  - binary release dari `CARGO_TARGET_DIR=/mnt/01DBBA1D2B3C1F60/karat-release`;
  - DB `karat_m4s17` (masuk pola pembersihan dan cek pra-gelombang);
  - penjaga sopan (load 1 menit > 2,5 berarti batal);
  - urutan O/K berselang-seling;
  - akuntansi CPU `/proc`;
  - memori M1–M4;
  - data mentah (`oha` JSON, sampel `/proc`) ke `target/bench/<stamp>/`, ringkasan TSV ke `docs/bench/<stamp>.tsv`,
    plus stempel, git rev, dan sha256 binary release;
  - ringkasan Markdown.
- `scripts/bench_summary.py`, target `make bench`.
- **Skenario titik**: `read/bench/{points,payload_big}.yaml`, harus lulus sebelum mengukur.
- **Langkah pengukuran** (M4-D15):
  - Sejak awal tahap: kerjakan B7–B9 (cache info User, Permission Type, peta Server Script), B10 (`--max-inflight`),
    dan B5 (batas L1 meta) menurut putusan B0 (`docs/m4/handoff-b0.md`), supaya perubahan jalur panas direview G3.
  - B7 juga memegang klausa `clear_document_cache` User (C17).
  - G3 mengukur ulang dengan `bench.sh` di slot sepi; bila masih di bawah target, sisa B-item dicatat untuk G4 dengan
    usulan E-20, bukan menunda Gate 2.
- **Draf `docs/bench.md`** berisi protokol, hasil B0, dan hasil G3.
- **Pemilik**:
  - `scripts/{bench.sh,bench_summary.py}`, `scenarios/read/bench/**`, `docs/bench.md`, `docs/bench/**` (gel. 3);
  - B5–B10 bila diambil: `crates/karat-perm/src/rights.rs`, `crates/karat-auth/src/user.rs`,
    `crates/karat-http/src/lib.rs`, `crates/karat-meta/src/{cache.rs,form.rs}`, dan hunk `permission_query_scripts`
    di `crates/karat-perm/src/hooks/{mod.rs,core.rs}` (B9, `--patch`; berkas dipecah S1);
  - baris flag di `crates/karat-cli/src/main.rs`.
- **Port/DB**: 18317, `karat_m4s17`.

#### S18 Penutupan M4 dan laporan Gate 2 (S)

- **CI**: `scripts/ci.sh` dengan bawaan `KARAT_MILESTONE=M4` (H8). Karena ketegasan sudah mengikuti
  `KARAT_MILESTONE` sejak S3/S4 (M4-D3), S18 hanya mengganti nilai bawaan dan menghapus cabang mode laporan `@M4`.
  `scripts/check-m4-docs.sh` (M4-D23 b) ditulis dan dipasang di tahap `rust`.
- **Pengukuran resmi** di slot tanpa agen lain, lalu `docs/bench.md` final (data mentah dan ringkasan TSV seperti
  S17).
- **Dokumen**:
  - data dan laporan Gate 2 (bagian 11) di `docs/m4/report.md`;
  - `CHANGELOG.md` bagian M4;
  - `CLAUDE.md`: status M4, port 8023, fixture v4 bila belum;
  - `docs/spec-errata.md` (E-16..E-19, E-21, E-20 bila perlu), ditambah catatan pada E-15 bahwa kelas guard kini ada
    di kolom "Kelas" `docs/stubs.md` dan tabel ADR 0003 hanya merujuknya (R14);
  - `docs/upstream-map.md`: gabungan bagian "Upstream map" handoff gelombang 5 dan pemeriksaan G13;
  - pemeriksaan `TODO` (mesin: `todo_registry`), `docs/stubs.md`, dan `docs/deviations.md`.
- **Tiga run** `ci.sh full` berturut-turut untuk HEAD akhir dengan tree bersih (K31). Commit stempel sesudahnya hanya
  menyentuh `docs/`, `CHANGELOG.md`, dan `CLAUDE.md`; laporan mencatat `git diff --name-only <rev_ci>..HEAD`, lalu
  `scripts/ci.sh rust` dijalankan untuk HEAD akhir (M4-D23 c).
- **Pembersihan**: DB tahap, `var/sites-*`, prefix Redis, target release `/mnt`. Target `/mnt` disimpan sampai Gate 2
  diputus.
- **Pemilik**:
  - `scripts/ci.sh` (gel. 5), `scripts/check-m4-docs.sh`;
  - `docs/m4/report.md`, `docs/bench.md`, `docs/bench/**` (gel. 5);
  - `docs/adr/0003-stub-m1-melewati-m4.md` (gel. 5);
  - `CHANGELOG.md`, `CLAUDE.md`, `docs/spec-errata.md`, `docs/upstream-map.md`.
- **Port/DB**: 18318, `karat_m4s18`.

### 3.3 Gerbang integrasi

| Gerbang | Isi | Syarat lanjut |
| --- | --- | --- |
| G1 | Semua commit gelombang 1 masuk dan tree bersih; tidak ada agen tahap yang masih hidup. Jendela fixture v4 dijalankan agen gerbang (port 18510, DB `karat_m4g1`) dengan prosedur `docs/m4/handoff-s02.md`, termasuk pembangkitan ulang `e2e/tests/data/**`, `scenarios/www/**` terhadap v4, dan langkah akhir M4-D4 (a). Perubahan baris registri milik banyak tahap dari handoff diterapkan (M4-D22). Hasil spike socketioxide dicatat. Review adversarial gelombang 1 (kontrak dan alat, harness, website, boot parsial) dimulai sesudah jendela selesai dan oracle dipulihkan. Daftar method audit S4 dibagikan ke pemilik. ORCH meregenerasi `owners.tsv`, mencocokkan `interfaces.md`, dan memangkas disk bila perlu | `ci.sh full` gerbang M3 lulus di v4. Self-test harness `--repeat 2` stabil. `NavCtx` dan N1 S5a sudah masuk. Uji kering S2 tercatat lulus |
| G2 | Boot diganti (N5). Jendela pemulihan untuk skenario `reset` gelombang 2 dan verifikasi tulis temuan review. Gerbang flake: skenario M4 `--self-check --repeat 3` dan spec `@M4` `--repeat-each=3` di kedua target (M4-D3). Kerangka berjalan: `desk-user-limited` langkah a–d dengan `TARGET=karat` dalam mode laporan. Proyeksi waktu CI dan keputusan paralel `e2e-karat`. Review gelombang 2 (boot, Link, berkas, realtime, docinfo, lensa keamanan: izin File, traversal path `/private/files` dan `/files`, otorisasi room socket) | `ci.sh full` M3 lulus. S-BOOT-01..13 hilang. `write/api/csrf_user_desk` lulus. Tidak ada hasil berbeda antar-ulangan yang belum punya pemilik |
| G3 | Jendela `reset` S14/S15. Pengukuran ulang bench (`bench.sh`) di slot sepi. Gerbang flake seperti G2. Kerangka berjalan: `desk-realtime-two` langkah a–b dengan `TARGET=karat` dalam mode laporan. Review gelombang 3 (list dan aksi massal, berkas, registri, perubahan jalur panas B7–B10) | `ci.sh full` M3 lulus. Laporan aturan 7–9 tanpa pelanggaran, kecuali baris yang menunggu U4b |
| G4 | E2E dua target (S16). Gerbang flake seperti G2. `KARAT_MILESTONE=M4 scripts/ci.sh full` sebagai gladi resik. Review integrasi | `KARAT_MILESTONE=M4 scripts/ci.sh full` lulus dengan aturan 7–9, H5, H9, dan spec `@M4` tegas (M4-D3). Daftar 5xx tiruan lengkap. Uji audit G12 hijau |

Setiap gerbang diakhiri langkah M4-D4 (a) dan pelepasan kunci jendela. Baris `G<n>` di `docs/m4/owners.tsv` diisi
orchestrator per gerbang dengan path perbaikan yang diizinkan (M4-D22 c). Waktu serial per gerbang dianggarkan
±2–3 jam (bagian 8).

## 4. Pemetaan stub → tahap

Registri HEAD `2db826c`: 82 baris. Rinciannya: 27 baris semuanya ≤ M4, 4 campuran (S-BOOT-22, S-QUERY-03, S-DOC-12,
S-PERM-01), dan 51 murni > M4 (acceptance.md 5.3).

Aturan pemecahan mengikuti E-15:

- setiap sisa wajib berjangkar SPEC/D-12, berbentuk `Permanen (SPEC.md:73|74|460)` (E-21), atau menjadi pengecualian
  bernama;
- baris tidak dipindah ke `docs/deviations.md` hanya untuk memenuhi acceptance;
- setiap tahap hanya mengedit baris ID miliknya; baris milik banyak tahap dalam satu gelombang (S-PERM-01,
  S-DOC-12, S-HTTP-02, S-HTTP-21, S-MISC-04) disunting hanya oleh agen gerbang dari catatan handoff (M4-D22);
- kolom "Kelas" disisipkan bootstrap untuk semua baris; S14 mengoreksi nilainya dan memegang baris tanpa pemilik
  topik;
- S18 memeriksa keseluruhan.

### 4.1 Baris ≤ M4 dan campuran

| Stub | Tahap | Hasil | Sisa dan jangkar |
| --- | --- | --- | --- |
| S-HTTP-03 multipart D-4 | S10 | Dihapus | — |
| S-HTTP-04 halaman error HTML minimal | S7 | Dihapus | — |
| S-HTTP-06 `/backups`, `/private/files`, `/.well-known` | S10 (rute), S11 | Dipecah: `/private/files` nyata | `/backups*` M5 `SPEC.md:396`; `/.well-known/*` M7 `SPEC.md:81` |
| S-HTTP-20 `upload_file` v2 | S10 | Dihapus | — |
| S-WWW-01 routing website statis | S7 | Dihapus | Penerus S-WWW-12 `Permanen (SPEC.md:74)` (U3, E-21; DEV-31 merujuknya) |
| S-WWW-07 boot web user login | S7 | Dihapus | — |
| S-BOOT-01..13 (13 baris rekaman navigasi) | S6b (data dari S5a, S6a) | Dihapus saat N5 | — |
| S-QUERY-09 key non-str `update` | S9 | Dihapus | — |
| S-RT-01 socket tanpa emit | S12 | Dihapus | — |
| S-RT-02 `has_permission`/`get_user_info` HTTP | S12 | Dihapus | — |
| S-MISC-02 Jinja `desktop` rekaman | S5a | Dihapus | Guard sisa hanya sebagai baris baru berjangkar (bahasa ≠ `en` → `SPEC.md:80`) atau U4b sebelum G3 |
| S-MISC-03 cabang `getpage` | S5a | Dipecah | Jinja page lain "Saat app" (`docs/m1/decisions.md:23`); field virtual M7 `SPEC.md:83` |
| S-DOC-09 `notify_update` dibuang | S12 | Dihapus (klausa `clear_cache` no-op ikut hilang; cache User B7 milik S17, C17) | — |
| S-DOC-17 lampiran butuh controller File | S10 | Dipecah: data URL, Attach, amend, relink, hapus berlampiran nyata | Attachment Queue M5 `SPEC.md:411`; hook berkas app lain "Saat app" |
| S-DESK-01 `delete_items` > 10, dan D-4 ≤ 10 item (`doctype` kosong/bukan teks, item None/list/float/bool) | S9 | Dihapus, termasuk bagian ≤ 10 item (`write/bulk/delete_items_edge`) | Timsort campuran → S-DESK-06 (U4b) |
| S-BOOT-22 cabang boot (campuran) | S6b | Dipecah: bagian M4 nyata | S-BOOT-27 setup wizard `SPEC.md:389`; S-BOOT-28 hook app lain M6 `SPEC.md:383`; S-BOOT-29 Frappe Cloud/Pulse (U4b) |
| S-QUERY-03 cabang reportview (campuran) | S8 (link title, gel. 2), S9 (sisa, gel. 3) | Dipecah | DocType virtual M7 `SPEC.md:83` |
| S-DOC-12 controller `Unported` (campuran) | Kode: S5b (widget), S6b (Notification Settings), S10 (File, Comment lampiran) di gel. 2; S9 (Report, Error Log) di gel. 3. Teks baris: G2 dan G3 dari handoff (M4-D22) | Dipecah | M5 `SPEC.md:411`, M6 `:412`, M7 `:82` (`File.after_rename`), `:83` |
| S-PERM-01 hook izin (campuran) | Kode: S5a (7 DocType Desk, gel. 1), S13 (Comment, gel. 2), S9 (Contact, Address), S11 (File), S14 (Notification Settings, Event) di gel. 3. Lokasi: S1 (gel. 1). Teks baris: G1, G2, G3 dari handoff | Dipecah | Jangkar per DocType (ditulis lewat handoff S14, diterapkan G3): Communication dan User Email M6 `SPEC.md:370`, `:412` (email; sama dengan kolom registri sekarang dan acceptance.md 5.3, bukan timeline `:355`); Tag Link M5 `:411`; Document Follow M5 `:355`; User Invitation M5 `:357` (FR-DESK-9; hook `hooks.py:159,192`); Attachment Queue M5 `:411`; Workflow Action M6 `:359`; Prepared Report M6 `:360`; DocType virtual M7 `:83`; Flow* `Permanen (SPEC.md:73)` (E-21) |

Baris > M4 yang disentuh M4:

| Stub | Tahap | Tindakan |
| --- | --- | --- |
| S-HTTP-02 | Kode: semua pemilik method; audit S16 (uji `oracle_methods`). Teks baris: gerbang dari handoff | Method alur Desk user biasa (FR-DESK-1..6) keluar dari jalur, tanpa jalan keluar "dihindari spec". Sisa M6 `SPEC.md:385` dan `:404-412` |
| S-HTTP-08 | S14 | Dihapus (port) |
| S-HTTP-13 | S14 | Dipecah: CORS di-port; `rate_limit` M5 `SPEC.md:330`; `monitor`/logger/replica dijadikan D-4 bila truthy, lalu U4b |
| S-WWW-02, S-WWW-04 | S14 | Di-port (U4a), dihapus |
| S-HTTP-19, S-WWW-09, S-META-09, S-QUERY-05, S-QUERY-08 (1) | S14, S7 (S-WWW-09) | Pengecualian bernama (U4b) |
| S-HTTP-21 | Kode: S9 (`as_csv`). Teks baris: G3 dari handoff S9 dan S14 | `as_csv` di-port; bagian (c) U4b (jangkar FR-API-1 M3 `SPEC.md:336` tidak sah); bagian (a)/(b) lain sudah berjangkar M5–M7 |
| S-WWW-05 | S7 | "Saat app" (D-12) |
| S-WWW-10, S-BOOT-26 | S7 | Dihapus |
| S-BOOT-14, S-BOOT-16 | S6b | Guard dipersempit; M7 `SPEC.md:80`, M6 `SPEC.md:361` |
| S-BOOT-19, S-META-08 | S14 | Kolom diperbaiki: M6 `SPEC.md:390`, `:389-390` |
| S-QUERY-07 | S14 | `Permanen (SPEC.md:460)` (NFR-1, E-21) |
| S-AUTH-13 | S14 | Email M6 `SPEC.md:370`/`:412`; setup wizard `SPEC.md:389` |
| S-MISC-01 | S14 | Ekor `ref_doctype` di-port; sisa M7 `SPEC.md:80` |
| S-MISC-04 | Kode: S11 (Access Log), S14 (API Request Log). Teks baris: G3 dari handoff | Tetap, ditambah Access Log dan API Request Log; M5 `SPEC.md:369` |
| S-DOC-10 | S13 | Dipecah; sisa M5 `SPEC.md:355` |
| 24 baris "Tetap + jangkar" lain (S-HTTP-05/12/18, S-WWW-03/11, S-BOOT-18, S-META-02/05/06/07, S-QUERY-04/06, S-AUTH-03/10/11/12/14, S-MISC-05, S-DOC-08/14/16/18/19, S-PERM-02) | S14 | Jangkar per acceptance.md 5.3 |
| S-AUTH-09, S-DOC-13, S-DOC-15, S-DOC-20 | — | Sudah berjangkar atau sudah menjadi pengecualian |

Proyeksi:

- 29 baris dihapus utuh, termasuk S-WWW-01 yang punya penerus serta S-WWW-02/04 (U4a);
- 10 baris dipecah;
- 9 baris baru (ditambah S-DESK-07 bila perlu);
- registri akhir ±62 baris, semuanya > M4, "Saat app", atau `Permanen (SPEC.md:73|74|460)`, berjangkar, dan berkelas.

### 4.2 Alokasi ID stub baru

| ID | Tahap | Isi | Jangkar |
| --- | --- | --- | --- |
| S-DESK-02 | S8 | `search_widget` dengan `query` whitelisted yang tidak ada di registri Rust | Per kelompok query (`SPEC.md:357`, `:360`, `:370`, `:411`) dan "Saat app" |
| S-DESK-03 | S9 | `export_query` Excel dan `export_in_background` | Pengecualian (U4b) |
| S-DESK-04 | S9 (cadangan) | `save_report` di luar Report Builder non-standar, hanya bila K-1 diubah | M6 `SPEC.md:412` |
| S-DESK-05 | S5a | `get_desktop_page` untuk workspace yang tidak ada (Error Log) | M5 `SPEC.md:411` |
| S-DESK-06 | S9 | Daftar ≥ 64 item bertipe campuran (timsort `merge_at`) | Pengecualian (U4b) |
| S-DESK-07 | S8 (cadangan) | `search_widget` jalur `translated_doctype` untuk bahasa ≠ `en`, hanya bila regex IGNORECASE Rust tidak setara dengan `re` Python pada korpus non-ASCII | Terjemahan M7 `SPEC.md:80` |
| S-WWW-12 | S7 | Path website di luar daftar M4-D7 | `Permanen (SPEC.md:74)` (non-goal website, U3, E-21) |
| S-AUTH-15 | S7 | POST `send_login_link` di kedua cabang; guard selalu menyala untuk POST (M4-D7) | Cabang email M6 `SPEC.md:370`, `:412`; cabang mati karena `@rate_limit` belum di-port, FR-AUTH-7 M5 `SPEC.md:330`. "Dihapus di" = `M5, M6` |
| S-BOOT-27..29 | S6b | Setup wizard / hook app lain / Frappe Cloud dan Pulse | `SPEC.md:389` / M6 `:383` / U4b (S-BOOT-29) |
| S-HTTP-22 | S10 (cadangan) | PIL/PDF/ZIP, hanya bila U5 ditolak | Pengecualian |
| S-RT-03 | S12 (cadangan) | Sisa realtime yang ternyata butuh jangkar | Per isi |

### 4.3 Tabel E-15 (acceptance 3)

| Syarat | Cek mesin | Pemilik | Bergerbang |
| --- | --- | --- | --- |
| (1) Bagian ≤ M4 hilang | `stub_registry` aturan 6, `KARAT_STUB_GATE=M4` | Pemilik baris; teks baris multi-owner oleh gerbang (M4-D22) | Mengikuti `KARAT_MILESTONE ≥ M4`: gladi G4, bawaan sejak S18 |
| (1b) Kolom "Dihapus di" sah: token `M<n>`, "Saat app", atau `Permanen (SPEC.md:73\|74\|460)` | Aturan 5 diperluas (E-21) | S1 (gel. 1) | Selalu (aturan lama tetap tegas) |
| (2) Jangkar `SPEC.md:<n>` di rentang sah, D-12 `docs/m1/decisions.md:23`, atau pengecualian bernama | Aturan 7: pengurai tabel ADR 0003 "Pengecualian biaya bernama" ditambah validasi rentang (baris FR M5/M6/M7, `:45`, `:77-83`, `:404-412`, rentang E-21), dengan uji bahwa baris rentang itu masih memuat penandanya | S14; U4a/U4b | Laporan (`KARAT_STUB_REPORT=1`) bila `KARAT_MILESTONE < M4`; tegas bila ≥ M4 (gladi G4, bawaan S18) |
| (3) Kelas guard per baris | Aturan 8 (kolom "Kelas" sebelum "Dihapus di": `D-4`, `diam`, `D-4+diam`; nilai awal oleh bootstrap ORCH) | S14 | Idem |
| (3b) Tanpa kata "dinilai" | Aturan 9 | S14 | Idem |
| (4) Nol 501, nol 5xx khusus Karat, dan nol log `Karat M1:` di E2E `user_limited` dan difftest `desk/` (E-18) | H5 (langkah bergerbang `GAGAL D4-LOG`), H9 (grep **kedua** log `e2e-karat.sh`, proses A dan B), H11 (ringkasan 5xx tiruan) | S3, S4, S16 | Idem |
| (4b) Method yang dipanggil Desk `user_limited`/`user_perm` di oracle terdaftar di registri Karat (audit G12, S-HTTP-02) | `crates/karat-cli/tests/oracle_methods.rs` atas `e2e/tests/data/oracle-methods.json` dan `oracle-methods-anchored.tsv` | S4 (rekaman), S16 (uji) | Tahap `rust`, tegas sejak G4 |

## 5. Tata letak suite dan pemilik skenario

### 5.1 Direktori

| Direktori | Isi | Pemilik |
| --- | --- | --- |
| `scenarios/desk/limited/` | Alur acceptance 1–2 sebagai `user_limited`/`user_perm`: `desk_boot`, `not_permitted`, `link_search`, `submit_cancel` (`reset`), `upload_attach`, `realtime_list`, `realtime_doc` | S16 (`desk_boot`, `not_permitted`), S8, S10, S12 |
| `scenarios/desk/` (boot) | `boot_user_*`, `boot_fixture_v4_*`, `desktop_page_*`, `desktop_installed_apps`, `workspace_*` tanpa chart, `getpage_*` | S5a, S6a/S6b |
| `scenarios/desk/realtime/` | 12–14 skenario socket (H4) | S12 |
| `scenarios/desk/` (form) | `docinfo_*`, `attach_sidebar`, `viewers_info` | S13 |
| `scenarios/www/` | ±14 skenario website dan FR-API-8 (sisi tolak GET; POST hanya `logout`, `web_logout`) | S7 (`desk_boot` milik S6b) |
| `scenarios/write/www/` | `login_footer_topbar` (`reset`, menulis Website Settings; U4a) | S14 |
| `scenarios/read/perm/desk_doctypes_*` | Hook izin tujuh DocType Desk, termasuk 1064 Number Card | S5a |
| `scenarios/read/{search,link}/`, `scenarios/write/linked/` | Link, pencarian, dokumen tertaut | S8 |
| `scenarios/read/{list,reportview,fields}/` (file baru), `scenarios/write/{list,report,bulk}/` | List, Report Builder, aksi massal, termasuk `write/bulk/delete_items_edge` (≤ 10 item) | S9 |
| `scenarios/write/file/`, `scenarios/read/file/` | Upload dan controller File / penyajian berkas | S10 / S11 |
| `scenarios/write/desk/` (semua `isolation: reset`) | `notification_settings_boot` (`user_nosettings`); `dashboard_settings_create`, `workspace_widgets_admin`, `workspace_system_limited` (workspace ber-chart menulis oracle, M4-D4 b) | S6b; S5b |
| `scenarios/write/harness/` | Self-test `multipart_echo`, `fs_check`, `realtime_poll` | S3, S4 |
| `scenarios/write/*/review_*`, `scenarios/read/naming/uuid_int_name_read` | K32 | S15 (L1a-2 S10, L1a-3 S1) |
| `scenarios/read/bench/` | Titik T1–T10 dan payload besar | S17 |

Semua file baru berlabel `milestone: M4`. Skenario yang meniru 5xx oracle tidak ditaruh di `desk/` kecuali sudah ada
di sana sejak M1–M3 (E-18). Bug 1064 tetap di `read/perm/`.

### 5.2 Spec Playwright

Semua test di spec M4 bertag `{ tag: '@M4' }` (M4-D3). Spec draf yang ditulis sebelum G1 dijalankan ke oracle hidup
hanya dengan `E2E_SUBMITTABLE` bawaan (DocType hash) dan tanpa membuka workspace ber-chart (M4-D4 b, c).

| Spec | Isi | Penulis (gel.) | Pemilik integrasi |
| --- | --- | --- | --- |
| `desk-user-limited.spec.ts` | Acceptance 1 lengkap: langkah a–i acceptance.md 7.3 dengan koreksi C7/C8; langkah workspace System hanya di run berpemulihan | S4 (1) | S16 (4) |
| `desk-user-perm.spec.ts` | Link `user_perm` dengan `reference_doctype` divariasikan; nilai terlarang ditolak `validate_link_and_fetch` `{}` | S4 (1) | S8 (2), S16 |
| `desk-attach.spec.ts` | Upload privat/publik, batas lampiran, hapus, Guest 403 | S10 (2) | S16 |
| `desk-realtime-two.spec.ts` | Acceptance 2 (C6, C7, C9); `requireSecondProcess()`: untuk `TARGET=karat` gagal bila `KARAT_URL_B` kosong atau sama dengan `KARAT_URL`, dan request browser B wajib menuju port 8023 | S12 (2) | S16 |
| `desk-workspace.spec.ts` | Administrator: tile "Framework" → `/desk/build`, navigasi sidebar (tanpa workspace ber-chart di oracle hidup) | S5b (2) | S16 |
| `desk-perm-nav.spec.ts` | `user_perm2`: shell ter-block hilang dari sidebar dan dock | S6b (2) | S16 |
| `www-user-limited.spec.ts`, `www-website-user.spec.ts`, `www-session-expired.spec.ts` | Website minimum, Website User, sesi kedaluwarsa | S7 (1) | S16 |
| `desk-realtime.spec.ts` (M1) | Dipertahankan; komentar diperbarui | S12 | — |

### 5.3 Peta acceptance butir 1–2

| Klaim acceptance | E2E | Difftest |
| --- | --- | --- |
| 1a. Hanya DocType yang diizinkan terlihat | `desk-user-limited` a–d (`can_read` = daftar oracle, awesomebar, sidebar, `/desk/error-log` 403, KT Restricted absen; kunjungan workspace System hanya di run berpemulihan), `desk-perm-nav` | `desk/boot_user_limited`, `desk/boot_user_perm`, `desk/limited/not_permitted`, `read/perm/desk_doctypes_*` |
| 1b. Link autocomplete | `desk-user-limited` g, `desk-user-perm` | `desk/limited/link_search`, `read/search/*`, `read/link/*` |
| 1c. Submit dan cancel `KT Submittable` | `desk-user-limited` f, h (`get_submitted_linked_docs`, dialog "Yes", `docstatus`) | `desk/limited/submit_cancel` (`reset`), `write/linked/*` |
| 1d. Upload lampiran | `desk-user-limited` e (pemilik 200, Guest 403), `desk-attach` | `desk/limited/upload_attach`, `write/file/*`, `read/file/*`, `desk/attach_sidebar` |
| 2a. Perubahan list lintas browser dan proses | `desk-realtime-two` a (`list_update`, browser B di proses B port 8023; log B memuat handshake `/socket.io`) | `desk/limited/realtime_list`, `desk/realtime/doc_list_update`, uji cargo `two_process.rs` |
| 2b. Perubahan form lintas browser dan proses | `desk-realtime-two` b (`doc_update` lalu `getdoc` di proses B; log B memuat `getdoc`) | `desk/limited/realtime_doc` |
| 2c. Viewer bersama (satu proses) | `desk-realtime-two` c (`doc_viewers`, `get_user_info_for_viewers` 200) | `desk/realtime/doc_viewers`, `desk/viewers_info` (anotasi penutupan M4, review G4 D-4: `desk/realtime/doc_viewers` tidak pernah dibuat, handoff-wave2 bagian 8 butir 3; cakupan nyata `desk/viewers_info`, langkah `doc_viewers` expect/forbid `desk/limited/realtime_doc`, `crates/karat-realtime/tests/two_process.rs`, dan `desk-realtime-two` c, peta di `report.md` bagian 2) |
| 2d. Lampiran di browser lain | `desk-realtime-two` d (dua `docinfo_update`, timeline `attachment_logs` B) | `desk/realtime/attachment_docinfo` |

Syarat bersama: semua respons < 500, nol error console di luar daftar izin, nol `Karat M1:` di log proses A dan B (H9).

## 6. Alokasi deviasi dan errata

Nomor berikutnya setelah DEV-30. DEV-26 tetap dicadangkan dan tidak dipakai.

| ID | Tahap | Isi | Syarat |
| --- | --- | --- | --- |
| DEV-31 | S7 | Path website di luar lingkup M4-D7 dijawab D-4 permanen (oracle merender halaman). Isinya hanya rujukan ke S-WWW-12 `Permanen (SPEC.md:74)`; daftar path dan guard tinggal di registri | U3 diterima |
| DEV-32 | S7 | HTML halaman website (termasuk 404) tidak di-cache. Oracle meng-cache HTML 404 di Redis lintas user (www Q-W3) | Pasti bila U3 |
| DEV-33 | S12 | `doc_viewers` dihitung per proses `karat serve` (adapter lokal), bukan per server Node tunggal | Pasti |
| DEV-34 | S12 | Event Flow dan `open_in_editor` dijawab ack `{subscribed:false}` atau diabaikan (non-goal `SPEC.md:73`) | Pasti |
| DEV-35 | S10 | Pemrosesan gambar memakai crate `image`: byte, `content_hash`, dan `file_size` berbeda dari PIL | U5 (a) |
| DEV-36 | S10 | Parser PDF minimal (teks pesan error) dan byte keluaran ZIP berbeda | U5 (b, c) |
| DEV-37 | S9 | Error Log dari aksi massal: `error` berisi traceback gaya Karat; `fingerprint`, `metadata`, dan `trace_id` berbeda | K-2 |
| DEV-38 | S12 (cadangan) | Filter `list_update` per penerima dan putus socket saat logout | Hanya bila U6 ditolak |
| DEV-39 | S11 | Aset `/assets/frappe/node_modules/<pkg>/…` di luar daftar izin enam paket dijawab 404; oracle 200 karena `bundler.py:448-461` men-symlink seluruh `node_modules` (±390 paket). Uji drift menjaga daftar izin = paket yang dirujuk `public/**` | Pasti |
| DEV-29 (diperluas) | S9; S5b | `delete_items` > 10 dan `submit_cancel_or_update_docs` 20..500 sinkron sebelum respons; event realtime tiba sebelum respons HTTP. S5b menambah job `update_last_synced_on` dari `dashboard_chart.get` (dedup per `job_id`, sinkron setelah commit) | Pasti |
| DEV-13 (diperluas) | S12 | Detail protokol socket.io baru yang tidak bisa disamakan (misalnya urutan ping sebelum ack CONNECT) | Hanya bila skenario menunjukkannya |

Errata ditulis S18 ke `docs/spec-errata.md`:

- E-16 FR-DESK-5;
- E-17 FR-DESK-6;
- E-18 tafsir syarat (4) E-15;
- E-19 FR-API-8;
- E-21 perluasan jangkar E-15 syarat 2: `Permanen (SPEC.md:73|74|460)` (kelimanya U2; nomor E-21 dipakai karena E-20
  sudah dicadangkan);
- E-20 dicadangkan untuk revisi angka NFR-2 di Gate 2 (U7), ditulis hanya bila T1/T3 < 3×.

Bila U2 belum dijawab saat S18, S18 tetap menulis E-16..E-19 dan E-21 dengan status "usulan, menunggu Gate 2", dan
laporan Gate 2 menyatakan acceptance 3 lulus bersyarat.

## 7. Sisa review L1 (K32)

Aturan pemilahan mengikuti Adendum 6:

- **M4**: butir yang menyentuh jalur M4, butuh fixture v4, atau butuh oracle berpemulihan.
- **M7**: butir dengan masukan eksotis yang sudah fail-closed atau sudah tercatat sebagai deviasi.
- **"Tutup"**: tanpa kerja kode; cukup bukti di laporan Gate 2 dan satu skenario pengunci bila belum ada.

Tidak ada butir yang dibuang.

| Butir | Tujuan | Tahap | Cara verifikasi | Alasan |
| --- | --- | --- | --- | --- |
| L1a-1 urutan `set` vs `_validate_non_negative` | M4 | S15 | `write/validate/review_error_order_nonneg_select` (`expect_same [status, body]`) | Butuh request tulis ke oracle; KT Validate hash |
| L1a-2 SUBMIT/UAS bentuk Attach + `track_changes` | M4 | S10 | `write/lifecycle/review_shadow_attach_submit`, dbdiff `tabFile`/`tabVersion` | Jalur controller File, F2 |
| L1a-3 key `__json__` REST v1 | M4, perbaikan | S1 | `write/api/review_shadow_json_key` (`[status, raw]`, `db_check`) | Divergensi diam terverifikasi (V10) |
| L1a-4 `frappe.client.insert` child dengan key yang menutupi method | M7 | (S15: uji DB bukti) | Uji DB: `shadow::reach`, 501, tanpa tulisan | Sudah D-4 (S-HTTP-21 b) |
| L1a-5 `frappe.client.bulk_update` | M7 | — | Uji `bulk_update_tidak_menelan_d4` | D-4 fail-closed |
| L1b-1 ambang RecursionError per jalur (948) | M4 | S15 | `write/validate/review_email_recursion_paths` (ambang ±1 untuk `run_doc_method`, desk cancel, UAS REST); konstanta dipetakan atau dihapus | Desk cancel adalah jalur M4 |
| L1b-2 offset `+05:30:xx` | M4, tutup | S15 | Dua langkah di `scenarios/write/lifecycle/review_iso_basic_time.yaml` (file M3 yang sudah ada) | Sama di kedua sisi (500 1292) |
| L1b-3 `naming/rule.rs` `get_datetime` | M7 | — | Korpus `format::tests::datetime_fromisoformat_seperti_cpython` (L1b-32/41/42, `crates/karat-doc/src/format.rs`) ditambah `naming::rule::tests`; S15 hanya memeriksa korpus itu masih ada, tanpa skenario DNR Datetime | Lewat port `fromisoformat`; sisanya D-4 |
| L1b-4 diff Version `'10:30.5'` | M7 (ikut S-DOC-15) | — | Probe dicatat sebagai bukti pengecualian S-DOC-15 di Gate 2 | Fail-closed |
| L1c-1 nama int pada DocType UUID (jalur baca) | M4, tutup | S15 | `read/naming/uuid_int_name_read` | Sama di kedua sisi |
| L1c-2 Link ke DocType UUID (kolom `uuid`) | M4 | S15 | `SHOW COLUMNS` kedua sisi + `write/naming/review_link_uuid` | F9 |
| L1c-3 protokol biner sqlx | M4, tutup | S18 | Lulus di gerbang M4 (`review_uuid_int_name`) | Sudah dicakup |
| L1c-4 `format:{field}` dengan JSON list/dict | M4 | S15 | `write/naming/review_autoname_json` | F10 |
| L1c-5 `sqlparse.strip_comments` | M7 | — | Uji unit `sanitize_column` + `--` dan `/* */` | D-4 S-META-09 |
| L1d-1 `delete_items` `json_loads_arg` | M7 | — | Uji L1d-43 | D-4 S-DOC-20 |
| L1d-2 `copy_with_fieldlevel_read_permissions_masked` | M4 | S15 | `write/perm/review_mask_all_fieldtypes` (`reset`) | Klien biasa; butuh oracle berpemulihan |
| L1d-3 field Babel selain y/M/d/H/m/s | M7 | — | Korpus `format_oracle.rs` diperluas | Locale lain S-MISC-05 M7 |
| L1d-4 gema `__run_link_triggers` | M4, tutup | S15 | `write/api/review_orjson_fallback` dibandingkan lewat `body` sesudah H6 | Sudah dicakup |
| L1e-1 paket 16–25 MiB | M7 | — | Perluasan DEV-30 + uji unit `from_db_error` 1153 | Batas MariaDB |
| L1e-2 Version > 16 MiB | M7 | — | Catatan DEV-30 | Bagian L1e-42 |
| L1e-3 lebar format ratusan MB–GB | M7 | — | Tidak diuji di host bersama | Membebani host |
| L1e-4 sisi Karat L1e-41/42 | M4, tutup | S18 | Lulus di gerbang (`list_dict` 15–20, `review_text_packet`) | Sudah dicakup |

Jumlah: M4 12 (5 tutup), M7 10.

Skenario end-to-end untuk temuan yang baru punya uji unit atau DB (semua milik S15, butuh fixture v4):

| Temuan | Fixture | Skenario | Milestone | Alasan |
| --- | --- | --- | --- | --- |
| L1c-31 | F5 | `write/naming/review_dnr_table_condition` | M4 | K32: masuk M4 |
| L1c-41 | F7 | `write/naming/review_dnr_sanitize_column` (langkah DataError) dan `…_upper` (langkah huruf besar) | M4 / M5 (S-META-09) | `_upper` berlabel M5 karena Karat menjawab D-4 S-META-09 sedangkan oracle 200; bukti M4 = uji DB fail-closed + log `Karat M1:`. Simpangan dari K32 dicatat di Gate 2 |
| L1c-43 | F6 | `write/naming/review_dnr_docstatus_typeerror` | M4 | K32: masuk M4 |
| L1c-44 | F5 | `write/naming/review_dnr_json_repr` | M4 | K32: masuk M4 |
| L1d-42 | F8 | `write/child/review_default_ref_timedelta` | M4 | K32: masuk M4 |
| L1a-21 | F11 | `write/guard/review_global_search_child`, ditambah uji DB fail-closed | M5 (S-DOC-08) | Berlabel M5 karena Karat menjawab D-4 S-DOC-08 sedangkan oracle 200; bukti M4 = uji DB fail-closed + log `Karat M1:`. Simpangan dari K32 dicatat di Gate 2 |
| L1b-03 | F9 | `write/validate/review_label_null` | M4 | K32: masuk M4 |
| L1b-04 | F9 | `write/validate/review_fetch_from_single` | M4 | K32: masuk M4 |
| L1d-21 | F9 | `write/child/review_default_ref_single` | M4 | K32: masuk M4 |
| L1e-02 | F12 | `write/lifecycle/review_single_without_name` (`reset`) | M4 | K32: masuk M4 |

## 8. Perkiraan ukuran

| Tahap | Produksi (baris) | Uji (baris) | Skenario/spec baru |
| --- | --- | --- | --- |
| Bootstrap ORCH, B0 | 0 (dokumen, kolom "Kelas", data mentah bench) | — | 0 |
| S1 | 350–550 (termasuk titik flush, lengan `AfterCommit::Fs`, aturan 5) | 300–350 | 1 |
| S2 | 400–600 Rust/shell + ±2.200–3.000 JSON + ±450 Python + ±200 SQL | 100–150 | 0 (regenerasi `read/meta`) |
| S3 | 1.250–1.600 (termasuk penjaga counter dan kunci) | 600–800 | 2 |
| S4 | 750–950 (+1.000–1.200 TS, termasuk generator data dan global-setup) | 300 | 1 + 2 spec |
| S5a | 1.950–2.300 | 900 | ±9 |
| S5b | 1.000–1.200 (K-a) | 400 | ±5 + 1 spec |
| S6a | 1.300–1.500 | 700 | ±3 |
| S6b | 1.600–1.800 | 800 | ±7 + 1 spec |
| S7 | 1.700–2.000 | 1.000 | ±14 + 3 spec |
| S8 | 1.700–2.000 | 1.000 | ±12 |
| S9 | 2.100–2.500 (termasuk flush per item `delete_bulk`) | 1.200 | ±15 |
| S10 | 2.800–3.300 (termasuk `FsUndo` tiga cabang) | 1.700 | ±18 + 1 spec |
| S11 | 1.100–1.400 | 700 | ±5 |
| S12 | 1.600–1.950 (termasuk badan flush) | 1.000 | ±16 + 1 spec |
| S13 | 600–900 | 400 | ±5 |
| S14 | 1.200–1.600 (aturan 7–9 ±300–600, port web block dan top bar U4a ±900, D-4 `monitor`/logger/replica) | 800–1.000 | 1–3 |
| S15 | 150–500 | 200–300 | ±17 |
| S16 | 300–800 (perbaikan, uji `oracle_methods`) | 100–200 | 2 |
| S17 | 450–800 skrip + 0–600 Rust (B5–B10) | 200–500 | 2 |
| S18 | ±100 (ganti bawaan, `check-m4-docs.sh`) dan dokumen | — | 0 |
| **Total** | **±22,4–29 ribu**, dikurangi tumpang tindih ±1,5–2 ribu: **±21–27 ribu** | **±11–13 ribu** | **±135–155 skenario + 9 spec** |

Konversi ke waktu (data `docs/m4/bench.md` 3.2):

- **Laju M3**: produksi dari 54.498 ke 77.606 baris (+23,1 ribu) dalam 24,2 jam aktif, yaitu 4,2 H (H = 5,7 jam, jam
  dinding M1). Laju itu ±5,5 ribu baris per H, sudah termasuk gelombang review dan perbaikan (M3 gelombang 4–6). Laju M2
  lebih cepat (1,4 H untuk ±24 ribu baris), tetapi M2 tidak punya review berlapis. Karena itu laju M3 yang dipakai.
- **Galat perkiraan baris M3**: realisasi 1,22–1,44× rencana M3. Angka di tabel adalah perkiraan mentah, dan
  perkiraan terkoreksi dikalikan faktor itu: ±26–39 ribu baris produksi.
- **Kode dan review M4**: mentah 21–27 ribu dibagi 5,5 = ±3,8–4,9 H; terkoreksi 26–39 ribu dibagi 5,5 = ±4,7–7,1 H.
- **Tambahan ±0,3–0,5 H**:
  - uji kering fixture v4 (S2) dan jendela G1 (45–60 menit; agen lain berhenti memakai oracle);
  - B0 (≤ 75 menit) dan build release serta pengukuran S17 (2–4 jam aktif, paralel);
  - CI M4 ≤ 35 menit per run (M3 median 18 menit, G9), termasuk gerbang flake sejak G2;
  - tiga run penutupan.
- **Waktu serial gerbang** ±2–3 jam per gerbang (jendela, gerbang flake, review satu putaran per lensa, M4-D20) sudah
  di dalam angka laju M3, yang juga memuat gerbang dan review.
- **Total mentah ±4,1–5,4 H; terkoreksi ±5,0–7,6 H** (±28–43 jam aktif). Dengan pola M3 (24,2 jam aktif dalam 2,9 hari
  kalender), itu ±4–6 hari kalender.
- **Biaya**: M3 ±$52 per jam aktif ($1.265 / 24,2), jadi M4 ±$1.500–2.250 setara API (terkoreksi). Riset M4 ±$60 sudah
  terpakai; revisi rencana ini tidak menambah sumber daya oracle.
- **Pembanding**: revisi Gate 1 M4 2,5–3 H (`docs/gate1.md` bagian 9). Rasio mentah 1,4–2,2×, terkoreksi 1,7–3,0×.
  Ujung atas menyentuh ambang 3× CLAUDE.md. Ambang itu berlaku per FR; di tingkat milestone angka ini dilaporkan di
  Gate 2 bersama realisasi (bagian 11).

Satu FR yang ternyata lebih dari 3× perkiraan: berhenti dan tulis draft ADR (CLAUDE.md). Orchestrator membandingkan
ukuran diff per tahap dengan tabel ini di setiap gerbang. Kandidat terbesar:

- S6a/S6b (lapisan sidebar dan urutan tie);
- S10 (controller File, `FsUndo`, dan determinisme berkas);
- S12 (socketioxide; hasil spike S4 di gelombang 1 menentukan);
- S14 bagian web block bila template Jinja footer dan navbar ternyata butuh lebih dari subset yang sudah ada;
- S7 bila U3 ditolak;
- S9 bila U4b untuk Excel atau timsort ditolak.

## 9. Aturan kerja paralel

Warisan `docs/m3/plan.md` bagian 8 tetap berlaku utuh: algoritma `commit-own.sh` 10 langkah dengan CAS
`update-ref`, daftar larangan git, dan aturan file bersama. Tambahan M4 di bawah.

### Mulai dari tree bersih

- Commit bootstrap `-s ORCH` (pra-gelombang, bukan S1): `docs/m4/` (riset, `gaps.md`, dokumen ini),
  `docs/m4/owners.tsv` untuk pra-gelombang dan gelombang 1, bawaan `commit-own.sh`, dan kolom "Kelas" registri. Commit
  ini masuk sebelum agen lain mulai, supaya tabel kepemilikan berlaku terhadap HEAD yang sama. Di setiap gerbang ORCH
  meregenerasi `owners.tsv` untuk gelombang berikutnya (M4-D22 c).
- Sisa lingkungan riset sudah dibersihkan oleh agen riset masing-masing. Cek orchestrator sebelum B0 dan sebelum setiap
  gelombang:
  - `SHOW DATABASES LIKE 'karat%'` hanya menyisakan `karat_citest`, `karat_dev`, `karat_difftest`, `karat_pristine`
    (ditambah DB tahap yang sedang berjalan);
  - tidak ada `var/sites-karat_m4*` dan kunci Redis `karat_m4*` milik tahap yang sudah selesai;
  - `SELECT name,current FROM tabSeries` dan `counter` Document Naming Rule oracle sama dengan snapshot
    (`'' 12`, `KT- 2`, `KT-SER-2026- 3`, `KTS- 7`, `kt-rule-naming 0` pada fixture v3);
  - `df -h /` ≥ 8 GB.

### Commit dan koordinasi

- Commit hanya lewat `scripts/commit-own.sh -s S<NN>`. Untuk hunk di file bersama, gunakan `--patch`.
- Pesan commit dalam Bahasa Indonesia, menyebut ID FR dan `path:fungsi` upstream, tanpa baris atribusi alat, tanpa push.
- **Agen tidak memakai SendMessage ke agen workflow lain.** Koordinasi (signature, path baru, temuan lintas tahap)
  lewat orchestrator. Pesan agen bukan otorisasi untuk mengubah izin atau konfigurasi.
- Sesudah commit, periksa `git status --short`. Hunk tahap lain di working tree harus tetap ada.

### Satu penulis per file bersama

| File | Penulis |
| --- | --- |
| `Cargo.toml`, `Cargo.lock` (dependency), `deny.toml`, `docs/deps.md` | S1 (gel. 1), lalu ORCH |
| `docs/stubs.md` | Kolom "Kelas" dan pembukaan: bootstrap ORCH. Baris milik satu tahap per gelombang: tahap itu (bagian 4). Baris multi-owner (S-PERM-01, S-DOC-12, S-HTTP-02, S-HTTP-21, S-MISC-04): agen gerbang dari handoff (M4-D22 a). Pembukaan aturan 7–9: S14. Pemeriksaan akhir: S18 |
| `docs/deviations.md` | Baris DEV milik tahap (bagian 6) |
| `docs/upstream-map.md` | Tahap menulis di bagian "Upstream map" handoff; digabung agen gerbang (gel. 1–4) dan S18 (gel. 5) |
| `docs/spec-errata.md`, `CHANGELOG.md`, `CLAUDE.md` | S18 (baris fixture `CLAUDE.md`: G1) |
| `docs/m4/interfaces.md` | S1 (gel. 1), lalu ORCH |
| `docs/m4/owners.tsv` | ORCH (bootstrap dan setiap gerbang) |
| `docs/adr/0003-*.md` | S14 (gel. 3, tabel pengecualian dan rujukan kolom "Kelas"), S18 (gel. 5) |
| `docs/difftest.md` | Per bagian: S2 (fixture), S3 (format), S4 (socket) |
| `crates/*/src/lib.rs`, `crates/karat-desk/src/lib.rs` (`register`), `crates/karat-desk/src/form/mod.rs` (S8, S13), `crates/karat-desk/src/nav/mod.rs` (S5a gel. 1; S6a hanya baris `mod`; S5b/S6b gel. 2) | Baris `mod`/`register` milik tahap |
| `crates/karat-cli/src/main.rs` | Baris registrasi (S12 bridge, S17 flag) |
| `crates/karat-perm/src/hooks/{mod.rs,core.rs}` | S1 (gel. 1, pemecahan); tahap lain hanya baris registrasi submodulnya; hunk B9 S17 (gel. 3) lewat `--patch` |
| `crates/karat-core/src/after_commit.rs`, `crates/karat-http/src/after_commit.rs` | S1 (gel. 1: `AfterCommit::Fs`, titik `flush_after_commit`), S12 (gel. 2: badan flush) |
| Registri controller `karat-doc` dan manifest | Baris registrasi promosi (S5a/S5b, S6b, S9, S10) |
| `crates/karat-http/src/pipeline.rs` | S7 (gel. 1), S10 (gel. 2), S11 dan S14 (gel. 3, per hunk lewat `--patch`: S11 rute berkas, S14 CORS/`monitor`) |
| `crates/karat-http/src/response.rs` | S7 (gel. 1); sesudahnya lewat orchestrator |
| `crates/karat-desk/src/www/env.rs`, `crates/karat-desk/templates/**` | S7 (gel. 1), S14 (gel. 3, web block U4a) |
| `scripts/karat-env.sh` | S2 (gel. 1), S12 (gel. 2), S11 (gel. 3) |
| `scripts/ci.sh` | S3 (gel. 1), S18 (gel. 5) |
| `scripts/e2e-karat.sh`, `e2e/playwright.config.ts`, baris `e2e` di `Makefile` | S4 (gel. 1) |
| `scripts/harness.sh` | S2 (gel. 1, kunci oracle dan pemulihan berkas). Penjaga counter S3 tinggal di `scripts/difftest.sh` |
| `crates/karat-desk/src/reportview.rs` | S8 (gel. 2, W4), S9 (gel. 3) |
| `crates/karat-doc/src/{lifecycle.rs,validate.rs,doc_events.rs}` | S10 (gel. 2; hunk `notify_update` di `lifecycle.rs` milik S12 lewat `--patch`), S15 (gel. 3, `validate.rs`) |
| `crates/karat-doc/src/delete.rs` | S10 (gel. 2, `on_trash` File), S9 (gel. 3, `delete_bulk`) |
| `crates/karat-doc/src/{child.rs,serialize.rs}` | Hunk S13 (gel. 2, S-DOC-16) lewat `--patch` |
| `crates/karat-cli/tests/stub_registry.rs` | S1 (gel. 1, aturan 5), S14 (gel. 3, aturan 7–9) |
| `e2e/tests/data/**` | S4 (gel. 1), G1 (regenerasi v4), S16 (gel. 4) |
| `e2e/tests/desk-user-limited.spec.ts` | S4 (gel. 1), S16 (gel. 4) |
| `e2e/tests/desk-user-perm.spec.ts` | S4 (gel. 1), S8 (gel. 2) |
| `Makefile` | Satu baris target per tahap (S4 `e2e`, S17 `bench`) |

### Oracle, Redis, port, DB, disk, docker

- **Oracle**: mengikuti M4-D4 dan M4-D21.
  - Uji yang memulihkan oracle (`ci.sh full`, `make difftest` berpemulihan, `e2e-karat.sh`, skenario `reset`, spec
    ber-seri ke oracle) hanya dijalankan S16, S18, dan agen gerbang, di jendela yang memegang kunci eksklusif
    `/tmp/karat-oracle.lock` (`oracle_window_begin`). S2 hanya menjalankan uji kering di image dan DB terpisah
    (`karat-oracle:v16.63.1-fx4rc`, `karat_m4s02_fx`), tidak di oracle hidup.
  - Pemakaian oracle hidup mengambil kunci bersama; Playwright `TARGET=oracle` di luar CI juga
    `flock /tmp/karat-e2e-oracle.lock`. Sebelum kunci tersedia (S2 belum commit), agen gelombang 1 hanya membaca
    oracle dan mencoba spec draf tanpa DocType ber-seri.
  - Langkah terakhir setiap jendela: `restore_oracle`, pemulihan berkas H3, `verify-v4.sql` = 0, counter sama dengan
    snapshot, `files-v4.sha256` cocok, baru kunci dilepas (M4-D4 a).
- **Redis**: hanya Redis Karat 6320 dan hanya prefix DB sendiri (`flush_karat_redis <db>`). Jangan pernah `FLUSHALL`.
  Redis oracle tidak disentuh.
- **Port dan DB**: port 8020–8023 dan DB `karat_dev`, `karat_difftest`, `karat_citest`, `karat_pristine` hanya untuk
  harness CI. Tahap: `183NN`/`184NN`, `karat_m4sNN`; gerbang: `185N0`, `karat_m4gN`; reviewer: `186NN`,
  `karat_m4rNN`; B0 dan S17: `karat_m4s17`; uji kering S2: `karat_m4s02_fx` (M4-D5). Instans pribadi memakai
  `KARAT_DB_MAX_CONNECTIONS=4`; gerbang memeriksa `Max_used_connections` < 120.
- **Pembersihan per tahap, wajib sebelum tahap selesai**:
  - proses yang dinyalakan dimatikan (termasuk proses kedua `184NN`);
  - `DROP DATABASE karat_m4sNN` dan `karat_m4sNN_pristine` (S2 juga `karat_m4s02_fx`), lalu `DROP USER`;
  - `rm -rf var/sites-karat_m4sNN`;
  - `flush_karat_redis karat_m4sNN`;
  - dokumen dan berkas `e2e-*`/`research-m4-*` buatan sendiri di oracle dihapus;
  - container dan image sementara (S2: image kandidat `karat-oracle:v16.63.1-fx4rc` dihapus di akhir S2; G1
    membangun ulang dari commit fixture);
  - artefak Playwright di scratch dihapus.
- **Disk**: root tinggal ±12 GB dan dipakai bersama produksi (Postiz, n8n, dtamu). Aturan M4-D24 menggantikan aturan
  prune lama:
  - agen tahap **tidak** menjalankan `scripts/prune-target.sh`; cek `df -h /` sebelum build;
  - bila sisa < 8 GB, laporkan ke orchestrator; bila < 6 GB, berhenti membangun;
  - ORCH memangkas hanya di gerbang tanpa build berjalan: `FORCE=1 PRUNE_HARD_GB=0 scripts/prune-target.sh`;
  - tidak ada target dir tambahan, `target/release`, atau salinan repo di root. Build release hanya di `/mnt` (B0, S17,
    S18);
  - `cargo clean` dilarang.
- **Docker**:
  - rebuild oracle hidup hanya di jendela G1; uji kering S2 membangun image bertag lain dan container `--rm` sendiri,
    tanpa menyentuh container, volume, atau Redis oracle;
  - `docker compose exec` ke oracle untuk tulis hanya di jendela pemulihan;
  - baca (`sha256sum`, `mimetypes`) boleh;
  - container sementara berprefiks `karat-m4-<tahap>-<pid>`, selalu `--rm` dengan `trap`.

## 10. Risiko rencana

| Risiko | Tanda | Respons |
| --- | --- | --- |
| Boot (S5a/S5b, S6a/S6b) terlambat; jalur kritis semua E2E | N1 belum masuk dua jam setelah S5a mulai, atau N5 belum masuk di G2 | `NavCtx` dan hook N1 adalah commit pertama S5a. S6a mengerjakan fungsi murni lebih dulu di gelombang 1. Boot Administrator tetap rekaman sampai N5 (S6b). G3 boleh mulai untuk tahap yang tidak bergantung pada boot |
| Jendela fixture v4 gagal atau berlarut | Uji kering S2 gagal, `verify-v4` ≠ 0, atau suite M2/M3 merah di v4 | Uji kering wajib lulus sebelum G1 (image dan DB terpisah). DocType v1–v3 dan seed lama tidak disentuh. Variasi izin lewat user baru. Batas 2 jam, kembali ke tag image v3 |
| socketioxide tidak mendukung dekoder variadik atau pembersihan namespace | Spike S4 (gelombang 1) gagal | Keputusan diambil sebelum S12 mulai: lapisan handler sendiri di atas engine. Fork hanya lewat ADR dan orchestrator |
| NFR-2 3× tidak tercapai di release | T1/T3 < 3× pada pengukuran awal | B7–B10, B5. Laporkan jujur dengan usulan E-20 (U7). Tidak menunda Gate 2 |
| Memori idle > 150 MB | M3/M4 > 150 MB | B5 (batas L1 meta 1.024 kunci, TTL 600 detik) |
| E2E flaky (`ECONNRESET`, event agen lain, counter `KTS-`) | Lulus atau gagal berganti tanpa perubahan kode; gerbang flake G2+ | Jeda subscribe terpusat (H4), filter event per nama tangkapan, bawaan `E2E_SUBMITTABLE` DocType hash, spec ber-seri hanya di CI/jendela, `--repeat-each=3` di gerbang (M4-D3). Tanpa retry otomatis di spec bergerbang |
| Agen menggeser counter oracle atau menulis saat jendela aktif (pola S22 M3) | Penjaga counter (M4-D21 c) gagal, atau cek pra-gelombang menemukan `tabSeries` berbeda dari snapshot | Kunci oracle `flock`, daftar tolak `--check`, penjaga di `difftest.sh` dan `globalSetup`. Pergeseran dipulihkan hanya di jendela berikutnya; agen pelaku berhenti dan melapor |
| Desk ber-chart menulis oracle (`Dashboard Settings`, `last_synced_on`) di luar jendela | `tabDashboard Settings` > 0 atau `last_synced_on` bergeser di cek pra-gelombang | Spec dan skenario yang membuka workspace ber-chart hanya di CI/jendela (M4-D4 b); `last_synced_on` volatile di dbdiff; `restore_oracle` gerbang memulihkannya |
| Lingkup melebar (Comment, Report, K-a, website, PIL/Excel) | Tahap melewati 2× baris bagian 8 | Berhenti dan tulis draft ADR (aturan 3×). Promosi controller dibuat sempit lewat ADR 0004 D+ |
| Total M4 mendekati 3× revisi Gate 1 (terkoreksi 1,7–3,0×) | Realisasi baris atau jam aktif per gerbang melampaui jalur terkoreksi bagian 8 | Orchestrator membandingkan di setiap gerbang dan melapor ke user sebelum gelombang berikutnya bila proyeksi > 3×; opsi: tunda U4a (web block) atau K-a ke M5 lewat ADR |
| CI M4 > 35 menit | Stempel `history.tsv` di G1–G2 | Self-check tanpa `--repeat` di CI (ulangan hanya di gerbang flake), jeda socket minimal yang stabil, spec E2E per project, ukur per direktori (S3). Bila proyeksi G2 > 35 menit: `e2e-karat` paralel dengan `difftest` (M4-D3) |
| Keputusan user tertunda (U2 E-21, U4a, U4b) membuat gerbang stub M4 tidak bisa hijau | Laporan aturan 7 di G3 | Default "Usulan" (pola M2/M3); tabel ADR 0003 diberi label "usulan, menunggu Gate 2"; laporan menyatakan acceptance 3 lulus bersyarat. Bila U4a ditolak, S-WWW-02/04 kembali ke U4b |
| Determinisme berkas (sufiks hash, `.temp-*`, mtime) | `fs_check` atau `ETag` berbeda antar-run | Isi `${uniq}`, nama ditangkap, token `<HTTPDATE>`, tar deterministik, pemulihan H3 |
| Konflik file bersama | Hunk tahap lain hilang setelah commit | Tabel bagian 9, `--patch`, CAS |
| Disk root penuh | `df -h /` < 8 GB | Prune, build release hanya di `/mnt`, hentikan build < 6 GB |
| Paritas byte Jinja `desktop` di luar konteks rekaman | Uji render berbeda untuk user lain | Uji unit terhadap rekaman tiga user. Bila berbeda, guard sempit hanya dengan baris registri berjangkar atau usulan U4b yang tercatat sebelum G3 (S-MISC-02/03); guard tanpa baris dilarang |
| Tabel `mimetypes` terikat image oracle | Uji drift gagal setelah naik image | Generator dan uji drift. Naik tag adalah tugas tersendiri |
| Review berlapis tanpa ujung (pola K32) | Temuan per putaran tidak turun | Aturan berhenti berbasis cakupan (M4-D20); ekor masukan eksotis yang fail-closed masuk M7 |
| Kebocoran nama lewat `list_update` ikut ditiru | — | U6. Dicatat di Gate 2 bersama DEV-25 |

## 11. Data dan prosedur laporan Gate 2

Penulis: S18, dengan data dari orchestrator. Kerangka `docs/m4/bench.md` 7.6. Metode biaya 7.7 dijalankan dengan
skrip di luar repo; transkrip tidak disalin ke repo.

Data yang dikumpulkan:

1. **Waktu per gelombang dan per tahap.**
   - Orchestrator mencatat workflow ID, mulai, dan selesai setiap gelombang dan gerbang di
     `docs/m4/handoff-keputusan.md`.
   - Jam aktif = gabungan interval [timestamp pertama, terakhir] per agen. Rentang workflow tidak dipakai sebagai
     kecepatan.
   - Juga dihitung agen-jam, jumlah agen (pelaksana dan reviewer), dan hari kalender.
2. **Biaya per gelombang.**
   - Token per kategori: input, cache write 5 menit dan 1 jam, cache read, output. `usage` dibaca sekali per
     `message.id` (dedupe).
   - Biaya setara API memakai harga resmi saat laporan ditulis (skill `claude-api`), bukan ingatan.
   - Sesi orchestrator dan subagen lepas ikut dihitung.
   - Angka "token subagen" orchestrator dilaporkan terpisah dengan label "konteks panggilan terakhir, bukan konsumsi".
3. **Keluaran.**
   - Commit dan baris produksi/uji: produksi = baris sebelum `#[cfg(test)]` pertama di `src/`.
   - Jumlah skenario per direktori, jumlah uji Rust, dan spec E2E.
4. **CI**: run M4 dari `target/ci/history.tsv` (jumlah, lulus/gagal per penyebab, durasi median/maks per tahap) dan
   stempel tiga run penutupan.
5. **Mutu.**
   - Temuan review per gerbang (CONFIRMED/PLAUSIBLE, keparahan, status).
   - Data konvergensi L1 M3 (13/11/11/13), pemilahan K32 bagian 7.
   - Nondeterminisme yang ditemukan.
6. **Performa**: ringkasan `docs/bench.md` (T1–T10, M1–M4, versi `oha`, putusan NFR-2 per butir) dan usulan revisi
   angka (E-20). Setiap angka merujuk stempel, git rev, dan sha256 binary release, dengan data mentah di
   `target/bench/<stamp>/` dan ringkasan di `docs/bench/<stamp>.tsv` (B0, G3, S18).
7. **Deviasi dan stub.**
   - DEV-1..25, DEV-27..30, dan DEV-31..39 per kelompok.
   - Errata E-1..E-21 (E-20 hanya bila ditulis).
   - Tabel E-15 akhir (bagian 4.3) dan daftar pengecualian bernama (lama, U4a, U4b), ditambah baris
     `Permanen (SPEC.md:<n>)` E-21.
   - Pernyataan status acceptance 3 yang wajib dan dicek `check-m4-docs.sh`: "lulus" bila E-15, E-21, U4a, dan U4b
     sudah diputuskan user; bila belum, "lulus bersyarat E-15, E-21, dan U4a/U4b" beserta daftar baris yang
     bergantung pada setiap keputusan.
   - "Beda dari SPEC" (promosi M4-D18).
   - Daftar 5xx tiruan oracle (E-18).
   - Batas yang diketahui: My Settings bila tidak di-port, K-b, risiko yang diterima di U6.
8. **Perbandingan perkiraan**: perkiraan Gate 1, revisi laporan M3, dan rencana ini (bagian 8, mentah dan
   terkoreksi) terhadap realisasi, per tahap dan per milestone. Revisi perkiraan M5–M7 memakai rasio realisasi M4.
   **Titik potong biaya**: stempel UTC commit stempel S18; biaya sesudahnya (ekor S18: tiga run CI, commit stempel,
   laporan) diperkirakan dan diberi label "perkiraan ekor".
9. **Rekomendasi** lanjut atau berhenti beserta syaratnya. Kriteria yang ditulis eksplisit:
   - acceptance 1–3 lulus di CI (tiga run `ci.sh full` gerbang M4 berturut-turut untuk HEAD akhir), atau daftar yang
     gagal;
   - rasio realisasi terhadap perkiraan terkoreksi bagian 8, dan apakah ambang 3× terlampaui di tingkat FR atau
     milestone;
   - putusan NFR-2 (lulus, meleset dengan usulan E-20, atau belum terukur);
   - proyeksi waktu dan biaya M5–M7 dari rasio M4.

   Ditambah daftar keputusan user yang menunggu:
   - U1–U7 (termasuk U4a dan U4b) bila masih default;
   - E-14, E-15, E-21;
   - pengecualian S-DOC-13/15/20, U4a, dan U4b;
   - GHSA DEV-25;
   - push.

Prosedur:

- **G1–G4**: orchestrator mencatat ID workflow dan stempel CI gerbang.
- **S18**:
  - mengganti bawaan `KARAT_MILESTONE` ke M4 dan menambah `scripts/check-m4-docs.sh` (M4-D23 b);
  - menjalankan skrip biaya (algoritma 7.7, ±150 baris Python di scratch) atas semua workflow M4 sampai titik potong;
  - mengisi tabel per milestone (M0–M4) dan per gelombang M4;
  - menulis laporan (termasuk pernyataan status acceptance 3);
  - menjalankan tiga run `ci.sh full` terakhir untuk HEAD kode akhir;
  - commit stempel yang hanya menyentuh `docs/`, `CHANGELOG.md`, dan `CLAUDE.md`, mencatat
    `git diff --name-only <rev_ci>..HEAD` di laporan, lalu `scripts/ci.sh rust` untuk HEAD akhir (M4-D23 c);
  - menyerahkan ke orchestrator untuk keputusan Gate 2 user.
