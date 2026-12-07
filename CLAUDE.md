# CLAUDE.md — Karat

Karat: implementasi ulang server Frappe Framework v16 dalam Rust. Spec lengkap dan mengikat: [SPEC.md](SPEC.md).
Baca SPEC.md (minimal section yang relevan dengan FR yang dikerjakan) sebelum menulis kode.

## Status

- Milestone berjalan: **M2** (baca lengkap), mulai 7 Desember 2026. Keputusan dan kontrak M2: `docs/m2/` (disusun di
  awal M2). M1 selesai 7 Desember 2026 (`scripts/ci.sh full` lulus untuk `a769d1d`); Gate 1 diputuskan lanjut
  ([docs/gate1.md](docs/gate1.md) bagian 12). Push ke remote ditunda sampai user memintanya. M0 selesai 7 Desember 2026.
- Stub M1: [docs/stubs.md](docs/stubs.md) (87 baris, milestone hapus per baris). Deviasi: [docs/deviations.md](docs/deviations.md).
- Keputusan dan kontrak M1: [docs/m1/decisions.md](docs/m1/decisions.md). Catatan riset per area: `docs/m1/*.md`.
- Upstream dipatok: lihat [UPSTREAM.md](UPSTREAM.md). Source ada di `reference/frappe` (read-only, di-gitignore).

## Perintah

| Perintah | Fungsi |
| --- | --- |
| `make check` | fmt, clippy `-D warnings`, test |
| `make ci` / `make ci-full` | CI lokal (ADR 0001): tahap cepat / plus oracle dan e2e. Wajib bersih untuk HEAD |
| `make hooks` | Pasang hook `pre-push` yang menjalankan `make ci` |
| `make serve` | `karat serve` di 127.0.0.1:8021 |
| `make karat-env` | Siapkan `var/`: aset, source app, DB `karat_dev` dari snapshot, config site `karat.localhost` |
| `make oracle-up` | Build image + jalankan oracle di http://oracle.localhost:8020 (Administrator/admin). Idempoten |
| `make oracle-down` / `make oracle-reset` | Hentikan oracle / hapus beserta volume |
| `make e2e` | Playwright Desk, `TARGET=oracle` (default) atau `TARGET=karat` |
| `make record-har` | Rekam HAR Desk dari oracle, tulis ulang `docs/desk-contract.md` |
| `make difftest` | Oracle vs Karat: pulihkan DB, Karat di :8022, jalankan `scenarios/` (`ARGS=--only ...`) |
| `make difftest-self` / `make difftest-check` | Self-check skenario terhadap oracle / validasi skema tanpa server |
| `make e2e-karat` | Pulihkan `karat_dev`, nyalakan Karat :8021, Playwright `TARGET=karat` |
| `make upstream TAG=v16.x.y` | Patok ulang upstream (naik tag = tugas tersendiri) |

Buka oracle lewat `oracle.localhost`, bukan `127.0.0.1`: socket.io menolak bila Host beda dari Origin.
Setelan build per mesin di `oracle/local.env` (contoh: `oracle/local.env.example`). Di server ini
`ORACLE_BUILD_DIR` menunjuk disk `/mnt/01DBBA1D2B3C1F60` karena disk root sempit; build oracle di
disk root butuh ~9 GB sementara.
Port: oracle HTTP 8020, oracle MariaDB 127.0.0.1:3320 (root/karat-oracle), Karat 8021.
User uji oracle: `user_limited@example.com` dan `user_perm@example.com`, password `Karat#Test1`, role `KT User`.
`user_perm` dibatasi User Permission ke `KT Simple` = `kt-simple-seed-1` (semua DocType), ditambah fixture v2:
`kt-simple-seed-3` hanya untuk KT Parent, `kt-m2-002` (`is_default`), KT Tree `tree-a` dan `tree-c` (`hide_descendants`).
Fixture v2 juga punya `user_website@example.com` (Website User) dan `user_disabled@example.com` (KT User, nonaktif),
password sama. API key (`Authorization: token <key>:<secret>`): `user_limited` `ktlimitedkey001:ktlimitedsec001`,
`user_perm` `ktpermkey000001:ktpermsec000001`, `user_disabled` `ktdisabledkey01:ktdisabledsec01`; `encryption_key` oracle
tetap (`a2FyYXQtZml4dHVyZS12Mi1lbmNyeXB0aW9uLWtleSE=`).
DocType uji (app `oracle/apps/karat_fixtures`, tanpa logika controller): KT Simple, KT Parent + KT Child, KT Submittable,
KT Single, KT Series (Custom DocPerm), dan sejak fixture v2 KT Types + KT Types Tag (semua fieldtype, permlevel 2, mask),
KT Tree (nested set), KT Owned (`if_owner`, DocShare), KT Public (Guest read). Isi snapshot: `docs/difftest.md` bagian
"Data fixture".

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

