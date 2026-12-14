# ADR 0008: Request pertama sesudah cache dikosongkan tidak berjalan sebagai Administrator (DEV-54)

Status: **diterima** (opsi B2). Diputuskan orchestrator atas delegasi user 14 Desember 2026 (K-M5-15,
[docs/m5/decisions.md](../m5/decisions.md) "Keputusan ORCH sesudah gelombang 1"); user boleh mengubahnya. Draft disusun
S8 di penutupan gelombang 1 M5 ([docs/m5/handoff-s08.md](../m5/handoff-s08.md) bagian "Penutupan 14 Des" butir 3-6 dan
"Draft ADR 0008"); berkas ini ditulis agen gerbang G1.

## Konteks

- Gladi OE `write/auth/login_lockout` (S8, 14 Des 2026) gagal 16 PASS / 3 FAIL deterministik: langkah 1 `raw`
  (`exception`/`exc` hanya di oracle), `db_check` owner Activity Log, dan dbdiff owner/modified_by.
- Penyebabnya upstream. Bila client cache `<db>|installed_app_modules` kosong (sesudah `bench clear-cache`, restart
  Redis, atau reset harness yang mem-FLUSHALL Redis cache oracle), request pertama berjalan sebagai Administrator
  sampai `LoginManager`: `frappe/app.py:init_request` -> `frappe/__init__.py:init(is_request=True)` ->
  `setup_module_map(include_all_apps=False)` -> `get_installed_apps` -> `connect()` dengan `set_admin_as_user=True`.
  Akibatnya login gagal pertama mengirim traceback ke klien tanpa login (`utils/response.py:report_error`,
  `is_traceback_allowed` -> `is_system_user()`), dan Activity Log `auth.py:LoginManager.fail` ber-owner/modified_by
  Administrator. Ini terlihat juga di produksi sesudah `clear_cache`.
- Pola keputusan yang ada: K-M5-6 (R0A-2 fail-safe, DEV-45 diperluas), U5 (K1-K4 fail-safe, K5-K11 tiru).

## Opsi

- **A, tiru**: kunci Redis `<db>|installed_app_modules` dengan `SET … NX GET` per request; bila kunci tadinya tidak ada,
  sesi dianggap Administrator sampai `LoginManager`. Biaya satu perintah Redis per request (NFR-2), hunk
  `karat-http/src/pipeline.rs` dan `karat-auth/src/login.rs`, dan sengaja meniru kebocoran traceback ke Guest.
- **B1, fail-safe dengan penanda di tempat**: harness tidak punya pemaaf per kolom untuk `db_check` dan dbdiff, jadi
  `deviation` harus dipasang di langkah penguncian utama dan dbdiff seluruh skenario dimatikan. Melonggarkan skenario;
  ditolak.
- **B2, fail-safe dengan pemanasan dan skenario khusus**: Karat tetap Guest sejak awal request (tanpa kode). (i)
  `login_lockout` diawali `GET /api/method/ping` sehingga semua langkah tracker tetap ketat; (ii) skenario baru
  `write/auth/login_fail_cold_cache` (`isolation: reset`) menguji request pertama sesudah reset secara eksplisit dengan
  langkah ber-`deviation: DEV-54`.
- **C, hanya mengubah urutan skenario**: menyembunyikan beda yang nyata; hanya sah bila digabung dengan A atau B (yaitu
  B2).

## Keputusan

Opsi **B2**. Karat tidak meniru jalur Administrator pada request pertama sesudah cache dikosongkan; beda itu dicatat
sebagai **DEV-54** di [docs/deviations.md](../deviations.md). `login_lockout` mendapat langkah pemanasan; skenario baru
`scenarios/write/auth/login_fail_cold_cache.yaml` memakai teks yang terbukti di OE (handoff-s08 "Teks B2 yang diuji di
OE"), dengan "GLADI S8" diganti dan nomor DEV final.

Kandidat laporan GHSA upstream (traceback ke klien tanpa login dan atribusi audit salah sesudah `clear_cache`); draf
disiapkan orchestrator di luar repo, seperti DEV-45 dan DEV-46.

## Bukti

- Gladi OE S8 lanjutan ke-2 (handoff-s08 butir 6.3): self-check OE kedua skenario 24 PASS; OE vs Karat 23 PASS / 0 FAIL
  / 1 DEV (`login_lockout` 20/20, `login_fail_cold_cache` 3 PASS + 1 DEV di langkah 1).
- Jendela G1 terhadap oracle hidup v5: [docs/m5/handoff-wave1.md](../m5/handoff-wave1.md) bagian "Progres jendela" dan
  bagian 3.
