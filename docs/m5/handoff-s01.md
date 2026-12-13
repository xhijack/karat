# Serah terima M5 tahap S1 (gelombang 1): kontrak, kerangka lintas tahap, DEV-46, O2, dependency, review pembuka

S1 mengerjakan kontrak M5 dan pekerjaan fondasi gelombang 1 ([plan.md](plan.md) bagian 3.2 S1, M5-D1, M5-D4 O2,
M5-D20, M5-D22 e, K-M5-1..3): `docs/m5/decisions.md`, `docs/m5/interfaces.md`, kerangka lintas tahap (M5-D1),
DEV-46 (U5 K1), O2, dependency (U6), inventaris notice (K-GATE2-14), dan verifikasi review pembuka
([review-g0.md](review-g0.md)). Port 19301, DB `karat_m5s01`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff, anggota workspace `crates/karat-zxcvbn` (kosong, diisi S6) | selesai | (commit ini) |
| Kerangka lintas tahap M5-D1 (`AfterCommit::Enqueue`, `Invalidate::{UserCache, DoctypeCache}`, `karat_core::jobs`, `Ctx::enqueue`, `JobSpec`, `MethodSpec::rate_limit`, `DocController::{init, perm_log_options, db_insert}`, `karat_doc::virtuals`, `DocFlags::ignore_save_passwords`). **S5, S7, S8 boleh mulai menyunting berkasnya** | selesai | (commit ini) |
| `docs/m5/decisions.md` | belum | |
| `docs/m5/interfaces.md` | belum | |
| DEV-46 `name_comparable` (delete, `delete_doc_json`, `__Auth`), uji DB, skenario | belum | |
| O2 profil dev kripto, uji hash pbkdf2 | belum | |
| Dependency `rpassword`, `fancy-regex`, `docs/deps.md` "Biner eksternal", `deny.toml` | belum | |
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

(diisi)

## 3. Skenario

(diisi)

## Registri

(diisi)

## Notice

(diisi)

## Upstream map

(diisi)

## Lingkungan

- 14 Des 2026 05:34 WIB, awal tahap: `df -h /` 11 GB tersedia; swap terpakai 6.868 MiB dari 8.191 MiB (di atas
  ambang 6 GiB `scripts/res-lock.sh`, jadi slot OE/Playwright akan ditahan untuk semua agen sampai swap turun).
