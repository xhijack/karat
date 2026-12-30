# Design system Karat

Desk Karat memakai CSS Frappe ditambah satu lembar gaya milik Karat. Dokumen ini menjelaskan rancangannya, letak berkasnya,
dan cara memilih, mengubah, atau mematikannya. Keputusannya K-M6-129, K-M6-131, K-M6-132, K-M7-6, dan K-M7-7; bedanya dari Frappe
DEV-120 dan DEV-122.

Ada dua rupa, keduanya punya tema terang dan gelap:

| Rupa | Nama di `karat_theme` | Watak |
| --- | --- | --- |
| **Graphite** (Grafit, bawaan) | `graphite` | kerangka berwarna grafit, area kerja terang dan netral, satu warna oranye karat dari logo |
| **White Paper** (Kertas Putih) | `paper` | semua terang, lembar putih di atas satu latar abu-abu muda, satu warna biru, logo biru |

Keduanya dipilih user 27 Desember 2026 dari empat arah. Bentuknya sama sejak K-M7-6:

- **Dokumen adalah map arsip.** Lembar dokumen putih dan bersudut bulat. Tab-nya menonjol di atas lembar seperti map di
  lemari arsip: tab yang terbuka menyatu dengan lembarnya, yang lain berdiri di belakang. Komentar, riwayat, dan panel info
  terletak di luar map, di latar halaman. Tab di dialog dan di Data Import memakai bentuk yang sama di atas satu garis.
- **Isian bergaris rata.** Garisnya sama di keempat sisi. Isian yang sedang diketik memakai warna aksen dengan pendar lembut
  di sekelilingnya; yang ditolak memakai bentuk yang sama dengan warna merah. Nilai yang tidak bisa diubah tidak punya garis, hanya
  latar abu-abu.
- **Dua tinggi untuk yang diklik dan diisi** (K-M7-7). `--karat-control` 32 px untuk baris alat: tombol di kepala halaman,
  saringan daftar, dan tombol kecil di form. `--karat-control-form` 36 px untuk isian di form, dialog, dan Data Import, dan
  untuk tombol di kaki dialog. Sel tabel anak dan kanvas penyusun form tetap 28 px, tinggi bawaan Desk.

## Memilih rupa

- Tiap user memilih untuk dirinya sendiri di dialog **Switch Theme** atau di Settings > Appearance. Halaman dimuat ulang
  sesudah memilih, kecuali ada perubahan yang belum disimpan. Pilihannya tersimpan di server (DefaultValue `karat_look`),
  jadi ikut ke browser lain.
- Bawaan site, yang juga dipakai halaman login:

  ```sh
  karat --site situs-saya.localhost set-config karat_theme paper
  ```

## Grafit

Karat di sini karat besi. Warna karat berarti "di sini" atau "tekan ini". Dua hal ini yang khas, selain map arsip.

1. **Kerangka dan pekerjaan.** Bilah menu paling pinggir dan menu samping adalah satu kerangka berwarna grafit, di tema
   terang maupun gelap. Pekerjaan terletak di dalamnya sebagai satu bidang abu-abu pucat bersudut bulat, dengan lembar putih
   di atasnya. Orang langsung tahu mana alat dan mana isi.
2. **Setrip karat.** Satu garis pendek berwarna karat menandai posisi sekarang di bilah dan menu samping, dan baris yang
   dipilih. Selain itu warna karat hanya mengisi tombol utama, kotak centang, dan cincin isian yang sedang diketik.

Status ditulis sebagai lampu kecil disusul katanya. Lampunya berwarna bila perlu perhatian dan abu-abu bila netral;
katanya selalu ada, jadi artinya tidak bergantung pada warna.

## Kertas Putih

1. **Satu latar.** Bilah, menu samping, dan kepala halaman memakai satu abu-abu muda tanpa garis pemisah. Yang dikerjakan
   berwarna putih, bersudut bulat, dan terangkat oleh bayangan halus: lembar, kartu, isian, menu yang sedang dibuka.
2. **Satu biru.** Biru mengisi tombol utama, menandai menu yang sedang dibuka, dan menggambar cincin fokus. Baris terpilih
   memakai rona paling pucatnya. Judul dan nama di tabel tetap hitam.
3. **Titik dan kata.** Titik status berwarna penuh bila perlu perhatian dan berlubang bila netral; katanya selalu ada.
4. **K di pintu.** Huruf K besar dari logo berdiri di halaman login. Di dalam Desk tidak ada hiasan.

## Warna

Komponen tidak pernah memakai warna mentah. Urutannya: palet, lalu peran, lalu token Desk.

Nama perannya sama di kedua rupa; yang berbeda nilainya. Hanya Grafit yang punya peran untuk bilah dan menu samping
(`--karat-rail-*`, `--karat-side-*`, `--karat-frame-tick`), karena di Kertas Putih keduanya sewarna dengan latar.

Palet Grafit:

| Keluarga | Isi | Dipakai untuk |
| --- | --- | --- |
| `--karat-graphite-*` | abu-abu netral, 0 sampai 950 | teks, garis, dan lembar di tema terang; kerangka di kedua tema |
| `--karat-night-*` | abu-abu netral, 50 sampai 1100 | hal yang sama di tema gelap |
| `--karat-rust-*` | oranye karat, 50 sampai 950; 600 adalah warna logo | tombol utama, pilihan, setrip, fokus |
| `--karat-steel-*`, `--karat-teal-*` | biru baja dan toska | yang oleh Desk disebut biru dan cyan: informasi dan warna pilihan user |
| `--karat-green-*`, `--karat-yellow-*`, `--karat-red-*` | hijau, kuning, merah | status. Merahnya condong ke merah tua dan kuningnya ke kuning murni supaya tidak tertukar dengan karat |

Abu-abunya netral: tidak condong ke biru, cokelat, atau krem.

Palet Kertas Putih: `--karat-grey-*` (terang) dan `--karat-night-*` (gelap) untuk teks, garis, dan lembar; `--karat-blue-*`,
600 adalah warna logo, untuk tombol utama, pilihan, dan fokus; `--karat-info-*` toska untuk informasi, supaya tidak tertukar
dengan biru yang berarti terpilih; serta keluarga status yang sama.

Peran yang paling sering dipakai:

| Peran | Grafit terang | Grafit gelap | Putih terang | Putih gelap | Arti |
| --- | --- | --- | --- | --- | --- |
| `--karat-rail` | `#29292c` | `#0c0c0d` | sama dengan latar | sama dengan latar | bilah menu paling pinggir |
| `--karat-side` | `#29292c` | `#0c0c0d` | sama dengan latar | sama dengan latar | menu samping |
| `--karat-chrome` | `#f2f2f3` | `#18181a` | `#f3f4f6` | `#111317` | latar di sekeliling lembar |
| `--karat-sheet` | `#ffffff` | `#1e1e20` | `#ffffff` | `#1b1f25` | lembar kerja |
| `--karat-sheet-hover` | `#f2f2f3` | `#2a2a2c` | `#eff1f4` | `#262b33` | baris di bawah kursor; sengaja netral |
| `--karat-selected` | `#fff4ee` | `#35231c` | `#e7f0ff` | `#1b2c48` | baris terpilih |
| `--karat-accent` | `#b7410e` | `#c54c10` | `#1068ed` | `#1068ed` | tombol utama |
| `--karat-on-accent` | `#ffffff` | `#ffffff` | `#ffffff` | `#ffffff` | teks di atas tombol utama |
| `--karat-link` | `#b7410e` | `#f07d42` | `#0657cc` | `#8fbbff` | tautan |
| `--karat-ink` | `#1f1f21` | `#e4e4e6` | `#181e27` | `#dfe3e9` | teks |
| `--karat-ink-3` | `#5a5a5f` | `#a4a4a8` | `#58626f` | `#a9b0bb` | teks sekunder |
| `--karat-tab` | `#e5e5e7` | `#121213` | `#e6e8ec` | `#16191e` | tab yang tidak terbuka |
| `--karat-line` | `#e5e5e7` | `#2a2a2c` | `#e6e8ec` | `#2d323b` | garis tipis |
| `--karat-edge` | `#7e7e83` | `#7a7a7f` | `#7c8592` | `#727b89` | tepi kontrol |
| `--karat-focus` | `#d9591a` | `#f07d42` | `#3480fc` | `#5999ff` | cincin fokus papan ketik |

Teks memenuhi kontras 4,5:1 dan tanda atau tepi kontrol 3:1 (WCAG 2.2 AA) di kedua tema. Ukur ulang sesudah mengubah warna;
`--table` mencetak tabel di atas:

```sh
python3 -I scripts/brand/contrast.py
python3 -I scripts/brand/contrast.py --table
```

## Huruf dan bentuk

- **Karat Sans**, turunan Plus Jakarta Sans (OFL-1.1). Huruf `I`, `l`, dan angka `1` dibuat berbeda supaya kode dokumen tidak
  salah baca, dan angka di tabel sama lebar. Font disajikan dari server Karat; browser tidak meminta apa pun ke luar.
  Pembuatannya di `scripts/brand/karat-sans.py`.
- Sudut 8 px untuk kontrol dan 12 px untuk lembar, kartu, dialog, dan menu. Di Grafit bidang kerja bersudut 16 px di sisi
  menu samping.
- Garis tipis lebih dulu. Lembar dokumen punya bayangan halus di kakinya; bayangan yang lebih kuat hanya untuk yang
  mengambang (menu, dialog).

## Tabel dan form

- Kepala tabel, baris di bawah kursor, dan baris terpilih punya tiga latar yang berbeda. Di bawah kursor latarnya selalu
  netral; warna aksen di lembar selalu berarti terpilih.
- Isian yang bisa diubah dan yang baca-saja terlihat bedanya sebelum diklik.
- Angka rata kanan. ID dokumen berwarna teks biasa di daftar dan report.

## Mematikan dan menimpa

```sh
karat --site situs-saya.localhost set-config karat_theme 0
```

Tampilan kembali ke warna dan huruf Frappe dalam satu menit; logo Karat tetap (DEV-118) dan pilihan rupa hilang dari dialog.
Menu Studio (DEV-121) ikut muncul atau hilang sesudah `karat --site situs-saya.localhost clear-cache`, karena menu Desk
disimpan di cache per user.
`karat_theme` 1, atau key yang tidak ada, berarti Grafit.

Untuk menyesuaikan, buat lembar gaya sendiri dan daftarkan di `app_include_css` config site. Lembar itu dimuat sesudah tema.
Cukup timpa perannya; tombol, tautan, kotak centang, dan panel Vue mengikuti, di kedua rupa. Warna deret grafik diatur
terpisah di lembar panel Vue rupa itu. Mengganti aksen berarti mengganti seluruh kelompoknya: baris terpilih, kepala daftar
selama ada baris terpilih, garisnya, dan cincin fokus punya peran sendiri, dan yang tertinggal tetap berwarna karat atau
biru. Peran yang tidak dipakai sebuah rupa boleh tetap ditulis; tidak ada akibatnya.

```css
:root:root:root[data-theme="light"] {
  --karat-accent: #0b6b57;
  --karat-accent-hover: #095747;
  --karat-accent-active: #074538;
  --karat-link: #0b6b57;
  --karat-focus: #178a70;
  --karat-selected: #e9f6f2;
  --karat-selected-hover: #d3ece5;
  --karat-selected-head: #c3e4db;
  --karat-selected-line: #c3e4db;
  --karat-chrome-selected: #d3ece5;
  --karat-on-selected: #095747;
  --karat-tick: #1d9d80;
  --karat-today-lane: #f3faf8;
}

:root:root:root[data-theme="dark"] {
  --karat-accent: #12806a;
  --karat-accent-hover: #0f7460;
  --karat-accent-active: #0c6453;
  --karat-link: #6fd0b8;
  --karat-focus: #3fb498;
  --karat-selected: #16302a;
  --karat-selected-hover: #1b3d35;
  --karat-selected-head: #214a41;
  --karat-selected-line: #1b3d35;
  --karat-chrome-selected: #1b3d35;
  --karat-on-selected: #9fe3d1;
  --karat-tick: #1d9d80;
  --karat-today-lane: #14211e;
}
```

Teks di atas `--karat-accent` putih di kedua tema, jadi pilih aksen dengan kontras 4,5:1 terhadap putih, atau timpa juga
`--karat-on-accent`. Contoh ini hanya berlaku di Desk: halaman web seperti `/login` dan `/me` tidak punya `data-theme` di
`<html>`.

Halaman website ikut bertema selama Website Theme-nya `Standard`. Website Theme buatan sendiri tidak disentuh. Cetakan, PDF,
dan email tidak memakai tema ini.

## Letak dan cara kerja

| Berkas | Isi |
| --- | --- |
| `crates/karat-http/brand/graphite.css`, `paper.css` | satu rupa utuh: font, palet, peran, pemetaan ke token Desk, komponen |
| `crates/karat-http/brand/graphite-island.css`, `paper-island.css` | tambahan untuk panel Vue Desk (grafik, notifikasi, pencarian, profil) |
| `crates/karat-http/brand/look.js` | kartu pilihan rupa di dialog Switch Theme dan Settings > Appearance |
| `crates/karat-http/brand/karat-logo.svg`, `logo-paper.svg` | logo Karat, oranye dan biru |
| `crates/karat-http/brand/fonts/` | Karat Sans dan lisensinya |
| `crates/karat-http/src/brand.rs` | menyajikan berkas di `/assets/karat/`, dengan `?v=` dari isinya |
| `crates/karat-desk/src/www/theme.rs` | saklar `karat_theme`, pilihan user, dan tautannya di halaman |

CSS, HTML, dan JavaScript Frappe tidak diubah, jadi naik versi upstream tidak menyentuh tema. Panel Vue hidup di shadow root
yang tidak terjangkau lembar gaya halaman. Karena itu server mengirim CSS panel aslinya disusul tambahan rupa itu, dari
`/assets/karat/island/<rupa>/`. Panel memuat gayanya sekali saat dipasang, jadi rupa baru berlaku sesudah halaman dimuat
ulang.

## Aturan saat mengubah

1. Warna baru masuk palet, lalu diberi peran. Komponen hanya membaca peran.
2. Tiap perubahan dilihat di tema terang dan gelap, di layar 1366 px dan ponsel. Perbaikan yang bukan soal gaya (kontras,
   fokus, tata letak) masuk ke kedua rupa.
3. Tinggi dan lebar yang diukur JavaScript Desk (baris daftar, baris report, sel grid) tidak diubah.
4. Warna aksen hanya di tempat yang disebut di atas. Hiasan lain tidak ada.
5. `:has()` tidak dipasang pada elemen setinggi halaman (`body`, `.page-container`, `.layout-main`) kecuali halamannya
   dikenali dulu lewat `data-page-route`. Di daftar 500 baris, aturan seperti itu membuat tiap centang memeriksa ulang
   semua baris: 170 ms per centang, dari 2 ms.
6. Font yang dibangun ulang mendapat `?v=` baru di lembar kedua rupa; tes `font_url_contains_digest_of_its_content` menjaganya.
7. Pembanding dengan oracle berjalan tanpa tema (`scripts/karat-env.sh`); uji browser Karat berjalan dengan tema
   (`scripts/e2e-karat.sh`).
