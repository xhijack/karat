# ADR 0003: Stub M1 yang dijadwalkan melewati M4

Status: diterima sementara, opsi B (8 Desember 2026, orchestrator sebagai default atas arahan "lanjutkan
development"; user dapat mengubah; `docs/m3/plan.md` U6). Draft 8 Desember 2026. Asal: temuan review M1 RULE-DOC-6.

## Konteks

SPEC mengikat dua kalimat untuk M4 (Gate 2):

- SPEC.md "M4: Desk untuk user biasa": "Dikerjakan: FR-DESK-1 sampai 6 dengan permission penuh, FR-API-6 sampai 8,
  FR-RT, controller File, dan **penghapusan semua stub M1**."
- Acceptance M4: "`docs/stubs.md` tidak lagi memuat stub dari M1."

Registri `docs/stubs.md` per 8 Desember 2026 (dihitung dari kolom "Dihapus di", milestone paling awal): 90 baris,
yaitu M2 31, M3 10, M4 22, M5 18, M6 3, M7 4, "saat app baru di-port" 2. Dua baris lahir di M2 (S-META-09 dari tahap
S1, S-MISC-05 dari perbaikan review DOC-5 yang mendaftarkan perilaku M1). Jadi **26 stub M1 dijadwalkan bertahan
melewati Gate 2**, dan acceptance M4 di atas pasti gagal bila jadwal registri diikuti. docs/gate1.md bagian 3.4 dan 9
memakai distribusi ini tanpa menyebutnya bertentangan dengan acceptance M4, dan Gate 1 diputuskan tanpa risiko ini
terlihat (temuan review RULE-DOC-6).

Konflik ini sebagian berasal dari SPEC sendiri: FR yang dibutuhkan untuk menghapus stub itu ditempatkan SPEC di
milestone setelah M4.

| Stub | Dihapus di | FR/keputusan SPEC yang menahannya |
| --- | --- | --- |
| S-WWW-03, S-BOOT-14, S-MISC-05 | M7 | Terjemahan ditunda ke M7 ("sampai M7 Desk jalan dalam bahasa Inggris") |
| S-WWW-11 | M7 | Social login, LDAP (fitur auth lanjut, M7) |
| S-HTTP-05, S-BOOT-26, S-META-08 | M5 | FR-CLI-10/12 (maintenance mode, migrate, install) |
| S-BOOT-18, S-META-02 | M5 | FR-JOB (job update-check, `sync_user_settings`) |
| S-AUTH-03, S-AUTH-06 | M5 | FR-AUTH-7 (LoginAttemptTracker), alur OAuth |
| S-HTTP-08, S-HTTP-12 | M5 | API Request Log, Error Log snapshot (otomasi/kolaborasi M5) |
| S-WWW-02, S-WWW-04, S-WWW-05, S-WWW-09, S-WWW-10 | M5 | Render website (footer, navbar, hook website_context, redirect, Route Meta) |
| S-BOOT-19 | M5 | `change_log` app (FR-CLI migrate) |
| S-DOC-08, S-DOC-10 | M5/M6 | FR-DOC-5 otomasi, FR-DESK-7 (Comment, Communication) |
| S-BOOT-16, S-META-05 | M6 | FR-DESK-13 (print), FR-DESK-11 (Workflow) |
| S-HTTP-02 | Bertahap sampai M6 | Setiap method Python yang di-port keluar dari jalur heuristik |
| S-META-06, S-META-07 | Saat app baru di-port | D-12 (hook app sebagai manifest statis) |

Semua stub di atas fail-closed (D-4) atau berperilaku sama dengan oracle selama guard-nya terpenuhi; tidak ada yang
mengubah data diam-diam. Dampaknya terhadap Desk user biasa di M4 kecil: guard-nya adalah keadaan default site
(Translation kosong, tanpa Workflow, tanpa Social Login, scheduler tidak relevan untuk respons).

## Opsi

### A. Majukan semua 26 stub ke M4 atau lebih awal

Port terjemahan (katalog `.mo`, `tabTranslation`, `_()` di template dan pesan), LoginAttemptTracker, Error Log/API
Request Log, render website lengkap (footer, navbar, BeautifulSoup), Workflow di form meta, print style, migrate,
job scheduler minimal, dan mesin `change_log` ke M2-M4.

- Plus: acceptance M4 SPEC terpenuhi apa adanya.
- Minus: menarik FR yang SPEC tempatkan di M5-M7 (FR-JOB, FR-AUTH-7, FR-DESK-7/11/13, FR-CLI, terjemahan) ke depan
  Gate 2, sehingga SPEC bertentangan dengan dirinya sendiri dengan cara lain. Perkiraan tambahan kasar 1,5-2,5 H
  (gate1.md bagian 9: M5 sendiri diperkirakan 2-3 H) sebelum Gate 2, padahal Gate 2 dimaksudkan menilai Desk user
  biasa. Melanggar "Mengerjakan milestone berikutnya sebelum acceptance milestone berjalan terpenuhi" secara semangat.

### B. Ubah bunyi acceptance M4 (keputusan user, SPEC diubah user)

Contoh bunyi: "`docs/stubs.md` tidak lagi memuat stub M1 yang kolom 'Dihapus di'-nya ≤ M4; stub M1 yang ditahan FR
milestone berikutnya tercatat dengan FR penahannya dan guard yang tetap fail-closed." Atau: "... tidak lagi memuat stub
M1 yang terlihat oleh Desk user biasa pada site default."

- Plus: sesuai alokasi FR SPEC; Gate 2 menilai hal yang dimaksud (Desk user biasa); tidak ada kerja yang dimajukan.
- Minus: butuh perubahan SPEC oleh user; kriteria "terlihat oleh Desk user biasa" perlu definisi uji (mis. Playwright
  `user_limited` nol 501).

### C. Pindahkan stub yang disengaja jangka panjang ke `docs/deviations.md`

Stub yang ditunda oleh keputusan SPEC (terjemahan identitas S-WWW-03/S-BOOT-14/S-MISC-05) atau D-12 (S-META-06/07,
S-HTTP-02) dicatat sebagai DEV dengan tanggal cabut, sisanya tetap stub.

- Plus: memenuhi bunyi acceptance tanpa mengubah SPEC.
- Minus: deviasi dimaksudkan untuk perbedaan yang disengaja dan permanen; memindahkan stub yang jelas akan di-port
  hanya untuk lolos acceptance adalah "memindahkan diam-diam" yang dikhawatirkan temuan RULE-DOC-6. Tidak menyelesaikan
  stub M5 (FR-JOB, FR-AUTH-7, website).

### D. Biarkan, laporkan di Gate 2

Acceptance M4 ditandai gagal untuk 26 baris dan dijelaskan di laporan Gate 2.

- Plus: tanpa kerja sekarang.
- Minus: acceptance mengikat dibiarkan gagal dengan sadar; keputusan dipindah ke Gate 2 saat biaya mengubah arah lebih
  mahal.

## Rekomendasi

**Opsi B**, diputuskan sekarang (sebelum perencanaan M3-M4), dengan bunyi pertama: stub M1 yang kolom "Dihapus di"-nya
≤ M4 wajib hilang di Gate 2; stub M1 yang ditahan FR milestone berikutnya boleh tetap ada asalkan (1) kolom "Dihapus di"
menyebut FR penahannya, (2) guard-nya fail-closed atau identik dengan oracle untuk site default, dan (3) laporan Gate 2
mendaftarnya. Sampai diputuskan:

- `docs/stubs.md` mencatat konflik ini di pembukaannya dan merujuk ADR ini.
- Stub baru yang dijadwalkan setelah M4 wajib menyebut FR penahannya di kolom "Dihapus di" (sudah berlaku untuk
  sebagian besar baris di tabel konteks).
- Tidak ada baris yang dipindah ke `docs/deviations.md` atau dijadwal ulang hanya untuk memenuhi acceptance M4.

Bila user memilih A, tahap tambahan perlu direncanakan di M3/M4 (plan M3) dengan perkiraan ulang gate1.md bagian 9.
