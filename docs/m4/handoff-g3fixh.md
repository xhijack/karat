# Serah terima G3-fix-h (gelombang 4): harness, CI, dan alat

Agen G3-fix-h, 12 Desember 2026. Port 18514 (proses kedua 18614), DB `karat_m4g3h` (dibersihkan di akhir). Acuan:
[plan.md](plan.md) M4-D3, M4-D4, M4-D20, M4-D21; keputusan K-G3-6 dan K-G3-7 ([decisions.md](decisions.md)); temuan
review G3 A-5, B-2, E-1, E-2, E-4 ([review-g3.md](review-g3.md)). Commit hanya lewat
`scripts/commit-own.sh -s G3-fix-h` (baris G3-fix-h di [owners.tsv](owners.tsv)).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| K-G3-7: opsi skema `forbid` realtime, 8 langkah R2 | selesai | `4a40fb6` |
| E-1: teardown me-logout setiap sesi, juga skenario Guest | selesai | `51d845e` |
| B-2: penanda aset di luar `var/assets` | selesai (langkah skenario 404 ditambah G3-fix `aa19c45`, lulus oracle vs Karat pribadi) | `32ebc50` |
| E-4: H9 log B hanya bila spec dua proses terpilih | selesai | `f3e2d66` |
| K-G3-6 dan E-2: e2e-oracle paralel dengan rust, tahap ber-process group sendiri | selesai (run penuh oleh G4) | `d9fbc0f` |
| A-5: penjaga seed oracle hidup | selesai | `e2bfae9` |
| Handoff, pemeriksaan akhir, pembersihan | selesai | (commit ini) |

## 1. K-G3-7: `forbid` untuk langkah realtime

Permintaan R2 [handoff-s15.md](handoff-s15.md): skema lama tidak bisa menyatakan "wajib X dan tidak boleh Y" dalam
satu langkah.

- Skema: `realtime.forbid: [nama…]` (`crates/karat-difftest/src/scenario.rs:RealtimeStep.forbid`, validasi
  `validate_realtime_forbid`). Aturannya:
  - wajib bersama `require`, karena larangan saja lulus palsu bila subscribe gagal (K-G2-12);
  - tidak boleh bersama `expect_none`;
  - nama tidak kosong dan tidak ganda;
  - himpunan bagian `expect_events` bila daftar itu diisi;
  - tidak beririsan dengan `require`;
  - `within_ms` ≥ `sio::DEFAULT_QUIET_MS` (500), sama dengan `expect_none`.

  Bentuk yang salah ditolak `--check` dan setiap run. Kunci yang salah eja (`forbidden`) ditolak saat dimuat
  (`deny_unknown_fields`).
- Klien: `sio.rs:observe` tidak berhenti dini untuk langkah ber-`forbid`, jadi event terlarang yang datang terlambat
  di dalam `within_ms` tetap tertangkap. `sio::check_arrivals` gagal per sisi dengan pesan
  `realtime forbid: event terlarang [...] tiba dalam N ms`, walau kedua sisi sama.
- Uji:
  - `scenario.rs:realtime_forbid_rules`: 3 bentuk sah, 8 bentuk tolak, salah eja;
  - `tests/sio_client.rs:forbid_menangkap_event_terlarang_yang_terlambat`:
    - `doc_viewers` yang terlambat 600 ms, sesudah jendela tenang, tertangkap;
    - event sesudah `within_ms` tidak tertangkap;
    - tanpa event terlarang, langkah menunggu penuh;
    - berhenti dini dimatikan oleh `forbid` sendiri;
    - event terlarang yang langsung tiba juga tertangkap.

    Mutasi yang mengembalikan berhenti dini menggagalkan uji ini.
- Delapan langkah daftar R2 (semuanya skenario shared):

  | Skenario | Langkah | `forbid` |
  | --- | --- | --- |
  | `desk/realtime/doc_list_update` | #1, #4 | `doc_update` |
  | `desk/realtime/if_owner_share` | #2 | `doc_update` |
  | `desk/realtime/no_event` | #5 | `list_update` |
  | `desk/realtime/attachment_docinfo` | #2 | `doc_update` |
  | `desk/limited/realtime_doc` | #2, #4 | `doc_viewers` |
  | `desk/limited/realtime_list` | #2 | `doc_update` |

  Nilainya diambil dari self-check oracle hidup berdump (6 skenario, 39 PASS; event yang diterima di setiap langkah
  persis event `require`). Oracle vs Karat pribadi: 6/6 (39 PASS). Uji negatif: salinan `doc_list_update` #4 dengan
  `as: user_limited` gagal "realtime forbid: event terlarang [doc_update]" di kedua sisi.
- Skenario `isolation: reset` untuk jendela G4: tidak ada. Kedelapan langkah ada di skenario shared, dan tidak ada
  skenario reset yang memakai `forbid`.

## 2. Review G3 E-1: teardown logout

- `runner.rs:Side.sessions` (`SeenSession { sid, csrf }`) mencatat setiap `sid` non-Guest dari `Set-Cookie`
  (`apply_set_cookies`). Sumbernya login setup, langkah skenario, dan langkah ber-`Cookie` eksplisit. Untuk setiap sid
  disimpan token CSRF terakhir yang terlihat.
- `teardown_logout` me-logout semua sesi itu satu per satu lewat `logout_session` (bila 400, token diambil dari
  `/desk`). Sesi jar sekarang dikirim dengan jar penuh; sesi lain hanya dengan `sid=<sid>`.
- Syarat `sc.user() != "Guest"` dihapus di `run_scenario`, `record_side`, dan `close_session`.
- Socket `realtime.as` memakai `Side::fresh_session`, jadi teardown socket tidak me-logout sesi skenario.
- Uji: `teardown_logout_semua_sesi_juga_skenario_guest`.
- Bukti pada Karat pribadi `karat_m4g3h`:
  - repro review (`desk/login`, `desk/login_json`, `auth/session_expired`, `auth/login_variants`,
    `desk/boot_user_limited`): `tabSessions` 0 sesudah run. Review mencatat Administrator 12.
  - oracle vs Karat: sesi Administrator di oracle 0 sebelum dan sesudah run.
  - `auth/` dan `www/` Karat vs Karat: 41/41, sesi 0.

## 3. Review G3 B-2: penanda aset

`scripts/karat-env.sh` memindahkan penanda ke `var/.assets-tag` dan `var/.assets-node_modules-tag`.

- Penanda lama di `var/assets` dipindah sekali tanpa menyalin ulang aset, lalu dihapus.
- Salinan aset baru lebih dulu membuang penanda 1b, sehingga node_modules tetap disalin ulang.
- Bukti: `karat-env.sh` dijalankan dua kali tanpa FORCE dan tidak ada langkah salin. `/assets/.tag` dan
  `/assets/.node_modules` di Karat 404 dengan body sama dengan oracle.
- Langkah 13 dan 14 `read/file/node_modules` (G3-fix `aa19c45`) lulus oracle vs Karat pribadi.

`var/assets` bersama sudah dimigrasi oleh run di atas; agen lain tidak perlu berbuat apa-apa.

## 4. Review G3 E-4: H9 run difilter

- `scripts/e2e-karat.sh:h9_two_process_selected` menentukan apakah spec dua proses terpilih:
  - tanpa argumen (CI): selalu terpilih;
  - dengan argumen: diperiksa dengan `npx playwright test --list --project=reach --project=www --project=desk "$@"`;
  - bila `--list` gagal: dianggap terpilih.
- `h9_scan` mengumpulkan isu H9. Butir `Karat M1:` selalu berlaku; butir log B hanya bila
  `desk-realtime-two.spec.ts` terpilih. Bila dilewati, skrip mencetak `H9: log B dilewati (...)` dan menulis
  `h9_b_skipped 1` di `m4-report.txt`.
- Uji: `scripts/ci-e2e-report-test.sh` kasus 4 (11 cek; total 26 lulus).
- Bukti dengan `KARAT_MILESTONE=M4` pada Karat pribadi:
  - `--grep www-login`: rc 0, `h9_b_skipped 1`;
  - `--grep 'dua proses'`: rc 0, log B memuat `/socket.io` dan getdoc.

## 5. K-G3-6 dan review G3 E-2: `scripts/ci.sh`

- Urutan `full`: `oracle rust e2e-oracle audit difftest e2e-karat`.
- `run_stages` memasangkan dua tahap lewat `pair_of`: `difftest`/`e2e-karat` (K-G2-10) dan `rust`/`e2e-oracle`
  (K-G3-6). Pasangan dijalankan `run_pair A B`: B di latar belakang (`prepare_pair B` serial lebih dulu, `pair_stage B`
  dengan env-nya), A di latar depan (`KARAT_NO_BUILD=1` hanya untuk difftest). `CI_SERIAL=1` tetap serial penuh.
- Kedua tahap tidak berbagi DB site:
  - rust: `karat_citest`, Redis berprefiks uji, port smoke 18021;
  - e2e-oracle: oracle hidup di jendela.

  Sumber bersamanya hanya CPU, MariaDB (`max_connections` 151; G3 mencatat puncak 51), dan pembacaan container
  oracle oleh `karat-env.sh` dan `gen-mimetypes.sh`.
- E-2: setiap tahap berjalan lewat `start_group` di process group sendiri (`set -m` sesaat; job control mati di dalam
  subshell, jadi anak tahap tetap satu group), dengan stdin `/dev/null`. `wait_group` menunggunya.

  `install_traps` memasang: EXIT memanggil `close_window`; INT keluar 130; TERM keluar 143. `close_window` memanggil
  `kill_groups`: SIGTERM ke setiap group yang masih hidup, tunggu paling lama `CI_KILL_GRACE` (10) detik, SIGKILL ke
  group dan pemimpinnya, lalu reap. Sesudah itu jendela oracle dilepas.
- Uji: `scripts/ci-parallel-test.sh` (55 cek, ±25 detik).
  - Kasus 5 (rust bersama e2e-oracle): tumpang tindih; log dan env terpisah; gagal salah satu atau keduanya; CI_SERIAL;
    urutan terbalik berjalan serial; urutan `full` dibaca dari ci.sh dan dijalankan dengan enam tahap tiruan.
  - Kasus 6 (`kill -TERM` ke ci.sh tiruan yang memakai fungsi dan trap asli): cucu ber-penanda habis dalam 3 detik,
    trap EXIT skrip anak dan penutupan jendela berjalan, rc 143. Diuji saat pasangan berjalan dan saat satu tahap
    latar depan berjalan.

  Mutasi tanpa `set -m` gagal 4 cek (cucu tertinggal seperti temuan). Mutasi tanpa pasangan rust gagal 3 cek.
- Run penuh (`KARAT_MILESTONE=M4 scripts/ci.sh full`) dan pengukuran waktunya: G4.

## 6. Review G3 A-5: penjaga seed

- `guard.rs:read_counters` kini juga merekam:
  - jenis `seed`, satu entri per tabel seed: semua `tabKT %`, ditambah `SEED_EXTRA_TABLES` (Custom Icon, DocShare,
    Number Card, Report, User Permission). Nilainya `<ada>/<terdaftar> <BIT_XOR(CRC32(name|modified))>` atas dokumen di
    `crates/karat-difftest/data/seed-docs.txt` (350 dokumen, 32 tabel);
  - jenis `rows` "User Permission (jumlah baris)".

  Semua pemakai `counters` ikut: `scripts/difftest.sh` tanpa pemulihan, `finalize_oracle` di ci.sh (oracle yang baru
  dipulihkan dibandingkan dengan DB pristine), dan rekaman gerbang.
- Penjaga yang sama juga berjalan di `karat-difftest` sendiri (`main.rs`, variabel `live_guard`). Syaratnya: run
  skenario ke oracle hidup dengan `--oracle-db` dan tanpa `DIFFTEST_RESTORE=all`. Pelanggaran: "GAGAL: counter/seed
  oracle bergeser ...", exit 1.
- `e2e/tests/global-setup.ts` (Playwright `TARGET=oracle` di luar CI) memakai daftar dan rumus yang sama dalam satu
  query.
- Daftar dibangkitkan ulang dengan `karat-difftest seed-docs --db <URL DB yang baru dipulihkan dari snapshot>`, dan
  diperiksa dengan `--check`.
- Uji unit: `daftar_seed_ter_commit_sah`, `daftar_seed_menolak_baris_salah`,
  `pergeseran_seed_terlihat_di_counter_drift`, `jejak_baris_terlarang_ikut_pergeseran`.
- Bukti:
  - oracle hidup saat ini sama dengan snapshot (51 entri, `counters --compare` dengan rekaman DB pribadi yang baru
    dipulihkan);
  - repro review A-5 (skenario shared `write/report/zz_review_seed_mutation` di salinan scratch, dijalankan hanya ke
    Karat pribadi sebagai sisi "oracle" dengan `--oracle-db` DB pribadi): skenario lulus 2/2, run gagal dengan
    `seed `tabKT Simple`: 46/46 … -> 45/46 …` dan `seed `tabReport`: 12/12 … -> 12/12 …`;
  - digest TypeScript sama dengan digest Rust;
  - Playwright `www-login` ke oracle hidup lewat `scripts/e2e-oracle-local.sh`: 49 nilai direkam, tidak bergeser.
- `--check` tidak menolak bentuk ini secara statis. Langkah tulis atas seed yang memang diharapkan ditolak sah, mis.
  `write/report/save_report_limited_reject`, dan menandai semuanya berarti menyunting skenario tahap lain. Saran
  "deny_check" pada temuan bersifat opsional; penjaganya dipasang saat run.

## Antarmuka nyata (tambahan aditif, tanpa perubahan signature `interfaces.md`)

```rust
// crates/karat-difftest/src/scenario.rs
pub struct RealtimeStep { /* … */ pub forbid: Vec<String> }        // K-G3-7
// crates/karat-difftest/src/sio.rs: check_arrivals(step, kept) juga memeriksa forbid (signature tetap)
// crates/karat-difftest/src/guard.rs (review G3 A-5)
pub const KIND_SEED: &str = "seed";
pub const SEED_DOCS: &str;  pub const SEED_DOCS_PATH: &str;  pub const SEED_EXTRA_TABLES: [&str; 5];
pub struct SeedList { pub tables: BTreeMap<String, Vec<String>> }   // parse, embedded, render, len
pub fn is_seed_table(table: &str) -> bool;
pub async fn read_seed_digests(conn: &mut MySqlConnection, seeds: &SeedList) -> Result<Vec<(String, String)>, GuardError>;
pub async fn read_seed_list(conn: &mut MySqlConnection) -> Result<SeedList, GuardError>;
```

CLI baru: `karat-difftest seed-docs [--db URL] [--out FILE] [--check]`. Skrip:

- `scripts/ci.sh`: `start_group`, `wait_group`, `group_alive`, `kill_groups`, `install_traps`, `pair_of`,
  `pair_stage`; `prepare_pair` kini menerima argumen tahap;
- `scripts/e2e-karat.sh`: `h9_two_process_selected`, `h9_scan`;
- `e2e/tests/global-setup.ts`: `seedDocs`, `seedDigests`.

## Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test -p karat-difftest                       # termasuk realtime_forbid_rules, sio_client forbid, teardown, seed
target/debug/karat-difftest --check scenarios
scripts/ci-parallel-test.sh                        # K-G3-6, E-2 (±25 dtk)
scripts/ci-e2e-report-test.sh                      # E-4 kasus 4
target/debug/karat-difftest seed-docs --db mysql://root:karat-oracle@127.0.0.1:3320/<db-baru-dari-snapshot> --check
# realtime forbid, oracle hidup vs Karat pribadi (shared):
target/debug/karat-difftest scenarios --karat-url http://127.0.0.1:<port> --karat-sites var/sites-<db> --milestone M4 \
  --only-exact desk/realtime/doc_list_update --only-exact desk/realtime/if_owner_share --only-exact desk/realtime/no_event \
  --only-exact desk/realtime/attachment_docinfo --only-exact desk/limited/realtime_doc --only-exact desk/limited/realtime_list
```

## Skenario

- Diubah (shared, `forbid`): `desk/realtime/{doc_list_update, if_owner_share, no_event, attachment_docinfo}`,
  `desk/limited/{realtime_doc, realtime_list}`.
- Skenario `isolation: reset` untuk jendela G4: tidak ada yang baru.

## Registri

Tidak ada perubahan baris stub atau DEV.

## Upstream map

Tidak ada baris baru. Semua perubahan ada di harness dan CI; rujukan upstream perilaku yang ditiru harness (logout
`frappe/handler.py:logout`, `frappe/sessions.py:Session.start`, `realtime/handlers.js:notify_subscribed_doc_users`)
ada di komentar kode dan pesan commit.

## Untuk G4

1. Jalankan `KARAT_MILESTONE=M4 scripts/ci.sh full` dengan urutan baru, lalu ukur:
   - waktu `rust` dan `e2e-oracle` (sekarang paralel) dibanding G3: rust 121 dtk, e2e-oracle 127 dtk;
   - apakah e2e-oracle flake karena beban CPU rust. Bila flake, `CI_SERIAL=1` tetap tersedia.
2. Rekaman counter gerbang "sebelum jendela" kini memuat entri `seed`. Bila oracle hidup sudah bergeser (seed diubah
   agen) sebelum jendela, `--compare` sesudah pemulihan akan menunjukkannya; itu temuan, bukan kegagalan pemulihan.
   Rekaman dari biner lama (tanpa `seed`) jangan dibandingkan dengan biner baru: kunci baru dihitung sebagai
   pergeseran.
3. Setiap kali fixture atau snapshot berubah, bangkitkan ulang `seed-docs.txt` (di samping `counter-doctypes.txt`).
4. `karat-difftest` dengan `--oracle-db` tanpa `DIFFTEST_RESTORE=all` kini merekam dan membandingkan counter/seed
   sendiri. Pemanggilan `scripts/difftest.sh` dengan `DIFFTEST_RESTORE=0` jadi memeriksa dua kali (harmless, ±30 ms).

## Ukuran

Plan bagian 8 tidak memuat perkiraan untuk G3-fix-h (perbaikan gerbang).

- Rust produksi (di luar modul `#[cfg(test)]`, tanpa `tests/` dan `data/`): **+440 / −28**, semuanya harness
  `crates/karat-difftest` (`scenario.rs`, `sio.rs`, `runner.rs`, `guard.rs`, `main.rs`). Uji di `src`: +217;
  `tests/`: +98. Data: `seed-docs.txt` 355 baris (dibangkitkan).
- Skrip:
  - `ci.sh` +146 / −50;
  - `ci-parallel-test.sh` +140 / −8;
  - `ci-e2e-report-test.sh` +57;
  - `e2e-karat.sh` +46 / −12;
  - `karat-env.sh` +27 / −5;
  - `difftest.sh` +4 / −3;
  - `e2e-oracle-local.sh` +2 / −1.
- Lainnya: `e2e/tests/global-setup.ts` +42 / −3; `docs/difftest.md` ±40; 6 skenario +8.

## Pemeriksaan akhir

(diisi di commit terakhir)
