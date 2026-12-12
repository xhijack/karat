# Handoff G1-fix — perbaikan temuan review G1 (M4 gelombang 2)

Dasar: `docs/m4/review-g1.md` (catatan review, ditulis tahap ini di `ed5faac`; status per temuan di bagian 5) dan
keputusan K-G1-4, K-G1-5, K-G1-6 (`docs/m4/decisions.md`). Port pribadi 18511, DB `karat_m4g1f`, prefix Redis
`karat_m4g1f` (semuanya dibersihkan di akhir tahap).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Catatan lengkap review G1 (`docs/m4/review-g1.md`) | selesai | `ed5faac` (bagian 5 dimutakhirkan di commit handoff ini) |
| ORCH untuk G1-fix: pengecualian `owners.tsv` bagi baris S6b dan S12 yang ditambah sesudah regenerasi | selesai | `5325a75` |
| A-1, A-2: `commit-own.sh` membaca path mentah (`-z`) dan menolak bentuk atribusi lain | selesai | `946aeba` |
| B-2 / K-G1-5: langkah ber-`Cookie` eksplisit tidak menimpa cookie jar skenario | selesai | `f23d700` |
| B-6 / K-G1-4 (G1-INT-1): bukti nama hash lintas tabel di dbdiff penuh | selesai | `65e37f3` |
| A-3 / D-1: langkah Number Card 1064 di v4 menjadi 200 biasa; cabang PQC `IN ()` diuji DB | selesai | `600df23` |
| A-4: DEV-32 mencakup status `/404` tercache; langkah `/404` langsung | selesai | `4006037` (pesan commit salah menyebut FR-WWW-1; FR yang benar FR-DESK-1; tidak di-amend) |
| A-7, A-8: alokasi susulan S-HTTP-23; lisensi image/zip di `deps.md` | selesai | `601d7c2` |
| B-1: asersi realtime per sisi (`require`, `expect_none`) | selesai untuk alat dan skenario G1-fix; 38 langkah milik tahap lain menunggu pemiliknya | `faa2bef` |
| B-3: asersi positif `write/harness/multipart_echo` | selesai | `8a39b61` |
| B-4: penjaga counter merekam jejak baris terlarang (Dashboard Settings, Notification Settings, `last_synced_on`) | selesai | `885d0c9` |
| B-5: skenario shared warisan ber-counter TIDAK-DIJALANKAN di oracle hidup tanpa pemulihan | selesai | `2ac612a` |
| B-7: ringkasan e2e-karat dari `E2E_KARAT_LOG_DIR`, dihapus sebelum run | selesai | `862daf6` |
| B-9 / K-G1-6: spec `user_limited` logout di `afterEach`, pembersihan ber-API-key dengan cancel | selesai untuk berkas G1-fix; hunk `desk-user-perm.spec.ts` milik S8 | `e54a92a` |
| C-5 / K-G1-6: koreksi akar flake E2E `user_limited` (dokumen) | selesai; akar sebenarnya untuk S16 | `bc18c20` |
| D-2: `get_workspaces` tanpa N+1 per halaman | selesai | `a038760` |
| B-8, C-1, C-2, C-3, C-4, C-6 (M7) | tidak dikerjakan (M7 hardening, dicatat di review bagian 1) | - |

## Antarmuka nyata (path:fungsi)

Harness difftest (`crates/karat-difftest`):

- `normalize.rs`: `SideNorm::add_hash_evidence(iter)` (hanya token 10 karakter `is_hash_like`); `HashRule` kini
  punya `evidence` (`is_hash` = `whole || known || evidence`).
- `dbdiff.rs`: `full()` mengambil semua tabel yang berbeda dulu, lalu `full_tables(tables, cfg, norms, key, labels,
  tol, rep)`; `full_hash_evidence(&[[&[DumpRow]; 2]]) -> [BTreeSet<String>; 2]` memilih bukti dari kolom nama
  (`NAME_COLUMNS`: `name`, `parent`, `deleted_name`, `reference_name`, `docname`, `document_name`,
  `attached_to_name`, `share_name`, `link_name`, `timeline_name`) pada baris yang tidak identik di sisi lain,
  dikurangi token yang muncul harfiah di dump sisi lain.
- `runner.rs`: `explicit_cookie(sc, step)`, `Side::absorb_step_cookies(resp, explicit)`; `Options::counter_refuse`
  (`BTreeSet<String>` skenario yang ditolak dengan setup error `TIDAK-DIJALANKAN: ...`).
- `scenario.rs`: `RealtimeStep { require: Vec<String>, expect_none: bool, .. }`; `validate_realtime` menolak
  `require` kosong, ganda, di luar `expect_events`, atau digabung `expect_none`.
- `sio.rs`: `check_arrivals(step, kept: &[&Received]) -> Result<(), String>` (dipanggil `observe` setelah
  pengumpulan; pelanggaran menjadi `Err` sisi itu, tidak bisa dimaafkan `deviation`).
- `guard.rs`: `KIND_ROWS = "rows"` dan `ROW_PROBES` (dibaca `read_counters`, ikut `counter_drift`);
  `DenyReport::legacy_rels`.
- `main.rs`: `--check` mencetak "realtime tanpa asersi per sisi" (informatif); run mengisi `counter_refuse` bila
  oracle hidup ikut run dan `DIFFTEST_RESTORE` bukan `all`.

Skrip dan E2E:

- `scripts/commit-own.sh` (`-z`, `mapfile -d ''`, `git apply -z --numstat`, `git interpret-trailers --parse`).
- `scripts/ci.sh` tahap `e2e-karat` dan `scripts/e2e-karat.sh`: `m4-report.txt` di
  `${E2E_KARAT_LOG_DIR:-target/e2e-karat}`, dihapus sebelum run. Uji: `scripts/ci-e2e-report-test.sh` (belum
  dipasang di CI).
- `e2e/tests/helpers.ts`: `logout(page)` (POST `/api/method/logout` dengan `X-Frappe-CSRF-Token`; dilewati bila
  tanpa `sid` atau Guest; tidak pernah melempar), `API_KEYS`, `TokenApi`, `apiToken(user)` (`call`, `deleteDoc`,
  `cancelAndDelete` lewat `frappe.client.cancel` bila `docstatus` 1, `dispose`).

Kode produksi:

- `crates/karat-desk/src/nav/workspaces.rs`: `get_workspaces` membaca role child semua Workspace dalam satu query
  (`workspace_roles`) dan memakai `PermitMemo` (`get_blocked_modules` sekali; cek sekali apakah ada `Custom Role`
  ber-`page`, bila tidak ada `get_custom_allowed_roles` per halaman dilewati). `is_permitted`/`is_module_visible`
  publik tidak berubah tanda tangan.
- `crates/karat-perm/src/hooks/desk.rs`: hanya komentar (cabang `IN ()` Number Card tidak terjangkau HTTP di v4).

## Cara uji

```text
export PATH="$HOME/.cargo/bin:$PATH"
cargo test -p karat-difftest                      # termasuk dbdiff, runner, sio_client, scenario, guard
scripts/commit-own-test.sh                        # 137 lulus (kasus 10 dan 11 baru)
scripts/ci-e2e-report-test.sh                     # 11 lulus
target/debug/karat-difftest --check scenarios     # rc 0; mencetak 38 langkah realtime tanpa asersi dan 21 skenario warisan
FORCE=1 KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-karat_x scripts/karat-env.sh
KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-desk --test nav_db     # get_workspaces_tanpa_query_per_halaman
KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-perm --test perm_db    # number_card_tanpa_report_diizinkan_1064
```

Uji DB `karat-desk` (lib `nav::widgets::tests::kartu_dan_chart_dari_db`, korpus `nav_db`, `boot_db`, `sidebar_db`)
mengandaikan DB pribadi yang baru dipulihkan: self-check difftest terhadap Karat pribadi menambah baris KT Simple dan
menggeser hitungan chart. Pulihkan dulu (`FORCE=1 ... scripts/karat-env.sh`) sebelum menjalankannya.

Pembuktian gagal-sebelum-perbaikan yang dijalankan: dbdiff bukti seluruh dump gagal (a) dan (c); `commit-own.sh`
lama gagal kasus 10; skrip e2e lama gagal 5 kasus `ci-e2e-report-test.sh`; `get_workspaces` lama 114 query
(batas 14); `realtime_poll` dengan `match` salah FAIL "realtime require: event [doc_update, list_update] tidak
tiba dalam 3000 ms (diterima: [])".

## Skenario

**Daftar `isolation: reset` untuk jendela G2 dari G1-fix: tidak ada.** Semua skenario yang diubah tetap `shared`.

| File | Perubahan |
| --- | --- |
| `read/perm/desk_doctypes_list` (4 langkah), `read/perm/desk_doctypes_count` (1) | Langkah "Number Card ... 1064" diganti nama, `deviation: DEV-23` dicabut, `expect_same: [status, raw]` (oracle vs Karat 45 PASS) |
| `www/not_found` | Langkah 3 baru: `/404` langsung tanpa query string, `deviation: DEV-32`, `expect_same: [status, raw, headers.x-from-cache]` |
| `write/harness/multipart_echo` | Capture ber-regex: `seed` (`kt-simple-seed-1`), `echoed` (nama berkas `e2e-... "echo".txt`), `size` (39) |
| `write/harness/realtime_poll` | `require: [doc_update, list_update]` |
| `write/api/doc_method` | Komentar: langkah token tidak lagi harus di akhir (K-G1-5) |

Untuk gerbang G2: 21 skenario shared sebelum M4 yang menyisip ke DocType ber-counter (daftar dicetak `--check`,
"daftar tolak counter") kini **TIDAK-DIJALANKAN** di setiap run oracle hidup yang tidak memakai
`DIFFTEST_RESTORE=all`. Gerbang (`ci.sh full`, pemulihan penuh) tetap menjalankannya; agen tahap yang menjalankan
oracle vs Karat tanpa pemulihan akan melihatnya gagal dengan pesan itu, dan itu disengaja (M4-D21 d).

## Registri

- Stub: tidak ada baris ditambah atau dihapus. Usulan teks sel S-PERM-01 (baris multi-pemilik, `docs/stubs.md`
  sedang diubah tahap lain; diterapkan agen gerbang): ganti "(PQC `IN ()` untuk user tanpa report diizinkan: MariaDB
  1064 ditiru, DEV-23)" menjadi "(PQC `IN ()` untuk user tanpa report diizinkan: MariaDB 1064 ditiru, DEV-23; tidak
  terjangkau HTTP di fixture v4 karena semua user uji memegang KT User dan `kt4-report-*` (ber-Has Role KT User
  atau tanpa role) selalu diizinkan, diuji DB `perm_db.rs: number_card_tanpa_report_diizinkan_1064`)".
- Deviasi: DEV-32 diperluas (status `/404` tercache, `4006037`). Tidak ada DEV baru. DEV-23 tidak lagi dipakai
  `read/perm/desk_doctypes_*`; teks DEV-23 tetap benar (cabang ditiru dan diuji DB).
- `docs/m4/decisions.md`: baris S-HTTP-23 di "Alokasi ID stub baru" (A-7) dan koreksi K-G1-6 (C-5).
- `docs/deps.md`: hanya koreksi lisensi (A-8); tidak ada dependency baru.

## Upstream map

Tidak ada baris baru. Perilaku yang disentuh sudah dipetakan di `docs/upstream-map.md` baris "Navigasi Desk"
(`desktop.py::get_workspaces`, `Workspace.__init__`, `workspace.py::Workspace.is_permitted`,
`utils/modules.py::get_blocked_modules`/`is_module_visible`, `number_card.py` DEV-23) dan "Endpoint pendukung Desk"
(`custom_role.py::get_custom_allowed_roles`). Rujukan upstream yang dipakai harness: `frappe/auth.py`
(`validate_csrf_token`, `CookieManager`), `frappe/model/naming.py:make_autoname`,
`frappe/model/document.py:Document.notify_update`, `frappe/website/utils.py:cache_html`,
`frappe/www/404.py:get_context`.

## Permintaan ke tahap lain dan ORCH

- **S12** (dan S8, S10 untuk berkasnya): tambahkan `require` atau `expect_none` ke 38 langkah realtime yang dicetak
  `--check` ("realtime tanpa asersi per sisi"): `desk/realtime/*`, `desk/limited/realtime_{doc,list}` (S12),
  `desk/limited/submit_cancel#9`, `write/linked/cancel_all_{hash,submittable}` (S8), `write/file/upload_admin#2`
  (S10). Sesudah semuanya beres, ORCH/G2 menjadikan daftar itu fatal di `main.rs` (`realtime_without_assertion`).
- **S8**: `e2e/tests/desk-user-perm.spec.ts` belum memakai `logout(page)` di `afterEach` dan `apiToken(...)
  .cancelAndDelete` untuk pembersihan (hunk B-9).
- **S16**: akar flake E2E `user_limited` belum diketahui; kandidat di K-G1-6 (`decisions.md`) dan `handoff-wave1.md`
  bagian 8 butir 7.
- **ORCH**: aturan sementara K-G1-4 (ulang dbdiff penuh satu kali untuk token `[a-v]` 10 karakter) bisa dicabut
  sesudah `65e37f3`; konvensi lama K-G1-5 (langkah token di akhir skenario) tidak perlu lagi sesudah `f23d700`.
  `scripts/ci-e2e-report-test.sh` layak dipasang di tahap cepat `ci.sh`. B-8, C-1, C-2, C-3, C-4, C-6 masuk prompt
  tahap M7 (C-4 butuh verifikasi tulis di jendela G2; C-6 bisa diambil S14).

## Isu terbuka

- Pesan commit `4006037` menyebut FR-WWW-1 yang tidak ada di SPEC; FR yang benar FR-DESK-1. Tidak bisa diperbaiki
  tanpa amend (dilarang); dicatat di sini dan di review bagian 5.
- `--check` belum fatal untuk langkah realtime tanpa asersi (lihat permintaan S12).
- Pemeriksaan akhir 12 Des 2026 (HEAD `780e1e4` + perubahan tahap lain yang belum di-commit di working tree):
  `cargo clippy --workspace --all-targets -D warnings` bersih, `cargo deny check` bersih, `cargo test --workspace
  --no-fail-fast` 77 target lulus, `karat-difftest --check scenarios` rc 0 (467 skenario). Dua kegagalan bukan milik
  G1-fix:
  - `cargo fmt --check` gagal hanya di `crates/karat-doc/src/file/zip.rs` (berkas S10 yang belum di-commit);
    `cargo fmt --check` pada worktree bersih HEAD lulus.
  - `stub_registry::registri_dan_kode_sinkron_dua_arah` (juga dengan `KARAT_STUB_GATE=M3`) gagal di HEAD: penanda
    `STUB S-DOC-12` di `crates/karat-doc/src/file/ops.rs` dan `STUB S-HTTP-02` di `crates/karat-desk/src/file_api.rs`
    (commit S10 `c25ef9f` dan sesudahnya) belum ada di kolom Lokasi `docs/stubs.md`. Untuk S10 atau agen gerbang.

## Tindakan ke oracle (untuk ORCH)

- Golden A-3: bench console oracle dalam transaksi yang di-rollback (`UPDATE tabReport SET disabled=1` untuk
  `kt4-report%`, `get_list("Number Card")` sebagai `user_limited` → `ProgrammingError` 1064); rollback diverifikasi,
  berkas probe di container dihapus.
- Run oracle vs Karat tanpa pemulihan: `read/perm/desk_doctypes_*`, `www/not_found` (baca saja),
  `write/harness/multipart_echo` sisi oracle (File `e2e-...` dibuat lalu dihapus, diverifikasi).
- `karat-difftest counters` baca saja (18 entri, tidak bergeser). Tidak ada login browser ke oracle; akses lain lewat
  API key `user_limited`/`user_perm` (tanpa sesi).

## Jumlah baris produksi

Dihitung dari diff commit G1-fix, tanpa blok `#[cfg(test)]`, termasuk komentar: **kode produksi Karat ±+114/−27**
(`karat-desk/src/nav/workspaces.rs` +105/−22, `karat-perm/src/hooks/desk.rs` +9/−5 komentar). Harness
`karat-difftest` (alat uji) +336/−19. Uji: `nav_db.rs` +70, `perm_db.rs` (uji 1064), uji unit dbdiff/runner/sio/
scenario/guard, `commit-own-test.sh` kasus 10–11, `ci-e2e-report-test.sh`.
