# M1: keputusan dan kontrak implementasi

Mengikat untuk semua pekerjaan M1. Menjawab D-1..D-9 dari [gaps.md](gaps.md) §6 dan menambah kontrak
antar-tahap. Ditulis 7 Desember 2026. Catatan riset per area ada di `docs/m1/*.md`: itu acuan perilaku,
tetapi oracle dan `reference/frappe` tetap lebih tinggi (urutan sumber kebenaran di CLAUDE.md). Bila catatan
bertentangan dengan oracle, oracle yang benar; perbaiki catatannya.

## Keputusan

| ID | Keputusan |
| --- | --- |
| D-1 | **Tanpa Redis di M1.** Sesi, `user_settings`, cache meta, dan `metadata_version` disimpan in-process per site (`Site::ext`, NFR-8) dan di DB bila upstream juga menulis ke DB (`tabSessions`, `__UserSettings`). Redis milik Karat masuk di M2. Setelah DB dipulihkan ulang, Karat di-restart (harness melakukannya). Tidak ada endpoint flush. |
| D-2 | **Zona waktu**: satu sumber waktu `Clock` di `Ctx`; `ctx.now()` = `frappe.utils.now_datetime()` (naive, zona `System Settings.time_zone`). Tidak ada `SystemTime::now()`/`OffsetDateTime::now_*` di luar modul clock. Crate tz yang disarankan: `jiff` hanya untuk konversi IANA (dicatat di `docs/deps.md`); `time` tetap tipe nilai (`Value`). |
| D-3 | **Source app di runtime** dari direktori `KARAT_APPS` (default `var/apps`, berisi `frappe/` dan `karat_fixtures/` hasil `scripts/karat-env.sh`). Aset dari `KARAT_ASSETS` (default `var/assets`), site dari `KARAT_SITES` (default `var/sites`). `reference/` tidak pernah dibaca saat runtime. Akses file app lewat satu abstraksi (`AppFiles`) yang menolak path keluar dari root. |
| D-4 | **Fitur yang belum didukung** menjawab satu bentuk: status 501, `exc_type` `"NotImplementedError"`, pesan `"Karat M1: <fitur>"`. Karena 5xx, acceptance otomatis gagal bila tersentuh. Pengecualian: kelas error asli Frappe tetap dipakai bila perilakunya memang sama dengan oracle (mis. 401 login gagal). |
| D-5 | **Registri stub** di `docs/stubs.md`: satu baris per stub, ID `S-<AREA>-NN` (AREA: HTTP, AUTH, WWW, BOOT, META, DESK, DOC, QUERY, RT, MISC), kolom: ID, lokasi kode, perilaku, guard, milestone hapus. Kode diberi komentar `// STUB S-<AREA>-NN`. Bypass permission M1 (hanya Administrator) juga didaftarkan. **Deviasi** di `docs/deviations.md` memakai nomor DEV berikutnya yang kosong saat menulis; nomor usulan di catatan riset diabaikan. |
| D-6 | **SQL dinamis dibangun `sea-query`** (D5 SPEC tetap berlaku). Teks SQL statis dengan parameter bind boleh ditulis langsung. Fitur dialek MariaDB yang tidak bisa diekspresikan sea-query (mis. `SET STATEMENT … FOR`) boleh berupa prefiks/potongan statis. Bila sea-query terbukti tidak cukup untuk satu jalur, tulis draft ADR, jangan ganti diam-diam. Identifier selalu dicocokkan ke meta (FR-DB-4). |
| D-7 | **Logout nyata**. Activity Log (login/logout) ditunda ke M2: didaftarkan sebagai stub `S-AUTH-*` (selisih isi DB). |
| D-8 | **Sanitasi HTML** di `savedocs`: nilai field yang akan disanitasi upstream dan mengandung `<` dijawab D-4 (501) sampai port `ammonia` di M3. Daftarkan sebagai stub. Slice tidak mengirim HTML. |
| D-9 | **Flow launcher tidak disajikan** (Flow non-goal, SPEC). Catat sebagai deviasi. `ui_islands` di boot tetap dikirim. |
| D-10 | **Bind**: `karat serve --bind` boleh diulang; default `127.0.0.1:8021` dan `[::1]:8021`, karena `karat.localhost` di server ini resolve ke `::1` (gaps G6). Env `KARAT_BIND` berisi daftar dipisah koma. |
| D-11 | **Encoder JSON** di `karat-core::json` dengan tiga fungsi bernama sesuai upstream: `orjson_dumps` (respons API dan boot: kompak, urutan sisip, float `1e+16`, NaN jadi null), `as_json_compact` (`frappe.as_json(indent=None, separators=(",", ":"))`: key terurut, `ensure_ascii`; untuk `sessiondata`, `Version.data`), `py_json_dumps` (`json.dumps` default: `", "`/`": "`, `ensure_ascii`; untuk `user_settings`, `last_known_versions`). Fitur `serde_json/preserve_order` aktif workspace-wide. |
| D-12 | **Hooks** app (frappe + karat_fixtures) di-port manual menjadi manifest statis (`karat-sdk::hooks` atau setara), diuji terhadap dump `frappe.get_hooks()` dari oracle yang disimpan sebagai fixture uji. |
| D-13 | **Transaksi**: satu transaksi per request (FR-SITE-3) dengan aturan akhir request dari lifecycle (commit hanya POST/PUT/DELETE/PATCH sukses atau `ctx.flags.commit`; GET, QUERY, dan error di-rollback), ditambah `commit_and_chain()` eksplisit untuk titik upstream yang commit di tengah request (CSRF di `/desk`, `Session.update`). |
| D-14 | **Penyimpanan sesi M1**: `tabSessions` (format kolom dan `sessiondata` seperti upstream) plus cache in-process. Format cookie dan body identik dengan oracle. |

## Kontrak antar-tahap

- **Komposisi.** `karat-http` memiliki `AppState`, router, dan method registry. Crate fitur mengekspor
  `pub fn register(reg: &mut karat_http::Registry)` dan, bila punya route non-API, `pub fn routes() ->
  axum::Router<karat_http::AppState>`. `karat-cli` menjadi composition root yang memanggil semuanya. Tahap
  berikutnya mengisi crate-nya tanpa mengubah pola ini.
- **Konfigurasi proses.** `karat serve [--bind ADDR]... [--sites DIR] [--assets DIR] [--apps DIR]` dengan env
  `KARAT_BIND`, `KARAT_SITES`, `KARAT_ASSETS`, `KARAT_APPS`. Default relatif ke cwd: `var/sites`, `var/assets`,
  `var/apps`.
- **Site uji.** `karat.localhost` (DB `karat_dev`). E2E: `http://karat.localhost:8021`. Difftest dan uji yang
  menulis data boleh memakai DB sendiri: `KARAT_DB=karat_<nama> KARAT_SITES_DIR=var/sites-<nama>
  scripts/karat-env.sh`. Jangan `FORCE=1` pada `karat_dev` di luar harness CI.
- **Port.** 8021 untuk harness e2e. Saat mengembangkan, jalankan `karat serve` di port 18100–18199 supaya tidak
  bentrok dengan harness.
- **Oracle.** Lihat CLAUDE.md. Jangan restart, rebuild, atau ubah konfigurasinya. Data uji di oracle hanya
  dokumen KT Simple berjudul diawali `research-` atau `e2e-`.
- **Kualitas.** Setiap tahap berakhir dengan `make check` hijau, `cargo deny check` hijau, dan commit. Tidak
  ada `unwrap()`/`expect()`/`unsafe` di luar test. Error bertipe (`thiserror`). Dependency baru wajib baris di
  `docs/deps.md`.
- **Commit.** Satu commit per FR atau kelompok skenario, menyebut ID FR dan `path:fungsi` upstream. Hanya
  `git add` path yang dikerjakan sendiri (jangan `git add -A`). Jangan pernah push. Jangan menambah baris
  `Co-Authored-By` atau atribusi alat apa pun di pesan commit.
- **Uji.** Alur per fitur dari CLAUDE.md: skenario difftest dulu (lulus di oracle, gagal di Karat), lalu
  implementasi, lalu unit test untuk logika bercabang. Logika yang bisa diuji tanpa server diuji di unit test.
