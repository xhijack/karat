# Serah terima M5 tahap S24 (gelombang 4): integrasi acceptance M5, sapuan A7, aturan 7b, `check-m5-docs.sh`, audit method

S24 adalah tahap terakhir gelombang 4 ([plan.md](plan.md) bagian 3.2 S24, M5-D19 a, M5-D23 a dan b, K-M5-8, K-M5-37,
K-M5-52, K-M5-60): spec `@M5` di dua target (OE dan Karat dua proses), sapuan A7 `e2e/tests/desk-sweep-m5.spec.ts`,
aturan 7b registri stub, pemeriksaan jangkar dan kelas semua baris, audit method Desk admin M5
(`crates/karat-cli/tests/oracle_methods.rs`), `scripts/check-m5-docs.sh` (mode kerangka, `--final`, `--self-test`) di
tahap `rust`, perluasan `todo_registry.rs`, aturan umum K-M5-52 di ADR 0003, dan penanda status empat pengecualian
yang dihapus S23. Port 19324 (proses kedua 19424), DB `karat_m5s24`, OE `SANDBOX_STAGE=s24` 19724/19824/19924 (DB OE
`karat_m5s24_oe`). Path pemilik: baris `S24` di `docs/m5/owners.tsv`. Run oracle berpemulihan semua spec `@M5` dan
rekaman audit method adalah langkah jendela G4 (bagian "Jendela G4").

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff; uji merah warisan: `oracle_methods` `REGISTER` memuat `admin` (patch handoff-s22 butir 12), penanda "baris dihapus" S-META-09, S-QUERY-05, S-DOC-15, S-WWW-09 di kedua tabel ADR 0003 (permintaan handoff-s23); aturan umum K-M5-52 di ADR 0003 | selesai | `b4a7f4d` |
| 1. Aturan 7b `stub_registry.rs` (M5-D19 a): `MILESTONE_BUTIR` per baris rentang sah, `butir_rujukan` (milestone terkecil butir yang dicakup rujukan), `langgar_7b` tegas sejak gerbang >= M5; uji `milestone_butir_sesuai_spec` (penanda SPEC per baris) dan `aturan_7b_registri_uji` (16 kasus x 6 gerbang, "M6 (`SPEC.md:411`)" gagal di M5) | selesai; `KARAT_STUB_GATE=M4` 15/15 lulus (gerbang M4 tidak berubah); `KARAT_STUB_GATE=M5` gagal di 9 baris aturan 6 dan 4 baris aturan 7b, semuanya baris tahap lain (bagian "Registri") | `6db504c` |
| 2. K-M5-37: kalimat bahasa subjek Notification Log penugasan di baris S-MISC-05 `docs/stubs.md` (`assign_to.py:notify_assignment` `_(..., lang=assigned_user.language)`; Karat `karat-doc/src/todo.rs` merangkai teks Inggris, diam, risiko diterima sampai M7); kelas D-4+diam dan jangkar M7 `SPEC.md:80` tetap | selesai | `436fa4c` |
| 3. `scripts/check-m5-docs.sh` (M5-D23 a, M5-D3, K-M5-60): mode kerangka (laporan belum ada; `--final` dan `--mode` lain menolaknya), draf, pra-stempel, final; `--self-test` 61 kasus; aturan 6 dan 7b dihitung dari tabel `MILESTONE_BUTIR`/`SPEC_SAH` yang diurai dari `stub_registry.rs` (hitungan sama dengan uji gerbang: 9 baris bertoken, 4 baris 7b); `--final` mencocokkan tiga stempel bagian 13 dengan `history.tsv` (run full M5 berturut-turut, rev sama = `rev_ci`, `total ok` <= 3.300 dtk, tanpa `rust:uji-db dilewati`, `acceptance:1..5` semua ok, `rust:check-m5-docs` bukan kerangka). Hunk `stage_rust` `scripts/ci.sh` bila `MILESTONE >= M5`: `--self-test`, lalu pemeriksa, baris `rust:check-m5-docs kerangka, ...` (disunting baca-ubah-`mv` di bawah `flock target/locks/ci.sh.lock`, M5-D22 f) | selesai; mode kerangka repo LULUS dengan 11 peringatan (bagian "Isu terbuka") | `4284b0d` |
| 4. `todo_registry.rs` (M5-D23 b): pindai juga `oracle/scripts/`, `oracle/apps/karat_fixtures/`, `e2e/scripts/` (`DIR_DIPINDAI`, setiap direktori wajib tidak kosong); uji baru `cakupan_direktori_m5` (pohon sementara: satu pelanggaran per direktori terlapor, `oracle/compose.yaml` dan `docs/` di luar cakupan). Tidak ada pelanggaran di direktori baru | selesai; 3/3 lulus, clippy bersih | `bc358b7` |
| 5. `e2e/playwright.config.ts`: proyek `desk` memuat `error-log.spec.ts` (`testMatch: /(desk-.*\|error-log)\.spec\.ts/`), jadi ikut `make e2e`, `scripts/e2e-karat.sh` (`--project=desk`), dan CI tanpa mengubah skrip pemanggil; `--list` 30 test di 22 berkas | selesai | `2759dc8` |
| 6. Uji integrasi `@M5` di OE: `desk-password.spec.ts` gagal di OE hanya karena galat konsol "Error connecting to socket.io" (socket.io OE di port terpisah tanpa nginx; pola `error-log.spec.ts`), kelonggaran khusus `E2E_TARGET_KIND=oe` ditambah, oracle hidup dan Karat tetap tanpa kelonggaran. `scripts/ci-acceptance-map.tsv` (hunk S24): acceptance 1 `desk-custom-field.spec.ts` (1b lewat form) dan acceptance 3 `desk-jobs-scheduler.spec.ts` (Execute dan indikator; slot tepat sekali tetap `scheduler_two_procs`); `ci-stats.py --self-test` 0 gagal | selesai | `7dae66f` |
| 7. Sapuan A7 `e2e/tests/desk-sweep-m5.spec.ts` (plan bagian 5.2, K-M5-8): 5 tes `@M5`. Baca (semua target): Administrator membuka 15 list DocType M5, form User `user_limited` (grup Permissions dan Password, Change Password, Impersonate, Set User Permissions, `get_single_value` LDAP Settings), Role `KT User` (Replicate Role, Role Permissions Manager), Customize Form KT Simple (Trim Table, Reset Layout dijawab No, Reset To Defaults ditutup), SJT `sync_user_settings` (grup Actions), mention `@a` di KT Timeline, KT Queued Submit `get_latest_submissions`; `user_limited` membuka form User sendiri, list ToDo/Notification Log, mention di KT Simple. Tulis (`requireRestoredRun`): panel lonceng kedua user, Reset Password `user_perm` tanpa Email Account keluar (200, "Password Reset"), `reset_layout`, `reset_to_defaults`, Skip Next Execution. Tes statis: empat tombol jalur M6/M7 (`JALUR_M6_M7`: View Permitted Documents, View Doctype Permissions, Manage Dock, Edit Sidebar) terdaftar D-4 S-HTTP-02 berjangkar M6 di `docs/stubs.md`, tidak diklik | selesai; OE s24 5/5 lulus (run 3 dan 4), Karat dua proses `KARAT_MILESTONE=M5` 35/35 lulus bersama semua spec (H9 bersih) | `537eb21` |
| 8. Audit method Desk admin M5 (plan bagian 4.3): rekaman kedua `e2e/tests/data/oracle-methods-m5.json` (51 method dari run `@M5` proyek desk di OE s24, `E2E_RECORD_METHODS`, empat run digabung, diringkas `aggregate-methods.mjs`, `source` ditulis ulang ke `@M5`); `oracle_methods.rs` menggabungkan kedua rekaman per method (`REKAMAN`, `merge`), uji baru `rekaman_m5_memuat_method_desk_admin` (12 method admin `ADMIN_M5` wajib ada dan terdaftar), jangkar `spec` sejak `KARAT_STUB_GATE` >= M5 wajib FR M6/M7 (`check_spec_anchor(..., gate)`; kasus gerbang 0/4/5/6 di `audit_registri_palsu`). Semua 51 method terdaftar, TSV pengecualian tetap kosong. Rekaman OE untuk `desk-timeline*.spec.ts` tidak lengkap (tanpa realtime); direkam ulang di jendela G4 | selesai; `oracle_methods` 5/5 di `KARAT_STUB_GATE=M4` dan `M5`, clippy bersih | `710f318` |
| 9. Sapuan A7 bagian www (plan bagian 7, baris carry-over A7: halaman www yang ditautkan `/me`): `user_limited` membuka `/me`, memeriksa tiga tautan (`/update-password`, `/third_party_apps`, `/update-profile/<user>`), mengklik Reset Password ke `/update-password` (M5 S18) dan memicu indikator kekuatan (`test_password_strength` lewat POST `/` ber-`cmd`, `request.js` `frappe.request.url`), tanpa kirim. `/third_party_apps` (S-WWW-12 c, M7 OAuth provider `SPEC.md:81`) dan Edit Profile (Web Form `edit-profile`, S-WWW-12 d, Permanen `SPEC.md:74`) didaftar `JALUR_M6_M7` dan tidak diklik; tes statis kini menerima jangkar `Permanen` dan memeriksa kolom `kunci` di baris stub | selesai; OE s24 5/5 (run 7), Karat dua proses `KARAT_MILESTONE=M5` 5/5, log A/B/worker tanpa 5xx dan tanpa `Karat M1:` | `b4b5e9f` |
| 10. Bagian handoff 1-3, Registri (pemeriksaan jangkar/kelas semua baris, usulan teks G4 untuk 10 baris), Notice, Upstream map, Ukuran, Lingkungan, Isu terbuka (temuan baru: `admin_db` S22 bergantung urutan uji, usulan patch teruji), Jendela G4; daftar 5xx tiruan M5 (E-18). Pemeriksaan akhir: `make check` lulus, `cargo deny check` ok, `stub_registry` M4 15/15 (M5 gagal di baris tahap lain), `oracle_methods` M4/M5 5/5, tahap `rust` lokal M5 gagal hanya di `admin_db` (Isu terbuka 1 dan 2) | sebagian (tahap `rust` utuh menunggu perbaikan `admin.rs` oleh G4) | `336124f` |
| 11. Agen lanjutan ke-2: K-M5-60 di `scripts/report/ci-stats.py` (hunk anggaran; `ci-stats.py` di gelombang 4 hanya milik S24): `BUDGETS = {"M5": 3300}`, `budget_for`, `resolve_budget` (`--budget` menimpa; selain itu gerbang `--milestone` atau milestone run `full` terpilih terakhir), judul laporan menyebut gerbang, JSON `projection.budget_milestone`; ambang informatif 42 menit (`WARN`, M5-D4) tetap. `--self-test` +9 kasus | selesai; `ci-stats --self-test` 0 gagal, `ci-e2e-report-test` 105/0 | `72e0506` |
| 12. `ci-stats.py latensi-server` (hunk "jenis log" milik S24: handoff-s18 bagian 2, M5-D11 e): latensi acceptance 2 dari cap waktu sisi server, log JSON `karat serve` A dan B (span `request` `karat-http/src/lib.rs:trace_request`, akhir = `timestamp`, mulai = `timestamp - duration_ms`); per tulis A 200 (`permission_manager.add/update/remove/reset`, `savedocs`) dan per user probe B (`/api/resource/KT Restricted`): status probe terakhir sebelum commit, probe pertama yang berubah sesudahnya (latensi, jumlah probe basi); baris akhir `latensi-server<TAB><ok\|GAGAL\|belum ada><TAB><metrik>`, GAGAL bila > `--batas-ms` 2.000. `--self-test` +5 kasus (log tiruan, pecahan detik 9 digit untuk Python 3.10) | selesai; log `target/e2e-karat` run CI 18 Des (`karat-serve.log`, `karat-serve-b.log`): revoke +82 ms, grant +77 ms, cabut role +171 ms, 0 basi (sejalan dengan angka scratch S18) | `f6a56b4` |
| 13. Spec `@M5` di OE dengan realtime (syarat selesai 1; plan 3.2 S24 "OE (mode serve/worker/socketio)"): `e2e/tests/helpers.ts:routeOeSocketIo` memainkan peran blok nginx `location /socket.io` oracle hidup (polling lewat `route.fetch` dan websocket lewat `WebSocket` Node ke port socketio OE, header Origin/`X-Frappe-Site-Name` seperti nginx; tanpa Origin itu handshake polling ditolak "Invalid origin" karena GET satu origin tidak membawa Origin), dipanggil `login()`, aktif hanya dengan `E2E_TARGET_KIND=oe` + `E2E_OE_SOCKETIO_PORT=199NN`; `collectSocketFrames` membaca penyadap proksi; kelonggaran galat socket.io OE di tujuh spec dan langkah realtime e `desk-user-role` yang dilewati di OE kini hanya bila OE tanpa proksi (`oeWithoutSocketIo`). Rekaman `oracle-methods-m5.json` digabung dengan run OE berproksi: 63 method (+12: timeline, tag, assign, like, lonceng, `get_current_user_permissions`); `ADMIN_M5` 17 (+5 aksi acceptance 4) | selesai; OE s24 segar `--grep @M5` **19/19 lulus** (3,5 menit, tanpa anotasi `catatan`), termasuk `desk-timeline` (1), `desk-timeline-two` (2), dan langkah realtime e `desk-user-role`; `oracle_methods` 5/5 di `KARAT_STUB_GATE=M4` dan `M5`; regresi Karat dua proses `KARAT_MILESTONE=M5` semua spec **35/35** (5,0 menit), H9 `h9_issues 0`, `h9_m5_issues 0`, log A/B/worker nol 5xx dan nol `Karat M1:`; `latensi-server` pada log run itu: +83/+75/+189 ms, 0 basi | `28390e7` |
| 14. Pemeriksaan akhir agen lanjutan ke-2 (HEAD `28390e7`): `KARAT_MILESTONE=M5 ... scripts/ci.sh rust` (`20261219T132459Z`) GAGAL hanya di `admin_db` (`admin.rs:367:5` `left: 9 right: 2`, Isu terbuka 1, sama seperti `b4b5e9f`); langkah `stage_rust` lain ditiru dengan `--no-fail-fast` di DB `karat_m5s24` segar dan env `ci_db_test_env`: fmt, clippy `-D warnings` lulus; `cargo test --workspace --no-fail-fast` 2.022 lulus, 1 gagal (`admin_db`), 4 diabaikan; `--check scenarios`, `gen --check`, `gen-mimetypes.sh --check`, `ci-parallel-test` 182/0, `ci-e2e-report-test` 105/0, `karat-env --self-test` 7/0, `target-kind-selftest` 43/0, `check-m4-docs` 50/0 dan final LULUS, `check-m5-docs` 61/0 dan kerangka LULUS (11 peringatan); `scripts/heavy.sh make check` lulus (2.023 lulus, 0 gagal, 4 diabaikan; tanpa env uji DB); `cargo deny check` ok; `KARAT_STUB_GATE=M5` `stub_registry` 13 lulus 2 gagal (9 baris aturan 6 dan 4 baris 7b, bagian Registri, tidak berubah) | sebagian (sama dengan butir 10: menunggu G4) | (commit ini) |

## 1. Antarmuka nyata

| Item | Lokasi | Catatan |
| --- | --- | --- |
| Aturan 7b: `MILESTONE_BUTIR` (milestone per baris rentang `SPEC_SAH`), `butir_rujukan`, `langgar_7b` | `crates/karat-cli/tests/stub_registry.rs` | rujukan `SPEC.md:<a>[-<b>]` di "Dihapus di" diberi milestone terkecil butir yang dicakupnya; sejak `KARAT_STUB_GATE` >= M5 jangkar penahan wajib berbutir milestone > gerbang (M5-D19 a). Gerbang M4 tidak berubah |
| `scripts/check-m5-docs.sh [--root DIR] [--mode auto\|kerangka\|draf\|pra-stempel\|final] [--final] [--self-test]` | `scripts/check-m5-docs.sh` | mode kerangka selama `docs/m5/report.md` belum ada (`--final` dan mode eksplisit lain menolaknya); `--history` hanya dengan `CHECK_M5_DOCS_SELF_TEST=1`. Baris ringkasan terakhir: `check-m5-docs: mode <m>, registri N baris (...), ..., <k> peringatan, LULUS\|GAGAL`. Tabel aturan 6/7b diurai dari `stub_registry.rs`, jadi angka sama dengan uji gerbang |
| Hunk `stage_rust` `scripts/ci.sh` | `scripts/ci.sh` | bila `MILESTONE >= M5`: `check-m5-docs.sh --self-test`, lalu pemeriksa; baris `rust:check-m5-docs <ringkasan tanpa awalan>` atau `rust:check-m5-docs GAGAL` di `target/ci/history.tsv` |
| `DIR_DIPINDAI` (5 direktori) | `crates/karat-cli/tests/todo_registry.rs` | `scripts`, `e2e/tests`, `oracle/scripts`, `oracle/apps/karat_fixtures`, `e2e/scripts`; direktori kosong = gagal |
| `REKAMAN`, `ADMIN_M5`, `merge`, `check_spec_anchor(a, spec_lines, gate)`, `audit(..., gate)` | `crates/karat-cli/tests/oracle_methods.rs` | dua rekaman digabung per method; jangkar `spec` sejak gerbang >= M5 wajib M6/M7 |
| `e2e/tests/data/oracle-methods-m5.json` | data | 63 method rekaman OE `@M5` (51 dari empat run awal + 12 dari run OE berproksi socket.io; bentuk sama dengan `oracle-methods.json`; `source` memuat `@M5`) |
| `JALUR_M6_M7` (diekspor) | `e2e/tests/desk-sweep-m5.spec.ts` | `{layar, tombol, method, stub, jangkar, kunci?}`; tes statis mencocokkan `stub` dengan `docs/stubs.md` (kelas D-4, `kunci` ada di baris), `jangkar` berawalan `M6`/`M7`/`Permanen` |
| Proyek Playwright `desk` | `e2e/playwright.config.ts` | `testMatch: /(desk-.*\|error-log)\.spec\.ts/` |
| `routeOeSocketIo(context, env?)`, `oeSocketIoPort(env?)`, `oeWithoutSocketIo(env?)`; env `E2E_OE_SOCKETIO_PORT` | `e2e/tests/helpers.ts` | proksi socket.io satu origin untuk OE (peran blok nginx `location /socket.io` oracle hidup): polling lewat `context.route` + `route.fetch` ke `127.0.0.1:<port socketio OE>` dengan header Origin `http://<site>` dan `X-Frappe-Site-Name <site>` seperti nginx, websocket lewat `context.routeWebSocket` + `WebSocket` Node berheader sama; dipanggil `login()`; env hanya sah dengan `E2E_TARGET_KIND=oe` dan port `199NN` (selain itu galat). `allowSocketIo404` dan kelonggaran "Error connecting to socket.io" di tujuh spec hanya berlaku bila `oeWithoutSocketIo()`. `collectSocketFrames` juga membaca bingkai dari penyadap proksi (websocket yang di-route tidak memicu `page.on("websocket")`) |
| `latensi-server` | `scripts/report/ci-stats.py` | lihat Progres butir 12 |

Dependency: tidak ada yang baru.

## 2. Cara uji

```text
export PATH=$HOME/.cargo/bin:$PATH
KARAT_STUB_GATE=M4 scripts/heavy.sh cargo test -p karat-cli --test stub_registry     # 15/15
KARAT_STUB_GATE=M5 scripts/heavy.sh cargo test -p karat-cli --test stub_registry     # gagal: 9 baris aturan 6, 4 baris 7b (bagian Registri)
KARAT_STUB_GATE=M5 scripts/heavy.sh cargo test -p karat-cli --test oracle_methods    # 5/5 (juga M4)
scripts/heavy.sh cargo test -p karat-cli --test todo_registry                          # 3/3
scripts/check-m5-docs.sh --self-test && scripts/check-m5-docs.sh                       # 61 kasus; repo: kerangka LULUS, 11 peringatan
python3 -I scripts/report/ci-stats.py --self-test                                       # peta acceptance, anggaran, latensi
# Latensi sisi server acceptance 2 (M5-D11 e; otoritatif hanya di jendela gerbang/CI), log JSON kedua proses Karat:
python3 -I scripts/report/ci-stats.py latensi-server --a target/e2e-karat/karat-serve.log \
  --b target/e2e-karat/karat-serve-b.log [--batas-ms 2000] [--json F]
```

E2E (S24 tidak memegang jendela; OE dan Karat pribadi):

```text
# Karat dua proses, semua spec (35 test), H9 kedua log:
E2E_KARAT_PORT=19324 E2E_KARAT_PORT_B=19424 E2E_KARAT_DB=karat_m5s24 E2E_KARAT_SITES_DIR=var/sites-karat_m5s24 \
  E2E_KARAT_FORCE=1 E2E_KARAT_LOG_DIR=target/e2e-karat-s24 KARAT_MILESTONE=M5 KARAT_DB_MAX_CONNECTIONS=4 \
  scripts/res-lock.sh run playwright --label s24-karat -- scripts/heavy.sh scripts/e2e-karat.sh [tests/desk-sweep-m5.spec.ts]
# OE (serve, worker, socketio; proksi socket.io satu origin lewat E2E_OE_SOCKETIO_PORT = SANDBOX_SOCKETIO_PORT):
SANDBOX_STAGE=s24 SANDBOX_DB=karat_m5s24_oe SANDBOX_HTTP_PORT=19724 SANDBOX_REDIS_PORT=19824 \
  SANDBOX_SOCKETIO_PORT=19924 scripts/oracle-sandbox.sh serve     # lalu worker dan socketio
cd e2e && ../scripts/res-lock.sh run playwright --label s24-oe -- ../scripts/heavy.sh env TARGET=oracle \
  E2E_TARGET_KIND=oe ORACLE_URL=http://oracle.localhost:19724 E2E_OE_SOCKETIO_PORT=19924 \
  E2E_SUBMITTABLE="KT Submittable" E2E_RECORD_METHODS=<rekaman.jsonl> npx playwright test --project=desk --grep @M5
# rekaman -> data audit (aggregator menulis source "@M4"; source diganti):
node e2e/scripts/aggregate-methods.mjs <rekaman.jsonl> <keluaran.json>
```

## 3. Skenario

Tidak ada skenario difftest baru (S24 menambah spec dan uji Rust). Hasil spec `@M5` (19 test di 10 berkas) dan sapuan
A7:

| Target | Run | Hasil |
| --- | --- | --- |
| Karat dua proses `KARAT_MILESTONE=M5` (19324/19424, worker), semua spec | `e2e-karat-2` (sebelum langkah www sapuan) | **35/35 lulus** (5,1 menit); H9: kedua log bersih dari `Karat M1:`, log B memuat `/socket.io` dan `getdoc`; laporan `mode bergerbang`, `m5_mode bergerbang`, `h9_issues 0`, `h9_m5_issues 0`. Status log A dan B: 101/200/202/206/301/401/403 saja (nol 5xx) |
| Karat dua proses, `desk-sweep-m5.spec.ts` akhir | `e2e-karat-3` | **5/5**; log A/B/worker nol 5xx, nol `Karat M1:` |
| OE s24, `--grep @M5` | run 1 | 12/19; 7 gagal: `desk-password` (galat konsol socket.io OE, diperbaiki `7dae66f`), 3 tes sapuan (selektor, diperbaiki), `desk-timeline` (1) dan `desk-timeline-two` (2) |
| OE s24, `desk-password` + sapuan akhir | run 2..7 | `desk-password` 1/1; sapuan **5/5** (run 7) |
| OE s24, `desk-timeline*.spec.ts` | run 1 | tidak terverifikasi di OE tanpa proksi: menunggu `frappe.realtime.socket.connected`, padahal OE tanpa socket.io satu origin (artefak OE yang sama dengan handoff-s19) |
| OE s24 berproksi socket.io (`E2E_OE_SOCKETIO_PORT=19924`, agen lanjutan ke-2) | `oe-timeline-2`, `oe-ws-1`, `oe-ur-1`, `oe-m5-all-3` | timeline 3/3; sapuan + timeline 6/6 sesudah proksi websocket (proksi polling saja membuat `waitForLoadState("networkidle")` sapuan tidak pernah tercapai: 3 gagal di `oe-m5-all-1`); `desk-user-role` + `desk-timeline-two` 3/3 sesudah penyadap bingkai (tanpa itu langkah e gagal: websocket yang di-route tidak memicu `page.on("websocket")`, `oe-m5-all-2` 18/19); **OE segar `--grep @M5` 19/19** (`oe-m5-all-3`) |

**Daftar 5xx tiruan M5 (E-18).** E2E: nol respons >= 500 di kedua target (dijaga `watchErrors`; log Karat juga diperiksa),
nol 501, nol `Karat M1:`. Difftest (run `full` terakhir sebelum gelombang 4, `20261218T182316Z`, `6105dda`, gerbang M4;
`target/ci/<stamp>/difftest.log` baris `5xx tiruan oracle:`): 501 Karat 7 (semuanya skenario berlabel M5 di atas gerbang
M4), 5xx khusus Karat 0, tiruan 584; dari jumlah itu **40 langkah di 26 skenario berlabel M5** (dicetak dua kali di
log, sekali per sisi): `read/customize/fetch_errors` #12; `read/customize/helpers` #5, #14, #15, #17;
`read/filter_shape/between_non_ascii` #3, #4; `read/misc/get_open_count` #11, #12, #14; `read/perm_manager/misc` #11;
`read/timeline/communications` #8; `read/timeline/get_next` #16, #17; `read/timeline/mentions_search` #11;
`read/timeline/tags` #4; `read/user/user_methods` #12; `write/auth/login_lockout` #17;
`write/auth/send_login_link_rate` #2-#6; `write/auth/update_password_old` #3, #4; `write/customize/doctype_properties`
#5; `write/customize/fieldtype_change` #4; `write/customize/precision_quirk` #6; `write/jobs/error_log_insert_limited`
#4; `write/jobs/execute_event` #7, #9, #10; `write/jobs/scheduled_job_type_stop` #8; `write/jobs/skip_next_execution`
#10, #11; `write/timeline/assign_bulk` #5; `write/timeline/comment` #16; `write/timeline/comment_mention` #7;
`write/timeline/like` #13; `write/timeline/notification_read` #7; `write/timeline/share` #8. Daftar final (gerbang M5,
sesudah gelombang 4) diambil G4/S26 dari run `KARAT_MILESTONE=M5 scripts/ci.sh full` dengan cara yang sama.

## Registri

`docs/stubs.md` 66 baris (D-4 62, diam 1, D-4+diam 3; `check-m5-docs.sh`), 14 pengecualian biaya bernama. Pemeriksaan
mesin semua baris: aturan 1-9 dan 7b lewat `stub_registry.rs`. Gerbang M4: 15/15 lulus (semua baris berjangkar sah,
kelas guard benar). Gerbang M5 gagal di baris tahap lain (pemilik teks: G4, M5-D19 b dan M5-D22 a); usulan teks:

| Baris | Aturan | Usulan untuk G4 |
| --- | --- | --- |
| S-DESK-05 | 6 ("tabel controller M5") | tulis "tidak ada di tabel controller `SPEC.md:411`" |
| S-DESK-09 | 6 ("plan M5 bagian 4.2", K-M5-48) | "Dihapus di" cukup "M7 hardening (`SPEC.md:577`): masukan eksotis yang sudah fail-closed (aturan K32)"; kalimat tautan inline/gambar dan K-M5-48 pindah ke kolom Perilaku. Substansi menunggu ORCH: tautan inline dan gambar bukan masukan eksotis (FR-DESK-7, M5), jadi di gerbang M5 harus di-port atau menjadi pengecualian biaya bernama yang disetujui user |
| S-DOC-08 | 6 ("M5/M6"), 7b (`SPEC.md:411-412`) | "M6 (... controller `SPEC.md:412` ...)"; bagian User Type non-standar sudah M6 |
| S-DOC-10 | 6, 7b (`SPEC.md:355` FR-DESK-7 = M5) | sisa D-4 (hook `additional_timeline_content` app lain, judul link Single, `_seen` bukan list, `deferred_insert` saat maintenance) dijangkar ulang: hook app lain ke "Saat app" D-12 atau M6 FR-SDK-1 (`SPEC.md:383`), sisanya M7 hardening `SPEC.md:577`, atau di-port |
| S-DOC-12 | 6, 7b (`SPEC.md:411`) | bagian "M5 (daftar SPEC M5)" dihapus atau dijangkar per sisa (DocType M6 `SPEC.md:412`; hal eksotis M7 `SPEC.md:577`); G4 memeriksa apakah ada controller tabel M5 yang masih `Unported` |
| S-DOC-21 | 6 (K-M5-42, "M5 S17") | label cukup "disetujui user 16 Des 2026 (U4 a)"; rujukan K-M5-42/S17 pindah ke Perilaku |
| S-HTTP-21 | 6 ("DocType M5/M6") | "(a) ... M6 (method controller DocType di luar File, Customize Form, Role, User, `SPEC.md:412`)"; bila masih ada method whitelisted controller tabel M5 yang D-4, port atau pengecualian |
| S-HTTP-24 | 6 (bagian d "M5 ... U3 oleh S23") | S23 sudah mem-port regex Python (`pyre.rs`, S-WWW-09 dihapus): hapus bagian (d) bila kode tidak lagi memakai STUB S-HTTP-24 (d), atau jangkar M7 untuk sisa di luar subset |
| S-PERM-01 | 6 ("tabel controller M5") | "U4 b: tidak ada di tabel controller `SPEC.md:411`" |
| S-HTTP-02 | 7b (`SPEC.md:404-412` mencakup M4 `:410`) | `SPEC.md:412`; tambah kalimat K-M5-8: tombol Manage Dock (`dock.get_user_dock_layer`) dan Edit Sidebar (`custom_sidebar.get_sidebar_layer`) (editor Dock/sidebar, M4-D19, R0B-3) serta View Permitted Documents/View Doctype Permissions (`query_report.get_script`, FR-DESK-12 M6 `SPEC.md:360`) jatuh ke jalur ini; didaftar `JALUR_M6_M7` sapuan A7 |

Empat baris yang teksnya diubah G3-fix-u/j diperiksa ulang: **S-AUTH-13** (M6 email FR-JOB-4 `SPEC.md:370`, `:412`;
setup wizard FR-CLI-2 `SPEC.md:389`; kelas D-4) sah di gerbang M5; **S-DOC-20** (M7, pengecualian biaya bernama Gate 2)
sah; **S-HTTP-21** dan **S-DESK-09** tercantum di tabel di atas. Pengecualian U4 a S-DOC-21 ada di tabel ADR 0003.
U8 masih "masih ditunggu" di `decisions.md` (pemeriksa M5 menghitungnya sebagai isian S26b).

Tidak ada baris baru dari S24. Sapuan A7 tidak menemukan tombol M5 yang jatuh ke D-4: semua tombol yang diklik nyata di
Karat; empat tombol Desk jalur M6 (S-HTTP-02) dan dua tautan `/me` (S-WWW-12 c dan d) tidak diklik dan didaftar.

## Notice

Tidak ada dependency atau kode pihak ketiga baru; `THIRD_PARTY_NOTICES.md` tidak berubah oleh S24.

## Upstream map

Tidak ada perilaku upstream baru yang di-port S24 (uji, spec, skrip CI). Rujukan upstream spec sapuan ada di kepala
`e2e/tests/desk-sweep-m5.spec.ts` dan pesan commit `537eb21`, `b4b5e9f`.

## Ukuran

| Bagian | Baris |
| --- | --- |
| `scripts/check-m5-docs.sh` (±620 pemeriksa + ±320 fixture `--self-test`) | 939 |
| `scripts/ci.sh` hunk | 15 |
| `stub_registry.rs` (aturan 7b + uji) | +310 / -13 |
| `todo_registry.rs` | +99 / -22 |
| `oracle_methods.rs` | +165 / -21 |
| `e2e/tests/desk-sweep-m5.spec.ts` | 468 |
| `desk-password.spec.ts`, `playwright.config.ts`, `ci-acceptance-map.tsv` | +11 / -4 |
| ADR 0003 | +56 / -8 |
| Data `oracle-methods-m5.json` | 918 |

Perkiraan plan bagian 8 untuk S24: produksi 300-700, uji 1.100-1.600 TS, 1 spec. Produksi (skrip) ±635 di dalam
perkiraan; uji Rust ±575 dan TS ±480 (total ±1.050) di dalam batas.

## Lingkungan

Port 19324 (proses kedua 19424), DB `karat_m5s24` (`var/sites-karat_m5s24`), OE `SANDBOX_STAGE=s24`
19724/19824/19924 DB `karat_m5s24_oe`. Oracle hidup hanya dibaca (`mysql` baca `tabProperty Setter`/`tabCustom
Field`/`tabCustom DocPerm` KT Simple dan `tabWeb Form`); tidak ada dokumen `e2e-`/`research-m5-` yang dibuat di oracle
hidup. Pembersihan: lihat bagian "Isu terbuka" butir terakhir.

Agen lanjutan ke-2 (19 Des ±19.40-21.10 WIB): OE `s24` dua kali (`serve`/`worker`/`socketio`, slot `oe` lewat `res-lock.sh hold`, heartbeat latar; DB OE dipulihkan ulang dengan `down --drop` lalu `serve` untuk run akhir 19/19), Playwright lewat slot `playwright` (`res-lock.sh run`), Karat dua proses 19324/19424 DB `karat_m5s24` (`E2E_KARAT_LOG_DIR=target/e2e-karat-s24`), `ci.sh rust` dan tiruan `stage_rust` di DB `karat_m5s24`; semua perintah berat lewat `scripts/heavy.sh`, tanpa exit 137. Oracle hidup tidak disentuh selain pembacaan penjaga counter `global-setup.ts` ("tidak ada counter yang bergeser"). Pembersihan: OE `down --drop` (DB `karat_m5s24_oe` dan user-nya di-DROP, slot dilepas), heartbeat dihentikan, DB `karat_m5s24` dan user-nya di-DROP, `var/sites-karat_m5s24` dan `target/e2e-karat-s24` dihapus, `flush_karat_redis karat_m5s24`, tanpa proses, container, worktree, atau slot tersisa; berkas sementara di scratch `m5-s24` (log, rekaman jsonl, skrip debug; tanpa biner).

## Isu terbuka

1. **Uji `karat-cli` `admin_db` (S22) gagal di tahap `rust`** (temuan baru S24, untuk G4 sebelum gladi). `admin_db`
   mengandaikan DB sumber tanpa sesi Administrator lain, padahal di `cargo test --workspace` tahap `rust` uji
   `karat-auth` `auth_db` berjalan lebih dulu di DB yang sama dan meninggalkan sesi Administrator di `tabSessions`;
   backup S22 membawanya ke DB `_a5ad`, dan `set-admin-password --logout-all-sessions` (benar seperti upstream
   `clear_sessions`) mengeluarkan semuanya. `karat-cli` `admin` bukan uji berat (`CI_HEAVY_DB_TESTS`), jadi `full`
   juga menjalankannya sesudah `auth_db`. Perintah dan keluaran:
   `KARAT_MILESTONE=M5 KARAT_STUB_GATE=M4 KARAT_CI_DB=karat_m5s24 KARAT_CI_SITES_DIR=var/sites-karat_m5s24
   KARAT_CI_SMOKE_PORT=19324 KARAT_CI_SMOKE_SITES=var/sites-karat_m5s24 scripts/heavy.sh scripts/ci.sh rust` ->
   `admin_db ... FAILED`, `crates/karat-cli/tests/admin.rs:367:5` `left: 9 right: 2`, `ci: GAGAL untuk b4b5e9f`
   (`20261219T122009Z`). Sendirian di DB segar `admin_db` lulus (2/2, 54 dtk). Usulan perbaikan, diuji S24 lewat salinan
   sementara `crates/karat-cli/tests/s24_tmp_admin.rs` (tidak di-commit, sudah dihapus) di urutan `cargo test
   --workspace --no-fail-fast` yang sama (DB `karat_m5s24` segar, `KARAT_TEST_SITES`/`KARAT_TEST_DB_ROOT_PASSWORD`/
   `KARAT_TEST_REDIS` seperti `ci_db_test_env`): `admin` asli `admin_db ... FAILED` (`left: 9 right: 2`), salinan
   berpatch `admin_db ... ok`:

   ```diff
   @@ -353,6 +353,13 @@ async fn admin_db() {
        let before: u64 = env.one(logouts).parse().unwrap();
   +    // Sesi Administrator lain di DB sumber (mis. uji `karat-auth` auth_db yang berjalan lebih dulu di `cargo test
   +    // --workspace` tahap rust) ikut ter-backup dan ikut dikeluarkan `clear_sessions`.
   +    let admin_sessions: u64 = env
   +        .one("select count(*) from tabSessions where user = 'Administrator';\n")
   +        .parse()
   +        .unwrap();
   +    assert!(admin_sessions >= 2, "{admin_sessions}");
   @@ -364,7 +371,7 @@ async fn admin_db() {
   -    assert_eq!(after - before, 2);
   +    assert_eq!(after - before, admin_sessions);
   ```

2. **Tahap `rust` lokal `KARAT_MILESTONE=M5` belum lulus utuh** karena butir 1. Bagian lain tahap diperiksa terpisah:
   fmt, clippy, `cargo test --workspace` tanpa uji DB, `karat-difftest --check`/`gen --check`, drift mimetypes
   (`20261219T122400Z`, `KARAT_CI_DB_TESTS=0 KARAT_CI_ALLOW_NO_DB_TESTS=1`); run itu gagal hanya di
   `ci-parallel-test.sh` kasus "7b M4 KARAT_CI_DB_TESTS=0 ditolak" karena env `KARAT_CI_ALLOW_NO_DB_TESTS=1` milik
   run itu terwaris ke ci.sh bersarang (artefak pemanggilan, bukan cacat). Dengan env bersih: `ci-parallel-test` 182/0,
   `ci-e2e-report-test` 105/0, `karat-env --self-test` 7/0, `target-kind-selftest` 43/0, `check-m4-docs` self-test 50/0
   dan `mode final ... LULUS`, `check-m5-docs --self-test` 61/0 dan mode kerangka LULUS (11 peringatan). Uji DB
   workspace (`KARAT_MILESTONE=M5 KARAT_STUB_GATE=M4 ... scripts/heavy.sh cargo test --workspace --no-fail-fast`, DB
   segar): 2.024 lulus, 1 gagal (`-p karat-cli --test admin`, butir 1), 4 diabaikan. `cargo deny check`: advisories,
   bans, licenses, sources ok. `make check` lulus (rc 0). Smoke `karat serve` tidak dijalankan terpisah; E2E Karat
   dua proses memakai biner HEAD yang sama. Diulang agen lanjutan ke-2 di HEAD `28390e7` (Progres 14): hasil sama, satu-satunya kegagalan tahap `rust` tetap `admin_db`.
3. **`KARAT_STUB_GATE=M5`** gagal di 9 baris aturan 6 dan 4 baris aturan 7b (bagian "Registri"); semuanya teks baris
   tahap lain/G4, bukan kode S24. Run `ci.sh` lokal S24 memakai `KARAT_STUB_GATE=M4` eksplisit.
4. **Peringatan `check-m5-docs.sh` untuk S26a/G4**: E-22 belum ada di `docs/spec-errata.md` (U8 masih ditunggu); tiga
   baris putusan bench M5 di `docs/bench.md` (S25/G4); `CLAUDE.md` Status masih "67 baris ... D-4 57, diam 6, D-4+diam
   4" dan "DEV-1..46 dan DEV-54" (kenyataan: 66 baris, D-4 62, diam 1, D-4+diam 3, DEV-1..56); `CHANGELOG.md` tanpa
   bagian M5; `docs/deps.md` tanpa entri pytz (G8); `THIRD_PARTY_NOTICES.md` tanpa notice python-dateutil dan sqlparse
   (ADR 0006, dari handoff-s23) dan masih memuat "masih menunggu S23".
5. **K-M5-52, dua sisa** (ADR 0003 bagian "Aturan umum M5"): (1) endpoint `update_password` sesudah `login_as`: D-4
   S-AUTH-14 di `karat-auth/src/apps.rs:app_permission` (`get_default_path`) dan `karat-auth/src/home.rs`
   (`get_home_page`) jatuh sesudah commit `start_session`; (2) `getdoc` Error Log meng-commit `seen=1` di `onload`
   (`karat-doc/src/error_log.rs`) sebelum `get_docinfo` bisa jatuh ke D-4 S-DESK-09. Untuk review G4 lensa B/ORCH.
6. **S-DESK-09 tautan inline dan gambar** (K-M5-48): masih D-4 untuk sintaks markdown umum di FR-DESK-7 (M5); perlu
   jadwal ORCH (port atau pengecualian disetujui user) sebelum gerbang M5 tegas.
7. **`scripts/report/ci-stats.py`**: anggaran gerbang M5 kini 3.300 dtk (K-M5-60, butir Progres 11); run `full` gerbang
   M4 dan sebelumnya tetap dinilai 2.700. `check-m5-docs.sh --final` juga memakai 3.300. Komentar `scripts/ci.sh`
   baris `history_line total` ("anggaran 45 menit") di hunk bukan milik S24: untuk G4/S26.
8. **`desk-timeline*.spec.ts` di OE**: selesai oleh agen lanjutan ke-2 (Progres 13, proksi socket.io OE). Sisa: `desk-realtime.spec.ts` (M1, bukan `@M5`) memeriksa URL websocket lewat `page.on("websocket")`, yang tidak terpicu untuk websocket yang di-route, jadi spec itu tetap tidak untuk OE (di luar cakupan `@M5`).
9. **Pesan commit `7dae66f`** menyebut "FR-DESK-11" (Workflow, M6) dan "FR-JOB-2" secara keliru; FR yang benar
   FR-AUTH-6 (indikator sandi), FR-DESK-8 (acceptance 1b), FR-JOB-3 (acceptance 3). Commit tidak ditulis ulang. Pesan commit `f6a56b4` (agen lanjutan ke-2) menyebut "FR-AUTH-7" (pembatasan percobaan login) secara keliru; yang dimaksud acceptance 2 M5 (`SPEC.md:559`, controller inti kelompok M5); tidak ditulis ulang.
10. **Rekaman audit method M5** dibuat dari OE; sejak Progres 13 lengkap untuk 19 test `@M5` (63 method, termasuk method `desk-timeline*.spec.ts`). Rekaman ulang terhadap oracle berpemulihan tetap langkah jendela G4 (plan 3.2 S24).
11. **`docs/difftest.md` bagian "Helper E2E dan mode laporan `@M5`"** (bagian S3, tanpa pemilik gelombang 4; untuk G4/S26): tambah `E2E_OE_SOCKETIO_PORT=<199NN>` di baris "OE sebagai target Playwright" (proksi socket.io `routeOeSocketIo`, wajib untuk spec realtime `desk-timeline*` dan langkah e `desk-user-role` di OE) dan `oeWithoutSocketIo()` di daftar helper; baris `allowSocketIo404()` kini "hanya OE tanpa proksi". Komentar `scripts/ci.sh` `history_line total` ("anggaran 45 menit") ke 55 menit untuk M5 (K-M5-60).

## Jendela G4

Langkah jendela (S24 tidak memegang jendela; oracle berpemulihan, `KARAT_ORACLE_WINDOW` aktif supaya
`requireRestoredRun` mengizinkan tes tulis):

1. `source scripts/harness.sh; oracle_window_begin G4-m5-spec; restore_oracle` (atau di dalam
   `KARAT_MILESTONE=M5 scripts/ci.sh full`, yang sudah menjalankan semua spec `@M5` di tahap `e2e-oracle` dalam jendela).
2. Run oracle semua spec `@M5` dengan rekaman method:

   ```text
   cd e2e && E2E_RECORD_METHODS=/tmp/rec-m5.jsonl TARGET=oracle CI=1 E2E_SUBMITTABLE="KT Submittable" \
     npx playwright test --project=desk --grep @M5
   ```

   19 test di 10 berkas: `desk-password`, `error-log`, `desk-customize` (2), `desk-custom-field`, `desk-user-role`,
   `desk-my-settings` (2), `desk-timeline`, `desk-timeline-two` (2), `desk-jobs-scheduler` (3), `desk-sweep-m5` (5).
   Tes tulis sapuan meninggalkan di DB oracle: `reset_password_key` dan Error Log "Password reset email could not be
   sent" (user `user_perm`), `seen` Notification Settings Administrator dan `user_limited`, `last_execution` SJT
   `sync_user_settings`; dipulihkan `restore_oracle` penutup jendela.
3. Ringkas rekaman ke data audit, ganti `source`, lalu audit:

   ```text
   node e2e/scripts/aggregate-methods.mjs /tmp/rec-m5.jsonl e2e/tests/data/oracle-methods-m5.json
   python3 -I -c 'import json,sys; p=sys.argv[1]; d=json.load(open(p)); d["source"]="oracle berpemulihan jendela G4, page.on(response) /api/method/* semua spec @M5 proyek desk (e2e/tests/helpers.ts recordMethods, diringkas e2e/scripts/aggregate-methods.mjs)"; open(p,"w").write(json.dumps(d,indent=2,ensure_ascii=False)+"\n")' e2e/tests/data/oracle-methods-m5.json
   KARAT_STUB_GATE=M5 scripts/heavy.sh cargo test -p karat-cli --test oracle_methods
   ```

   Method baru yang tidak terdaftar menggagalkan uji (tanpa pengecualian FR M5 di gerbang M5).
4. `restore_oracle`, `verify-v5.sql` "JUMLAH BEDA" 0, `oracle_window_end`.

Di oracle berpemulihan proksi socket.io tidak dipakai (`E2E_OE_SOCKETIO_PORT` hanya untuk `E2E_TARGET_KIND=oe`; nginx frontend oracle melayani `/socket.io`). Run OE berproksi agen lanjutan ke-2 (19/19, 63 method) adalah acuan pembanding rekaman jendela.

Perkiraan: pemulihan ±1-2 menit, 19 test ±5-6 menit (Karat dua proses 35 test 5,1 menit; OE `@M5` 9 menit termasuk
timeout tiga tes timeline), ringkas dan audit < 1 menit, pemulihan penutup ±1-2 menit: **±10-12 menit**.
