# ADR 0007: Karat dirilis sebagai open source berlisensi MIT (jawaban Q4)

Status: **diterima**. Diputuskan user 14 Desember 2026. Menjawab sebagian Q4 SPEC ("Nama final dan status rilis:
internal atau open source?", default sementara "Codename Karat, repo privat").

## Konteks

- `main` di-push ke `git@github.com:xhijack/karat.git` pada 13 Desember 2026 (`9f123c9`, sesudah penutupan M4). Repo
  itu ternyata terbaca publik tanpa login. Orchestrator menyarankan mengubahnya ke privat karena default Q4 "repo
  privat" (`docs/m4/decisions.md` K-GATE2-15).
- User menjawab bahwa Karat memang diniatkan open source.
- Sebelum keputusan ini repo tidak punya berkas lisensi, dan `Cargo.toml` memakai `license = "UNLICENSED"`. Kode publik
  tanpa lisensi secara hukum tetap "all rights reserved".
- `docs/deviations.md` merinci empat celah keamanan Frappe yang belum dilaporkan ke Frappe: DEV-25, DEV-42, DEV-45, dan
  bug `delete_items` item bukan str (DEV-46). Draf laporan GHSA-nya disiapkan orchestrator di luar repo
  (`docs/m4/decisions.md` K-GATE2-11).

## Opsi yang ditawarkan

Lisensi:

- **MIT**: sama dengan Frappe Framework yang perilakunya di-port.
- Apache-2.0: ditambah hibah paten.
- MIT OR Apache-2.0: lisensi ganda gaya ekosistem Rust.
- AGPL-3.0: copyleft untuk penggunaan sebagai layanan.

Pengungkapan celah:

- Private sementara sampai laporan GHSA direspons.
- **Tetap publik dan lapor segera.**
- Publik dengan rincian celah disamarkan di commit baru.

## Keputusan

1. **Lisensi Karat: MIT.**
   - Berkas `LICENSE` di root berisi teks MIT, disalin dari `reference/frappe/LICENSE` dengan baris copyright
     "Copyright (c) 2026 Karat contributors".
   - `Cargo.toml` `[workspace.package]` `license = "MIT"`; semua crate mewarisinya.
   - `publish = false` tetap: tidak ada rilis crates.io.
   - Notice pihak ketiga tetap di `THIRD_PARTY_NOTICES.md` (Frappe MIT, ADR 0006).
2. **Repo tetap publik.**
   - Push ke `origin` dilanjutkan; ini mencabut catatan "tidak ada push sampai user konfirmasi" di K-GATE2-15.
   - Larangan menyalin kode ERPNext atau app GPL tetap berlaku (CLAUDE.md).
3. **Pengungkapan: lapor segera.**
   - User mengirim keempat laporan GHSA ke Frappe secepatnya, lewat private vulnerability reporting repo
     `frappe/frappe`, dengan catatan bahwa rinciannya sudah terbuka di log deviasi proyek ini.
   - Rincian di `docs/deviations.md` tidak disamarkan, dan riwayat git tidak ditulis ulang.
4. **Nama.**
   - Codename "Karat" tetap dipakai dan tidak memuat kata "Frappe" (mitigasi SPEC bagian Risiko "Nama dan lisensi").
   - README menyatakan proyek ini tidak berafiliasi dengan dan tidak didukung Frappe Technologies.
   - Pemeriksaan kebijakan trademark Frappe dan nama final tetap terbuka sebagai sisa Q4, sebelum rilis berversi.

## Akibat

- Kontribusi pihak luar otomatis berlisensi MIT (inbound = outbound). Belum ada CLA atau DCO; ditambahkan bila
  diperlukan.
- Isi repo publik, termasuk catatan riset tentang server dev (nama layanan, port lokal) dan kredensial fixture uji
  oracle (bukan kredensial produksi), terbaca siapa pun. Agen tidak boleh menulis rahasia nyata, data pribadi, atau
  alamat email user ke repo.
- Q1, Q2, Q3, dan Q5 tidak berubah.
