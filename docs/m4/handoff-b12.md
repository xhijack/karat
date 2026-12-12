# Serah terima B12: profil jalur API key (NFR-2 titik T6)

Tahap B12 (keputusan K-G3-9, [decisions.md](decisions.md) bagian "Keputusan orchestrator sesudah G3"; sisa B-item
butir 2 di [handoff-wave3.md](handoff-wave3.md) bagian 6; [docs/bench.md](../bench.md) bagian 7). Berjalan sesudah
G3-fix, commit dengan tag `G3-fix`. Port pribadi 18515, DB `karat_m4b12` (dibersihkan di akhir).

## Progres

- **Mulai 22:21:48 WIB, selesai 22:48 WIB, 12 Des 2026** (±26 menit dari batas 2 jam). **0 baris produksi** dari
  batas ±300.
- Langkah 1 (instrumentasi dan profil per tahap) selesai. Langkah 2 tidak dikerjakan: tidak ada hotspot ≥ 15% CPU per
  request yang bisa diperbaiki tanpa mengubah perilaku. Langkah 3 (berhenti dan mencatat angka untuk E-20) selesai.
  Rinciannya di bagian "Hasil" dan "Putusan".
- Instrumentasi tidak masuk repo. Instrumentasi itu berupa event `tracing` target `b12` dengan durasi per tahap di
  `authz.rs:validate_auth`, `authz.rs:validate_api_key_secret`, `crypto.rs:get_decrypted_password`,
  `session.rs:write_detached`, serta `pipeline.rs:run`/`respond`. Instrumentasi hanya dipasang di salinan `git archive`
  di scratch (`m4-b12/src`) dan dibangun ke target release `/mnt`. Working tree bersama tidak disentuh.
- Commit:
  - `0c04d10`: handoff ini, TSV bench `docs/bench/b12-*.tsv`, dan bagian 7.1 serta usulan E-20 di `docs/bench.md`;
  - commit kedua: pembersihan dan catatan target release di bagian "Lingkungan dan pembersihan".
- Pemeriksaan akhir:
  - `make check` hijau: fmt, clippy `-D warnings`, dan `cargo test --workspace` 1.402 lulus, 0 gagal;
  - `cargo deny check` hijau: advisories, bans, licenses, dan sources ok.

## Hasil

Semua pengukuran bersifat indikatif: agen lain sedang membangun dan menguji, dengan load 1 menit 3–9. Binary release
`karat-base` dibangun dari working tree pada `53d3889` (sha256 `b864aceb…`). Antara `53d3889` dan `578337e` tidak ada
perubahan di `crates/` maupun `Cargo.lock`. Pengukuran memakai topologi (a) dengan pool 8 (K18), kecuali disebut lain.

### Bench resmi titik T6 (`scripts/bench.sh --points T6`)

Stempel `b12-20261212T153707Z`, ringkasan [../bench/b12-20261212T153707Z.tsv](../bench/b12-20261212T153707Z.tsv),
3 putaran × 10 detik O/K berselang-seling, body md5 sama (430 byte), non-2xx 0/0. `BENCH_LOAD_MAX=16`: penjaga beban
dilonggarkan karena angka ini indikatif dan agen lain sedang berjalan. Load per putaran 3,1–4,1.

| Titik | c | Oracle rps | Karat rps | K/O | p99 O ms | p99 K ms | CPU app O/K ms per request | mariadbd O/K ms |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| T6 | 8 | 258,5 | 404,7 | **1,57×** | 70,47 | 27,24 | 6,40 / 2,21 | 1,25 / 1,64 |

Run yang sama untuk Karat saja (`--karat-only`) dengan pool lebih besar. Ringkasannya
[../bench/b12-pool16-20261212T153833Z.tsv](../bench/b12-pool16-20261212T153833Z.tsv) dan
[../bench/b12-pool32-20261212T153912Z.tsv](../bench/b12-pool32-20261212T153912Z.tsv). Rasio dihitung terhadap oracle
258,5 rps.

| Pool Karat | Karat rps | Rasio thd oracle | p99 ms | CPU app ms per request |
| --- | --- | --- | --- | --- |
| 8 (K18) | 404,7 | 1,57× | 27,24 | 2,21 |
| 16 | 764,4 | 2,96× | 21,43 | 1,58 |
| 32 | 1.361,9 | 5,27× | 13,67 | 1,51 |

### Tahap per request (binary berinstrumen, median µs)

| Tahap | c = 1 | c = 8 |
| --- | --- | --- |
| `Session.resume` (Guest) | 164 | 176 |
| `validate_auth` total | 816 | 18.555 |
| — query 1 `tabUser` `api_key`+`enabled` (termasuk ambil koneksi pool) | 277 | **17.882** |
| — `get_decrypted_password` (query `__Auth` + Fernet) | 141 | 175 |
| — dekripsi Fernet saja | **6,5** | 6,5 |
| — query 3 `tabUser` `api_key` tanpa `enabled` | 100 | 121 |
| — `set_user` (`get_user_info`) | 121 | 145 |
| — `validate_ip_address` (`get_user_info`) | 114 | 134 |
| `run` total (sampai handler selesai) | 1.814 | 19.581 |
| `sync_database` (rollback GET) | 79 | 94 |
| Tulisan sesudah respons (`session.rs:write_detached`): ambil koneksi + `BEGIN` | 145 | **16.510** |
| — `UPDATE tabSessions` / `SAVEPOINT` / `UPDATE tabUser` / `RELEASE` | 135 / 72 / 172 / 54 | 144 / 71 / 193 / 57 |
| — `COMMIT` | **14.069** | **16.948** |

Rps run berinstrumen: c = 1 360, c = 8 410. Log span NFR-4 run yang sama: request (6 query) median 2,1 ms (c = 1) dan
19,9 ms (c = 8); `after_response` (4 query) median 14,8 ms dan 32,8 ms.

### Ke mana waktu dan CPU pergi

- **`COMMIT` mendominasi.** Selama run c = 8, sampel `information_schema.processlist` (40 sampel, hanya baca)
  menunjukkan koneksi DB Karat hampir selalu berada di `COMMIT` (status `Updating status`/`Commit`: 282 dari ±520
  baris). Penghitung global MariaDB (`SHOW GLOBAL STATUS`, hanya baca) mencatat ±93–110 `Innodb_log_writes` per detik
  pada pool 8, 16, dan 32. Artinya satu flush redo log + fsync memakan ±9–10 ms di disk root (NVMe PNY CS1031, datadir
  volume docker `karat-oracle_db`, `innodb_flush_log_at_trx_commit = 1`). Banyaknya commit per flush (group commit)
  naik bersama jumlah koneksi yang sedang commit: ±4,0 (pool 8), ±7,8 (pool 16), ±14,7 (pool 32). Inilah sebab rps
  naik hampir linear dengan pool.
- **Request menunggu koneksi pool, bukan CPU.** Di c = 8, query pertama request (`validate_api_key_secret` query 1)
  menunggu ±17,9 ms untuk mendapat koneksi. Delapan koneksi pool hampir selalu dipegang tugas sesudah-respons yang
  menunggu `COMMIT`. Dengan hukum Little, setiap request memegang koneksi ±17–19 ms (±1,8 ms request + ±15–17 ms
  tulisan), sehingga pool 8 dibatasi ±420–470 rps. Hasil terukurnya 405–410.
- **Bukan antrean kunci baris `tabUser`.** Uji dua user serentak (`user_limited` dan `user_perm`, masing-masing c = 4)
  menghasilkan total 362 rps, sama dengan satu user. `UPDATE tabUser` median 0,19 ms (p99 6,3 ms di c = 8). InnoDB
  melepas kunci baris sebelum fsync, sehingga commit dari baris yang sama tetap bisa digabung.
- **CPU Karat per request ±1,5–2,2 ms** (oracle 6,4–8,5 ms). Saat T6 c = 8 Karat memakai ±0,7–0,9 core dari 8 thread.
  Oracle sebaliknya terikat CPU/GIL: 258 rps × 6,4 ms ≈ 1,65 core untuk 2 worker gunicorn, mendekati satu core per
  worker.
- **Profil sampel stack** (gdb sebagai induk karat seperti S17, `perf` tidak tersedia; 240 sampel selama T6 c = 8,
  169 sampel thread sibuk; nama fungsi dari simbol release, tanpa debuginfo). Angka inklusif:
  - `validate_auth` 20,7%, terdiri dari `validate_api_key_secret` 16,6% dan `get_user_info` di `validate_ip_address`
    3,6%;
  - rincian `validate_api_key_secret`: query 1 lewat `karat_db::qb::select` 7,7% (termasuk ambil koneksi dan awal
    transaksi request, yang juga terjadi tanpa token), query `__Auth` 3,0%, query 3 `first_str` 2,4%, `set_user` →
    `get_user_info` 1,8%;
  - Fernet (`fernet_decrypt`): 0 sampel (< 0,6%; terukur 6,5 µs dari ±1,6 ms);
  - tulisan sesudah respons `write_detached` 17,2% (enam statement sama dengan upstream);
  - handler list `document_list` 26,6%;
  - frame teratas `__libc_send` 18,9% dan `writev` 8,9% (syscall per round trip DB/Redis/HTTP).
- Tidak ada `WARN`/`ERROR` (konflik 1020, `SAVEPOINT ... does not exist`) di ±150.000 request token selama seluruh run
  (pool 8–32, satu dan dua user, c = 1 dan 8). Temuan lensa D review G3 (login serentak) tidak muncul di jalur T6.

## Putusan (K-G3-9)

**Tidak ada hotspot ≥ 15% CPU per request yang bisa diperbaiki tanpa mengubah perilaku. B12 berhenti.**

1. Dekripsi Fernet (`crypto.rs:get_decrypted_password` → `fernet_decrypt`), yang semula dicurigai di G3, hanya 6,5 µs
   (< 0,6% sampel). Cache hasil dekripsi tidak berguna.
2. Bagian `validate_api_key_secret` yang bisa dibuang secara teknis (query `__Auth`, query 3, dan dua `get_user_info`)
   berjumlah ±10,8% sampel, di bawah 15%. Ada dua cara membuangnya:
   - cache rahasia API (`api_key` → user, rahasia): upstream membaca DB setiap request, sehingga perubahan `api_key`,
     `api_secret`, atau `enabled` lewat jalur apa pun langsung berlaku. Cache Karat yang hanya diinvalidasi jalur tulis
     Karat sendiri (M4: `generate_keys`; User `Unported`) tidak setara untuk perubahan di luar Karat (SQL langsung,
     pemulihan DB). Itu perubahan perilaku;
   - gabungan query dengan subquery: hanya menghemat round trip, tetapi mengubah semantik galat (galat `__Auth`
     menjadi `AuthenticationError`) dan perbandingan collation kolom-ke-kolom.
3. Bahkan bila ±10,8% itu hilang seluruhnya, **rps T6 hampir tidak berubah** (perkiraan +1–2%). Koneksi per request
   dipegang ±17–19 ms, ±0,25 ms di antaranya untuk query yang bisa dibuang. T6 terikat latensi `COMMIT` MariaDB × ukuran
   pool, bukan CPU Karat.
4. Tulisan per request (`UPDATE tabSessions`, `update_user_metadata` dalam savepoint, `COMMIT`) adalah perilaku
   upstream (`frappe/sessions.py:Session.update` lewat `frappe/app.py:sync_database` →
   `request.after_response.add(session.update)`; `frappe/sessions.py:update_user_metadata`) dan harus tetap ada agar
   jejak DB identik.

Karena tidak ada cache baru, syarat invalidasi K-G3-9 tidak berlaku. Jalur token tetap membaca `tabUser` dan `__Auth`
setiap request, sehingga rahasia yang diganti atau user yang dinonaktifkan langsung berlaku. Ini dijaga skenario
`auth/api_key_valid`, `auth/authorization_errors` (`user_disabled` → 401), dan `crates/karat-auth/tests/auth_db.rs`.

## Usulan untuk E-20 (Gate 2, S18)

T6 di bawah 3× bukan soal CPU Karat. Rasio ditentukan oleh lantai fsync MariaDB bersama (±9–10 ms per flush redo log
di host ini) dibagi jumlah koneksi yang bisa commit bersamaan. Oracle terikat GIL (CPU app 6,4 ms per request); Karat
terikat commit dengan pool 8 (K18). Pilihan untuk ORCH/user:

- **(a) Disarankan:** catat T6 sebagai titik terikat-DB di E-20, bersama T3. Kriteria 3× NFR-2 tetap untuk list
  baca-saja (T1, T2, T4, T5). Untuk T6, sasaran sementaranya ≥ 1,5× dengan p99 < oracle. Angka G3 dan B12: 1,54–1,57×,
  p99 27–29 ms vs 70 ms.
- **(b)** Laporkan pula T6 dengan pool 16 (2,96×) dan 32 (5,27×) sebagai angka pendamping. Ini menyimpang dari paritas
  pool K18. Oracle tidak bisa memanfaatkan pool lebih besar karena terikat GIL; jumlah thread gunicorn tetap 2 × 4.
- **(c) Tidak disarankan untuk M4:** menggabung tulisan `last_active` per user (coalescing) atau menulis tanpa
  menunggu `COMMIT`. Keduanya mengubah jejak DB (jumlah `UPDATE`/`COMMIT` berbeda dari oracle) dan butuh nomor DEV.
  Antrean tanpa tekanan balik juga bisa tumbuh tanpa batas.
- Angka T6 resmi diukur S18 di slot sepi, sama dengan titik lain. Sensitivitas terhadap fsync berarti hasilnya
  bergantung pada beban disk root (docker dan layanan produksi).

## Antarmuka nyata

Tidak ada antarmuka baru atau yang berubah. Jalur yang diprofil:

- `crates/karat-auth/src/authz.rs:{validate_auth, validate_api_key_secret, set_user}`
- `crates/karat-auth/src/crypto.rs:{get_decrypted_password, fernet_decrypt}`
- `crates/karat-auth/src/session.rs:{after_response_update, write_detached, update_user_metadata}`
- `crates/karat-http/src/lib.rs:spawn_after_response`
- `crates/karat-http/src/pipeline.rs:{run, respond, sync_database}`

## Cara uji dan mengulang

```bash
export PATH=$HOME/.cargo/bin:$PATH
KARAT_DB=karat_m4b12 KARAT_SITES_DIR=var/sites-karat_m4b12 scripts/karat-env.sh
CARGO_TARGET_DIR=/mnt/01DBBA1D2B3C1F60/karat-release cargo build --release --locked -p karat-cli
# T6 oracle vs Karat (kunci bersama diambil bench.sh); indikatif saat agen lain jalan
BENCH_BIN=<salinan binary> BENCH_DB=karat_m4b12 BENCH_PORT=18515 BENCH_STAMP=b12-$(date -u +%Y%m%dT%H%M%SZ) \
  BENCH_LOAD_MAX=16 scripts/bench.sh --points T6 --rounds 3 --duration 10s --no-idle
# Karat saja, pool lain
BENCH_POOL=16 BENCH_TSV_DIR=<scratch> ... scripts/bench.sh --points T6 --karat-only --no-idle
```

Pengukuran per tahap dibuat dengan cara berikut:

1. Salin `git archive HEAD crates Cargo.toml Cargo.lock rust-toolchain.toml clippy.toml deny.toml UPSTREAM.md` ke
   scratch.
2. Pasang event `tracing::info!(target: "b12", ..._us = ...)` di fungsi-fungsi di atas, lalu bangun ke target `/mnt`.
3. Jalankan `oha -c 1|8 -z 10s` dengan header `Authorization: token ktlimitedkey001:ktlimitedsec001`.
4. Ringkas field `b12` dari log JSON (median/p90/p99).

Profil stack: `pmp.sh` S17 (karat sebagai anak gdb karena `ptrace_scope = 1`), 240 sampel × `thread apply all bt`.
Tidak ada skenario baru, dan tidak ada skenario `isolation: reset` untuk jendela G4.

## Skenario

Tidak ada skenario yang ditambah atau diubah. Kesetaraan body T6 dijaga `scenarios/read/bench/points.yaml` (langkah
token, S17) dan cek md5 `bench.sh` (`body-check.tsv`: 430/430 byte, sama).

## Registri

- `docs/stubs.md`: tidak ada perubahan.
- `docs/deviations.md`: tidak ada perubahan atau nomor baru.
- E-20: usulan di atas untuk laporan Gate 2 (S18).

## Upstream map

Tidak ada port baru. Rujukan perilaku yang membuat tulisan per request wajib:

| Upstream | Karat |
| --- | --- |
| `frappe/app.py:sync_database` (`request.after_response.add(session.update)`) | `crates/karat-http/src/pipeline.rs:respond` → `crates/karat-http/src/lib.rs:spawn_after_response` |
| `frappe/sessions.py:Session.update` (threshold, `UPDATE tabSessions`, `commit(chain=True)`) | `crates/karat-auth/src/session.rs:{after_response_update, write_detached}` |
| `frappe/sessions.py:update_user_metadata` (`savepoint(frappe.QueryDeadlockError)`) | `crates/karat-auth/src/session.rs:{update_user_metadata, user_metadata_sql}` |
| `frappe/auth.py:validate_api_key_secret`, `frappe/utils/password.py:get_decrypted_password` | `crates/karat-auth/src/authz.rs:validate_api_key_secret`, `crates/karat-auth/src/crypto.rs:get_decrypted_password` |
| `frappe/auth.py:validate_ip_address` (`frappe.get_cached_doc("User", user)`) | `crates/karat-auth/src/authz.rs:validate_auth` (memakai `get_user_info` tanpa cache; kandidat B7 kecil, ±3,6% sampel, tidak dikerjakan) |

## Jumlah baris produksi

0 baris produksi Rust (batas K-G3-9 ±300). Instrumentasi hanya ada di salinan scratch dan tidak di-commit.

## Lingkungan dan pembersihan

- Proses: `karat serve` di 18515 (base, berinstrumen, dan di bawah gdb) dan `oha` dimatikan. bench.sh menghentikan
  karat-nya sendiri.
- Tidak ada sesi login di oracle. T6 memakai token, dan bench.sh tidak login untuk T6. Satu sesi `user_limited` di
  Karat pribadi (pembanding T4) sudah di-logout (200).
- Oracle: hanya GET T6 (c = 8, 3 × 10 dtk + pemanasan) lewat bench.sh dengan `oracle_lock_shared`. Efek tulisnya hanya
  `last_active`/`last_ip` `user_limited`, sama dengan request API key mana pun. Selebihnya hanya `SHOW GLOBAL STATUS`,
  `information_schema.processlist`/`innodb_trx`, dan `SHOW CREATE TABLE` (baca).
- DB `karat_m4b12` dan user DB `karat_m4b12`@`%` di-DROP (dicek: 0 user, 0 DB). `var/sites-karat_m4b12` dihapus, dan
  `flush_karat_redis karat_m4b12` menghapus 5 kunci.
- Scratch `/tmp/claude-1001/s/655688306844/scratchpad/m4-b12` (±398 MB di disk root) tidak bisa dihapus: `rm -rf`
  dan `rm` ditolak izin (classifier). Isinya salinan source, dua binary 60 MB, `gdb.out`, dan log run. **Perlu dihapus
  ORCH.**
- **Target release bersama `/mnt/01DBBA1D2B3C1F60/karat-release`:**
  - Masalah: hash unit crate workspace tidak bergantung pada path source (dep-info memakai path relatif). Akibatnya
    build berinstrumen dari salinan scratch menimpa artefak `karat-auth`, `karat-http`, dan `karat-cli` milik tree
    utama, dan build tree utama berikutnya menganggap artefak itu segar (`Finished` 0,27 dtk, `release/karat` masih
    memuat string `b12_api_key`).
  - Perbaikan: mtime empat berkas yang diinstrumen di tree utama di-`touch` (isi tidak berubah: `authz.rs`,
    `crypto.rs`, `session.rs`, `pipeline.rs`), lalu dibangun ulang. `release/karat` kini sha256 `b864aceb…`, sama dengan
    binary yang diukur, dan tanpa string `b12_`.
  - Untuk agen berikutnya: salinan berinstrumen harus memakai `CARGO_TARGET_DIR` sendiri, bukan target release
    bersama.
- `target/bench/b12-20261212T153707Z/` (data mentah bench, gitignored) dibiarkan seperti stempel G3.
- Disk: saat mulai `/` sisa 9,2 GB dan `/home` 75 GB; saat selesai `/` sisa 9,0 GB (di atas batas lapor 8 GB) dan
  `/home` 76 GB.
