# Serah terima M5 tahap S1 (gelombang 1): kontrak, kerangka lintas tahap, DEV-46, O2, dependency, review pembuka

S1 mengerjakan kontrak M5 dan pekerjaan fondasi gelombang 1 ([plan.md](plan.md) bagian 3.2 S1, M5-D1, M5-D4 O2,
M5-D20, M5-D22 e, K-M5-1..3): `docs/m5/decisions.md`, `docs/m5/interfaces.md`, kerangka lintas tahap (M5-D1),
DEV-46 (U5 K1), O2, dependency (U6), inventaris notice (K-GATE2-14), dan verifikasi review pembuka
([review-g0.md](review-g0.md)). Port 19301, DB `karat_m5s01`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff, anggota workspace `crates/karat-zxcvbn` (kosong, diisi S6) | selesai | `3835075` |
| Kerangka lintas tahap M5-D1 (`AfterCommit::Enqueue`, `Invalidate::{UserCache, DoctypeCache}`, `karat_core::jobs`, `Ctx::enqueue`, `JobSpec`, `MethodSpec::rate_limit`, `DocController::{init, perm_log_options, db_insert}`, `karat_doc::virtuals`, `DocFlags::ignore_save_passwords`). **S5, S7, S8 boleh mulai menyunting berkasnya** | selesai | `d71f456` |
| `docs/m5/decisions.md` (bagian 1, 2, 4.2, 6 plan; K-M5-1..3; Gate 2 yang berlaku; kontrak antar-tahap) | selesai | `8e362fd` |
| `docs/m5/interfaces.md` (M5-D1 a-g; [HEAD] kerangka dan DEV-46, [penyedia gel. 1] S2/S3/S5/S6/S7/S8, [teks gel. 2]) | selesai | `8e362fd` |
| DEV-46 `name_comparable` (delete, `delete_doc_json`, `__Auth`), uji DB, skenario. Kode, uji unit/DB, `docs/deviations.md`, skenario ditulis; **verifikasi skenario terhadap OE menunggu commit pertama S2/S3** | sebagian | `7d23230` |
| O2 profil dev kripto (opt-level 3: sha2, hmac, pbkdf2, digest, block-buffer, crypto-common, hybrid-array, cpufeatures, typenum; opt-level 2: karat-auth), uji hash pbkdf2 (`password::tests::pbkdf2_vektor_passlib`, `hash_default_seperti_passlib`) hijau; login debug ±300 ms -> ±65-100 ms (bagian 2) | selesai | `22d8fcd` |
| Dependency: `rpassword` 7.5 (karat-cli), `fancy-regex` 0.21 (karat-desk), `flate2` untuk karat-cli; `docs/deps.md` baris baru dan bagian "Biner eksternal" (`mariadb-dump`/`mysqldump`, `mariadb`/`mysql`, `tar`, `gpg`); `deny.toml` tidak berubah (lisensi baru sudah di allowlist, `cargo deny check` ok); `deps_registry` hijau | selesai | (commit ini) |
| Inventaris notice pihak ketiga (bagian "Notice") | belum | |
| Verifikasi review pembuka (`review-g0.md` "Temuan mentah", "Verifikasi") | belum | |
| Pembersihan | belum | |

## 1. Antarmuka nyata

Kerangka lintas tahap (M5-D1; tanpa perubahan perilaku: tidak ada pemanggil baru di jalur produksi):

| Antarmuka | Path | Penyedia badan |
| --- | --- | --- |
| `QueueName {Short, Default, Long}` (`as_str`, `parse`, `default_timeout`), `JobId(String)`, `EnqueueRequest` (+ `new`), `JobEnvelope` (serde), `JobInfo`, trait `JobQueue { enqueue(ctx, req) -> FrappeResult<Option<JobId>>, push(site, env) -> FrappeResult<()> }`, `queue_missing(method)` | `crates/karat-core/src/jobs.rs` | S5 (badan), S10 (Redis) |
| `Ctx::enqueue(EnqueueRequest) -> FrappeResult<Option<JobId>>` (meneruskan ke `Arc<dyn JobQueue>` di `ctx.ext`; tanpa antrean: galat komposisi `queue_missing`), `Ctx::job() -> Option<&JobInfo>` | `crates/karat-core/src/ctx.rs` | S5 |
| `AfterCommit::Enqueue(JobEnvelope)` (`AfterCommit::Job` tetap callback in-process DEV-29) | `crates/karat-core/src/after_commit.rs` | S5 |
| `Invalidate::UserCache(Option<String>)`, `Invalidate::DoctypeCache(Option<String>)` (`None` = semua) | `crates/karat-core/src/after_commit.rs` | S7 |
| Lengan runner: `Enqueue` -> `after_commit_jobs::push_after_commit(ctx, env)` (juga di flush per commit); `UserCache`/`DoctypeCache` -> `after_commit_cache::{clear_user_cache, clear_doctype_cache}(ctx, Option<&str>)` | `crates/karat-http/src/after_commit.rs`, `after_commit_jobs.rs` (S5), `after_commit_cache.rs` (S7) | S5, S7 |
| `JobHandler`, `JobSpec::new(method, handler)`, `Registry::job(JobSpec)`, `Registry::get_job(&str) -> Option<&Arc<JobSpec>>`, `RegistryError::DuplicateJob` | `crates/karat-http/src/registry.rs` | S5 |
| `RateLimit { key, limit: Limit::{Fixed(u64), Dynamic(RateLimitFn)}, seconds, methods, ip_based, user_based, endpoint }` (+ `Default` = nilai bawaan dekorator), `MethodSpec::rate_limit: Option<RateLimit>` (bawaan `None`) dan builder `MethodSpec::rate_limit(rl)` | `crates/karat-http/src/registry.rs` | S8 |
| `DocController::init(&self, &mut DocState)` (bawaan kosong), `perm_log_options(&self, &DocState, Event) -> Option<PermLogOptions>` (bawaan `None`), `db_insert(&self, ctx, st, ignore_if_duplicate)` (bawaan `db::db_insert_opts`), `PermLogOptions { for_doctype, for_document, fields }` | `crates/karat-doc/src/controller.rs` | S7 |
| `VirtualChildFn`, `VirtualFieldFn`, `VirtualRegistry { builtin, child, field, get_child, get_field }` | `crates/karat-doc/src/virtuals.rs` | S7, S11 |
| `DocFlags::ignore_save_passwords: IgnoreSavePasswords {No, All, Fields(Vec<String>)}` (bawaan `No`, belum dibaca) | `crates/karat-doc/src/flags.rs` | S8 |

Beda kecil dari teks plan: `JobQueue` bawaan tanpa antrean terpasang adalah galat komposisi bertipe
(`FrappeError::internal`, seperti `RegistryError::MissingSessionLayer`), bukan D-4, karena tidak ada perilaku upstream
yang di-stub (upstream juga tidak fail-open bila antrean tidak terjangkau) dan tidak ada pemanggil produksi sebelum S5
memasang antrean bawaan. `RequestHead::none()` tidak dibuat S1 karena `crates/karat-core/src/request.rs` milik hunk S5.

## 2. Cara uji

- DEV-46 unit: `cargo test -p karat-doc --lib naming` (`name_comparable_dev46`, `auth_name_dev46`).
- DEV-46 DB: `KARAT_TEST_SITES=$PWD/var/sites-karat_m5s01 cargo test -p karat-doc --test delete_db`
  (`dev46_nama_bukan_str`; bukti "tanpa query": baris `1-dev46-a` dikunci koneksi lain dan `delete_doc(Int(1))` tetap
  `DoesNotExistError`, bukan `LOCKED_MESSAGE`). Dibuktikan gagal tanpa pagar: dengan pagar dimatikan sementara, uji
  gagal di kasus pertama (`QueryTimeoutError`, bukan `DoesNotExistError`) tanpa menghapus apa pun.
- O2 (M5-D4): `scratchpad/m5-S1/bin/login-time.sh <binary> <label>` (karat serve debug di 127.0.0.1:19301, DB
  `karat_m5s01`, 8 login Administrator `POST /api/method/login`, logout per sesi). 14 Des 2026 06.05 WIB, host
  bersama (swap ±6,8/8 GB, informatif): sebelum O2 0,404/0,329/0,326/0,288/0,292/0,291/0,321/0,303 detik (median
  ±0,31); sesudah O2 0,168 (pertama, pemanasan)/0,070/0,062/0,066/0,082/0,080/0,101/0,073 detik (median ±0,077).
  Sasaran plan ≤ 70 ms dari 292 ms tercapai di batas bawah; angka otoritatif diukur G1 (W7) di host tanpa beban
  agen tahap. Build ulang `karat-cli` sesudah perubahan profil: 45 detik.
- Kerangka: `cargo test -p karat-core --lib` (`jobs::tests`, `after_commit::tests::enqueue_dan_invalidasi_cache_m5`),
  `cargo test -p karat-http --lib registry::tests::kerangka_job_dan_rate_limit`, `cargo test -p karat-doc --lib
  virtuals`.

## 3. Skenario

| Skenario | Isolasi | Status |
| --- | --- | --- |
| `write/delete/non_str_name` (baru, `milestone: M5`) | `reset` | `--check` lulus; self-check OE dan oracle vs Karat pribadi menunggu OE (S2/S3). Jendela gerbang: daftar reset |
| `write/bulk/delete_items_bool_name` (langkah 4 dan langkah baru 6 `deviation: DEV-46`) | `reset` | `--check` lulus; sama |

DocType `KT V4 Misc` (nama hash, kosong di snapshot) dipakai `non_str_name` supaya hapus massal upstream hanya
mengenai dokumen skenario; langkah "bersihkan" menyamakan DB kedua sisi sehingga dbdiff tetap aktif. Bila self-check
OE menunjukkan perilaku oracle lain dari analisis source (mis. `client.delete name: 0` ditolak lebih awal), langkah
ber-`deviation` tetap benar (Karat selalu `DoesNotExistError`), tetapi komentar langkah perlu disesuaikan.

## Registri

(diisi)

## Notice

(diisi)

## Upstream map

(diisi)

## Lingkungan

- Sesudah commit dependency (14 Des 2026 06.08 WIB): `cargo build --workspace --all-targets` 2 menit 22 detik
  (`CARGO_BUILD_JOBS=4`); `du -sh target` = 23G; `df -h /` sisa 11G dari 103G (90% terpakai). cargo 1.100 memberi
  peringatan manifest `unused dependency` untuk `rpassword` (karat-cli) dan `fancy-regex` (karat-desk) sampai S21/S22
  dan S23 memakainya (pola M4 `image`/`zip`/`md-5`); tidak memengaruhi `clippy -D warnings`.

- 14 Des 2026 05:34 WIB, awal tahap: `df -h /` 11 GB tersedia; swap terpakai 6.868 MiB dari 8.191 MiB (di atas
  ambang 6 GiB `scripts/res-lock.sh`, jadi slot OE/Playwright akan ditahan untuk semua agen sampai swap turun).
