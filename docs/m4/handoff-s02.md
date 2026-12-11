# Serah terima M4 tahap S2 (gelombang 1)

S2 mengerjakan fixture v4 (U1), pemulihan berkas site (H3), kunci oracle bersama dan jendela eksklusif (M4-D21 a),
uji kering fixture v4 (F-06), dan prosedur jendela G1. Acuan: [plan.md](plan.md) bagian 3.2 S2, M4-D4 (a), M4-D21
(a), dan [acceptance.md](acceptance.md) 5.5. Isi fixture per DocType ada di `docs/difftest.md` bagian "Data fixture
(snapshot v4)". **Snapshot v4, `fixtures/files.tar`, `fixtures/files-v4.sha256`, dan rekaman boot belum ada di
repo.** Semuanya dibuat agen gerbang G1 dengan prosedur di bagian 4. Sampai saat itu `fixtures/snapshot.sql.gz` tetap
v3 dan oracle hidup tetap image v3.

## 1. Commit

| Commit | Isi |
| --- | --- |
| `3987c01` | `oracle_lock_shared`, `oracle_lock_release`, `oracle_window_begin`/`oracle_window_end`, `oracle_window_token`, `inside_oracle_window` di `scripts/harness.sh`; uji dua proses `crates/karat-difftest/tests/fsrestore_lock.rs` |
| `99891bc` | `crates/karat-difftest/src/fsrestore.rs` (`reset_files`, `manifest`, `check_tar`, `oracle_lock_path`, `inside_oracle_window`), baris `mod` di `lib.rs`, uji `tests/fsrestore_local.rs` |
| `6fab381` | H3 di skrip: `restore_oracle` -> `reset_oracle_files`, `reset_karat_files`, `files_manifest`, `verify_files`, `check_files_tar`; `karat-env.sh` langkah 5; `snapshot.sh` menulis `files.tar` deterministik dan `files-v4.sha256` (`SNAPSHOT_DB`/`SNAPSHOT_SITE_DIR`/`SNAPSHOT_OUT` untuk uji kering) |
| `444fa1b` | Fixture v4 di app `karat_fixtures`: modul `Karat Fixtures V4` (21 DocType), Sidebar standar `KT Sidebar`, `seed.py:seed_v4`, patch `karat_fixtures.patches.seed_v4`, `setup.after_install` |
| `510a78b` | `fixtures/verify-v4.sql`: 49 cek v1-v3 + 43 cek v4 + `JUMLAH BEDA` (pesan commit menyebut "51 cek" untuk bagian v4; yang benar 43) |
| `3cd8cea` | `docs/difftest.md` bagian "Data fixture (snapshot v4)" |
| `b19e2bb` | `restore_oracle`: `kill_idle_trx` sebelum `DROP DATABASE` dan `lock_wait_timeout = ORACLE_DROP_WAIT` (catatan S1 di handoff-s01.md) |
| (commit ini) | `docs/m4/handoff-s02.md` |

## 2. Antarmuka nyata

### 2.1 `scripts/harness.sh` (di-`source` dari root repo)

| Fungsi | Perilaku |
| --- | --- |
| `oracle_lock_shared` | `flock -s` pada `/tmp/karat-oracle.lock` (`KARAT_ORACLE_LOCK` menimpa path, hanya untuk uji). Menunggu jendela aktif paling lama `ORACLE_LOCK_WAIT` detik (bawaan 600), atau gagal cepat dengan pesan "jendela oracle aktif" bila `ORACLE_LOCK_WAIT=0`. Tidak mengambil kunci bila shell membawa token jendela aktif. Idempoten per shell |
| `oracle_lock_release` | Lepas kunci bersama shell ini |
| `oracle_window_begin [LABEL]` | Penahan `setsid` mengambil `flock -x` (tunggu paling lama `ORACLE_WINDOW_WAIT`, bawaan 600 detik, lalu gagal) dan menulis `/tmp/karat-oracle.lock.window` (`pid`, `token`, `label`, `since`). Token diekspor ke `KARAT_ORACLE_WINDOW` dan dicetak sebagai baris `export KARAT_ORACLE_WINDOW=…` untuk shell berikutnya. Penahan bertahan setelah shell keluar dan melepas sendiri setelah `ORACLE_WINDOW_MAX` detik (bawaan 14400) |
| `oracle_window_end` | Tutup jendela yang tokennya dibawa shell ini. Menolak bila token tidak cocok |
| `oracle_window_token`, `inside_oracle_window` | Token jendela aktif; benar bila `KARAT_ORACLE_WINDOW` cocok dan penahannya hidup |
| `restore_oracle` | `kill_idle_trx`, lalu `DROP`/`CREATE DATABASE` dengan `lock_wait_timeout = ORACLE_DROP_WAIT` (bawaan 300), lalu pulihkan `fixtures/snapshot.sql.gz`, `reset_oracle_files`, dan `flush_oracle_cache`. Di luar jendela tetap jalan, tetapi mencetak PERINGATAN (M4-D4 a) |
| `kill_idle_trx DB` | `KILL` koneksi ke `DB` yang `Sleep` dengan transaksi InnoDB terbuka (koneksi bocor yang menahan MDL) |
| `reset_oracle_files` | `docker compose exec -u frappe backend`: kosongkan `public/files` dan `private/files` site `oracle.localhost`, lalu ekstrak `FILES_TAR` bila ada. Hanya di jendela |
| `reset_karat_files SITES_DIR [SITE]` | Sama untuk direktori site lokal (bawaan site `karat.localhost`); menolak direktori tanpa `site_config.json` |
| `files_manifest oracle\|DIR_SITE` | Daftar `sha256sum` berkas site (path relatif, urut `LC_ALL=C`, tanpa `.temp-*`) |
| `verify_files oracle\|DIR_SITE` | Manifest = `FILES_SHA`. Tanpa `FILES_SHA`, site wajib tanpa berkas |
| `check_files_tar TAR` | Anggota tar hanya berkas biasa atau direktori di bawah `public/files`/`private/files`, tanpa `..` |

Env: `FILES_TAR=${KARAT_FILES_TAR:-fixtures/files.tar}`, `FILES_SHA=${KARAT_FILES_SHA:-fixtures/files-v4.sha256}`.
Tanpa tar, semua pemulihan hanya mengosongkan kedua direktori (keadaan v3).

### 2.2 Skrip lain

- `scripts/snapshot.sh`: menulis `snapshot.sql.gz`, `files.tar`, dan `files-v4.sha256` ke `SNAPSHOT_OUT` (bawaan
  `fixtures`, wajib `FORCE=1` bila sudah ada). Tar dicek ulang terhadap manifest sebelum dipindah. `SNAPSHOT_DB` dan
  `SNAPSHOT_SITE_DIR` dipakai untuk uji kering tanpa oracle hidup.
- `scripts/karat-env.sh` langkah 5: berkas site Karat dipulihkan bersama DB (`reset_karat_files`, lalu
  `verify_files` bila `FILES_SHA` ada).

### 2.3 Rust (`crates/karat-difftest/src/fsrestore.rs`)

- `reset_files(side: &FsSide, site_dir: &Path, tar: Option<&Path>) -> Result<FsReset, String>`;
  `FsSide::{Local, OracleCompose { project }}`; `FsReset { files, members }`. Skripnya sama dengan
  `harness.sh` (`RESET_SCRIPT`, `MANIFEST_SCRIPT`). Batas waktu `FS_TIMEOUT` 120 detik.
- `manifest(side, site_dir) -> Result<String, String>`, `check_tar(tar) -> Result<usize, String>`,
  `check_member_name(name)`.
- `oracle_lock_path() -> PathBuf` dan `inside_oracle_window() -> bool`: padanan Rust untuk pemanggil
  `File::lock_shared` (M4-D21 a, S3).
- Konstanta: `ORACLE_SITES_DIR`, `ORACLE_LOCK_DEFAULT`, `FILE_DIRS`.
- Pemanggil `isolation: reset` di runner (`runner.rs: reset_side`) adalah milik S3.

### 2.4 Fixture (`oracle/apps/karat_fixtures/karat_fixtures/`)

- `seed.py:seed_v4()` memanggil, berurutan: `seed_v4_users`, `seed_v4_docs`, `seed_v4_files`,
  `seed_v4_naming_rules`, `seed_v4_desk_items`, `seed_v4_navigation`, `seed_v4_layers` (memanggil
  `build_desk_view_caches` sebelum `set_user(user_perm2)`), `seed_v4_misc`, `fix_v4_side_rows`, `fix_v4_children`,
  commit, lalu `frappe.clear_cache()`. Fungsi ini idempoten terhadap DB v3 dan dijalankan sekali oleh patch.
- `patches/seed_v4.py:execute` (`bench migrate`, `post_model_sync`) dan `setup.py:after_install` (site baru, sesudah
  `seed_v2`/`seed_v3`).
- DocType: `karat_fixtures_v4/doctype/*` (21 DocType, controller `pass`). Sidebar: `karat_fixtures/sidebar/kt_sidebar`.

### 2.5 `fixtures/verify-v4.sql`

```sh
bash -c 'source scripts/harness.sh; _mariadb_root -N -B "$(oracle_db_name)" <fixtures/verify-v4.sql' \
  | awk -F'\t' '$4 != "ok"'      # kosong, kecuali tidak ada baris BEDA
# baris terakhir: JUMLAH BEDA<TAB>0<TAB>0<TAB>ok
mariadb -h127.0.0.1 -P3320 -uroot -pkarat-oracle -N -B <db Karat> <fixtures/verify-v4.sql   # DB Karat dari snapshot v4
```

Bagian v1-v3 memakai harapan yang sama dengan `verify-v3.sql`. Bagian v4 memakai sidik MD5 dari uji kering. Terhadap
DB v3 skrip ini **gagal dengan galat SQL** (tabel v4 tidak ada); itu wajar sampai G1.

## 3. Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test -p karat-difftest --test fsrestore_local --test fsrestore_lock   # 2 + 3 lulus
cargo test -p karat-difftest --lib fsrestore                                 # 4 lulus: nama anggota tar, baris tar -tv, token, docker tiruan
# Sisi Karat dengan hasil uji kering (tar dan daftar sha dari scratch, DB pribadi):
KARAT_FILES_TAR=<dir>/files.tar KARAT_FILES_SHA=<dir>/files-v4.sha256 \
  KARAT_DB=karat_m4s02 KARAT_SITES_DIR=var/sites-karat_m4s02 scripts/karat-env.sh
KARAT_FILES_SHA=<dir>/files-v4.sha256 \
  bash -c 'source scripts/harness.sh; verify_files var/sites-karat_m4s02/karat.localhost'
```

Uji yang sudah dijalankan S2 (11 Desember 2026):

- `fsrestore_local`: kosongkan lalu ekstrak; menolak direktori bukan site, anggota tar di luar `public/files` dan
  `private/files`, dan symlink, sebelum apa pun dihapus. `..` dan path absolut diuji di
  `fsrestore::tests::nama_anggota_tar`.
- `fsrestore_lock`: jendela menahan kunci bersama dan sebaliknya (dua proses), `ORACLE_LOCK_WAIT=0` gagal cepat
  dengan "jendela oracle aktif", penahan berumur terbatas.
- Sisi Karat dengan tar uji kering: 6 berkas dipulihkan dan `verify_files` OK. Uji negatif (berkas e2e liar,
  `.temp-abc`, berkas yang diubah): `verify_files` GAGAL, `reset_karat_files` memulihkan, lalu `verify_files` OK.
- `kill_idle_trx` di DB pribadi: `DROP DATABASE` tertahan sesi bertransaksi (ERROR 1205 dengan `lock_wait_timeout`
  3), dan berhasil sesudah `kill_idle_trx`.

## 4. Prosedur jendela G1 (agen gerbang)

Target 45-60 menit, ditambah `ci.sh full`. **Batal bila lewat 2 jam** sejak langkah 1, atau bila `verify-v4` ≠ 0
tidak bisa diperbaiki tanpa mengubah fixture. Jalan kembali ada di 4.3. Port G1 adalah 18510 dan DB-nya `karat_m4g1`
(plan bagian 5). Scheduler oracle tetap mati sepanjang jendela.

Setiap panggilan shell agen adalah shell baru. Simpan token jendela di berkas, lalu awali setiap perintah dengan:

```sh
cd /home/erpnext/karat && export PATH=$HOME/.cargo/bin:$PATH
G1=<scratch>/g1 && mkdir -p "$G1"
source scripts/harness.sh            # mengekspor ORACLE_IMAGE=karat-oracle:v16.63.1 untuk docker compose
[ -f "$G1/window.env" ] && . "$G1/window.env"
DC=(docker compose -f oracle/compose.yaml -p karat-oracle)
```

### 4.1 Langkah

0. **Prasyarat**:
   - Semua agen gelombang 1 sudah selesai, dan `git status --short` bersih (`git log` memuat `444fa1b`, `510a78b`,
     `b19e2bb`).
   - `df -h /` ≥ 8 GB. `oracle/local.env` memuat `ORACLE_BUILD_DIR` di `/mnt`.
   - `docker image inspect karat-oracle-base:v16.63.1` ada, jadi base tidak dibangun ulang.
   - Catat jam mulai.
1. **Buka jendela**:
   `oracle_window_begin G1-fixture-v4 | grep '^export ' >"$G1/window.env"`, lalu `cat /tmp/karat-oracle.lock.window`
   (label `G1-fixture-v4`). Bila kunci bersama agen lain masih dipegang, perintah ini menunggu paling lama 10
   menit lalu gagal; cari pemegangnya dengan `fuser /tmp/karat-oracle.lock`.
2. **Simpan v3**:
   - `docker tag karat-oracle:v16.63.1 karat-oracle:v16.63.1-v3`, lalu catat
     `docker image inspect -f '{{.Id}} {{index .Config.Labels "karat.fixture-hash"}}' karat-oracle:v16.63.1-v3`.
   - `cp fixtures/snapshot.sql.gz "$G1/snapshot-v3.sql.gz"` (salinan v3 juga ada di `git show HEAD:…`).
3. **Pemulihan awal (v3)**:
   - Antrean kosong lebih dulu:
     `"${DC[@]}" exec -T backend bench --site oracle.localhost show-pending-jobs` (tidak ada job).
   - `restore_oracle`. Keluaran yang diharapkan: `berkas oracle dipulihkan: 0 berkas (tanpa fixtures/files.tar)`.
     Isi DB agen dan berkas sisa E2E ikut hilang.
   - Garis dasar: `_mariadb_root -N -B "$(oracle_db_name)" <fixtures/verify-v3.sql | tail -1` memberi
     `JUMLAH BEDA	0	0	ok`.
4. **Rebuild lapis fixture**: `DOCKER_BUILDKIT=0 oracle/build.sh` (sekitar 1-2 menit).
   - Hanya lapis fixture yang dibangun, karena base sudah ada. Label `karat.fixture-hash` baru menimpa tag
     `karat-oracle:v16.63.1`.
   - Di akhir, `build.sh` selalu menjalankan `docker builder prune -af`.
5. **Nyalakan ulang dengan image baru**: `make oracle-up` (`oracle/up.sh`).
   - Compose membuat ulang backend, queue, scheduler, websocket, dan frontend dengan image baru. DB, Redis, dan
     volume sites tetap.
   - `.karat-ready` sudah ada, jadi tidak ada `new-site`, dan `scripts/snapshot.sh` tanpa `FORCE` hanya mencetak
     "sudah ada".
   - Periksa `"${DC[@]}" ps` (image baru) dan `curl -s -H 'Host: oracle.localhost' 127.0.0.1:8020/api/method/ping`.
6. **Migrate**: `"${DC[@]}" exec -T backend bench --site oracle.localhost migrate 2>&1 | tee "$G1/migrate.log"`.
   - Uji kering: sekitar 20 detik, patch `seed_v4` sekitar 3,5 detik, tanpa traceback.
   - Sesudahnya `"${DC[@]}" exec -T backend bench --site oracle.localhost scheduler status` harus tetap
     *disabled*.
7. **Tunggu antrean kosong**: ulangi `show-pending-jobs` sampai kosong (worker container queue menjalankannya).
   - Uji kering mencatat 3 job: 2 `frappe.core.doctype.user.user.create_contact` (user_perm2, user_nosettings) dan
     `frappe.search.website_search.build_index_for_all_routes`.
   - Lalu periksa Error Log baru:
     ``_mariadb_root -N "$(oracle_db_name)" -e "SELECT COUNT(*) FROM `tabError Log` WHERE creation >= '<jam mulai>'"``
     harus = 0.
8. **Verifikasi**: `_mariadb_root -N -B "$(oracle_db_name)" <fixtures/verify-v4.sql | tee "$G1/verify-v4.tsv"`.
   Baris terakhir harus `JUMLAH BEDA	0	0	ok`. Bila ada baris BEDA, lihat 4.2. Sampai snapshot selesai:
   - **jangan** membuka Desk di browser;
   - **jangan** login sebagai `user_nosettings` (`/desk` pertamanya menulis Notification Settings, M4-D4 g);
   - **jangan** membuka workspace ber-chart (`KT Workspace Charts`, System, Users, Website), karena menulis
     Dashboard Settings (M4-D4 b).
9. **Snapshot v4**: `FORCE=1 scripts/snapshot.sh`.
   - Keluaran yang diharapkan: `fixtures/snapshot.sql.gz (_3e181f3821d6dfc2, ±344K), fixtures/files.tar
     (oracle:…, 6 berkas, sha256 c972d3312c392185)`.
   - Tar deterministik, jadi sha256 `files.tar` harus sama persis dengan uji kering:
     `c972d3312c392185b7abf2b9eab05056b924954c36a7f656ae60cb11fc4ff6ef`.
   - `fixtures/files-v4.sha256` harus berisi 6 baris berikut:

     ```text
     46d1d682a1824b58f1a9bfdf4b30d31694b3603a456bf4b97a2d9564516df832  private/files/kt4-admin-only.txt
     82316ec274d27f0af4a09abe0c1ba63c31098e61ad4917457543db2375a27ba7  private/files/kt4-limited.txt
     2f02944384fbecd3cb427f5ae60e9ab91925fc85bf3fc1636d7530c5091a00bd  private/files/kt4-private.txt
     d70b2e0521da10760985c60465183c3605dc2cea667f64deeafccf279fcfae5a  private/files/kt4-restricted.txt
     2aa4fa20701cdd6d8d56046069001186b5267e3ee7d0ef618ad2f4a683723e11  public/files/kt4-pixel.png
     216b892bcadb7673e04ece97de3a6f034cda0e53ed6e97dc74755b77434f442c  public/files/kt4-public.txt
     ```

   - Lalu `verify_files oracle` harus OK.
   - Uji pemulihan sekali: `restore_oracle`, verify-v4 = 0, dan `verify_files oracle` OK. Ini membuktikan snapshot dan
     tar berpasangan.
10. **DB dan site Karat G1**: `FORCE=1 KARAT_DB=karat_m4g1 KARAT_SITES_DIR=var/sites-karat_m4g1 scripts/karat-env.sh`.
    - `var/apps` disalin ulang otomatis, karena label `karat.fixture-hash` container berubah.
    - Keluaran memuat `6 berkas (fixtures/files.tar)`.
    - `mariadb -h127.0.0.1 -P3320 -uroot -pkarat-oracle -N -B karat_m4g1 <fixtures/verify-v4.sql | tail -1` harus 0.
11. **Rekam ulang boot dan korpus Desk** (hanya membaca, tetapi login; jalankan sesudah snapshot):
    - `scripts/record-boot.sh` -> `crates/karat-desk/data/boot-administrator.json`. Guard S-BOOT-01 berubah.
      Rekaman uji kering punya guard lain, karena noise migrate (workspace Flow dibuat ulang setiap migrate), jadi
      tidak bisa disalin.
    - `scripts/record-page-desktop.sh` -> `crates/karat-desk/tests/data/desktop_page_jinja.json`.
    - `scripts/record-nav-corpus.sh` -> `crates/karat-desk/tests/data/{perm_deskviews,desktop_page}_<user>.json`
      (catatan S5a).
    - Lalu `cargo build -p karat-cli` (berkas boot di-`include_str!`), `cargo test -p karat-desk --lib misc::desk_page`,
      dan `KARAT_TEST_SITES=$PWD/var/sites-karat_m4g1 cargo test -p karat-desk --test nav_db`.
12. **Matrix dan `gen`**:
    - Tambahkan 21 DocType baru ke daftar `doctypes:` di `crates/karat-difftest/matrix/read-meta.yaml`, urut code
      point (`LC_ALL=C sort`), lalu ubah komentar "snapshot v3" menjadi "v4". Daftarnya: `KT Attach`, `KT Attach
      Public`, `KT Attach Row`, `KT Json Name`, `KT Link V4`, `KT Link V4 Row`, `KT Owned Export`, `KT Read Only`, `KT
      Restricted`, `KT Rule Col`, `KT Rule Comma`, `KT Rule Err`, `KT Rule V4`, `KT Search Parent`, `KT Search Row`,
      `KT Single V4`, `KT Sub Hash`, `KT Sub NoSubmit`, `KT Time Parent`, `KT Time Row`, `KT V4 Misc`.
    - Cek: `SELECT name FROM tabDocType` di `karat_m4g1` = 376 baris (v3: 355). `groups.links` tidak berubah, karena
      `SELECT DISTINCT parent FROM tabDocType Link` sama dengan v3. DocType baru tanpa template HTML, jadi
      `listdir_order` juga tetap.
    - Jalankan `cargo run -q -p karat-difftest -- gen`, lalu `gen --check`, lalu
      `scripts/difftest.sh --self-check --only read/meta/ --repeat 2`.
13. **Daftar tolak counter** (M4-D21 d):
    `cargo run -q -p karat-difftest -- counter-doctypes --db mysql://root:karat-oracle@127.0.0.1:3320/karat_m4g1`,
    lalu `--check`. Hasil uji kering (19 DocType) hanya menambah 4 baris:

    ```text
    KT Rule Col	Document Naming Rule `kt4-dnr-upper`
    KT Rule Comma	Document Naming Rule `kt4-dnr-comma`
    KT Rule Err	Document Naming Rule `kt4-dnr-err`
    KT Rule V4	Document Naming Rule `kt4-dnr-json`; Document Naming Rule `kt4-dnr-repr`; Document Naming Rule `kt4-dnr-table`; Document Naming Rule `kt4-dnr-when`
    ```

14. **Data E2E**: `(cd e2e && npm run gen-data)` dengan `KARAT_ORACLE_WINDOW` terekspor (catatan S4), lalu periksa
    diff `e2e/tests/data/**` (`limited-can-read.json` bertambah DocType v4 yang terbaca KT User).
15. **Website**: `DIFFTEST_DB=karat_m4g1 DIFFTEST_SITES_DIR=var/sites-karat_m4g1 DIFFTEST_PORT=18510 scripts/difftest.sh
    --only www/`. Pemulihannya bawaan `all`, yang sah di jendela. Kegagalan karena v4 (route `me` ber-Website Route
    Meta, `time_zone` user) dicatat sebagai baris `G1 crates/karat-desk/src/www/**` (F-23).
16. **CI**: `scripts/ci.sh full` (`KARAT_MILESTONE` bawaan M3).
    - `ci.sh` memakai jendela yang sudah dibuka (token di env) dan tidak membuka jendela baru.
    - Tahap `oracle` menjalankan `make oracle-up` tanpa membangun ulang (label cocok).
    - `finalize_oracle` memilih `verify-v4.sql` (`sort -V`) dan `files-v4.sha256`.
    - Harus lulus. Periksa juga `Max_used_connections` < 120 (M4-D5).
17. **Langkah akhir M4-D4 (a)** (bila oracle dipakai lagi sesudah `ci.sh`): `scripts/ci.sh oracle-final`. Isinya
    `restore_oracle` dan pemulihan berkas, verify-v4 = 0, counter sama dengan DB pristine dari snapshot yang sama, dan
    `verify_files oracle`.
18. **Dokumen**:
    - `docs/difftest.md` bagian v4: ganti kalimat "`fixtures/snapshot.sql.gz` tetap v3 sampai jendela G1" dengan
      status snapshot v4.
    - Baris fixture di `CLAUDE.md`: DocType v4, `user_perm2`/`user_nosettings` beserta aturan pakainya, dan
      `verify-v4.sql`.
19. **Tutup jendela** sesudah langkah 17 lulus: `oracle_window_end`, lalu `rm "$G1/window.env"`.
20. **Commit**: satu commit `scripts/commit-own.sh -s G1`. Isinya:
    - `fixtures/snapshot.sql.gz`, `fixtures/files.tar`, `fixtures/files-v4.sha256`;
    - `crates/karat-desk/data/boot-administrator.json`, `crates/karat-desk/tests/data/**`;
    - `crates/karat-difftest/matrix/read-meta.yaml`, `scenarios/read/meta/**`,
      `crates/karat-difftest/data/counter-doctypes.txt`;
    - `e2e/tests/data/**`, `docs/difftest.md`, `CLAUDE.md`.

    Lalu umumkan:
    `FORCE=1 KARAT_DB=<db> KARAT_SITES_DIR=var/sites-<db> scripts/karat-env.sh` (DB dan berkas site v4).
21. **Bersih-bersih**: `docker rmi karat-oracle:v16.63.1-v3` sesudah review G1 tidak lagi butuh jalan kembali
    (lapisan uniknya kecil, base dipakai bersama). Lalu `DROP DATABASE karat_m4g1` (atau biarkan sesuai kebijakan
    gerbang).

### 4.2 Bila verify-v4 berbeda

| Baris BEDA | Sebab yang mungkin | Tindakan |
| --- | --- | --- |
| `v4 Contact user baru` | Job `create_contact` belum selesai | Tunggu `show-pending-jobs` kosong, ulangi langkah 8 |
| Cek `v1 …`, `v2 …`, `v3 …` | Data lama tersentuh. Tidak terjadi di uji kering, jadi kemungkinan besar oracle tidak dipulihkan di langkah 3 | Batal (4.3), atau ulangi dari langkah 3 bila masih < 2 jam |
| Sidik v4 (meta, DocField, layer, child, efek samping) | Perbedaan lingkungan oracle hidup dari container uji kering | Bandingkan isi tabel dengan `git show 510a78b` (ekspresi cek). Sidik tidak boleh diubah agar cocok tanpa alasan; bila perbedaannya runtime yang sah, catat sebagai temuan G1 dan putuskan bersama ORCH |
| `/desk` 500 `Dock … not found` sesudah migrate | Cache Redis lama (seed sudah memanggil `frappe.clear_cache`) | `"${DC[@]}" exec -T backend bench --site oracle.localhost clear-cache` |
| `restore_oracle` berhenti dengan ERROR 1205 | MDL dari koneksi aktif yang bukan `Sleep` | Periksa `SHOW PROCESSLIST`. Di jendela, `"${DC[@]}" restart backend queue`, lalu ulangi |

### 4.3 Jalan kembali ke v3

Lakukan bila batal sebelum commit G1. **Jangan** memakai `make oracle-up`/`oracle/up.sh`: `build.sh` menghitung hash
tree (v4) dan akan membangun ulang lapis v4.

1. `docker tag karat-oracle:v16.63.1-v3 karat-oracle:v16.63.1`, lalu
   `ORACLE_IMAGE=karat-oracle:v16.63.1 "${DC[@]}" up -d`. Container dibuat ulang dengan image v3; periksa id image di
   `"${DC[@]}" ps`.
2. Bila langkah 9 sudah jalan:
   `git show HEAD:fixtures/snapshot.sql.gz >fixtures/snapshot.sql.gz && rm -f fixtures/files.tar fixtures/files-v4.sha256`.
   Bila ragu, `cp "$G1/snapshot-v3.sql.gz" fixtures/snapshot.sql.gz`.
3. `restore_oracle`. Keluaran: `0 berkas (tanpa fixtures/files.tar)`. Snapshot v3 cocok dengan image v3, jadi
   **tanpa** migrate (Patch Log v3 tidak memuat `seed_v4`).
4. Verifikasi manual, karena `ci.sh` akan memilih `verify-v4.sql`:
   - `_mariadb_root -N -B "$(oracle_db_name)" <fixtures/verify-v3.sql | tail -1` = 0.
   - Counter:
     `ensure_pristine_db karat_pristine; cargo run -q -p karat-difftest -- counters --oracle-db
     mysql://root:karat-oracle@127.0.0.1:3320/karat_pristine --out "$G1/c.tsv"`, lalu jalankan lagi dengan DB
     oracle dan `--compare "$G1/c.tsv"`.
   - `verify_files oracle`: tanpa `files-v4.sha256`, site wajib kosong.
5. Kembalikan berkas lain yang sudah diubah G1 ke HEAD, hanya path G1 dari daftar langkah 20 (`git diff --stat`
   dulu).
6. `oracle_window_end`. Image v4 yang tidak bertag dihapus dengan `docker rmi <id>`.
7. Laporkan ke ORCH. Dalam keadaan ini tree berisi fixture v4 dan `verify-v4.sql`, sedangkan oracle v3:
   - `ci.sh full` dan `make oracle-up` **tidak boleh** dijalankan sampai jendela diulang, karena tahap `oracle` akan
     membangun lapis v4 tanpa migrate dan `finalize_oracle` gagal di verify-v4.
   - Perbaikan fixture dikerjakan pemilik `oracle/apps/karat_fixtures` (S2 atau `G1-fix`) dengan uji kering ulang
     (4.4).

### 4.4 Mengulang uji kering (bila fixture diubah)

Pola yang dipakai S2 (`scripts/roundtrip.sh`, tanpa menyentuh oracle hidup):

1. **Image kandidat**:
   `DOCKER_BUILDKIT=0 docker build --network host --build-arg BASE_IMAGE=karat-oracle-base:v16.63.1 --label
   karat.fixture-hash=<penanda> -t karat-oracle:v16.63.1-fx4rc -f oracle/Containerfile oracle`.
2. **DB salinan v3**: `CREATE DATABASE karat_m4s02_fx`, lalu `gunzip -c fixtures/snapshot.sql.gz | mariadb … karat_m4s02_fx`.
3. **Redis sementara**: `docker run -d --rm --name karat-m4-<tahap>-<pid>-redis --network host redis:7.2` dengan
   port bebas.
4. **Container sementara**: `docker run -d --rm --name karat-m4-<tahap>-<pid> --network host -v <dir>/sites:…/sites
   --entrypoint bash <image> -c '<tunggu berkas penjaga>'`.
   - `<dir>/sites` berisi `apps.txt` (`frappe`, `karat_fixtures`) dan `common_site_config.json` (`db_host`
     127.0.0.1, `db_port` 3320, ketiga `redis_*` ke Redis sementara).
   - `oracle.localhost/site_config.json` berisi `db_name` `karat_m4s02_fx`, `db_user` root, `encryption_key` tetap,
     dan `developer_mode` 0.
   - Kedua container berhenti sendiri saat berkas penjaga dihapus (`--rm`).
5. **Migrate dan job**: `docker exec <container> bench --site oracle.localhost migrate`, lalu
   `bench --site oracle.localhost worker --burst`.
6. **Verifikasi dan snapshot**: verify-v4 terhadap `karat_m4s02_fx`, lalu
   `SNAPSHOT_DB=karat_m4s02_fx SNAPSHOT_SITE_DIR=<dir>/sites/oracle.localhost SNAPSHOT_OUT=<scratch> scripts/snapshot.sh`.
7. **Rekam boot**: salinan `record-boot.sh` dengan `OUT` ke scratch, terhadap gunicorn sementara
   (`bench serve --port 184NN`).

## 5. Hasil uji kering (11 Desember 2026)

Image kandidat `karat-oracle:v16.63.1-fx4rc` dibangun dari `oracle/Containerfile` di atas base hidup, tanpa
mengganti tag oracle. Container `--rm` `karat-m4-s02-<pid>` dan Redis sementara memakai `--network host`, DB
`karat_m4s02_fx` dipulihkan dari snapshot v3, dan `bench migrate` dijalankan dua kali secara independen.

| | Run 2 | Run 3 (resmi, container `karat-m4-s02-1251891`) |
| --- | --- | --- |
| `bench migrate` | rc 0, sekitar 20 detik | rc 0, 18 detik (patch `seed_v4` 3,47 detik) |
| Job sesudah migrate | 3 OK (2 `create_contact`, `build_index_for_all_routes`), 0 Error Log | 3 OK, antrean kosong |
| `verify-v4.sql` | `JUMLAH BEDA 0` (sidik v4 diambil dari run ini) | `JUMLAH BEDA 0` (determinisme independen) |
| Snapshot ke scratch | `files.tar` sha256 `c972d331…` | `snapshot.sql.gz` 344K; `files.tar` identik byte dengan run 2; 6 berkas |
| Rekam boot ke scratch | guard `1818be…` | Administrator 16 key, guard `a0f87efd…` (beda dari run 2 karena noise migrate) |
| `/desk` | 200 untuk Administrator, `user_limited`, `user_perm`, `user_perm2`. Sidebar `user_perm2` memuat relabel "Submittable Saya". KT Restricted tidak terbaca `user_limited`/`user_perm2`. `/desk` pertama `user_nosettings` membuat Notification Settings + 4 child (sesuai rancangan) | 200 untuk Administrator, `user_limited`, `user_perm`, `user_perm2` tanpa `clear-cache` manual |

Pemeriksaan tambahan:

- Bagian v1-v3 `verify-v4.sql` (dijalankan terpisah) lulus di `karat_pristine` (v3), di DB oracle hidup (baca saja),
  dan di `karat_m4s02_fx`.
- Bolak-balik Karat: snapshot run 3 dipulihkan ke `karat_m4s02`, berkas dari tar ke `var/sites-karat_m4s02`,
  verify-v4 = 0, dan `verify_files` OK.
- Karat `serve` (127.0.0.1:18302) vs gunicorn uji kering (127.0.0.1:18402), atas DB snapshot yang sama:
  - `getdoc`/list KT Attach, KT Link V4, KT Single V4, KT Simple `kt4-*`, KT Owned Export, KT Validate
    `kt4-validate-1`, KT Submittable, dan KT Titled identik.
  - KT Restricted 403 di kedua sisi (hanya traceback yang beda).
  - `/api/resource/File` 501 di Karat (`Karat M1: hook permission_query_conditions …file.get_permission_query_conditions`).
    Ini lingkup S10/S11 (controller File), bukan kekurangan fixture.
- Isi app di image kandidat sama dengan tree ter-commit kecuali docstring modul `seed.py` (diperiksa dengan `diff -r`).
- Sumber daya uji kering yang sudah dihapus:
  - image kandidat `karat-oracle:v16.63.1-fx4rc`;
  - container run 2 dan 3 (berhenti lewat berkas penjaga, `--rm`);
  - DB `karat_m4s02_fx`, `karat_m4s02`, dan user `karat_m4s02`;
  - `var/sites-karat_m4s02` dan kunci Redis `karat_m4s02|*`.
- Sisa dari percobaan S2 sebelumnya (izin `docker stop` ditolak):
  - `karat-m4-s02-fx` (`sleep 14400`, `--rm`) berhenti sendiri pukul 19.39 WIB;
  - `karat-m4-s02-fx-redis` (`redis:7.2`, 127.0.0.1:16380, `--rm`, tanpa penjaga) masih jalan, dan perlu
    `docker stop karat-m4-s02-fx-redis` oleh pihak yang berizin;
  - image tak bertag `f79e46e0b3a7` milik container pertama dihapus setelah container itu berhenti.

  Keduanya tidak menyentuh oracle hidup, Redis oracle, atau Redis Karat.

## 6. Skenario

S2 tidak menambah skenario difftest. Data v4 untuk skenario tahap berikut (nama di `docs/difftest.md`):

- S5b/S6b: workspace, Sidebar `KT Sidebar`, layer `user_perm2`, Dock, dan Custom Workspace.
- S8: KT Link V4 (`ignore_user_permissions`, `link_filters`, `show_title_field_in_link`, `enabled`).
- S10/S11: File F4, KT Attach (`max_attachments` 3 sudah penuh di `kt4-attach-1`), dan KT Attach Public.
- S12: KT Restricted untuk `doctype_subscribe` ditolak.
- S13: KT Validate `kt4-validate-1` yang di-share.
- S15: F5-F12 (KT Rule V4/Err/Col/Comma, KT Time Parent, KT V4 Misc, KT Json Name, KT Search Parent, KT Single V4),
  semuanya skenario `isolation: reset`.
- E2E: `KT Sub Hash` sebagai bawaan `E2E_SUBMITTABLE` (M4-D4 c), dan `user_nosettings` hanya di `reset`/jendela.

## 7. Registri

Tidak ada perubahan baris `docs/stubs.md` atau `docs/deviations.md` dari S2. Fixture tidak memakai respons hardcode.
Pemulihan berkas adalah alat harness, bukan perilaku Karat.

## 8. Upstream map

Usulan baris `docs/upstream-map.md` (digabung gerbang, M4-D22 b):

| Subsistem | File | Catatan verifikasi |
| --- | --- | --- |
| Fixture v4: Notification Settings | `frappe/boot.py:get_notification_settings` (539-553) | `/desk` pertama user tanpa Notification Settings memanggil `create_notification_settings` lalu `flags.commit`; dasar `user_nosettings` dan M4-D4 (g) |
| Fixture v4: layer sidebar | `frappe/desk/doctype/custom_sidebar/custom_sidebar.py:save_site_sidebar`, `save_sidebar_customization`, `resolved_for` | Layer situs dan user; `resolved_for` menyaring item dengan `DeskViews` |
| Fixture v4: Dock | `frappe/desk/doctype/dock/dock.py:save_site_dock`, `save_user_dock`, `get_dock`, `get_dock_layers` | `get_dock_layers` di-cache Redis: rename nama layer lewat SQL butuh `clear_cache` |
| Fixture v4: cache izin Desk | `frappe/cache_manager.py:build_domain_restricted_doctype_cache` (263-271), `clear_cache` (297) | Mengembalikan `None` selama `in_patch`/`in_install`/`in_migrate`; seed membangunnya di luar flag (`build_desk_view_caches`) |
| Fixture v4: item Desk | `frappe/desk/utils.py:is_item_allowed` | Item DocType layer user tersaring bila cache izin kosong |
| Fixture v4: user baru | `frappe/core/doctype/user/user.py:after_insert`, `on_update` (`share_with_self`, enqueue `create_contact`), `create_contact` (1626) | DocShare user ke dirinya; Contact dibuat job sesudah commit (timestamp waktu pasang) |
| Fixture v4: lampiran | `frappe/core/doctype/file/utils.py:attach_files_to_document` (339) | URL di field Attach membuat File + Comment `Attachment` (diganti nama `kt4-`) |
| Fixture v4: Report | `frappe/core/doctype/report/report.py:Report.set_doctype_roles` (141) | Role Report non-standar tanpa role diambil dari DocPerm |
| H3 berkas site | `frappe/utils/__init__.py:get_files_path` (609), `frappe/core/doctype/file/utils.py:generate_file_name` (219), `frappe/handler.py:upload_file` (193, `.temp-*`) | Berkas sisa memberi akhiran hash nama berkas baru; `.temp-*` tidak masuk tar dan manifest |
| Single tanpa `name` | `frappe/database/database.py:Database.set_single_value` (861) | `KT Single V4` hanya lewat `set_single_value` (F12) |

## 9. Catatan untuk tahap lain dan gerbang

- **Sejak `444fa1b`, `make oracle-up` dan tahap CI `oracle` membangun lapis fixture v4** (hash `oracle/apps`
  berubah), lalu membuat ulang container oracle tanpa migrate. Sebelum G1 hanya agen gerbang G1 yang boleh
  menjalankannya, di dalam prosedur bagian 4.
- **`ci.sh` memilih `verify-v4.sql`** (S3 `finalize_oracle`, `sort -V`). Pemulihan oracle oleh `ci.sh` terhadap
  snapshot v3 akan gagal di langkah verify sampai snapshot v4 masuk. Ini hanya mengenai gerbang (`ci.sh full`), dan G1
  menjalankannya sesudah snapshot v4.
- **S3**: `fsrestore::reset_files` untuk `isolation: reset` memakai `FsSide::OracleCompose { project: "karat-oracle" }`
  dan site dir `ORACLE_SITES_DIR/oracle.localhost`, dengan tar `fixtures/files.tar` bila ada (`None` sebelum G1).
- **S4/S16**: sesudah G1, bawaan `E2E_SUBMITTABLE` menjadi `KT Sub Hash`. Bukti negatif KT Restricted ada di data v4.
- **S10/S11**: `max_attachments` KT Attach = 3, dan `kt4-attach-1` sudah punya 3 lampiran (2 berkas lokal dan 1 URL
  dari field `attach`). Lampiran keempat ditolak oracle, jadi uji upload lampiran memakai `kt4-attach-2` atau dokumen
  baru `e2e-`.
- **Semua tahap**: sesudah G1, jalankan
  `FORCE=1 KARAT_DB=<db> KARAT_SITES_DIR=var/sites-<db> scripts/karat-env.sh`. Tanpa `FORCE`, DB tidak dipulihkan
  ulang, walaupun `var/apps` tetap tersalin ulang otomatis lewat label fixture.

## 10. Batas yang diketahui

- `verify-v4.sql` memakai sidik MD5. Bila BEDA, sidik tidak menunjukkan baris mana yang berubah; isi tabel perlu
  dibandingkan manual dengan ekspresi cek.
- Contact `User Perm2`/`User NoSettings` dan baris yang ditulis ulang setiap `bench migrate` (workspace Flow,
  Installed Application, Patch Log) bertimestamp waktu pasang. Akibatnya guard boot dan `snapshot.sql.gz` berbeda
  antar-migrate, sedangkan `files.tar` dan verify-v4 tetap.
- `restore_oracle` hanya memutus koneksi `Sleep` yang bertransaksi. Koneksi aktif yang menahan MDL membuat `DROP`
  gagal sesudah `ORACLE_DROP_WAIT` detik (bukan menggantung).
- `oracle/build.sh` menjalankan `docker builder prune -af` di setiap build (perilaku lama, M2 infra 3). Ini
  membersihkan build cache Docker seluruh server.
