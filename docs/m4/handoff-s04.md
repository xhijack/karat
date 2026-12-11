# M4 S4: harness II (socket.io polling, E2E) dan spike socketioxide

Tahap S4 gelombang 1 (docs/m4/plan.md bagian 3.2 "S4 Harness II", M4-D1, M4-D2, M4-D3, M4-D12, M4-D21 b/c).
Port 18304/18404, DB `karat_m4s04` (dihapus di akhir tahap). Tidak ada dependency baru, stub, atau deviasi.

## Commit

| Commit | Isi |
| --- | --- |
| `8a7a550` | H4: `crates/karat-difftest/src/sio.rs` (klien engine.io v4 polling, `sio::run_step`), `tests/sio_client.rs`, baris `pub mod sio;` |
| `95a53a6` | Spike socketioxide 0.19.1: `docs/m4/handoff-spike-sio.md` |
| `9284c3d` | Self-test `scenarios/write/harness/realtime_poll.yaml`, uji hidup `tests/sio_live.rs` |
| `8ce8a01` | H9: `scripts/e2e-karat.sh` dua proses, `e2e/scripts/run-tagged.sh` (tag `@M4`), baris `e2e` Makefile |
| `b4b37ee` | `e2e/tests/helpers.ts`, `e2e/tests/global-setup.ts` (penjaga counter), `e2e/playwright.config.ts`, `scripts/e2e-oracle-local.sh` |
| `6f30820` | Draf spec `@M4` `desk-user-limited`, `desk-user-perm`; generator `npm run gen-data`; `e2e/tests/data/*` |

Bagian "Langkah realtime (socket.io polling, H4)" di `docs/difftest.md` (milik S4) ikut masuk commit S3 `7ccd18a`,
karena S3 meng-commit berkas itu utuh saat bagian S4 sudah ada di working tree. Isinya milik S4 dan sudah final.

## Antarmuka (path:fungsi)

### Harness Rust (`crates/karat-difftest`)

- `src/sio.rs:run_step(&RealtimeStep, &SideCtx) -> StepResult`: signature M4-D1, dipanggil
  `runner.rs:run_realtime` (S3 menyambungkannya di HEAD). Buka socket polling ke `/<Host>` dengan
  `ctx.socket_cookie` (tanpa cookie: `sid=Guest`), emit `subscribe` berjeda, kirim `ctx.trigger`, kumpulkan event
  sesudah pemicu yang lolos `expect_events`/`match` sampai `within_ms` setelah respons. Event menjadi
  `{"event", "data"}`.
- `src/sio.rs:run_step_with(step, ctx, Pacing)`: sama, dengan jeda eksplisit (uji).
- `src/sio.rs:Pacing::from_env()`: `DIFFTEST_SIO_GAP_MS` (bawaan 400; jeda sesudah setiap subscribe) dan
  `DIFFTEST_SIO_QUIET_MS` (bawaan 500; `0` = selalu tunggu `within_ms` penuh).
- `src/sio.rs:Socket::{connect, emit, events, event_count, ended, close}`: klien tingkat rendah untuk S12
  (mis. uji dua proses tanpa runner). `connect` membalas ping sebelum ack CONNECT (jebakan 12) dan gagal dengan
  `SioError::ConnectRejected` untuk `44`.
- `src/sio.rs:{split_payload, parse_sio, encode_connect, encode_disconnect, encode_event, site_namespace,
  EventFilter, Received::to_value, wire_value}`: fungsi murni parser/encoder (engine.io-parser v4
  `decodePayload`, socket.io-parser `encodeAsString`/`decodeString`).
- `tests/sio_client.rs`: server engine.io tiruan di loopback (tanpa oracle, jalan di `make check`).
- `tests/sio_live.rs`: uji hidup tanpa runner, dilewati kecuali `DIFFTEST_SIO_LIVE_URL` diisi
  (`DIFFTEST_SIO_LIVE_HOST`, `DIFFTEST_SIO_LIVE_PWD`). Mematok `doc_update` lalu `list_update` untuk PUT dan
  DELETE, dan Guest yang `doctype_subscribe` KT Simple tidak menerima apa pun. S12 bisa menjalankannya ke Karat
  pribadi sebagai uji penerimaan pertama.

### E2E (`e2e/`, `scripts/`)

- `e2e/tests/helpers.ts`: `login(page, user)` (`User` atau kunci `admin|limited|perm|website`),
  `loginApi(context, user)`, `watchErrors(page, {allow})` (array error tak terduga; `.allowed` berisi error yang
  diizinkan; respons >= 500 tidak pernah diizinkan), `collectSocketFrames(page)` (`frames`, `events(event, dir)`,
  `waitFor(event, {dir, where, timeout})`; websocket dan polling), `parseSocketEvent(packet)`,
  `apiAs(context)` (`call`, `get`, `deleteDoc` dengan CSRF dari `frappe.csrf_token`), `csrfToken(context)`,
  `requireSecondProcess()` (oracle: URL yang sama; karat: `KARAT_URL_B`, gagal bila kosong atau proses sama),
  `baseUrlFor(target)`, `recordMethods(page)` (aktif bila `E2E_RECORD_METHODS` berisi path), konstanta `ADMIN`,
  `USER_LIMITED`, `USER_PERM`, `USER_WEBSITE`, `TARGET`.
- `e2e/tests/global-setup.ts`: `guardEnabled(env)`, `snapshotCounters(db)`, `diffCounters(before, after)`,
  `oracleDb()`. Aktif untuk `TARGET=oracle` tanpa `CI=1` (`E2E_COUNTER_GUARD=1` memaksa, `0` mematikan). Yang
  direkam: `tabSeries`, counter Document Naming Rule, `next_not_cached_value` semua SEQUENCE, dan jumlah baris
  `tabDashboard Settings`. Teardown gagal "counter oracle bergeser".
- `scripts/e2e-oracle-local.sh [argumen playwright]`: `oracle_lock_shared`, `flock` eksklusif
  `/tmp/karat-e2e-oracle.lock` (`E2E_ORACLE_LOCK`, tunggu `E2E_ORACLE_LOCK_WAIT` bawaan 1800 detik), lalu
  `TARGET=oracle E2E_COUNTER_GUARD=1 npx playwright test`. Tanpa argumen: `--project=desk --grep @M4`.
- `e2e/scripts/run-tagged.sh [argumen]` (dipakai `make e2e` dan `e2e-karat.sh`): bergerbang penuh bila
  `TARGET=oracle` atau `KARAT_MILESTONE >= M4`; selain itu `--grep-invert @M4` bergerbang lalu `--grep @M4` mode
  laporan. `E2E_M4_REPORT=<file>` menulis `target`, `milestone`, `mode`, `gating_rc`, `m4_rc`, `m4_passed`,
  `m4_failed`, `m4_flaky`, `m4_skipped`, dan `m4_fail<TAB><judul>`.
- `scripts/e2e-karat.sh`: env baru `E2E_KARAT_PORT_B` (bawaan 8023), `E2E_KARAT_LOG_DIR` (bawaan
  `target/e2e-karat`), `KARAT_MILESTONE` (bawaan M3). Ringkasan `<log dir>/m4-report.txt` ditambah `h9_mode`,
  `h9_issues`, `h9_issue<TAB>…`. Format ini sudah dibaca `scripts/ci.sh` S3 (`summary_get`).
- `npm run gen-data` (`e2e/scripts/gen-data.sh`): dua run lewat `e2e-oracle-local.sh`. Run pertama project
  `gen-data` (`E2E_GEN_DATA=1`) menulis `limited-can-read.json` dan `limited-sidebar.json`. Run kedua menjalankan
  semua spec `@M4` dengan `E2E_RECORD_METHODS`, lalu `aggregate-methods.mjs` menulis `oracle-methods.json`.

## Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test -p karat-difftest --lib sio:: && cargo test -p karat-difftest --test sio_client
# hidup, oracle (kunci bersama):
bash -c 'source scripts/harness.sh; oracle_lock_shared && DIFFTEST_SIO_LIVE_URL=http://127.0.0.1:8020 \
  DIFFTEST_SIO_LIVE_HOST=oracle.localhost cargo test -p karat-difftest --test sio_live -- --nocapture'
# self-test runner (tanpa pemulihan, penjaga counter difftest.sh):
scripts/difftest.sh --self-check --only write/harness/realtime_poll --repeat 2
# oracle vs Karat pribadi:
DIFFTEST_RESTORE=karat DIFFTEST_DB=karat_m4sNN DIFFTEST_SITES_DIR=var/sites-karat_m4sNN DIFFTEST_PORT=183NN \
  scripts/difftest.sh --only write/harness/realtime_poll
# draf spec ke oracle hidup:
scripts/e2e-oracle-local.sh            # = --project=desk --grep @M4
# e2e Karat dengan DB pribadi:
E2E_KARAT_DB=karat_m4sNN E2E_KARAT_SITES_DIR=var/sites-karat_m4sNN E2E_KARAT_FORCE=0 E2E_KARAT_PORT=183NN \
  E2E_KARAT_PORT_B=184NN E2E_KARAT_LOG_DIR=<scratch> KARAT_DB_MAX_CONNECTIONS=4 scripts/e2e-karat.sh
```

Hasil di tahap ini (11 Des 2026):

- Unit `sio::` 6/6. `sio_client` 5/5. `sio_live` terhadap oracle lulus 3/3 (±5,3 detik). Dokumen
  `e2e-…-sio-live` terhapus.
- `difftest.sh --self-check --only write/harness/realtime_poll --repeat 2`: 2/2 lulus (6 PASS) dan counter tetap.
  `realtime` berisi `doc_update` dan `list_update`, sudah dicek lewat `--dump`.
- Oracle vs Karat pribadi: langkah 2 dan 3 FAIL `realtime[0..1]: hanya di oracle` (Karat menerima CONNECT, tetapi
  tidak mengirim event; S12). Di luar gerbang M3.
- `scripts/e2e-oracle-local.sh`: 3 passed, "tidak ada counter yang bergeser". tabSeries `''` 12, `KT-` 2,
  `KT-SER-2026-` 3, `KTS-` 7; DNR 0; Dashboard Settings 0.
- `scripts/e2e-karat.sh` (DB `karat_m4s04`, 18304/18404, `KARAT_NO_BUILD=1`, M3):
  - non-`@M4` bergerbang: reach, www-login ×2, desk-realtime, dan desk-slice lulus;
  - `@M4` mode laporan: 3 gagal (boot Desk `user_limited`/`user_perm` masih D-4 S-BOOT 501);
  - H9 laporan: 5 baris `Karat M1:` di log A; log B tanpa `/socket.io` dan tanpa `getdoc`, karena belum ada spec
    dua proses;
  - exit 0.

  Run kedua gagal bergerbang hanya karena spec eksplorasi sementara S7 (`www-explore.spec.ts`, yang sudah dihapus
  S7) ikut terjalankan. Run ketiga dengan `E2E_KARAT_LOG_DIR` di scratch (spec www S7 yang belum di-commit ikut
  terjalankan):
  - bergerbang 5/5 lulus;
  - `@M4` laporan 1 lulus (`www-website-user`), 5 gagal;
  - H9 laporan: 8 baris `Karat M1:` di log A, log B tanpa `/socket.io` dan `getdoc`;
  - exit 0.

## Skenario

- `scenarios/write/harness/realtime_poll.yaml` (M4, Administrator, `isolation: shared`): insert KT Simple
  `e2e-${uniq}-rt`, lalu PUT dan DELETE masing-masing dengan `realtime` (`doc_subscribe` + `doctype_subscribe`,
  `expect_events: [doc_update, list_update]`, `match: ["${n}"]`).

## Permintaan ke tahap lain dan gerbang

1. **G1, audit G12** (`e2e/tests/data/oracle-methods.json`, 20 method). Method yang dipanggil Desk `user_limited` dan
   `user_perm` di oracle, tetapi di Karat HEAD dijawab 501 `Karat M1: method …` (probe POST Administrator ke Karat
   pribadi):

   | Method | Pemilik (plan 3.2) |
   | --- | --- |
   | `frappe.desk.search.search_link` | S8 (W1) |
   | `frappe.desk.form.linked_with.get_submitted_linked_docs` | S8 (W11) |
   | `frappe.desk.form.load.get_docinfo` | S13 |
   | `upload_file` | S10 |
   | `frappe.core.api.file.get_max_file_size` | S11 |
   | `frappe.integrations.doctype.google_settings.google_settings.get_file_picker_settings` | S11 |

   `frappe.client.validate_link_and_fetch` (S8 W3) sudah terdaftar (tanpa argumen menjawab 403 seperti jalur izin),
   tetapi perilakunya belum diverifikasi spec.
2. **G1**: jalankan `npm run gen-data` (di dalam jendela: `export KARAT_ORACLE_WINDOW=…` supaya
   `oracle_lock_shared` tidak menunggu jendelanya sendiri) sesudah fixture v4, lalu commit `e2e/tests/data/**`.
   Sesudah v4, nilai bawaan `E2E_SUBMITTABLE` di `desk-user-limited.spec.ts` menjadi `KT Sub Hash` (M4-D4 c), dan
   asersi v4 acceptance 7.3 1b/1c ("KT Restricted" tanpa List dan tanpa sidebar) ditambahkan pemilik spec (S16,
   gelombang 4).
3. **S12**: `tests/sio_live.rs` dan `write/harness/realtime_poll` adalah target penerimaan pertama. Karat sekarang
   mengirim ping sebelum ack CONNECT; klien membalasnya, jadi itu tidak perlu ditiru. Spec dua proses wajib memakai
   `requireSecondProcess()` supaya H9 log B (`/socket.io`, `getdoc`) terpenuhi sejak gerbang M4.
4. **S3 / ci.sh**: sudah memakai `CI=1` dan `E2E_SUBMITTABLE="KT Submittable"` untuk `e2e-oracle`, dan membaca
   `m4-report.txt` (diperiksa di working tree S3, belum di-commit saat handoff ini ditulis).

## Registri

Tidak ada perubahan baris `docs/stubs.md` atau `docs/deviations.md` dari S4.

## Upstream map

Usulan baris untuk `docs/upstream-map.md` (digabung gerbang):

| Subsistem | File | Catatan verifikasi |
| --- | --- | --- |
| Harness realtime dan E2E (`karat-difftest::sio`, `e2e/tests/helpers.ts`, tahap S4 M4) | `public/js/frappe/socketio_client.js`, `realtime/index.js`, `realtime/handlers.js`, `realtime/middlewares/authenticate.js` (di luar `frappe/`, relatif `reference/frappe/`) | ada. Klien engine.io v4 polling meniru `socket.io-client` 4 Desk: namespace `/<sitename>`, `doc_subscribe`/`doctype_subscribe` tanpa ack, cookie `sid=Guest` tanpa sesi (`authenticate.js` menolak tanpa cookie dan header `Authorization`), Origin = Host. Paket: engine.io-parser v4 `decodePayload` (`\x1e`), socket.io-parser `encodeAsString`/`decodeString` (di luar `reference/`, protokol publik). Event dipatok dari `model/document.py::notify_update` dan `model/delete_doc.py::delete_doc`. Helper E2E: `sessions.py::get_csrf_token`, `auth.py::validate_csrf_token`, `www/login.html` (form v16) |

## Sumber daya dan pembersihan

- DB `karat_m4s04` (tanpa `_pristine` dan tanpa user DB terpisah), `var/sites-karat_m4s04`, kunci Redis
  `karat_m4s04|*`, dan proses 18304/18404 dibersihkan di akhir tahap (lihat laporan akhir S4).
- Dokumen oracle buatan S4 (`e2e-…` KT Ref Doc, File, KT Simple `…-sio-live`, `e2e-…-rt`) dihapus oleh uji
  masing-masing. Sisa jejak di oracle hidup: Deleted Document, Version, Activity Log, dan sesi (nama hash). Semuanya
  dipulihkan `restore_oracle` di jendela G1.
- Sisa spike yang belum terhapus karena izin `rm -rf` ditolak untuk agen:
  - `/mnt/01DBBA1D2B3C1F60/karat-m4-s04-spike-target` (±430 MB, bukan disk root);
  - `<scratchpad>/m4-s04/spike`.

  ORCH boleh menghapus keduanya.
- `target/e2e-karat/{karat-serve.log,karat-serve-b.log,m4-report.txt}` tertimpa run pertama S4, sebelum
  `E2E_KARAT_LOG_DIR` ada. Isinya log uji, bukan log CI yang tercatat di `history.tsv`.
