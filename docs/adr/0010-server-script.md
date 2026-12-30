# ADR 0010: Menjalankan Server Script atau tidak (Q1)

- Status: **diterima** user 26 Desember 2026: opsi A, Karat tidak menjalankan Server Script, permanen (K-M6-109).
- Penulis: tahap S2 M6, 22 Desember 2026. Hasil spike Q1 (paling lama 0,5 jam aktif, K-M6-1).
- Pertanyaan: Q1 (`SPEC.md:45`), keputusan D7 (`SPEC.md:32`) dan D9 (`SPEC.md:34`).

## Ringkasan

Server Script adalah potongan kode Python yang ditulis admin lewat Desk dan disimpan di database. Contohnya: "tolak
faktur di atas 10 juta kalau belum ada penyetuju". Frappe menjalankannya; Karat ditulis dalam Rust dan tidak membawa
Python.

**Rekomendasi: Karat tetap tidak menjalankan Server Script.** Karat menjawab persis seperti Frappe yang fitur ini
dimatikan, dan itu memang setelan bawaan Frappe. Yang sudah dikerjakan di M6 cukup untuk pilihan ini.

Alasannya:

1. Mesin untuk menjalankan Python di Rust sudah ada dan salah satunya bekerja baik di percobaan ini. Bagian yang mahal
   ada di tempat lain: skrip memanggil fungsi Frappe (`frappe.get_doc`, `frappe.db.get_value`, dan seterusnya), dan
   Frappe menyediakan 315 nama untuk itu. Semuanya harus ditulis ulang dan diuji satu per satu.
2. Menjalankan kode dari database adalah pintu masuk serangan. Pengaman yang dipakai Frappe sendiri (RestrictedPython)
   mendapat enam laporan celah berkategori HIGH sejak Juli 2023, dua di antaranya Agustus dan September 2026.
3. Belum ada site yang terbukti membutuhkannya. `karat doctor` (tahap S8) akan menghitung Server Script aktif di sebuah
   site, jadi keputusan ini bisa ditinjau dengan data nyata.

Akibat bagi pengguna: site yang mengandalkan Server Script harus memindahkan logikanya ke app Rust, atau tetap di
Frappe. Selama ada skrip aktif, dokumen yang dijaganya tidak bisa disimpan lewat Karat; Karat tidak pernah melewati
skrip diam-diam.

**Satu bahaya saat pindah site**: skrip aktif atas "Activity Log" (catatan login) membuat semua orang, termasuk
Administrator, tidak bisa masuk. Karena itu skrip seperti ini harus dimatikan sebelum pindah; `karat doctor` akan
memperingatkannya paling atas.

**Jawaban user (26 Desember 2026)**: setuju dengan rekomendasi ini, opsi A. Opsi C (Monty) tidak dijadwalkan.

## Konteks

- Frappe v16.63.1 menjalankan Server Script lewat `frappe/utils/safe_exec.py:safe_exec`. Fitur ini hanya menyala bila
  `server_script_enabled` ada di `common_site_config.json` (`is_safe_exec_enabled`, baris 88-90). Tanpa itu setiap
  skrip aktif dijawab 403 `ServerScriptNotEnabled`.
- Lima tipe: DocType Event, API, Permission Query, Scheduler Event, Workflow Task. Fungsi yang sama dipakai Script
  Report non-standar, `context_script` Web Page, dan System Console.
- U11 (disetujui user 22 Desember 2026) menetapkan perilaku M6: opsi A di bawah, dengan jawaban 403 yang sama. ADR ini
  menjawab pertanyaan jangka panjangnya.
- Di luar cakupan: `safe_eval` (kondisi transisi Workflow, Notification) dan pemeriksaan field berisi kode Python.
  Frappe menjalankan keduanya walau Server Script mati, jadi keduanya dicatat terpisah (S-DOC-24, S-DOC-14; U12).

## Opsi

Setiap angka dan klaim di bawah diberi asal: **[U]** diukur di spike ini, **[B]** dibaca dari sumber yang disebut,
**[P]** perkiraan, **[T]** tidak diukur atau tidak diverifikasi.

| Opsi | Isi | Skrip lama jalan? |
| --- | --- | --- |
| **A** | Tidak dijalankan; jawaban sama dengan Frappe yang fiturnya mati. Sudah dikerjakan di M6 | Tidak |
| B | RustPython 0.6.0, interpreter Python lengkap dalam Rust | Sebagian besar, sesudah API `frappe.*` ditulis ulang [P] |
| C | Monty (Pydantic), interpreter Python yang dibuat khusus sebagai sandbox | Sebagian besar, sesudah API `frappe.*` ditulis ulang [P, dari korpus kecil di bawah] |
| D | Rhai 1.27.0, bahasa skrip kecil mirip Rust/JavaScript | Tidak, harus ditulis ulang [U] |
| D2 | Starlark 0.14.3, dialek Python yang dikurangi | Sebagian; yang memakai `raise`, `try`, atau `while` tidak [U] |
| E | Penilai ekspresi buatan sendiri, hanya untuk kondisi satu baris | Tidak; hanya relevan untuk `safe_eval` |
| F | CPython dikompilasi ke WebAssembly | Ya, sesudah API `frappe.*` ditulis ulang [P] |

## Bukti

### Kecocokan dengan skrip lama

Korpus 31 skrip: 17 skrip dari `frappe/core/doctype/server_script/test_server_script.py` (semua yang unik), dan 14 pola
umum yang ditulis untuk spike ini (validasi dengan `frappe.throw`, hitung total baris child, `frappe.get_value`, buat
dokumen, `try/except`, fungsi lokal, `while`, `import json`, dan sejenisnya). Bukan skrip dari site produksi, jadi
persentasenya hanya petunjuk. Ke-31 skrip diterima RestrictedPython, kompilator yang dipakai Frappe [U].

| Opsi | Lolos parse | Dijalankan dengan API `frappe.*` tiruan |
| --- | --- | --- |
| B RustPython | [T], tidak bisa dibangun (lihat bawah) | [T] |
| C Monty | 31 dari 31 [U] | 25 selesai dan 4 berakhir dengan galat yang memang diharapkan; 2 sisanya memakai `frappe.qb`, yang tidak ditiru [U] |
| D Rhai | 6 dari 31, semuanya satu pemanggilan fungsi yang kebetulan bersintaks sama [U] | [T] |
| D2 Starlark | 24 dari 31, sesudah tab diganti spasi (23 tanpa itu); gagal pada `raise`, `try`, `while`, `import`, dan ekspresi generator [U] | [T] |

RustPython tidak teruji: `rustpython-vm` 0.6.0 dari crates.io gagal dikompilasi di proyek baru (10 galat di
`rustpython-codegen`). Crate itu meminta `rustpython-ruff_python_ast` 0.16.5 atau lebih baru, dan cargo mengambil
0.16.10 yang bentuknya sudah berubah [U]. Mengunci versi 0.16.5 mungkin memperbaikinya [T].

Catatan Monty 1.7.0: `class X(Exception)` ditolak ("Monty does not support subclassing 'Exception'"), jadi kelas galat
Frappe harus dipetakan dengan cara lain [U].

### Keamanan

Dua belas skrip serangan sederhana (putaran tanpa akhir, alokasi tanpa batas, rekursi, string 100 GB, `9 ** 9 ** 9`,
akses `__subclasses__` dan `__globals__`, `open`, `import os`, `import socket`, `eval`, kurung bertumpuk 20.000):

| Opsi | Hasil |
| --- | --- |
| B RustPython | [T], tidak bisa dibangun |
| C Monty 1.7.0 (batas 2 detik, 64 MB) | Semua tertahan: batas waktu, `MemoryError`, `RecursionError`, `AttributeError`, `PermissionError`, `ModuleNotFoundError`, atau galat sintaks. `eval('1+1')` jalan di dalam sandbox yang sama, tanpa akses baru [U] |
| D Rhai | Tujuh padanan yang ditulis dalam Rhai (batas 5 juta operasi, 64 tingkat pemanggilan): putaran, rekursi, dan string raksasa dihentikan batasnya; buka berkas dan impor modul ditolak; `eval` jalan di dalam sandbox. Padanan alokasi gagal karena memakai fungsi yang tidak ada, jadi batas alokasi tidak teruji [U] |

- Monty dirancang sebagai sandbox, tetapi README crate-nya menyatakan bahwa kegagalan di dalamnya ikut mematikan proses
  pemakai, dan menyarankan proses pekerja terpisah (`monty-pool`) untuk kode tak tepercaya [B: README monty
  1.8.0-beta.4]. Batas memori di dalam proses juga menuntut penggantian allocator seluruh program [B: README yang sama].
- RustPython menyatakan dirinya belum siap produksi, dan README-nya tidak menyebut sandbox [B: README rustpython 0.6.0].
  Pengaman setara RestrictedPython harus dibuat sendiri [P].
- RestrictedPython, pengaman Frappe: enam GHSA berkategori HIGH di OSV, yaitu GHSA-wqc8-x2pr-7jqh (2023-07),
  GHSA-xjw2-6jm9-rf67 (2023-08), GHSA-5rfv-66g4-jr8h (2024-09), GHSA-gmj9-h825-chq2 (2025-01), GHSA-ffg3-p8fm-mjx2
  (2026-08), dan GHSA-hp3v-5vw7-fx9w (2026-09) [B: api.osv.dev]. Ini menunjukkan sulitnya menjaga sandbox, bukan bahwa
  versi yang dipakai Frappe sekarang rentan.
- Uji di atas adalah pemeriksaan kasar, bukan audit keamanan.

### Lisensi, ukuran, dan kedewasaan

Diperiksa dengan `deny.toml` repo ini (`cargo deny check licenses`) atas proyek kosong yang hanya memakai crate itu [U].

| Opsi | Crate tambahan | Lisensi di luar daftar izin | Ukuran binary (selisih dari program kosong) |
| --- | --- | --- | --- |
| B `rustpython-vm` 0.6.0 | 237 | `malachite-*` **LGPL-3.0-only** (4 crate), ditambah Unicode-DFS-2016, CC0-1.0, BSL-1.0, BSD-2-Clause-Views, Apache-2.0 WITH LLVM-exception, dan 2 crate tanpa kolom lisensi | [T] |
| C `monty` 1.8.0-beta.4 | 192 | Python-2.0.1, BlueOak-1.0.0, Unicode-DFS-2016, Apache-2.0 WITH LLVM-exception | +15,1 MB [U] |
| D `rhai` 1.27.0 | 48 | MPL-2.0+ (`smartstring`), CC0-1.0 (`tiny-keccak`) | +3,4 MB [U] |
| D2 `starlark` 0.14.3 | 183 | BSL-1.0 (hanya Windows) | [T] |

**LGPL pada opsi B.** Buktinya dari berkas crate yang terunduh:

- `malachite-base`, `malachite-nz`, `malachite-q`, dan `malachite-bigint`, semuanya versi 0.12.0, berisi
  `license = "LGPL-3.0-only"` di `Cargo.toml` masing-masing [B]. Pustaka ini menangani bilangan bulat besar Python.
- Jalurnya [U, `cargo tree`]: `rustpython-vm` 0.6.0 memakai `malachite-bigint` langsung, dan lagi lewat
  `rustpython-common`, `rustpython-codegen`, dan `rustpython-compiler-core`. `rustpython-common` juga memakai
  `malachite-base` dan `malachite-q`.
- `deny.toml` menolaknya karena LGPL-3.0-only tidak ada di `[licenses] allow` (MIT, Apache-2.0, Unicode-3.0,
  BSD-3-Clause, BSD-2-Clause, ISC, Zlib) dan tidak ada pengecualian per crate [U, `cargo deny check licenses`].
- Tidak ada fitur untuk menggantinya. Dependency itu wajib (bukan `optional`) di keempat crate, dan `num-bigint` tidak
  disebut di `Cargo.toml` crate RustPython mana pun [B]. `malachite-bigint` meniru antarmuka `num-bigint` [B:
  README-nya], jadi menukarnya lewat `[patch]` mungkin bisa [T], dengan akibat memelihara tambalan sendiri.

LGPL di sini aturan repo, bukan larangan hukum mutlak. Kode Karat terbuka, jadi syarat "pengguna bisa mengganti pustaka
itu" mungkin terpenuhi, tetapi app tertutup milik pengguna yang dikompilasi ke dalam binary yang sama ikut terkena [P,
belum diperiksa ahli hukum]. Karena itu penolakan B tidak bertumpu pada lisensi saja: tanpa sandbox, belum siap produksi
menurut pembuatnya, dan rilis terbarunya gagal dikompilasi.

Lisensi C permisif, jadi cukup pengecualian per crate dan notice [P].

Umur Monty: rilis pertama di PyPI 26 Januari 2026, versi 1.0.0 25 September 2026, versi 1.7.0 24 November 2026
[B: pypi.org]. API-nya kemungkinan masih berubah [P].

### Biaya terbesar: API `frappe.*`

Skrip tidak berguna tanpa fungsi Frappe. `get_autocompletion_items` di OE mengembalikan 315 nama yang tersedia bagi
skrip [U]: 125 langsung di `frappe`, 117 di `frappe.utils`, 17 di `frappe.db`, sisanya kecil. Kodenya di
`safe_exec.py` baris 200-536. Setiap nama harus ditulis ulang dengan aturan izin yang sama, lalu dibandingkan dengan
Frappe. Biaya ini sama untuk B, C, dan F, dan tidak berkurang dengan interpreter yang lebih baik [P]. Tidak ada
perkiraan jam di sini karena spike ini tidak mengukurnya.

## Perbandingan

Bagian ini penilaian penulis atas bukti di atas.

- **A** tidak menambah permukaan serangan, crate, atau lisensi, dan meniru perilaku Frappe yang diukur di OE.
  Harganya: site yang memakai Server Script tidak bisa pindah apa adanya.
- **B** tidak punya sandbox, rilis terbarunya tidak bisa dibangun apa adanya, dan lisensinya ditolak aturan repo.
- **C** adalah kandidat terbaik bila fitur ini kelak dibutuhkan: menerima Python apa adanya, tahan terhadap serangan
  yang dicoba, lisensi bisa diterima. Kerugiannya: proyek sangat muda, perlu proses pekerja terpisah, dan API
  `frappe.*`.
- **D** ringan dan batasnya bekerja di percobaan ini, tetapi skrip lama harus ditulis ulang. Kalau harus menulis
  ulang, app Rust (tahap S6) lebih berguna karena bisa diuji dan ikut `git`.
- **D2** menolak `raise`, `try`, dan `while`, padahal ketiganya lazim di Server Script.
- **E** menjawab kebutuhan lain (kondisi Workflow) dan sudah diputuskan ditunda (U12).
- **F** tidak diukur. Karat harus membawa CPython, berlawanan dengan D7.

## Rekomendasi

Opsi A, permanen sampai ada kebutuhan nyata. Tinjau ulang bila `karat doctor` pada site calon pengguna menunjukkan
Server Script aktif yang tidak bisa dipindah ke app Rust. Titik mulainya opsi C dengan proses pekerja terpisah dan
daftar kecil fungsi `frappe.*` yang diambil dari skrip site itu, bukan ke-315 nama sekaligus.

## Akibat

- Q1 dijawab "tidak didukung"; D9 dan DEV-4 tetap. DEV-62 mencatat bahwa `server_script_enabled` diabaikan.
- S-DOC-14 (pemeriksaan field kode Python) dan S-MISC-06 (saran editor skrip kosong) menjadi `Permanen (SPEC.md:45)`.
- `karat doctor` melaporkan Server Script aktif dan flag yang menyala (DR-SS-00..05, S8), dan panduan migrasi
  menyebutnya.
- Skrip aktif atas Activity Log membuat **semua login** gagal 403, juga di Frappe yang fiturnya mati (diukur di OE,
  K-M6-14). Di Frappe yang fiturnya menyala skrip itu berjalan normal, jadi masalahnya baru terlihat sesudah pindah.
  Logout juga gagal dan sesinya tetap berlaku, jadi menekan Logout tidak mengakhiri akses. Terukur di OE 22 Desember
  2026: `POST /api/method/logout` dijawab 403, lalu `frappe.auth.get_logged_user` dengan sid yang sama dijawab 200
  `user_limited@example.com`, dan baris `tabSessions`-nya masih ada. Karat menjawab sama
  (`crates/karat-desk/tests/m6s02_login_activity_log_db.rs`). Cara memulihkannya: set
  `disabled = 1` untuk skrip itu langsung di tabel `tabServer Script`, lalu jalankan `karat --site <site> clear-cache`.

## Batas spike ini

- Korpusnya kecil dan bukan dari site nyata.
- Monty dijalankan lewat paket Python 1.7.0 (proses pekerja), bukan crate Rust-nya; angka lisensi dan ukuran memakai
  crate 1.8.0-beta.4.
- Tidak diukur: kinerja, biaya API `frappe.*`, opsi E dan F, bentuk traceback, dan RustPython (gagal dibangun).
- Percobaan dijalankan di direktori sementara di luar repo. Tidak ada dependency yang ditambahkan ke Karat.
