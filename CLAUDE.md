# CLAUDE.md — Karat

Karat: implementasi ulang server Frappe Framework v16 dalam Rust. Spec lengkap dan mengikat: [SPEC.md](SPEC.md).
Baca SPEC.md (minimal section yang relevan dengan FR yang dikerjakan) sebelum menulis kode.

## Status

- **M3** (tulis lengkap) selesai 10 Desember 2026, dan tetap selesai setelah gelombang 5 (K25–K27) dan gelombang 6
  (K28–K31), 11 Desember 2026:
  - CI: `KARAT_MILESTONE=M3 scripts/ci.sh full` lulus untuk HEAD kode terbaru `7844168` (`target/ci/history.tsv`
    stempel `20261211T003031Z`). Sebelumnya: Gerbang 5 `ab56efe` `20261210T205459Z` dan commit dokumen `d0b2e03`
    `20261210T220120Z`; penutupan Gerbang 4 `0e4b029` `20261210T072122Z`. M3 kini gerbang bawaan CI. HEAD akhir
    gelombang 6 `774ece3` lulus tiga kali berturut-turut (K31): `20261211T012120Z`, `20261211T014313Z`,
    `20261211T020147Z`.
  - Nondeterminisme yang menggagalkan run `c6a2beb` dan `8e7d349` Gerbang 5 sudah diperbaiki. `write/perm/mask_restore`
    dipatok di `ab56efe`, dan normalizer nama hash yang seluruhnya angka atau tanpa angka diperbaiki S23 (`4d50959`,
    `bccbed5`; G5-INT-2 ditutup, K29). Batas sisa normalizer ada di report bagian 11.
  - Suite `scenarios/write/**` (121 file; 120 bergerbang M3, `write/api/csrf_user_desk` berlabel M4) berpemulihan lulus
    dua kali dengan hasil identik: respons sama; dbdiff skenario, dbdiff penuh, dan 11 segmen sebelum reset kosong; P1
    50/50 di kedua sisi; uji bolak-balik `bench migrate` lulus.
  - Review L1:
    - Gelombang 5: diulang dalam lima sub-lensa; 24 temuan, semuanya diperbaiki S22 (`ece49b1`..`38fc557`).
    - Gelombang 6: putaran 3 dan 4 atas sisa cakupan; 24 temuan, semuanya diperbaiki S24 (`48edf2a`..`7844168`).
    - Sisa 22 butir daftar periksa setelah putaran 4 dibawa ke rencana M4 dan dipilah ke M4 atau jalur hardening M7
      (K32, `docs/m3/handoff-keputusan.md` Adendum 6).
  - Dokumen: laporan penutupan `docs/m3/report.md` (K9; ditulis Gerbang 4, dimutakhirkan Gerbang 5 dan 6); ringkasan FR
    `CHANGELOG.md` bagian M3; keputusan [docs/m3/decisions.md](docs/m3/decisions.md); kontrak
    [docs/m3/interfaces.md](docs/m3/interfaces.md) (final); serah terima `docs/m3/handoff-*.md`.
  - Menunggu user: E-14 dan E-15, pengecualian biaya S-DOC-13/15/20 (Gate 2; S-DOC-20 diperluas gelombang 5 dan 6),
    laporan GHSA bug `update_child_table` (DEV-25), dan push ke remote.
  - Kerja paralel M3 (M3-D18): port `182NN`, DB `karat_m3sNN`, commit hanya lewat `scripts/commit-own.sh` dengan
    kepemilikan `docs/m3/owners.tsv`.
- **M2** (baca lengkap) selesai 8 Desember 2026: `KARAT_MILESTONE=M2 scripts/ci.sh full` lulus (baris
  `target/ci/history.tsv`). Laporan [docs/m2/report.md](docs/m2/report.md). Ringkasan FR: `CHANGELOG.md` bagian M2; keputusan
  [docs/m2/decisions.md](docs/m2/decisions.md); kontrak [docs/m2/interfaces.md](docs/m2/interfaces.md); errata SPEC
  [docs/spec-errata.md](docs/spec-errata.md).
- M1 selesai 7 Desember 2026 (`scripts/ci.sh full` lulus untuk `a769d1d`); Gate 1 diputuskan lanjut
  ([docs/gate1.md](docs/gate1.md) bagian 12). M0 selesai 7 Desember 2026.
- Stub: [docs/stubs.md](docs/stubs.md) (82 baris; M3 menghapus 12 baris dan menambah 11 ber-milestone M4–M7; tidak
  ada lagi yang ber-"Dihapus di" M3, diperiksa `KARAT_STUB_GATE=M3 cargo test -p karat-cli --test stub_registry`,
  aturan E-15/ADR 0003). Deviasi: [docs/deviations.md](docs/deviations.md) (DEV-1..25, DEV-27..30; DEV-26 dicadangkan
  dan tidak dipakai). Errata SPEC: [docs/spec-errata.md](docs/spec-errata.md) (E-1..E-15).
- Keputusan dan kontrak M1: [docs/m1/decisions.md](docs/m1/decisions.md). Catatan riset per area: `docs/m1/*.md`,
  `docs/m2/*.md`, `docs/m3/*.md`.
- Upstream dipatok: lihat [UPSTREAM.md](UPSTREAM.md). Source ada di `reference/frappe` (read-only, di-gitignore).

## Perintah

| Perintah | Fungsi |
| --- | --- |
| `make check` | fmt, clippy `-D warnings`, test |
| `make ci` / `make ci-full` | CI lokal (ADR 0001): tahap cepat / plus oracle dan e2e. Wajib bersih untuk HEAD. Gerbang difftest `KARAT_MILESTONE` (bawaan M3 sejak penutupan M3: dbdiff penuh, uji paralel P1–P4 dengan P1 bergerbang, uji bolak-balik `karat_difftest`); tahap `rust` mengekspor `KARAT_STUB_GATE` (bawaan = `KARAT_MILESTONE`) untuk `stub_registry` dan menjalankan uji integrasi DB terhadap DB `karat_citest` yang dipulihkan dari snapshot bila oracle jalan (`KARAT_CI_DB_TESTS=0` mematikan) |
| `make redis-up` / `make redis-down` | Redis milik Karat: container `karat-redis` di `127.0.0.1:6320` (M2-D1), dipakai bersama semua instans Karat di server ini |
| `make hooks` | Pasang hook `pre-push` yang menjalankan `make ci` |
| `make serve` | `karat serve` di 127.0.0.1:8021 |
| `KARAT_DB_MAX_CONNECTIONS=N karat serve` (atau `--db-max-connections N`) | Ukuran pool DB per site (bawaan 16, nol/bukan angka ditolak saat start). Harness difftest mengisinya dengan `workers × threads` gunicorn oracle (8, K18) |
| `KARAT_STUB_GATE=M<n> cargo test -p karat-cli --test stub_registry` | Gerbang registri stub (E-15): gagal bila ada baris `docs/stubs.md` yang "Dihapus di"-nya memuat milestone ≤ n |
| `make karat-env` | Siapkan `var/`: aset, source app, DB `karat_dev` dari snapshot, config site `karat.localhost` |
| `make oracle-up` | Build image + jalankan oracle di http://oracle.localhost:8020 (Administrator/admin). Idempoten |
| `make oracle-down` / `make oracle-reset` | Hentikan oracle / hapus beserta volume |
| `make e2e` | Playwright Desk, `TARGET=oracle` (default) atau `TARGET=karat` |
| `make record-har` | Rekam HAR Desk dari oracle, tulis ulang `docs/desk-contract.md` |
| `make difftest` | Oracle vs Karat: pulihkan DB, Karat di :8022, jalankan `scenarios/` (`ARGS=--only ...`) |
| `make difftest-self` / `make difftest-check` | Self-check skenario terhadap oracle / validasi skema tanpa server |
| `make e2e-karat` | Pulihkan `karat_dev`, nyalakan Karat :8021, Playwright `TARGET=karat` |
| `make upstream TAG=v16.x.y` | Patok ulang upstream (naik tag = tugas tersendiri) |
| `KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh` | DB dan config site pribadi dari snapshot (`FORCE=1` memulihkan ulang); lalu `KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p <crate>` untuk uji integrasi DB |
| `bash -c 'source scripts/harness.sh; flush_karat_redis <db>'` | Hapus kunci `<db>\|*` di Redis Karat (jangan pernah `FLUSHALL`) |
| `karat-difftest --property N [--seed HEX] [--property-only]` | Property test filter (M2-D15) oracle vs Karat, atau `--self-check`; seed selalu dicetak |
| `karat-difftest gen [--check]` | Bangkitkan skenario dari `crates/karat-difftest/matrix/` (`read/filter/`, `read/meta/getdoctype_all_*`, `meta_v2_*`); `--check` dipakai CI |
| `karat-difftest parallel --target oracle\|karat --variant p1..p4 [--n 50] [--in-flight K]` | Uji paralel H9 (M3-D13 butir 3; dipanggil `scripts/difftest.sh` dengan `DIFFTEST_PARALLEL`); `--in-flight K` (env `DIFFTEST_PARALLEL_IN_FLIGHT`) membatasi request terbuka sekaligus seperti antrean gunicorn oracle (K19) |

Buka oracle lewat `oracle.localhost`, bukan `127.0.0.1`: socket.io menolak bila Host beda dari Origin.
Setelan build per mesin di `oracle/local.env` (contoh: `oracle/local.env.example`). Di server ini
`ORACLE_BUILD_DIR` menunjuk disk `/mnt/01DBBA1D2B3C1F60` karena disk root sempit; build oracle di
disk root butuh ~9 GB sementara.
Port: oracle HTTP 8020, oracle MariaDB 127.0.0.1:3320 (root/karat-oracle), Karat 8021 (`make serve`), Karat difftest
8022, Redis Karat 127.0.0.1:6320 (container `karat-redis`; `redis_cache` wajib eksplisit di
`common_site_config.json`, ditulis `scripts/karat-env.sh`). Jangan menyentuh Redis lain di server ini (6379, 6380,
11000, 13000) maupun Redis oracle. Konvensi kerja paralel M2: port `181NN` dan DB `karat_m2sNN` per tahap (M2-D21).
User uji oracle: `user_limited@example.com` dan `user_perm@example.com`, password `Karat#Test1`, role `KT User`.
`user_perm` dibatasi User Permission ke `KT Simple` = `kt-simple-seed-1` (semua DocType), ditambah fixture v2:
`kt-simple-seed-3` hanya untuk KT Parent, `kt-m2-002` (`is_default`), KT Tree `tree-a` dan `tree-c` (`hide_descendants`).
Fixture v2 juga punya `user_website@example.com` (Website User) dan `user_disabled@example.com` (KT User, nonaktif),
password sama. API key (`Authorization: token <key>:<secret>`): `user_limited` `ktlimitedkey001:ktlimitedsec001`,
`user_perm` `ktpermkey000001:ktpermsec000001`, `user_disabled` `ktdisabledkey01:ktdisabledsec01`; `encryption_key` oracle
tetap (`a2FyYXQtZml4dHVyZS12Mi1lbmNyeXB0aW9uLWtleSE=`). Fixture v3 (M3-D16): `user_limited` punya DocShare `write` atas
KT Owned `kto-admin-4` dan KT Types `ktt-shared-1`; DefaultValue global `kt_simple` = `kt-simple-seed-2`; Document
Naming Rule `kt-rule-naming` (KT Rule, prefix `KTR-` 4 digit, kondisi `category = Rule`).
DocType uji (app `oracle/apps/karat_fixtures`, tanpa logika controller): KT Simple, KT Parent + KT Child, KT Submittable,
KT Single, KT Series (Custom DocPerm), dan sejak fixture v2 KT Types + KT Types Tag (semua fieldtype, permlevel 2, mask),
KT Tree (nested set), KT Owned (`if_owner`, DocShare), KT Public (Guest read). Fixture v3: KT Validate + KT Validate Row +
KT Validate Tag (submittable, `track_changes`, `fetch_from`, default dinamis, `set_only_once`, `non_negative`, opsi Data,
permlevel 1/2, mask, `allow_on_submit`), KT Titled (`show_title_field_in_link`), KT Disable (`disabled`), KT Ref Doc + KT
Ref Doc Item (submittable, Link ke KT Submittable dan KT Disable), KT AutoInc (autoincrement), KT UUID (UUID), KT Format
(`format:KTF-{YYYY}-{category}-{code}`), KT Rule (hash + Document Naming Rule). Fixture v4 (M4 U1, snapshot sejak G1
11 Des 2026, modul `Karat Fixtures V4`, seed `kt4-*`): 21 DocType bernama hash (kecuali KT Json Name `format:` tanpa
`#` dan Single KT Single V4), antara lain KT Restricted (hanya System Manager), KT Attach/KT Attach Public (lampiran,
`max_attachments` 3 penuh di `kt4-attach-1`), KT Sub Hash (kembaran KT Submittable bernama hash, bawaan
`E2E_SUBMITTABLE` di oracle hidup), KT Sub NoSubmit, KT Link V4, KT Owned Export, KT Read Only, KT Rule V4/Err/Col/Comma
(+ DNR `kt4-dnr-*`, counter 0), KT Time Parent, KT V4 Misc, KT Json Name, KT Search Parent; workspace/Sidebar `KT
Sidebar`/layer/Dock/Report/Number Card/Dashboard/Custom Icon; 6 berkas site di `fixtures/files.tar` (cek
`fixtures/files-v4.sha256`). User v4 (password sama): `user_perm2@example.com` (KT User, User Permission KT Submittable
`KTS-00004` dan KT Titled `kt-titled-1`, `block_modules` Website, layer sidebar sendiri) dan
`user_nosettings@example.com` (tanpa Notification Settings; `GET /desk` pertamanya menulis dan meng-commit
Notification Settings, jadi hanya dipakai di skenario `isolation: reset` atau jendela gerbang, M4-D4 g). DB dan berkas
site pribadi v4: `FORCE=1 KARAT_DB=<db> KARAT_SITES_DIR=var/sites-<db> scripts/karat-env.sh`. Isi snapshot dan nama
seed: `docs/difftest.md` bagian "Data fixture"; cek isi `fixtures/verify-v4.sql` (92 cek, `JUMLAH BEDA` 0).

## Aturan kerja (dari SPEC.md)

Aturan ini disalin ke `CLAUDE.md` di M0 dan berlaku untuk setiap sesi.

### Urutan sumber kebenaran

1. Perilaku oracle yang sedang berjalan.
2. Source di `reference/frappe` pada tag yang dipatok.
3. Dokumen ini.
4. Dokumentasi resmi Frappe.

Perilaku Frappe tidak boleh ditulis dari ingatan. Buka file upstream-nya dulu, lalu sebut path dan nama fungsinya di pesan commit.

### Alur per fitur

1. Baca kode upstream untuk FR yang dikerjakan.
2. Tulis skenario difftest. Pastikan gagal terhadap Karat dan lulus terhadap oracle.
3. Implementasikan sampai lulus.
4. Tambah unit test untuk logika yang bercabang.
5. Perbarui `docs/` yang terdampak.

Satu commit mencakup satu FR atau satu kelompok skenario, dan menyebut ID FR di pesannya.

### Yang dilarang

- Mengubah apa pun di `reference/`.
- Menghapus, melonggarkan, atau men-skip skenario supaya suite hijau.
- Respons hardcode yang tidak terdaftar di `docs/stubs.md`.
- `unsafe`, serta `unwrap()` atau `expect()` di luar test.
- Dependency baru tanpa entri di `docs/deps.md`.
- Menyalin kode dari ERPNext atau app berlisensi GPL ke repo ini.
- Mengerjakan milestone berikutnya sebelum acceptance milestone berjalan terpenuhi.

### Gaya port

- Struktur kode boleh idiomatik Rust. Nama konsep tetap mengikuti Frappe: DocType, DocField, `docstatus`, `permlevel`.
- Bila upstream punya bug yang terlihat dari luar, tiru. Bila memilih berbeda, catat di `docs/deviations.md`.
- Frappe Framework berlisensi MIT. Sertakan teks lisensi dan copyright-nya di `THIRD_PARTY_NOTICES.md`, disalin dari file `LICENSE` di checkout.

### Kapan harus berhenti dan bertanya

- Pekerjaan menyentuh pertanyaan terbuka Q1–Q5.
- Keputusan D1–D14 perlu diubah.
- Oracle dan source upstream tampak bertentangan.
- Satu FR ternyata butuh lebih dari tiga kali perkiraan.

Dalam kasus itu, tulis draft ADR di `docs/adr/NNNN-judul.md` berisi opsi dan rekomendasi, lalu tunggu jawaban.

### Definition of done per milestone

- [ ] Semua acceptance lulus di CI, bukan hanya di lokal. CI = `make ci-full` di server dev untuk commit yang
      di-push, tercatat di `target/ci/history.tsv` (ADR 0001). Tidak memakai GitHub Actions.
- [ ] `docs/stubs.md`, `docs/deviations.md`, dan `docs/upstream-map.md` mutakhir.
- [ ] `CHANGELOG.md` mencatat FR yang selesai.
- [ ] Tidak ada `TODO` tanpa nomor issue.
- [ ] Laporan singkat dikirim: yang selesai, yang berbeda dari spec, dan pertanyaan.

### Struktur repo

```text
karat/
├── CLAUDE.md
├── SPEC.md                  # ekspor dokumen ini
├── UPSTREAM.md              # tag dan SHA upstream
├── Cargo.toml               # workspace
├── rust-toolchain.toml
├── Makefile                 # oracle-up, difftest, e2e, bench
├── crates/
│   ├── karat-core/  karat-db/  karat-meta/  karat-doc/  karat-perm/
│   ├── karat-auth/  karat-jobs/  karat-realtime/  karat-http/  karat-desk/
│   └── karat-sdk/  karat-macros/  karat-cli/  karat-difftest/
├── oracle/                  # docker compose, app karat_fixtures
├── fixtures/                # snapshot.sql.gz
├── scenarios/               # read/, write/, desk/
├── e2e/                     # Playwright
├── scripts/
├── reference/               # checkout upstream, di-gitignore
└── docs/                    # adr/, upstream-map, desk-contract, stubs, deviations, deps, bench
```

