# ADR 0001: CI lokal menggantikan GitHub Actions

Status: diterima (keputusan owner, 7 Desember 2026)

## Konteks

SPEC.md menulis CI tanpa menyebut penyedianya, dan Definition of Done mensyaratkan "semua acceptance lulus di
CI, bukan hanya di lokal". M0 menyiapkan `.github/workflows/ci.yml`. Kuota GitHub Actions akun pemilik repo
sudah pernah habis (Oktober 2026), dan job oracle (build image Frappe, ~15 menit) plus job malam akan
menghabiskannya lagi. Owner memutuskan: jangan pakai CI GitHub, jalankan CI di server dev.

## Opsi

1. GitHub Actions dengan job dikurangi. Tetap memakan kuota, dan job oracle justru yang paling penting.
2. Runner self-hosted GitHub di server dev. Tetap butuh token dan agen yang berjalan terus; repo privat aman,
   tetapi menambah layanan yang harus dirawat di server yang dipakai bersama.
3. CI lokal: skrip yang sama dijalankan di server dev, dipaksa lewat hook `pre-push`.

## Keputusan

Opsi 3.

- `scripts/ci.sh` menjalankan tahap `rust` (fmt, clippy, test, difftest, smoke `karat serve`) dan `audit`
  (`cargo deny`, `cargo audit`). `scripts/ci.sh full` (atau `make ci-full`) menambah `oracle-up`, e2e
  terhadap oracle, dan e2e terhadap Karat.
- CI menolak jalan bila working tree kotor, supaya hasilnya berlaku untuk commit HEAD, bukan untuk berkas
  yang belum di-commit. Log tiap tahap di `target/ci/<waktu>/`, riwayat di `target/ci/history.tsv`.
- `make hooks` memasang `scripts/git-hooks/pre-push`, sehingga push hanya terjadi bila tahap cepat lulus.
- `.github/workflows/ci.yml` dihapus.

## Akibat

- Butir DoD "lulus di CI" dibaca sebagai: `make ci-full` lulus di server dev untuk commit yang di-push, dan
  barisnya ada di `target/ci/history.tsv`. Laporan milestone menyertakan baris itu.
- Uji bolak-balik skema tiap malam (Strategi testing) belum terjadwal. Bila diperlukan (M3), dipasang
  sebagai cron user di server dev lewat ADR atau tugas tersendiri.
- Tidak ada pemeriksa independen dari mesin lain. Risiko "lulus karena keadaan mesin dev" dikurangi dengan
  `oracle-up` yang idempoten dari nol dan pemeriksaan working tree bersih.
